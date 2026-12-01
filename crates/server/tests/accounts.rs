use axum::{
    Router,
    body::{Body, to_bytes},
    http::{Method, Request, StatusCode, header},
    response::Response,
};
use grimoria_server::platform::{self, auth};
use grimoria_storage::{PgPool, migrate};
use serde_json::{Value, json};
use sqlx::ConnectOptions;
use tower::ServiceExt;
use uuid::Uuid;

const PASSWORD: &str = "test credentials 2026";

async fn app(db: &PgPool) -> Router {
    migrate(db.connect_options().to_url_lossy().as_str())
        .await
        .unwrap();
    platform::router(db.clone())
}

async fn send(
    app: &Router,
    method: Method,
    path: &str,
    session: Option<&str>,
    payload: Value,
) -> Response {
    let mut request = Request::builder().method(method).uri(path);
    if let Some(session) = session {
        request = request.header(header::COOKIE, session);
    }
    app.clone()
        .oneshot(
            request
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(payload.to_string()))
                .unwrap(),
        )
        .await
        .unwrap()
}

fn credentials(token: &str, username: &str) -> Value {
    json!({"token": token, "username": username, "name": username, "password": PASSWORD})
}

fn cookie(response: &Response) -> String {
    response.headers()[header::SET_COOKIE]
        .to_str()
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_owned()
}

async fn body(response: Response) -> Value {
    let bytes = to_bytes(response.into_body(), 16_384).await.unwrap();
    serde_json::from_slice(&bytes).unwrap()
}

async fn owner(app: &Router, db: &PgPool) -> String {
    let token = auth::issue_setup_token(db).await.unwrap().unwrap();
    let response = send(
        app,
        Method::POST,
        "/api/v1/setup",
        None,
        credentials(&token, "owner"),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    cookie(&response)
}

async fn invite(app: &Router, owner: &str, max_uses: u32) -> Value {
    let response = send(
        app,
        Method::POST,
        "/api/v1/admin/invites",
        Some(owner),
        json!({"maxUses":max_uses,"expiresInHours":24}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    body(response).await
}

async fn register(app: &Router, invite: &Value, username: &str) -> Response {
    send(
        app,
        Method::POST,
        "/api/v1/auth/register",
        None,
        credentials(invite["token"].as_str().unwrap(), username),
    )
    .await
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn setup_accepts_one_owner_and_consumes_only_the_current_token(db: PgPool) {
    let app = app(&db).await;
    let status = send(&app, Method::GET, "/api/v1/setup", None, Value::Null).await;
    assert_eq!(body(status).await, json!({"required":true}));
    let obsolete = auth::issue_setup_token(&db).await.unwrap().unwrap();
    let token = auth::issue_setup_token(&db).await.unwrap().unwrap();
    let obsolete = send(
        &app,
        Method::POST,
        "/api/v1/setup",
        None,
        credentials(&obsolete, "owner"),
    )
    .await;
    assert_eq!(obsolete.status(), StatusCode::UNAUTHORIZED);

    let (a, b) = tokio::join!(
        send(
            &app,
            Method::POST,
            "/api/v1/setup",
            None,
            credentials(&token, "owner1")
        ),
        send(
            &app,
            Method::POST,
            "/api/v1/setup",
            None,
            credentials(&token, "owner2")
        )
    );
    let (created, rejected) = if a.status() == StatusCode::CREATED {
        (a, b)
    } else {
        (b, a)
    };
    assert_eq!(created.status(), StatusCode::CREATED);
    assert_eq!(rejected.status(), StatusCode::CONFLICT);
    let set_cookie = created.headers()[header::SET_COOKIE].to_str().unwrap();
    assert!(set_cookie.starts_with("__Host-grimoria_session="));
    for attr in ["HttpOnly", "Secure", "SameSite=Strict", "Path=/"] {
        assert!(set_cookie.split(';').any(|value| value.trim() == attr));
    }
    let session = cookie(&created);
    assert_eq!(body(created).await["role"], "owner");
    let me = send(
        &app,
        Method::GET,
        "/api/v1/auth/me",
        Some(&session),
        Value::Null,
    )
    .await;
    assert_eq!(body(me).await["role"], "owner");
    assert!(auth::issue_setup_token(&db).await.unwrap().is_none());
    let status = send(&app, Method::GET, "/api/v1/setup", None, Value::Null).await;
    assert_eq!(body(status).await, json!({"required":false}));
    let rows: Vec<(String, String)> =
        sqlx::query_as("SELECT role, password_hash FROM grimoria.accounts")
            .fetch_all(&db)
            .await
            .unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].0, "owner");
    assert!(rows[0].1.starts_with("$argon2id$"));
    let stored: Vec<u8> = sqlx::query_scalar("SELECT token_hash FROM grimoria.sessions")
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(stored.len(), 32);
    assert_ne!(
        stored.as_slice(),
        session.split_once('=').unwrap().1.as_bytes()
    );
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn login_rotation_and_logout_revoke_the_original_sessions(db: PgPool) {
    let app = app(&db).await;
    let original = owner(&app, &db).await;
    let response = send(
        &app,
        Method::POST,
        "/api/v1/auth/login",
        Some(&original),
        json!({
            "username": "OWNER", "password": PASSWORD
        }),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let current = cookie(&response);
    assert_ne!(current, original);

    let me = send(
        &app,
        Method::GET,
        "/api/v1/auth/me",
        Some(&original),
        Value::Null,
    )
    .await;
    assert_eq!(me.status(), StatusCode::UNAUTHORIZED);
    let me = send(
        &app,
        Method::GET,
        "/api/v1/auth/me",
        Some(&current),
        Value::Null,
    )
    .await;
    assert_eq!(body(me).await["username"], "owner");
    let logout = send(
        &app,
        Method::POST,
        "/api/v1/auth/logout",
        Some(&current),
        json!({}),
    )
    .await;
    assert_eq!(logout.status(), StatusCode::NO_CONTENT);
    assert!(
        logout.headers()[header::SET_COOKIE]
            .to_str()
            .unwrap()
            .contains("Max-Age=0")
    );
    let me = send(
        &app,
        Method::GET,
        "/api/v1/auth/me",
        Some(&current),
        Value::Null,
    )
    .await;
    assert_eq!(me.status(), StatusCode::UNAUTHORIZED);
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn login_throttles_repeated_unknown_usernames(db: PgPool) {
    let app = app(&db).await;
    for _ in 0..8 {
        let response = send(
            &app,
            Method::POST,
            "/api/v1/auth/login",
            None,
            json!({
                "username": "unknown", "password": PASSWORD
            }),
        )
        .await;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    }
    let denied = send(
        &app,
        Method::POST,
        "/api/v1/auth/login",
        None,
        json!({
            "username": "Unknown", "password": PASSWORD
        }),
    )
    .await;
    assert_eq!(denied.status(), StatusCode::TOO_MANY_REQUESTS);
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn switching_accounts_revokes_only_the_browser_session(db: PgPool) {
    let app = app(&db).await;
    let previous = owner(&app, &db).await;
    let device = send(
        &app,
        Method::POST,
        "/api/v1/auth/login",
        None,
        json!({"username": "owner", "password": PASSWORD}),
    )
    .await;
    let device = cookie(&device);
    let invitation = invite(&app, &previous, 1).await;
    let account = send(
        &app,
        Method::POST,
        "/api/v1/auth/register",
        Some(&previous),
        credentials(invitation["token"].as_str().unwrap(), "friend"),
    )
    .await;
    assert_eq!(account.status(), StatusCode::CREATED);
    let account = cookie(&account);
    let me = "/api/v1/auth/me";
    assert_eq!(
        send(&app, Method::GET, me, Some(&previous), Value::Null)
            .await
            .status(),
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        send(&app, Method::GET, me, Some(&device), Value::Null)
            .await
            .status(),
        StatusCode::OK
    );
    let login = send(
        &app,
        Method::POST,
        "/api/v1/auth/login",
        Some(&account),
        json!({"username": "owner", "password": PASSWORD}),
    )
    .await;
    assert_eq!(login.status(), StatusCode::OK);
    assert_eq!(
        send(&app, Method::GET, me, Some(&account), Value::Null)
            .await
            .status(),
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        send(&app, Method::GET, me, Some(&device), Value::Null)
            .await
            .status(),
        StatusCode::OK
    );
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn registration_rejects_exhausted_expired_and_revoked_invites(db: PgPool) {
    let app = app(&db).await;
    let owner = owner(&app, &db).await;
    let invitation = invite(&app, &owner, 1).await;
    let duplicate = send(
        &app,
        Method::POST,
        "/api/v1/auth/register",
        Some(&owner),
        credentials(invitation["token"].as_str().unwrap(), "OWNER"),
    )
    .await;
    assert_eq!(duplicate.status(), StatusCode::CONFLICT);
    let (a, b) = tokio::join!(
        register(&app, &invitation, "friend1"),
        register(&app, &invitation, "friend2")
    );
    let (created, rejected) = if a.status() == StatusCode::CREATED {
        (a, b)
    } else {
        (b, a)
    };
    assert_eq!(created.status(), StatusCode::CREATED);
    assert_eq!(rejected.status(), StatusCode::BAD_REQUEST);
    assert_eq!(body(created).await["role"], "member");

    let expired = invite(&app, &owner, 1).await;
    sqlx::query("UPDATE grimoria.instance_invites SET expires_at = now() WHERE id::text = $1")
        .bind(expired["id"].as_str().unwrap())
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(
        register(&app, &expired, "friend3").await.status(),
        StatusCode::BAD_REQUEST
    );
    let revoked = invite(&app, &owner, 1).await;
    let revoke_path = format!("/api/v1/admin/invites/{}", revoked["id"].as_str().unwrap());
    assert_eq!(
        send(&app, Method::DELETE, &revoke_path, Some(&owner), json!({}))
            .await
            .status(),
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        register(&app, &revoked, "friend4").await.status(),
        StatusCode::BAD_REQUEST
    );

    let listed = send(
        &app,
        Method::GET,
        "/api/v1/admin/invites",
        Some(&owner),
        Value::Null,
    )
    .await;
    let listed = body(listed).await;
    let invites = listed["invites"].as_array().unwrap();
    assert_eq!(invites.len(), 3);
    let exhausted = invites
        .iter()
        .find(|row| row["id"] == invitation["id"])
        .unwrap();
    assert_eq!(exhausted["remainingUses"], 0);
    assert!(invites.iter().all(|row| row.get("token").is_none()));
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn concurrent_demotions_preserve_an_active_owner(db: PgPool) {
    let app = app(&db).await;
    let first = owner(&app, &db).await;
    let invitation = invite(&app, &first, 1).await;
    let second = register(&app, &invitation, "friend").await;
    let second_cookie = cookie(&second);
    let second_id = body(second).await["id"].as_str().unwrap().to_owned();
    let me = send(
        &app,
        Method::GET,
        "/api/v1/auth/me",
        Some(&first),
        Value::Null,
    )
    .await;
    let first_id = body(me).await["id"].as_str().unwrap().to_owned();
    let first_path = format!("/api/v1/admin/accounts/{first_id}");
    let second_path = format!("/api/v1/admin/accounts/{second_id}");
    let promoted = send(
        &app,
        Method::PATCH,
        &second_path,
        Some(&first),
        json!({"role":"owner"}),
    )
    .await;
    assert_eq!(promoted.status(), StatusCode::OK);

    let (a, b) = tokio::join!(
        send(
            &app,
            Method::PATCH,
            &first_path,
            Some(&first),
            json!({"role":"member"})
        ),
        send(
            &app,
            Method::PATCH,
            &second_path,
            Some(&second_cookie),
            json!({"role":"member"})
        ),
    );
    let mut statuses = [a.status(), b.status()];
    statuses.sort();
    assert_eq!(statuses, [StatusCode::OK, StatusCode::CONFLICT]);
    let remaining: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM grimoria.accounts WHERE role = 'owner' AND NOT suspended",
    )
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(remaining, 1);
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn admin_permissions_prevent_escalation_and_suspension_revokes_sessions(db: PgPool) {
    let app = app(&db).await;
    let owner = owner(&app, &db).await;
    let invitation = invite(&app, &owner, 2).await;
    let admin = register(&app, &invitation, "admin").await;
    let admin_cookie = cookie(&admin);
    let admin_id = body(admin).await["id"].as_str().unwrap().to_owned();
    let player = register(&app, &invitation, "player").await;
    let player_cookie = cookie(&player);
    let player_id = body(player).await["id"].as_str().unwrap().to_owned();
    let accounts = "/api/v1/admin/accounts";
    let admin_path = format!("{accounts}/{admin_id}");
    let player_path = format!("{accounts}/{player_id}");
    let me = send(
        &app,
        Method::GET,
        "/api/v1/auth/me",
        Some(&owner),
        Value::Null,
    )
    .await;
    let owner_path = format!("{accounts}/{}", body(me).await["id"].as_str().unwrap());

    let campaign = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO grimoria.campaigns (id, name, owner_id)
        SELECT $1, 'Synthetic campaign', id FROM grimoria.accounts WHERE username = 'owner'",
    )
    .bind(campaign)
    .execute(&db)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO grimoria.memberships (campaign_id, account_id, role)
        SELECT $1, id, 'player' FROM grimoria.accounts WHERE username = 'player'",
    )
    .bind(campaign)
    .execute(&db)
    .await
    .unwrap();

    assert_eq!(
        send(
            &app,
            Method::GET,
            accounts,
            Some(&player_cookie),
            Value::Null
        )
        .await
        .status(),
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        send(
            &app,
            Method::PATCH,
            &player_path,
            Some(&player_cookie),
            json!({"role":"owner"})
        )
        .await
        .status(),
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        send(
            &app,
            Method::PATCH,
            &owner_path,
            Some(&owner),
            json!({"suspended":true})
        )
        .await
        .status(),
        StatusCode::CONFLICT
    );
    assert_eq!(
        send(
            &app,
            Method::PATCH,
            &owner_path,
            Some(&owner),
            json!({"role":"member"})
        )
        .await
        .status(),
        StatusCode::CONFLICT
    );
    assert_eq!(
        send(
            &app,
            Method::PATCH,
            &admin_path,
            Some(&owner),
            json!({"role":"admin"})
        )
        .await
        .status(),
        StatusCode::OK
    );

    let listed = send(
        &app,
        Method::GET,
        accounts,
        Some(&admin_cookie),
        Value::Null,
    )
    .await;
    assert_eq!(body(listed).await["accounts"].as_array().unwrap().len(), 3);
    assert_eq!(
        send(
            &app,
            Method::PATCH,
            &player_path,
            Some(&admin_cookie),
            json!({"role":"admin"})
        )
        .await
        .status(),
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        send(
            &app,
            Method::PATCH,
            &owner_path,
            Some(&admin_cookie),
            json!({"suspended":true})
        )
        .await
        .status(),
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        send(
            &app,
            Method::PATCH,
            &player_path,
            Some(&admin_cookie),
            json!({"suspended":true})
        )
        .await
        .status(),
        StatusCode::OK
    );
    let me = send(
        &app,
        Method::GET,
        "/api/v1/auth/me",
        Some(&player_cookie),
        Value::Null,
    )
    .await;
    assert_eq!(me.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(
        send(
            &app,
            Method::PATCH,
            &player_path,
            Some(&admin_cookie),
            json!({"suspended":false})
        )
        .await
        .status(),
        StatusCode::OK
    );
    let me = send(
        &app,
        Method::GET,
        "/api/v1/auth/me",
        Some(&player_cookie),
        Value::Null,
    )
    .await;
    assert_eq!(me.status(), StatusCode::UNAUTHORIZED);

    let events: Vec<String> = sqlx::query_scalar(
        "SELECT kind FROM grimoria.outbox_events WHERE campaign_id = $1 AND recipient_id IS NULL ORDER BY sequence",
    ).bind(campaign).fetch_all(&db).await.unwrap();
    assert_eq!(events, vec!["projection.changed", "projection.changed"]);
    let changes: Vec<String> = sqlx::query_scalar(
        "SELECT action FROM grimoria.audit_entries WHERE subject_id = $1 AND campaign_id IS NULL ORDER BY occurred_at",
    ).bind(player_id.parse::<Uuid>().unwrap()).fetch_all(&db).await.unwrap();
    assert_eq!(
        changes,
        vec!["account.register", "account.suspended", "account.restored"]
    );
}
