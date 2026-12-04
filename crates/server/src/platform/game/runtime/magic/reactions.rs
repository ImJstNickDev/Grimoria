//! A table declaration can open a bounded intervention before a cast or attack
//! is resolved. Pending rows never hold a transaction or expose the other caster.
use super::*;
use crate::platform::{
    game::{effects, enroll, require_session},
    narrative_notices::{self as notices, NoticePolicy},
};

const LIST: &str = "/api/v1/campaigns/{campaign}/characters/{character}/magic/reactions";
const ITEM: &str = "/api/v1/campaigns/{campaign}/characters/{character}/magic/reactions/{id}";

pub(super) fn routes() -> Router<PgPool> {
    Router::new()
        .route(LIST, get(candidates).post(open))
        .route(ITEM, post(answer))
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Envelope<T> {
    protocol_version: u32,
    command_id: Uuid,
    expected_revision: i32,
    expected_session_id: Uuid,
    expected_membership_epoch: Uuid,
    operation: T,
}

#[derive(Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
enum Request {
    Open {
        trigger: String,
        spell: EntryRef,
        original_level: Option<u8>,
        origin_cast_id: Option<Uuid>,
    },
}

#[derive(Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
enum Answer {
    Decline { revision: i32 },
    Withdraw { revision: i32 },
    Resolve { revision: i32, total: Option<i32> },
}

#[derive(sqlx::FromRow)]
struct Window {
    id: Uuid,
    status: String,
    revision: i32,
    trigger: String,
    spell: DbJson<EntryRef>,
    owner_epoch: Uuid,
    sheet_revision: i32,
    session_id: Uuid,
    turn_context: Value,
    current: bool,
    origin_cast_id: Option<Uuid>,
    origin_revision: Option<i32>,
    original_level: Option<i16>,
    result: Option<Value>,
}

fn turn(combat: Option<&AbilityCombat>) -> Value {
    json!({"turn":combat.map(AbilityCombat::turn),"boundary":combat.and_then(AbilityCombat::casting_boundary)})
}
async fn row(tx: &mut Tx<'_>, campaign: Uuid, character: Uuid, id: Uuid) -> Result<Window> {
    sqlx::query_as(
        "SELECT *, expires_at>clock_timestamp() AS current FROM grimoria.spell_reactions
        WHERE id=$1 AND campaign_id=$2 AND character_id=$3 FOR UPDATE",
    )
    .bind(id)
    .bind(campaign)
    .bind(character)
    .fetch_optional(&mut **tx)
    .await?
    .ok_or_else(Problem::missing)
}
async fn mechanic(
    tx: &mut Tx<'_>,
    release: Uuid,
    spell: &EntryRef,
    trigger: &str,
) -> Result<(String, bool)> {
    let source:Option<(String,bool)>=sqlx::query_as("SELECT entry #>> '{data,castReaction,resolve}',
        COALESCE(entry #> '{data,castReaction,requiresObservableComponent}'='true'::jsonb,false) FROM grimoria.catalog_entry_details
        WHERE release_id=$1 AND entry_id=$2 AND revision=$3 AND (entry #> '{data,castReaction,on}') ? $4 AND entry #>> '{data,castingTime,unit}'='reaction'")
        .bind(release).bind(&spell.entry_id).bind(spell.revision).bind(trigger).fetch_optional(&mut **tx).await?;
    source.ok_or_else(|| Problem::conflict("La fonte acquisita non prevede questa opportunità."))
}

async fn candidates(
    State(db): State<PgPool>,
    Path((campaign, character)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
) -> Result<Json<Value>> {
    let (mut tx, actor) = context(&db, &headers, campaign).await?;
    if !actor.is_dm {
        return Err(Problem::forbidden());
    }
    let (sheet, _) = lock_sheets(&mut tx, campaign, character, &actor, None, false).await?;
    let owner = enroll(&mut tx, campaign, sheet.account_id, false).await?;
    let combat = AbilityCombat::read(&mut tx, campaign, character, &owner, false).await?;
    let pins = sheet_references(&mut tx, campaign, owner.account_id, false, character).await?;
    let inventory = equipment::sheet_items(&mut tx, campaign, character).await?;
    let pools = resources::visible_pools(&sheet.state, &sheet.report, &pins);
    let alternative =
        alternatives::available(&mut tx, campaign, &owner, &sheet, &pins, &inventory, &pools)
            .await?;
    let keys: BTreeMap<_, _> = pins
        .iter()
        .filter(|p| p.kind == "spell")
        .map(|p| {
            (
                (p.release_id, p.entry_id.clone()),
                (resources::entry_reference(p), p.name.clone()),
            )
        })
        .chain(alternative.into_iter().map(|a| {
            (
                (a.release, a.spell.entry_id.clone()),
                (a.spell, a.spell_name),
            )
        }))
        .collect();
    let rows: Vec<(Uuid,String,Value,bool)>=sqlx::query_as("SELECT e.release_id,e.entry_id,e.entry #> '{data,castReaction,on}',
        COALESCE(e.entry #> '{data,castReaction,requiresObservableComponent}'='true'::jsonb,false)
        FROM unnest($1::uuid[],$2::text[]) p(release_id,entry_id) JOIN grimoria.catalog_entry_details e USING(release_id,entry_id)
        WHERE e.entry #> '{data,castReaction,on}' IS NOT NULL ORDER BY e.entry_id,e.release_id")
        .bind(keys.keys().map(|k|k.0).collect::<Vec<_>>()).bind(keys.keys().map(|k|&k.1).collect::<Vec<_>>()).fetch_all(&mut *tx).await?;
    let mut options = Vec::new();
    for (release, entry, on, observable) in rows {
        if let Some((spell, name)) = keys.get(&(release, entry)) {
            let eligible =
                sources::options(&mut tx, campaign, &owner, &sheet, spell, combat.as_ref()).await?;
            if eligible
                .rows
                .iter()
                .any(|o| o.available && o.turn_pool() == Some("reaction"))
            {
                options.push(json!({"spell":spell,"name":name,"on":on,"requiresObservableComponent":observable}));
            }
        }
    }
    let projectile_origins: Vec<Uuid> = sqlx::query_scalar(
        "SELECT c.id FROM grimoria.magic_casts c WHERE c.campaign_id=$1 AND c.session_id=$2
         AND c.projectiles_at>=now()-interval '5 minutes' AND grimoria.magic_projectile_open(c,$3)
         ORDER BY c.projectiles_at DESC,c.id",
    )
    .bind(campaign)
    .bind(live_session(&mut tx, campaign).await?)
    .bind(character)
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(Json(
        json!({"options":options,"projectileOrigins":projectile_origins}),
    ))
}

async fn open(
    State(db): State<PgPool>,
    Path((campaign, character)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
    Json(input): Json<Envelope<Request>>,
) -> Result<Json<Value>> {
    let (mut tx, actor) = context(&db, &headers, campaign).await?;
    if !actor.is_dm {
        return Err(Problem::forbidden());
    }
    require_enrollment(&actor, input.expected_membership_epoch)?;
    let session = input.expected_session_id;
    require_session(&mut tx, campaign, Some(session)).await?;
    concentration::lock(&mut tx, campaign).await?;
    let mut combat = AbilityCombat::read(&mut tx, campaign, character, &actor, true).await?;
    let (sheet, _) = lock_sheets(&mut tx, campaign, character, &actor, None, true).await?;
    let meta = CommandMeta {
        protocol_version: input.protocol_version,
        command_id: input.command_id,
    };
    if let Some(receipt) = reserve(
        &mut tx,
        campaign,
        &actor,
        &meta,
        "magic.reaction_opened",
        &(character, &input),
    )
    .await?
    {
        tx.commit().await?;
        return Ok(Json(receipt));
    }
    if sheet.revision != input.expected_revision {
        return Err(stale());
    }
    let owner = enroll(&mut tx, campaign, sheet.account_id, false).await?;
    let access = sheet.playable(&mut tx).await?;
    policy::authorize(
        &mut tx,
        campaign,
        &owner,
        &access,
        policy::Action::Runtime(RuntimeAction::ActivateAbility),
        Some(session),
    )
    .await?;
    let Request::Open {
        trigger,
        spell,
        original_level,
        origin_cast_id,
    } = &input.operation;
    let opts = sources::options(&mut tx, campaign, &owner, &sheet, spell, combat.as_ref()).await?;
    if !opts
        .rows
        .iter()
        .any(|o| o.available && o.turn_pool() == Some("reaction"))
    {
        return Err(Problem::conflict(
            "Nessuna modalità di reazione disponibile.",
        ));
    }
    let (_, requires_component) = mechanic(&mut tx, opts.spell_release, spell, trigger).await?;
    if let Some(c) = combat.as_mut()
        && (c.casting_boundary().is_none()
            || c.spell_payment(&mut tx, campaign, &owner, "reaction", None, false)
                .await?["available"]
                != true)
    {
        return Err(Problem::conflict(
            "La reazione non è disponibile in questo turno.",
        ));
    }
    let (original, origin_revision) = if let Some(origin) = origin_cast_id
        && trigger == "magicMissile"
        && original_level.is_none()
    {
        consequences::read(&mut tx, campaign, *origin, session).await?;
        let revision: i32 = sqlx::query_scalar(
            "SELECT c.revision FROM grimoria.magic_casts c WHERE c.id=$1 AND c.campaign_id=$2
             AND c.session_id=$3 AND grimoria.magic_projectile_open(c,$4) FOR UPDATE",
        )
        .bind(origin)
        .bind(campaign)
        .bind(session)
        .bind(character)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(stale)?;
        (None, Some(revision))
    } else if let Some(origin) = origin_cast_id {
        if trigger != "observedCast" || original_level.is_some() {
            return Err(Problem::bad(
                "Il livello del lancio collegato è già registrato.",
            ));
        }
        let (level,revision,components):(i16,i32,Value)=sqlx::query_as("SELECT (selection->>'level')::smallint,revision,preview #> '{option,components}' FROM grimoria.magic_casts
            WHERE id=$1 AND campaign_id=$2 AND session_id=$3 AND character_id<>$4 AND status IN ('announced','casting') FOR UPDATE")
            .bind(origin).bind(campaign).bind(session).bind(character).fetch_optional(&mut *tx).await?.ok_or_else(stale)?;
        if requires_component
            && components["verbal"] != true
            && components["somatic"] != true
            && components["material"].is_null()
        {
            return Err(Problem::conflict(
                "Il lancio osservato non impiega le componenti richieste dalla reazione.",
            ));
        }
        (Some(level), Some(revision))
    } else {
        if (trigger == "observedCast") != original_level.is_some()
            || original_level.is_some_and(|l| l > 9)
        {
            return Err(Problem::bad(
                "Indica il livello del lancio osservato al tavolo.",
            ));
        }
        (original_level.map(i16::from), None)
    };
    if let Some(origin) = origin_cast_id {
        let exists:bool=sqlx::query_scalar("SELECT EXISTS(SELECT FROM grimoria.spell_reactions WHERE origin_cast_id=$1 AND character_id=$2 AND status IN ('pending','accepted') AND expires_at>now())")
            .bind(origin).bind(character).fetch_one(&mut *tx).await?;
        if exists {
            return Err(Problem::conflict(
                "È già aperta un’opportunità per questo personaggio e questo lancio.",
            ));
        }
    }
    let id = Uuid::new_v4();
    sqlx::query("INSERT INTO grimoria.spell_reactions
        (id,campaign_id,session_id,character_id,owner_epoch,initiator,trigger,spell,origin_cast_id,origin_revision,original_level,sheet_revision,turn_context,expires_at)
        VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,clock_timestamp()+interval '5 minutes')")
        .bind(id).bind(campaign).bind(session).bind(character).bind(owner.membership_epoch).bind(actor.account_id)
        .bind(trigger).bind(DbJson(spell)).bind(origin_cast_id).bind(origin_revision).bind(original)
        .bind(sheet.revision).bind(turn(combat.as_ref())).execute(&mut *tx).await?;
    notices::enqueue(
        &mut tx,
        campaign,
        Some(session),
        actor.account_id,
        sheet.account_id,
        Some(character),
        "spellReaction",
        id,
        &NoticePolicy {
            mode: "interactive".into(),
            ..Default::default()
        },
    )
    .await?;
    changed_for_character(&mut tx, campaign, sheet.account_id, "magic.changed").await?;
    let receipt = json!({"id":id,"revision":1,"status":"pending"});
    complete(&mut tx, campaign, &actor, &meta, &receipt).await?;
    tx.commit().await?;
    Ok(Json(receipt))
}

pub(super) async fn visible(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &GameActor,
    sheet: &LockedSheet,
    epoch: Uuid,
    session: Option<Uuid>,
) -> Result<Vec<Value>> {
    let combat = AbilityCombat::read(tx, campaign, sheet.character_id, actor, false).await?;
    // The full originating context is private to the Dungeon Master.
    Ok(sqlx::query_scalar("SELECT jsonb_build_object('id',r.id,'revision',r.revision,'trigger',r.trigger,'status',r.status,
        'spells',jsonb_build_array(jsonb_build_object('spell',r.spell,'name',local.summary->>'name')),
        'resolution',CASE WHEN $6 THEN r.result END)
        FROM grimoria.spell_reactions r
        JOIN grimoria.catalog_entry_details e ON (e.pack_id,e.version,e.entry_id,e.revision)=
            (r.spell->>'packId',r.spell->>'packVersion',r.spell->>'entryId',(r.spell->>'revision')::int)
        CROSS JOIN LATERAL grimoria.catalog_localized_entry(e.release_id,e.entry_id,
            COALESCE((SELECT language FROM grimoria.catalog_language_preferences WHERE account_id=$7),'it')) local
        WHERE r.campaign_id=$1 AND r.character_id=$2 AND r.owner_epoch=$3 AND r.session_id=$4
        AND ((r.status='pending' AND r.sheet_revision=$5 AND r.turn_context=$8) OR (r.status='accepted' AND $6))
        AND r.expires_at>now() AND grimoria.catalog_entry_visible($1,$7,$6,e.release_id,e.entry_id,e.visibility)
        AND NOT EXISTS (SELECT FROM grimoria.campaign_catalog_entries q WHERE q.campaign_id=$1 AND q.entry_id=e.entry_id
            AND NOT grimoria.catalog_entry_visible($1,$7,$6,q.release_id,q.entry_id,q.visibility))
        AND grimoria.magic_reaction_origin_open(r)
        ORDER BY r.expires_at,r.id")
        .bind(campaign).bind(sheet.character_id).bind(epoch).bind(session).bind(sheet.revision).bind(actor.is_dm)
        .bind(actor.account_id).bind(turn(combat.as_ref())).fetch_all(&mut **tx).await?)
}

pub(super) async fn check(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    sheet: &LockedSheet,
    id: Uuid,
    spell: &EntryRef,
    combat: Option<&AbilityCombat>,
) -> Result<()> {
    let r = row(tx, campaign, sheet.character_id, id).await?;
    if r.status != "pending"
        || !r.current
        || r.sheet_revision != sheet.revision
        || r.spell.0 != *spell
        || r.turn_context != turn(combat)
        || Some(r.session_id) != live_session(tx, campaign).await?
        || r.owner_epoch != owner_epoch(tx, campaign, sheet).await?
    {
        return Err(stale());
    }
    if let Some(origin) = r.origin_cast_id {
        if r.trigger == "magicMissile" {
            consequences::read(tx, campaign, origin, r.session_id).await?;
        }
        let alive:bool=sqlx::query_scalar("SELECT grimoria.magic_reaction_origin_open(r) FROM grimoria.spell_reactions r WHERE r.id=$1")
            .bind(id).fetch_one(&mut **tx).await?;
        if !alive {
            return Err(stale());
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn accept(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &GameActor,
    sheet: &LockedSheet,
    id: Uuid,
    choice: &Selection,
    plan: &preview::Preview,
    combat: Option<&AbilityCombat>,
    command: Uuid,
) -> Result<()> {
    // Preview checked membership, revision, boundary and origin under the same
    // transaction before the combat/resource adapters committed their payments.
    let r = row(tx, campaign, sheet.character_id, id).await?;
    let (resolver, _) = mechanic(tx, plan.release, &choice.spell, &r.trigger).await?;
    let mut outcome = json!({"resolver":resolver,"level":choice.level});
    let status = if resolver == "applySourceUntilOwnTurn" {
        use effects::timing::Duration;
        let duration = combat.map_or_else(
            || Duration::unanchored(sheet.character_id, 1),
            |c| c.until_next_start(sheet.character_id),
        );
        effects::apply_cast_effect(
            tx,
            actor,
            effects::CastEffect {
                campaign,
                character: sheet.character_id,
                source: &choice.spell,
                release: plan.release,
                session: r.session_id,
                command,
                duration: Some(duration),
                concentration: None,
                whole_target_inside: false,
            },
        )
        .await?;
        outcome["preventsMissiles"] = json!(r.trigger == "magicMissile");
        if r.trigger == "magicMissile"
            && let Some(origin) = r.origin_cast_id
        {
            sqlx::query(
                "INSERT INTO grimoria.magic_projectile_protections(cast_id,target_kind,target_id)
                VALUES($1,'character',$2) ON CONFLICT DO NOTHING",
            )
            .bind(origin)
            .bind(sheet.character_id)
            .execute(&mut **tx)
            .await?;
            crate::platform::events::changed_for_dms(tx, campaign, "magic.changed").await?;
        }
        "resolved"
    } else {
        let original = i32::from(r.original_level.ok_or_else(Problem::internal)?);
        if resolver == "interruptByLevelCheck" && i32::from(choice.level) >= original {
            outcome["interrupted"] = json!(true);
            interrupt(tx, campaign, actor, &r, command, false).await?;
            "resolved"
        } else {
            outcome["dc"] = json!(if resolver == "interruptByTargetSave" {
                plan.option
                    .save_dc
                    .ok_or_else(|| Problem::conflict("CD della fonte non disponibile."))?
            } else {
                10 + original
            });
            outcome["roll"] = json!(if resolver == "interruptByTargetSave" {
                "targetConstitutionSave"
            } else {
                "casterAbilityCheck"
            });
            "accepted"
        }
    };
    sqlx::query("UPDATE grimoria.spell_reactions SET status=$2,result=$3,revision=revision+1,expires_at=clock_timestamp()+interval '5 minutes' WHERE id=$1")
        .bind(id).bind(status).bind(outcome).execute(&mut **tx).await?;
    notices::retire(tx, campaign, sheet.account_id, "spellReaction", id, false).await?;
    Ok(())
}

pub(super) async fn allow_completion(tx: &mut Tx<'_>, id: Uuid) -> Result<()> {
    sqlx::query("UPDATE grimoria.spell_reactions SET status='expired',revision=revision+1 WHERE origin_cast_id=$1 AND status IN ('pending','accepted') AND expires_at<=now()").bind(id).execute(&mut **tx).await?;
    let pending:bool=sqlx::query_scalar("SELECT EXISTS(SELECT FROM grimoria.spell_reactions WHERE origin_cast_id=$1 AND status IN ('pending','accepted') AND expires_at>now())")
        .bind(id).fetch_one(&mut **tx).await?;
    if pending {
        Err(Problem::conflict(
            "Il Dungeon Master deve risolvere o ritirare l’opportunità pendente.",
        ))
    } else {
        Ok(())
    }
}

async fn answer(
    State(db): State<PgPool>,
    Path((campaign, character, id)): Path<(Uuid, Uuid, Uuid)>,
    headers: HeaderMap,
    Json(input): Json<Envelope<Answer>>,
) -> Result<Json<Value>> {
    let (mut tx, actor) = context(&db, &headers, campaign).await?;
    require_enrollment(&actor, input.expected_membership_epoch)?;
    require_session(&mut tx, campaign, Some(input.expected_session_id)).await?;
    concentration::lock(&mut tx, campaign).await?;
    let (sheet, _) = lock_sheets(&mut tx, campaign, character, &actor, None, true).await?;
    let meta = CommandMeta {
        protocol_version: input.protocol_version,
        command_id: input.command_id,
    };
    let (revision, kind) = match input.operation {
        Answer::Decline { revision } => (revision, "magic.reaction_declined"),
        Answer::Withdraw { revision } if actor.is_dm => (revision, "magic.reaction_withdrawn"),
        Answer::Resolve { revision, .. } if actor.is_dm => (revision, "magic.reaction_resolved"),
        _ => return Err(Problem::forbidden()),
    };
    if let Some(receipt) = reserve(
        &mut tx,
        campaign,
        &actor,
        &meta,
        kind,
        &(character, id, &input),
    )
    .await?
    {
        tx.commit().await?;
        return Ok(Json(receipt));
    }
    let r = row(&mut tx, campaign, character, id).await?;
    if r.session_id != input.expected_session_id
        || r.owner_epoch != owner_epoch(&mut tx, campaign, &sheet).await?
        || r.revision != revision
        || !r.current
        || sheet.revision != input.expected_revision
    {
        return Err(stale());
    }
    let mut result = r.result.clone().unwrap_or(Value::Null);
    let status = match input.operation {
        Answer::Decline { .. } if r.status == "pending" => "declined",
        Answer::Withdraw { .. } if r.status == "pending" || r.status == "accepted" => "withdrawn",
        Answer::Resolve {
            total: Some(total), ..
        } if r.status == "accepted" && (-100..=200).contains(&total) => {
            let dc = result["dc"].as_i64().ok_or_else(Problem::internal)?;
            let target_save = result["resolver"] == "interruptByTargetSave";
            let interrupted = if target_save {
                i64::from(total) < dc
            } else {
                i64::from(total) >= dc
            };
            if interrupted {
                interrupt(&mut tx, campaign, &actor, &r, meta.command_id, target_save).await?;
            }
            result["interrupted"] = json!(interrupted);
            result["total"] = json!(total);
            "resolved"
        }
        _ => return Err(stale()),
    };
    sqlx::query(
        "UPDATE grimoria.spell_reactions SET status=$2,revision=revision+1,result=$3 WHERE id=$1",
    )
    .bind(id)
    .bind(status)
    .bind(&result)
    .execute(&mut *tx)
    .await?;
    notices::retire(
        &mut tx,
        campaign,
        sheet.account_id,
        "spellReaction",
        id,
        false,
    )
    .await?;
    changed_for_character(&mut tx, campaign, sheet.account_id, "magic.changed").await?;
    let receipt = json!({"id":id,"revision":revision+1,"status":status,"result":result});
    complete(&mut tx, campaign, &actor, &meta, &receipt).await?;
    tx.commit().await?;
    Ok(Json(receipt))
}

async fn interrupt(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &GameActor,
    r: &Window,
    command: Uuid,
    retain_slot: bool,
) -> Result<()> {
    let Some(origin) = r.origin_cast_id else {
        return Ok(());
    };
    let (character,epoch,choice,snapshot,origin_status):(Uuid,Uuid,DbJson<Selection>,Value,String)=sqlx::query_as("SELECT character_id,membership_epoch,selection,preview,status FROM grimoria.magic_casts WHERE id=$1 AND campaign_id=$2 AND session_id=$3 AND revision=$4 AND status IN ('announced','casting') FOR UPDATE")
        .bind(origin).bind(campaign).bind(r.session_id).bind(r.origin_revision).fetch_optional(&mut **tx).await?.ok_or_else(stale)?;
    // A long spell holds concentration but has not spent its completion costs.
    let owner_id: Uuid = sqlx::query_scalar(
        "SELECT account_id FROM grimoria.characters WHERE campaign_id=$1 AND id=$2",
    )
    .bind(campaign)
    .bind(character)
    .fetch_one(&mut **tx)
    .await?;
    let owner = enroll(tx, campaign, owner_id, false).await?;
    if owner.membership_epoch != epoch {
        return Err(stale());
    }
    let (mut sheet, _) = lock_sheets(tx, campaign, character, &owner, None, true).await?;
    let slot = retain_slot && matches!(choice.mode, Mode::Slot | Mode::Pact);
    if slot && origin_status == "announced" {
        let pins = sheet_references(tx, campaign, owner.account_id, false, character).await?;
        let pools = resources::visible_pools(&sheet.state, &sheet.report, &pins);
        let id = choice.resource_id.ok_or_else(Problem::internal)?;
        resources::retain_cast_slot(
            &pools,
            &mut sheet.state,
            id,
            snapshot["temporarySlot"] == true,
        )?;
    }
    save(tx, campaign, character, Some(&sheet.state), None).await?;
    if let Some(id) = snapshot["concentrationAfter"]
        .as_str()
        .and_then(|v| Uuid::parse_str(v).ok())
    {
        concentration::finish(
            tx,
            actor,
            concentration::End {
                campaign,
                character,
                id,
                session: Some(r.session_id),
                command,
                reason: "interrupted",
                bump_caster: false,
            },
        )
        .await?;
    }
    sqlx::query("UPDATE grimoria.magic_casts SET status='interrupted',revision=revision+1,interrupted_by=$2,updated_at=clock_timestamp(),
        turn_cast=CASE WHEN $3 AND turn_cast IS NOT NULL THEN jsonb_set(turn_cast,'{slot}','false') ELSE turn_cast END WHERE id=$1")
        .bind(origin).bind(r.id).bind(slot).execute(&mut **tx).await?;
    sqlx::query("UPDATE grimoria.spell_reactions SET status='withdrawn',revision=revision+1 WHERE origin_cast_id=$1 AND id<>$2 AND status IN ('pending','accepted')")
        .bind(origin).bind(r.id).execute(&mut **tx).await?;
    changed_for_character(tx, campaign, owner_id, "character.sheet_changed").await?;
    changed_for_character(tx, campaign, owner_id, "magic.changed").await?;
    record_event(
        tx,
        campaign,
        actor,
        GameEvent {
            kind: "magic.interrupted",
            session_id: Some(r.session_id),
            character_id: Some(character),
            command_id: Some(command),
            before: json!({"intentId":origin,"status":origin_status}),
            after: json!({"intentId":origin,"status":"interrupted","slotRetained":slot}),
            disclosure: None,
        },
    )
    .await?;
    Ok(())
}

pub(super) async fn notify_cast(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    session: Option<Uuid>,
    actor: &GameActor,
    character: Uuid,
    id: Uuid,
) -> Result<()> {
    let recipients:Vec<Uuid>=sqlx::query_scalar("SELECT m.account_id FROM grimoria.memberships m JOIN grimoria.accounts a ON a.id=m.account_id AND NOT a.suspended
        WHERE m.campaign_id=$1 AND m.role='dm' AND m.revoked_at IS NULL AND NOT EXISTS(SELECT FROM grimoria.notifications n WHERE n.campaign_id=$1 AND n.recipient_id=m.account_id AND n.recipient_joined_at=m.joined_at AND n.target_kind='magicCast' AND n.target_id=$2)")
        .bind(campaign).bind(id).fetch_all(&mut **tx).await?;
    for recipient in recipients {
        notices::enqueue(
            tx,
            campaign,
            session,
            actor.account_id,
            recipient,
            Some(character),
            "magicCast",
            id,
            &NoticePolicy::default(),
        )
        .await?;
    }
    Ok(())
}

pub(super) async fn fail(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    sheet: &LockedSheet,
    id: Uuid,
) -> Result<()> {
    let count=sqlx::query("UPDATE grimoria.spell_reactions SET status='resolved',revision=revision+1,result=$4 WHERE campaign_id=$1 AND character_id=$2 AND id=$3 AND status='pending'")
        .bind(campaign).bind(sheet.character_id).bind(id).bind(json!({"castingFailed":true,"interrupted":false})).execute(&mut **tx).await?;
    if count.rows_affected() != 1 {
        return Err(stale());
    }
    notices::retire(tx, campaign, sheet.account_id, "spellReaction", id, false).await
}
