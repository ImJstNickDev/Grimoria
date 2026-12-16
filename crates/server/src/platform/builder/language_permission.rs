use std::collections::{BTreeMap, BTreeSet};

use axum::{
    Json, Router,
    extract::{Path, State},
    http::HeaderMap,
    routing::get,
};
use grimoria_compendium::builder::{EntryRef, LanguageChoicePermission};
use serde::{Deserialize, Serialize};
use sqlx::{FromRow, PgPool, Postgres, Transaction, types::Json as DbJson};
use time::OffsetDateTime;
use uuid::Uuid;

use super::{catalog::ResolvedCatalog, drafts, storage};
use crate::platform::{
    Problem, Result,
    events::{audit, changed_for, changed_for_dms},
};

type Tx<'a> = Transaction<'a, Postgres>;

macro_rules! permission_rows {
    ($scope:literal) => {
        concat!(
            "SELECT p.id,p.source_release_id,p.language_release_id,p.reason,(p.revoked_at IS NOT NULL) AS revoked,
                   jsonb_build_object('choiceId',p.choice_id,'optionId',p.option_id,
                      'source',jsonb_build_object('packId',s.pack_id,'packVersion',s.version,
                        'entryId',p.source_entry_id,'revision',p.source_revision),
                      'language',jsonb_build_object('packId',l.pack_id,'packVersion',l.version,
                        'entryId',p.language_entry_id,'revision',p.language_revision)) AS permission
             FROM grimoria.builder_language_choice_permissions p
             JOIN grimoria.catalog_releases s ON s.id=p.source_release_id
             JOIN grimoria.catalog_releases l ON l.id=p.language_release_id ",
            $scope
        )
    };
}

pub(super) fn routes() -> Router<PgPool> {
    Router::new().route(
        "/api/v1/campaigns/{campaign}/builder/drafts/{draft}/language-permissions",
        get(read).post(write),
    )
}

#[derive(FromRow, Serialize)]
#[serde(rename_all = "camelCase")]
struct Decision {
    id: Uuid,
    source_release_id: Uuid,
    language_release_id: Uuid,
    reason: String,
    revoked: bool,
    permission: DbJson<LanguageChoicePermission>,
}

impl Decision {
    fn matches_catalog(&self, catalog: &ResolvedCatalog, historical: bool) -> bool {
        let find = |reference| {
            if historical {
                catalog.find(reference)
            } else {
                catalog.find_active(reference)
            }
        };
        find(&self.permission.0.source).is_some_and(|row| row.release_id == self.source_release_id)
            && find(&self.permission.0.language)
                .is_some_and(|row| row.release_id == self.language_release_id)
    }
}

async fn active(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    account: Uuid,
    draft: Uuid,
) -> Result<Vec<Decision>> {
    let query = permission_rows!(
        "JOIN grimoria.memberships m
            ON (m.campaign_id,m.account_id,m.joined_at)=(p.campaign_id,p.account_id,p.membership_joined_at)
         JOIN grimoria.accounts a ON a.id=m.account_id AND NOT a.suspended
         WHERE (p.campaign_id,p.account_id,p.draft_id)=($1,$2,$3)
           AND m.revoked_at IS NULL AND m.role='player'
           AND p.revoked_at IS NULL AND p.acquired_character_id IS NULL"
    );
    Ok(sqlx::query_as(query)
        .bind(campaign)
        .bind(account)
        .bind(draft)
        .fetch_all(&mut **tx)
        .await?)
}

pub(super) async fn permitted(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    account: Uuid,
    draft: Uuid,
    catalog: &ResolvedCatalog,
) -> Result<BTreeSet<LanguageChoicePermission>> {
    Ok(active(tx, campaign, account, draft)
        .await?
        .into_iter()
        .filter(|row| row.matches_catalog(catalog, false))
        .map(|row| row.permission.0)
        .collect())
}

pub(super) async fn acquired(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    character: Uuid,
    catalog: &ResolvedCatalog,
) -> Result<BTreeSet<LanguageChoicePermission>> {
    Ok(acquired_rows(tx, campaign, character)
        .await?
        .into_iter()
        .filter(|row| row.matches_catalog(catalog, true))
        .map(|row| row.permission.0)
        .collect())
}

async fn acquired_rows(tx: &mut Tx<'_>, campaign: Uuid, character: Uuid) -> Result<Vec<Decision>> {
    let query = permission_rows!("WHERE (p.campaign_id,p.acquired_character_id)=($1,$2)");
    Ok(sqlx::query_as(query)
        .bind(campaign)
        .bind(character)
        .fetch_all(&mut **tx)
        .await?)
}

pub(super) async fn check_migration(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    character: Uuid,
    mapping: &BTreeMap<EntryRef, EntryRef>,
) -> Result<()> {
    let replaced_keys: BTreeSet<_> = mapping.keys().map(EntryRef::key).collect();
    if acquired_rows(tx, campaign, character)
        .await?
        .into_iter()
        .any(|row| {
            mapping.contains_key(&row.permission.0.source)
                || mapping.contains_key(&row.permission.0.language)
                || row
                    .permission
                    .0
                    .choice_id
                    .split('/')
                    .any(|part| replaced_keys.contains(part))
        })
    {
        return Err(Problem::conflict(
            "La migrazione deve conservare la lingua, la fonte e le scelte precedenti del percorso già autorizzato.",
        ));
    }
    Ok(())
}

pub(super) async fn record_acquisition(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    account: Uuid,
    draft: Uuid,
    character: Uuid,
    catalog: &ResolvedCatalog,
    used: &BTreeSet<LanguageChoicePermission>,
) -> Result<()> {
    if used.is_empty() {
        return Ok(());
    }
    let ids: Vec<_> = active(tx, campaign, account, draft)
        .await?
        .into_iter()
        .filter(|row| used.contains(&row.permission.0) && row.matches_catalog(catalog, false))
        .map(|row| row.id)
        .collect();
    if ids.len() != used.len() {
        return Err(Problem::conflict(
            "I permessi linguistici della bozza sono cambiati.",
        ));
    }
    let updated = sqlx::query(
        "UPDATE grimoria.builder_language_choice_permissions
         SET acquired_character_id=$1,draft_id=NULL
         WHERE id=ANY($2) AND revoked_at IS NULL AND acquired_character_id IS NULL",
    )
    .bind(character)
    .bind(&ids)
    .execute(&mut **tx)
    .await?;
    if updated.rows_affected() != ids.len() as u64 {
        return Err(Problem::conflict(
            "I permessi linguistici della bozza sono cambiati.",
        ));
    }
    Ok(())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Candidate {
    choice_name: String,
    language_name: String,
    source_release_id: Uuid,
    language_release_id: Uuid,
    permission: LanguageChoicePermission,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Page {
    revision: i32,
    #[serde(with = "time::serde::rfc3339")]
    membership_epoch: OffsetDateTime,
    candidates: Vec<Candidate>,
    decisions: Vec<Decision>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Change {
    revision: i32,
    #[serde(with = "time::serde::rfc3339")]
    expected_membership_epoch: OffsetDateTime,
    operation: Operation,
}

#[derive(Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
enum Operation {
    Authorize {
        permission: LanguageChoicePermission,
        source_release_id: Uuid,
        language_release_id: Uuid,
        reason: String,
    },
    Revoke {
        id: Uuid,
    },
}

async fn draft_scope(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    id: Uuid,
    actor: Uuid,
    write: bool,
) -> Result<(drafts::Draft, OffsetDateTime)> {
    let draft = drafts::get_draft(tx, campaign, actor, true, id, write).await?;
    if draft.mode != "guided" || draft.character_id.is_some() {
        return Err(Problem::missing());
    }
    let epoch = sqlx::query_scalar(
        "SELECT m.joined_at FROM grimoria.memberships m JOIN grimoria.accounts a
         ON a.id=m.account_id AND NOT a.suspended WHERE (m.campaign_id,m.account_id)=($1,$2)
           AND m.revoked_at IS NULL AND m.role='player'",
    )
    .bind(campaign)
    .bind(draft.account_id)
    .fetch_one(&mut **tx)
    .await?;
    Ok((draft, epoch))
}

async fn page(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    draft: &drafts::Draft,
    epoch: OffsetDateTime,
    catalog: &ResolvedCatalog,
) -> Result<Page> {
    let mut build: grimoria_compendium::builder::BuilderInput = drafts::deserialize(&draft.build)?;
    build.show_language_permission_candidates = true;
    let input = drafts::deserialize(&draft.policy)?;
    let report = drafts::guided_evaluation(tx, campaign, draft, &build, &input, catalog).await?;
    let candidates = report
        .result
        .choices
        .into_iter()
        .flat_map(|group| {
            group.options.into_iter().filter_map(move |option| {
                let permission = option.language_permission?;
                let language = catalog.find_active(&permission.language)?;
                let source = catalog.find_active(&permission.source)?;
                Some(Candidate {
                    choice_name: group.label.clone(),
                    language_name: language.metadata.name.clone(),
                    source_release_id: source.release_id,
                    language_release_id: language.release_id,
                    permission,
                })
            })
        })
        .collect();
    let query = permission_rows!(
        "WHERE (p.campaign_id,p.draft_id,p.account_id,p.membership_joined_at)=($1,$2,$3,$4)
         ORDER BY p.created_at DESC,p.id"
    );
    let decisions = sqlx::query_as(query)
        .bind(campaign)
        .bind(draft.id)
        .bind(draft.account_id)
        .bind(epoch)
        .fetch_all(&mut **tx)
        .await?;
    Ok(Page {
        revision: draft.revision,
        membership_epoch: epoch,
        candidates,
        decisions,
    })
}

async fn read(
    State(db): State<PgPool>,
    Path((campaign, id)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
) -> Result<Json<Page>> {
    let (mut tx, viewer) = storage::context(&db, &headers, campaign).await?;
    if !viewer.is_dm {
        return Err(Problem::forbidden());
    }
    let (draft, epoch) = draft_scope(&mut tx, campaign, id, viewer.account, false).await?;
    let catalog = drafts::guided_catalog(&mut tx, campaign, &draft).await?;
    let result = page(&mut tx, campaign, &draft, epoch, &catalog).await?;
    tx.commit().await?;
    Ok(Json(result))
}

async fn write(
    State(db): State<PgPool>,
    Path((campaign, id)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
    Json(input): Json<Change>,
) -> Result<Json<Page>> {
    let (mut tx, viewer) = storage::context(&db, &headers, campaign).await?;
    if !viewer.is_dm {
        return Err(Problem::forbidden());
    }
    let (mut draft, epoch) = draft_scope(&mut tx, campaign, id, viewer.account, true).await?;
    if (input.revision, input.expected_membership_epoch) != (draft.revision, epoch) {
        return Err(Problem::conflict(
            "La bozza o l’iscrizione sono cambiate. Riapri i permessi.",
        ));
    }
    let catalog = drafts::guided_catalog(&mut tx, campaign, &draft).await?;
    let (decision, action) = match input.operation {
        Operation::Authorize {
            permission,
            source_release_id,
            language_release_id,
            reason,
        } => {
            crate::platform::catalog::provenance::ensure_safe(&mut tx, campaign).await?;
            let reason = reason.trim();
            if !(1..=1000).contains(&reason.chars().count()) || reason.contains('\0') {
                return Err(Problem::bad(
                    "Inserisci una motivazione da 1 a 1000 caratteri.",
                ));
            }
            let candidate = page(&mut tx, campaign, &draft, epoch, &catalog)
                .await?
                .candidates
                .into_iter()
                .find(|candidate| candidate.permission == permission)
                .ok_or_else(Problem::missing)?;
            if (candidate.source_release_id, candidate.language_release_id)
                != (source_release_id, language_release_id)
            {
                return Err(Problem::conflict(
                    "La selezione delle release è cambiata. Riapri i permessi.",
                ));
            }
            let decision = Uuid::new_v4();
            let inserted = sqlx::query(
                "INSERT INTO grimoria.builder_language_choice_permissions
                 (id,campaign_id,account_id,draft_id,membership_joined_at,actor_id,reason,choice_id,option_id,
                  source_release_id,source_entry_id,source_revision,language_release_id,language_entry_id,language_revision)
                 VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15) ON CONFLICT DO NOTHING"
            ).bind(decision).bind(campaign).bind(draft.account_id).bind(id).bind(epoch).bind(viewer.account)
             .bind(reason).bind(&permission.choice_id).bind(&permission.option_id)
             .bind(source_release_id).bind(&permission.source.entry_id).bind(permission.source.revision)
             .bind(language_release_id).bind(&permission.language.entry_id).bind(permission.language.revision)
             .execute(&mut *tx).await?;
            if inserted.rows_affected() != 1 {
                return Err(Problem::conflict(
                    "Questa opzione linguistica è già autorizzata.",
                ));
            }
            (decision, "builder.language_permission.authorized")
        }
        Operation::Revoke { id: decision } => {
            let revoked = active(&mut tx, campaign, draft.account_id, id)
                .await?
                .into_iter()
                .find(|row| row.id == decision)
                .ok_or_else(Problem::missing)?;
            let updated = sqlx::query(
                "UPDATE grimoria.builder_language_choice_permissions SET revoked_at=clock_timestamp(),revoked_by=$5
                 WHERE (id,campaign_id,draft_id,membership_joined_at)=($1,$2,$3,$4)
                   AND revoked_at IS NULL AND acquired_character_id IS NULL"
            ).bind(decision).bind(campaign).bind(id).bind(epoch).bind(viewer.account)
             .execute(&mut *tx).await?;
            if updated.rows_affected() != 1 {
                return Err(Problem::missing());
            }
            let choice = &revoked.permission.0.choice_id;
            let option = &revoked.permission.0.option_id;
            if revoked.matches_catalog(&catalog, false)
                && let Some(choices) = draft
                    .build
                    .get_mut("choices")
                    .and_then(serde_json::Value::as_object_mut)
                && let Some(selected) = choices
                    .get_mut(choice)
                    .and_then(serde_json::Value::as_array_mut)
            {
                selected.retain(|id| id.as_str() != Some(option.as_str()));
                if selected.is_empty() {
                    choices.remove(choice);
                }
            }
            (decision, "builder.language_permission.revoked")
        }
    };
    draft.revision = sqlx::query_scalar(
        "UPDATE grimoria.builder_drafts SET revision=revision+1,updated_at=clock_timestamp(),build=$3
         WHERE campaign_id=$1 AND id=$2 RETURNING revision",
    )
    .bind(campaign)
    .bind(id)
    .bind(&draft.build)
    .fetch_one(&mut *tx)
    .await?;
    audit(&mut tx, viewer.account, Some(campaign), action, decision).await?;
    changed_for(&mut tx, campaign, draft.account_id, "projection.changed").await?;
    changed_for_dms(&mut tx, campaign, "projection.changed").await?;
    let answer = page(&mut tx, campaign, &draft, epoch, &catalog).await?;
    tx.commit().await?;
    Ok(Json(answer))
}
