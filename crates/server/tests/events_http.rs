use axum::{
    body::{Body, to_bytes},
    http::{Request, StatusCode},
};
use grimoria_protocol::ReleaseInfo;
use grimoria_server::{application::StatusService, http::router};
use grimoria_storage::pool;
use serde_json::Value;
use tower::ServiceExt;

#[tokio::test]
async fn instance_audit_requires_an_authenticated_session() {
    let web = tempfile::tempdir().unwrap();
    let database = pool("postgresql://test@localhost/grimoria").unwrap();
    database.close().await;
    let app = router(
        StatusService::new(ReleaseInfo {
            version: "0.2.0".into(),
            revision: "test".into(),
        }),
        database,
        web.path(),
    );
    let response = app
        .oneshot(
            Request::builder()
                .uri("/api/v1/instance/audit")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    let body = to_bytes(response.into_body(), 16 * 1024).await.unwrap();
    let envelope: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(envelope["error"]["code"], "unauthorized");
}
