pub(super) mod playback;
mod projection;

use std::collections::{BTreeMap, BTreeSet};

use axum::{
    Json,
    extract::{Path, State, rejection::JsonRejection},
    http::HeaderMap,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{FromRow, PgPool, types::Json as DbJson};
use time::OffsetDateTime;
use uuid::Uuid;

use super::{
    Actor, PROGRAM_CHANGED, Problem, Result, Tx, changed, content::Content, input,
    library::require_revision, narrative_notices,
};
use crate::platform::game;

pub(super) use projection::{inventory, overview, publication, publications, receipt, sessions};

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Audience {
    pub(super) account_id: Uuid,
    pub(super) character_id: Option<Uuid>,
}

#[derive(FromRow)]
pub(super) struct Recipient {
    pub(super) account_id: Uuid,
    pub(super) character_id: Option<Uuid>,
    pub(super) joined_at: OffsetDateTime,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum FromRevision {
    Draft,
    Published,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Publish {
    #[serde(flatten)]
    command: game::CommandMeta,
    expected_membership_epoch: Uuid,
    expected_program_revision: i64,
    document_id: Uuid,
    revision: Uuid,
    source: FromRevision,
    #[serde(default)]
    all: bool,
    #[serde(default)]
    recipients: Vec<Audience>,
    #[serde(default)]
    notice: narrative_notices::NoticePolicy,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Mutation {
    pub(super) id: Uuid,
    pub(super) program_revision: i64,
}

pub(super) async fn publish(
    State(pool): State<PgPool>,
    Path(campaign): Path<Uuid>,
    headers: HeaderMap,
    body: std::result::Result<Json<Publish>, JsonRejection>,
) -> Result<Json<Mutation>> {
    let (mut tx, actor) = narrative_notices::begin(&pool, &headers, campaign).await?;
    super::require_dm(&actor)?;
    let request = input(body)?;
    let result = publish_tx(&mut tx, campaign, &actor, request).await?;
    tx.commit().await?;
    Ok(Json(result))
}

pub(in crate::platform::narrative) async fn publish_tx(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &Actor,
    request: Publish,
) -> Result<Mutation> {
    super::require_dm(actor)?;
    game::require_enrollment(actor, request.expected_membership_epoch)?;
    request.notice.validate()?;
    if let Some(result) = game::reserve(
        tx,
        campaign,
        actor,
        &request.command,
        "narrative.program.publish",
        &request,
    )
    .await?
    {
        return stored(result).map(|Json(value)| value);
    }
    narrative_notices::allow_communication(tx, campaign).await?;
    let session_id = game::live_session(tx, campaign).await?;
    let program_revision = advance_program(tx, campaign, request.expected_program_revision).await?;
    let recipients = resolve_audience(tx, campaign, request.all, &request.recipients).await?;
    let (revision_id, sequence) = publish_revision(tx, campaign, actor, &request).await?;
    if request.notice.mode == "cinematic" && sequence.is_none() {
        return Err(Problem::bad(
            "Usa una sequenza per la presentazione cinematografica.",
        ));
    }
    let publication = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO grimoria.narrative_publications
             (id,campaign_id,revision_id,session_id,author_id,notice)
         VALUES ($1,$2,$3,$4,$5,$6)",
    )
    .bind(publication)
    .bind(campaign)
    .bind(revision_id)
    .bind(session_id)
    .bind(actor.account_id)
    .bind(DbJson(&request.notice))
    .execute(&mut **tx)
    .await?;

    let playback_id = if let Some(sequence) = sequence {
        Some(
            playback::create(
                tx,
                campaign,
                publication,
                program_revision,
                sequence.duration_ms(),
                sequence.ending.holds(),
            )
            .await?,
        )
    } else {
        None
    };
    let accounts: Vec<_> = recipients.iter().map(|target| target.account_id).collect();
    sqlx::query(
        "SELECT account_id FROM grimoria.narrative_targets
         WHERE campaign_id = $1 AND account_id = ANY($2) AND is_current
         ORDER BY account_id FOR UPDATE",
    )
    .bind(campaign)
    .bind(&accounts)
    .execute(&mut **tx)
    .await?;
    let active_live = active_forcing_notices(tx, campaign, &accounts).await?;
    let notices: Vec<_> = accounts
        .iter()
        .map(
            |account| match (&request.notice.mode[..], active_live.get(account)) {
                ("cinematic", _) => &request.notice,
                (_, Some(active)) if playback_id.is_some() && active.mode == "cinematic" => active,
                ("forced_live", _) => &request.notice,
                (_, Some(active)) if active.mode == "forced_live" => active,
                _ => &request.notice,
            },
        )
        .collect();
    let replaced: Vec<(Uuid, Uuid)> = sqlx::query_as(
        "UPDATE grimoria.narrative_targets SET is_current = false
         WHERE campaign_id = $1 AND account_id = ANY($2) AND is_current
         RETURNING account_id, publication_id",
    )
    .bind(campaign)
    .bind(&accounts)
    .fetch_all(&mut **tx)
    .await?;
    for (account, previous) in &replaced {
        narrative_notices::retire(tx, campaign, *account, "publication", *previous, true).await?;
    }
    let characters: Vec<_> = recipients
        .iter()
        .map(|target| target.character_id)
        .collect();
    let epochs: Vec<_> = recipients.iter().map(|target| target.joined_at).collect();
    sqlx::query(
        "INSERT INTO grimoria.narrative_targets
             (campaign_id, publication_id, account_id, character_id, joined_at, notice, playback_id)
         SELECT $1,$2,p.account,p.character,p.enrollment,p.notice,$7
         FROM unnest($3::uuid[],$4::uuid[],$5::timestamptz[],$6::jsonb[])
             AS p(account,character,enrollment,notice)",
    )
    .bind(campaign)
    .bind(publication)
    .bind(&accounts)
    .bind(&characters)
    .bind(&epochs)
    .bind(notices.iter().copied().map(DbJson).collect::<Vec<_>>())
    .bind(playback_id)
    .execute(&mut **tx)
    .await?;
    for (recipient, policy) in recipients.iter().zip(notices) {
        narrative_notices::enqueue(
            tx,
            campaign,
            session_id,
            actor.account_id,
            recipient.account_id,
            recipient.character_id,
            "publication",
            publication,
            policy,
        )
        .await?;
    }
    let previous: BTreeMap<_, _> = replaced.into_iter().collect();
    let audience: Vec<_> = recipients
        .iter()
        .map(|row| Audience {
            account_id: row.account_id,
            character_id: row.character_id,
        })
        .collect();
    game::record_event(
        tx,
        campaign,
        actor,
        game::GameEvent {
            kind: if previous.is_empty() {
                "narrative.program.published"
            } else {
                "narrative.program.replaced"
            },
            session_id,
            character_id: None,
            command_id: Some(request.command.command_id),
            before: json!({"programs": previous}),
            after: json!({"publicationId":publication,"documentId":request.document_id,
            "revisionId":revision_id,"recipients":audience,"playbackId":playback_id,"programRevision":program_revision}),
            disclosure: None,
        },
    )
    .await?;
    let result = Mutation {
        id: publication,
        program_revision,
    };
    game::complete(tx, campaign, actor, &request.command, &result).await?;
    changed(tx, campaign, &accounts, PROGRAM_CHANGED).await?;
    Ok(result)
}

async fn active_forcing_notices(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    accounts: &[Uuid],
) -> Result<BTreeMap<Uuid, narrative_notices::NoticePolicy>> {
    let rows: Vec<(Uuid, DbJson<narrative_notices::NoticePolicy>)> = sqlx::query_as(
        "SELECT t.account_id,t.notice FROM grimoria.narrative_visible_targets t
         JOIN grimoria.notifications n ON n.campaign_id = t.campaign_id
             AND n.recipient_id = t.account_id AND n.recipient_joined_at = t.joined_at
             AND n.target_kind = 'publication' AND n.target_id = t.publication_id
         WHERE t.campaign_id = $1 AND t.account_id = ANY($2) AND t.is_current
           AND n.mode IN ('forced_live','cinematic') AND n.dismissed_at IS NULL AND n.deferred_at IS NULL
         ORDER BY t.account_id FOR UPDATE OF n",
    )
    .bind(campaign)
    .bind(accounts)
    .fetch_all(&mut **tx)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(account, policy)| (account, policy.0))
        .collect())
}

async fn publish_revision(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &Actor,
    request: &Publish,
) -> Result<(Uuid, Option<super::content::Sequence>)> {
    let content = match request.source {
        FromRevision::Published => {
            sqlx::query_scalar(
                "SELECT content FROM grimoria.narrative_revisions
             WHERE campaign_id = $1 AND document_id = $2 AND id = $3",
            )
            .bind(campaign)
            .bind(request.document_id)
            .bind(request.revision)
            .fetch_one(&mut **tx)
            .await?
        }
        FromRevision::Draft => {
            let (current, content): (Uuid, DbJson<Content>) = sqlx::query_as(
                "SELECT draft_revision,content FROM grimoria.narrative_documents
                 WHERE campaign_id = $1 AND id = $2 FOR SHARE",
            )
            .bind(campaign)
            .bind(request.document_id)
            .fetch_one(&mut **tx)
            .await?;
            require_revision(current, request.revision)?;
            content
        }
    };
    content.0.validate_assets(tx, campaign, true).await?;
    content.0.validate_references(tx, campaign, actor).await?;
    if content.0.kind == super::content::Kind::Experience {
        return Err(Problem::bad("Avvia questa revisione dal Block Editor."));
    }
    let sequence = content.0.sequence.clone();
    if matches!(request.source, FromRevision::Draft) {
        sqlx::query(
            "INSERT INTO grimoria.narrative_revisions (id,campaign_id,document_id,content)
             VALUES ($1,$2,$3,$4) ON CONFLICT (id) DO NOTHING",
        )
        .bind(request.revision)
        .bind(campaign)
        .bind(request.document_id)
        .bind(content)
        .execute(&mut **tx)
        .await?;
    }
    Ok((request.revision, sequence))
}

const AUDIENCE_LIMIT: usize = 200;

pub(super) async fn resolve_audience(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    all: bool,
    selected: &[Audience],
) -> Result<Vec<Recipient>> {
    let mut recipients = if all && selected.is_empty() {
        sqlx::query_as(
            "SELECT m.account_id,c.id AS character_id,m.joined_at
             FROM grimoria.memberships m
             JOIN grimoria.accounts a ON a.id = m.account_id AND NOT a.suspended
             JOIN grimoria.characters c ON c.campaign_id = m.campaign_id
                 AND c.account_id = m.account_id AND c.status = 'active'
             WHERE m.campaign_id = $1 AND m.role = 'player' AND m.revoked_at IS NULL
             ORDER BY m.account_id LIMIT $2 FOR SHARE OF a,c",
        )
        .bind(campaign)
        .bind((AUDIENCE_LIMIT + 1) as i64)
        .fetch_all(&mut **tx)
        .await?
    } else if !all && !selected.is_empty() && selected.len() <= AUDIENCE_LIMIT {
        let accounts: BTreeSet<_> = selected.iter().map(|target| target.account_id).collect();
        if accounts.len() != selected.len() {
            return Err(Problem::bad("Seleziona un solo pubblico per giocatore."));
        }
        let accounts: Vec<_> = selected.iter().map(|target| target.account_id).collect();
        let characters: Vec<_> = selected.iter().map(|target| target.character_id).collect();
        let rows: Vec<Recipient> = sqlx::query_as(
            "SELECT m.account_id,selected.character_id,m.joined_at
             FROM unnest($2::uuid[],$3::uuid[]) AS selected(account_id,character_id)
             JOIN grimoria.memberships m ON m.campaign_id = $1 AND m.account_id = selected.account_id
                AND m.role = 'player' AND m.revoked_at IS NULL
             JOIN grimoria.accounts a ON a.id = m.account_id AND NOT a.suspended
             WHERE selected.character_id IS NULL OR EXISTS (
                 SELECT FROM grimoria.characters c
                 WHERE (c.campaign_id,c.id,c.account_id) = (m.campaign_id,selected.character_id,m.account_id)
                   AND c.status = 'active' FOR SHARE
             )
             ORDER BY m.account_id FOR SHARE OF a",
        )
        .bind(campaign)
        .bind(accounts)
        .bind(characters)
        .fetch_all(&mut **tx)
        .await?;
        if rows.len() != selected.len() {
            return Err(Problem::conflict(
                "I destinatari sono cambiati. Aggiorna il pubblico prima di inviare.",
            ));
        }
        rows
    } else {
        return Err(Problem::bad(
            "Seleziona il gruppo oppure da 1 a 200 destinatari.",
        ));
    };
    if recipients.is_empty() || recipients.len() > AUDIENCE_LIMIT {
        return Err(Problem::bad("Seleziona da 1 a 200 destinatari attivi."));
    }
    recipients.sort_by_key(|target| target.account_id);
    Ok(recipients)
}

async fn advance_program(tx: &mut Tx<'_>, campaign: Uuid, expected: i64) -> Result<i64> {
    sqlx::query(
        "INSERT INTO grimoria.narrative_program_revisions (campaign_id,revision)
         VALUES ($1,0) ON CONFLICT (campaign_id) DO NOTHING",
    )
    .bind(campaign)
    .execute(&mut **tx)
    .await?;
    sqlx::query_scalar(
        "UPDATE grimoria.narrative_program_revisions SET revision = revision + 1
         WHERE campaign_id = $1 AND revision = $2 RETURNING revision",
    )
    .bind(campaign)
    .bind(expected)
    .fetch_optional(&mut **tx)
    .await?
    .ok_or_else(|| {
        Problem::conflict("La Diretta è cambiata. Aggiorna il Program prima di riprovare.")
    })
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
enum Action {
    End,
    Hide,
    Revoke,
    Show,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Change {
    #[serde(flatten)]
    command: game::CommandMeta,
    expected_membership_epoch: Uuid,
    expected_program_revision: i64,
    action: Action,
    recipients: Option<Vec<Audience>>,
}

pub(super) async fn change(
    State(pool): State<PgPool>,
    Path((campaign, publication)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
    body: std::result::Result<Json<Change>, JsonRejection>,
) -> Result<Json<Mutation>> {
    let (mut tx, actor) = narrative_notices::begin(&pool, &headers, campaign).await?;
    super::require_dm(&actor)?;
    let request = input(body)?;
    let result = change_tx(&mut tx, campaign, publication, &actor, request).await?;
    tx.commit().await?;
    Ok(Json(result))
}

pub(in crate::platform::narrative) async fn change_tx(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    publication: Uuid,
    actor: &Actor,
    request: Change,
) -> Result<Mutation> {
    super::require_dm(actor)?;
    game::require_enrollment(actor, request.expected_membership_epoch)?;
    if let Some(result) = game::reserve(
        tx,
        campaign,
        actor,
        &request.command,
        "narrative.program.change",
        &(publication, &request),
    )
    .await?
    {
        return stored(result).map(|Json(value)| value);
    }
    if request
        .recipients
        .as_ref()
        .is_some_and(|targets| targets.is_empty() || targets.len() > AUDIENCE_LIMIT)
    {
        return Err(Problem::bad(
            "Seleziona almeno un destinatario della pubblicazione.",
        ));
    }
    let revision_id: Uuid = sqlx::query_scalar(
        "SELECT revision_id FROM grimoria.narrative_publications WHERE campaign_id = $1 AND id = $2",
    )
    .bind(campaign)
    .bind(publication)
    .fetch_one(&mut **tx)
    .await?;
    let program_revision = advance_program(tx, campaign, request.expected_program_revision).await?;
    let original: Vec<(Uuid, Option<Uuid>)> = sqlx::query_as(
        "SELECT account_id,character_id FROM grimoria.narrative_targets
         WHERE campaign_id = $1 AND publication_id = $2 ORDER BY account_id",
    )
    .bind(campaign)
    .bind(publication)
    .fetch_all(&mut **tx)
    .await?;
    let original: BTreeSet<_> = original
        .into_iter()
        .map(|(account_id, character_id)| Audience {
            account_id,
            character_id,
        })
        .collect();
    let selected = match request.recipients {
        Some(recipients) => {
            let selected: BTreeSet<_> = recipients.iter().copied().collect();
            if selected.len() != recipients.len() || !selected.is_subset(&original) {
                return Err(Problem::bad(
                    "I destinatari devono appartenere al pubblico originale.",
                ));
            }
            selected
        }
        None => original,
    };
    let accounts: Vec<_> = selected.iter().map(|row| row.account_id).collect();
    let (kind, result) = apply_action(tx, campaign, publication, request.action, &accounts).await?;
    if !matches!(request.action, Action::Show) {
        for account in &result {
            narrative_notices::retire(
                tx,
                campaign,
                *account,
                "publication",
                publication,
                matches!(request.action, Action::End),
            )
            .await?;
        }
    }
    if !result.is_empty() {
        let recipients: Vec<_> = selected
            .into_iter()
            .filter(|row| result.contains(&row.account_id))
            .collect();
        let session_id = game::live_session(tx, campaign).await?;
        game::record_event(tx, campaign, actor, game::GameEvent {
            kind,
            session_id,
            character_id: None,
            command_id: Some(request.command.command_id),
            before: Value::Null,
            after: json!({"publicationId":publication,"revisionId":revision_id,"recipients":recipients}),
            disclosure: None,
        }).await?;
    }
    let result = Mutation {
        id: publication,
        program_revision,
    };
    game::complete(tx, campaign, actor, &request.command, &result).await?;
    changed(tx, campaign, &accounts, PROGRAM_CHANGED).await?;
    Ok(result)
}

async fn apply_action(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    publication: Uuid,
    action: Action,
    accounts: &[Uuid],
) -> Result<(&'static str, Vec<Uuid>)> {
    let (kind, action) = match action {
        Action::End => ("narrative.program.ended", "end"),
        Action::Hide => ("narrative.publication.hidden", "hide"),
        Action::Revoke => ("narrative.publication.revoked", "revoke"),
        Action::Show => ("narrative.publication.shown", "show"),
    };
    let targets = sqlx::query_scalar(
        "UPDATE grimoria.narrative_targets
         SET is_current = ($4 = 'show' AND is_current),
             hidden_at = CASE $4 WHEN 'hide' THEN clock_timestamp()
                               WHEN 'show' THEN NULL ELSE hidden_at END,
             revoked_at = CASE $4 WHEN 'revoke' THEN clock_timestamp() ELSE revoked_at END
         WHERE campaign_id = $1 AND publication_id = $2 AND account_id = ANY($3)
           AND CASE $4 WHEN 'end' THEN is_current
                       WHEN 'hide' THEN hidden_at IS NULL AND revoked_at IS NULL
                       WHEN 'revoke' THEN revoked_at IS NULL
                       WHEN 'show' THEN hidden_at IS NOT NULL AND revoked_at IS NULL END
         RETURNING account_id",
    )
    .bind(campaign)
    .bind(publication)
    .bind(accounts)
    .bind(action)
    .fetch_all(&mut **tx)
    .await?;
    Ok((kind, targets))
}

fn stored(result: Value) -> Result<Json<Mutation>> {
    Ok(Json(
        serde_json::from_value(result).map_err(|_| Problem::internal())?,
    ))
}
pub(super) async fn revoke_run_publications(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    account: Uuid,
    publications: &[Uuid],
) -> Result<()> {
    let current = super::engine::persistence_revision(tx, campaign).await?;
    advance_program(tx, campaign, current).await?;
    for publication in publications {
        apply_action(tx, campaign, *publication, Action::Revoke, &[account]).await?;
        narrative_notices::retire(tx, campaign, account, "publication", *publication, false)
            .await?;
    }
    changed(tx, campaign, &[account], PROGRAM_CHANGED).await?;
    Ok(())
}

/// Ending an execution releases only the Program still owned by that execution.
pub(super) async fn end_run_publications(tx: &mut Tx<'_>, campaign: Uuid, run: Uuid) -> Result<()> {
    let owned:Vec<(Uuid,Vec<Uuid>)>=sqlx::query_as(
        "SELECT t.publication_id,array_agg(t.account_id ORDER BY t.account_id) FROM grimoria.narrative_targets t
         JOIN grimoria.narrative_run_effects e ON (e.output_id,e.character_id)=(t.publication_id,t.character_id)
         WHERE e.run_id=$1 AND e.kind='publish' AND t.campaign_id=$2 AND t.is_current GROUP BY t.publication_id ORDER BY t.publication_id")
        .bind(run).bind(campaign).fetch_all(&mut **tx).await?;
    if owned.is_empty() {
        return Ok(());
    }
    let revision = super::engine::persistence_revision(tx, campaign).await?;
    advance_program(tx, campaign, revision).await?;
    for (publication, accounts) in owned {
        let (_, ended) = apply_action(tx, campaign, publication, Action::End, &accounts).await?;
        for account in &ended {
            narrative_notices::retire(tx, campaign, *account, "publication", publication, true)
                .await?;
        }
        changed(tx, campaign, &ended, PROGRAM_CHANGED).await?;
    }
    Ok(())
}
