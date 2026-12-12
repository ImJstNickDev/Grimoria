use super::{
    LockedSheet, PrivateState, changed_for_character, lock_sheets, read_private,
    resources::{entry_reference, same_reference},
    rest_rules::{Choice, RestKind, feature_data::acquired_feature_data, traits},
    save,
};
use crate::platform::{
    Problem, Result,
    builder::storage::{SheetReference, sheet_references},
    combat::AbilityCombat,
    game::{GameActor, GameEvent, Tx, enroll, record_event},
};
use grimoria_compendium::builder::EntryRef;
use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

#[derive(Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::platform) enum RollKind {
    AbilityCheck,
    SavingThrow,
    AttackRoll,
}

#[derive(Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Targets {
    #[serde(rename = "self")]
    SelfOnly,
    SelfOrVisibleCreature,
}

#[derive(Deserialize)]
struct Source {
    target: String,
}

#[derive(Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
enum Definition {
    Pool {
        version: u8,
        count: usize,
        roll_kinds: Vec<RollKind>,
        targets: Targets,
        limit: String,
        recovery: String,
    },
    IncreasePool {
        version: u8,
        source: Source,
        count: usize,
    },
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Pool {
    source: EntryRef,
    results: Vec<u8>,
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged, deny_unknown_fields)]
pub(in crate::platform) enum Turn {
    Encounter { encounter: Uuid, visit: i32 },
    Table { session: Uuid, boundary: Uuid },
}

struct Plan<'a> {
    pin: &'a SheetReference,
    count: usize,
    kinds: Vec<RollKind>,
    targets: Targets,
    legacy: bool,
    legacy_results: bool,
}

impl Plan<'_> {
    fn turn_key(&self) -> String {
        format!("{}/{}", self.pin.pack_id, self.pin.entry_id)
    }

    fn used(&self, state: &PrivateState, turn: Turn) -> bool {
        state.d20_substitution_turns.get(&self.turn_key()) == Some(&turn)
            || state.d20_substitution_turns.get(&self.pin.entry_id) == Some(&turn)
    }

    fn allows(&self, source: Uuid, roller: Uuid, kind: RollKind) -> bool {
        self.kinds.contains(&kind)
            && (source == roller || self.targets == Targets::SelfOrVisibleCreature)
    }

    fn results<'a>(&self, state: &'a PrivateState) -> &'a [u8] {
        if let Some(pool) = state
            .d20_substitution
            .iter()
            .find(|row| same_reference(self.pin, &row.source))
        {
            &pool.results
        } else if self.legacy || self.legacy_results {
            &state.portent
        } else {
            &[]
        }
    }
}

async fn plans<'a>(
    tx: &mut Tx<'_>,
    sheet: &LockedSheet,
    references: &'a [SheetReference],
) -> Result<Vec<Plan<'a>>> {
    let legacy = traits::portent(sheet, references);
    let declarations =
        acquired_feature_data(tx, &sheet.report, references, "d20Substitution").await?;
    let mut plans = Vec::new();
    let mut upgrades = Vec::new();
    for (pin, data) in declarations {
        match serde_json::from_value(data) {
            Ok(Definition::Pool {
                version: 1,
                count,
                roll_kinds,
                targets,
                limit,
                recovery,
            }) if (1..=3).contains(&count)
                && !roll_kinds.is_empty()
                && limit == "oncePerTurn"
                && recovery == "longRest" =>
            {
                plans.push(Plan {
                    pin,
                    count,
                    kinds: roll_kinds,
                    targets,
                    legacy: legacy.is_some_and(|(_, source)| {
                        source.release_id == pin.release_id && source.entry_id == pin.entry_id
                    }),
                    legacy_results: false,
                });
            }
            Ok(Definition::IncreasePool {
                version: 1,
                source,
                count,
            }) if (2..=3).contains(&count) => {
                upgrades.push((pin, source.target, count));
            }
            _ => {}
        }
    }
    for (pin, target, count) in upgrades {
        let bound: Option<(Uuid, i32)> = sqlx::query_as(
            "SELECT e.release_id,e.revision FROM grimoria.catalog_relations link
             JOIN grimoria.catalog_entries e ON (e.release_id,e.entry_id)=(link.target_release_id,link.target_entry_id)
             WHERE (link.release_id,link.entry_id,link.kind)=($1,$2,'/d20Substitution/source/target')
             AND e.entry_id=$3")
            .bind(pin.release_id).bind(&pin.entry_id)
            .bind(&target)
            .fetch_optional(&mut **tx).await?;
        if let Some((release, revision)) = bound
            && let Some(plan) = plans.iter_mut().find(|plan| {
                plan.pin.release_id == release
                    && plan.pin.revision == revision
                    && plan.pin.entry_id == target
            })
        {
            plan.count = plan.count.max(count);
        }
    }
    if let Some((count, pin)) = legacy {
        let current = plans
            .iter_mut()
            .filter(|plan| plan.pin.pack_id == pin.pack_id && plan.pin.entry_id == pin.entry_id)
            .max_by_key(|plan| plan.pin.revision);
        if let Some(current) = current {
            let release = current.pin.release_id;
            current.legacy_results = !current.legacy;
            plans.retain(|plan| {
                plan.pin.pack_id != pin.pack_id
                    || plan.pin.entry_id != pin.entry_id
                    || plan.pin.release_id == release
            });
        } else {
            plans.push(Plan {
                pin,
                count,
                legacy: true,
                legacy_results: false,
                targets: Targets::SelfOrVisibleCreature,
                kinds: vec![
                    RollKind::AbilityCheck,
                    RollKind::SavingThrow,
                    RollKind::AttackRoll,
                ],
            });
        }
    } else if legacy.is_none() {
        // Historical rolls were unlabelled. A single acquired replacement of
        // that official feature may spend them until the next long rest.
        let mut upgraded = plans
            .iter_mut()
            .filter(|plan| traits::historical_portent_identity(plan.pin));
        if let Some(plan) = upgraded.next()
            && upgraded.next().is_none()
        {
            plan.legacy_results = true;
        }
    }
    Ok(plans)
}

pub(super) async fn rest_choices(
    tx: &mut Tx<'_>,
    kind: RestKind,
    sheet: &LockedSheet,
    references: &[SheetReference],
    pending: &mut Vec<Choice>,
) -> Result<()> {
    if kind != RestKind::Long {
        return Ok(());
    }
    let legacy = traits::portent(sheet, references);
    for plan in plans(tx, sheet, references).await? {
        let source = entry_reference(plan.pin);
        if plan.legacy {
            if legacy.is_some_and(|(count, _)| count == plan.count) {
                continue;
            }
            pending.retain(|choice| !matches!(choice,Choice::RecordPortent { source: old, .. } if old == &source));
        } else if plan.legacy_results {
            pending.retain(|choice| {
                !matches!(choice, Choice::RecordPortent { source: old, .. }
                    if old.pack_id == source.pack_id && old.entry_id == source.entry_id)
            });
        }
        pending.push(Choice::RecordD20Substitution {
            count: plan.count,
            source,
            name: plan.pin.name.clone(),
        });
    }
    Ok(())
}

pub(super) async fn can_record(
    tx: &mut Tx<'_>,
    sheet: &LockedSheet,
    references: &[SheetReference],
    source: &EntryRef,
    count: usize,
) -> Result<bool> {
    Ok(plans(tx, sheet, references)
        .await?
        .iter()
        .any(|plan| plan.count == count && same_reference(plan.pin, source)))
}

pub(super) fn record(
    private: &mut PrivateState,
    source: EntryRef,
    count: usize,
    results: Vec<u8>,
) -> Result<()> {
    if results.len() != count || !results.iter().all(|result| (1..=20).contains(result)) {
        return Err(Problem::bad("Registra tutti i risultati naturali dei d20."));
    }
    private
        .d20_substitution
        .retain(|pool| pool.source != source);
    private.d20_substitution.push(Pool { source, results });
    Ok(())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct PoolView {
    source: EntryRef,
    name: String,
    results: Vec<u8>,
}

pub(super) async fn owner_view(
    tx: &mut Tx<'_>,
    sheet: &LockedSheet,
    references: &[SheetReference],
    state: &PrivateState,
) -> Result<Vec<PoolView>> {
    let already_visible = traits::portent(sheet, references).is_some();
    Ok(plans(tx, sheet, references)
        .await?
        .iter()
        .filter_map(|plan| {
            let pool = state
                .d20_substitution
                .iter()
                .find(|pool| same_reference(plan.pin, &pool.source));
            if pool.is_none()
                && !(plan.legacy_results && !already_visible && !state.portent.is_empty())
            {
                return None;
            }
            Some(PoolView {
                source: entry_reference(plan.pin),
                name: plan.pin.name.clone(),
                results: plan.results(state).to_vec(),
            })
        })
        .collect())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::platform) struct Candidate {
    character_id: Uuid,
    name: String,
    revision: i32,
    turn: Turn,
    pool: PoolView,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(in crate::platform) struct Selection {
    pub character_id: Uuid,
    pub source: EntryRef,
    pub pool_index: usize,
    pub expected_source_revision: i32,
    pub expected_session_id: Uuid,
    pub expected_turn: Turn,
    pub holder_chose: bool,
    pub before_roll: bool,
    pub sees_roller: bool,
}

async fn turn(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    session: Uuid,
    actor: &GameActor,
    character: Uuid,
    lock: bool,
) -> Result<Option<Turn>> {
    if !actor.is_dm {
        return Err(Problem::forbidden());
    }
    let owner: Option<Uuid> = sqlx::query_scalar(
        "SELECT c.account_id FROM grimoria.characters c
         JOIN grimoria.memberships m ON (m.campaign_id,m.account_id)=(c.campaign_id,c.account_id)
         JOIN grimoria.accounts a ON a.id=c.account_id
         WHERE (c.campaign_id,c.id)=($1,$2) AND c.status='active'
         AND m.role='player' AND m.revoked_at IS NULL AND NOT a.suspended",
    )
    .bind(campaign)
    .bind(character)
    .fetch_optional(&mut **tx)
    .await?;
    let Some(owner) = owner else { return Ok(None) };
    let owner = enroll(tx, campaign, owner, false).await?;
    let combat = AbilityCombat::read(tx, campaign, character, &owner, lock).await?;
    if let Some((encounter, visit)) = combat
        .filter(|combat| combat.live_boundary(session))
        .and_then(|combat| combat.casting_boundary())
    {
        return Ok(Some(Turn::Encounter { encounter, visit }));
    }
    Ok(table_turn(tx, campaign, session, lock)
        .await?
        .and_then(|state| {
            state
                .boundary
                .map(|boundary| Turn::Table { session, boundary })
        }))
}

const TABLE_TURN: &str = "narrative.table_turn.attested";

#[derive(Serialize)]
pub(in crate::platform) struct TableTurn {
    pub session: Uuid,
    pub boundary: Option<Uuid>,
}

pub(in crate::platform) async fn table_turn(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    session: Uuid,
    lock: bool,
) -> Result<Option<TableTurn>> {
    if lock {
        sqlx::query("SELECT pg_advisory_xact_lock_shared(hashtextextended($1,58))")
            .bind(campaign.to_string())
            .execute(&mut **tx)
            .await?;
        sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,85039))")
            .bind(session.to_string())
            .execute(&mut **tx)
            .await?;
    }
    let active: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT FROM grimoria.combat_encounters WHERE campaign_id=$1 AND ended_at IS NULL)",
    )
    .bind(campaign)
    .fetch_one(&mut **tx)
    .await?;
    if active {
        return Ok(None);
    }
    let boundary = sqlx::query_scalar(
        "SELECT id FROM grimoria.game_events WHERE campaign_id=$1 AND session_id=$2 AND kind=$3
         AND occurred_at > COALESCE((SELECT max(ended_at) FROM grimoria.combat_encounters
               WHERE campaign_id=$1 AND session_id=$2),'-infinity'::timestamptz)
         ORDER BY occurred_at DESC,id DESC LIMIT 1",
    )
    .bind(campaign)
    .bind(session)
    .bind(TABLE_TURN)
    .fetch_optional(&mut **tx)
    .await?;
    Ok(Some(TableTurn { session, boundary }))
}

pub(in crate::platform) async fn advance_table_turn(
    tx: &mut Tx<'_>,
    actor: &GameActor,
    campaign: Uuid,
    session: Uuid,
    previous: Option<Uuid>,
    command: Uuid,
) -> Result<TableTurn> {
    let current = table_turn(tx, campaign, session, true)
        .await?
        .filter(|state| state.boundary == previous)
        .ok_or_else(|| {
            Problem::conflict("Il turno al tavolo è cambiato oppure è attivo un incontro.")
        })?;
    let boundary = record_event(
        tx,
        campaign,
        actor,
        GameEvent {
            kind: TABLE_TURN,
            session_id: Some(session),
            character_id: None,
            command_id: Some(command),
            before: json!({"boundary":current.boundary}),
            after: json!({"_dmDetails":true}),
            disclosure: None,
        },
    )
    .await?;
    Ok(TableTurn {
        session,
        boundary: Some(boundary),
    })
}

pub(in crate::platform) struct Opportunity {
    pub campaign: Uuid,
    pub session: Uuid,
    pub roller: Uuid,
    pub roll: Uuid,
    pub kind: RollKind,
}

pub(in crate::platform) async fn candidates(
    tx: &mut Tx<'_>,
    actor: &GameActor,
    opportunity: &Opportunity,
) -> Result<Vec<Candidate>> {
    let Opportunity {
        campaign,
        session,
        roller,
        kind,
        ..
    } = *opportunity;
    let characters: Vec<(Uuid,String)> = sqlx::query_as(
        "SELECT c.id,c.name FROM grimoria.characters c JOIN grimoria.character_runtime_state s ON (s.campaign_id,s.character_id)=(c.campaign_id,c.id)
         JOIN grimoria.memberships m ON (m.campaign_id,m.account_id)=(c.campaign_id,c.account_id)
         JOIN grimoria.accounts a ON a.id=c.account_id
         WHERE c.campaign_id=$1 AND c.status='active' AND m.role='player' AND m.revoked_at IS NULL
           AND NOT a.suspended AND (jsonb_array_length(coalesce(s.state->'portent','[]'))>0
                OR jsonb_array_length(coalesce(s.state->'d20Substitution','[]'))>0)
         ORDER BY c.name,c.id")
        .bind(campaign).fetch_all(&mut **tx).await?;
    let mut applicable = Vec::new();
    for (id, name) in characters {
        let Some(turn) = turn(tx, campaign, session, actor, id, false).await? else {
            continue;
        };
        let (sheet, _) = lock_sheets(tx, campaign, id, actor, None, false).await?;
        if !sheet.playable(tx).await?.playable() {
            continue;
        }
        let private = read_private(tx, id).await?;
        let refs = sheet_references(tx, campaign, sheet.account_id, false, id).await?;
        for plan in plans(tx, &sheet, &refs).await? {
            let results = plan.results(&private);
            if plan.allows(id, roller, kind) && !results.is_empty() && !plan.used(&private, turn) {
                applicable.push(Candidate {
                    character_id: id,
                    name: name.clone(),
                    revision: sheet.revision,
                    turn,
                    pool: PoolView {
                        source: entry_reference(plan.pin),
                        name: plan.pin.name.clone(),
                        results: results.to_vec(),
                    },
                });
            }
        }
    }
    Ok(applicable)
}

pub(in crate::platform) async fn lock_turn(
    tx: &mut Tx<'_>,
    actor: &GameActor,
    campaign: Uuid,
    session: Uuid,
    character: Uuid,
) -> Result<Option<Turn>> {
    turn(tx, campaign, session, actor, character, true).await
}

pub(in crate::platform) async fn consume(
    tx: &mut Tx<'_>,
    actor: &GameActor,
    opportunity: &Opportunity,
    input: &Selection,
    turn: Turn,
    command: Uuid,
) -> Result<u8> {
    let Opportunity {
        campaign,
        session,
        roller,
        roll,
        kind,
    } = *opportunity;
    if input.expected_session_id != session || input.expected_turn != turn {
        return Err(Problem::conflict("Il turno o la sessione sono cambiati."));
    }
    if !input.holder_chose
        || !input.before_roll
        || input.character_id != roller && !input.sees_roller
    {
        return Err(Problem::bad(
            "Conferma la scelta del titolare prima del tiro e la visibilità del personaggio.",
        ));
    }
    let (sheet, _) = lock_sheets(tx, campaign, input.character_id, actor, None, true).await?;
    if sheet.revision != input.expected_source_revision || !sheet.playable(tx).await?.playable() {
        return Err(Problem::conflict("La scheda del titolare è cambiata."));
    }
    enroll(tx, campaign, sheet.account_id, false).await?;
    let refs = sheet_references(tx, campaign, sheet.account_id, false, sheet.character_id).await?;
    let plans = plans(tx, &sheet, &refs).await?;
    let plan = plans
        .iter()
        .find(|plan| same_reference(plan.pin, &input.source))
        .filter(|plan| plan.allows(sheet.character_id, roller, kind))
        .ok_or_else(Problem::missing)?;
    let mut private = read_private(tx, sheet.character_id).await?;
    if plan.used(&private, turn) {
        return Err(Problem::conflict(
            "Questa fonte ha già sostituito un d20 nel turno in corso.",
        ));
    }
    let natural = *plan
        .results(&private)
        .get(input.pool_index)
        .filter(|result| (1..=20).contains(*result))
        .ok_or_else(|| Problem::conflict("Il d20 selezionato non è più disponibile."))?;
    if let Some(pool) = private
        .d20_substitution
        .iter_mut()
        .find(|pool| pool.source == input.source)
    {
        pool.results.remove(input.pool_index);
    } else {
        private.portent.remove(input.pool_index);
    }
    private.d20_substitution_turns.insert(plan.turn_key(), turn);
    save(tx, campaign, sheet.character_id, None, Some(&private)).await?;
    record_event(
        tx,
        campaign,
        actor,
        GameEvent {
            kind: "character.d20_substituted",
            session_id: Some(session),
            character_id: Some(sheet.character_id),
            command_id: Some(command),
            before: json!(null),
            after: json!({"_dmDetails":{
            "rollId":roll,"source":input.source,"natural":natural,"roller":roller,
            "holderChose":true,"beforeRoll":true,"seesRoller":input.sees_roller}}),
            disclosure: None,
        },
    )
    .await?;
    changed_for_character(tx, campaign, sheet.account_id, "character.sheet_changed").await?;
    Ok(natural)
}
