use axum::{
    Json, Router,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    routing::{get, post},
};
use serde::{Deserialize, Serialize};
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

use super::{
    Problem, Result,
    auth::{authenticate, authenticate_in},
    campaigns::role_in,
    events::{invalidate, invalidate_for},
    options::require_module_tx,
};

mod disclosure;
mod illustration;

pub(crate) use disclosure::{invalidate_changed_stats, visible_stats};

pub fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/v1/campaigns/{campaign}/people", get(get_people))
        .route(
            "/api/v1/campaigns/{campaign}/identity",
            get(get_identity).put(put_identity),
        )
        .route(
            "/api/v1/campaigns/{campaign}/characters",
            get(list_characters).post(create_character),
        )
        .route(
            "/api/v1/campaigns/{campaign}/characters/{character}/activate",
            post(activate_character),
        )
        .route(
            "/api/v1/campaigns/{campaign}/characters/{character}/archive",
            post(archive_character),
        )
        .merge(disclosure::routes())
        .merge(illustration::routes())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PeopleView {
    pub viewer_account_id: Uuid,
    pub active_character_id: Option<Uuid>,
    pub people: Vec<PersonView>,
}

#[derive(Serialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct PersonView {
    pub account_id: Uuid,
    pub role: String,
    pub display_name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub account_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub active_character_id: Option<Uuid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub character_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub character_classes: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub character_level: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub character_illustration_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub character_illustration_focus: Option<Vec<i16>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reveal_target_id: Option<Uuid>,
}

async fn get_people(
    State(pool): State<PgPool>,
    Path(campaign): Path<Uuid>,
    headers: HeaderMap,
) -> Result<Json<PeopleView>> {
    let actor = authenticate(&pool, &headers).await?;
    Ok(Json(project(&pool, campaign, actor.id).await?))
}

pub async fn project(pool: &PgPool, campaign: Uuid, viewer: Uuid) -> Result<PeopleView> {
    let people = sqlx::query_as::<_, PersonView>(include_str!("people/project.sql"))
        .bind(campaign)
        .bind(viewer)
        .fetch_all(pool)
        .await?;
    let me = people
        .iter()
        .find(|person| person.account_id == viewer)
        .ok_or_else(Problem::missing)?;
    Ok(PeopleView {
        viewer_account_id: viewer,
        active_character_id: me.active_character_id,
        people,
    })
}

pub async fn active_character(
    pool: &PgPool,
    campaign: Uuid,
    account: Uuid,
) -> Result<Option<Uuid>> {
    sqlx::query_scalar(
        "SELECT c.id
        FROM grimoria.memberships m
        JOIN grimoria.accounts a ON a.id = m.account_id AND NOT a.suspended
        LEFT JOIN grimoria.characters c ON c.campaign_id = m.campaign_id
            AND c.account_id = m.account_id AND c.status = 'active' AND m.role = 'player'
        WHERE m.campaign_id = $1 AND m.account_id = $2 AND m.revoked_at IS NULL",
    )
    .bind(campaign)
    .bind(account)
    .fetch_optional(pool)
    .await?
    .ok_or_else(Problem::missing)
}

#[derive(Serialize, sqlx::FromRow)]
struct Identity {
    mode: String,
    alias: Option<String>,
}

impl Default for Identity {
    fn default() -> Self {
        Self {
            mode: "account".into(),
            alias: None,
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum IdentityMode {
    Account,
    Character,
    Alias,
}

impl IdentityMode {
    fn as_str(&self) -> &'static str {
        match self {
            Self::Account => "account",
            Self::Character => "character",
            Self::Alias => "alias",
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct IdentityInput {
    mode: IdentityMode,
    alias: Option<String>,
}

async fn get_identity(
    State(pool): State<PgPool>,
    Path(campaign): Path<Uuid>,
    headers: HeaderMap,
) -> Result<Json<Identity>> {
    let mut tx = pool.begin().await?;
    let actor = authenticate_in(&mut tx, &headers).await?;
    let role = role_in(&mut tx, campaign, actor.id).await?;
    let identity = if role == "player" {
        sqlx::query_as(
            "SELECT mode, alias FROM grimoria.public_identities
            WHERE campaign_id = $1 AND account_id = $2",
        )
        .bind(campaign)
        .bind(actor.id)
        .fetch_optional(&mut *tx)
        .await?
        .unwrap_or_default()
    } else {
        Identity::default()
    };
    tx.commit().await?;
    Ok(Json(identity))
}

async fn put_identity(
    State(pool): State<PgPool>,
    Path(campaign): Path<Uuid>,
    headers: HeaderMap,
    Json(input): Json<IdentityInput>,
) -> Result<Json<Identity>> {
    let mut tx = pool.begin().await?;
    let actor = authenticate_in(&mut tx, &headers).await?;
    let alias = input
        .alias
        .as_deref()
        .map(|alias| validate_text(alias, "L’alias deve contenere tra 1 e 100 caratteri."))
        .transpose()?;
    if matches!(input.mode, IdentityMode::Alias) && alias.is_none() {
        return Err(Problem::bad("Inserisci un alias per questa modalità."));
    }

    if role_in(&mut tx, campaign, actor.id).await? != "player" {
        return Err(Problem::forbidden());
    }
    let identity = Identity {
        mode: input.mode.as_str().into(),
        alias,
    };
    let changed = sqlx::query(
        "INSERT INTO grimoria.public_identities AS existing (campaign_id, account_id, mode, alias)
        VALUES ($1, $2, $3, $4)
        ON CONFLICT (campaign_id, account_id) DO UPDATE SET mode = EXCLUDED.mode, alias = EXCLUDED.alias
        WHERE (existing.mode, existing.alias) IS DISTINCT FROM (EXCLUDED.mode, EXCLUDED.alias)",
    )
    .bind(campaign)
    .bind(actor.id)
    .bind(&identity.mode)
    .bind(&identity.alias)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    if changed != 0 {
        invalidate(&mut tx, campaign).await?;
    }
    tx.commit().await?;
    Ok(Json(identity))
}

fn validate_text(value: &str, message: &str) -> Result<String> {
    let value = value.trim();
    if value.is_empty() || value.chars().count() > 100 || value.chars().any(char::is_control) {
        return Err(Problem::bad(message));
    }
    Ok(value.into())
}

#[derive(Serialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
struct Character {
    id: Uuid,
    account_id: Uuid,
    name: String,
    status: String,
    sheet_backed: bool,
}

#[derive(Serialize)]
struct Characters {
    characters: Vec<Character>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct NewCharacter {
    name: String,
    account_id: Option<Uuid>,
}

async fn list_characters(
    State(pool): State<PgPool>,
    Path(campaign): Path<Uuid>,
    headers: HeaderMap,
) -> Result<Json<Characters>> {
    let mut tx = pool.begin().await?;
    let actor = authenticate_in(&mut tx, &headers).await?;
    let role = role_in(&mut tx, campaign, actor.id).await?;
    let characters = sqlx::query_as(
        "SELECT c.id, c.account_id, c.name, c.status, s.character_id IS NOT NULL AS sheet_backed
        FROM grimoria.characters c
        LEFT JOIN grimoria.character_sheets s ON s.character_id = c.id
        WHERE c.campaign_id = $1 AND ($2 = 'dm' OR c.account_id = $3)
        ORDER BY c.created_at, c.id",
    )
    .bind(campaign)
    .bind(&role)
    .bind(actor.id)
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(Json(Characters { characters }))
}

async fn create_character(
    State(pool): State<PgPool>,
    Path(campaign): Path<Uuid>,
    headers: HeaderMap,
    Json(input): Json<NewCharacter>,
) -> Result<(StatusCode, Json<Character>)> {
    let mut tx = pool.begin().await?;
    let actor = authenticate_in(&mut tx, &headers).await?;
    let name = validate_text(&input.name, "Il nome deve contenere tra 1 e 100 caratteri.")?;
    let role = role_in(&mut tx, campaign, actor.id).await?;
    let owner = input.account_id.unwrap_or(actor.id);
    if role != "dm" && owner != actor.id {
        return Err(Problem::forbidden());
    }
    if builder_handles_creation(&mut tx, campaign).await? {
        return Err(Problem::conflict(
            "Usa il Builder per creare un personaggio nella campagna.",
        ));
    }
    let character: Character = sqlx::query_as(
        "INSERT INTO grimoria.characters (id, campaign_id, account_id, name)
        SELECT $1, m.campaign_id, m.account_id, $4
        FROM grimoria.memberships m
        JOIN grimoria.accounts a ON a.id = m.account_id AND NOT a.suspended
        WHERE m.campaign_id = $2 AND m.account_id = $3 AND m.role = 'player' AND m.revoked_at IS NULL
        RETURNING id, account_id, name, status, false AS sheet_backed",
    )
    .bind(Uuid::new_v4())
    .bind(campaign)
    .bind(owner)
    .bind(&name)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(Problem::missing)?;
    invalidate_character_lists(&mut tx, campaign, owner).await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(character)))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Empty {}

async fn activate_character(
    State(pool): State<PgPool>,
    Path((campaign, character)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
    Json(_): Json<Empty>,
) -> Result<Json<Character>> {
    Ok(Json(
        transition(&pool, &headers, campaign, character, "active").await?,
    ))
}

async fn archive_character(
    State(pool): State<PgPool>,
    Path((campaign, character)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
    Json(_): Json<Empty>,
) -> Result<Json<Character>> {
    Ok(Json(
        transition(&pool, &headers, campaign, character, "archived").await?,
    ))
}

async fn transition(
    pool: &PgPool,
    headers: &HeaderMap,
    campaign: Uuid,
    character: Uuid,
    next_status: &str,
) -> Result<Character> {
    let mut tx = pool.begin().await?;
    let actor = authenticate_in(&mut tx, headers).await?;
    let role = role_in(&mut tx, campaign, actor.id).await?;
    let builder_handles_activation =
        next_status == "active" && builder_handles_creation(&mut tx, campaign).await?;
    let archive_for_catalog_review = next_status == "archived"
        && role == "dm"
        && crate::platform::catalog::provenance::conflicts(&mut tx, campaign)
            .await?
            .iter()
            .any(|row| row.character_id == Some(character));
    let mut character: Character = sqlx::query_as(
        "SELECT c.id, c.account_id, c.name, c.status, false AS sheet_backed
        FROM grimoria.characters c
        LEFT JOIN grimoria.memberships m ON m.campaign_id = c.campaign_id
            AND m.account_id = c.account_id AND m.role = 'player' AND m.revoked_at IS NULL
        LEFT JOIN grimoria.accounts a ON a.id = c.account_id AND NOT a.suspended
        WHERE c.campaign_id = $1 AND c.id = $2
          AND ($5 OR (m.account_id IS NOT NULL AND a.id IS NOT NULL AND ($3 = 'dm' OR c.account_id = $4)))
        FOR UPDATE OF c",
    )
    .bind(campaign)
    .bind(character)
    .bind(&role)
    .bind(actor.id)
    .bind(archive_for_catalog_review)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(Problem::missing)?;

    // Check after taking the character lock so concurrent adoption is visible.
    character.sheet_backed = sqlx::query_scalar(
        "SELECT EXISTS (SELECT FROM grimoria.character_sheets WHERE character_id=$1)",
    )
    .bind(character.id)
    .fetch_one(&mut *tx)
    .await?;
    if character.status == next_status {
        tx.commit().await?;
        return Ok(character);
    }
    if character.sheet_backed && !archive_for_catalog_review {
        return Err(Problem::conflict(
            "Gestisci lo stato del personaggio dalla sua scheda.",
        ));
    }
    if builder_handles_activation {
        return Err(Problem::conflict(
            "Usa il Builder per attivare un personaggio nella campagna.",
        ));
    }
    if character.status == "archived" {
        return Err(Problem::conflict(
            "Un personaggio archiviato non può tornare attivo.",
        ));
    }
    if let Err(error) =
        sqlx::query("UPDATE grimoria.characters SET status = $3 WHERE campaign_id = $1 AND id = $2")
            .bind(campaign)
            .bind(character.id)
            .bind(next_status)
            .execute(&mut *tx)
            .await
    {
        if error
            .as_database_error()
            .and_then(|error| error.constraint())
            == Some("characters_one_active")
        {
            return Err(Problem::conflict(
                "Hai già un personaggio attivo in questa campagna.",
            ));
        }
        return Err(error.into());
    }
    if character.status == "active" || next_status == "active" {
        invalidate(&mut tx, campaign).await?;
    } else {
        invalidate_character_lists(&mut tx, campaign, character.account_id).await?;
    }
    if archive_for_catalog_review {
        crate::platform::events::audit(
            &mut tx,
            actor.id,
            Some(campaign),
            "builder.sheet.archived_for_catalog_review",
            character.id,
        )
        .await?;
    }
    tx.commit().await?;
    character.status = next_status.into();
    Ok(character)
}

async fn builder_handles_creation(
    tx: &mut Transaction<'_, Postgres>,
    campaign: Uuid,
) -> Result<bool> {
    match require_module_tx(tx, campaign, "character-builder").await {
        Ok(()) => {}
        Err(problem) if problem.status == StatusCode::NOT_FOUND => return Ok(false),
        Err(problem) => return Err(problem),
    }
    Ok(sqlx::query_scalar(
        "SELECT EXISTS (SELECT FROM grimoria.campaign_catalog_locks WHERE campaign_id=$1)",
    )
    .bind(campaign)
    .fetch_one(&mut **tx)
    .await?)
}

async fn invalidate_character_lists(
    tx: &mut Transaction<'_, Postgres>,
    campaign: Uuid,
    owner: Uuid,
) -> Result<()> {
    let accounts = sqlx::query_scalar::<_, Uuid>(
        "SELECT m.account_id FROM grimoria.memberships m
        JOIN grimoria.accounts a ON a.id = m.account_id AND NOT a.suspended
        WHERE m.campaign_id = $1 AND m.revoked_at IS NULL
            AND (m.role = 'dm' OR m.account_id = $2)
        ORDER BY m.account_id",
    )
    .bind(campaign)
    .bind(owner)
    .fetch_all(&mut **tx)
    .await?;
    for account in accounts {
        invalidate_for(tx, campaign, account).await?;
    }
    Ok(())
}
