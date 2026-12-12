use super::{dm_transaction, dm_transaction_with_lock};
use crate::platform::{Problem, Result, events, options};
use axum::{
    Json,
    extract::{Path, State},
    http::HeaderMap,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{FromRow, PgPool, Postgres, Transaction};
use time::OffsetDateTime;
use uuid::Uuid;

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Pin {
    release_id: Uuid,
    entry_id: String,
    revision: i32,
}

#[derive(Serialize, FromRow)]
#[serde(rename_all = "camelCase")]
struct Grant {
    #[sqlx(json)]
    source: Pin,
    #[sqlx(json)]
    target: Pin,
    source_name: String,
    target_name: String,
    source_level: Option<i32>,
    grant_number: Option<i32>,
    path: String,
    available: bool,
    revealed: bool,
}

#[derive(FromRow)]
struct Recipient {
    epoch: Uuid,
    account_id: Uuid,
    joined_at: OffsetDateTime,
    revision: i32,
}

async fn recipient(
    tx: &mut Transaction<'_, Postgres>,
    campaign: Uuid,
    character: Uuid,
) -> Result<Recipient> {
    sqlx::query_as(
        "SELECT grimoria.character_reveal_target(c.reveal_target_id,m.joined_at) AS epoch,
                m.account_id,m.joined_at,s.revision
         FROM grimoria.character_sheets s JOIN grimoria.characters c
            ON (c.campaign_id,c.id,c.account_id)=(s.campaign_id,s.character_id,s.account_id)
         JOIN grimoria.memberships m ON (m.campaign_id,m.account_id)=(s.campaign_id,s.account_id)
         JOIN grimoria.accounts a ON a.id=m.account_id
         WHERE s.campaign_id=$1 AND s.character_id=$2 AND c.status='active'
           AND m.role='player' AND m.revoked_at IS NULL AND NOT a.suspended",
    )
    .bind(campaign)
    .bind(character)
    .fetch_optional(&mut **tx)
    .await?
    .ok_or_else(Problem::missing)
}

async fn grants(
    tx: &mut Transaction<'_, Postgres>,
    campaign: Uuid,
    dm: Uuid,
    character: Uuid,
    recipient: &Recipient,
) -> Result<Vec<Grant>> {
    sqlx::query_as(include_str!("operational_grants.sql"))
        .bind(campaign)
        .bind(dm)
        .bind(character)
        .bind(recipient.joined_at)
        .fetch_all(&mut **tx)
        .await
        .map_err(Into::into)
}

pub(super) async fn list(
    State(db): State<PgPool>,
    Path((campaign, character)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
) -> Result<Json<Value>> {
    let (mut tx, dm) = dm_transaction(&db, campaign, &headers).await?;
    options::require_module_tx(&mut tx, campaign, "character-builder").await?;
    let recipient = recipient(&mut tx, campaign, character).await?;
    let grants = grants(&mut tx, campaign, dm.id, character, &recipient).await?;
    tx.commit().await?;
    Ok(Json(
        json!({"characterId":character,"sheetRevision":recipient.revision,"recipientEpoch":recipient.epoch,"grants":grants}),
    ))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Change {
    source: Pin,
    target: Pin,
    path: String,
    revealed: bool,
    expected_sheet_revision: i32,
    expected_recipient_epoch: Uuid,
}

pub(super) async fn set(
    State(db): State<PgPool>,
    Path((campaign, character)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
    Json(change): Json<Change>,
) -> Result<Json<Value>> {
    let (mut tx, dm) = dm_transaction_with_lock(&db, campaign, &headers, true).await?;
    options::require_module_tx(&mut tx, campaign, "character-builder").await?;
    let recipient = recipient(&mut tx, campaign, character).await?;
    if (recipient.revision, recipient.epoch)
        != (
            change.expected_sheet_revision,
            change.expected_recipient_epoch,
        )
    {
        return Err(Problem::conflict(
            "La scheda o il destinatario sono cambiati. Riapri le concessioni.",
        ));
    }
    let choices = grants(&mut tx, campaign, dm.id, character, &recipient).await?;
    let matching = choices
        .iter()
        .find(|row| {
            row.source == change.source && row.target == change.target && row.path == change.path
        })
        .filter(|row| !change.revealed || row.available)
        .ok_or_else(Problem::missing)?;
    let id: Option<Uuid> = if change.revealed {
        sqlx::query_scalar("INSERT INTO grimoria.catalog_operational_grant_revelations (id,campaign_id,character_id,account_id,
                membership_joined_at,source_release_id,source_entry_id,source_revision,grant_path,target_release_id,target_entry_id,target_revision)
            VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12)
            ON CONFLICT(character_id,source_release_id,source_entry_id,grant_path,target_release_id,target_entry_id)
            DO UPDATE SET membership_joined_at=EXCLUDED.membership_joined_at,revoked_at=NULL RETURNING id")
            .bind(Uuid::new_v4()).bind(campaign).bind(character).bind(recipient.account_id).bind(recipient.joined_at)
            .bind(change.source.release_id).bind(&change.source.entry_id).bind(change.source.revision).bind(&change.path)
            .bind(change.target.release_id).bind(&change.target.entry_id).bind(change.target.revision)
            .fetch_optional(&mut *tx).await?
    } else {
        sqlx::query_scalar("UPDATE grimoria.catalog_operational_grant_revelations SET revoked_at=coalesce(revoked_at,clock_timestamp())
            WHERE (campaign_id,character_id,account_id,membership_joined_at)=($1,$2,$3,$4)
              AND (source_release_id,source_entry_id,source_revision,grant_path)=($5,$6,$7,$8)
              AND (target_release_id,target_entry_id,target_revision)=($9,$10,$11) RETURNING id")
            .bind(campaign).bind(character).bind(recipient.account_id).bind(recipient.joined_at)
            .bind(change.source.release_id).bind(&change.source.entry_id).bind(change.source.revision).bind(&change.path)
            .bind(change.target.release_id).bind(&change.target.entry_id).bind(change.target.revision)
            .fetch_optional(&mut *tx).await?
    };
    if matching.revealed != change.revealed
        && let Some(id) = id
    {
        let action = if change.revealed {
            "catalog.operational_grant_revealed"
        } else {
            "catalog.operational_grant_concealed"
        };
        events::audit(&mut tx, dm.id, Some(campaign), action, id).await?;
        events::invalidate_for(&mut tx, campaign, recipient.account_id).await?;
    }
    tx.commit().await?;
    Ok(Json(
        json!({"receiptId":id,"characterId":character,"recipientEpoch":recipient.epoch,
        "sheetRevision":recipient.revision,"source":change.source,"target":change.target,
        "path":change.path,"revealed":change.revealed}),
    ))
}
