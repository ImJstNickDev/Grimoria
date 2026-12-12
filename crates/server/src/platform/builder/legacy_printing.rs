use std::collections::BTreeSet;

use axum::{
    Json, Router,
    extract::{Path, State, rejection::JsonRejection},
    http::HeaderMap,
    routing::get,
};
use grimoria_compendium::builder::{BuilderInput, EntryRef, legacy_asi_printing_options};
use serde::{Deserialize, Serialize};
use sqlx::{FromRow, PgPool, Postgres, Transaction, types::Json as DbJson};
use time::OffsetDateTime;
use uuid::Uuid;

use super::{catalog, storage};
use crate::platform::{
    Problem, Result,
    events::{audit, changed_for, changed_for_dms},
};

type Tx<'a> = Transaction<'a, Postgres>;

pub(super) fn routes() -> Router<PgPool> {
    Router::new()
        .route(
            "/api/v1/campaigns/{campaign}/builder/drafts/{draft}/legacy-feat-printings",
            get(read_draft).post(write_draft),
        )
        .route(
            "/api/v1/campaigns/{campaign}/characters/{character}/advancement/legacy-feat-printings",
            get(read_advancement).post(write_advancement),
        )
}

#[derive(Clone, Copy)]
pub(super) enum Target {
    Draft(Uuid),
    Advancement { character: Uuid, window: Uuid },
}

impl Target {
    fn ids(self) -> (Option<Uuid>, Option<Uuid>, Option<Uuid>) {
        match self {
            Self::Draft(draft) => (Some(draft), None, None),
            Self::Advancement { character, window } => (None, Some(character), Some(window)),
        }
    }
}

#[derive(Clone, Copy)]
enum RequestScope {
    Draft(Uuid),
    Advancement(Uuid),
}

struct Scope {
    account: Uuid,
    epoch: OffsetDateTime,
    revision: i32,
    target: Target,
    build: BuilderInput,
    advancing_from: Option<u8>,
}

#[derive(Serialize, FromRow)]
#[serde(rename_all = "camelCase")]
pub(super) struct Printing {
    release_id: Uuid,
    reference: DbJson<EntryRef>,
    name: String,
    edition: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Pin {
    pub release_id: Uuid,
    #[serde(flatten)]
    pub reference: EntryRef,
}

pub(super) async fn permitted(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    account: Uuid,
    target: Target,
) -> Result<Vec<Pin>> {
    let (draft, character, window) = target.ids();
    let rows: Vec<(Uuid,DbJson<EntryRef>)> = sqlx::query_as(
        "SELECT o.release_id,jsonb_build_object('packId',r.pack_id,'packVersion',r.version,
            'entryId',o.entry_id,'revision',o.entry_revision)
         FROM grimoria.builder_legacy_feat_printings o JOIN grimoria.catalog_releases r ON r.id=o.release_id
         JOIN grimoria.memberships m ON (m.campaign_id,m.account_id)=(o.campaign_id,o.account_id)
         JOIN grimoria.accounts a ON a.id=m.account_id AND NOT a.suspended
         JOIN grimoria.game_campaign_policies p ON p.campaign_id=m.campaign_id AND p.legacy_asi_feats
         WHERE o.campaign_id=$1 AND o.account_id=$2 AND o.revoked_at IS NULL
           AND m.revoked_at IS NULL AND m.joined_at=o.membership_joined_at
           AND o.draft_id IS NOT DISTINCT FROM $3 AND o.character_id IS NOT DISTINCT FROM $4
           AND o.advancement_id IS NOT DISTINCT FROM $5",
    ).bind(campaign).bind(account).bind(draft).bind(character).bind(window).fetch_all(&mut **tx).await?;
    Ok(rows
        .into_iter()
        .map(|(release_id, DbJson(reference))| Pin {
            release_id,
            reference,
        })
        .collect())
}

#[derive(Serialize, FromRow)]
#[serde(rename_all = "camelCase")]
struct Decision {
    id: Uuid,
    actor_id: Uuid,
    name: Option<String>,
    reason: String,
    reference: DbJson<EntryRef>,
    revoked: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Page {
    revision: i32,
    #[serde(with = "time::serde::rfc3339")]
    membership_epoch: OffsetDateTime,
    advancement_id: Option<Uuid>,
    enabled: bool,
    class_plan_required: bool,
    printings: Vec<Printing>,
    decisions: Vec<Decision>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Change {
    revision: i32,
    #[serde(with = "time::serde::rfc3339")]
    expected_membership_epoch: OffsetDateTime,
    advancement_id: Option<Uuid>,
    operation: Operation,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
enum Operation {
    Authorize { reference: EntryRef, reason: String },
    Revoke { id: Uuid },
}

async fn enabled(tx: &mut Tx<'_>, campaign: Uuid) -> Result<bool> {
    Ok(sqlx::query_scalar("SELECT COALESCE((SELECT legacy_asi_feats FROM grimoria.game_campaign_policies WHERE campaign_id=$1),false)")
        .bind(campaign).fetch_one(&mut **tx).await?)
}

async fn scope(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    request: RequestScope,
    write: bool,
) -> Result<Scope> {
    let (account, revision, DbJson(build), target, advancing_from): (
        _,
        _,
        DbJson<BuilderInput>,
        _,
        _,
    ) = match request {
        RequestScope::Draft(draft) => {
            let query = if write {
                "SELECT account_id,revision,build FROM grimoria.builder_drafts WHERE campaign_id=$1 AND id=$2 AND mode='guided' AND character_id IS NULL FOR UPDATE"
            } else {
                "SELECT account_id,revision,build FROM grimoria.builder_drafts WHERE campaign_id=$1 AND id=$2 AND mode='guided' AND character_id IS NULL FOR SHARE"
            };
            let (account, revision, build) = sqlx::query_as(query)
                .bind(campaign)
                .bind(draft)
                .fetch_one(&mut **tx)
                .await?;
            (account, revision, build, Target::Draft(draft), None)
        }
        RequestScope::Advancement(character) => {
            // Same row order as the advancement preview and confirmation.
            let query = if write {
                "SELECT c.account_id,s.revision,s.build FROM grimoria.characters c JOIN grimoria.character_sheets s
                 ON (s.campaign_id,s.character_id)=(c.campaign_id,c.id)
                 WHERE c.campaign_id=$1 AND c.id=$2 AND c.status='active' FOR UPDATE OF c,s"
            } else {
                "SELECT c.account_id,s.revision,s.build FROM grimoria.characters c JOIN grimoria.character_sheets s
                 ON (s.campaign_id,s.character_id)=(c.campaign_id,c.id)
                 WHERE c.campaign_id=$1 AND c.id=$2 AND c.status='active' FOR SHARE OF c,s"
            };
            let (account, revision, build) = sqlx::query_as(query)
                .bind(campaign)
                .bind(character)
                .fetch_one(&mut **tx)
                .await?;
            let (window, from_level): (Uuid, i16) = sqlx::query_as(
                "SELECT advancement_id,advancement_from_level FROM grimoria.character_sheet_lifecycle
                 WHERE character_id=$1 AND death_state='alive'
                   AND advancement_id IS NOT NULL AND advancement_from_level BETWEEN 1 AND 19",
            )
            .bind(character)
            .fetch_optional(&mut **tx)
            .await?
            .ok_or_else(|| {
                Problem::conflict("Il Dungeon Master deve sbloccare questo passaggio di livello.")
            })?;
            (
                account,
                revision,
                build,
                Target::Advancement { character, window },
                Some(from_level as u8),
            )
        }
    };
    let epoch = sqlx::query_scalar("SELECT m.joined_at FROM grimoria.memberships m JOIN grimoria.accounts a
        ON a.id=m.account_id AND NOT a.suspended WHERE m.campaign_id=$1 AND m.account_id=$2 AND m.revoked_at IS NULL")
        .bind(campaign).bind(account).fetch_one(&mut **tx).await?;
    Ok(Scope {
        account,
        epoch,
        revision,
        target,
        build,
        advancing_from,
    })
}

async fn visible_printings(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    account: Uuid,
    reference: Option<&EntryRef>,
) -> Result<Vec<Printing>> {
    Ok(sqlx::query_as(
        "SELECT e.release_id, jsonb_build_object('packId',e.pack_id,'packVersion',e.version,
                'entryId',e.entry_id,'revision',e.revision) AS reference,
                label.summary->>'name' AS name,e.edition
         FROM grimoria.campaign_catalog_packs p
         JOIN grimoria.catalog_entry_details e ON e.release_id=p.release_id AND e.kind='feat'
         JOIN grimoria.catalog_releases r ON r.id=e.release_id
         CROSS JOIN LATERAL grimoria.catalog_localized_entry(e.release_id,e.entry_id,COALESCE(
             (SELECT language FROM grimoria.catalog_language_preferences WHERE account_id=$2),'it')) label
         WHERE p.campaign_id=$1 AND (r.campaign_id IS NULL OR r.campaign_id=$1)
           AND NOT e.operational
           AND e.edition <> '2024' AND (e.edition='2014' OR r.homebrew)
           AND ($3::text IS NULL OR (e.pack_id,e.version,e.entry_id,e.revision)=($3,$4,$5,$6))
           AND grimoria.catalog_entry_visible($1,$2,false,e.release_id,e.entry_id,e.visibility)
           AND NOT EXISTS (SELECT 1 FROM grimoria.campaign_catalog_entries active
               WHERE active.campaign_id=$1 AND active.entry_id=e.entry_id
               AND NOT grimoria.catalog_entry_visible($1,$2,false,active.release_id,active.entry_id,active.visibility))
         ORDER BY lower(label.summary->>'name'),e.pack_id,e.version,e.entry_id,e.revision",
    )
    .bind(campaign).bind(account)
    .bind(reference.map(|value| &value.pack_id)).bind(reference.map(|value| &value.pack_version))
    .bind(reference.map(|value| &value.entry_id)).bind(reference.map(|value| value.revision))
    .fetch_all(&mut **tx).await?)
}

async fn candidates(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    scope: &Scope,
    reference: Option<&EntryRef>,
) -> Result<Vec<Printing>> {
    if scope.advancing_from.is_none() && scope.build.classes.is_empty() {
        return Ok(Vec::new());
    }
    let mut visible = visible_printings(tx, campaign, scope.account, reference).await?;
    if visible.is_empty() {
        return Ok(visible);
    }
    let current = permitted(tx, campaign, scope.account, scope.target).await?;
    let current_refs: BTreeSet<_> = current.iter().map(|pin| pin.reference.clone()).collect();
    if reference.is_some_and(|reference| current_refs.contains(reference)) {
        return Err(Problem::conflict(
            "Questa revisione del talento è già autorizzata.",
        ));
    }
    let printings: Vec<_> = current
        .into_iter()
        .chain(visible.iter().map(|row| Pin {
            release_id: row.release_id,
            reference: row.reference.0.clone(),
        }))
        .collect();
    let (_, character, _) = scope.target.ids();
    let catalog =
        catalog::for_legacy_printings(tx, campaign, scope.account, character, &printings).await?;
    let proposed = catalog
        .legacy_printing_overrides
        .difference(&current_refs)
        .cloned()
        .collect();
    let mut build = scope.build.clone();
    if character.is_some() {
        build
            .historical_references
            .extend(catalog.acquired_subclasses().cloned());
    }
    let alternatives = legacy_asi_printing_options(
        &catalog.entries(),
        &build,
        scope.advancing_from,
        &current_refs,
        &proposed,
    );
    visible.retain(|row| alternatives.contains(&row.reference.0));
    Ok(visible)
}

async fn page(tx: &mut Tx<'_>, campaign: Uuid, scope: &Scope) -> Result<Page> {
    let (draft, character, window) = scope.target.ids();
    let enabled = enabled(tx, campaign).await?;
    let printings = if enabled {
        candidates(tx, campaign, scope, None).await?
    } else {
        Vec::new()
    };
    let decisions=sqlx::query_as(
        "SELECT o.id,o.actor_id,o.reason,(o.revoked_at IS NOT NULL) AS revoked,
                label.summary->>'name' AS name,
                jsonb_build_object('packId',r.pack_id,'packVersion',r.version,'entryId',o.entry_id,'revision',o.entry_revision) AS reference
         FROM grimoria.builder_legacy_feat_printings o JOIN grimoria.catalog_releases r ON r.id=o.release_id
         JOIN grimoria.catalog_entries e
           ON (e.release_id,e.entry_id,e.revision)=(o.release_id,o.entry_id,o.entry_revision)
         LEFT JOIN LATERAL grimoria.catalog_localized_entry(o.release_id,o.entry_id,COALESCE(
             (SELECT language FROM grimoria.catalog_language_preferences WHERE account_id=$2),'it')) label
           ON grimoria.catalog_entry_visible($1,$2,false,e.release_id,e.entry_id,e.visibility)
         WHERE o.campaign_id=$1 AND o.account_id=$2 AND o.membership_joined_at=$3
           AND o.draft_id IS NOT DISTINCT FROM $4 AND o.character_id IS NOT DISTINCT FROM $5
           AND o.advancement_id IS NOT DISTINCT FROM $6 ORDER BY o.created_at DESC,o.id",
    ).bind(campaign).bind(scope.account).bind(scope.epoch).bind(draft).bind(character).bind(window)
     .fetch_all(&mut **tx).await?;
    Ok(Page {
        revision: scope.revision,
        membership_epoch: scope.epoch,
        advancement_id: window,
        enabled,
        class_plan_required: scope.advancing_from.is_none() && scope.build.classes.is_empty(),
        printings,
        decisions,
    })
}

async fn read_scope(
    db: PgPool,
    campaign: Uuid,
    headers: HeaderMap,
    request: RequestScope,
) -> Result<Json<Page>> {
    let (mut tx, viewer) = storage::context(&db, &headers, campaign).await?;
    if !viewer.is_dm {
        return Err(Problem::forbidden());
    }
    let current = scope(&mut tx, campaign, request, false).await?;
    let answer = page(&mut tx, campaign, &current).await?;
    tx.commit().await?;
    Ok(Json(answer))
}

async fn write_scope(
    db: PgPool,
    campaign: Uuid,
    headers: HeaderMap,
    request: RequestScope,
    input: std::result::Result<Json<Change>, JsonRejection>,
) -> Result<Json<Page>> {
    let (mut tx, viewer) = storage::context(&db, &headers, campaign).await?;
    if !viewer.is_dm {
        return Err(Problem::forbidden());
    }
    let Json(input) = input.map_err(|_| Problem::bad("Verifica i dati della deroga di stampa."))?;
    let mut current = scope(&mut tx, campaign, request, true).await?;
    let (draft, character, window) = current.target.ids();
    if (
        input.revision,
        input.expected_membership_epoch,
        input.advancement_id,
    ) != (current.revision, current.epoch, window)
    {
        return Err(Problem::conflict(
            "La bozza, la scheda o l’iscrizione sono cambiate. Riapri le eccezioni.",
        ));
    }
    let (decision, action) = match input.operation {
        Operation::Authorize { reference, reason } => {
            crate::platform::catalog::provenance::ensure_safe(&mut tx, campaign).await?;
            if !enabled(&mut tx, campaign).await? {
                return Err(Problem::conflict(
                    "La campagna deve consentire l’alternativa dei talenti 2014.",
                ));
            }
            let reason = reason.trim();
            if !(1..=1000).contains(&reason.chars().count()) || reason.contains('\0') {
                return Err(Problem::bad(
                    "Inserisci una motivazione da 1 a 1000 caratteri.",
                ));
            }
            let printing = candidates(&mut tx, campaign, &current, Some(&reference))
                .await?
                .into_iter()
                .next()
                .ok_or_else(Problem::missing)?;
            let id = Uuid::new_v4();
            let inserted=sqlx::query(
                "INSERT INTO grimoria.builder_legacy_feat_printings(id,campaign_id,account_id,membership_joined_at,
                    draft_id,character_id,advancement_id,actor_id,reason,release_id,entry_id,entry_revision)
                 VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12) ON CONFLICT DO NOTHING",
            ).bind(id).bind(campaign).bind(current.account).bind(current.epoch).bind(draft).bind(character).bind(window)
             .bind(viewer.account).bind(reason).bind(printing.release_id).bind(&reference.entry_id).bind(reference.revision)
             .execute(&mut *tx).await?;
            if inserted.rows_affected() != 1 {
                return Err(Problem::conflict(
                    "Questa revisione del talento è già autorizzata.",
                ));
            }
            (id, "builder.legacy_feat_printing.authorized")
        }
        Operation::Revoke { id } => {
            let changed=sqlx::query(
                "UPDATE grimoria.builder_legacy_feat_printings SET revoked_at=clock_timestamp(),revoked_by=$7
                 WHERE id=$1 AND campaign_id=$2 AND membership_joined_at=$3 AND revoked_at IS NULL
                   AND draft_id IS NOT DISTINCT FROM $4 AND character_id IS NOT DISTINCT FROM $5
                   AND advancement_id IS NOT DISTINCT FROM $6",
            ).bind(id).bind(campaign).bind(current.epoch).bind(draft).bind(character).bind(window).bind(viewer.account)
             .execute(&mut *tx).await?;
            if changed.rows_affected() != 1 {
                return Err(Problem::missing());
            }
            (id, "builder.legacy_feat_printing.revoked")
        }
    };
    current.revision=match current.target {
        Target::Draft(draft)=>sqlx::query_scalar("UPDATE grimoria.builder_drafts SET revision=revision+1,
            updated_at=clock_timestamp() WHERE campaign_id=$1 AND id=$2 RETURNING revision")
            .bind(campaign).bind(draft).fetch_one(&mut *tx).await?,
        Target::Advancement {character,..}=>sqlx::query_scalar("UPDATE grimoria.character_sheets SET revision=revision+1,
            updated_at=clock_timestamp() WHERE campaign_id=$1 AND character_id=$2 RETURNING revision")
            .bind(campaign).bind(character).fetch_one(&mut *tx).await?,
    };
    audit(&mut tx, viewer.account, Some(campaign), action, decision).await?;
    let event = if draft.is_some() {
        "projection.changed"
    } else {
        "character.sheet_changed"
    };
    changed_for(&mut tx, campaign, current.account, event).await?;
    changed_for_dms(&mut tx, campaign, event).await?;
    let answer = page(&mut tx, campaign, &current).await?;
    tx.commit().await?;
    Ok(Json(answer))
}

async fn read_draft(
    State(db): State<PgPool>,
    Path((campaign, id)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
) -> Result<Json<Page>> {
    read_scope(db, campaign, headers, RequestScope::Draft(id)).await
}
async fn write_draft(
    State(db): State<PgPool>,
    Path((campaign, id)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
    input: std::result::Result<Json<Change>, JsonRejection>,
) -> Result<Json<Page>> {
    write_scope(db, campaign, headers, RequestScope::Draft(id), input).await
}
async fn read_advancement(
    State(db): State<PgPool>,
    Path((campaign, id)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
) -> Result<Json<Page>> {
    read_scope(db, campaign, headers, RequestScope::Advancement(id)).await
}
async fn write_advancement(
    State(db): State<PgPool>,
    Path((campaign, id)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
    input: std::result::Result<Json<Change>, JsonRejection>,
) -> Result<Json<Page>> {
    write_scope(db, campaign, headers, RequestScope::Advancement(id), input).await
}
