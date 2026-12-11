use super::{Problem, Result, events, game, options};
use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
    routing::{get, put},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

pub(super) type Tx<'a> = Transaction<'a, Postgres>;

pub(super) async fn begin<'a>(
    db: &'a PgPool,
    headers: &HeaderMap,
    campaign: Uuid,
) -> Result<(Tx<'a>, game::GameActor)> {
    let (mut tx, actor) = game::begin(db, headers, campaign).await?;
    options::require_module_tx(&mut tx, campaign, "rtdungeon").await?;
    Ok((tx, actor))
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub(super) struct NoticePolicy {
    pub mode: String,
    pub priority: i16,
    pub dismissible: bool,
    pub deferrable: bool,
}
impl Default for NoticePolicy {
    fn default() -> Self {
        Self {
            mode: "normal".into(),
            priority: 0,
            dismissible: true,
            deferrable: false,
        }
    }
}
impl NoticePolicy {
    pub fn validate(&self) -> Result<()> {
        if !matches!(
            self.mode.as_str(),
            "silent"
                | "normal"
                | "important"
                | "interactive"
                | "forced_dialog"
                | "forced_live"
                | "cinematic"
        ) || !(0..=100).contains(&self.priority)
            || (self.mode == "cinematic" && (self.dismissible || self.deferrable))
        {
            return Err(Problem::bad(
                "Modalità o priorità della notifica non valida.",
            ));
        }
        Ok(())
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn enqueue(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    session: Option<Uuid>,
    sender: Uuid,
    recipient: Uuid,
    character: Option<Uuid>,
    kind: &str,
    target: Uuid,
    policy: &NoticePolicy,
) -> Result<()> {
    policy.validate()?;
    if policy.mode == "cinematic" && kind != "publication" {
        return Err(Problem::bad(
            "Usa una sequenza per la presentazione cinematografica.",
        ));
    }
    let message = match kind {
        "experience" => "Nuova interazione del Dungeon Master.",
        "roll" => "Nuova richiesta del Dungeon Master.",
        "publication" => "Nuovo contenuto ricevuto.",
        "chat" => "Nuovo messaggio privato.",
        "inventoryOffer" => "Nuova offerta di un oggetto.",
        "magicCast" => "Lancio di un incantesimo.",
        "spellReaction" | "damageReaction" => "Opportunità di reazione.",
        _ => return Err(Problem::internal()),
    };
    let inserted = sqlx::query(
        "INSERT INTO grimoria.notifications
        (id,campaign_id,session_id,recipient_id,recipient_joined_at,sender_id,sender_name,message,target_kind,target_id,character_id,mode,priority,dismissible,may_defer,recipient_role)
        SELECT gen_random_uuid(),m.campaign_id,$2,m.account_id,m.joined_at,$3,s.name,$8,$6,$7,$5,$9,$10,$11,$12,m.role
        FROM grimoria.memberships m JOIN grimoria.accounts a ON a.id=m.account_id AND NOT a.suspended
        JOIN grimoria.accounts s ON s.id=$3 WHERE m.campaign_id=$1 AND m.account_id=$4 AND m.revoked_at IS NULL
        AND ($5::uuid IS NULL OR EXISTS (SELECT 1
        FROM grimoria.characters c
        WHERE c.id=$5 AND c.campaign_id=m.campaign_id AND c.status='active' AND (m.role='dm' OR c.account_id=m.account_id)))",
    )
        .bind(campaign)
        .bind(session)
        .bind(sender)
        .bind(recipient)
        .bind(character)
        .bind(kind)
        .bind(target)
        .bind(message)
        .bind(&policy.mode)
        .bind(policy.priority)
        .bind(policy.dismissible)
        .bind(policy.deferrable)
        .execute(&mut **tx)
        .await?;
    if inserted.rows_affected() != 1 {
        return Err(Problem::missing());
    }
    Ok(())
}

pub(super) async fn retire(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    recipient: Uuid,
    kind: &str,
    target: Uuid,
    forced_only: bool,
) -> Result<()> {
    sqlx::query(
        "UPDATE grimoria.notifications SET dismissed_at=clock_timestamp()
        WHERE campaign_id=$1 AND recipient_id=$2 AND target_kind=$3 AND target_id=$4 AND dismissed_at IS NULL
        AND (NOT $5 OR mode IN ('forced_live','forced_dialog','cinematic'))",
    )
        .bind(campaign)
        .bind(recipient)
        .bind(kind)
        .bind(target)
        .bind(forced_only)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

pub(super) fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/v1/campaigns/{campaign}/narrative/notices", get(list))
        .route(
            "/api/v1/campaigns/{campaign}/narrative/notices/delivered",
            put(deliver_batch),
        )
        .route(
            "/api/v1/campaigns/{campaign}/narrative/notices/{id}",
            put(act),
        )
}

async fn inbox_context<'a>(
    db: &'a PgPool,
    headers: &HeaderMap,
    campaign: Uuid,
) -> Result<(Tx<'a>, game::GameActor, bool, bool)> {
    let (mut tx, actor) = game::begin(db, headers, campaign).await?;
    let narrative = options::module_available_tx(&mut tx, campaign, "rtdungeon").await?;
    let inventory = options::module_available_tx(&mut tx, campaign, "character-builder").await?;
    if !narrative && !inventory {
        return Err(Problem::missing());
    }
    Ok((tx, actor, narrative, inventory))
}

// Deadlines are checked on every authorized read, including the first after reconnect.

#[derive(Deserialize, Default)]
struct InboxPage {
    #[serde(default)]
    offset: u32,
}

async fn list(
    State(db): State<PgPool>,
    Path(campaign): Path<Uuid>,
    headers: HeaderMap,
    Query(page): Query<InboxPage>,
) -> Result<Json<Value>> {
    let (mut tx, actor, narrative, inventory) = inbox_context(&db, &headers, campaign).await?;
    let sql=concat!("SELECT jsonb_build_object('id',id,'kind',target_kind,'targetId',target_id,'mode',mode,
        'dismissible',dismissible,'deferrable',may_defer,'priority',priority,'createdAt',created_at,'deferred',deferred_at IS NOT NULL,
        'delivered',delivered_at IS NOT NULL,'opened',opened_at IS NOT NULL),count(*) OVER (),count(*) FILTER(WHERE opened_at IS NULL) OVER () ",include_str!("narrative_notice_scope.sql"),"
        AND dismissed_at IS NULL ORDER BY (deferred_at IS NOT NULL),(mode='cinematic') DESC,(mode IN ('forced_live','forced_dialog','cinematic')) DESC,priority DESC,created_at,id LIMIT 80 OFFSET $3");
    let rows: Vec<(Value, i64, i64)> = sqlx::query_as(sql)
        .bind(campaign)
        .bind(actor.account_id)
        .bind(i64::from(page.offset))
        .bind(narrative)
        .bind(inventory)
        .fetch_all(&mut *tx)
        .await?;
    let total = rows.first().map_or(0, |r| r.1);
    let unread = rows.first().map_or(0, |r| r.2);
    Ok(Json(
        json!({"unread":unread,"total":total,"items":rows.into_iter().map(|r|r.0).collect::<Vec<_>>()}),
    ))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Action {
    action: String,
}
async fn act(
    State(db): State<PgPool>,
    Path((campaign, id)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
    Json(input): Json<Action>,
) -> Result<StatusCode> {
    let (mut tx, actor, narrative, inventory) = inbox_context(&db, &headers, campaign).await?;
    let sql = concat!(
        "SELECT mode,dismissible,may_defer,target_kind ",
        include_str!("narrative_notice_scope.sql"),
        " AND n.id=$3 FOR UPDATE OF n"
    );
    let (mode, dismissible, deferrable, kind): (String, bool, bool, String) = sqlx::query_as(sql)
        .bind(campaign)
        .bind(actor.account_id)
        .bind(id)
        .bind(narrative)
        .bind(inventory)
        .fetch_one(&mut *tx)
        .await?;
    let statement = match input.action.as_str() {
        "delivered" => {
            "UPDATE grimoria.notifications SET delivered_at=clock_timestamp() WHERE delivered_at IS NULL AND id=$1"
        }
        "open"
            if matches!(mode.as_str(), "forced_live" | "cinematic")
                || (mode == "forced_dialog" && matches!(kind.as_str(), "roll" | "experience")) =>
        {
            "UPDATE grimoria.notifications SET opened_at=clock_timestamp(),delivered_at=coalesce(delivered_at,clock_timestamp()) WHERE opened_at IS NULL AND id=$1"
        }
        "open" => {
            "UPDATE grimoria.notifications SET opened_at=clock_timestamp(),dismissed_at=clock_timestamp(),delivered_at=coalesce(delivered_at,clock_timestamp()) WHERE opened_at IS NULL AND id=$1"
        }
        "defer" if deferrable => {
            "UPDATE grimoria.notifications SET deferred_at=clock_timestamp() WHERE deferred_at IS NULL AND dismissed_at IS NULL AND id=$1"
        }
        "dismiss" if dismissible => {
            "UPDATE grimoria.notifications SET dismissed_at=clock_timestamp() WHERE dismissed_at IS NULL AND id=$1"
        }
        "dismiss" | "defer" => return Err(Problem::forbidden()),
        _ => return Err(Problem::bad("Azione della notifica non valida.")),
    };
    let written = sqlx::query(statement).bind(id).execute(&mut *tx).await?;
    if written.rows_affected() > 0 {
        events::changed_for(&mut tx, campaign, actor.account_id, "narrative.notices").await?;
    }
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

pub(super) async fn mark_target_read(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    recipient: Uuid,
    kind: &str,
    target: Uuid,
) -> Result<()> {
    sqlx::query(
        "UPDATE grimoria.notifications SET delivered_at=coalesce(delivered_at,clock_timestamp()),opened_at=coalesce(opened_at,clock_timestamp()),
        dismissed_at=CASE WHEN mode IN ('forced_live','cinematic') THEN dismissed_at ELSE clock_timestamp() END
        WHERE campaign_id=$1 AND recipient_id=$2 AND target_kind=$3 AND target_id=$4 AND dismissed_at IS NULL AND opened_at IS NULL",
    )
        .bind(campaign)
        .bind(recipient)
        .bind(kind)
        .bind(target)
        .execute(&mut **tx)
        .await?;
    Ok(())
}
pub(super) async fn allow_communication(tx: &mut Tx<'_>, campaign: Uuid) -> Result<()> {
    let allowed: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM grimoria.game_sessions WHERE campaign_id=$1 AND ended_at IS NULL)
        OR COALESCE((SELECT narrative_between_sessions FROM grimoria.campaign_settings WHERE campaign_id=$1),true)",
    )
        .bind(campaign)
        .fetch_one(&mut **tx)
        .await?;
    if allowed {
        Ok(())
    } else {
        Err(Problem::forbidden())
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Batch {
    ids: Vec<Uuid>,
}

/// A reconnect may deliver an entire inbox in one projection. Acknowledge it
/// in one transaction without marking any publication read.
async fn deliver_batch(
    State(db): State<PgPool>,
    Path(campaign): Path<Uuid>,
    headers: HeaderMap,
    Json(batch): Json<Batch>,
) -> Result<StatusCode> {
    if batch.ids.len() > 80 {
        return Err(Problem::bad("Troppi avvisi da confermare."));
    }
    let (mut tx, actor, narrative, inventory) = inbox_context(&db, &headers, campaign).await?;
    let statement = concat!("WITH visible AS (SELECT n.id ",include_str!("narrative_notice_scope.sql")," AND n.id=ANY($3) AND n.dismissed_at IS NULL)
        UPDATE grimoria.notifications n SET delivered_at=clock_timestamp() FROM visible v WHERE n.id=v.id AND n.delivered_at IS NULL RETURNING n.target_kind");
    let kinds: Vec<String> = sqlx::query_scalar(statement)
        .bind(campaign)
        .bind(actor.account_id)
        .bind(batch.ids)
        .bind(narrative)
        .bind(inventory)
        .fetch_all(&mut *tx)
        .await?;
    if kinds.iter().any(|k| k == "roll") {
        super::narrative::changed(&mut tx, campaign, &[], "narrative.rolls").await?;
    }
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}
