use std::borrow::Cow;

use axum::{
    Router,
    body::{Body, to_bytes},
    http::{Request, StatusCode, header},
};
use grimoria_protocol::ReleaseInfo;
use grimoria_server::{application::StatusService, http::router};
use grimoria_storage::PgPool;
use serde_json::{Value, json};
use sqlx::{ConnectOptions, migrate::Migrator};
use tower::ServiceExt;
use uuid::Uuid;

static MIGRATIONS: Migrator = sqlx::migrate!("../storage/migrations");

struct Actor {
    id: Uuid,
    cookie: String,
}

async fn actor(db: &PgPool, username: &str) -> Actor {
    let id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO grimoria.accounts (id, username, name, role, password_hash)
         VALUES ($1, $2, $2, 'member', 'unused')",
    )
    .bind(id)
    .bind(username)
    .execute(db)
    .await
    .unwrap();
    let token = format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
    sqlx::query(
        "INSERT INTO grimoria.sessions (token_hash, account_id, expires_at)
         VALUES (sha256(convert_to($1, 'UTF8')), $2, now() + interval '1 day')",
    )
    .bind(&token)
    .bind(id)
    .execute(db)
    .await
    .unwrap();
    Actor {
        id,
        cookie: format!("__Host-grimoria_session={token}"),
    }
}

async fn campaign(db: &PgPool, dm: &Actor, players: &[&Actor]) -> Uuid {
    let campaign = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO grimoria.campaigns (id, name, owner_id)
         VALUES ($1, 'Campagna sintetica', $2)",
    )
    .bind(campaign)
    .bind(dm.id)
    .execute(db)
    .await
    .unwrap();

    for (account, role) in
        std::iter::once((dm.id, "dm")).chain(players.iter().map(|player| (player.id, "player")))
    {
        sqlx::query(
            "INSERT INTO grimoria.memberships (campaign_id, account_id, role)
             VALUES ($1, $2, $3)",
        )
        .bind(campaign)
        .bind(account)
        .bind(role)
        .execute(db)
        .await
        .unwrap();
    }
    campaign
}

async fn character(db: &PgPool, campaign: Uuid, owner: &Actor) -> Uuid {
    let character = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO grimoria.characters (id, campaign_id, account_id, name, status)
         VALUES ($1, $2, $3, 'Personaggio sintetico', 'active')",
    )
    .bind(character)
    .bind(campaign)
    .bind(owner.id)
    .execute(db)
    .await
    .unwrap();
    character
}

fn app(db: PgPool) -> (Router, tempfile::TempDir) {
    let web = tempfile::tempdir().unwrap();
    let status = StatusService::new(ReleaseInfo {
        version: "2.3.4".into(),
        revision: "synthetic".into(),
    });
    (router(status, db, web.path()), web)
}

async fn history(app: &Router, actor: Option<&Actor>, uri: &str) -> (StatusCode, Value) {
    let mut request = Request::builder().uri(uri);
    if let Some(actor) = actor {
        request = request.header(header::COOKIE, &actor.cookie);
    }
    let response = app
        .clone()
        .oneshot(request.body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert!(
        response.headers()[header::CACHE_CONTROL]
            .to_str()
            .unwrap()
            .contains("no-store")
    );
    let status = response.status();
    let body = to_bytes(response.into_body(), 64 * 1024).await.unwrap();
    (status, serde_json::from_slice(&body).unwrap())
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn history_is_empty_for_existing_campaigns_and_requires_current_membership(db: PgPool) {
    let released = MIGRATIONS
        .migrations
        .partition_point(|migration| migration.version < 26);
    let mut baseline = Migrator {
        migrations: Cow::Borrowed(&MIGRATIONS.migrations[..released]),
        ..Migrator::DEFAULT
    };
    baseline.dangerous_set_table_name("public._sqlx_migrations");
    baseline.run(&db).await.unwrap();
    let dm = actor(&db, "fixture-dm").await;
    let player = actor(&db, "fixture-player").await;
    let other = actor(&db, "fixture-other").await;
    let campaign = campaign(&db, &dm, &[&player]).await;
    let legacy_character = character(&db, campaign, &player).await;
    let legacy_state = json!({"level":3, "hitPoints":{"current":19,"maximum":24,"temporary":2}});
    sqlx::query(
        "INSERT INTO grimoria.character_sheets
             (character_id, campaign_id, account_id, mode, revision, build, state)
         VALUES ($1, $2, $3, 'transcription', 7, '{}', $4)",
    )
    .bind(legacy_character)
    .bind(campaign)
    .bind(player.id)
    .bind(&legacy_state)
    .execute(&db)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO grimoria.audit_entries (id, actor_id, campaign_id, action, subject_id)
         VALUES ($1, $2, $3, 'character.name.reveal', $4)",
    )
    .bind(Uuid::new_v4())
    .bind(player.id)
    .bind(campaign)
    .bind(legacy_character)
    .execute(&db)
    .await
    .unwrap();

    grimoria_storage::migrate(db.connect_options().to_url_lossy().as_str())
        .await
        .unwrap();
    let preserved: (i32, Value) = sqlx::query_as(
        "SELECT revision, state FROM grimoria.character_sheets WHERE character_id = $1",
    )
    .bind(legacy_character)
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(preserved, (7, legacy_state));

    let (app, _web) = app(db.clone());
    let path = format!("/api/v1/campaigns/{campaign}/history");
    assert_eq!(
        history(&app, Some(&player), &path).await,
        (StatusCode::OK, json!({"events": [], "nextCursor": null}))
    );
    assert_eq!(history(&app, None, &path).await.0, StatusCode::UNAUTHORIZED);
    assert_eq!(
        history(&app, Some(&other), &path).await.0,
        StatusCode::NOT_FOUND
    );

    sqlx::query(
        "UPDATE grimoria.memberships SET revoked_at = clock_timestamp()
         WHERE campaign_id = $1 AND account_id = $2",
    )
    .bind(campaign)
    .bind(player.id)
    .execute(&db)
    .await
    .unwrap();
    assert_eq!(
        history(&app, Some(&player), &path).await.0,
        StatusCode::NOT_FOUND
    );
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn pagination_filters_private_rows_and_cursors_before_applying_the_page_limit(db: PgPool) {
    grimoria_storage::migrate(db.connect_options().to_url_lossy().as_str())
        .await
        .unwrap();
    let dm = actor(&db, "fixture-dm").await;
    let viewer = actor(&db, "fixture-viewer").await;
    let other = actor(&db, "fixture-other").await;
    let campaign = campaign(&db, &dm, &[&viewer, &other]).await;
    let own = character(&db, campaign, &viewer).await;
    let hidden = character(&db, campaign, &other).await;
    let (app, _web) = app(db.clone());
    let path = format!("/api/v1/campaigns/{campaign}/history");
    assert_eq!(history(&app, Some(&viewer), &path).await.0, StatusCode::OK);

    let own_first = Uuid::new_v4();
    let own_last = Uuid::new_v4();
    let other_event = Uuid::new_v4();
    for (id, subject, second, current) in [
        (own_first, own, 1, 16),
        (other_event, hidden, 2, 272),
        (own_last, own, 3, 10),
    ] {
        sqlx::query(
            "INSERT INTO grimoria.game_events
                (id, campaign_id, actor_id, character_id, kind, schema_version, before_state,
                 after_state, correlation_id, occurred_at)
             VALUES ($1, $2, $3, $4, 'hp.damage', 1, '{}', $5, $1,
                 '2026-11-02T00:00:00Z'::timestamptz + make_interval(secs => $6))",
        )
        .bind(id)
        .bind(campaign)
        .bind(dm.id)
        .bind(subject)
        .bind(json!({"hitPoints":{"current":current}}))
        .bind(f64::from(second))
        .execute(&db)
        .await
        .unwrap();
    }

    let (status, first) = history(&app, Some(&viewer), &format!("{path}?limit=1")).await;
    assert_eq!(status, StatusCode::OK);
    let events = first["events"].as_array().unwrap();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0]["id"], own_last.to_string());
    assert_eq!(events[0]["after"]["hitPoints"]["current"], 10);
    assert_eq!(events[0]["actorId"], dm.id.to_string());
    assert_eq!(first["nextCursor"], own_last.to_string());

    let (_, last) = history(
        &app,
        Some(&viewer),
        &format!("{path}?limit=1&before={own_last}"),
    )
    .await;
    let events = last["events"].as_array().unwrap();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0]["id"], own_first.to_string());
    assert_eq!(last["nextCursor"], Value::Null);

    for query in [
        format!("before={other_event}"),
        format!("characterId={hidden}"),
    ] {
        assert_eq!(
            history(&app, Some(&viewer), &format!("{path}?{query}")).await,
            (StatusCode::OK, json!({"events": [], "nextCursor": null}))
        );
    }

    let (_, dm_view) = history(&app, Some(&dm), &path).await;
    let events = dm_view["events"].as_array().unwrap();
    assert_eq!(events.len(), 3);
    assert_eq!(events[1]["id"], other_event.to_string());
    assert_eq!(events[1]["after"]["hitPoints"]["current"], 272);
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn shared_history_contains_only_the_granted_field_while_its_audience_is_current(db: PgPool) {
    grimoria_storage::migrate(db.connect_options().to_url_lossy().as_str())
        .await
        .unwrap();
    let dm = actor(&db, "fixture-dm").await;
    let owner = actor(&db, "fixture-owner").await;
    let recipient = actor(&db, "fixture-recipient").await;
    let excluded = actor(&db, "fixture-excluded").await;
    let campaign = campaign(&db, &dm, &[&owner, &recipient, &excluded]).await;
    let subject = character(&db, campaign, &owner).await;
    let audience = character(&db, campaign, &recipient).await;
    character(&db, campaign, &excluded).await;
    let grant = Uuid::new_v4();
    let event = Uuid::new_v4();
    sqlx::query(
        "WITH granted AS (
            INSERT INTO grimoria.character_disclosures
                (id, campaign_id, subject_character_id, field, audience_character_id, created_by, owner_joined_at)
            SELECT $1, $2, $3, 'class', $4, $5, joined_at FROM grimoria.memberships
            WHERE campaign_id = $2 AND account_id = $5
            RETURNING created_at
         ), audience AS (
            INSERT INTO grimoria.character_disclosure_recipients
                (campaign_id, disclosure_id, account_id, character_id, joined_at)
            SELECT $2, $1, $6, $4, m.joined_at FROM granted
            CROSS JOIN grimoria.memberships m WHERE m.campaign_id = $2 AND m.account_id = $6
            RETURNING joined_at
         )
         INSERT INTO grimoria.game_events
            (id, campaign_id, actor_id, character_id, kind, schema_version, before_state,
             after_state, correlation_id, disclosure_field, disclosure_created_at,
             disclosure_audience_character_id, disclosure_audience_joined_at, disclosure_value)
         SELECT $7, $2, $5, $3, 'character.disclosure.granted', 1, '{}',
             '{\"privateMarker\":\"catalog.synthetic.hidden\"}', $7, 'class', granted.created_at,
             $4, audience.joined_at, 'null'
         FROM granted CROSS JOIN audience",
    )
    .bind(grant)
    .bind(campaign)
    .bind(subject)
    .bind(audience)
    .bind(owner.id)
    .bind(recipient.id)
    .bind(event)
    .execute(&db)
    .await
    .unwrap();

    let (app, _web) = app(db.clone());
    let path = format!("/api/v1/campaigns/{campaign}/history");
    let (status, page) = history(&app, Some(&recipient), &path).await;
    assert_eq!(status, StatusCode::OK);
    let events = page["events"].as_array().unwrap();
    assert_eq!(events.len(), 1);
    let row = &events[0];
    assert_eq!(row["id"], event.to_string());
    assert_eq!(row["after"], json!({ "field": "class", "value": null }));
    for hidden in [
        "actorId",
        "before",
        "sessionId",
        "characterId",
        "commandId",
        "correlationId",
    ] {
        assert!(row.get(hidden).is_none());
    }
    assert!(!page.to_string().contains("catalog.synthetic.hidden"));
    let (_, excluded_view) = history(&app, Some(&excluded), &path).await;
    assert_eq!(excluded_view["events"], json!([]));

    for revoke in [true, false] {
        sqlx::query(
            "UPDATE grimoria.character_disclosures
             SET revoked_at = CASE WHEN $2 THEN clock_timestamp() END WHERE id = $1",
        )
        .bind(grant)
        .bind(revoke)
        .execute(&db)
        .await
        .unwrap();
        let (_, grant_view) = history(&app, Some(&recipient), &path).await;
        assert_eq!(
            grant_view["events"].as_array().unwrap().len(),
            usize::from(!revoke)
        );
    }

    let original_enrollment: time::OffsetDateTime = sqlx::query_scalar(
        "SELECT joined_at FROM grimoria.memberships WHERE campaign_id = $1 AND account_id = $2",
    )
    .bind(campaign)
    .bind(recipient.id)
    .fetch_one(&db)
    .await
    .unwrap();
    sqlx::query(
        "UPDATE grimoria.memberships SET joined_at = clock_timestamp()
         WHERE campaign_id = $1 AND account_id = $2",
    )
    .bind(campaign)
    .bind(recipient.id)
    .execute(&db)
    .await
    .unwrap();
    let (_, rejoined) = history(&app, Some(&recipient), &path).await;
    assert_eq!(rejoined["events"], json!([]));

    sqlx::query(
        "UPDATE grimoria.memberships SET joined_at = $3 WHERE campaign_id = $1 AND account_id = $2",
    )
    .bind(campaign)
    .bind(recipient.id)
    .bind(original_enrollment)
    .execute(&db)
    .await
    .unwrap();
    sqlx::query("UPDATE grimoria.characters SET status = 'archived' WHERE id = $1")
        .bind(audience)
        .execute(&db)
        .await
        .unwrap();
    character(&db, campaign, &recipient).await;
    let (_, switched) = history(&app, Some(&recipient), &path).await;
    assert_eq!(switched["events"], json!([]));

    let (_, private_view) = history(&app, Some(&dm), &path).await;
    assert_eq!(private_view["events"][0]["id"], event.to_string());
    assert_eq!(
        private_view["events"][0]["after"]["privateMarker"],
        "catalog.synthetic.hidden"
    );
}
