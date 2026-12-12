use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{AssertSqlSafe, types::Json as DbJson};
use time::OffsetDateTime;
use uuid::Uuid;

use super::{Choice, LockedSheet, Outcome, Problem, RestEdition, RestKind, Result, Tx};

#[derive(sqlx::FromRow)]
pub(super) struct Candidate {
    #[sqlx(flatten)]
    pub(super) sheet: LockedSheet,
    pub(super) name: String,
    pub(super) owner_joined_at: OffsetDateTime,
}

pub(super) async fn candidates(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    selected: Option<&[Uuid]>,
) -> Result<Vec<Candidate>> {
    let locks = if selected.is_some() {
        "FOR UPDATE OF c, s FOR SHARE OF a"
    } else {
        "FOR SHARE OF c, s"
    };
    Ok(sqlx::query_as(AssertSqlSafe(format!(
        "SELECT c.id AS character_id, c.account_id, true AS active, s.mode, s.revision,
                s.build, s.state, COALESCE(s.evaluation, '{{}}'::jsonb) AS report,
                c.name, m.joined_at AS owner_joined_at
         FROM grimoria.characters c
         JOIN grimoria.character_sheets s ON (s.campaign_id, s.character_id) = (c.campaign_id, c.id)
         JOIN grimoria.memberships m ON (m.campaign_id, m.account_id) = (c.campaign_id, c.account_id)
         JOIN grimoria.accounts a ON a.id = c.account_id
         WHERE c.campaign_id = $1 AND c.status = 'active'
           AND m.role = 'player' AND m.revoked_at IS NULL AND NOT a.suspended
           AND ($2::uuid[] IS NULL OR c.id = ANY($2))
         ORDER BY c.id {locks}"
    )))
    .bind(campaign)
    .bind(selected)
    .fetch_all(&mut **tx)
    .await?)
}

pub(super) async fn configured_ruleset(tx: &mut Tx<'_>, campaign: Uuid) -> Result<Option<String>> {
    Ok(sqlx::query_scalar(
        "SELECT ruleset FROM grimoria.campaign_catalog_locks WHERE campaign_id = $1",
    )
    .bind(campaign)
    .fetch_optional(&mut **tx)
    .await?)
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct PendingChoice {
    pub(super) id: Uuid,
    pub(super) choice: Choice,
}

pub(super) fn pending_choices(choices: Vec<Choice>) -> Vec<PendingChoice> {
    choices
        .into_iter()
        .map(|choice| PendingChoice {
            id: Uuid::new_v4(),
            choice,
        })
        .collect()
}

#[derive(Deserialize, Serialize)]
pub(super) struct Changes {
    pub(super) before: Value,
    pub(super) after: Value,
}

impl Changes {
    pub(super) fn from_outcome(outcome: &Outcome) -> Self {
        Self {
            before: outcome.before.clone(),
            after: outcome.after.clone(),
        }
    }

    pub(super) fn extend(&mut self, next: &Self) -> Result<()> {
        self.before = merge_delta(&self.before, &next.before)?;
        self.after = merge_delta(&next.after, &self.after)?;
        Ok(())
    }
}

fn merge_delta(preferred: &Value, fallback: &Value) -> Result<Value> {
    let mut combined = preferred
        .as_object()
        .cloned()
        .ok_or_else(Problem::internal)?;
    for (key, value) in fallback.as_object().ok_or_else(Problem::internal)? {
        if key == "resources" {
            let resources = combined
                .entry(key.clone())
                .or_insert_with(|| json!([]))
                .as_array_mut()
                .ok_or_else(Problem::internal)?;
            for resource in value.as_array().ok_or_else(Problem::internal)? {
                if !resources
                    .iter()
                    .any(|existing| existing["resourceId"] == resource["resourceId"])
                {
                    resources.push(resource.clone());
                }
            }
        } else {
            combined.entry(key.clone()).or_insert_with(|| value.clone());
        }
    }
    Ok(Value::Object(combined))
}

#[derive(sqlx::FromRow)]
pub(super) struct Progress {
    pub(super) rest_id: Uuid,
    pub(super) session_id: Option<Uuid>,
    pub(super) kind: String,
    pub(super) requirements_confirmed: bool,
    pub(super) declared_at: OffsetDateTime,
    pub(super) owner_joined_at: OffsetDateTime,
    pub(super) edition: DbJson<RestEdition>,
    pub(super) override_reason: Option<String>,
    pub(super) pending_choices: DbJson<Vec<PendingChoice>>,
    pub(super) changes: DbJson<Changes>,
}

pub(super) async fn progress(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    character: Uuid,
    owner_enrollment: Option<OffsetDateTime>,
    rest: Option<Uuid>,
) -> Result<Vec<Progress>> {
    Ok(sqlx::query_as(
        "WITH candidates AS (
             SELECT p.rest_id, r.session_id, r.kind, r.requirements_confirmed, r.declared_at, p.owner_joined_at,
                    p.edition, p.override_reason, p.pending_choices, p.changes,
                    row_number() OVER (ORDER BY r.declared_at DESC, r.id DESC) AS position
             FROM grimoria.character_rest_progress p
             JOIN grimoria.character_rests r ON (r.campaign_id, r.id) = (p.campaign_id, p.rest_id)
             WHERE p.campaign_id = $1 AND p.character_id = $2
               AND ($3::timestamptz IS NULL OR p.owner_joined_at = $3)
               AND ($4::uuid IS NULL OR p.rest_id = $4)
         )
         SELECT rest_id, session_id, kind, requirements_confirmed, declared_at, owner_joined_at,
                edition, override_reason, pending_choices, changes
         FROM candidates
         WHERE position = 1 OR pending_choices <> '[]'::jsonb
         ORDER BY position",
    )
    .bind(campaign)
    .bind(character)
    .bind(owner_enrollment)
    .bind(rest)
    .fetch_all(&mut **tx)
    .await?)
}

impl Progress {
    pub(super) fn blocks_next_rest(&self) -> bool {
        self.pending_choices
            .iter()
            .any(|entry| entry.choice.blocks_next_rest())
    }

    pub(super) fn expire(
        &mut self,
        next: RestKind,
        requirements_confirmed: bool,
        enrollment: OffsetDateTime,
    ) -> Vec<Uuid> {
        let mut expired = Vec::new();
        self.pending_choices.retain(|entry| {
            let superseded = match entry.choice {
                Choice::RecordPortent { .. }
                | Choice::RecordD20Substitution { .. }
                | Choice::GrantResourceful { .. }
                | Choice::RestChoice { .. } => next == RestKind::Long,
                Choice::ReplaceRestProficiency { .. } => {
                    next == RestKind::Long && requirements_confirmed
                }
                Choice::AcknowledgePreparation { .. } | Choice::PrepareSpells { .. } => {
                    next == RestKind::Long || self.kind == "short"
                }
                _ => false,
            };
            if self.owner_joined_at != enrollment || superseded {
                expired.push(entry.id);
                false
            } else {
                true
            }
        });
        expired
    }

    pub(super) async fn save(
        &self,
        tx: &mut Tx<'_>,
        campaign: Uuid,
        character: Uuid,
    ) -> Result<()> {
        sqlx::query(
            "UPDATE grimoria.character_rest_progress
             SET pending_choices = $4, changes = $5
             WHERE campaign_id = $1 AND character_id = $2 AND rest_id = $3",
        )
        .bind(campaign)
        .bind(character)
        .bind(self.rest_id)
        .bind(&self.pending_choices)
        .bind(&self.changes)
        .execute(&mut **tx)
        .await?;
        Ok(())
    }
}

/// Without a resource, check only the ordinary conversion controls. With one,
/// check every pending rest choice that reserves this resource's balance.
pub(in super::super) async fn pending_resource_choice(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    sheet: &LockedSheet,
    resource: Option<Uuid>,
) -> Result<bool> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS (
             SELECT 1 FROM grimoria.character_rest_progress p
             JOIN grimoria.memberships m
                 ON m.campaign_id = p.campaign_id AND m.account_id = $3
                 AND m.joined_at = p.owner_joined_at AND m.revoked_at IS NULL
             WHERE p.campaign_id = $1 AND p.character_id = $2
               AND EXISTS (
                   SELECT FROM jsonb_array_elements(p.pending_choices) entry
                   WHERE (entry #>> '{choice,kind}' IN ('convertWildShape', 'convertResources')
                          AND (CASE WHEN $4::text IS NOT NULL THEN (entry #> '{choice,deferred}') ? $4
                               ELSE entry #>> '{choice,kind}' = 'convertWildShape'
                                    OR (entry #> '{choice,conversions}') @> jsonb_build_array(jsonb_build_object('id','slotToWildShape'))
                                    OR (entry #> '{choice,conversions}') @> jsonb_build_array(jsonb_build_object('id','wildShapeToSlot')) END))
                      OR (entry #>> '{choice,kind}' IN ('meditateForKi', 'recoverSorceryPoints')
                          AND entry #>> '{choice,resourceId}' = $4)
               )
         )",
    )
    .bind(campaign)
    .bind(sheet.character_id)
    .bind(sheet.account_id)
    .bind(resource.map(|id| id.to_string()))
    .fetch_one(&mut **tx)
    .await?)
}

pub(in super::super) async fn has_recorded_long_rest(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    character: Uuid,
) -> Result<bool> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS (
             SELECT 1 FROM grimoria.character_rest_progress p
             JOIN grimoria.character_rests r ON (r.campaign_id, r.id) = (p.campaign_id, p.rest_id)
             WHERE p.campaign_id = $1 AND p.character_id = $2 AND r.kind = 'long'
         )",
    )
    .bind(campaign)
    .bind(character)
    .fetch_one(&mut **tx)
    .await?)
}

pub(super) async fn participant_enrollment(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    account: Uuid,
) -> Result<Option<OffsetDateTime>> {
    Ok(sqlx::query_scalar(
        "SELECT m.joined_at
         FROM grimoria.memberships m
         JOIN grimoria.accounts a ON a.id = m.account_id
         WHERE m.campaign_id = $1 AND m.account_id = $2 AND m.role = 'player'
           AND m.revoked_at IS NULL AND NOT a.suspended",
    )
    .bind(campaign)
    .bind(account)
    .fetch_optional(&mut **tx)
    .await?)
}
