use std::collections::{BTreeMap, BTreeSet};

use axum::{
    Json, Router,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    routing::{get, post},
};
use serde::Serialize;
use serde_json::{Value, json};
use sqlx::{AssertSqlSafe, PgPool};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};
use uuid::Uuid;

use super::{
    CommandMeta, GameActor, GameEvent, Tx, begin_mechanics, changed_for_character, complete,
    equipment,
    policy::{self, CharacterAccess},
    record_event, require_enrollment, reserve,
};
use crate::platform::{Problem, Result, options::require_module_tx, people::PersonView};

mod command;
mod deposit;
pub(in crate::platform::game) mod identification;
mod item;
pub(in crate::platform) mod object_form;
mod offer;
mod package;
mod reward;
mod secret;
pub(in crate::platform::game) mod shape;
mod wallet;

pub(in crate::platform) use item::{Field, Item, items, owned};
pub(in crate::platform) use reward::{
    InventoryReward, grant_narrative_reward, validate_reward_references,
};
pub(in crate::platform) use secret::{definition_visible, has_property_access, view_item};

pub(in crate::platform::game) use wallet::{
    Coins, catalog_currency_matches, catalog_denomination, catalog_price,
};

pub(super) fn routes() -> Router<PgPool> {
    Router::new()
        .route(
            "/api/v1/campaigns/{campaign}/characters/{character}/inventory",
            get(view).post(command::commit),
        )
        .route(
            "/api/v1/campaigns/{campaign}/characters/{character}/inventory/preflight",
            post(command::preflight),
        )
}

/// Serialize inventory writes within the campaign independently of other
/// campaigns. Take after the enrollment lease and before any sheet row locks.
pub(in crate::platform) async fn lock_campaign(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    write: bool,
) -> Result<()> {
    let sql = if write {
        "SELECT pg_advisory_xact_lock(hashtextextended($1, 34781))"
    } else {
        "SELECT pg_advisory_xact_lock_shared(hashtextextended($1, 34781))"
    };
    sqlx::query(sql)
        .bind(campaign.to_string())
        .execute(&mut **tx)
        .await?;
    Ok(())
}

/// The lifecycle command holds the character sheet lock and advances its revision.
/// Preserve the physical equipment, charges, identification and every other instance field.
pub(in crate::platform) async fn end_attunements_on_death(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    character: Uuid,
    owner: Uuid,
) -> Result<()> {
    let changed = sqlx::query(
        "UPDATE grimoria.inventory_items
         SET runtime=jsonb_set(runtime - 'attunementGateOverride' - 'sentientControl','{attuned}','false'), revision=revision+1
         WHERE campaign_id=$1 AND character_id=$2 AND quantity>0 AND runtime @> '{\"attuned\":true}'",
    ).bind(campaign).bind(character).execute(&mut **tx).await?;
    if changed.rows_affected() > 0 {
        changed_for_character(tx, campaign, owner, "inventory.changed").await?;
    }
    Ok(())
}

#[derive(sqlx::FromRow)]
pub(in crate::platform) struct Sheet {
    pub id: Uuid,
    pub account_id: Uuid,
    pub active: bool,
    pub alive: bool,
    pub revision: i32,
    pub state: Value,
    pub build: Value,
    pub report: Value,
    pub mode: String,
    joined_at: OffsetDateTime,
    eligible: bool,
}

impl Sheet {
    fn access(&self) -> CharacterAccess {
        CharacterAccess {
            id: self.id,
            account_id: self.account_id,
            active: self.active,
            alive: self.alive,
        }
    }
}

const SHEET_SELECT: &str =
    "SELECT c.id,c.account_id,c.status='active' AS active,COALESCE(l.death_state='alive',true) AS alive,
            s.revision,s.state,s.build,COALESCE(s.evaluation,'{}'::jsonb) AS report,s.mode,m.joined_at,
            (m.role='player' AND m.revoked_at IS NULL AND NOT a.suspended
             AND c.status='active' AND COALESCE(l.death_state='alive',true)) AS eligible
     FROM grimoria.characters c
     JOIN grimoria.character_sheets s ON (s.campaign_id,s.character_id)=(c.campaign_id,c.id)
     JOIN grimoria.memberships m ON (m.campaign_id,m.account_id)=(c.campaign_id,c.account_id)
     JOIN grimoria.accounts a ON a.id=c.account_id
     LEFT JOIN grimoria.character_sheet_lifecycle l ON l.character_id=c.id";

pub(in crate::platform::game) async fn sheet(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    character: Uuid,
    actor: &GameActor,
) -> Result<Sheet> {
    sqlx::query_as(AssertSqlSafe(format!(
        "{SHEET_SELECT} WHERE c.campaign_id=$1 AND c.id=$2 AND ($3 OR c.account_id=$4)"
    )))
    .bind(campaign)
    .bind(character)
    .bind(actor.is_dm)
    .bind(actor.account_id)
    .fetch_optional(&mut **tx)
    .await?
    .ok_or_else(Problem::missing)
}

async fn lock_sheets(tx: &mut Tx<'_>, campaign: Uuid, characters: &[Uuid]) -> Result<Vec<Sheet>> {
    // A concurrent suspension can already hold the account lock before locking
    // this campaign. Fail fast rather than reversing that lock order.
    sqlx::query_as(AssertSqlSafe(format!(
        "{SHEET_SELECT} WHERE c.campaign_id=$1 AND c.id=ANY($2)
         ORDER BY c.id FOR UPDATE OF c,s FOR SHARE OF a NOWAIT"
    )))
    .bind(campaign)
    .bind(characters)
    .fetch_all(&mut **tx)
    .await
    .map_err(|error| {
        if error
            .as_database_error()
            .and_then(|db| db.code())
            .as_deref()
            == Some("55P03")
        {
            Problem::conflict("L’accesso di un partecipante è in aggiornamento. Riprova.")
        } else {
            error.into()
        }
    })
}

fn target(sheets: &[Sheet], character: Uuid) -> Result<&Sheet> {
    sheets
        .iter()
        .find(|sheet| sheet.id == character)
        .ok_or_else(Problem::missing)
}

fn target_mut(sheets: &mut [Sheet], character: Uuid) -> Result<&mut Sheet> {
    sheets
        .iter_mut()
        .find(|sheet| sheet.id == character)
        .ok_or_else(Problem::missing)
}

fn require_recipients(sheets: &[Sheet], characters: &[Uuid]) -> Result<()> {
    if characters
        .iter()
        .all(|id| target(sheets, *id).is_ok_and(|sheet| sheet.eligible))
    {
        return Ok(());
    }
    Err(Problem::conflict(
        "Uno dei destinatari non è più disponibile.",
    ))
}

fn validate_ids(ids: &[Uuid]) -> Result<()> {
    if ids.is_empty()
        || ids.len() > 100
        || ids.contains(&Uuid::nil())
        || ids.iter().collect::<BTreeSet<_>>().len() != ids.len()
    {
        return Err(Problem::bad("Seleziona da 1 a 100 destinatari distinti."));
    }
    Ok(())
}

fn quantity(value: i64) -> Result<()> {
    if !(1..=wallet::MAX_TOTAL).contains(&value) {
        return Err(Problem::bad("Indica una quantità intera positiva."));
    }
    Ok(())
}

fn check_revision(expected: i32, current: i32) -> Result<()> {
    if expected != current {
        return Err(Problem::new(
            StatusCode::CONFLICT,
            "revision_conflict",
            "L’inventario è cambiato. Aggiorna i dati e riprova.",
        ));
    }
    Ok(())
}

#[derive(sqlx::FromRow)]
struct RecipientRow {
    character: Uuid,
    account: Uuid,
    token: Uuid,
}

async fn target_rows(tx: &mut Tx<'_>, campaign: Uuid) -> Result<Vec<RecipientRow>> {
    Ok(sqlx::query_as(
        "SELECT c.id AS character, c.account_id AS account,
                grimoria.character_reveal_target(c.reveal_target_id,m.joined_at) AS token
         FROM grimoria.characters c
         JOIN grimoria.character_sheets s ON (s.campaign_id,s.character_id)=(c.campaign_id,c.id)
         JOIN grimoria.memberships m ON (m.campaign_id,m.account_id)=(c.campaign_id,c.account_id)
         JOIN grimoria.accounts a ON a.id=c.account_id AND NOT a.suspended
         LEFT JOIN grimoria.character_sheet_lifecycle l ON l.character_id=c.id
         WHERE c.campaign_id=$1 AND c.status='active' AND m.role='player'
           AND m.revoked_at IS NULL AND COALESCE(l.death_state='alive',true)",
    )
    .bind(campaign)
    .fetch_all(&mut **tx)
    .await?)
}

fn resolve(rows: &[RecipientRow], token: Uuid) -> Result<Uuid> {
    rows.iter()
        .find(|row| row.token == token)
        .map(|row| row.character)
        .ok_or_else(Problem::missing)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Recipient {
    id: Uuid,
    name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    character_id: Option<Uuid>,
}

async fn people(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &GameActor,
    rows: &[RecipientRow],
) -> Result<(Vec<Recipient>, BTreeMap<Uuid, String>)> {
    let people = sqlx::query_as::<_, PersonView>(include_str!("../../people/project.sql"))
        .bind(campaign)
        .bind(actor.account_id)
        .fetch_all(&mut **tx)
        .await?;
    let mut recipients = Vec::new();
    let mut names = BTreeMap::new();
    for row in rows {
        if let Some(person) = people
            .iter()
            .find(|person| person.account_id == row.account)
        {
            names.insert(row.character, person.display_name.clone());
            if actor.is_dm || actor.account_id != row.account {
                recipients.push(Recipient {
                    id: row.token,
                    name: person.display_name.clone(),
                    character_id: actor.is_dm.then_some(row.character),
                });
            }
        }
    }
    recipients.sort_by(|first, second| {
        first
            .name
            .cmp(&second.name)
            .then_with(|| first.id.cmp(&second.id))
    });
    Ok((recipients, names))
}

fn timestamp(value: OffsetDateTime) -> Result<String> {
    value.format(&Rfc3339).map_err(|_| Problem::internal())
}

#[derive(sqlx::FromRow)]
struct LedgerRow {
    id: Uuid,
    kind: String,
    occurred_at: OffsetDateTime,
    command_id: Option<Uuid>,
    before_state: Value,
    after_state: Value,
}

async fn ledger(tx: &mut Tx<'_>, campaign: Uuid, character: Uuid) -> Result<Vec<Value>> {
    let rows: Vec<LedgerRow> = sqlx::query_as(
        "SELECT id,kind,occurred_at,command_id,before_state,after_state FROM grimoria.game_events
         WHERE campaign_id=$1 AND character_id=$2 AND kind LIKE 'inventory.wallet_%'
         ORDER BY occurred_at DESC,id DESC LIMIT 100",
    )
    .bind(campaign)
    .bind(character)
    .fetch_all(&mut **tx)
    .await?;
    rows.into_iter().map(|row| Ok(json!({
        "eventId":row.id,"commandId":row.command_id,"kind":row.kind,"occurredAt":timestamp(row.occurred_at)?,
        "reason":row.after_state["reason"],"before":row.before_state["wallet"],
        "after":row.after_state["wallet"],"amount":row.after_state["amount"],
    }))).collect()
}

async fn view(
    State(pool): State<PgPool>,
    Path((campaign, character)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
) -> Result<Json<Value>> {
    let (mut tx, actor) = begin_mechanics(&pool, &headers, campaign).await?;
    require_module_tx(&mut tx, campaign, "character-builder").await?;
    sheet(&mut tx, campaign, character, &actor).await?;
    lock_campaign(&mut tx, campaign, false).await?;
    let sheets = lock_sheets(&mut tx, campaign, &[character]).await?;
    let sheet = target(&sheets, character)?;
    let permissions = policy::effective(&mut tx, campaign, &actor, &sheet.access()).await?;
    equipment::seed(&mut tx, campaign, character, &sheet.state, &sheet.build).await?;
    let owned = items(&mut tx, campaign, character).await?;
    let can_record_spellbook = command::can_record_spellbook(&actor, sheet, &permissions);
    let projected = equipment::item_views(
        &mut tx,
        campaign,
        &actor,
        sheet,
        owned,
        can_record_spellbook,
    )
    .await?;
    let rows = target_rows(&mut tx, campaign).await?;
    let (recipients, names) = people(&mut tx, campaign, &actor, &rows).await?;
    let offers = offer::list(&mut tx, campaign, &actor, sheet, &names).await?;
    let deposits = deposit::list(&mut tx, campaign, &actor, sheet).await?;
    let identified = secret::identified(&mut tx, campaign, &actor, sheet).await?;
    let ledger = ledger(&mut tx, campaign, character).await?;
    let attunement = equipment::attunement_view(&mut tx, campaign, &actor, sheet).await?;
    let result = json!({
        "revision":sheet.revision,"membershipEpoch":actor.membership_epoch,"sessionId":permissions.session_id,
        "capabilities":permissions.inventory,"isDm":actor.is_dm,
        "wallet":sheet.wallet()?,"items":projected,"recipients":recipients,"offers":offers,
        "deposits":deposits,"identifiedItems":identified,"ledger":ledger,
        "attunement":attunement,
    });
    tx.commit().await?;
    Ok(Json(result))
}

/// Keep the Builder's publication endpoint compatible with items created before
/// the inventory table while applying current ownership to seeded items.
pub(in crate::platform) async fn publish_transcribed_possession(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    character: Uuid,
    id: Uuid,
    actor: Uuid,
) -> Result<Option<crate::platform::catalog::transcribed_item::Publication>> {
    let canonical: Option<Item> = sqlx::query_as(
        "SELECT id,character_id,deposit_id,quantity,revision,definition,runtime,secrets,acquired_at
         FROM grimoria.inventory_items WHERE campaign_id=$1 AND id=$2",
    )
    .bind(campaign)
    .bind(id)
    .fetch_optional(&mut **tx)
    .await?;
    if let Some(row) = canonical {
        if row.character_id != Some(character) || row.quantity == 0 {
            return Err(Problem::missing());
        }
        if let Some(reference) = row
            .definition
            .get("reference")
            .filter(|value| !value.is_null())
        {
            if row.definition["publishedFromPossession"] == true {
                let entry =
                    serde_json::from_value(reference.clone()).map_err(|_| Problem::missing())?;
                let release =
                    serde_json::from_value(row.definition["publicationReleaseId"].clone())
                        .map_err(|_| Problem::missing())?;
                return Ok(Some(
                    crate::platform::catalog::transcribed_item::Publication::existing(
                        entry, release,
                    ),
                ));
            }
            return Err(Problem::conflict(
                "L’oggetto ha già una definizione del Compendium.",
            ));
        }
        return Ok(Some(
            item::publish_custom(tx, campaign, actor, character, &row).await?,
        ));
    }
    Ok(None)
}

struct Mutation<'a> {
    campaign: Uuid,
    actor: &'a GameActor,
    meta: CommandMeta,
    session_id: Option<Uuid>,
    event_ids: Vec<Uuid>,
    extra: serde_json::Map<String, Value>,
    changes: Vec<Value>,
    wallets: BTreeMap<Uuid, (Coins, Coins)>,
    allocations: Vec<Value>,
}

impl<'a> Mutation<'a> {
    fn new(
        campaign: Uuid,
        actor: &'a GameActor,
        meta: CommandMeta,
        session_id: Option<Uuid>,
    ) -> Self {
        Self {
            campaign,
            actor,
            meta,
            session_id,
            event_ids: Vec::new(),
            extra: serde_json::Map::new(),
            changes: Vec::new(),
            wallets: BTreeMap::new(),
            allocations: Vec::new(),
        }
    }

    fn set(&mut self, field: &str, value: Value) {
        self.extra.insert(field.into(), value);
    }

    async fn private_event(
        &mut self,
        tx: &mut Tx<'_>,
        kind: &'static str,
        after: Value,
    ) -> Result<()> {
        let id = record_event(
            tx,
            self.campaign,
            self.actor,
            GameEvent {
                kind,
                session_id: self.session_id,
                character_id: None,
                command_id: Some(self.meta.command_id),
                before: json!({}),
                after,
                disclosure: None,
            },
        )
        .await?;
        if self.actor.is_dm {
            self.event_ids.push(id);
        }
        Ok(())
    }

    async fn change(
        &mut self,
        tx: &mut Tx<'_>,
        sheet: &mut Sheet,
        kind: &'static str,
        before: Value,
        mut after: Value,
    ) -> Result<()> {
        super::effects::suppression::retain_owned_items(
            tx,
            self.campaign,
            sheet.id,
            &mut sheet.state,
        )
        .await?;
        super::effects::prune_item_control_effects(tx, self.campaign, sheet.id, &mut sheet.state)
            .await?;
        let item_effects_ended = super::effects::timed_items::prune_equipment(
            tx,
            self.campaign,
            sheet.id,
            &mut sheet.state,
        )
        .await?;
        let abilities_ended = super::runtime::activation::end_on_equipment_change(
            tx,
            self.campaign,
            self.actor,
            sheet,
        )
        .await?;
        if abilities_ended > 0 && after.is_object() {
            after["abilitiesEnded"] = json!(abilities_ended);
        }
        if item_effects_ended > 0 && after.is_object() {
            after["itemEffectsEnded"] = json!(item_effects_ended);
        }
        sheet.revision = sqlx::query_scalar(
            "UPDATE grimoria.character_sheets SET revision=revision+1,state=$3,updated_at=clock_timestamp()
             WHERE campaign_id=$1 AND character_id=$2 RETURNING revision",
        )
        .bind(self.campaign).bind(sheet.id).bind(&sheet.state).fetch_one(&mut **tx).await?;
        let visible = self.actor.is_dm || self.actor.account_id == sheet.account_id;
        let change = if visible {
            Some(json!({
                "characterId":sheet.id,"kind":kind,"before":before,"after":after,
            }))
        } else {
            None
        };
        let event = record_event(
            tx,
            self.campaign,
            self.actor,
            GameEvent {
                kind,
                session_id: self.session_id,
                character_id: Some(sheet.id),
                command_id: Some(self.meta.command_id),
                before,
                after,
                disclosure: None,
            },
        )
        .await?;
        if let Some(change) = change {
            self.event_ids.push(event);
            self.changes.push(change);
        }
        changed_for_character(
            tx,
            self.campaign,
            sheet.account_id,
            "character.sheet_changed",
        )
        .await
    }

    #[allow(clippy::too_many_arguments)]
    async fn wallet(
        &mut self,
        tx: &mut Tx<'_>,
        sheet: &mut Sheet,
        kind: &'static str,
        before: Coins,
        after: Coins,
        amount: Coins,
        reason: String,
    ) -> Result<()> {
        sheet.set_wallet(after)?;
        if self.actor.is_dm || self.actor.account_id == sheet.account_id {
            self.wallets
                .entry(sheet.id)
                .and_modify(|pair| pair.1 = after)
                .or_insert((before, after));
        }
        self.change(
            tx,
            sheet,
            kind,
            json!({"wallet":before}),
            json!({"wallet":after,"amount":amount,"reason":reason}),
        )
        .await
    }

    fn result(mut self, anchor: Option<&Sheet>, preview: bool) -> Value {
        self.extra
            .insert("commandId".into(), json!(self.meta.command_id));
        self.extra.insert("eventIds".into(), json!(self.event_ids));
        if let Some(anchor) = anchor {
            self.extra.insert("revision".into(), json!(anchor.revision));
        }
        if preview {
            let pair = anchor.and_then(|sheet| self.wallets.get(&sheet.id));
            let (before, after) = pair.map_or_else(
                || {
                    (
                        self.extra.remove("depositCoinsBefore"),
                        self.extra.remove("depositCoinsAfter"),
                    )
                },
                |(before, after)| (Some(json!(before)), Some(json!(after))),
            );
            self.extra.remove("itemId");
            self.extra.remove("offerId");
            self.extra.remove("depositId");
            self.extra.remove("eventIds");
            self.extra.insert(
                "preflight".into(),
                json!({
                    "before":before,"after":after,"allocations":self.allocations,
                    "changes":self.changes,
                }),
            );
        }
        Value::Object(self.extra)
    }
}

/// Called inside a spell transaction after locking the owner sheet and validating
/// the material's pinned reference, quantity and the actor's inventory policy.
pub(in crate::platform::game) async fn consume_for_cast(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    character: Uuid,
    id: Uuid,
    count: i64,
) -> Result<(i64, i64)> {
    quantity(count)?;
    let entry = item::load(tx, campaign, id).await?;
    if entry.character_id != Some(character) || entry.quantity < count {
        return Err(Problem::conflict(
            "Il materiale selezionato non è più disponibile.",
        ));
    }
    let remaining = entry.quantity - count;
    item::set_quantity(tx, campaign, &entry, remaining).await?;
    Ok((entry.quantity, remaining))
}
