use std::path::Path;

use axum::{
    Json, Router,
    extract::{Request, State},
    http::{HeaderValue, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{any, get},
};
use grimoria_protocol::{ApiError, ErrorResponse, STATUS_PATH};
use grimoria_storage::{PgPool, check_ready};
use tower_http::services::{ServeDir, ServeFile};
use uuid::Uuid;

use crate::application::StatusService;

const NO_STORE: [(header::HeaderName, &str); 1] = [(header::CACHE_CONTROL, "no-store")];

pub fn router(status: StatusService, database: PgPool, web_dir: &Path) -> Router {
    let diagnostics = Router::new()
        .route(STATUS_PATH, get(get_status).fallback(method_not_allowed))
        .route("/api", any(api_not_found))
        .route("/api/", any(api_not_found))
        .route("/api/{*path}", any(api_not_found))
        .with_state(status);

    let platform = crate::platform::router(database.clone());

    let health = Router::new()
        .route("/health/live", get(live))
        .route("/health/ready", get(ready))
        .with_state(database);

    let shell = Router::new()
        .route_service("/", ServeFile::new(web_dir.join("index.html")))
        .route_service("/index.html", ServeFile::new(web_dir.join("index.html")))
        .route_service("/sw.js", ServeFile::new(web_dir.join("sw.js")))
        .layer(middleware::from_fn(revalidate_shell));

    diagnostics
        .merge(health)
        .merge(platform)
        .merge(shell)
        .fallback_service(ServeDir::new(web_dir))
}

async fn revalidate_shell(mut request: Request, next: Next) -> Response {
    // A rollback can serve a different shell with an older filesystem timestamp.
    request.headers_mut().remove(header::IF_MODIFIED_SINCE);
    let mut response = next.run(request).await;
    response.headers_mut().remove(header::LAST_MODIFIED);
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    response
}

async fn get_status(State(status): State<StatusService>) -> impl IntoResponse {
    (NO_STORE, Json(status.status(Uuid::new_v4().to_string())))
}

async fn api_not_found() -> impl IntoResponse {
    api_error(StatusCode::NOT_FOUND, "not_found", "API route not found")
}

async fn method_not_allowed() -> impl IntoResponse {
    api_error(
        StatusCode::METHOD_NOT_ALLOWED,
        "method_not_allowed",
        "Method not allowed",
    )
}

fn api_error(status: StatusCode, code: &str, message: &str) -> impl IntoResponse {
    let error = ApiError {
        code: code.into(),
        message: message.into(),
    };
    let envelope = ErrorResponse::new(Uuid::new_v4().to_string(), error);
    (status, NO_STORE, Json(envelope))
}

async fn live() -> impl IntoResponse {
    (NO_STORE, "live")
}

async fn ready(State(database): State<PgPool>) -> impl IntoResponse {
    match check_ready(&database).await {
        Ok(()) => (StatusCode::OK, NO_STORE, "ready".to_owned()),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, NO_STORE, error.to_string()),
    }
}
