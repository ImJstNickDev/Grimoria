use std::collections::BTreeMap;

use axum::{
    Json, Router,
    extract::{Path, State},
    http::HeaderMap,
    routing::{get, post},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{PgPool, Postgres, Transaction};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::platform::{
    Problem, Result,
    events::{audit, invalidate_for},
    game::{self, CommandMeta, Disclosure, DisclosureAudience, GameActor, GameEvent},
};

type Tx<'a> = Transaction<'a, Postgres>;
const GRANTED: &str = "character.disclosure.granted";
const REVOKED: &str = "character.disclosure.revoked";

pub(super) fn routes() -> Router<PgPool> {
    Router::new()
        .route(
            "/api/v1/campaigns/{campaign}/characters/{character}/reveal",
            post(reveal_name),
        )
        .route(
            "/api/v1/campaigns/{campaign}/characters/{character}/disclosures",
            get(config).put(grant).delete(revoke),
        )
}

#[derive(Clone, Copy, PartialEq, Deserialize, Serialize, sqlx::Type)]
#[serde(rename_all = "lowercase")]
#[sqlx(type_name = "text", rename_all = "lowercase")]
pub(super) enum Field {
    Name,
    Illustration,
    Class,
    Level,
}

impl Field {
    fn as_str(self) -> &'static str {
        match self {
            Self::Name => "name",
            Self::Illustration => "illustration",
            Self::Class => "class",
            Self::Level => "level",
        }
    }
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(
    tag = "audience",
    rename_all = "lowercase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
enum Audience {
    Campaign,
    Character { target_id: Uuid },
}

impl Audience {
    fn from_target(target_id: Option<Uuid>) -> Self {
        match target_id {
            Some(target_id) => Self::Character { target_id },
            None => Self::Campaign,
        }
    }

    fn target(self) -> Option<Uuid> {
        match self {
            Self::Campaign => None,
            Self::Character { target_id } => Some(target_id),
        }
    }

    fn as_str(self) -> &'static str {
        match self {
            Self::Campaign => "campaign",
            Self::Character { .. } => "character",
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Mutation {
    protocol_version: u32,
    command_id: Uuid,
    expected_membership_epoch: Uuid,
    expected_illustration_token: Option<Uuid>,
    field: Field,
    audience: String,
    target_id: Option<Uuid>,
}

impl Mutation {
    fn audience(&self) -> Result<Audience> {
        match (self.audience.as_str(), self.target_id) {
            ("campaign", None) => Ok(Audience::Campaign),
            ("character", Some(target_id)) => Ok(Audience::Character { target_id }),
            _ => Err(Problem::bad(
                "Scegli un pubblico valido per la rivelazione.",
            )),
        }
    }

    fn meta(&self) -> CommandMeta {
        CommandMeta {
            protocol_version: self.protocol_version,
            command_id: self.command_id,
        }
    }
}

#[derive(Serialize)]
struct GrantView {
    field: Field,
    #[serde(flatten)]
    audience: Audience,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Config {
    available_fields: Vec<Field>,
    grants: Vec<GrantView>,
    illustration_token: Option<Uuid>,
    membership_epoch: Uuid,
}

async fn config(
    State(pool): State<PgPool>,
    Path((campaign, character)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
) -> Result<Json<Config>> {
    let (mut tx, actor) = game::begin(&pool, &headers, campaign).await?;
    lock_owned(&mut tx, campaign, character, &actor).await?;
    let result = load_config(&mut tx, campaign, character, &actor).await?;
    tx.commit().await?;
    Ok(Json(result))
}

async fn load_config(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    character: Uuid,
    actor: &GameActor,
) -> Result<Config> {
    let rows = sqlx::query_as::<_, (Field, Option<Uuid>)>(
        "SELECT DISTINCT d.field,
            grimoria.character_reveal_target(c.reveal_target_id, member.joined_at) AS target
         FROM grimoria.character_disclosures d
         LEFT JOIN grimoria.visible_character_disclosure_grants g
            ON (g.campaign_id, g.subject_character_id, g.field, g.audience_character_id, g.created_at) =
               (d.campaign_id, d.subject_character_id, d.field, d.audience_character_id, d.created_at)
         LEFT JOIN grimoria.characters c ON (c.campaign_id, c.id) = (d.campaign_id, d.audience_character_id)
         LEFT JOIN grimoria.memberships member ON (member.campaign_id, member.account_id) = (c.campaign_id, c.account_id)
         WHERE d.campaign_id = $1 AND d.subject_character_id = $2
           AND d.created_by = $3 AND d.owner_joined_at = $4 AND d.revoked_at IS NULL
           AND (g.account_id IS NOT NULL OR (d.audience_character_id IS NULL AND EXISTS (
               SELECT FROM grimoria.character_disclosure_recipients r WHERE r.disclosure_id = d.id
           )))
         ORDER BY d.field, target",
    )
    .bind(campaign)
    .bind(character)
    .bind(actor.account_id)
    .bind(actor.joined_at)
    .fetch_all(&mut **tx)
    .await?;
    let (available_fields, illustration_token) =
        available_fields(tx, campaign, character, actor).await?;
    Ok(Config {
        available_fields,
        illustration_token,
        membership_epoch: actor.membership_epoch,
        grants: rows
            .into_iter()
            .map(|(field, target)| GrantView {
                field,
                audience: Audience::from_target(target),
            })
            .collect(),
    })
}

async fn available_fields(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    character: Uuid,
    actor: &GameActor,
) -> Result<(Vec<Field>, Option<Uuid>)> {
    let (illustration, classes, level) = sqlx::query_as::<_, (Option<Uuid>, bool, bool)>(
        "SELECT illustration.token,
            grimoria.character_identity_classes($1, $2, $3, false, sheet.build) IS NOT NULL,
            grimoria.character_identity_level(sheet.state) IS NOT NULL
         FROM grimoria.characters c
         LEFT JOIN grimoria.character_sheets sheet ON sheet.character_id = c.id
         LEFT JOIN grimoria.character_illustrations illustration
            ON (illustration.campaign_id, illustration.character_id) = (c.campaign_id, c.id)
            AND illustration.uploaded_by = c.account_id
         WHERE c.campaign_id = $1 AND c.id = $2",
    )
    .bind(campaign)
    .bind(character)
    .bind(actor.account_id)
    .fetch_one(&mut **tx)
    .await?;
    let mut fields = vec![Field::Name];
    for (available, field) in [
        (illustration.is_some(), Field::Illustration),
        (classes, Field::Class),
        (level, Field::Level),
    ] {
        if available {
            fields.push(field);
        }
    }
    Ok((fields, illustration))
}

async fn grant(
    State(pool): State<PgPool>,
    Path((campaign, character)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
    Json(input): Json<Mutation>,
) -> Result<Json<Config>> {
    mutate(&pool, &headers, campaign, character, input, true).await
}

async fn revoke(
    State(pool): State<PgPool>,
    Path((campaign, character)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
    Json(input): Json<Mutation>,
) -> Result<Json<Config>> {
    mutate(&pool, &headers, campaign, character, input, false).await
}

async fn mutate(
    pool: &PgPool,
    headers: &HeaderMap,
    campaign: Uuid,
    character: Uuid,
    input: Mutation,
    sharing: bool,
) -> Result<Json<Config>> {
    let audience = input.audience()?;
    let (mut tx, actor) = game::begin(pool, headers, campaign).await?;
    let target = lock_scope(&mut tx, campaign, character, &actor, audience.target()).await?;
    game::require_enrollment(&actor, input.expected_membership_epoch)?;
    if input.field == Field::Illustration {
        let (_, current_token) = available_fields(&mut tx, campaign, character, &actor).await?;
        if current_token.is_none() || current_token != input.expected_illustration_token {
            return Err(Problem::conflict(
                "L’illustrazione è cambiata. Aggiorna la scheda.",
            ));
        }
    } else if input.expected_illustration_token.is_some() {
        return Err(Problem::bad("Il dato scelto non riguarda l’illustrazione."));
    }
    let meta = input.meta();
    let kind = if sharing { GRANTED } else { REVOKED };
    let fingerprint = (
        character,
        input.field,
        audience,
        input.expected_illustration_token,
    );
    if game::reserve(&mut tx, campaign, &actor, &meta, kind, &fingerprint)
        .await?
        .is_none()
    {
        let selection = Selection {
            campaign,
            character,
            field: input.field,
            audience,
            target,
            command_id: Some(meta.command_id),
        };
        if sharing {
            if !available_fields(&mut tx, campaign, character, &actor)
                .await?
                .0
                .contains(&input.field)
            {
                return Err(Problem::bad(
                    "Il campo non è disponibile per la rivelazione.",
                ));
            }
            share(&mut tx, &actor, &selection).await?;
        } else {
            retract(&mut tx, &actor, &selection).await?;
        }
        // A retry reads the current configuration after rechecking ownership.
        game::complete(&mut tx, campaign, &actor, &meta, &true).await?;
    }
    let result = load_config(&mut tx, campaign, character, &actor).await?;
    tx.commit().await?;
    Ok(Json(result))
}

async fn reveal_name(
    State(pool): State<PgPool>,
    Path((campaign, character)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
    Json(audience): Json<Audience>,
) -> Result<Json<Value>> {
    let (mut tx, actor) = game::begin(&pool, &headers, campaign).await?;
    let target = lock_scope(&mut tx, campaign, character, &actor, audience.target()).await?;
    let selection = Selection {
        campaign,
        character,
        field: Field::Name,
        audience,
        target,
        command_id: None,
    };
    share(&mut tx, &actor, &selection).await?;
    tx.commit().await?;
    Ok(Json(json!({"revealed": true})))
}

#[derive(sqlx::FromRow)]
struct ActiveCharacter {
    id: Uuid,
    account_id: Uuid,
    joined_at: OffsetDateTime,
}

pub(super) async fn lock_owned(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    character: Uuid,
    actor: &GameActor,
) -> Result<()> {
    lock_scope(tx, campaign, character, actor, None).await?;
    Ok(())
}

async fn lock_scope(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    character: Uuid,
    actor: &GameActor,
    target_id: Option<Uuid>,
) -> Result<Option<ActiveCharacter>> {
    if actor.is_dm {
        return Err(Problem::missing());
    }
    // A selective grant can lock two characters. Use a single ordered lookup
    // so reciprocal grants take those locks in the same order. No-key locks
    // are compatible with the recipient snapshots' foreign keys.
    let rows = sqlx::query_as::<_, ActiveCharacter>(
        "SELECT c.id, c.account_id, m.joined_at
         FROM grimoria.characters c
         JOIN grimoria.memberships m ON (m.campaign_id, m.account_id) = (c.campaign_id, c.account_id)
            AND m.role = 'player' AND m.revoked_at IS NULL
         JOIN grimoria.accounts a ON a.id = c.account_id AND NOT a.suspended
         WHERE c.campaign_id = $1 AND c.status = 'active'
            AND ((c.id = $2 AND c.account_id = $3) OR
                 (c.account_id <> $3 AND grimoria.character_reveal_target(c.reveal_target_id, m.joined_at) = $4))
         ORDER BY c.id FOR NO KEY UPDATE OF c FOR SHARE OF a",
    )
    .bind(campaign)
    .bind(character)
    .bind(actor.account_id)
    .bind(target_id)
    .fetch_all(&mut **tx)
    .await?;
    if !rows
        .iter()
        .any(|row| row.id == character && row.account_id == actor.account_id)
    {
        return Err(Problem::missing());
    }
    target_id
        .map(|_| {
            rows.into_iter()
                .find(|row| row.account_id != actor.account_id)
                .ok_or_else(Problem::missing)
        })
        .transpose()
}

struct Selection {
    campaign: Uuid,
    character: Uuid,
    field: Field,
    audience: Audience,
    target: Option<ActiveCharacter>,
    command_id: Option<Uuid>,
}

async fn share(tx: &mut Tx<'_>, actor: &GameActor, selection: &Selection) -> Result<()> {
    let target = selection.target.as_ref().map(|target| target.id);
    let granted = sqlx::query_as::<_, (OffsetDateTime, Uuid)>(include_str!("share.sql"))
        .bind(selection.campaign)
        .bind(selection.character)
        .bind(selection.field.as_str())
        .bind(target)
        .bind(actor.account_id)
        .bind(actor.joined_at)
        .fetch_all(&mut **tx)
        .await?;
    let Some((created_at, _)) = granted.first() else {
        return Ok(());
    };
    let audience = match &selection.target {
        Some(target) => DisclosureAudience::Character {
            character_id: target.id,
            joined_at: target.joined_at,
        },
        None => DisclosureAudience::Campaign,
    };
    record(
        tx,
        actor,
        selection,
        Some(Disclosure {
            field: selection.field.as_str(),
            grant_created_at: *created_at,
            audience,
            value: Value::Null,
        }),
    )
    .await?;
    if selection.field == Field::Name {
        audit(
            tx,
            actor.account_id,
            Some(selection.campaign),
            "character.name.reveal",
            selection.character,
        )
        .await?;
    }
    for (_, recipient) in granted {
        invalidate_for(tx, selection.campaign, recipient).await?;
    }
    Ok(())
}

async fn retract(tx: &mut Tx<'_>, actor: &GameActor, selection: &Selection) -> Result<()> {
    let target = selection.target.as_ref().map(|target| target.id);
    let (revoked, recipients) = revoke_grants(
        tx,
        actor,
        selection.campaign,
        selection.character,
        selection.field,
        target,
        false,
    )
    .await?;
    if revoked {
        record(tx, actor, selection, None).await?;
        for recipient in recipients {
            invalidate_for(tx, selection.campaign, recipient).await?;
        }
    }
    Ok(())
}

/// An uploaded image is a new piece of content. Replacing and removing it
/// both end all grants to the preceding image.
pub(super) async fn reset_illustration(
    tx: &mut Tx<'_>,
    actor: &GameActor,
    campaign: Uuid,
    character: Uuid,
) -> Result<Vec<Uuid>> {
    let (_, recipients) = revoke_grants(
        tx,
        actor,
        campaign,
        character,
        Field::Illustration,
        None,
        true,
    )
    .await?;
    Ok(recipients)
}

async fn revoke_grants(
    tx: &mut Tx<'_>,
    actor: &GameActor,
    campaign: Uuid,
    character: Uuid,
    field: Field,
    target: Option<Uuid>,
    all_audiences: bool,
) -> Result<(bool, Vec<Uuid>)> {
    Ok(sqlx::query_as(
        "WITH viewers AS MATERIALIZED (
            SELECT DISTINCT account_id FROM grimoria.visible_character_disclosure_grants
            WHERE campaign_id = $1 AND subject_character_id = $2 AND field = $3
                AND ($7 OR audience_character_id IS NOT DISTINCT FROM $4)
         ), revoked AS (
            UPDATE grimoria.character_disclosures SET revoked_at = clock_timestamp()
            WHERE campaign_id = $1 AND subject_character_id = $2 AND field = $3
                AND ($7 OR audience_character_id IS NOT DISTINCT FROM $4)
                AND created_by = $5 AND owner_joined_at = $6 AND revoked_at IS NULL
            RETURNING id
         )
         SELECT EXISTS (SELECT FROM revoked),
             ARRAY(SELECT account_id FROM viewers ORDER BY account_id)",
    )
    .bind(campaign)
    .bind(character)
    .bind(field.as_str())
    .bind(target)
    .bind(actor.account_id)
    .bind(actor.joined_at)
    .bind(all_audiences)
    .fetch_one(&mut **tx)
    .await?)
}

async fn record(
    tx: &mut Tx<'_>,
    actor: &GameActor,
    selection: &Selection,
    disclosure: Option<Disclosure>,
) -> Result<()> {
    let granted = disclosure.is_some();
    let field = selection.field.as_str();
    let audience = selection.audience.as_str();
    let session_id = game::live_session(tx, selection.campaign).await?;
    game::record_event(
        tx,
        selection.campaign,
        actor,
        GameEvent {
            kind: if granted { GRANTED } else { REVOKED },
            session_id,
            character_id: Some(selection.character),
            command_id: selection.command_id,
            before: json!({"field":field, "audience":audience, "granted":!granted}),
            after: json!({"field":field, "audience":audience, "granted":granted}),
            disclosure,
        },
    )
    .await?;
    game::changed_for_character(
        tx,
        selection.campaign,
        actor.account_id,
        "character.sheet_changed",
    )
    .await
}

type DisclosedStats = BTreeMap<Uuid, (Option<Vec<String>>, Option<i32>)>;

pub(crate) async fn visible_stats(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    character: Uuid,
) -> Result<DisclosedStats> {
    let rows = sqlx::query_as::<_, (Uuid, Option<Vec<String>>, Option<i32>)>(
        "SELECT g.account_id,
            CASE WHEN bool_or(g.field = 'class')
                THEN grimoria.character_identity_classes($1, $2, g.account_id, false, s.build) END,
            CASE WHEN bool_or(g.field = 'level')
                THEN grimoria.character_identity_level(s.state) END
         FROM grimoria.visible_character_disclosure_grants g
         JOIN grimoria.character_sheets s ON (s.campaign_id, s.character_id) = (g.campaign_id, g.subject_character_id)
         WHERE g.campaign_id = $1 AND g.subject_character_id = $2 AND g.field IN ('class','level')
         GROUP BY g.account_id, s.build, s.state",
    )
    .bind(campaign)
    .bind(character)
    .fetch_all(&mut **tx)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(account, class, level)| (account, (class, level)))
        .collect())
}

/// Only public values that actually changed invalidate a recipient. A private
/// advancement or catalog change is not revealed through a shared cursor.
pub(crate) async fn invalidate_changed_stats(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    character: Uuid,
    before: DisclosedStats,
) -> Result<()> {
    let after = visible_stats(tx, campaign, character).await?;
    let mut candidates = before
        .keys()
        .chain(after.keys())
        .copied()
        .collect::<Vec<_>>();
    candidates.sort_unstable();
    candidates.dedup();
    for account in candidates {
        let prior = before.get(&account).cloned().unwrap_or_default();
        let current = after.get(&account).cloned().unwrap_or_default();
        if prior != current {
            invalidate_for(tx, campaign, account).await?;
        }
    }
    Ok(())
}
