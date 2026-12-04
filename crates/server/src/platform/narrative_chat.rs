use super::{
    Problem, Result, assets, game, narrative,
    narrative::changed as notify,
    narrative_notices::{self as notices, NoticePolicy, Tx, begin},
    options,
};
use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, FromRequest, Path, Query, Request, State},
    handler::Handler,
    http::{HeaderMap, StatusCode},
    routing::{delete, get, put},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::PgPool;
use time::OffsetDateTime;
use uuid::Uuid;

pub(super) fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/v1/campaigns/{campaign}/narrative/chat", get(threads))
        .route(
            "/api/v1/campaigns/{campaign}/narrative/chat-policy",
            put(policy),
        )
        .route(
            "/api/v1/campaigns/{campaign}/narrative/chat/{player}",
            get(messages).post(send),
        )
        .route(
            "/api/v1/campaigns/{campaign}/narrative/chat/{player}/read",
            put(mark_read),
        )
        .route(
            "/api/v1/campaigns/{campaign}/narrative/chat/{player}/uploads",
            get(staged).post(upload.layer(DefaultBodyLimit::max(assets::MAX_UPLOAD_BODY))),
        )
        .route(
            "/api/v1/campaigns/{campaign}/narrative/chat/{player}/uploads/{id}",
            delete(discard_staged),
        )
        .route(
            "/api/v1/campaigns/{campaign}/narrative/chat/{player}/messages/{id}",
            get(one).put(change),
        )
}

#[derive(sqlx::FromRow)]
struct Thread {
    joined: OffsetDateTime,
    character: Option<Uuid>,
}
async fn thread(
    tx: &mut Tx<'_>,
    actor: &game::GameActor,
    campaign: Uuid,
    player: Uuid,
) -> Result<Thread> {
    if !actor.is_dm && player != actor.account_id {
        return Err(Problem::missing());
    }
    Ok(sqlx::query_as(
        "SELECT m.joined_at joined,(SELECT id
        FROM grimoria.characters c
        WHERE c.campaign_id=m.campaign_id AND c.account_id=m.account_id AND status='active'
        FOR SHARE) AS character
        FROM grimoria.memberships m
        JOIN grimoria.accounts a ON a.id=m.account_id
        WHERE m.campaign_id=$1 AND m.account_id=$2 AND m.role='player' AND m.revoked_at IS NULL AND NOT a.suspended
        FOR SHARE OF m,a",
    )
        .bind(campaign)
        .bind(player)
        .fetch_one(&mut **tx)
        .await?)
}

async fn threads(
    State(db): State<PgPool>,
    Path(campaign): Path<Uuid>,
    headers: HeaderMap,
) -> Result<Json<Value>> {
    let (mut tx, actor) = begin(&db, &headers, campaign).await?;
    let items: Vec<Value> = sqlx::query_scalar(
        "SELECT jsonb_build_object('id',m.account_id,'name',a.name,'recipientJoinedAt',m.joined_at,'characterId',c.id,'characterName',c.name,'unread',(
        SELECT count(*)
        FROM grimoria.narrative_messages n
        WHERE n.campaign_id=m.campaign_id
          AND n.player_id=m.account_id
          AND n.player_joined_at=m.joined_at
          AND n.author_id<>$2
          AND n.revoked_at IS NULL
          AND ($3 OR n.character_id IS NULL OR n.character_id=c.id)
        AND NOT EXISTS(SELECT 1
        FROM grimoria.narrative_chat_reads seen
        WHERE seen.viewer_id=$2 AND seen.viewer_joined_at=$4 AND seen.message_id=n.id)))
        FROM grimoria.memberships m
        JOIN grimoria.accounts a ON a.id=m.account_id AND NOT a.suspended
        LEFT JOIN grimoria.characters c ON c.account_id=m.account_id AND c.campaign_id=m.campaign_id AND c.status='active'
        WHERE m.campaign_id=$1 AND m.role='player' AND m.revoked_at IS NULL AND ($3 OR m.account_id=$2)
        ORDER BY lower(a.name),m.account_id",
    )
        .bind(campaign)
        .bind(actor.account_id)
        .bind(actor.is_dm)
        .bind(actor.joined_at)
        .fetch_all(&mut *tx)
        .await?;
    let outside: bool = sqlx::query_scalar(
        "SELECT COALESCE((SELECT narrative_between_sessions FROM grimoria.campaign_settings WHERE campaign_id=$1),true)",
    )
        .bind(campaign)
        .fetch_one(&mut *tx)
        .await?;
    Ok(Json(
        json!({"items":items,"betweenSessions":outside,"canSend":outside||game::live_session(&mut tx,campaign).await?.is_some()}),
    ))
}
#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Policy {
    expected: bool,
    between_sessions: bool,
}
async fn policy(
    State(db): State<PgPool>,
    Path(campaign): Path<Uuid>,
    headers: HeaderMap,
    Json(input): Json<Policy>,
) -> Result<StatusCode> {
    let (mut tx, actor) = game::begin_dm_write(&db, &headers, campaign).await?;
    options::require_module_tx(&mut tx, campaign, "rtdungeon").await?;
    let prev: bool = sqlx::query_scalar(
        "SELECT COALESCE((SELECT narrative_between_sessions FROM grimoria.campaign_settings WHERE campaign_id=$1),true)",
    )
        .bind(campaign)
        .fetch_one(&mut *tx)
        .await?;
    if prev != input.between_sessions {
        if prev != input.expected {
            return Err(Problem::conflict(
                "L’impostazione della campagna è cambiata.",
            ));
        }
        sqlx::query(
        "INSERT INTO grimoria.campaign_settings(campaign_id,narrative_between_sessions)
        VALUES($1,$2)
        ON CONFLICT(campaign_id) DO UPDATE SET narrative_between_sessions=EXCLUDED.narrative_between_sessions",
    )
            .bind(campaign)
            .bind(input.between_sessions)
            .execute(&mut *tx)
            .await?;
        super::events::audit(
            &mut tx,
            actor.account_id,
            Some(campaign),
            "narrative.policy",
            campaign,
        )
        .await?;
        super::events::changed(&mut tx, campaign, "narrative.policy").await?;
    }
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize, Serialize, Clone)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
enum Reference {
    Compendium {
        entry_id: String,
        release_id: Uuid,
        revision: i32,
    },
    Publication {
        publication_id: Uuid,
    },
}
async fn visible_ref(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &game::GameActor,
    r: &Reference,
) -> Result<Option<Value>> {
    let title = match r {
        Reference::Compendium {
            entry_id,
            release_id,
            revision,
        } => {
            narrative::compendium_title(tx, campaign, actor, entry_id, *release_id, *revision)
                .await?
        }
        Reference::Publication { publication_id } => {
            narrative::publication_title(tx, campaign, actor, *publication_id).await?
        }
    };
    Ok(title.map(|title| {
        let mut result = json!(r);
        result["title"] = json!(title);
        result
    }))
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Filters {
    q: Option<String>,
    session_id: Option<Uuid>,
    before: Option<Uuid>,
    limit: Option<i64>,
    pinned: Option<bool>,
}
async fn page(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &game::GameActor,
    player: Uuid,
    scope: &Thread,
    filter: &Filters,
    id: Option<Uuid>,
) -> Result<Value> {
    let q = filter.q.as_deref().unwrap_or("").trim();
    if q.chars().count() > 160 {
        return Err(Problem::bad("Ricerca troppo lunga."));
    }
    let limit = filter.limit.unwrap_or(35).clamp(1, 80);
    let mut items:Vec<Value>=sqlx::query_scalar(
        r#"WITH visible AS NOT MATERIALIZED (
        SELECT n.* FROM grimoria.narrative_messages n WHERE n.campaign_id=$1 AND n.player_id=$2 AND n.player_joined_at=$3
        AND ($4 OR n.character_id IS NULL OR n.character_id=$5) AND n.revoked_at IS NULL)
        SELECT jsonb_build_object('id',n.id,'authorId',n.author_id,'authorName',n.author_name,'authorRole',n.author_role,
        'body',n.body,'sessionId',n.session_id,'createdAt',n.created_at,'editedAt',n.edited_at,'characterId',n.character_id,
        'pinned',n.pinned,'revision',n.revision,'references',n.refs,
        'quote',(SELECT jsonb_build_object('id',src.id,'authorName',src.author_name,'body',left(src.body,160))
        FROM visible src
        WHERE src.id=n.quote_id),
        'assets',COALESCE((SELECT jsonb_agg(jsonb_build_object('id',a.id,'name',a.name,'mediaType',a.media_type,'sizeBytes',a.size_bytes)
        ORDER BY a.name,a.id)
            FROM grimoria.narrative_chat_attachments att
            JOIN grimoria.readable_assets a ON a.id=att.asset_id AND a.campaign_id=$1 AND a.account_id=$12
            WHERE att.message_id=n.id AND $13),'[]'::jsonb))
        FROM visible n WHERE ($6::uuid IS NULL OR n.session_id=$6) AND ($7='' OR strpos(lower(n.body),lower($7))>0)
        AND (NOT $8 OR n.pinned) AND ($9::uuid IS NULL OR n.id=$9) AND ($10::uuid IS NULL OR (n.created_at,n.id)<
        (SELECT src.created_at,src.id FROM visible src WHERE src.id=$10)) ORDER BY n.created_at DESC,n.id DESC LIMIT $11"#,
    )
        .bind(campaign)
        .bind(player)
        .bind(scope.joined)
        .bind(actor.is_dm)
        .bind(scope.character)
        .bind(filter.session_id)
        .bind(q)
        .bind(filter.pinned.unwrap_or(false))
        .bind(id)
        .bind(filter.before)
        .bind(limit+1)
        .bind(actor.account_id)
        .bind(asset_module(tx,campaign)
        .await?)
        .fetch_all(&mut **tx)
        .await?;
    let next = if items.len() > limit as usize {
        items.pop();
        items.last().map(|r| r["id"].clone())
    } else {
        None
    };
    for item in &mut items {
        let refs: Vec<Reference> =
            serde_json::from_value(item["references"].take()).map_err(|_| Problem::internal())?;
        let mut allowed = Vec::new();
        for r in refs {
            if let Some(r) = visible_ref(tx, campaign, actor, &r).await? {
                allowed.push(r);
            }
        }
        item["references"] = json!(allowed);
    }
    if id.is_some() {
        return items.pop().ok_or_else(Problem::missing);
    }
    let sessions: Vec<Value> = sqlx::query_scalar(
        "SELECT DISTINCT jsonb_build_object('id',s.id,'startedAt',s.started_at)
        FROM grimoria.game_sessions s
        JOIN grimoria.narrative_messages n ON s.id=n.session_id
        WHERE n.campaign_id=$1 AND n.player_id=$2 AND n.player_joined_at=$3 AND ($4 OR n.character_id IS NULL OR n.character_id=$5) AND n.revoked_at IS NULL
        LIMIT 100",
    )
        .bind(campaign)
        .bind(player)
        .bind(scope.joined)
        .bind(actor.is_dm)
        .bind(scope.character)
        .fetch_all(&mut **tx)
        .await?;
    Ok(json!({"items":items,"nextCursor":next,"sessions":sessions}))
}
async fn asset_module(tx: &mut Tx<'_>, campaign: Uuid) -> Result<bool> {
    match options::require_module_tx(tx, campaign, "campaign-assets").await {
        Ok(()) => Ok(true),
        Err(e) if e.status.as_u16() == 404 => Ok(false),
        Err(e) => Err(e),
    }
}
async fn messages(
    State(db): State<PgPool>,
    Path((campaign, player)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
    Query(filters): Query<Filters>,
) -> Result<Json<Value>> {
    let (mut tx, actor) = begin(&db, &headers, campaign).await?;
    let scope = thread(&mut tx, &actor, campaign, player).await?;
    Ok(Json(
        page(&mut tx, campaign, &actor, player, &scope, &filters, None).await?,
    ))
}
async fn one(
    State(db): State<PgPool>,
    Path((campaign, player, id)): Path<(Uuid, Uuid, Uuid)>,
    headers: HeaderMap,
) -> Result<Json<Value>> {
    let (mut tx, actor) = begin(&db, &headers, campaign).await?;
    let scope = thread(&mut tx, &actor, campaign, player).await?;
    Ok(Json(
        page(
            &mut tx,
            campaign,
            &actor,
            player,
            &scope,
            &Filters::default(),
            Some(id),
        )
        .await?,
    ))
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Send {
    protocol_version: u32,
    command_id: Uuid,
    expected_membership_epoch: Uuid,
    #[serde(default, with = "time::serde::rfc3339::option")]
    recipient_joined_at: Option<OffsetDateTime>,
    #[serde(deserialize_with = "Deserialize::deserialize")]
    character_id: Option<Uuid>,
    body: String,
    quote_id: Option<Uuid>,
    #[serde(default)]
    asset_ids: Vec<Uuid>,
    #[serde(default)]
    references: Vec<Reference>,
}

async fn send(
    State(db): State<PgPool>,
    Path((campaign, player)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
    Json(input): Json<Send>,
) -> Result<Json<Value>> {
    let (mut tx, actor) = begin(&db, &headers, campaign).await?;
    let scope = thread(&mut tx, &actor, campaign, player).await?;
    game::require_enrollment(&actor, input.expected_membership_epoch)?;
    if input.character_id.is_some() && scope.character != input.character_id {
        return Err(Problem::conflict("Il personaggio attivo è cambiato."));
    }
    if input
        .recipient_joined_at
        .is_some_and(|expected| expected != scope.joined)
    {
        return Err(Problem::conflict(
            "L’iscrizione del destinatario è cambiata.",
        ));
    }
    let body = input.body.trim();
    if (body.is_empty() && input.asset_ids.is_empty() && input.references.is_empty())
        || body.chars().count() > 8000
        || input.asset_ids.len() > 8
        || input.references.len() > 8
    {
        return Err(Problem::bad(
            "Verifica il testo e gli allegati del messaggio.",
        ));
    }
    let meta = game::CommandMeta {
        protocol_version: input.protocol_version,
        command_id: input.command_id,
    };
    if let Some(done) = game::reserve(
        &mut tx,
        campaign,
        &actor,
        &meta,
        "narrative.chat.send",
        &(player, &input),
    )
    .await?
    {
        // A replay cannot return the identifier of a revoked or no longer visible message.
        let id = serde_json::from_value(done["id"].clone()).map_err(|_| Problem::internal())?;
        page(
            &mut tx,
            campaign,
            &actor,
            player,
            &scope,
            &Filters::default(),
            Some(id),
        )
        .await?;
        return Ok(Json(done));
    }
    notices::allow_communication(&mut tx, campaign).await?;
    if let Some(src) = input.quote_id {
        let source = page(
            &mut tx,
            campaign,
            &actor,
            player,
            &scope,
            &Filters::default(),
            Some(src),
        )
        .await?;
        if !source["characterId"].is_null() && source["characterId"] != json!(input.character_id) {
            return Err(Problem::bad(
                "La citazione appartiene a un altro personaggio.",
            ));
        }
    }
    for r in &input.references {
        if visible_ref(&mut tx, campaign, &actor, r).await?.is_none() {
            return Err(Problem::missing());
        }
    }
    let id = Uuid::new_v4();
    let session = game::live_session(&mut tx, campaign).await?;
    sqlx::query(
        "INSERT INTO grimoria.narrative_messages(id,campaign_id,player_id,player_joined_at,character_id,session_id,author_id,author_name,author_role,body,quote_id,refs)
        SELECT $1,$2,$3,$4,$5,$6,id,name,$8,$9,$10,$11 FROM grimoria.accounts WHERE id=$7",
    )
        .bind(id)
        .bind(campaign)
        .bind(player)
        .bind(scope.joined)
        .bind(input.character_id)
        .bind(session)
        .bind(actor.account_id)
        .bind(if actor.is_dm { "dm" } else { "player" })
        .bind(body)
        .bind(input.quote_id)
        .bind(json!(input.references))
        .execute(&mut *tx)
        .await?;
    if !input.asset_ids.is_empty() {
        options::require_module_tx(&mut tx, campaign, "campaign-assets").await?;
    }
    let mut assets_to_lock = input.asset_ids.clone();
    assets_to_lock.sort_unstable();
    for asset in &assets_to_lock {
        sqlx::query("SELECT id FROM grimoria.assets WHERE id=$1 AND campaign_id=$2 FOR UPDATE")
            .bind(asset)
            .bind(campaign)
            .fetch_one(&mut *tx)
            .await?;
        let count = sqlx::query(
            "INSERT INTO grimoria.narrative_chat_attachments(message_id,asset_id,grant_access)
             SELECT $1,a.id,$9 OR u.asset_id IS NOT NULL
             FROM grimoria.assets a LEFT JOIN grimoria.narrative_chat_uploads u ON u.asset_id = a.id
             WHERE a.id = $2 AND a.campaign_id = $3 AND (
                 (u.asset_id IS NULL AND EXISTS (
                     SELECT FROM grimoria.readable_assets v
                     WHERE (v.id,v.campaign_id,v.account_id) = (a.id,a.campaign_id,$4)
                 ))
                 OR (
                     a.uploaded_by = $4 AND u.uploader_epoch = $5 AND u.player_id = $6
                     AND u.player_joined_at = $7 AND u.character_id IS NOT DISTINCT FROM $8
                     AND NOT EXISTS (
                         SELECT FROM grimoria.narrative_chat_attachments used WHERE used.asset_id = a.id
                     )
                 )
             )
             ON CONFLICT DO NOTHING",
        )
        .bind(id)
        .bind(asset)
        .bind(campaign)
        .bind(actor.account_id)
        .bind(actor.membership_epoch)
        .bind(player)
        .bind(scope.joined)
        .bind(input.character_id)
        .bind(actor.is_dm)
        .execute(&mut *tx)
        .await?;
        if count.rows_affected() != 1 {
            return Err(Problem::bad("Allegato duplicato o non disponibile."));
        }
    }
    let viewers: Vec<Uuid> = sqlx::query_scalar(
        "SELECT m.account_id
        FROM grimoria.memberships m
        JOIN grimoria.accounts a ON a.id=m.account_id
        WHERE m.campaign_id=$1 AND m.revoked_at IS NULL AND NOT a.suspended AND m.account_id<>$2 AND (m.role='dm' OR m.account_id=$3)
        ORDER BY m.account_id",
    )
        .bind(campaign)
        .bind(actor.account_id)
        .bind(player)
        .fetch_all(&mut *tx)
        .await?;
    for viewer in viewers {
        notices::enqueue(
            &mut tx,
            campaign,
            session,
            actor.account_id,
            viewer,
            input.character_id,
            "chat",
            player,
            &NoticePolicy::default(),
        )
        .await?;
        sqlx::query(
        "UPDATE grimoria.notifications SET chat_message_id=$4
        WHERE campaign_id=$1 AND recipient_id=$2 AND target_kind='chat' AND target_id=$3 AND chat_message_id IS NULL",
    )
            .bind(campaign)
            .bind(viewer)
            .bind(player)
            .bind(id)
            .execute(&mut *tx)
            .await?;
    }
    let done = json!({"id":id});
    game::complete(&mut tx, campaign, &actor, &meta, &done).await?;
    notify(&mut tx, campaign, &[player], "narrative.chat").await?;
    tx.commit().await?;
    Ok(Json(done))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Read {
    ids: Vec<Uuid>,
}
async fn mark_read(
    State(db): State<PgPool>,
    Path((campaign, player)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
    Json(input): Json<Read>,
) -> Result<StatusCode> {
    if input.ids.len() > 80 {
        return Err(Problem::bad("Troppi messaggi da segnare come letti."));
    }
    let (mut tx, actor) = begin(&db, &headers, campaign).await?;
    let scope = thread(&mut tx, &actor, campaign, player).await?;
    let count: i64 = sqlx::query_scalar(
        "WITH acknowledged AS (
        INSERT INTO grimoria.narrative_chat_reads(campaign_id,player_id,viewer_id,viewer_joined_at,message_id)
        SELECT $1,$2,$3,$4,m.id FROM grimoria.narrative_messages m WHERE m.campaign_id=$1 AND m.player_id=$2
        AND m.player_joined_at=$5 AND m.revoked_at IS NULL AND (m.character_id IS NULL OR m.character_id=$6 OR $7)
        AND m.id=ANY($8) AND m.author_id<>$3 ON CONFLICT DO NOTHING RETURNING message_id)
        , dismissed AS (UPDATE grimoria.notifications
          SET dismissed_at=clock_timestamp(),opened_at=coalesce(opened_at,clock_timestamp()),delivered_at=coalesce(delivered_at,clock_timestamp())
        WHERE campaign_id=$1 AND recipient_id=$3 AND recipient_joined_at=$4 AND dismissed_at IS NULL AND chat_message_id IN(SELECT message_id
        FROM acknowledged))
        SELECT count(*) FROM acknowledged",
    )
        .bind(campaign)
        .bind(player)
        .bind(actor.account_id)
        .bind(actor.joined_at)
        .bind(scope.joined)
        .bind(scope.character)
        .bind(actor.is_dm)
        .bind(&input.ids)
        .fetch_one(&mut *tx)
        .await?;
    if count > 0 {
        super::events::changed_for(&mut tx, campaign, actor.account_id, "narrative.chat").await?;
    }
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Edit {
    protocol_version: u32,
    command_id: Uuid,
    expected_membership_epoch: Uuid,
    expected_revision: i32,
    action: String,
    body: Option<String>,
}
async fn change(
    State(db): State<PgPool>,
    Path((campaign, player, id)): Path<(Uuid, Uuid, Uuid)>,
    headers: HeaderMap,
    Json(input): Json<Edit>,
) -> Result<Json<Value>> {
    let (mut tx, actor) = begin(&db, &headers, campaign).await?;
    let scope = thread(&mut tx, &actor, campaign, player).await?;
    game::require_enrollment(&actor, input.expected_membership_epoch)?;
    let (author,revision,before,revoked,character,pinned):(Uuid,i32,String,bool,Option<Uuid>,bool)=sqlx::query_as(
        "SELECT author_id,revision,body,revoked_at IS NOT NULL,character_id,pinned FROM grimoria.narrative_messages
         WHERE id=$1 AND campaign_id=$2 AND player_id=$3 AND player_joined_at=$4 AND ($5 OR character_id=$6 OR character_id IS NULL) FOR UPDATE")
        .bind(id)
        .bind(campaign)
        .bind(player)
        .bind(scope.joined)
        .bind(actor.is_dm)
        .bind(scope.character)
        .fetch_one(&mut *tx)
        .await?;
    let (statement, kind) = match input.action.as_str() {
        "edit" if author == actor.account_id => (
            "UPDATE grimoria.narrative_messages SET body=$2,edited_at=clock_timestamp(),revision=revision+1 WHERE id=$1",
            "narrative.chat.edited",
        ),
        "revoke" if actor.is_dm || author == actor.account_id => (
            "UPDATE grimoria.narrative_messages SET revoked_at=clock_timestamp(),revision=revision+1 WHERE id=$1",
            "narrative.chat.revoked",
        ),
        "pin" if actor.is_dm => (
            "UPDATE grimoria.narrative_messages SET pinned=true,revision=revision+1 WHERE id=$1",
            "narrative.chat.pinned",
        ),
        "unpin" if actor.is_dm => (
            "UPDATE grimoria.narrative_messages SET pinned=false,revision=revision+1 WHERE id=$1",
            "narrative.chat.unpinned",
        ),
        _ => return Err(Problem::forbidden()),
    };
    let meta = game::CommandMeta {
        protocol_version: input.protocol_version,
        command_id: input.command_id,
    };
    if let Some(done) = game::reserve(&mut tx, campaign, &actor, &meta, kind, &(id, &input)).await?
    {
        return Ok(Json(done));
    }
    if revoked || revision != input.expected_revision {
        return Err(Problem::conflict("Il messaggio è cambiato."));
    }
    let mut update = sqlx::query(statement).bind(id);
    if input.action == "edit" {
        notices::allow_communication(&mut tx, campaign).await?;
        let body = input
            .body
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty() && s.chars().count() <= 8000)
            .ok_or_else(|| Problem::bad("Testo del messaggio non valido."))?;
        update = update.bind(body);
    }
    update.execute(&mut *tx).await?;
    if input.action == "revoke" {
        sqlx::query(
        "UPDATE grimoria.notifications SET dismissed_at=clock_timestamp() WHERE chat_message_id=$1 AND dismissed_at IS NULL",
    )
        .bind(id)
        .execute(&mut *tx)
        .await?;
    }
    let session = game::live_session(&mut tx, campaign).await?;
    game::record_event(
        &mut tx,
        campaign,
        &actor,
        game::GameEvent {
            kind,
            session_id: session,
            character_id: character,
            command_id: Some(meta.command_id),
            before: json!({"body":before,"pinned":pinned}),
            after: json!({"messageId":id,"body":input.body,"action":input.action}),
            disclosure: None,
        },
    )
    .await?;
    let done = json!({"id":id,"revision":revision+1});
    game::complete(&mut tx, campaign, &actor, &meta, &done).await?;
    notify(&mut tx, campaign, &[player], "narrative.chat").await?;
    tx.commit().await?;
    Ok(Json(done))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Upload {
    name: String,
    media_type: String,
    content: String,
    character_id: Option<Uuid>,
    expected_membership_epoch: Uuid,
    command_id: Uuid,
}
async fn upload(
    State(db): State<PgPool>,
    Path((campaign, player)): Path<(Uuid, Uuid)>,
    request: Request,
) -> Result<Json<Value>> {
    let headers = request.headers().clone();
    {
        let (mut tx, actor) = begin(&db, &headers, campaign).await?;
        thread(&mut tx, &actor, campaign, player).await?;
        options::require_module_tx(&mut tx, campaign, "campaign-assets").await?;
        notices::allow_communication(&mut tx, campaign).await?;
    }
    let permit = tokio::time::timeout(
        std::time::Duration::from_secs(5),
        assets::UPLOAD_SLOTS.acquire(),
    )
    .await
    .map_err(|_| Problem::rate_limited())?
    .map_err(|_| Problem::internal())?;
    let Json(input) = Json::<Upload>::from_request(request, &db)
        .await
        .map_err(|_| Problem::bad("Allegato non valido o troppo grande."))?;
    let (name, mime, bytes) = tokio::task::spawn_blocking(move || {
        let _permit = permit;
        assets::validate_upload(input.name, input.media_type, input.content)
    })
    .await
    .map_err(|_| Problem::internal())??;
    let (mut tx, actor) = begin(&db, &headers, campaign).await?;
    let scope = thread(&mut tx, &actor, campaign, player).await?;
    game::require_enrollment(&actor, input.expected_membership_epoch)?;
    options::require_module_tx(&mut tx, campaign, "campaign-assets").await?;
    notices::allow_communication(&mut tx, campaign).await?;
    if input.character_id.is_some() && scope.character != input.character_id {
        return Err(Problem::conflict("Il personaggio attivo è cambiato."));
    }
    let meta = game::CommandMeta {
        protocol_version: 1,
        command_id: input.command_id,
    };
    use sha2::{Digest, Sha256};
    let hash = Sha256::digest(&bytes);
    if let Some(done) = game::reserve(
        &mut tx,
        campaign,
        &actor,
        &meta,
        "narrative.chat.upload",
        &(
            player,
            scope.joined.unix_timestamp_nanos().to_string(),
            input.character_id,
            &name,
            &mime,
            hash.as_slice(),
        ),
    )
    .await?
    {
        return Ok(Json(done));
    }
    // Serialize the per-uploader staging quota without blocking unrelated users.
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,0))")
        .bind(format!("chat-upload:{campaign}:{}", actor.account_id))
        .execute(&mut *tx)
        .await?;
    let staging: i64 = sqlx::query_scalar(
        "SELECT count(*)
        FROM grimoria.narrative_chat_uploads u
        JOIN grimoria.assets a ON a.id=u.asset_id
        WHERE u.campaign_id=$1 AND a.uploaded_by=$2 AND u.player_id=$3 AND u.player_joined_at=$4 AND u.uploader_epoch=$5 AND u.character_id IS NOT DISTINCT
        FROM $6 AND NOT EXISTS(SELECT 1
        FROM grimoria.narrative_chat_attachments x
        WHERE x.asset_id=u.asset_id)",
    )
        .bind(campaign)
        .bind(actor.account_id)
        .bind(player)
        .bind(scope.joined)
        .bind(actor.membership_epoch)
        .bind(input.character_id)
        .fetch_one(&mut *tx)
        .await?;
    if staging >= 16 {
        return Err(Problem::bad(
            "Sono presenti troppi allegati in attesa di invio. Rimuovi quelli inutilizzati.",
        ));
    }
    let id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO grimoria.assets(id,campaign_id,uploaded_by,name,media_type,content,audience) VALUES($1,$2,$3,$4,$5,$6,'private')",
    )
        .bind(id)
        .bind(campaign)
        .bind(actor.account_id)
        .bind(&name)
        .bind(&mime)
        .bind(&bytes)
        .execute(&mut *tx)
        .await?;
    sqlx::query(
        "INSERT INTO grimoria.narrative_chat_uploads(asset_id,campaign_id,player_id,player_joined_at,uploader_epoch,character_id)
        VALUES($1,$2,$3,$4,$5,$6)",
    )
        .bind(id)
        .bind(campaign)
        .bind(player)
        .bind(scope.joined)
        .bind(actor.membership_epoch)
        .bind(input.character_id)
        .execute(&mut *tx)
        .await?;
    let done = json!({"id":id,"name":name,"mediaType":mime,"sizeBytes":bytes.len()});
    game::complete(&mut tx, campaign, &actor, &meta, &done).await?;
    tx.commit().await?;
    Ok(Json(done))
}

async fn staged(
    State(db): State<PgPool>,
    Path((campaign, player)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
) -> Result<Json<Value>> {
    let (mut tx, actor) = begin(&db, &headers, campaign).await?;
    let scope = thread(&mut tx, &actor, campaign, player).await?;
    options::require_module_tx(&mut tx, campaign, "campaign-assets").await?;
    let items: Vec<Value> = sqlx::query_scalar(
        "SELECT jsonb_build_object('id',a.id,'name',a.name,'mediaType',a.media_type,'sizeBytes',a.size_bytes)
        FROM grimoria.narrative_chat_uploads u JOIN grimoria.assets a ON a.id=u.asset_id
        WHERE u.campaign_id=$1 AND u.player_id=$2 AND u.player_joined_at=$3 AND u.uploader_epoch=$4 AND a.uploaded_by=$5
        AND (u.character_id IS NULL OR u.character_id=$6)
        AND NOT EXISTS(SELECT FROM grimoria.narrative_chat_attachments att WHERE att.asset_id=a.id)
        ORDER BY a.created_at DESC LIMIT 32",
    )
        .bind(campaign)
        .bind(player)
        .bind(scope.joined)
        .bind(actor.membership_epoch)
        .bind(actor.account_id)
        .bind(scope.character)
        .fetch_all(&mut *tx)
        .await?;
    Ok(Json(json!({"assets":items})))
}

async fn discard_staged(
    State(db): State<PgPool>,
    Path((campaign, player, id)): Path<(Uuid, Uuid, Uuid)>,
    headers: HeaderMap,
) -> Result<StatusCode> {
    let (mut tx, actor) = begin(&db, &headers, campaign).await?;
    let scope = thread(&mut tx, &actor, campaign, player).await?;
    // Sending a staged file takes the same asset lock before inserting its attachment.
    sqlx::query("SELECT id FROM grimoria.assets WHERE id=$1 AND uploaded_by=$2 AND campaign_id=$3 FOR UPDATE")
        .bind(id)
        .bind(actor.account_id)
        .bind(campaign)
        .fetch_optional(&mut *tx)
        .await?;
    sqlx::query(
        "DELETE FROM grimoria.assets a USING grimoria.narrative_chat_uploads u
        WHERE a.id=$1 AND a.uploaded_by=$2 AND a.campaign_id=$3 AND u.asset_id=a.id AND u.uploader_epoch=$4
        AND u.player_id=$5 AND u.player_joined_at=$6 AND (u.character_id IS NULL OR u.character_id=$7)
        AND a.audience='private'
        AND NOT EXISTS(SELECT FROM grimoria.narrative_chat_attachments x WHERE x.asset_id=a.id)",
    )
        .bind(id)
        .bind(actor.account_id)
        .bind(campaign)
        .bind(actor.membership_epoch)
        .bind(player)
        .bind(scope.joined)
        .bind(scope.character)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}
