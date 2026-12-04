use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use uuid::Uuid;

use super::{GameActor, Problem, Result, Tx};

#[derive(Debug, Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CommandMeta {
    pub protocol_version: u32,
    pub command_id: Uuid,
}

/// Read an already committed exact receipt before resolving mutable inventory
/// targets. No reservation is taken until the domain's row locks are held.
pub(super) async fn replay(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &GameActor,
    meta: &CommandMeta,
    kind: &str,
    fingerprint: &impl Serialize,
) -> Result<Option<Value>> {
    let hash = request_hash(meta, kind, fingerprint)?;
    Ok(sqlx::query_scalar(
        "SELECT outcome FROM grimoria.game_command_receipts
         WHERE campaign_id=$1 AND actor_id=$2 AND actor_joined_at=$3 AND command_id=$4 AND request_hash=$5",
    )
    .bind(campaign).bind(actor.account_id).bind(actor.joined_at).bind(meta.command_id)
    .bind(hash.as_slice()).fetch_optional(&mut **tx).await?.flatten())
}

fn request_hash(meta: &CommandMeta, kind: &str, fingerprint: &impl Serialize) -> Result<[u8; 32]> {
    if meta.protocol_version != 1 || meta.command_id.is_nil() {
        return Err(Problem::bad(
            "Versione del protocollo o identificatore del comando non valido.",
        ));
    }
    let encoded = serde_json::to_value((kind, fingerprint))
        .and_then(|value| serde_json::to_vec(&value))
        .map_err(|_| Problem::internal())?;
    Ok(Sha256::digest(encoded).into())
}

/// Reserve a command after authorizing its live scope and target. The fingerprint
/// includes the intent and preconditions, including any expected session/revision.
pub(crate) async fn reserve(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &GameActor,
    meta: &CommandMeta,
    kind: &str,
    fingerprint: &impl Serialize,
) -> Result<Option<Value>> {
    let hash = request_hash(meta, kind, fingerprint)?;

    let inserted = sqlx::query(
        "INSERT INTO grimoria.game_command_receipts
             (campaign_id, actor_id, actor_joined_at, command_id, request_hash)
         VALUES ($1, $2, $3, $4, $5)
         ON CONFLICT (campaign_id, actor_id, command_id) DO NOTHING",
    )
    .bind(campaign)
    .bind(actor.account_id)
    .bind(actor.joined_at)
    .bind(meta.command_id)
    .bind(hash.as_slice())
    .execute(&mut **tx)
    .await?;
    if inserted.rows_affected() == 1 {
        return Ok(None);
    }

    // The failed insert waits for an in-flight reservation before it returns.
    let outcome = sqlx::query_scalar::<_, Option<Value>>(
        "SELECT outcome FROM grimoria.game_command_receipts
         WHERE campaign_id = $1 AND actor_id = $2 AND actor_joined_at = $3
           AND command_id = $4 AND request_hash = $5",
    )
    .bind(campaign)
    .bind(actor.account_id)
    .bind(actor.joined_at)
    .bind(meta.command_id)
    .bind(hash.as_slice())
    .fetch_optional(&mut **tx)
    .await?;
    match outcome {
        Some(Some(outcome)) => Ok(Some(outcome)),
        Some(None) => Err(Problem::internal()),
        None => Err(Problem::conflict(
            "Identificatore del comando già utilizzato.",
        )),
    }
}

pub(crate) async fn complete(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &GameActor,
    meta: &CommandMeta,
    outcome: &impl Serialize,
) -> Result<()> {
    let outcome = serde_json::to_value(outcome).map_err(|_| Problem::internal())?;
    let updated = sqlx::query(
        "UPDATE grimoria.game_command_receipts SET outcome = $5
         WHERE campaign_id = $1 AND actor_id = $2 AND actor_joined_at = $3
           AND command_id = $4 AND outcome IS NULL",
    )
    .bind(campaign)
    .bind(actor.account_id)
    .bind(actor.joined_at)
    .bind(meta.command_id)
    .bind(outcome)
    .execute(&mut **tx)
    .await?;
    if updated.rows_affected() != 1 {
        return Err(Problem::internal());
    }
    Ok(())
}
