//! The item is the caster. The character anchors the turn and receives the spell.
use super::*;
use crate::platform::{events, game::effects};
use effects::timing::{Anchor, Boundary};

mod turns;
mod view;
pub(super) use turns::after_wielder_cast;
pub(in crate::platform) use turns::{ItemTurn, sentient_suspend, sentient_turn};
use view::{projection, view};

const PATH: &str = "/api/v1/campaigns/{campaign}/characters/{character}/magic/sentient";
const MARKER: &str = "sentientCasting";

pub(super) fn routes() -> Router<PgPool> {
    Router::new().route(PATH, get(view).post(commit))
}

#[derive(Clone, Copy, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
enum Trigger {
    TurnStart,
    AfterWielderCast,
    WhileControllingWielder,
}

#[derive(Clone, Copy, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
enum Audience {
    Dm,
    Wielder,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct Definition {
    trigger: Trigger,
    audience: Audience,
    concentration: bool,
    #[serde(default)]
    once_per_dawn: bool,
    #[serde(default)]
    ends_at_turn_end: bool,
    #[serde(default)]
    requires_equipped: bool,
    save_dc: Option<i32>,
    condition: Option<ConditionTarget>,
    instruction_word_limit: Option<u16>,
    #[serde(default)]
    end_events: Vec<EndCause>,
}

#[derive(Clone, Deserialize, Serialize)]
struct ConditionTarget {
    target: String,
}

#[derive(Clone, Copy, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
enum EndCause {
    InstructionCompleted,
    DamageByCasterOrAlly,
    ConcentrationLost,
    Dispelled,
}

impl EndCause {
    fn token(self) -> &'static str {
        match self {
            Self::InstructionCompleted => "instructionCompleted",
            Self::DamageByCasterOrAlly => "damageByCasterOrAlly",
            Self::ConcentrationLost => "concentrationLost",
            Self::Dispelled => "dispelled",
        }
    }
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Command {
    protocol_version: u32,
    command_id: Uuid,
    expected_revision: i32,
    expected_session_id: Option<Uuid>,
    expected_membership_epoch: Uuid,
    operation: Operation,
}

#[derive(Deserialize, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
enum Operation {
    Cast {
        item_id: Uuid,
        ability: u8,
        expected_item_revision: i32,
    },
    Resolve {
        cast_id: Uuid,
        cast_revision: i32,
        physical_total: Option<i32>,
        instruction: String,
    },
    RequestSave {
        cast_id: Uuid,
        cast_revision: i32,
    },
    End {
        cast_id: Uuid,
        cast_revision: i32,
        expected_turn: Option<AbilityTurn>,
        cause: Option<EndCause>,
    },
    Resume {
        cast_id: Uuid,
        cast_revision: i32,
        expected_turn: AbilityTurn,
    },
    Elapse {
        cast_id: Uuid,
        cast_revision: i32,
        rounds: u32,
    },
    Dawn {
        item_id: Uuid,
        expected_item_revision: i32,
        occurrence: u32,
    },
    Control {
        item_id: Uuid,
        expected_item_revision: i32,
        physical_total: i32,
        expected_turn: Option<AbilityTurn>,
    },
}

#[derive(sqlx::FromRow)]
struct Spell {
    release_id: Uuid,
    entry_id: String,
    pack_id: String,
    version: String,
    revision: i32,
    data: Value,
    name: String,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct Cast {
    item_id: Uuid,
    ability: u8,
    source: EntryRef,
    item_name: String,
    spell: EntryRef,
    spell_name: String,
    save_ability: Option<String>,
    roll_id: Option<Uuid>,
    duration_spec: Value,
    definition: Definition,
    operational: bool,
    condition: Option<ConditionPin>,
    parent_cast: Option<Uuid>,
    state: Lifecycle,
    clock: Option<Duration>,
    start: Option<i32>,
    start_encounter: Option<Uuid>,
    end: Option<i32>,
    dismiss: bool,
    outcome: Option<Outcome>,
    end_reason: Option<String>,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct ConditionPin {
    reference: EntryRef,
    release: Uuid,
}

#[derive(Clone, Copy, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
enum Lifecycle {
    Scheduled,
    PendingSave,
    Active,
    Ended,
    Cancelled,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct Outcome {
    physical_total: i32,
    succeeded: bool,
    instruction: String,
}

#[derive(sqlx::FromRow)]
struct Row {
    id: Uuid,
    character_id: Uuid,
    session_id: Option<Uuid>,
    revision: i32,
    membership_epoch: Uuid,
    encounter_id: Option<Uuid>,
    spell_release_id: Uuid,
    cast: DbJson<Cast>,
}

enum LinkedEffect {
    Unlinked,
    Ended,
    Active(Option<Duration>),
}

impl Row {
    async fn linked_effect(&self, tx: &mut Tx<'_>) -> Result<LinkedEffect> {
        if self.cast.state != Lifecycle::Active
            || (!self.cast.operational && self.cast.condition.is_none())
            || self.cast.definition.audience != Audience::Wielder
        {
            return Ok(LinkedEffect::Unlinked);
        }
        let value: Option<Option<Value>> = sqlx::query_scalar(
            "SELECT effect.row FROM grimoria.magic_cast_effects f
            JOIN grimoria.character_sheets s ON s.character_id=f.character_id
            LEFT JOIN LATERAL (SELECT row FROM jsonb_array_elements(s.state->'effects') row
              WHERE row->>'id'=f.effect_id::text) effect ON true WHERE f.cast_id=$1",
        )
        .bind(self.id)
        .fetch_optional(&mut **tx)
        .await?;
        match value {
            None => Ok(LinkedEffect::Unlinked),
            Some(None) => Ok(LinkedEffect::Ended),
            Some(Some(effect)) => Ok(LinkedEffect::Active(
                serde_json::from_value(effect["duration"].clone())
                    .map_err(|_| Problem::internal())?,
            )),
        }
    }

    fn sync_linked_clock(&mut self, clock: Option<Duration>) -> bool {
        let encounter = clock
            .as_ref()
            .and_then(|clock| clock.counting().then_some(clock.encounter_id));
        let changed = self.cast.clock != clock || self.encounter_id != encounter;
        self.cast.clock = clock;
        self.encounter_id = encounter;
        changed
    }
}

const ROW: &str = "id,character_id,session_id,revision,membership_epoch,encounter_id,spell_release_id,preview->'sentientCasting' AS cast";

fn spell_ref(spell: &Spell) -> EntryRef {
    EntryRef {
        entry_id: spell.entry_id.clone(),
        pack_id: spell.pack_id.clone(),
        pack_version: spell.version.clone(),
        revision: spell.revision,
    }
}

fn controls(item: &inventory::Item, character: Uuid) -> bool {
    item.runtime["attuned"] == true
        && item.runtime["sentientControl"]["wielderId"] == json!(character)
        && item.runtime["sentientControl"]["checkSucceeded"] == false
}

pub(in crate::platform::game) fn requires_control(item: &inventory::Item) -> bool {
    item.definition
        .pointer("/mechanics/data/sentientControl")
        .is_some()
}

pub(in crate::platform::game) fn wielder_controls_item(
    item: &inventory::Item,
    character: Uuid,
) -> bool {
    item.runtime["attuned"] == true
        && item.runtime["sentientControl"]["wielderId"] == json!(character)
        && item.runtime["sentientControl"]["checkSucceeded"] == true
}

pub(in crate::platform::game) fn prevents_voluntary_detuning(
    item: &inventory::Item,
    character: Uuid,
) -> bool {
    requires_control(item) && controls(item, character)
}

async fn item(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    character: Uuid,
    id: Uuid,
) -> Result<Option<inventory::Item>> {
    Ok(sqlx::query_as("SELECT id,character_id,deposit_id,quantity,revision,definition,runtime,secrets,acquired_at
        FROM grimoria.inventory_items WHERE campaign_id=$1 AND character_id=$2 AND id=$3 AND quantity=1 FOR UPDATE")
        .bind(campaign).bind(character).bind(id).fetch_optional(&mut **tx).await?)
}

fn definition(item: &inventory::Item, ability: u8) -> Result<Definition> {
    let data = &item.definition["mechanics"]["data"][MARKER][usize::from(ability)];
    serde_json::from_value(data.clone()).map_err(|_| Problem::missing())
}

fn available(
    item: &inventory::Item,
    character: Uuid,
    ability: u8,
    definition: &Definition,
) -> bool {
    item.runtime["attuned"] == true
        && (!definition.requires_equipped || item.runtime["equipped"] == true)
        && (!definition.once_per_dawn || item.runtime["sentientSpent"][ability.to_string()] != true)
        && (definition.trigger != Trigger::WhileControllingWielder || controls(item, character))
}

async fn spell(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &GameActor,
    item: &inventory::Item,
    ability: u8,
) -> Result<(EntryRef, Spell)> {
    let source =
        resources::read_reference(&item.definition["reference"]).ok_or_else(Problem::missing)?;
    let release = item
        .definition
        .pointer("/mechanics/releaseId")
        .and_then(Value::as_str)
        .and_then(|id| Uuid::parse_str(id).ok())
        .ok_or_else(Problem::missing)?;
    if !inventory::definition_visible(tx, campaign, actor, item).await? {
        return Err(Problem::missing());
    }
    let path = format!("/sentientCasting/{ability}/target");
    let spell = sqlx::query_as("SELECT sp.release_id,sp.entry_id,sp.pack_id,sp.version,sp.revision,
        sp.entry->'data' AS data,localized.summary->>'name' AS name
        FROM grimoria.catalog_relations r JOIN grimoria.catalog_entry_details sp
          ON (sp.release_id,sp.entry_id)=(r.target_release_id,r.target_entry_id)
        CROSS JOIN LATERAL grimoria.catalog_localized_entry(sp.release_id,sp.entry_id,
            COALESCE((SELECT language FROM grimoria.catalog_language_preferences WHERE account_id=$4),'it')) localized
        WHERE r.release_id=$1 AND r.entry_id=$2 AND r.kind=$3 AND sp.kind='spell'
          AND grimoria.catalog_entry_visible($5,$4,true,sp.release_id,sp.entry_id,sp.visibility)")
        .bind(release).bind(&source.entry_id).bind(path).bind(actor.account_id).bind(campaign)
        .fetch_optional(&mut **tx).await?.ok_or_else(Problem::missing)?;
    Ok((source, spell))
}

async fn condition_pin(
    tx: &mut Tx<'_>,
    item: &inventory::Item,
    path: String,
    entry: &str,
) -> Result<ConditionPin> {
    let source =
        resources::read_reference(&item.definition["reference"]).ok_or_else(Problem::missing)?;
    let release = item
        .definition
        .pointer("/mechanics/releaseId")
        .and_then(Value::as_str)
        .and_then(|id| Uuid::parse_str(id).ok())
        .ok_or_else(Problem::missing)?;
    let (release, pack_id, pack_version, revision) = sqlx::query_as("SELECT e.release_id,e.pack_id,e.version,e.revision
        FROM grimoria.catalog_relations r JOIN grimoria.catalog_entry_details e
          ON (e.release_id,e.entry_id)=(r.target_release_id,r.target_entry_id)
        WHERE r.release_id=$1 AND r.entry_id=$2 AND r.kind=$3 AND e.entry_id=$4 AND e.kind='condition'")
        .bind(release).bind(source.entry_id).bind(path).bind(entry).fetch_optional(&mut **tx).await?
        .ok_or_else(Problem::missing)?;
    Ok(ConditionPin {
        reference: EntryRef {
            entry_id: entry.to_owned(),
            pack_id,
            pack_version,
            revision,
        },
        release,
    })
}

async fn save_runtime(tx: &mut Tx<'_>, campaign: Uuid, item: &inventory::Item) -> Result<()> {
    sqlx::query("UPDATE grimoria.inventory_items SET runtime=$3,revision=revision+1 WHERE campaign_id=$1 AND id=$2")
        .bind(campaign).bind(item.id).bind(&item.runtime).execute(&mut **tx).await?;
    Ok(())
}

async fn save_cast(tx: &mut Tx<'_>, row: &mut Row) -> Result<()> {
    let status = match row.cast.state {
        Lifecycle::Scheduled | Lifecycle::PendingSave => "prepared",
        Lifecycle::Active => "confirmed",
        Lifecycle::Ended => "resolved",
        Lifecycle::Cancelled => "cancelled",
    };
    row.revision = sqlx::query_scalar(
        "UPDATE grimoria.magic_casts SET status=$2,revision=revision+1,
        updated_at=clock_timestamp(),preview=jsonb_set(preview,'{sentientCasting}',$3),
        turn_number=$4,encounter_id=$5 WHERE id=$1 RETURNING revision",
    )
    .bind(row.id)
    .bind(status)
    .bind(&row.cast)
    .bind(row.cast.start)
    .bind(row.encounter_id)
    .fetch_one(&mut **tx)
    .await?;
    Ok(())
}

async fn ledger(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    session: Option<Uuid>,
    actor: &GameActor,
    character: Uuid,
    command: Uuid,
    kind: &'static str,
    mut detail: Value,
) -> Result<()> {
    detail["_dmDetails"] = json!(true);
    // Character-scoped events carry an owner projection. The item decision is private.
    detail["wielderId"] = json!(character);
    record_event(
        tx,
        campaign,
        actor,
        GameEvent {
            kind,
            session_id: session,
            character_id: None,
            command_id: Some(command),
            before: Value::Null,
            after: detail,
            disclosure: None,
        },
    )
    .await?;
    events::changed_for_dms(tx, campaign, "magic.changed").await
}

struct Intent {
    campaign: Uuid,
    character: Uuid,
    session: Option<Uuid>,
    epoch: Uuid,
    encounter: Option<Uuid>,
    parent: Option<Uuid>,
    ability: u8,
}

async fn insert(
    tx: &mut Tx<'_>,
    actor: &GameActor,
    item: &inventory::Item,
    intent: Intent,
    definition: Definition,
) -> Result<Row> {
    let (source, spell) = spell(tx, intent.campaign, actor, item, intent.ability).await?;
    let reference = spell_ref(&spell);
    let level = spell.data["level"].as_u64().ok_or_else(Problem::internal)?;
    let mut duration = grimoria_compendium::magic::duration_at(&spell.data, level as u8)
        .0
        .clone();
    if !definition.concentration
        && let Some(ends) = duration["endsOn"].as_array_mut()
    {
        ends.retain(|ending| ending != "concentration-lost");
    }
    let item_name = inventory::view_item(tx, intent.campaign, actor, item).await?["name"]
        .as_str()
        .unwrap_or("Oggetto")
        .to_owned();
    let condition = if let Some(condition) = &definition.condition {
        Some(
            condition_pin(
                tx,
                item,
                format!("/sentientCasting/{}/condition/target", intent.ability),
                &condition.target,
            )
            .await?,
        )
    } else {
        None
    };
    let cast = DbJson(Cast {
        item_id: item.id,
        ability: intent.ability,
        source: source.clone(),
        item_name,
        spell: reference.clone(),
        spell_name: spell.name,
        save_ability: spell.data["save"]["ability"].as_str().map(str::to_owned),
        roll_id: None,
        duration_spec: duration,
        operational: effects::cast_source_operational(&reference, &spell.data),
        condition,
        parent_cast: intent.parent,
        state: if definition.trigger == Trigger::TurnStart {
            Lifecycle::Scheduled
        } else {
            Lifecycle::PendingSave
        },
        definition,
        clock: None,
        start: None,
        start_encounter: intent.encounter,
        end: None,
        dismiss: false,
        outcome: None,
        end_reason: None,
    });
    let id = Uuid::new_v4();
    sqlx::query("INSERT INTO grimoria.magic_casts(id,campaign_id,character_id,session_id,membership_epoch,status,selection,preview,spell_release_id,encounter_id)
        VALUES($1,$2,$3,$4,$5,'prepared',$6,jsonb_build_object('sentientCasting',$7::jsonb),$8,$9)")
        .bind(id).bind(intent.campaign).bind(intent.character).bind(intent.session).bind(intent.epoch)
        .bind(json!({"spell":reference,"source":source,"mode":"item","level":level,"targets":[{"kind":"self"}],"itemId":item.id}))
        .bind(&cast).bind(spell.release_id).bind(intent.encounter).execute(&mut **tx).await?;
    Ok(Row {
        id,
        character_id: intent.character,
        session_id: intent.session,
        revision: 1,
        membership_epoch: intent.epoch,
        encounter_id: intent.encounter,
        spell_release_id: spell.release_id,
        cast,
    })
}

struct Action<'a> {
    campaign: Uuid,
    session: Option<Uuid>,
    actor: &'a GameActor,
    command: Uuid,
}

async fn start_item_concentration(
    tx: &mut Tx<'_>,
    action: &Action<'_>,
    row: &Row,
    turn: Option<i32>,
) -> Result<()> {
    if !row.cast.definition.concentration {
        return Ok(());
    }
    let query = format!("SELECT {ROW} FROM grimoria.magic_casts WHERE campaign_id=$1 AND id<>$3
        AND (status='confirmed' OR (status='prepared' AND preview #>> '{{sentientCasting,state}}'='pendingSave'))
        AND preview #>> '{{sentientCasting,itemId}}'=$2
        AND preview #> '{{sentientCasting,definition,concentration}}'='true'::jsonb FOR UPDATE");
    let previous: Vec<Row> = sqlx::query_as(AssertSqlSafe(query))
        .bind(action.campaign)
        .bind(row.cast.item_id.to_string())
        .bind(row.id)
        .fetch_all(&mut **tx)
        .await?;
    for mut prior in previous {
        if prior.cast.state == Lifecycle::PendingSave {
            prior.cast.state = Lifecycle::Cancelled;
            prior.cast.end_reason = Some("concentrationReplaced".to_owned());
            save_cast(tx, &mut prior).await?;
        } else {
            end(tx, action, &mut prior, "concentrationReplaced", turn).await?;
        }
    }
    Ok(())
}

async fn activate(
    tx: &mut Tx<'_>,
    action: &Action<'_>,
    row: &mut Row,
    clock: Option<Duration>,
    turn: Option<i32>,
) -> Result<()> {
    if row.cast.definition.save_dc.is_none() {
        start_item_concentration(tx, action, row, turn).await?;
    }
    let cast = &mut row.cast.0;
    let triggered = cast.state == Lifecycle::PendingSave && cast.definition.save_dc.is_some();
    cast.state = Lifecycle::Active;
    cast.start = cast.start.or(turn);
    cast.clock = clock.or_else(|| {
        concentration::rounds(&cast.duration_spec)
            .map(|rounds| Duration::unanchored(row.character_id, rounds))
    });
    if (cast.operational || cast.condition.is_some())
        && cast.definition.audience == Audience::Wielder
        && let Some(session) = action.session
    {
        save(tx, action.campaign, row.character_id, None, None).await?;
        let (source, release) = cast
            .condition
            .as_ref()
            .map_or((&cast.spell, row.spell_release_id), |condition| {
                (&condition.reference, condition.release)
            });
        effects::apply_item_cast_effect(
            tx,
            action.actor,
            effects::CastEffect {
                campaign: action.campaign,
                character: row.character_id,
                source,
                release,
                session,
                command: action.command,
                duration: cast.clock.clone(),
                concentration: None,
                whole_target_inside: false,
            },
            row.id,
            None,
        )
        .await?;
        sqlx::query("INSERT INTO grimoria.magic_cast_effects(cast_id,character_id,effect_id) VALUES($1,$2,$1)")
            .bind(row.id).bind(row.character_id).execute(&mut **tx).await?;
    }
    save_cast(tx, row).await?;
    ledger(
        tx,
        action.campaign,
        action.session,
        action.actor,
        row.character_id,
        action.command,
        if triggered {
            "magic.sentient_resolved"
        } else {
            "magic.sentient_cast"
        },
        json!({"castId":row.id,"itemId":row.cast.item_id,"source":row.cast.source,"turn":turn}),
    )
    .await?;
    notify_wielder(tx, action, row).await
}

async fn notify_wielder(tx: &mut Tx<'_>, action: &Action<'_>, row: &Row) -> Result<()> {
    if row.cast.definition.audience == Audience::Wielder {
        let owner = sqlx::query_scalar(
            "SELECT account_id FROM grimoria.characters WHERE campaign_id=$1 AND id=$2",
        )
        .bind(action.campaign)
        .bind(row.character_id)
        .fetch_one(&mut **tx)
        .await?;
        events::changed_for(tx, action.campaign, owner, "magic.changed").await?;
    }
    Ok(())
}

async fn read_cast(
    tx: &mut Tx<'_>,
    action: &Action<'_>,
    character: Uuid,
    id: Uuid,
    epoch: Uuid,
) -> Result<Row> {
    let query = format!(
        "SELECT {ROW} FROM grimoria.magic_casts WHERE campaign_id=$1 AND character_id=$2
        AND id=$3 AND membership_epoch=$4 AND preview ? 'sentientCasting'
        AND (session_id IS NOT DISTINCT FROM $5 OR status='confirmed') FOR UPDATE"
    );
    let mut row: Row = sqlx::query_as(AssertSqlSafe(query))
        .bind(action.campaign)
        .bind(character)
        .bind(id)
        .bind(epoch)
        .bind(action.session)
        .fetch_optional(&mut **tx)
        .await?
        .ok_or_else(Problem::missing)?;
    match row.linked_effect(tx).await? {
        LinkedEffect::Unlinked => (),
        LinkedEffect::Active(clock) => {
            row.sync_linked_clock(clock);
        }
        LinkedEffect::Ended => return Err(stale()),
    }
    Ok(row)
}

fn cast_clock(cast: &Cast, character: Uuid, combat: Option<&AbilityCombat>) -> Option<Duration> {
    let rounds = concentration::rounds(&cast.duration_spec)?;
    combat
        .filter(|combat| combat.own_cast_round().is_some())
        .map(|combat| combat.duration(character, rounds))
}

async fn update_clock(
    tx: &mut Tx<'_>,
    action: &Action<'_>,
    row: &mut Row,
    clock: Duration,
    kind: &'static str,
) -> Result<()> {
    if let Some(session) = action.session.or(row.session_id) {
        effects::sync_item_cast_duration(
            tx,
            action.actor,
            action.campaign,
            row.character_id,
            session,
            action.command,
            row.id,
            clock.clone(),
            kind,
        )
        .await?;
    }
    row.cast.clock = Some(clock);
    save_cast(tx, row).await?;
    notify_wielder(tx, action, row).await
}

async fn spend(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    item: &mut inventory::Item,
    ability: u8,
    rule: &Definition,
) -> Result<()> {
    if rule.once_per_dawn {
        item.runtime["sentientSpent"][ability.to_string()] = json!(true);
        save_runtime(tx, campaign, item).await?;
    }
    Ok(())
}

async fn end(
    tx: &mut Tx<'_>,
    action: &Action<'_>,
    row: &mut Row,
    reason: &str,
    turn: Option<i32>,
) -> Result<()> {
    row.cast.state = Lifecycle::Ended;
    row.cast.end_reason = Some(reason.to_owned());
    row.cast.end = turn;
    if (row.cast.operational || row.cast.condition.is_some())
        && row.cast.definition.audience == Audience::Wielder
    {
        effects::end_item_cast(
            tx,
            action.actor,
            action.campaign,
            row.character_id,
            action.session.or(row.session_id),
            action.command,
            row.id,
            turn.is_some() && matches!(reason, "dismissed" | "elapsed"),
        )
        .await?;
    }
    save_cast(tx, row).await?;
    ledger(
        tx,
        action.campaign,
        action.session,
        action.actor,
        row.character_id,
        action.command,
        "magic.sentient_ended",
        json!({"castId":row.id,"reason":reason,"turn":turn}),
    )
    .await?;
    notify_wielder(tx, action, row).await
}

async fn roll_total(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    character: Uuid,
    roll: Uuid,
) -> Result<Option<i32>> {
    Ok(sqlx::query_scalar(
        "SELECT total FROM grimoria.narrative_roll_targets
        WHERE campaign_id=$1 AND character_id=$2 AND roll_id=$3 AND status='answered'",
    )
    .bind(campaign)
    .bind(character)
    .bind(roll)
    .fetch_optional(&mut **tx)
    .await?
    .flatten())
}

async fn commit(
    State(pool): State<PgPool>,
    Path((campaign, character)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
    Json(input): Json<Command>,
) -> Result<Json<Value>> {
    let (mut tx, actor) = context(&pool, &headers, campaign).await?;
    if !actor.is_dm {
        return Err(Problem::forbidden());
    }
    require_enrollment(&actor, input.expected_membership_epoch)?;
    let session =
        crate::platform::game::require_session(&mut tx, campaign, input.expected_session_id)
            .await?;
    concentration::lock(&mut tx, campaign).await?;
    inventory::lock_campaign(&mut tx, campaign, false).await?;
    let mut combat = AbilityCombat::read(&mut tx, campaign, character, &actor, true).await?;
    let (sheet, _) = lock_sheets(&mut tx, campaign, character, &actor, None, true).await?;
    let access = sheet.playable(&mut tx).await?;
    if !access.active || !access.alive {
        return Err(Problem::forbidden());
    }
    let epoch = owner_epoch(&mut tx, campaign, &sheet).await?;
    let meta = CommandMeta {
        protocol_version: input.protocol_version,
        command_id: input.command_id,
    };
    let action = Action {
        campaign,
        session,
        actor: &actor,
        command: meta.command_id,
    };
    if let Some(receipt) = reserve(
        &mut tx,
        campaign,
        &actor,
        &meta,
        "magic.sentient",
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
    let detail = match &input.operation {
        Operation::Cast {
            item_id,
            ability,
            expected_item_revision,
        } => {
            let mut item = item(&mut tx, campaign, character, *item_id)
                .await?
                .ok_or_else(Problem::missing)?;
            if item.revision != *expected_item_revision {
                return Err(stale());
            }
            let definition = definition(&item, *ability)?;
            if definition.trigger == Trigger::AfterWielderCast
                || !available(&item, character, *ability, &definition)
            {
                return Err(Problem::conflict(
                    "Il lancio dell’oggetto non è disponibile.",
                ));
            }
            let encounter = combat.as_ref().map(AbilityCombat::encounter_id);
            let scheduled = definition.trigger == Trigger::TurnStart;
            if scheduled && encounter.is_none() {
                return Err(Problem::conflict(
                    "Il lancio inizia al prossimo turno del portatore in un incontro.",
                ));
            }
            let same = sqlx::query_scalar::<_, bool>("SELECT EXISTS(SELECT FROM grimoria.magic_casts
                WHERE campaign_id=$1 AND character_id=$2 AND session_id IS NOT DISTINCT FROM $3 AND status='prepared'
                    AND encounter_id IS NOT DISTINCT FROM $6
                    AND (preview #>> '{sentientCasting,itemId}',preview #>> '{sentientCasting,ability}')=($4,$5))")
                .bind(campaign).bind(character).bind(session).bind(item_id.to_string()).bind(ability.to_string()).bind(encounter)
                .fetch_one(&mut *tx).await?;
            if same {
                return Err(stale());
            }
            let mut row = insert(
                &mut tx,
                &actor,
                &item,
                Intent {
                    campaign,
                    character,
                    session,
                    epoch,
                    encounter,
                    parent: None,
                    ability: *ability,
                },
                definition,
            )
            .await?;
            if !scheduled {
                spend(&mut tx, campaign, &mut item, *ability, &row.cast.definition).await?;
                if row.cast.definition.save_dc.is_some() {
                    row.cast.start = combat
                        .as_ref()
                        .and_then(AbilityCombat::casting_boundary)
                        .map(|v| v.1);
                    start_item_concentration(&mut tx, &action, &row, row.cast.start).await?;
                    save_cast(&mut tx, &mut row).await?;
                    ledger(
                        &mut tx,
                        campaign,
                        session,
                        &actor,
                        character,
                        meta.command_id,
                        "magic.sentient_cast",
                        json!({"castId":row.id,"itemId":item_id,"turn":row.cast.start}),
                    )
                    .await?;
                } else {
                    let clock = cast_clock(&row.cast, character, combat.as_ref());
                    let turn = combat
                        .as_ref()
                        .and_then(AbilityCombat::casting_boundary)
                        .map(|v| v.1);
                    activate(&mut tx, &action, &mut row, clock, turn).await?;
                }
            }
            projection(&row, true)
        }
        Operation::RequestSave {
            cast_id,
            cast_revision,
        } => {
            let mut row = read_cast(&mut tx, &action, character, *cast_id, epoch).await?;
            if row.revision != *cast_revision
                || row.cast.state != Lifecycle::PendingSave
                || row.cast.roll_id.is_some()
            {
                return Err(stale());
            }
            let Some((dc, ability)) = row
                .cast
                .definition
                .save_dc
                .zip(row.cast.save_ability.as_deref())
            else {
                return Err(stale());
            };
            row.cast.roll_id = Some(
                crate::platform::narrative_rolls::request_item_save(
                    &mut tx, campaign, &actor, character, ability, dc,
                )
                .await?,
            );
            save_cast(&mut tx, &mut row).await?;
            projection(&row, true)
        }
        Operation::Resolve {
            cast_id,
            cast_revision,
            physical_total,
            instruction,
        } => {
            let mut row = read_cast(&mut tx, &action, character, *cast_id, epoch).await?;
            if row.revision != *cast_revision || row.cast.state != Lifecycle::PendingSave {
                return Err(stale());
            }
            if row.cast.definition.trigger == Trigger::WhileControllingWielder {
                let item = item(&mut tx, campaign, character, row.cast.item_id)
                    .await?
                    .ok_or_else(stale)?;
                if !controls(&item, character) {
                    return Err(stale());
                }
            }
            let dc = row.cast.definition.save_dc.ok_or_else(stale)?;
            let instruction = instruction.trim();
            let total = match (row.cast.roll_id, physical_total) {
                (Some(roll), None) => roll_total(&mut tx, campaign, character, roll)
                    .await?
                    .ok_or_else(stale)?,
                (None, Some(total)) => *total,
                _ => return Err(stale()),
            };
            if !(-1000..=1000).contains(&total)
                || instruction.is_empty()
                || instruction.chars().count() > 600
                || row
                    .cast
                    .definition
                    .instruction_word_limit
                    .is_some_and(|limit| {
                        instruction.split_whitespace().count() > usize::from(limit)
                    })
            {
                return Err(Problem::bad(
                    "Controlla il totale fisico e l’istruzione dell’oggetto.",
                ));
            }
            let succeeded = total >= dc;
            row.cast.outcome = Some(Outcome {
                physical_total: total,
                succeeded,
                instruction: instruction.to_owned(),
            });
            if succeeded {
                row.cast.state = Lifecycle::Ended;
                row.cast.end_reason = Some("saveSucceeded".to_owned());
                save_cast(&mut tx, &mut row).await?;
                ledger(
                    &mut tx,
                    campaign,
                    session,
                    &actor,
                    character,
                    meta.command_id,
                    "magic.sentient_resolved",
                    json!({"castId":row.id,"itemId":row.cast.item_id,"outcome":row.cast.outcome}),
                )
                .await?;
                notify_wielder(&mut tx, &action, &row).await?;
            } else {
                let clock = cast_clock(&row.cast, character, combat.as_ref());
                let turn = combat
                    .as_ref()
                    .and_then(AbilityCombat::casting_boundary)
                    .map(|v| v.1);
                activate(&mut tx, &action, &mut row, clock, turn).await?;
            }
            projection(&row, true)
        }
        Operation::End {
            cast_id,
            cast_revision,
            expected_turn,
            cause,
        } => {
            let mut row = read_cast(&mut tx, &action, character, *cast_id, epoch).await?;
            if row.revision != *cast_revision {
                return Err(stale());
            }
            match row.cast.state {
                Lifecycle::Scheduled | Lifecycle::PendingSave => {
                    row.cast.state = Lifecycle::Cancelled;
                    save_cast(&mut tx, &mut row).await?;
                }
                Lifecycle::Active if *cause == Some(EndCause::Dispelled) => {
                    end(
                        &mut tx,
                        &action,
                        &mut row,
                        EndCause::Dispelled.token(),
                        None,
                    )
                    .await?;
                }
                Lifecycle::Active if row.cast.definition.ends_at_turn_end && cause.is_none() => {
                    let Some(combat) = combat.as_ref().filter(|combat| {
                        Some(combat.turn()) == *expected_turn && combat.own_cast_round().is_some()
                    }) else {
                        return Err(Problem::conflict(
                            "Registra la cessazione durante il turno effettivo del portatore.",
                        ));
                    };
                    if row.encounter_id != Some(combat.encounter_id()) || row.cast.dismiss {
                        return Err(stale());
                    }
                    row.cast.dismiss = true;
                    save_cast(&mut tx, &mut row).await?;
                }
                Lifecycle::Active => {
                    let cause = cause
                        .filter(|cause| {
                            row.cast.definition.end_events.contains(cause)
                                || *cause == EndCause::Dispelled
                                || *cause == EndCause::ConcentrationLost
                                    && row.cast.definition.concentration
                        })
                        .ok_or_else(|| {
                            Problem::bad("Indica la causa prevista per terminare il lancio.")
                        })?;
                    end(&mut tx, &action, &mut row, cause.token(), None).await?;
                }
                Lifecycle::Ended | Lifecycle::Cancelled => return Err(stale()),
            }
            projection(&row, true)
        }
        Operation::Resume {
            cast_id,
            cast_revision,
            expected_turn,
        } => {
            let mut row = read_cast(&mut tx, &action, character, *cast_id, epoch).await?;
            let combat = combat
                .as_ref()
                .filter(|combat| combat.turn() == *expected_turn)
                .ok_or_else(stale)?;
            if row.revision != *cast_revision || row.cast.state != Lifecycle::Active {
                return Err(stale());
            }
            let mut clock = row.cast.clock.clone().ok_or_else(stale)?;
            combat.resume_cast_duration(&mut clock, character)?;
            row.encounter_id = Some(combat.encounter_id());
            update_clock(
                &mut tx,
                &action,
                &mut row,
                clock,
                "character.effect_resumed",
            )
            .await?;
            ledger(
                &mut tx,
                campaign,
                session,
                &actor,
                character,
                meta.command_id,
                "magic.sentient_resumed",
                json!({"castId":row.id,"encounterId":row.encounter_id}),
            )
            .await?;
            projection(&row, true)
        }
        Operation::Elapse {
            cast_id,
            cast_revision,
            rounds,
        } => {
            let mut row = read_cast(&mut tx, &action, character, *cast_id, epoch).await?;
            if row.revision != *cast_revision
                || row.cast.state != Lifecycle::Active
                || combat
                    .as_ref()
                    .and_then(AbilityCombat::casting_boundary)
                    .is_some()
            {
                return Err(stale());
            }
            let mut clock = row.cast.clock.clone().ok_or_else(stale)?;
            if clock.elapse_suspended(*rounds)? {
                row.cast.clock = Some(clock);
                end(&mut tx, &action, &mut row, "elapsed", None).await?;
            } else {
                update_clock(
                    &mut tx,
                    &action,
                    &mut row,
                    clock,
                    "character.effect_elapsed",
                )
                .await?;
            }
            ledger(
                &mut tx,
                campaign,
                session,
                &actor,
                character,
                meta.command_id,
                "magic.sentient_elapsed",
                json!({"castId":row.id,"rounds":rounds}),
            )
            .await?;
            projection(&row, true)
        }
        Operation::Dawn {
            item_id,
            expected_item_revision,
            occurrence,
        } => {
            let mut item = item(&mut tx, campaign, character, *item_id)
                .await?
                .ok_or_else(Problem::missing)?;
            let current = item.runtime["sentientDawn"].as_u64().unwrap_or(0);
            let abilities = &item.definition["mechanics"]["data"][MARKER];
            if item.revision != *expected_item_revision
                || u64::from(*occurrence) <= current
                || !resources::rows(abilities).any(|ability| ability["oncePerDawn"] == true)
            {
                return Err(stale());
            }
            item.runtime["sentientSpent"] = json!({});
            item.runtime["sentientDawn"] = json!(occurrence);
            save_runtime(&mut tx, campaign, &item).await?;
            ledger(
                &mut tx,
                campaign,
                session,
                &actor,
                character,
                meta.command_id,
                "magic.sentient_dawn",
                json!({"itemId":item_id,"occurrence":occurrence}),
            )
            .await?;
            json!({"itemId":item_id,"itemRevision":item.revision+1,"dawnOccurrence":occurrence})
        }
        Operation::Control {
            item_id,
            expected_item_revision,
            physical_total,
            expected_turn,
        } => {
            let mut item = item(&mut tx, campaign, character, *item_id)
                .await?
                .ok_or_else(Problem::missing)?;
            if item.revision != *expected_item_revision
                || item.runtime["attuned"] != true
                || item.runtime["sentientControl"]["wielderId"] == json!(character)
            {
                return Err(stale());
            }
            let dc = item
                .definition
                .pointer("/mechanics/data/sentientControl/saveDc")
                .and_then(Value::as_i64)
                .ok_or_else(Problem::missing)?;
            if !(-1000..=1000).contains(physical_total) {
                return Err(Problem::bad(
                    "Controlla il totale fisico del tiro salvezza.",
                ));
            }
            if combat.as_ref().map(AbilityCombat::turn) != *expected_turn {
                return Err(stale());
            }
            let cost = if let Some(combat) = combat
                .as_mut()
                .filter(|combat| combat.casting_boundary().is_some())
            {
                combat
                    .spell_payment(&mut tx, campaign, &actor, "action", None, true)
                    .await?
            } else {
                Value::Null
            };
            let control = json!({"wielderId":character,"checkSucceeded":i64::from(*physical_total)>=dc,
                "physicalTotal":physical_total,"saveDc":dc});
            if control["checkSucceeded"] == false
                && let Some(condition) = item
                    .definition
                    .pointer("/mechanics/data/sentientControl/condition/target")
                    .and_then(Value::as_str)
            {
                let session = session.ok_or_else(|| {
                    Problem::conflict("Apri la sessione per registrare la condizione.")
                })?;
                let condition = condition_pin(
                    &mut tx,
                    &item,
                    "/sentientControl/condition/target".to_owned(),
                    condition,
                )
                .await?;
                save(&mut tx, campaign, character, None, None).await?;
                effects::apply_item_cast_effect(
                    &mut tx,
                    &actor,
                    effects::CastEffect {
                        campaign,
                        character,
                        source: &condition.reference,
                        release: condition.release,
                        session,
                        command: meta.command_id,
                        duration: None,
                        concentration: None,
                        whole_target_inside: false,
                    },
                    Uuid::new_v4(),
                    Some(item.id),
                )
                .await?;
            }
            item.runtime["sentientControl"] = control.clone();
            save_runtime(&mut tx, campaign, &item).await?;
            ledger(
                &mut tx,
                campaign,
                session,
                &actor,
                character,
                meta.command_id,
                "magic.sentient_control",
                json!({"itemId":item_id,"control":control,"action":cost}),
            )
            .await?;
            json!({"itemId":item_id,"itemRevision":item.revision+1,"control":control})
        }
    };
    let receipt = json!({"commandId":meta.command_id,"result":detail});
    complete(&mut tx, campaign, &actor, &meta, &receipt).await?;
    tx.commit().await?;
    Ok(Json(receipt))
}
