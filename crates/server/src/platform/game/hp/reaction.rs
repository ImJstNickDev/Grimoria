use axum::extract::rejection::JsonRejection;
use axum::routing::{get, put};
use grimoria_compendium::builder::{Ability, EntryRef};
use sqlx::types::Json as DbJson;
use time::OffsetDateTime;

use super::*;
use crate::platform::{
    builder::{runtime_statistics, storage::sheet_references},
    combat::{AbilityCombat, AbilityTurn},
    game::{concentration, enroll, live_session, require_session},
    narrative_notices::{self as notices, NoticePolicy},
};

const PATH: &str = "/api/v1/campaigns/{campaign}/characters/{character}/hp/reactions";
const ITEM: &str = "/api/v1/campaigns/{campaign}/characters/{character}/hp/reactions/{id}";

pub(super) fn routes() -> Router<PgPool> {
    Router::new()
        .route(PATH, get(list).post(request))
        .route(ITEM, put(respond))
}

#[derive(Clone, Copy, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
enum Trigger {
    Hit,
    VisibleHit,
    RangedWeaponHit,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
enum FollowUp {
    Redirect,
    Catch,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
enum Formula {
    Halve,
    PhysicalDiePlusAbilityAndClassLevel {
        sides: u8,
        ability: Ability,
        class_id: String,
    },
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Definition {
    version: u8,
    trigger: Trigger,
    reduction: Formula,
    #[serde(default)]
    damage_types: Vec<DamageType>,
    on_negated: Option<FollowUp>,
    supersedes: Option<SupersededReference>,
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct SupersededReference {
    target: String,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
enum Reduction {
    Halve,
    PhysicalDie { sides: u8, bonus: i32 },
}

impl Reduction {
    fn sides(&self) -> Option<u8> {
        match self {
            Self::Halve => None,
            Self::PhysicalDie { sides, .. } => Some(*sides),
        }
    }

    fn amount(&self, total: u64, roll: Option<u8>) -> Result<u64> {
        match (*self, roll) {
            (Self::Halve, None) => Ok(total - total / 2),
            (Self::PhysicalDie { sides, bonus }, Some(roll)) if (1..=sides).contains(&roll) => {
                Ok((i32::from(roll) + bonus).max(0) as u64)
            }
            _ => Err(Problem::bad(
                "Inserisci il risultato valido del dado fisico solo quando richiesto.",
            )),
        }
    }
}

struct Candidate {
    source: EntryRef,
    release: Uuid,
    title: String,
    trigger: Trigger,
    reduction: Reduction,
    damage_types: Vec<DamageType>,
    on_negated: Option<FollowUp>,
    superseded: Option<(Uuid, String)>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Attack {
    attack_hit: bool,
    attacker_visible: bool,
    ranged_weapon: bool,
}

impl Attack {
    fn normalize_provenance(&self, operation: &mut Operation) -> Result<()> {
        let Operation::Damage { provenance, .. } = operation else {
            return Ok(());
        };
        let source = provenance.as_ref().and_then(|source| source.attack_source);
        if self.attack_hit && source == Some(AttackSource::NotAttack)
            || self.ranged_weapon
                && source.is_some_and(|source| source != AttackSource::RangedWeapon)
        {
            return Err(Problem::bad(
                "Le dichiarazioni sull’origine del danno sono incompatibili.",
            ));
        }
        if self.ranged_weapon {
            provenance.get_or_insert_default().attack_source = Some(AttackSource::RangedWeapon);
        }
        Ok(())
    }
}

impl Candidate {
    fn eligible(&self, attack: &Attack, operation: &Operation) -> bool {
        if !attack.attack_hit {
            return false;
        }
        let Operation::Damage {
            basis: DamageBasis::Original,
            parts,
            provenance,
            override_final: None,
            ..
        } = operation
        else {
            return false;
        };
        let trigger = match self.trigger {
            Trigger::Hit => true,
            Trigger::VisibleHit => attack.attacker_visible,
            Trigger::RangedWeaponHit => {
                provenance.as_ref().and_then(|source| source.attack_source)
                    == Some(AttackSource::RangedWeapon)
            }
        };
        trigger
            && parts.iter().any(|part| {
                part.amount > 0
                    && (self.damage_types.is_empty()
                        || part
                            .damage_type
                            .typed()
                            .is_some_and(|kind| self.damage_types.contains(&kind)))
            })
    }

    fn view(&self) -> Value {
        json!({"source":self.source, "title":self.title, "trigger":self.trigger,
            "physicalDieSides":self.reduction.sides(), "damageTypes":self.damage_types})
    }
}

async fn candidates(context: &mut HpContext<'_>) -> Result<Vec<Candidate>> {
    let (mode, build, state, report): (String, Value, Value, Option<Value>) = sqlx::query_as(
        "SELECT mode,build,state,evaluation FROM grimoria.character_sheets
         WHERE campaign_id=$1 AND character_id=$2",
    )
    .bind(context.campaign)
    .bind(context.character.id)
    .fetch_one(&mut *context.tx)
    .await?;
    let Some(report) = report else {
        return Ok(Vec::new());
    };
    let acquired: std::collections::BTreeSet<EntryRef> = report["grants"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|grant| grant["benefit"]["kind"] == "entry")
        .filter_map(|grant| serde_json::from_value(grant["benefit"]["entry"].clone()).ok())
        .collect();
    if acquired.is_empty() {
        return Ok(Vec::new());
    }
    let pins = sheet_references(
        &mut context.tx,
        context.campaign,
        context.character.account_id,
        false,
        context.character.id,
    )
    .await?;
    let matches: Vec<_> = pins
        .iter()
        .filter_map(|pin| {
            let reference = EntryRef {
                pack_id: pin.pack_id.clone(),
                pack_version: pin.pack_version.clone(),
                entry_id: pin.entry_id.clone(),
                revision: pin.revision,
            };
            (pin.kind == "feature" && acquired.contains(&reference)).then_some((pin, reference))
        })
        .collect();
    if matches.is_empty() {
        return Ok(Vec::new());
    }
    let releases: Vec<_> = matches.iter().map(|(pin, _)| pin.release_id).collect();
    let entries: Vec<_> = matches
        .iter()
        .map(|(pin, _)| pin.entry_id.as_str())
        .collect();
    let definitions: Vec<(Uuid,String,Value,Option<Uuid>,Option<String>)> = sqlx::query_as(
        "SELECT d.release_id,d.entry_id,d.entry#>'{data,damageReaction}',
                edge.target_release_id,edge.target_entry_id
         FROM unnest($1::uuid[],$2::text[]) AS acquired(release_id,entry_id)
         JOIN grimoria.catalog_entry_details d USING(release_id,entry_id)
         LEFT JOIN grimoria.catalog_relations edge ON (edge.release_id,edge.entry_id)=(d.release_id,d.entry_id)
             AND edge.kind='/damageReaction/supersedes/target'
         WHERE d.entry#>'{data,damageReaction}' IS NOT NULL",
    ).bind(releases).bind(entries).fetch_all(&mut *context.tx).await?;
    if definitions.is_empty() {
        return Ok(Vec::new());
    }
    let mut stats = runtime_statistics::project(&mode, &build, &state, Some(&report), &pins);
    super::super::effects::apply_statistics(&mut stats, &state, &pins)?;
    let mut result = Vec::new();
    for (release, entry, definition, target_release, target_entry) in definitions {
        let Some((pin, source)) = matches
            .iter()
            .find(|(pin, _)| pin.release_id == release && pin.entry_id == entry)
        else {
            continue;
        };
        let Ok(definition): std::result::Result<Definition, _> = serde_json::from_value(definition)
        else {
            continue;
        };
        if definition.version != 1 {
            continue;
        }
        let reduction = match definition.reduction {
            Formula::Halve => Reduction::Halve,
            Formula::PhysicalDiePlusAbilityAndClassLevel {
                sides,
                ability,
                class_id,
            } => {
                let stat = format!("ability.{}.modifier", ability.key());
                let Some(modifier) = stats
                    .values
                    .get(&stat)
                    .map(|row| row.value)
                    .filter(|value| value.fract() == 0.0 && (-5.0..=10.0).contains(value))
                else {
                    continue;
                };
                let class_level = build["classes"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|row| {
                        let Some(entry) = row["entryId"].as_str() else {
                            return false;
                        };
                        let Some(rest) = entry.strip_prefix("class.") else {
                            return false;
                        };
                        rest.split_once('.')
                            .is_some_and(|(_, slug)| slug == class_id)
                    })
                    .count();
                if class_level == 0 || !matches!(sides, 4 | 6 | 8 | 10 | 12 | 20 | 100) {
                    continue;
                }
                Reduction::PhysicalDie {
                    sides,
                    bonus: modifier as i32 + class_level as i32,
                }
            }
        };
        result.push(Candidate {
            source: source.clone(),
            release,
            title: pin.name.clone(),
            trigger: definition.trigger,
            reduction,
            damage_types: definition.damage_types,
            on_negated: definition.on_negated,
            superseded: target_release.zip(target_entry).filter(|(_, entry)| {
                definition
                    .supersedes
                    .as_ref()
                    .is_some_and(|relation| relation.target == *entry)
            }),
        });
    }
    let replaced: std::collections::BTreeSet<_> = result
        .iter()
        .filter_map(|candidate| candidate.superseded.clone())
        .collect();
    result.retain(|candidate| {
        !replaced.contains(&(candidate.release, candidate.source.entry_id.clone()))
    });
    result.sort_by(|first, last| {
        first
            .title
            .cmp(&last.title)
            .then(first.source.cmp(&last.source))
    });
    Ok(result)
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Offer {
    protocol_version: u32,
    command_id: Uuid,
    expected_membership_epoch: Uuid,
    expected_revision: i32,
    expected_session_id: Uuid,
    operation: Operation,
    source: EntryRef,
    context: Attack,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct Mechanic {
    damage: Operation,
    turn: AbilityTurn,
    boundary: (Uuid, i32),
    source: EntryRef,
    release: Uuid,
    reduction: Reduction,
    on_negated: Option<FollowUp>,
}

type PendingRow = (Uuid, i32, OffsetDateTime, DbJson<Mechanic>);

async fn list(
    State(pool): State<PgPool>,
    Path((campaign, character)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
) -> Result<Json<Value>> {
    let (mut tx, actor) = begin_mechanics(&pool, &headers, campaign).await?;
    require_module_tx(&mut tx, campaign, "character-builder").await?;
    let mut combat = AbilityCombat::read(&mut tx, campaign, character, &actor, false).await?;
    let mut context = HpContext::with_actor(tx, actor, campaign, character, false).await?;
    let available = if let Some(combat) = combat.as_mut() {
        combat.casting_boundary().is_some()
            && combat
                .spell_payment(
                    &mut context.tx,
                    campaign,
                    &context.actor,
                    "reaction",
                    None,
                    false,
                )
                .await?["available"]
                == true
    } else {
        false
    };
    let options = if available {
        candidates(&mut context).await?
    } else {
        Vec::new()
    };
    let session = live_session(&mut context.tx, campaign).await?;
    let pending: Option<PendingRow> = sqlx::query_as(
        "SELECT id,revision,expires_at,request FROM grimoria.damage_reactions
         WHERE campaign_id=$1 AND character_id=$2 AND session_id=$3 AND sheet_revision=$4
           AND status='pending' AND expires_at>clock_timestamp() AND ($5 OR owner_epoch=$6)",
    )
    .bind(campaign)
    .bind(character)
    .bind(session)
    .bind(context.revision)
    .bind(context.actor.is_dm)
    .bind(context.actor.membership_epoch)
    .fetch_optional(&mut *context.tx)
    .await?;
    let pending = pending.and_then(|(id, revision, expires_at, DbJson(mechanic))| {
        let combat = combat?;
        if combat.turn() != mechanic.turn || combat.casting_boundary() != Some(mechanic.boundary) {
            return None;
        }
        let candidate = options.iter().find(|candidate| {
            candidate.source == mechanic.source && candidate.release == mechanic.release
        })?;
        Some(json!({"id":id,"revision":revision,"title":candidate.title,
            "physicalDieSides":mechanic.reduction.sides(),
            "expiresAt":expires_at.format(&time::format_description::well_known::Rfc3339).ok()}))
    });
    let outcome = json!({"options":options.iter().map(Candidate::view).collect::<Vec<_>>(), "pending":pending});
    context.tx.commit().await?;
    Ok(Json(outcome))
}

async fn request(
    State(pool): State<PgPool>,
    Path((campaign, character)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
    input: std::result::Result<Json<Offer>, JsonRejection>,
) -> Result<Json<Value>> {
    let Json(mut input) =
        input.map_err(|_| Problem::bad("Controlla i dati del danno e della reazione."))?;
    let (mut tx, actor) = begin_mechanics(&pool, &headers, campaign).await?;
    if !actor.is_dm {
        return Err(Problem::forbidden());
    }
    require_enrollment(&actor, input.expected_membership_epoch)?;
    require_module_tx(&mut tx, campaign, "character-builder").await?;
    concentration::lock(&mut tx, campaign).await?;
    let combat = AbilityCombat::read(&mut tx, campaign, character, &actor, true).await?;
    let mut context = HpContext::with_actor(tx, actor, campaign, character, true).await?;
    let meta = CommandMeta {
        protocol_version: input.protocol_version,
        command_id: input.command_id,
    };
    if let Some(done) = reserve(
        &mut context.tx,
        campaign,
        &context.actor,
        &meta,
        "hp.reaction.requested",
        &(character, &input),
    )
    .await?
    {
        context.tx.commit().await?;
        return Ok(Json(done));
    }
    // Keep the received wire payload as the idempotency fingerprint.
    input.context.normalize_provenance(&mut input.operation)?;
    let session = context
        .authorize(&input.operation, Some(input.expected_session_id), false)
        .await?;
    context.require_revision(input.expected_revision)?;
    let mut combat = combat.ok_or_else(obsolete)?;
    let boundary = combat.casting_boundary().ok_or_else(obsolete)?;
    let turn = combat.turn();
    if combat
        .spell_payment(
            &mut context.tx,
            campaign,
            &context.actor,
            "reaction",
            None,
            false,
        )
        .await?["available"]
        != true
    {
        return Err(obsolete());
    }
    let candidate = candidates(&mut context)
        .await?
        .into_iter()
        .find(|candidate| {
            candidate.source == input.source && candidate.eligible(&input.context, &input.operation)
        })
        .ok_or_else(|| {
            Problem::bad("La fonte acquisita non prevede una reazione per questo attacco.")
        })?;
    context.resolve(&input.operation).await?;
    if input.operation.needs_confirmation(context.rules.mode) && !input.operation.confirmed() {
        return Err(conflict(
            "confirmation_required",
            "Conferma la modalità assistita del danno.",
        ));
    }
    let (previous, id): (Option<(Uuid, DbJson<Mechanic>)>, _) = (
        sqlx::query_as(
            "SELECT id,request FROM grimoria.damage_reactions
         WHERE campaign_id=$1 AND character_id=$2 AND session_id=$3 AND sheet_revision=$4
           AND status='pending' AND expires_at>clock_timestamp()",
        )
        .bind(campaign)
        .bind(character)
        .bind(session)
        .bind(context.revision)
        .fetch_optional(&mut *context.tx)
        .await?,
        Uuid::new_v4(),
    );
    if let Some((_, DbJson(previous))) = previous
        && previous.boundary == boundary
        && previous.turn == turn
    {
        return Err(conflict(
            "reaction_pending",
            "Risolvi la reazione già in attesa per questo personaggio.",
        ));
    }
    sqlx::query(
        "UPDATE grimoria.damage_reactions SET status='expired',revision=revision+1
         WHERE campaign_id=$1 AND character_id=$2 AND status='pending'",
    )
    .bind(campaign)
    .bind(character)
    .execute(&mut *context.tx)
    .await?;
    let owner = enroll(
        &mut context.tx,
        campaign,
        context.character.account_id,
        false,
    )
    .await?;
    let sheet_revision: i32 = sqlx::query_scalar(
        "UPDATE grimoria.character_sheets SET revision=revision+1,updated_at=clock_timestamp()
         WHERE campaign_id=$1 AND character_id=$2 RETURNING revision",
    )
    .bind(campaign)
    .bind(character)
    .fetch_one(&mut *context.tx)
    .await?;
    let mechanic = Mechanic {
        damage: input.operation,
        turn,
        boundary,
        source: candidate.source,
        release: candidate.release,
        reduction: candidate.reduction,
        on_negated: candidate.on_negated,
    };
    let expires_at: OffsetDateTime = sqlx::query_scalar(
        "INSERT INTO grimoria.damage_reactions
         (id,campaign_id,character_id,owner_id,owner_epoch,session_id,requested_by,sheet_revision,expires_at,request)
         VALUES($1,$2,$3,$4,$5,$6,$7,$8,clock_timestamp()+interval '5 minutes',$9)
         RETURNING expires_at",
    ).bind(id).bind(campaign).bind(character).bind(owner.account_id).bind(owner.membership_epoch)
        .bind(session).bind(context.actor.account_id).bind(sheet_revision).bind(DbJson(&mechanic))
        .fetch_one(&mut *context.tx).await?;
    notices::enqueue(
        &mut context.tx,
        campaign,
        session,
        context.actor.account_id,
        owner.account_id,
        Some(character),
        "damageReaction",
        id,
        &NoticePolicy::default(),
    )
    .await?;
    crate::platform::events::changed_for(
        &mut context.tx,
        campaign,
        owner.account_id,
        "notifications.changed",
    )
    .await?;
    let result = json!({"id":id,"revision":1,"title":candidate.title,
        "physicalDieSides":mechanic.reduction.sides(),
        "expiresAt":expires_at.format(&time::format_description::well_known::Rfc3339).ok()});
    record_event(
        &mut context.tx,
        campaign,
        &context.actor,
        GameEvent {
            kind: "hp.reaction_requested",
            session_id: session,
            character_id: Some(character),
            command_id: Some(meta.command_id),
            before: Value::Null,
            after: json!({"reactionId":id}),
            disclosure: None,
        },
    )
    .await?;
    complete(&mut context.tx, campaign, &context.actor, &meta, &result).await?;
    changed_for_character(
        &mut context.tx,
        campaign,
        owner.account_id,
        "character.sheet_changed",
    )
    .await?;
    context.tx.commit().await?;
    Ok(Json(result))
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
enum Action {
    Accept,
    Decline,
    Cancel,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Answer {
    protocol_version: u32,
    command_id: Uuid,
    expected_membership_epoch: Uuid,
    expected_revision: i32,
    action: Action,
    physical_roll: Option<u8>,
}

fn obsolete() -> Problem {
    conflict(
        "reaction_obsolete",
        "La reazione è scaduta o il danno, la sessione o il turno sono cambiati.",
    )
}

#[derive(sqlx::FromRow)]
struct Stored {
    session_id: Uuid,
    revision: i32,
    sheet_revision: i32,
    status: String,
    expired: bool,
    request: DbJson<Mechanic>,
}

async fn respond(
    State(pool): State<PgPool>,
    Path((campaign, character, id)): Path<(Uuid, Uuid, Uuid)>,
    headers: HeaderMap,
    input: std::result::Result<Json<Answer>, JsonRejection>,
) -> Result<Json<Value>> {
    let Json(input) = input.map_err(|_| Problem::bad("Controlla la risposta alla reazione."))?;
    let (mut tx, actor) = begin_mechanics(&pool, &headers, campaign).await?;
    require_enrollment(&actor, input.expected_membership_epoch)?;
    require_module_tx(&mut tx, campaign, "character-builder").await?;
    if matches!(input.action, Action::Cancel) && !actor.is_dm {
        return Err(Problem::forbidden());
    }
    concentration::lock(&mut tx, campaign).await?;
    let combat = AbilityCombat::read(&mut tx, campaign, character, &actor, true).await?;
    let mut context = HpContext::with_actor(tx, actor, campaign, character, true).await?;
    let stored: Stored = sqlx::query_as(
        "SELECT session_id,revision,sheet_revision,status,expires_at<=clock_timestamp() AS expired,request
         FROM grimoria.damage_reactions WHERE id=$1 AND campaign_id=$2 AND character_id=$3
           AND ($4 OR owner_epoch=$5) FOR UPDATE",
    ).bind(id).bind(campaign).bind(character).bind(context.actor.is_dm)
        .bind(context.actor.membership_epoch).fetch_one(&mut *context.tx).await?;
    let meta = CommandMeta {
        protocol_version: input.protocol_version,
        command_id: input.command_id,
    };
    if let Some(done) = reserve(
        &mut context.tx,
        campaign,
        &context.actor,
        &meta,
        "hp.reaction.resolved",
        &(character, id, &input),
    )
    .await?
    {
        context.tx.commit().await?;
        return Ok(Json(done));
    }
    if stored.revision != input.expected_revision || stored.status != "pending" {
        return Err(obsolete());
    }
    if input.physical_roll.is_some() && !matches!(input.action, Action::Accept) {
        return Err(Problem::bad("Registra il dado quando accetti la reazione."));
    }
    let session = Some(stored.session_id);
    let status;
    let mut result = json!({"id":id,"revision":stored.revision+1});
    if matches!(input.action, Action::Cancel) {
        status = "cancelled";
        sqlx::query(
            "UPDATE grimoria.character_sheets SET revision=revision+1,updated_at=clock_timestamp()
             WHERE campaign_id=$1 AND character_id=$2",
        )
        .bind(campaign)
        .bind(character)
        .execute(&mut *context.tx)
        .await?;
        record_event(
            &mut context.tx,
            campaign,
            &context.actor,
            GameEvent {
                kind: "hp.reaction_cancelled",
                session_id: session,
                character_id: Some(character),
                command_id: Some(meta.command_id),
                before: Value::Null,
                after: json!({"reactionId":id}),
                disclosure: None,
            },
        )
        .await?;
    } else {
        require_session(&mut context.tx, campaign, session).await?;
        let mut combat = combat.ok_or_else(obsolete)?;
        let DbJson(mut mechanic) = stored.request;
        if stored.expired
            || !context.character.active
            || stored.sheet_revision != context.revision
            || combat.turn() != mechanic.turn
            || combat.casting_boundary() != Some(mechanic.boundary)
        {
            return Err(obsolete());
        }
        let (reduced, negated) = if matches!(input.action, Action::Accept) {
            let reduction = reduce(
                &mut mechanic.damage,
                &mechanic.reduction,
                input.physical_roll,
            )?;
            if !candidates(&mut context).await?.iter().any(|candidate| {
                candidate.release == mechanic.release && candidate.source == mechanic.source
            }) {
                return Err(obsolete());
            }
            combat
                .spell_payment(
                    &mut context.tx,
                    campaign,
                    &context.actor,
                    "reaction",
                    None,
                    true,
                )
                .await?;
            status = "accepted";
            reduction
        } else {
            status = "declined";
            (0, false)
        };
        let detail = json!({"id":id,"status":status,"reduced":reduced,"physicalRoll":input.physical_roll,
            "negated":negated,"followUp":mechanic.on_negated.filter(|_| negated)});
        result["damage"] = apply(
            &mut context,
            &mechanic.damage,
            session,
            meta.command_id,
            Some(detail.clone()),
        )
        .await?;
        result["reaction"] = detail;
    }
    result["status"] = json!(status);
    notices::retire(
        &mut context.tx,
        campaign,
        context.character.account_id,
        "damageReaction",
        id,
        false,
    )
    .await?;
    crate::platform::events::changed_for(
        &mut context.tx,
        campaign,
        context.character.account_id,
        "notifications.changed",
    )
    .await?;
    sqlx::query(
        "UPDATE grimoria.damage_reactions SET status=$2,revision=revision+1,result=$3 WHERE id=$1",
    )
    .bind(id)
    .bind(status)
    .bind(&result)
    .execute(&mut *context.tx)
    .await?;
    complete(&mut context.tx, campaign, &context.actor, &meta, &result).await?;
    changed_for_character(
        &mut context.tx,
        campaign,
        context.character.account_id,
        "character.sheet_changed",
    )
    .await?;
    context.tx.commit().await?;
    Ok(Json(result))
}

fn reduce(damage: &mut Operation, formula: &Reduction, roll: Option<u8>) -> Result<(u64, bool)> {
    let Operation::Damage { parts, .. } = damage else {
        return Err(Problem::internal());
    };
    let total: u64 = parts.iter().map(|part| u64::from(part.amount)).sum();
    let reduction = formula.amount(total, roll)?.min(total);
    // Il Dungeon Master orders the original damage components. Apply the
    // reduction in that order, then consolidate subtypes and apply defenses.
    let mut left = reduction;
    for part in parts {
        let consumed = left.min(u64::from(part.amount)) as u32;
        part.amount -= consumed;
        left -= u64::from(consumed);
    }
    Ok((reduction, total == reduction))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_legacy_ranged_hits_without_inventing_a_source() {
        let attack = |ranged_weapon| Attack {
            attack_hit: true,
            attacker_visible: true,
            ranged_weapon,
        };
        let damage = |provenance: Value| {
            serde_json::from_value::<Operation>(json!({"kind":"damage","basis":"original",
                "parts":[{"type":"piercing","amount":7}],"provenance":provenance}))
            .unwrap()
        };
        let mut unknown = damage(Value::Null);
        attack(false).normalize_provenance(&mut unknown).unwrap();
        assert!(json!(unknown).get("provenance").is_none());
        attack(true).normalize_provenance(&mut unknown).unwrap();
        assert_eq!(
            json!(unknown)["provenance"],
            json!({"attackSource":"rangedWeapon"})
        );

        let mut typed = damage(json!({"attackSource":"rangedWeapon","magical":false}));
        attack(false).normalize_provenance(&mut typed).unwrap();
        assert_eq!(
            typed
                .defense_provenance()
                .unwrap()
                .applies_to("nonmagicalAttack"),
            Some(true)
        );
        attack(true).normalize_provenance(&mut typed).unwrap();
        assert_eq!(
            typed
                .defense_provenance()
                .unwrap()
                .applies_to("nonmagicalAttack"),
            Some(true)
        );

        let mut spell = damage(json!({"attackSource":"spellAttack"}));
        assert!(attack(true).normalize_provenance(&mut spell).is_err());
        let mut environment = damage(json!({"attackSource":"notAttack"}));
        assert!(
            attack(false)
                .normalize_provenance(&mut environment)
                .is_err()
        );
    }
}
