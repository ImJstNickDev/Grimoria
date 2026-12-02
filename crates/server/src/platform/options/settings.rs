use axum::{
    Json,
    extract::{
        Path, Query, State,
        rejection::{JsonRejection, QueryRejection},
    },
    http::HeaderMap,
};
use serde::{Deserialize, Serialize};
use sqlx::{PgConnection, PgPool, Postgres, Transaction};
use uuid::Uuid;

use super::{json_input, require_admin, require_dm_tx};
use crate::platform::{
    Problem, Result,
    auth::{authenticate, authenticate_in},
    campaigns,
    events::{audit, changed},
};

const DEFAULT_DENSITY: &str = "comfortable";

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Density {
    Comfortable,
    Compact,
}

impl Density {
    fn as_str(&self) -> &'static str {
        match self {
            Self::Comfortable => "comfortable",
            Self::Compact => "compact",
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct SettingsInput {
    // The field must be present. Explicit null resets the preference.
    #[serde(deserialize_with = "Deserialize::deserialize")]
    density: Option<Density>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct PersonalContext {
    campaign: Option<Uuid>,
    #[serde(default)]
    studio: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct SettingsView {
    density: Option<String>,
    effective_density: String,
}

#[derive(Clone, Copy)]
enum Scope {
    Instance,
    Campaign(Uuid),
    Personal {
        account: Uuid,
        campaign: Option<Uuid>,
        default_density: &'static str,
    },
}

async fn read(connection: &mut PgConnection, scope: Scope) -> Result<Json<SettingsView>> {
    let (account, campaign, default_density) = match scope {
        Scope::Instance => (None, None, DEFAULT_DENSITY),
        Scope::Campaign(id) => (None, Some(id), DEFAULT_DENSITY),
        Scope::Personal {
            account,
            campaign,
            default_density,
        } => (Some(account), campaign, default_density),
    };
    let (personal, campaign, instance): (Option<String>, Option<String>, Option<String>) =
        sqlx::query_as(
            "SELECT personal.density, campaign.density, instance.density
             FROM grimoria.instance_settings instance
             LEFT JOIN grimoria.account_settings personal ON personal.account_id = $1
             LEFT JOIN grimoria.campaign_settings campaign ON campaign.campaign_id = $2",
        )
        .bind(account)
        .bind(campaign)
        .fetch_one(connection)
        .await?;
    let effective_density = personal
        .as_ref()
        .or(campaign.as_ref())
        .or(instance.as_ref())
        .cloned()
        .unwrap_or_else(|| default_density.to_owned());
    let density = match scope {
        Scope::Instance => instance,
        Scope::Campaign(_) => campaign,
        Scope::Personal { .. } => personal,
    };
    Ok(Json(SettingsView {
        density,
        effective_density,
    }))
}

async fn personal_scope(
    tx: &mut Transaction<'_, Postgres>,
    context: std::result::Result<Query<PersonalContext>, QueryRejection>,
    account: Uuid,
) -> Result<Scope> {
    let Query(context) = context.map_err(|_| Problem::bad("Campagna non valida"))?;
    let mut default_density = DEFAULT_DENSITY;
    if let Some(campaign) = context.campaign {
        let role = campaigns::role_in(tx, campaign, account).await?;
        if context.studio && role == "dm" {
            default_density = Density::Compact.as_str();
        }
    }
    Ok(Scope::Personal {
        account,
        campaign: context.campaign,
        default_density,
    })
}

fn density_input(
    input: std::result::Result<Json<SettingsInput>, JsonRejection>,
) -> Result<Option<&'static str>> {
    let input = json_input(
        input,
        "Scegli una densità valida: comfortable, compact oppure null",
    )?;
    Ok(input.density.as_ref().map(Density::as_str))
}

pub(super) async fn get_personal(
    State(db): State<PgPool>,
    headers: HeaderMap,
    context: std::result::Result<Query<PersonalContext>, QueryRejection>,
) -> Result<Json<SettingsView>> {
    let actor = authenticate(&db, &headers).await?;
    let mut tx = db.begin().await?;
    let scope = personal_scope(&mut tx, context, actor.id).await?;
    let response = read(&mut tx, scope).await?;
    tx.commit().await?;
    Ok(response)
}

pub(super) async fn put_personal(
    State(db): State<PgPool>,
    headers: HeaderMap,
    context: std::result::Result<Query<PersonalContext>, QueryRejection>,
    input: std::result::Result<Json<SettingsInput>, JsonRejection>,
) -> Result<Json<SettingsView>> {
    let mut tx = db.begin().await?;
    let actor = authenticate_in(&mut tx, &headers).await?;
    let scope = personal_scope(&mut tx, context, actor.id).await?;
    let density = density_input(input)?;
    sqlx::query(
        "INSERT INTO grimoria.account_settings (account_id, density) VALUES ($1, $2)
         ON CONFLICT (account_id) DO UPDATE SET density = EXCLUDED.density",
    )
    .bind(actor.id)
    .bind(density)
    .execute(&mut *tx)
    .await?;
    let response = read(&mut tx, scope).await?;
    tx.commit().await?;
    Ok(response)
}

pub(super) async fn get_instance(
    State(db): State<PgPool>,
    headers: HeaderMap,
) -> Result<Json<SettingsView>> {
    let actor = authenticate(&db, &headers).await?;
    require_admin(&actor.role)?;
    let mut connection = db.acquire().await?;
    read(&mut connection, Scope::Instance).await
}

pub(super) async fn put_instance(
    State(db): State<PgPool>,
    headers: HeaderMap,
    input: std::result::Result<Json<SettingsInput>, JsonRejection>,
) -> Result<Json<SettingsView>> {
    let mut tx = db.begin().await?;
    let actor = authenticate_in(&mut tx, &headers).await?;
    require_admin(&actor.role)?;
    let density = density_input(input)?;
    let update = sqlx::query(
        "UPDATE grimoria.instance_settings SET density = $1
         WHERE singleton AND density IS DISTINCT FROM $1",
    )
    .bind(density)
    .execute(&mut *tx)
    .await?;
    if update.rows_affected() != 0 {
        audit(
            &mut tx,
            actor.id,
            None,
            "settings.instance.updated",
            Uuid::nil(),
        )
        .await?;
        let campaigns: Vec<Uuid> = sqlx::query_scalar(
            "SELECT c.id FROM grimoria.campaigns c
             LEFT JOIN grimoria.campaign_settings s ON s.campaign_id = c.id
             WHERE s.density IS NULL ORDER BY c.id",
        )
        .fetch_all(&mut *tx)
        .await?;
        for campaign in campaigns {
            changed(&mut tx, campaign, "settings.changed").await?;
        }
    }
    let response = read(&mut tx, Scope::Instance).await?;
    tx.commit().await?;
    Ok(response)
}

pub(super) async fn get_campaign(
    State(db): State<PgPool>,
    Path(campaign): Path<Uuid>,
    headers: HeaderMap,
) -> Result<Json<SettingsView>> {
    let actor = authenticate(&db, &headers).await?;
    let mut tx = db.begin().await?;
    require_dm_tx(&mut tx, campaign, &actor).await?;
    let response = read(&mut tx, Scope::Campaign(campaign)).await?;
    tx.commit().await?;
    Ok(response)
}

pub(super) async fn put_campaign(
    State(db): State<PgPool>,
    Path(campaign): Path<Uuid>,
    headers: HeaderMap,
    input: std::result::Result<Json<SettingsInput>, JsonRejection>,
) -> Result<Json<SettingsView>> {
    let mut tx = db.begin().await?;
    let actor = authenticate_in(&mut tx, &headers).await?;
    require_dm_tx(&mut tx, campaign, &actor).await?;
    let density = density_input(input)?;
    let update = sqlx::query(
        "INSERT INTO grimoria.campaign_settings (campaign_id, density) VALUES ($1, $2)
         ON CONFLICT (campaign_id) DO UPDATE SET density = EXCLUDED.density
         WHERE campaign_settings.density IS DISTINCT FROM EXCLUDED.density",
    )
    .bind(campaign)
    .bind(density)
    .execute(&mut *tx)
    .await?;
    if update.rows_affected() != 0 {
        audit(
            &mut tx,
            actor.id,
            Some(campaign),
            "settings.campaign.updated",
            campaign,
        )
        .await?;
        changed(&mut tx, campaign, "settings.changed").await?;
    }
    let response = read(&mut tx, Scope::Campaign(campaign)).await?;
    tx.commit().await?;
    Ok(response)
}
