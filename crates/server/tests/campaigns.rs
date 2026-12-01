use std::path::Path;

use axum::{
    Router,
    body::{Body, to_bytes},
    http::{Request, StatusCode, header},
};
use grimoria_protocol::ReleaseInfo;
use grimoria_server::platform::campaigns::require_live;
use grimoria_server::{application::StatusService, http::router};
use grimoria_storage::{PgPool, migrate};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::ConnectOptions;
use tower::ServiceExt;
use uuid::Uuid;

const CAMPAIGNS: &str = "/api/v1/campaigns";
const ACCEPT: &str = "/api/v1/campaign-invites/accept";

fn app(db: PgPool) -> Router {
    router(
        StatusService::new(ReleaseInfo {
            version: "0.2.0-test".into(),
            revision: "fixture".into(),
        }),
        db,
        Path::new("."),
    )
}

async fn fixture(db: &PgPool) -> Router {
    migrate(db.connect_options().to_url_lossy().as_str())
        .await
        .unwrap();
    app(db.clone())
}

struct Actor {
    id: Uuid,
    cookie: String,
}

async fn actor(db: &PgPool, username: &str, role: &str) -> Actor {
    let id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO grimoria.accounts (id, username, name, role, password_hash)
         VALUES ($1, $2, $2, $3, 'unused')",
    )
    .bind(id)
    .bind(username)
    .bind(role)
    .execute(db)
    .await
    .unwrap();

    let token = format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
    sqlx::query(
        "INSERT INTO grimoria.sessions (token_hash, account_id, expires_at)
         VALUES ($1, $2, now() + interval '1 day')",
    )
    .bind(Sha256::digest(&token).to_vec())
    .bind(id)
    .execute(db)
    .await
    .unwrap();

    Actor {
        id,
        cookie: format!("__Host-grimoria_session={token}"),
    }
}

async fn request(
    app: &Router,
    actor: Option<&Actor>,
    method: &str,
    uri: &str,
    body: Value,
) -> (StatusCode, Value) {
    let mut request = Request::builder()
        .method(method)
        .uri(uri)
        .header(header::HOST, "game.test")
        .header(header::ORIGIN, "https://game.test");
    if let Some(actor) = actor {
        request = request.header(header::COOKIE, &actor.cookie);
    }
    let body = if body.is_null() {
        Body::empty()
    } else {
        request = request.header(header::CONTENT_TYPE, "application/json");
        Body::from(body.to_string())
    };
    let response = app
        .clone()
        .oneshot(request.body(body).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 64 * 1024).await.unwrap();
    let json = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap()
    };
    (status, json)
}

#[tokio::test]
async fn campaign_routes_require_authentication() {
    let db = grimoria_storage::pool("postgresql://test@localhost/grimoria").unwrap();
    let (status, body) = request(&app(db), None, "GET", CAMPAIGNS, Value::Null).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(body["protocolVersion"], 1);
}

async fn create(app: &Router, actor: &Actor, name: &str) -> Value {
    let (status, campaign) =
        request(app, Some(actor), "POST", CAMPAIGNS, json!({ "name": name })).await;
    assert_eq!(status, StatusCode::CREATED, "{campaign}");
    campaign
}

async fn invite(app: &Router, dm: &Actor, campaign: &str, role: &str, max_uses: u32) -> Value {
    let (status, invite) = request(
        app,
        Some(dm),
        "POST",
        &format!("{campaign}/invites"),
        json!({ "role": role, "maxUses": max_uses, "expiresInHours": 24 }),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{invite}");
    invite
}

async fn accept(app: &Router, member: &Actor, invite: &Value) -> (StatusCode, Value) {
    request(
        app,
        Some(member),
        "POST",
        ACCEPT,
        json!({ "token": invite["token"] }),
    )
    .await
}

fn url(campaign: &Value) -> String {
    format!("{CAMPAIGNS}/{}", campaign["id"].as_str().unwrap())
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn creator_is_campaign_owner_and_dm_but_instance_owner_has_no_game_privileges(db: PgPool) {
    let app = fixture(&db).await;
    let dm = actor(&db, "campaign-dm", "member").await;
    let owner = actor(&db, "instance-owner", "owner").await;

    let first = create(&app, &dm, "  Prima campagna  ").await;
    assert_eq!(first["name"], "Prima campagna");
    assert_eq!(first["role"], "dm");
    assert_eq!(first["isOwner"], true);
    assert_eq!(first["capabilities"]["manageLiveSession"], true);
    assert!(first["liveSession"].is_null());
    let first_url = url(&first);

    let (status, list) = request(&app, Some(&dm), "GET", CAMPAIGNS, Value::Null).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(list, json!({ "campaigns": [first] }));
    let (status, list) = request(&app, Some(&owner), "GET", CAMPAIGNS, Value::Null).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(list, json!({ "campaigns": [] }));
    assert_eq!(
        request(&app, Some(&owner), "GET", &first_url, Value::Null)
            .await
            .0,
        StatusCode::NOT_FOUND
    );

    let second = create(&app, &owner, "Seconda campagna").await;
    let second_url = url(&second);
    let player_invite = invite(&app, &owner, &second_url, "player", 1).await;
    let (status, joined) = accept(&app, &dm, &player_invite).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(joined["id"], second["id"]);
    assert_eq!(joined["role"], "player");
    assert_eq!(joined["capabilities"]["invitePlayers"], false);
    assert_eq!(
        request(&app, Some(&dm), "GET", &second_url, Value::Null)
            .await
            .1,
        joined
    );
    assert_eq!(
        request(&app, Some(&dm), "GET", &first_url, Value::Null)
            .await
            .1,
        first
    );
    assert_eq!(
        request(
            &app,
            Some(&dm),
            "GET",
            &format!("{second_url}/members"),
            Value::Null
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn membership_creation_failure_rolls_back_campaign(db: PgPool) {
    let app = fixture(&db).await;
    let dm = actor(&db, "campaign-dm", "member").await;
    sqlx::query("ALTER TABLE grimoria.memberships ADD CHECK (role <> 'dm')")
        .execute(&db)
        .await
        .unwrap();

    let (status, _) = request(
        &app,
        Some(&dm),
        "POST",
        CAMPAIGNS,
        json!({ "name": "Incompleta" }),
    )
    .await;
    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM grimoria.campaigns")
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(count, 0);
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn campaign_invites_enforce_role_scope_expiry_revocation_and_usage(db: PgPool) {
    let app = fixture(&db).await;
    let dm = actor(&db, "campaign-dm", "member").await;
    let first = actor(&db, "first-player", "member").await;
    let second = actor(&db, "second-player", "member").await;
    let third = actor(&db, "third-player", "member").await;
    let campaign = url(&create(&app, &dm, "Campagna").await);

    let single = invite(&app, &dm, &campaign, "player", 1).await;
    assert_eq!(
        request(
            &app,
            None,
            "POST",
            ACCEPT,
            json!({ "token": single["token"] })
        )
        .await
        .0,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        request(
            &app,
            Some(&first),
            "POST",
            ACCEPT,
            json!({ "token": single["token"], "role": "dm" }),
        )
        .await
        .0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    let (left, right) = tokio::join!(
        accept(&app, &first, &single),
        accept(&app, &second, &single)
    );
    let winner = match (left.0, right.0) {
        (StatusCode::OK, StatusCode::NOT_FOUND) => &first,
        (StatusCode::NOT_FOUND, StatusCode::OK) => &second,
        _ => panic!("expected exactly one accepted invite, got {left:?} and {right:?}"),
    };

    let co_dm = invite(&app, &dm, &campaign, "dm", 1).await;
    assert_eq!(accept(&app, winner, &co_dm).await.0, StatusCode::CONFLICT);
    let (status, joined) = accept(&app, &third, &co_dm).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(joined["role"], "dm");
    assert_eq!(joined["isOwner"], false);
    assert_eq!(joined["capabilities"]["inviteDungeonMasters"], true);

    let revoked = invite(&app, &third, &campaign, "player", 1).await;
    let revoked_id = revoked["invite"]["id"].as_str().unwrap();
    let other = url(&create(&app, &third, "Altra campagna").await);
    assert_eq!(
        request(
            &app,
            Some(&third),
            "DELETE",
            &format!("{other}/invites/{revoked_id}"),
            Value::Null
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        request(
            &app,
            Some(&third),
            "DELETE",
            &format!("{campaign}/invites/{revoked_id}"),
            Value::Null
        )
        .await
        .0,
        StatusCode::NO_CONTENT
    );
    let outsider = if winner.id == first.id {
        &second
    } else {
        &first
    };
    assert_eq!(
        accept(&app, outsider, &revoked).await.0,
        StatusCode::NOT_FOUND
    );

    let expired = invite(&app, &dm, &campaign, "player", 1).await;
    sqlx::query("UPDATE grimoria.campaign_invites SET expires_at = now() - interval '1 second' WHERE id = $1")
        .bind(Uuid::parse_str(expired["invite"]["id"].as_str().unwrap()).unwrap())
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(
        accept(&app, outsider, &expired).await.0,
        StatusCode::NOT_FOUND
    );
    let (status, list) = request(
        &app,
        Some(&dm),
        "GET",
        &format!("{campaign}/invites"),
        Value::Null,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        list["invites"]
            .as_array()
            .unwrap()
            .iter()
            .all(|invite| invite.get("token").is_none())
    );

    let active = invite(&app, &dm, &campaign, "player", 1).await;
    let registration = request(
        &app,
        None,
        "POST",
        "/api/v1/auth/register",
            json!({ "token": active["token"], "username": "unexpected", "password": "unusable-test-password", "name": "Unexpected" }),
    )
    .await;
    assert_eq!(registration.0, StatusCode::BAD_REQUEST);
    assert_eq!(accept(&app, outsider, &active).await.0, StatusCode::OK);
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn revocation_removes_one_membership_and_protects_the_campaign_owner(db: PgPool) {
    let app = fixture(&db).await;
    let dm = actor(&db, "campaign-dm", "member").await;
    let co_dm = actor(&db, "campaign-co-dm", "member").await;
    let member = actor(&db, "campaign-player", "member").await;
    let other_player = actor(&db, "other-player", "member").await;
    let campaign = url(&create(&app, &dm, "Campagna").await);
    let other = url(&create(&app, &member, "Altra campagna").await);

    let dm_invite = invite(&app, &dm, &campaign, "dm", 1).await;
    let member_invite = invite(&app, &dm, &campaign, "player", 2).await;
    assert_eq!(accept(&app, &co_dm, &dm_invite).await.0, StatusCode::OK);
    assert_eq!(
        accept(&app, &member, &member_invite).await.0,
        StatusCode::OK
    );

    let owner_url = format!("{campaign}/members/{}", dm.id);
    let member_url = format!("{campaign}/members/{}", member.id);
    assert_eq!(
        request(&app, Some(&co_dm), "DELETE", &owner_url, Value::Null)
            .await
            .0,
        StatusCode::CONFLICT
    );
    assert_eq!(
        request(&app, Some(&member), "DELETE", &member_url, Value::Null)
            .await
            .0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        request(&app, Some(&co_dm), "DELETE", &member_url, Value::Null)
            .await
            .0,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        request(&app, Some(&member), "GET", &campaign, Value::Null)
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        request(&app, Some(&member), "GET", &other, Value::Null)
            .await
            .0,
        StatusCode::OK
    );
    let (status, audit) = request(
        &app,
        Some(&co_dm),
        "GET",
        &format!("{campaign}/audit"),
        Value::Null,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(audit["entries"].as_array().unwrap().iter().any(|entry| {
        entry["action"] == "membership.revoked"
            && entry["actorId"] == co_dm.id.to_string()
            && entry["subjectId"] == member.id.to_string()
    }));
    assert_eq!(
        accept(&app, &member, &member_invite).await.0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        accept(&app, &other_player, &member_invite).await.0,
        StatusCode::OK
    );
    let new_invite = invite(&app, &dm, &campaign, "dm", 1).await;
    let (status, joined) = accept(&app, &member, &new_invite).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(joined["role"], "dm");
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn live_session_resumes_concurrently_and_closed_ids_cannot_be_reused(db: PgPool) {
    let app = fixture(&db).await;
    let dm = actor(&db, "campaign-dm", "member").await;
    let player = actor(&db, "campaign-player", "member").await;
    let first = create(&app, &dm, "Campagna").await;
    let campaign = url(&first);
    let other = url(&create(&app, &dm, "Altra campagna").await);
    let session_url = format!("{campaign}/sessions");
    let player_invite = invite(&app, &dm, &campaign, "player", 1).await;
    assert_eq!(
        accept(&app, &player, &player_invite).await.0,
        StatusCode::OK
    );

    let start = || request(&app, Some(&dm), "POST", &session_url, json!({}));
    let (left, right) = tokio::join!(start(), start());
    assert_eq!(left.0, StatusCode::OK);
    assert_eq!(left, right);
    let id = left.1["id"].as_str().unwrap();
    let campaign_id = Uuid::parse_str(first["id"].as_str().unwrap()).unwrap();
    let session_id = Uuid::parse_str(id).unwrap();
    assert_eq!(
        require_live(&db, campaign_id, session_id, player.id)
            .await
            .unwrap(),
        "player"
    );
    let (status, player_view) = request(&app, Some(&player), "GET", &campaign, Value::Null).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(player_view["liveSession"], left.1);

    let end = format!("{session_url}/{id}/end");
    assert_eq!(
        request(
            &app,
            Some(&dm),
            "POST",
            &format!("{other}/sessions/{id}/end"),
            json!({})
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        request(&app, Some(&player), "POST", &end, json!({}))
            .await
            .0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        request(&app, Some(&dm), "POST", &end, json!({})).await.0,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        require_live(&db, campaign_id, session_id, player.id)
            .await
            .unwrap_err()
            .status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        request(&app, Some(&player), "GET", &campaign, Value::Null)
            .await
            .1,
        player_view_with_ended_session(player_view)
    );
    let reopened = start().await;
    assert_eq!(reopened.0, StatusCode::OK);
    assert_ne!(left.1["id"], reopened.1["id"]);
    assert_eq!(
        request(&app, Some(&dm), "POST", &end, json!({})).await.0,
        StatusCode::NOT_FOUND
    );
}

fn player_view_with_ended_session(mut view: Value) -> Value {
    view["liveSession"] = Value::Null;
    view
}
