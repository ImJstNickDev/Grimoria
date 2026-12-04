use std::collections::{BTreeMap, HashMap};

use axum::{
    Json,
    extract::{Path, State, rejection::JsonRejection},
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

type Overrides = HashMap<String, bool>;

struct Module {
    id: &'static str,
    label: &'static str,
    page: &'static str,
    // None follows the availability of the dependencies until explicitly configured.
    default_enabled: Option<bool>,
    dependencies: &'static [&'static str],
}

const MODULES: &[Module] = &[
    Module {
        id: "rtdungeon",
        label: "RTDungeon",
        page: "rtdungeon",
        default_enabled: Some(true),
        dependencies: &[],
    },
    Module {
        id: "campaign-assets",
        label: "Allegati",
        page: "assets",
        default_enabled: Some(true),
        dependencies: &[],
    },
    Module {
        id: "compendium",
        label: "Compendium",
        page: "compendium",
        default_enabled: Some(true),
        dependencies: &[],
    },
    Module {
        id: "character-builder",
        label: "Character Builder",
        page: "character-builder",
        default_enabled: None,
        dependencies: &["compendium"],
    },
];

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ModuleInput {
    #[serde(deserialize_with = "Deserialize::deserialize")]
    enabled: Option<bool>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ModuleView {
    id: &'static str,
    label: &'static str,
    page: Option<&'static str>,
    enabled: bool,
    available: bool,
    dependencies: &'static [&'static str],
    #[serde(rename = "override")]
    configured_override: Option<bool>,
}

#[derive(Serialize)]
pub(super) struct ModuleList {
    modules: Vec<ModuleView>,
}

#[derive(Default)]
struct Configuration {
    instance: Overrides,
    campaign: Option<Overrides>,
}

impl Configuration {
    fn override_at_scope(&self, module: &Module) -> Option<bool> {
        self.campaign
            .as_ref()
            .unwrap_or(&self.instance)
            .get(module.id)
            .copied()
    }

    fn enabled_at_scope(&self, module: &Module) -> bool {
        self.override_at_scope(module)
            .unwrap_or(module.default_enabled.unwrap_or(true))
    }

    fn enabled(&self, module: &Module) -> bool {
        self.enabled_at_scope(module)
            && self
                .instance
                .get(module.id)
                .copied()
                .unwrap_or(module.default_enabled.unwrap_or(true))
    }
}

fn lookup<'a>(registry: &'a [Module], id: &str) -> Result<&'a Module> {
    registry
        .iter()
        .find(|module| module.id == id)
        .ok_or_else(Problem::missing)
}

fn required_module(
    registry: &[Module],
    configuration: &Configuration,
    module: &Module,
    path: &mut Vec<&'static str>,
) -> Option<&'static str> {
    if path.contains(&module.id) {
        return Some(module.id);
    }
    path.push(module.id);
    let missing = module.dependencies.iter().find_map(|dependency| {
        let child = registry.iter().find(|module| module.id == *dependency);
        let Some(child) = child.filter(|child| configuration.enabled(child)) else {
            return Some(*dependency);
        };
        required_module(registry, configuration, child, path)
    });
    path.pop();
    missing
}

fn available(registry: &[Module], configuration: &Configuration, module: &Module) -> bool {
    configuration.enabled(module)
        && required_module(registry, configuration, module, &mut Vec::new()).is_none()
}

fn validate(registry: &[Module], configuration: &Configuration) -> Result<()> {
    for module in registry
        .iter()
        .filter(|module| configuration.enabled(module))
    {
        // Upgrading an instance with an unavailable Compendium must not require
        // new overrides. An explicit request to enable its builder is validated.
        if module.default_enabled.is_none()
            && configuration.override_at_scope(module).is_none()
            && !configuration.instance.contains_key(module.id)
        {
            continue;
        }
        if let Some(dependency) = required_module(registry, configuration, module, &mut Vec::new())
        {
            return Err(Problem::conflict(&format!(
                "Il modulo {} richiede il modulo {dependency}",
                module.id,
            )));
        }
    }
    Ok(())
}

fn list(configuration: &Configuration, management: bool) -> Json<ModuleList> {
    let modules = MODULES
        .iter()
        .filter_map(|module| {
            let available = available(MODULES, configuration, module);
            if !available && !management {
                return None;
            }
            Some(ModuleView {
                id: module.id,
                label: module.label,
                page: available.then_some(module.page),
                available,
                enabled: configuration.enabled_at_scope(module),
                dependencies: module.dependencies,
                configured_override: management
                    .then(|| configuration.override_at_scope(module))
                    .flatten(),
            })
        })
        .collect();
    Json(ModuleList { modules })
}

async fn load(connection: &mut PgConnection, campaign: Option<Uuid>) -> Result<Configuration> {
    let mut configuration = Configuration {
        instance: Overrides::new(),
        campaign: campaign.map(|_| Overrides::new()),
    };
    let overrides: Vec<(bool, String, bool)> = sqlx::query_as(
        "SELECT false, module_id, enabled FROM grimoria.instance_modules
         UNION ALL
         SELECT true, module_id, enabled
         FROM grimoria.campaign_modules WHERE campaign_id = $1",
    )
    .bind(campaign)
    .fetch_all(connection)
    .await?;
    for (is_campaign, module, enabled) in overrides {
        if is_campaign {
            if let Some(campaign_values) = &mut configuration.campaign {
                campaign_values.insert(module, enabled);
            }
        } else {
            configuration.instance.insert(module, enabled);
        }
    }
    Ok(configuration)
}

async fn lock_reads(tx: &mut Transaction<'_, Postgres>) -> Result<()> {
    sqlx::query("SELECT singleton FROM grimoria.module_configuration WHERE singleton FOR SHARE")
        .fetch_one(&mut **tx)
        .await?;
    Ok(())
}

async fn lock_writes(tx: &mut Transaction<'_, Postgres>) -> Result<()> {
    sqlx::query("SELECT singleton FROM grimoria.module_configuration WHERE singleton FOR UPDATE")
        .fetch_one(&mut **tx)
        .await?;
    Ok(())
}

fn check_available(configuration: &Configuration, id: &str) -> Result<()> {
    if available(MODULES, configuration, lookup(MODULES, id)?) {
        Ok(())
    } else {
        Err(Problem::missing())
    }
}

/// Apply the same gate as campaign navigation after the caller authorizes the campaign.
pub async fn require_module(pool: &PgPool, campaign: Uuid, id: &str) -> Result<()> {
    let mut connection = pool.acquire().await?;
    check_available(&load(&mut connection, Some(campaign)).await?, id)
}

/// Keep module availability stable throughout a module command's transaction.
pub async fn require_module_tx(
    tx: &mut Transaction<'_, Postgres>,
    campaign: Uuid,
    id: &str,
) -> Result<()> {
    lock_reads(tx).await?;
    check_available(&load(tx, Some(campaign)).await?, id)
}

pub async fn module_available_tx(
    tx: &mut Transaction<'_, Postgres>,
    campaign: Uuid,
    id: &str,
) -> Result<bool> {
    lock_reads(tx).await?;
    Ok(available(
        MODULES,
        &load(tx, Some(campaign)).await?,
        lookup(MODULES, id)?,
    ))
}

pub(super) async fn get_instance(
    State(db): State<PgPool>,
    headers: HeaderMap,
) -> Result<Json<ModuleList>> {
    let actor = authenticate(&db, &headers).await?;
    require_admin(&actor.role)?;
    let mut connection = db.acquire().await?;
    Ok(list(&load(&mut connection, None).await?, true))
}

pub(super) async fn get_campaign(
    State(db): State<PgPool>,
    headers: HeaderMap,
    Path(campaign): Path<Uuid>,
) -> Result<Json<ModuleList>> {
    let actor = authenticate(&db, &headers).await?;
    let mut tx = db.begin().await?;
    let role = campaigns::role_in(&mut tx, campaign, actor.id).await?;
    let response = list(&load(&mut tx, Some(campaign)).await?, role == "dm");
    tx.commit().await?;
    Ok(response)
}

pub(super) async fn put_instance(
    State(db): State<PgPool>,
    headers: HeaderMap,
    Path(module_id): Path<String>,
    input: std::result::Result<Json<ModuleInput>, JsonRejection>,
) -> Result<Json<ModuleList>> {
    let mut tx = db.begin().await?;
    let actor = authenticate_in(&mut tx, &headers).await?;
    require_admin(&actor.role)?;
    let module = lookup(MODULES, &module_id)?;
    let requested = json_input(input, "Indica enabled con true, false oppure null")?.enabled;

    lock_writes(&mut tx).await?;
    let before = load(&mut tx, None).await?;
    if before.override_at_scope(module) == requested {
        return Ok(list(&before, true));
    }
    match requested {
        Some(enabled) => {
            sqlx::query(
                "INSERT INTO grimoria.instance_modules (module_id, enabled) VALUES ($1, $2)
                 ON CONFLICT (module_id) DO UPDATE SET enabled = EXCLUDED.enabled",
            )
            .bind(module.id)
            .bind(enabled)
            .execute(&mut *tx)
            .await?;
        }
        None => {
            sqlx::query("DELETE FROM grimoria.instance_modules WHERE module_id = $1")
                .bind(module.id)
                .execute(&mut *tx)
                .await?;
        }
    }
    let after = load(&mut tx, None).await?;
    validate(MODULES, &after)?;

    let touched = if before.enabled(module) != after.enabled(module) {
        affected_campaigns(&mut tx, &before, &after, module).await?
    } else {
        Vec::new()
    };
    audit(
        &mut tx,
        actor.id,
        None,
        "modules.instance.updated",
        Uuid::nil(),
    )
    .await?;
    for campaign in touched {
        changed(&mut tx, campaign, "modules.changed").await?;
    }
    tx.commit().await?;
    Ok(list(&after, true))
}

/// Instance changes can expose a dependency conflict in a campaign with overrides.
/// Validate those configurations and determine which navigation lists must be refreshed.
async fn affected_campaigns(
    tx: &mut Transaction<'_, Postgres>,
    before: &Configuration,
    after: &Configuration,
    module: &Module,
) -> Result<Vec<Uuid>> {
    let rows: Vec<(Uuid, Option<String>, Option<bool>)> = sqlx::query_as(
        "SELECT c.id, o.module_id, o.enabled
         FROM grimoria.campaigns c
         LEFT JOIN grimoria.campaign_modules o ON o.campaign_id = c.id",
    )
    .fetch_all(&mut **tx)
    .await?;
    let mut states = BTreeMap::<Uuid, Overrides>::new();
    for (id, module, enabled) in rows {
        let overrides = states.entry(id).or_default();
        if let Some((module, enabled)) = module.zip(enabled) {
            overrides.insert(module, enabled);
        }
    }

    let mut touched = Vec::new();
    for (id, overrides) in states {
        let previous = Configuration {
            instance: before.instance.clone(),
            campaign: Some(overrides.clone()),
        };
        let next = Configuration {
            instance: after.instance.clone(),
            campaign: Some(overrides),
        };
        validate(MODULES, &next)?;
        if available(MODULES, &previous, module) != available(MODULES, &next, module) {
            touched.push(id);
        }
    }
    Ok(touched)
}

pub(super) async fn put_campaign(
    State(db): State<PgPool>,
    headers: HeaderMap,
    Path((campaign, module_id)): Path<(Uuid, String)>,
    input: std::result::Result<Json<ModuleInput>, JsonRejection>,
) -> Result<Json<ModuleList>> {
    let mut tx = db.begin().await?;
    let actor = authenticate_in(&mut tx, &headers).await?;
    require_dm_tx(&mut tx, campaign, &actor).await?;
    let module = lookup(MODULES, &module_id)?;
    let requested = json_input(input, "Indica enabled con true, false oppure null")?.enabled;

    lock_writes(&mut tx).await?;
    let before = load(&mut tx, Some(campaign)).await?;
    if requested == Some(true)
        && !before
            .instance
            .get(module.id)
            .copied()
            .unwrap_or(module.default_enabled.unwrap_or(true))
    {
        return Err(Problem::conflict(&format!(
            "Il modulo {} deve essere abilitato nell’istanza",
            module.id,
        )));
    }
    if before.override_at_scope(module) == requested {
        return Ok(list(&before, true));
    }
    match requested {
        Some(enabled) => {
            sqlx::query(
                "INSERT INTO grimoria.campaign_modules (campaign_id, module_id, enabled)
                 VALUES ($1, $2, $3)
                 ON CONFLICT (campaign_id, module_id) DO UPDATE SET enabled = EXCLUDED.enabled",
            )
            .bind(campaign)
            .bind(module.id)
            .bind(enabled)
            .execute(&mut *tx)
            .await?;
        }
        None => {
            sqlx::query(
                "DELETE FROM grimoria.campaign_modules WHERE campaign_id = $1 AND module_id = $2",
            )
            .bind(campaign)
            .bind(module.id)
            .execute(&mut *tx)
            .await?;
        }
    }
    let configuration = load(&mut tx, Some(campaign)).await?;
    validate(MODULES, &configuration)?;
    audit(
        &mut tx,
        actor.id,
        Some(campaign),
        "modules.campaign.updated",
        campaign,
    )
    .await?;
    if available(MODULES, &before, module) != available(MODULES, &configuration, module) {
        changed(&mut tx, campaign, "modules.changed").await?;
    }
    tx.commit().await?;
    Ok(list(&configuration, true))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{body::to_bytes, response::IntoResponse};

    const SYNTHETIC: &[Module] = &[
        Module {
            id: "scene",
            label: "Scene",
            page: "scene",
            default_enabled: Some(true),
            dependencies: &["maps"],
        },
        Module {
            id: "maps",
            label: "Maps",
            page: "maps",
            default_enabled: Some(true),
            dependencies: &["storage"],
        },
        Module {
            id: "storage",
            label: "Storage",
            page: "storage",
            default_enabled: Some(true),
            dependencies: &[],
        },
    ];

    #[tokio::test]
    async fn identifies_the_transitive_dependency_missing_in_a_campaign() {
        let config = Configuration {
            instance: Overrides::new(),
            campaign: Some(Overrides::from([("storage".to_owned(), false)])),
        };
        assert!(!available(SYNTHETIC, &config, &SYNTHETIC[0]));
        let response = validate(SYNTHETIC, &config).unwrap_err().into_response();
        assert_eq!(response.status(), axum::http::StatusCode::CONFLICT);
        let body = to_bytes(response.into_body(), 4096).await.unwrap();
        let body: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert!(
            body["error"]["message"]
                .as_str()
                .unwrap()
                .contains("storage")
        );
    }

    #[tokio::test]
    async fn identifies_the_dependency_disabled_at_instance_scope() {
        let config = Configuration {
            instance: Overrides::from([("maps".to_owned(), false)]),
            campaign: Some(Overrides::new()),
        };
        assert!(!available(SYNTHETIC, &config, &SYNTHETIC[0]));
        let response = validate(SYNTHETIC, &config).unwrap_err().into_response();
        assert_eq!(response.status(), axum::http::StatusCode::CONFLICT);
        let body = to_bytes(response.into_body(), 4096).await.unwrap();
        let body: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert!(body["error"]["message"].as_str().unwrap().contains("maps"));
    }

    #[test]
    fn makes_the_module_available_when_the_dependency_chain_is_enabled() {
        let defaults = Configuration::default();
        assert!(available(SYNTHETIC, &defaults, &SYNTHETIC[0]));
        assert!(validate(SYNTHETIC, &defaults).is_ok());
    }
}
