use std::fs;

use axum::{
    Router,
    body::{Body, to_bytes},
    http::{Method, Request, StatusCode, header},
    response::Response,
};
use grimoria_protocol::ReleaseInfo;
use grimoria_server::{application::StatusService, http::router};
use grimoria_storage::PgPool;
use serde_json::Value;
use tempfile::TempDir;
use tower::ServiceExt;

fn test_router(database: PgPool) -> (Router, TempDir) {
    let web = tempfile::tempdir().unwrap();
    fs::write(web.path().join("index.html"), "<h1>Grimoria</h1>").unwrap();
    let status = StatusService::new(ReleaseInfo {
        version: "2.3.4".into(),
        revision: "example-commit".into(),
    });
    (router(status, database, web.path()), web)
}

async fn call(
    app: &Router,
    method: Method,
    path: &str,
    cookie: Option<&str>,
    body: Option<Value>,
) -> Response {
    let mut request = Request::builder().method(method).uri(path);
    if let Some(cookie) = cookie {
        request = request.header(header::COOKIE, cookie);
    }
    let body = body.map_or_else(Body::empty, |payload| Body::from(payload.to_string()));
    request = request.header(header::CONTENT_TYPE, "application/json");
    app.clone()
        .oneshot(request.body(body).unwrap())
        .await
        .unwrap()
}

async fn json_body(response: Response) -> Value {
    let body = to_bytes(response.into_body(), 16 * 1024).await.unwrap();
    serde_json::from_slice(&body).unwrap()
}

#[tokio::test]
async fn settings_and_module_listings_require_authentication() {
    let database = grimoria_storage::pool("postgresql://test@localhost/grimoria").unwrap();
    let (app, _web) = test_router(database);
    for path in [
        "/api/v1/settings/me",
        "/api/v1/admin/settings",
        "/api/v1/admin/modules",
        "/api/v1/campaigns/0af0c82c-1876-48a5-b44e-a28b57ec7fb1/settings",
        "/api/v1/campaigns/0af0c82c-1876-48a5-b44e-a28b57ec7fb1/modules",
    ] {
        let response = call(&app, Method::GET, path, None, None).await;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED, "{path}");
        assert_eq!(json_body(response).await["error"]["code"], "unauthorized");
    }
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn settings_honor_scope_authorization_precedence_and_persistence(database: PgPool) {
    use serde_json::json;
    use sqlx::ConnectOptions;

    install(&database).await;
    let (owner_id, owner) = account(&database, "owner").await;
    let (player_id, player) = account(&database, "member").await;
    let first = campaign(&database, owner_id).await;
    let second = campaign(&database, owner_id).await;
    for id in [first, second] {
        sqlx::query("INSERT INTO grimoria.memberships (campaign_id, account_id, role) VALUES ($1, $2, 'player')")
            .bind(id).bind(player_id).execute(&database).await.unwrap();
    }
    let instance = "/api/v1/admin/settings";
    let first_scope = format!("/api/v1/campaigns/{first}/settings");
    let second_scope = format!("/api/v1/campaigns/{second}/settings");
    let personal = |id| format!("/api/v1/settings/me?campaign={id}");
    let (app, _web) = test_router(database.clone());

    let defaults = call(&app, Method::GET, instance, Some(&owner), None).await;
    assert_eq!(
        json_body(defaults).await,
        json!({"density": null, "effectiveDensity": "comfortable"})
    );
    let studio = |id| format!("{}&studio=true", personal(id));
    for (url, cookie, effective) in [
        (personal(first), &owner, "comfortable"),
        (studio(first), &owner, "compact"),
        (studio(first), &player, "comfortable"),
    ] {
        let response = call(&app, Method::GET, &url, Some(cookie), None).await;
        assert_eq!(response.status(), StatusCode::OK, "{url}");
        assert_eq!(
            json_body(response).await,
            json!({"density": null, "effectiveDensity": effective})
        );
    }
    for url in [instance, &first_scope] {
        for method in [Method::GET, Method::PUT] {
            let response = call(
                &app,
                method,
                url,
                Some(&player),
                Some(json!({"density": "compact"})),
            )
            .await;
            assert_eq!(response.status(), StatusCode::FORBIDDEN, "{url}");
        }
    }

    for (url, cookie, density) in [
        (instance, &owner, "compact"),
        (&first_scope, &owner, "comfortable"),
        (&personal(second), &player, "comfortable"),
    ] {
        let response = call(
            &app,
            Method::PUT,
            url,
            Some(cookie),
            Some(json!({ "density": density })),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK, "{url}");
        assert_eq!(json_body(response).await["density"], density);
    }

    let response = call(
        &app,
        Method::PUT,
        &personal(second),
        Some(&player),
        Some(json!({"density": "extreme"})),
    )
    .await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let response = call(
        &app,
        Method::PUT,
        &personal(second),
        Some(&player),
        Some(json!({})),
    )
    .await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);

    drop(app);
    let url = database.connect_options().to_url_lossy();
    let fresh_pool = grimoria_storage::pool(url.as_str()).unwrap();
    let (new_app, _new_web) = test_router(fresh_pool);
    for (url, cookie, stored, effective) in [
        (&first_scope, &owner, json!("comfortable"), "comfortable"),
        (&second_scope, &owner, Value::Null, "compact"),
        (&studio(first), &owner, Value::Null, "comfortable"),
        (&personal(second), &owner, Value::Null, "compact"),
        (
            &personal(first),
            &player,
            json!("comfortable"),
            "comfortable",
        ),
        (
            &personal(second),
            &player,
            json!("comfortable"),
            "comfortable",
        ),
    ] {
        let response = call(&new_app, Method::GET, url, Some(cookie), None).await;
        assert_eq!(response.status(), StatusCode::OK, "{url}");
        assert_eq!(
            json_body(response).await,
            json!({"density":stored,"effectiveDensity":effective})
        );
    }

    let response = call(
        &new_app,
        Method::PUT,
        &personal(second),
        Some(&player),
        Some(json!({"density": null})),
    )
    .await;
    assert_eq!(
        json_body(response).await,
        json!({"density":null,"effectiveDensity":"compact"})
    );
    let response = call(
        &new_app,
        Method::PUT,
        &studio(first),
        Some(&owner),
        Some(json!({"density": "comfortable"})),
    )
    .await;
    assert_eq!(
        json_body(response).await,
        json!({"density":"comfortable","effectiveDensity":"comfortable"})
    );
    let response = call(&new_app, Method::GET, &studio(second), Some(&owner), None).await;
    assert_eq!(
        json_body(response).await,
        json!({"density":"comfortable","effectiveDensity":"comfortable"})
    );
    sqlx::query("UPDATE grimoria.memberships SET revoked_at = clock_timestamp() WHERE campaign_id = $1 AND account_id = $2")
        .bind(second)
        .bind(player_id)
        .execute(&database)
        .await
        .unwrap();
    let response = call(
        &new_app,
        Method::GET,
        &personal(second),
        Some(&player),
        None,
    )
    .await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    let response = call(
        &new_app,
        Method::GET,
        "/api/v1/settings/me",
        Some(&player),
        None,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn campaign_module_override_controls_both_navigation_and_commands(database: PgPool) {
    use serde_json::json;

    install(&database).await;
    let (owner_id, owner) = account(&database, "owner").await;
    let (player_id, player) = account(&database, "member").await;
    let allowed = campaign(&database, owner_id).await;
    let disabled = campaign(&database, owner_id).await;
    for id in [allowed, disabled] {
        sqlx::query("INSERT INTO grimoria.memberships (campaign_id, account_id, role) VALUES ($1, $2, 'player')")
            .bind(id).bind(player_id).execute(&database).await.unwrap();
    }
    let (app, _web) = test_router(database);
    let modules = |id| format!("/api/v1/campaigns/{id}/modules");
    let assets = |id| format!("/api/v1/campaigns/{id}/assets");
    let rule_books = format!("{}/compendium", modules(disabled));
    let builder = format!("{}/character-builder", modules(disabled));
    let response = call(
        &app,
        Method::PUT,
        &rule_books,
        Some(&owner),
        Some(json!({"enabled": false})),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let response = call(&app, Method::GET, &modules(disabled), Some(&player), None).await;
    let visible = json_body(response).await;
    assert!(
        visible["modules"]
            .as_array()
            .unwrap()
            .iter()
            .all(|m| m["id"] != "character-builder")
    );
    let response = call(
        &app,
        Method::PUT,
        &builder,
        Some(&owner),
        Some(json!({"enabled": true})),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CONFLICT);
    assert!(
        json_body(response).await["error"]["message"]
            .as_str()
            .unwrap()
            .contains("compendium")
    );
    let response = call(
        &app,
        Method::PUT,
        &rule_books,
        Some(&owner),
        Some(json!({"enabled": null})),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let active = modules(allowed);
    let inactive = modules(disabled);
    let toggle = format!("{inactive}/campaign-assets");
    let response = call(
        &app,
        Method::PUT,
        &toggle,
        Some(&player),
        Some(json!({"enabled": false})),
    )
    .await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    let response = call(
        &app,
        Method::PUT,
        &toggle,
        Some(&owner),
        Some(json!({"enabled": false})),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = json_body(response).await;
    let asset_module = |body: &Value| {
        body["modules"]
            .as_array()
            .unwrap()
            .iter()
            .find(|m| m["id"] == "campaign-assets")
            .cloned()
            .unwrap()
    };
    assert_eq!(asset_module(&body)["page"], Value::Null);
    assert_eq!(asset_module(&body)["available"], false);

    let response = call(&app, Method::GET, &active, Some(&player), None).await;
    assert_eq!(asset_module(&json_body(response).await)["page"], "assets");
    let response = call(&app, Method::GET, &inactive, Some(&player), None).await;
    let check_visible =
        |body: &Value| {
            let modules = body["modules"].as_array().unwrap();
            assert_eq!(modules.len(), 3);
            assert!(
                modules
                    .iter()
                    .any(|m| m["id"] == "compendium" && m["available"] == true)
            );
            assert!(
                modules.iter().any(|m| m["id"] == "character-builder"
                    && m["dependencies"] == json!(["compendium"]))
            );
            assert!(
                modules
                    .iter()
                    .any(|m| m["id"] == "rtdungeon" && m["available"] == true)
            );
        };
    check_visible(&json_body(response).await);
    let response = call(&app, Method::GET, &assets(allowed), Some(&player), None).await;
    assert_eq!(response.status(), StatusCode::OK);
    let response = call(&app, Method::GET, &assets(disabled), Some(&player), None).await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);

    let upload = json!({"name":"fixture.txt","mediaType":"text/plain","content":"Zml4dHVyZQ=="});
    let response = call(
        &app,
        Method::POST,
        &assets(allowed),
        Some(&owner),
        Some(upload.clone()),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let uploaded = json_body(response).await;
    let content = format!(
        "{}/{}/content",
        assets(allowed),
        uploaded["id"].as_str().unwrap()
    );
    let response = call(&app, Method::GET, &content, Some(&owner), None).await;
    assert_eq!(response.status(), StatusCode::OK);
    let response = call(
        &app,
        Method::POST,
        &assets(disabled),
        Some(&owner),
        Some(upload),
    )
    .await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);

    let instance_toggle = "/api/v1/admin/modules/campaign-assets";
    let response = call(
        &app,
        Method::PUT,
        instance_toggle,
        Some(&owner),
        Some(json!({"enabled": false})),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let response = call(&app, Method::GET, &active, Some(&owner), None).await;
    assert_eq!(asset_module(&json_body(response).await)["available"], false);
    let response = call(&app, Method::GET, &content, Some(&owner), None).await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    let response = call(
        &app,
        Method::PUT,
        &toggle,
        Some(&owner),
        Some(json!({"enabled": true})),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CONFLICT);
    let response = call(
        &app,
        Method::PUT,
        instance_toggle,
        Some(&owner),
        Some(json!({"enabled": null})),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let response = call(&app, Method::GET, &content, Some(&owner), None).await;
    assert_eq!(response.status(), StatusCode::OK);
    let response = call(&app, Method::GET, &inactive, Some(&player), None).await;
    check_visible(&json_body(response).await);
}

async fn install(database: &PgPool) {
    use sqlx::ConnectOptions;
    let url = database.connect_options().to_url_lossy();
    grimoria_storage::migrate(url.as_str()).await.unwrap();
}

async fn account(database: &PgPool, role: &str) -> (uuid::Uuid, String) {
    let id = uuid::Uuid::new_v4();
    let token = format!(
        "{}{}",
        uuid::Uuid::new_v4().simple(),
        uuid::Uuid::new_v4().simple()
    );
    sqlx::query("INSERT INTO grimoria.accounts (id, username, name, role, password_hash) VALUES ($1, $2, $3, $4, 'test-placeholder')")
        .bind(id).bind(id.simple().to_string()).bind(role).bind(role)
        .execute(database).await.unwrap();
    sqlx::query("INSERT INTO grimoria.sessions (account_id, token_hash, expires_at) VALUES ($1, sha256(convert_to($2, 'UTF8')), now() + interval '1 hour')")
        .bind(id).bind(&token).execute(database).await.unwrap();
    let cookie_name = if grimoria_server::platform::secure_cookies() {
        "__Host-grimoria_session"
    } else {
        "grimoria_session"
    };
    (id, format!("{cookie_name}={token}"))
}

async fn campaign(database: &PgPool, owner: uuid::Uuid) -> uuid::Uuid {
    let id = uuid::Uuid::new_v4();
    sqlx::query(
        "INSERT INTO grimoria.campaigns (id, name, owner_id) VALUES ($1, 'Campagna fixture', $2)",
    )
    .bind(id)
    .bind(owner)
    .execute(database)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO grimoria.memberships (campaign_id, account_id, role) VALUES ($1, $2, 'dm')",
    )
    .bind(id)
    .bind(owner)
    .execute(database)
    .await
    .unwrap();
    id
}
