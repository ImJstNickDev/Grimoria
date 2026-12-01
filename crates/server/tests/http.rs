use std::fs;

use axum::{
    Router,
    body::{Body, to_bytes},
    http::{Method, Request, StatusCode, header},
    response::Response,
};
use grimoria_protocol::ReleaseInfo;
use grimoria_server::{application::StatusService, http::router};
use grimoria_storage::pool;
use serde_json::Value;
use tempfile::TempDir;
use tower::ServiceExt;

async fn test_router() -> (Router, TempDir) {
    let web = tempfile::tempdir().unwrap();
    fs::write(web.path().join("index.html"), "<h1>Grimoria</h1>").unwrap();
    fs::write(web.path().join("sw.js"), "// fixture").unwrap();
    let database = pool("postgresql://test@localhost/grimoria").unwrap();
    database.close().await;
    let status = StatusService::new(ReleaseInfo {
        version: "2.3.4".into(),
        revision: "example-commit".into(),
    });

    (router(status, database, web.path()), web)
}

async fn request(app: Router, method: Method, path: &str) -> Response {
    app.oneshot(
        Request::builder()
            .method(method)
            .uri(path)
            .body(Body::empty())
            .unwrap(),
    )
    .await
    .unwrap()
}

async fn json_body(response: Response) -> Value {
    let body = to_bytes(response.into_body(), 16 * 1024).await.unwrap();
    serde_json::from_slice(&body).unwrap()
}

#[tokio::test]
async fn diagnostic_status_is_available_when_the_database_is_unavailable() {
    let (app, _web) = test_router().await;
    let response = request(app.clone(), Method::GET, "/api/v1/status").await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");

    let status = json_body(response).await;
    assert_eq!(status["protocolVersion"], 1);
    assert_eq!(status["release"]["version"], "2.3.4");
    assert_eq!(status["release"]["revision"], "example-commit");
    let correlation_id = status["correlationId"].as_str().unwrap();
    assert!(!correlation_id.is_empty());

    let next_status = json_body(request(app, Method::GET, "/api/v1/status").await).await;
    assert_ne!(next_status["correlationId"], correlation_id);
}

#[tokio::test]
async fn api_path_and_method_errors_use_the_api_contract() {
    let (app, _web) = test_router().await;
    let response = request(app.clone(), Method::POST, "/api/v1/status").await;
    assert_eq!(response.status(), StatusCode::METHOD_NOT_ALLOWED);
    assert_eq!(response.headers()[header::CONTENT_TYPE], "application/json");
    let wrong_method = json_body(response).await;
    assert_eq!(wrong_method["protocolVersion"], 1);
    assert_eq!(wrong_method["error"]["code"], "method_not_allowed");
    assert!(!wrong_method["correlationId"].as_str().unwrap().is_empty());

    for (method, path) in [
        (Method::GET, "/api"),
        (Method::GET, "/api/"),
        (Method::POST, "/api/"),
        (Method::GET, "/api/v2/status"),
    ] {
        let response = request(app.clone(), method, path).await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        assert_eq!(
            response
                .headers()
                .get(header::CONTENT_TYPE)
                .and_then(|value| value.to_str().ok()),
            Some("application/json"),
            "{path}"
        );
        assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
        let body = json_body(response).await;
        assert_eq!(body["protocolVersion"], 1);
        assert_eq!(body["error"]["code"], "not_found");
        assert!(!body["correlationId"].as_str().unwrap().is_empty());
    }
}

#[tokio::test]
async fn liveness_remains_independent_of_database_readiness() {
    let (app, _web) = test_router().await;
    let live = request(app.clone(), Method::GET, "/health/live").await;
    let ready = request(app, Method::GET, "/health/ready").await;

    assert_eq!(live.status(), StatusCode::OK);
    assert_eq!(ready.status(), StatusCode::SERVICE_UNAVAILABLE);
}

#[tokio::test]
async fn runtime_web_directory_serves_the_shell_and_revalidates_its_worker() {
    let (app, _web) = test_router().await;
    let index = request(app.clone(), Method::GET, "/").await;
    assert_eq!(index.status(), StatusCode::OK);
    assert_eq!(
        to_bytes(index.into_body(), 1024).await.unwrap(),
        "<h1>Grimoria</h1>"
    );

    let worker = request(app, Method::GET, "/sw.js").await;
    assert_eq!(worker.status(), StatusCode::OK);
    assert_eq!(worker.headers()[header::CACHE_CONTROL], "no-cache");
}

#[tokio::test]
async fn mutable_shell_is_served_even_after_a_newer_image_was_cached() {
    let (app, web) = test_router().await;
    fs::create_dir(web.path().join("assets")).unwrap();
    fs::write(
        web.path().join("assets/index-abc123.js"),
        "// fingerprinted",
    )
    .unwrap();
    let conditional_request = |path| {
        Request::builder()
            .uri(path)
            .header(header::IF_MODIFIED_SINCE, "Fri, 01 Jan 2100 00:00:00 GMT")
            .body(Body::empty())
            .unwrap()
    };

    for (path, expected) in [
        ("/", "<h1>Grimoria</h1>"),
        ("/index.html", "<h1>Grimoria</h1>"),
        ("/sw.js", "// fixture"),
    ] {
        let response = app
            .clone()
            .oneshot(conditional_request(path))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK, "{path}");
        assert_eq!(response.headers()[header::CACHE_CONTROL], "no-cache");
        assert!(!response.headers().contains_key(header::LAST_MODIFIED));
        assert_eq!(
            to_bytes(response.into_body(), 1024).await.unwrap(),
            expected
        );
    }

    let asset_path = "/assets/index-abc123.js";
    let asset = request(app.clone(), Method::GET, asset_path).await;
    assert!(asset.headers().contains_key(header::LAST_MODIFIED));
    let cached = app.oneshot(conditional_request(asset_path)).await.unwrap();
    assert_eq!(cached.status(), StatusCode::NOT_MODIFIED);
}
