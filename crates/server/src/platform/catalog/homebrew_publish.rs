use std::collections::{BTreeMap, BTreeSet};

use grimoria_compendium::{Pack, ValidationError, parse_pack, validate_relations};

use super::*;
use crate::platform::catalog::store;

const IMPORTED_RELEASE: &str =
    "Questa release è già stata importata. Indica una nuova versione da pubblicare come homebrew.";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Selection {
    id: Uuid,
    version: i32,
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Scope {
    Campaign,
    Instance,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Publication {
    drafts: Vec<Selection>,
    manifest: Value,
    scope: Scope,
}

impl Publication {
    fn scope(&self, campaign: Uuid, actor: &Actor) -> Result<Option<Uuid>> {
        match self.scope {
            Scope::Campaign => Ok(Some(campaign)),
            Scope::Instance if actor.role == "owner" => Ok(None),
            Scope::Instance => Err(Problem::forbidden()),
        }
    }

    async fn selection(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        campaign: Uuid,
    ) -> Result<Vec<Draft>> {
        let ids: BTreeSet<_> = self.drafts.iter().map(|d| d.id).collect();
        if ids.is_empty() || ids.len() != self.drafts.len() {
            return Err(Problem::bad(
                "Seleziona almeno una bozza e indica ogni bozza una sola volta.",
            ));
        }
        // Co-DMs can submit overlapping packs. Lock the input rows in the same order.
        let mut rows: BTreeMap<_, _> = sqlx::query_as::<_, Draft>(
            "SELECT id,version,entry,provenance,published_release_id FROM grimoria.homebrew_drafts
             WHERE campaign_id=$1 AND id=ANY($2) ORDER BY id FOR UPDATE",
        )
        .bind(campaign)
        .bind(ids.into_iter().collect::<Vec<_>>())
        .fetch_all(&mut **tx)
        .await?
        .into_iter()
        .map(|d| (d.id, d))
        .collect();
        self.drafts
            .iter()
            .map(|s| {
                let draft = rows.remove(&s.id).ok_or_else(Problem::missing)?;
                draft.check_version(s.version)?;
                Ok(draft)
            })
            .collect()
    }
}

fn diagnostic(path: String, message: &str) -> ValidationError {
    ValidationError {
        path,
        code: "homebrew".into(),
        message: message.into(),
    }
}

async fn validate_campaign_sources(
    tx: &mut Transaction<'_, Postgres>,
    campaign: Uuid,
    scope: Option<Uuid>,
    pack: &Pack,
    drafts: &[Draft],
) -> Result<Vec<ValidationError>> {
    let mut errors = Vec::new();
    let mut external = BTreeMap::new();
    let mut origins = BTreeMap::new();
    // A campaign editor can cite entries from its locked edition and release.
    // The global installer performs its own exact dependency resolution.
    for (i, dep) in pack.manifest.dependencies.iter().enumerate() {
        let release_id: Option<Uuid> = sqlx::query_scalar(
            "SELECT r.id FROM grimoria.campaign_catalog_packs p JOIN grimoria.catalog_releases r ON p.release_id=r.id
             WHERE p.campaign_id=$1 AND r.pack_id=$2 AND r.version=$3 AND (r.campaign_id IS NULL OR r.campaign_id=$4)",
        ).bind(campaign).bind(&dep.id).bind(&dep.version).bind(scope).fetch_optional(&mut **tx).await?;
        let Some(release_id) = release_id else {
            errors.push(diagnostic(
                format!("/manifest/dependencies/{i}"),
                "Seleziona una release attiva nella campagna.",
            ));
            continue;
        };
        let entries = sqlx::query_as::<_,(String,String)>(
            "SELECT entry_id,kind FROM grimoria.campaign_catalog_entries WHERE campaign_id=$1 AND release_id=$2",
        ).bind(campaign).bind(release_id).fetch_all(&mut **tx).await?;
        for (id, kind) in entries {
            origins.insert(id.clone(), release_id);
            external.insert(id, kind);
        }
    }
    errors.extend(validate_relations(pack, &external));
    for (i, (draft, entry)) in drafts.iter().zip(&pack.entries).enumerate() {
        let Some(origin) = &draft.provenance else {
            continue;
        };
        let original_id = origin["entryId"].as_str().unwrap_or("");
        if original_id == entry.id {
            errors.push(diagnostic(
                format!("/entries/{i}/id"),
                "La variante richiede un identificativo distinto dall’origine.",
            ));
        }
        if let Some(anchor) = assets::origin(draft) {
            let pinned = origins.get(&anchor.entry_id) == Some(&anchor.release_id);
            let attached = entry
                .relations
                .iter()
                .any(|r| r.kind == "variantOf" && r.target == anchor.entry_id);
            if !pinned || !attached {
                errors.push(diagnostic(
                    format!("/entries/{i}/relations"),
                    "Mantieni il riferimento variantOf e la dipendenza dalla release originale.",
                ));
            }
        }
    }
    Ok(errors)
}

struct Candidate {
    drafts: Vec<Draft>,
    pack: Option<Pack>,
    assets: store::Assets,
    errors: Vec<ValidationError>,
}

async fn candidate(
    tx: &mut Transaction<'_, Postgres>,
    campaign: Uuid,
    scope: Option<Uuid>,
    request: &Publication,
) -> Result<Candidate> {
    let drafts = request.selection(tx, campaign).await?;
    let mut entries: Vec<_> = drafts.iter().map(|d| d.entry.clone()).collect();
    let mut manifest = request.manifest.clone();
    let retry = drafts
        .iter()
        .all(|draft| draft.published_release_id.is_some());
    let mut plan = assets::Plan::new(campaign, scope, retry);
    if !retry
        && manifest["id"]
            .as_str()
            .is_some_and(|id| id.starts_with("official."))
    {
        plan.errors.push(diagnostic(
            "/manifest/id".into(),
            "Il namespace official è riservato ai pack importati dall’Owner.",
        ));
    }
    if let Some(supplied) = manifest.get("assets")
        && !supplied.as_array().is_some_and(|files| files.is_empty())
    {
        plan.errors.push(diagnostic(
            "/manifest/assets".into(),
            "L’elenco dei file viene generato dagli allegati delle voci duplicate.",
        ));
    }
    for (index, (draft, entry)) in drafts.iter().zip(&mut entries).enumerate() {
        plan.entry(tx, draft, index, entry).await?;
    }
    if let Some(object) = manifest.as_object_mut() {
        object.insert("assets".into(), plan.manifest());
    }
    let parsed = if plan.errors.is_empty() {
        parse_pack(&json!({"manifest":manifest,"entries":entries}))
    } else {
        Err(std::mem::take(&mut plan.errors))
    };
    let (pack, errors) = match parsed {
        Ok(pack) => {
            let published: Vec<_> = drafts
                .iter()
                .filter_map(|draft| draft.published_release_id)
                .collect();
            if !published.is_empty()
                && sqlx::query_scalar::<_, bool>(
                    "SELECT EXISTS(SELECT FROM grimoria.catalog_releases WHERE id=ANY($1)
                 AND (pack_id <> $2 OR version <> $3 OR campaign_id IS DISTINCT FROM $4))",
                )
                .bind(published)
                .bind(&pack.manifest.id)
                .bind(&pack.manifest.version)
                .bind(scope)
                .fetch_one(&mut **tx)
                .await?
            {
                return Err(Problem::conflict(
                    "La bozza appartiene già a un’altra release.",
                ));
            }
            // An acknowledged, immutable publication can be retried after the campaign
            // changes manuals. The store still compares its entire canonical digest.
            let errors = if retry {
                Vec::new()
            } else {
                validate_campaign_sources(tx, campaign, scope, &pack, &drafts).await?
            };
            (Some(pack), errors)
        }
        Err(errors) => (None, errors),
    };
    let assets = if errors.is_empty() {
        plan.load(tx).await?
    } else {
        store::Assets::new()
    };
    Ok(Candidate {
        drafts,
        pack,
        assets,
        errors,
    })
}

pub(super) async fn review(
    State(pool): State<PgPool>,
    Path(campaign): Path<Uuid>,
    headers: HeaderMap,
    Json(request): Json<Publication>,
) -> Result<Json<Value>> {
    let (mut tx, actor) = dm_transaction(&pool, campaign, &headers).await?;
    let scope = request.scope(campaign, &actor)?;
    let mut candidate = candidate(&mut tx, campaign, scope, &request).await?;
    if let Some(pack) = candidate.pack.filter(|_| candidate.errors.is_empty()) {
        let imported: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT FROM grimoria.catalog_releases
             WHERE pack_id=$1 AND version=$2 AND campaign_id IS NOT DISTINCT FROM $3 AND NOT homebrew)",
        )
        .bind(&pack.manifest.id)
        .bind(&pack.manifest.version)
        .bind(scope)
        .fetch_one(&mut *tx)
        .await?;
        candidate.errors = store::preview(&mut tx, pack, candidate.assets, scope).await?;
        if imported && candidate.errors.is_empty() {
            candidate
                .errors
                .push(diagnostic("/manifest/version".into(), IMPORTED_RELEASE));
        }
    }
    let entries: Vec<_> = candidate.drafts.iter().map(|d| &d.entry).collect();
    tx.commit().await?;
    Ok(Json(
        json!({"valid":candidate.errors.is_empty(),"diagnostics":candidate.errors,"entries":entries}),
    ))
}

pub(super) async fn publish(
    State(pool): State<PgPool>,
    Path(campaign): Path<Uuid>,
    headers: HeaderMap,
    Json(request): Json<Publication>,
) -> Result<Json<Value>> {
    let (mut tx, actor) = dm_transaction(&pool, campaign, &headers).await?;
    let scope = request.scope(campaign, &actor)?;
    let candidate = candidate(&mut tx, campaign, scope, &request).await?;
    if let Some(first) = candidate.errors.first() {
        return Err(Problem::bad(&format!("{} · {}", first.path, first.message)));
    }
    let pack = candidate.pack.ok_or_else(Problem::internal)?;
    let (release_id, created) = store::install(&mut tx, pack, candidate.assets, scope).await?;
    if created {
        sqlx::query("UPDATE grimoria.catalog_releases SET homebrew=true WHERE id=$1")
            .bind(release_id)
            .execute(&mut *tx)
            .await?;
    } else {
        let homebrew: bool =
            sqlx::query_scalar("SELECT homebrew FROM grimoria.catalog_releases WHERE id=$1")
                .bind(release_id)
                .fetch_one(&mut *tx)
                .await?;
        if !homebrew {
            return Err(Problem::conflict(IMPORTED_RELEASE));
        }
    }
    let mut pending = Vec::new();
    for draft in candidate.drafts {
        match draft.published_release_id {
            Some(original) if original != release_id => {
                return Err(Problem::conflict(
                    "La bozza appartiene già a un’altra release.",
                ));
            }
            Some(_) => (),
            None => pending.push(draft.id),
        }
    }
    if !pending.is_empty() {
        sqlx::query("UPDATE grimoria.homebrew_drafts SET published_release_id=$1, updated_at=clock_timestamp() WHERE id=ANY($2)")
            .bind(release_id).bind(pending).execute(&mut *tx).await?;
        events::audit(
            &mut tx,
            actor.id,
            Some(campaign),
            "catalog.published",
            release_id,
        )
        .await?;
    }
    tx.commit().await?;
    Ok(Json(json!({"releaseId":release_id})))
}
