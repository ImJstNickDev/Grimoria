use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, FromRequest, Path, Request, State, rejection::JsonRejection},
    handler::Handler,
    http::{HeaderMap, StatusCode},
    response::Response,
    routing::get,
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sha2::{Digest, Sha256};
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

use super::{active_character, disclosure};
use crate::platform::{
    Problem, Result, assets,
    auth::authenticate,
    events::invalidate_for,
    game::{self, CommandMeta, GameActor, GameEvent},
};

const UPDATED: &str = "character.illustration.updated";
const REFRAMED: &str = "character.illustration.reframed";
const REMOVED: &str = "character.illustration.removed";

pub(super) fn routes() -> Router<PgPool> {
    Router::new()
        .route(
            "/api/v1/campaigns/{campaign}/people/illustrations/{token}",
            get(content),
        )
        .route(
            "/api/v1/campaigns/{campaign}/characters/{character}/illustration",
            get(private_illustration)
                .put(upload.layer(DefaultBodyLimit::max(assets::MAX_UPLOAD_BODY)))
                .patch(reframe)
                .delete(remove),
        )
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Upload {
    protocol_version: u32,
    command_id: Uuid,
    expected_membership_epoch: Uuid,
    expected_token: Option<Uuid>,
    focal_point: Option<[i16; 2]>,
    expected_focal_point: Option<[i16; 2]>,
    media_type: String,
    content: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Remove {
    protocol_version: u32,
    command_id: Uuid,
    expected_membership_epoch: Uuid,
    expected_token: Uuid,
}

#[derive(Serialize)]
struct Illustration {
    url: Option<String>,
    #[serde(rename = "focalPoint")]
    focal_point: Option<Vec<i16>>,
    #[serde(rename = "membershipEpoch")]
    membership_epoch: Uuid,
}

fn url(campaign: Uuid, token: Uuid) -> String {
    format!("/api/v1/campaigns/{campaign}/people/illustrations/{token}")
}

fn stale() -> Problem {
    Problem::conflict("L’illustrazione è cambiata. Aggiorna la scheda.")
}

fn validate_focus(point: [i16; 2]) -> Result<()> {
    if point.into_iter().all(|v| (0..=100).contains(&v)) {
        Ok(())
    } else {
        Err(Problem::bad(
            "Il punto focale deve rientrare nell’immagine.",
        ))
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Reframe {
    protocol_version: u32,
    command_id: Uuid,
    expected_membership_epoch: Uuid,
    expected_token: Uuid,
    expected_focal_point: Option<[i16; 2]>,
    focal_point: [i16; 2],
}

async fn reframe(
    State(pool): State<PgPool>,
    Path((campaign, character)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
    input: std::result::Result<Json<Reframe>, JsonRejection>,
) -> Result<StatusCode> {
    let (mut tx, actor) = game::begin(&pool, &headers, campaign).await?;
    disclosure::lock_owned(&mut tx, campaign, character, &actor).await?;
    let Json(input) = input.map_err(|_| Problem::bad("Punto focale non valido."))?;
    game::require_enrollment(&actor, input.expected_membership_epoch)?;
    validate_focus(input.focal_point)?;
    let meta = CommandMeta {
        protocol_version: input.protocol_version,
        command_id: input.command_id,
    };
    let fingerprint = (
        character,
        input.expected_token,
        input.expected_focal_point,
        input.focal_point,
    );
    if game::reserve(&mut tx, campaign, &actor, &meta, REFRAMED, &fingerprint)
        .await?
        .is_none()
    {
        update_focus(
            &mut tx,
            &actor,
            campaign,
            character,
            &meta,
            input.expected_token,
            input.expected_focal_point.as_ref().map(|p| p.as_slice()),
            input.focal_point,
        )
        .await?;
        game::complete(&mut tx, campaign, &actor, &meta, &true).await?;
    }
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn update_focus(
    tx: &mut Transaction<'_, Postgres>,
    actor: &GameActor,
    campaign: Uuid,
    character: Uuid,
    meta: &CommandMeta,
    token: Uuid,
    old: Option<&[i16]>,
    point: [i16; 2],
) -> Result<()> {
    let changed = sqlx::query(
        "UPDATE grimoria.character_illustrations SET focal_point = $5
            WHERE campaign_id = $1 AND character_id = $2 AND uploaded_by = $3 AND token = $4
            AND focal_point IS NOT DISTINCT FROM $6",
    )
    .bind(campaign)
    .bind(character)
    .bind(actor.account_id)
    .bind(token)
    .bind(point.as_slice())
    .bind(old)
    .execute(&mut **tx)
    .await?
    .rows_affected();
    if changed != 1 {
        return Err(stale());
    }
    let session_id = game::live_session(tx, campaign).await?;
    game::record_event(
        tx,
        campaign,
        actor,
        GameEvent {
            kind: REFRAMED,
            session_id,
            character_id: Some(character),
            command_id: Some(meta.command_id),
            before: json!({"focalPoint":old}),
            after: json!({"focalPoint":point}),
            disclosure: None,
        },
    )
    .await?;
    game::changed_for_character(tx, campaign, actor.account_id, "character.sheet_changed").await?;
    Ok(())
}

async fn upload(
    State(pool): State<PgPool>,
    Path((campaign, character)): Path<(Uuid, Uuid)>,
    request: Request,
) -> Result<Json<Illustration>> {
    let account = authenticate(&pool, request.headers()).await?.id;
    if active_character(&pool, campaign, account).await? != Some(character) {
        return Err(Problem::missing());
    }
    let headers = request.headers().clone();
    let Json(input) = Json::<Upload>::from_request(request, &pool)
        .await
        .map_err(|error| {
            if error.status() == StatusCode::PAYLOAD_TOO_LARGE {
                Problem::new(
                    StatusCode::PAYLOAD_TOO_LARGE,
                    "payload_too_large",
                    "Il file supera il limite di 5 MiB.",
                )
            } else {
                Problem::bad("Dati dell’illustrazione non validi.")
            }
        })?;
    if let Some(point) = input.focal_point {
        validate_focus(point)?;
    }
    let media_type = input.media_type;
    let bytes = assets::sanitize_illustration(&media_type, input.content).await?;
    let meta = CommandMeta {
        protocol_version: input.protocol_version,
        command_id: input.command_id,
    };
    let fingerprint = (
        character,
        input.expected_token,
        &media_type,
        format!("{:x}", Sha256::digest(&bytes)),
    );
    let fingerprint = if input.focal_point.is_some() || input.expected_focal_point.is_some() {
        json!([fingerprint, input.expected_focal_point, input.focal_point])
    } else {
        json!(fingerprint)
    };
    let (mut tx, actor) = game::begin(&pool, &headers, campaign).await?;
    disclosure::lock_owned(&mut tx, campaign, character, &actor).await?;
    game::require_enrollment(&actor, input.expected_membership_epoch)?;
    let receipt = game::reserve(&mut tx, campaign, &actor, &meta, UPDATED, &fingerprint).await?;
    let prior = sqlx::query_as::<_, (Uuid, bool, Option<Vec<i16>>)>(
        "SELECT token, media_type = $4 AND content = $5 AS identical, focal_point
         FROM grimoria.character_illustrations
         WHERE campaign_id = $1 AND character_id = $2 AND uploaded_by = $3",
    )
    .bind(campaign)
    .bind(character)
    .bind(actor.account_id)
    .bind(&media_type)
    .bind(&bytes)
    .fetch_optional(&mut *tx)
    .await?;
    let (token, focus) = if let Some(receipt) = receipt {
        let token: Uuid = serde_json::from_value(receipt).map_err(|_| Problem::internal())?;
        if prior.as_ref().map(|r| r.0) != Some(token) {
            return Err(Problem::conflict(
                "L’illustrazione è cambiata. Aggiorna la scheda.",
            ));
        }
        (token, prior.and_then(|r| r.2))
    } else {
        if prior.as_ref().map(|r| r.0) != input.expected_token {
            return Err(stale());
        }
        if input.focal_point.is_some()
            && prior.as_ref().and_then(|r| r.2.as_deref())
                != input.expected_focal_point.as_ref().map(|p| p.as_slice())
        {
            return Err(stale());
        }
        let (token, focus) = match &prior {
            Some((token, true, focus))
                if input.focal_point.is_none()
                    || focus.as_deref() == input.focal_point.as_ref().map(|p| p.as_slice()) =>
            {
                (*token, focus.clone())
            }
            Some((token, true, previous)) => {
                let point = input.focal_point.ok_or_else(stale)?;
                update_focus(
                    &mut tx,
                    &actor,
                    campaign,
                    character,
                    &meta,
                    *token,
                    previous.as_deref(),
                    point,
                )
                .await?;
                (*token, Some(point.to_vec()))
            }
            _ => {
                let token = Uuid::new_v4();
                sqlx::query(
                    "INSERT INTO grimoria.character_illustrations
                        (token, campaign_id, character_id, uploaded_by, media_type, content, focal_point)
                     VALUES ($1, $2, $3, $4, $5, $6, $7)
                     ON CONFLICT (campaign_id, character_id) DO UPDATE SET
                        token = EXCLUDED.token, uploaded_by = EXCLUDED.uploaded_by,
                        media_type = EXCLUDED.media_type, content = EXCLUDED.content, focal_point = EXCLUDED.focal_point",
                )
                .bind(token)
                .bind(campaign)
                .bind(character)
                .bind(actor.account_id)
                .bind(media_type)
                .bind(bytes)
                .bind(input.focal_point.as_ref().map(|p|p.as_slice()))
                .execute(&mut *tx)
                .await?;
                record_change(
                    &mut tx,
                    &actor,
                    campaign,
                    character,
                    &meta,
                    prior.is_some(),
                    UPDATED,
                )
                .await?;
                (token, input.focal_point.map(Vec::from))
            }
        };
        game::complete(&mut tx, campaign, &actor, &meta, &token).await?;
        (token, focus)
    };
    tx.commit().await?;
    Ok(Json(Illustration {
        url: Some(url(campaign, token)),
        focal_point: focus,
        membership_epoch: actor.membership_epoch,
    }))
}

async fn remove(
    State(pool): State<PgPool>,
    Path((campaign, character)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
    input: std::result::Result<Json<Remove>, JsonRejection>,
) -> Result<StatusCode> {
    let (mut tx, actor) = game::begin(&pool, &headers, campaign).await?;
    disclosure::lock_owned(&mut tx, campaign, character, &actor).await?;
    let Json(input) = input.map_err(|_| Problem::bad("Dati del comando non validi."))?;
    game::require_enrollment(&actor, input.expected_membership_epoch)?;
    let meta = CommandMeta {
        protocol_version: input.protocol_version,
        command_id: input.command_id,
    };
    let fingerprint = (character, input.expected_token);
    if game::reserve(&mut tx, campaign, &actor, &meta, REMOVED, &fingerprint)
        .await?
        .is_none()
    {
        let removed = sqlx::query(
            "DELETE FROM grimoria.character_illustrations
             WHERE campaign_id = $1 AND character_id = $2 AND uploaded_by = $3 AND token = $4",
        )
        .bind(campaign)
        .bind(character)
        .bind(actor.account_id)
        .bind(input.expected_token)
        .execute(&mut *tx)
        .await?
        .rows_affected();
        if removed != 1 {
            return Err(stale());
        }
        record_change(&mut tx, &actor, campaign, character, &meta, true, REMOVED).await?;
        game::complete(&mut tx, campaign, &actor, &meta, &true).await?;
    }
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn record_change(
    tx: &mut Transaction<'_, Postgres>,
    actor: &GameActor,
    campaign: Uuid,
    character: Uuid,
    meta: &CommandMeta,
    existed: bool,
    kind: &'static str,
) -> Result<()> {
    let recipients = disclosure::reset_illustration(tx, actor, campaign, character).await?;
    let session_id = game::live_session(tx, campaign).await?;
    game::record_event(
        tx,
        campaign,
        actor,
        GameEvent {
            kind,
            session_id,
            character_id: Some(character),
            command_id: Some(meta.command_id),
            before: json!({"field":"illustration", "available":existed}),
            after: json!({"field":"illustration", "available":kind == UPDATED}),
            disclosure: None,
        },
    )
    .await?;
    // The owner and Dungeon Masters remain authorized for the private sheet.
    // Only former recipients need the privacy reset that clears their view.
    game::changed_for_character(tx, campaign, actor.account_id, "character.sheet_changed").await?;
    for recipient in recipients {
        invalidate_for(tx, campaign, recipient).await?;
    }
    Ok(())
}

async fn private_illustration(
    State(pool): State<PgPool>,
    Path((campaign, character)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
) -> Result<Json<Illustration>> {
    let (mut tx, actor) = game::begin(&pool, &headers, campaign).await?;
    let (token, focal_point) = sqlx::query_as::<_, (Option<Uuid>,Option<Vec<i16>>)>(
        "SELECT i.token, i.focal_point
         FROM grimoria.characters c
         LEFT JOIN grimoria.character_illustrations i
            ON (i.campaign_id, i.character_id) = (c.campaign_id, c.id) AND i.uploaded_by = c.account_id
         WHERE c.campaign_id = $1 AND c.id = $2 AND ($4 OR c.account_id = $3)",
    )
    .bind(campaign)
    .bind(character)
    .bind(actor.account_id)
    .bind(actor.is_dm)
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(Json(Illustration {
        url: token.map(|token| url(campaign, token)),
        focal_point,
        membership_epoch: actor.membership_epoch,
    }))
}

async fn content(
    State(pool): State<PgPool>,
    Path((campaign, token)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
) -> Result<Response> {
    let account = authenticate(&pool, &headers).await?.id;
    let (media_type, bytes): (String, Vec<u8>) = sqlx::query_as(
        "SELECT illustration.media_type, illustration.content
         FROM grimoria.character_illustrations illustration
         JOIN grimoria.characters c ON (c.campaign_id, c.id) = (illustration.campaign_id, illustration.character_id)
            AND c.account_id = illustration.uploaded_by
         JOIN grimoria.memberships viewer ON viewer.campaign_id = c.campaign_id AND viewer.account_id = $2
            AND viewer.revoked_at IS NULL
         JOIN grimoria.accounts account ON account.id = viewer.account_id AND NOT account.suspended
         WHERE illustration.campaign_id = $1 AND illustration.token = $3
            AND (viewer.role = 'dm' OR viewer.account_id = c.account_id OR EXISTS (
                SELECT FROM grimoria.visible_character_disclosure_grants g
                WHERE g.campaign_id = $1 AND g.account_id = $2
                    AND g.subject_character_id = c.id AND g.field = 'illustration'
            ))",
    )
    .bind(campaign)
    .bind(account)
    .bind(token)
    .fetch_one(&pool)
    .await?;
    let safe_name = match media_type.as_str() {
        "image/png" => "illustrazione.png",
        "image/jpeg" => "illustrazione.jpg",
        "image/webp" => "illustrazione.webp",
        _ => return Err(Problem::internal()),
    };
    assets::file_response(safe_name, &media_type, bytes)
}
