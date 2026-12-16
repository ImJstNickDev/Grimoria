//! Shared HTTP boundary and campaign platform routes.
pub mod assets;
pub mod auth;
mod builder;
pub mod campaigns;
pub mod catalog;
mod combat;
mod equipment_errata;
pub mod events;
mod game;
pub mod live;
mod narrative;
pub use narrative::{work_engine, work_playback};
mod narrative_chat;
mod narrative_notices;
mod narrative_rolls;
pub mod options;
pub mod people;
mod physical_d20;
mod runtime_timing;

use axum::{
    Json, Router,
    extract::{MatchedPath, Request},
    http::{HeaderMap, HeaderValue, Method, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
};
use grimoria_protocol::{ApiError, ErrorResponse};
use sqlx::PgPool;
use url::Url;
use uuid::Uuid;

pub type Result<T> = std::result::Result<T, Problem>;

#[derive(Debug)]
pub struct Problem {
    pub status: StatusCode,
    pub code: &'static str,
    pub message: String,
}

impl Problem {
    pub fn new(status: StatusCode, code: &'static str, message: &str) -> Self {
        Self {
            status,
            code,
            message: message.to_owned(),
        }
    }
    pub fn bad(message: &str) -> Self {
        Self::new(StatusCode::BAD_REQUEST, "invalid_request", message)
    }
    pub fn unauthorized() -> Self {
        Self::new(
            StatusCode::UNAUTHORIZED,
            "unauthorized",
            "Accedi per continuare.",
        )
    }
    pub fn forbidden() -> Self {
        Self::new(
            StatusCode::FORBIDDEN,
            "forbidden",
            "Operazione non consentita.",
        )
    }
    pub fn missing() -> Self {
        Self::new(
            StatusCode::NOT_FOUND,
            "not_found",
            "Risorsa non disponibile.",
        )
    }
    pub fn conflict(message: &str) -> Self {
        Self::new(StatusCode::CONFLICT, "conflict", message)
    }
    pub fn rate_limited() -> Self {
        Self::new(
            StatusCode::TOO_MANY_REQUESTS,
            "too_many_requests",
            "Troppi tentativi. Riprova più tardi.",
        )
    }
    pub fn internal() -> Self {
        Self::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal_error",
            "Operazione temporaneamente non disponibile.",
        )
    }
}

impl From<sqlx::Error> for Problem {
    fn from(error: sqlx::Error) -> Self {
        match error {
            sqlx::Error::RowNotFound => Self::missing(),
            // Avoid exposing submitted values, credentials or private record contents in logs.
            _ => {
                eprintln!(
                    "Platform database error ({:?})",
                    error.as_database_error().and_then(|db| db.code())
                );
                Self::internal()
            }
        }
    }
}

impl IntoResponse for Problem {
    fn into_response(self) -> Response {
        (
            self.status,
            Json(ErrorResponse::new(
                Uuid::new_v4().to_string(),
                ApiError {
                    code: self.code.into(),
                    message: self.message,
                },
            )),
        )
            .into_response()
    }
}

fn web_origin(raw: &str) -> Option<String> {
    let url = Url::parse(raw).ok()?;
    if !matches!(url.scheme(), "http" | "https")
        || !url.has_host()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.path() != "/"
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return None;
    }
    Some(url.origin().ascii_serialization())
}

fn public_origin() -> Option<String> {
    std::env::var("GRIMORIA_PUBLIC_ORIGIN")
        .ok()
        .filter(|s| !s.is_empty())
}

pub fn validate_public_origin() -> std::result::Result<(), &'static str> {
    if public_origin().is_some_and(|s| web_origin(&s).is_none()) {
        return Err("GRIMORIA_PUBLIC_ORIGIN must be an HTTP(S) origin with no path or credentials");
    }
    Ok(())
}

pub fn secure_cookies() -> bool {
    !public_origin()
        .and_then(|s| web_origin(&s))
        .is_some_and(|s| s.starts_with("http://"))
}

/// The public origin is explicit behind proxies that rewrite Host. Forwarded headers are untrusted.
pub fn origin_allowed(headers: &HeaderMap) -> bool {
    same_origin(headers, public_origin().as_deref())
}

fn same_origin(headers: &HeaderMap, configured: Option<&str>) -> bool {
    if headers
        .get("sec-fetch-site")
        .is_some_and(|v| v == "cross-site")
    {
        return false;
    }
    let Some(origin) = headers.get(header::ORIGIN) else {
        return true;
    };
    let Some(origin) = origin.to_str().ok().and_then(web_origin) else {
        return false;
    };
    if let Some(expected) = configured {
        return web_origin(expected).as_ref() == Some(&origin);
    }
    let Some(host) = headers.get(header::HOST).and_then(|v| v.to_str().ok()) else {
        return false;
    };
    web_origin(&format!("https://{host}")).as_ref() == Some(&origin)
}

fn write_policy(method: &Method, headers: &HeaderMap) -> Result<()> {
    if matches!(*method, Method::GET | Method::HEAD | Method::OPTIONS) {
        return Ok(());
    }
    if !origin_allowed(headers) {
        return Err(Problem::forbidden());
    }
    // JSON posts cannot be submitted by a cross-origin HTML form. DELETE may be bodyless.
    if matches!(*method, Method::POST | Method::PUT | Method::PATCH) {
        let content_type = headers
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or_default();
        if !content_type
            .split(';')
            .next()
            .is_some_and(|media| media.trim().eq_ignore_ascii_case("application/json"))
        {
            return Err(Problem::new(
                StatusCode::UNSUPPORTED_MEDIA_TYPE,
                "unsupported_media_type",
                "È richiesta una richiesta JSON.",
            ));
        }
    }
    Ok(())
}

async fn boundary(request: Request, next: Next) -> Response {
    let video_upload = request.method() == Method::PUT
        && request
            .extensions()
            .get::<MatchedPath>()
            .is_some_and(|path| path.as_str() == assets::UPLOAD_PATH)
        && request
            .headers()
            .get(header::CONTENT_TYPE)
            .is_some_and(|value| value == "application/octet-stream");
    let policy = if video_upload {
        origin_allowed(request.headers())
            .then_some(())
            .ok_or_else(Problem::forbidden)
    } else {
        write_policy(request.method(), request.headers())
    };
    let mut response = match policy {
        Ok(()) => next.run(request).await,
        Err(problem) => problem.into_response(),
    };
    let status = response.status();
    if status.is_client_error()
        && !response
            .headers()
            .get(header::CONTENT_TYPE)
            .is_some_and(|v| v.as_bytes().starts_with(b"application/json"))
    {
        let allow = response.headers().get(header::ALLOW).cloned();
        let problem = Problem::new(
            status,
            "invalid_request",
            match status {
                StatusCode::PAYLOAD_TOO_LARGE => "Il contenuto supera la dimensione consentita.",
                StatusCode::UNSUPPORTED_MEDIA_TYPE => "Formato della richiesta non supportato.",
                StatusCode::METHOD_NOT_ALLOWED => "Metodo HTTP non consentito.",
                _ => "Verifica i dati della richiesta.",
            },
        );
        response = problem.into_response();
        if let Some(allow) = allow {
            response.headers_mut().insert(header::ALLOW, allow);
        }
    }
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-store"),
    );
    response.headers_mut().insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    response
}

pub fn router(db: PgPool) -> Router {
    let api = auth::routes()
        .merge(campaigns::routes())
        .merge(catalog::routes())
        .merge(builder::routes())
        .merge(people::routes())
        .merge(events::routes())
        .merge(game::routes())
        .merge(combat::routes())
        .merge(narrative::routes())
        .merge(narrative_notices::routes())
        .merge(narrative_rolls::routes())
        .merge(narrative_chat::routes())
        .merge(assets::routes())
        .merge(options::routes())
        .layer(middleware::from_fn(boundary));
    api.merge(live::routes(db.clone())).with_state(db)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mutations_require_json_even_without_browser_origin_metadata() {
        let mut h = HeaderMap::new();
        assert_eq!(
            write_policy(&Method::POST, &h).unwrap_err().status,
            StatusCode::UNSUPPORTED_MEDIA_TYPE
        );
        h.insert(
            header::CONTENT_TYPE,
            "application/x-www-form-urlencoded".parse().unwrap(),
        );
        assert!(write_policy(&Method::POST, &h).is_err());
        h.insert(
            header::CONTENT_TYPE,
            "application/json; charset=utf-8".parse().unwrap(),
        );
        assert!(write_policy(&Method::POST, &h).is_ok());
        assert!(write_policy(&Method::DELETE, &HeaderMap::new()).is_ok());
    }

    #[test]
    fn browser_requests_require_the_canonical_origin() {
        let mut h = HeaderMap::new();
        h.insert(header::HOST, "table.example".parse().unwrap());
        h.insert(header::ORIGIN, "https://table.example".parse().unwrap());
        assert!(same_origin(&h, None));
        h.insert(header::ORIGIN, "http://table.example".parse().unwrap());
        assert!(!same_origin(&h, None));
        assert!(same_origin(&h, Some("http://table.example/")));
        h.insert(header::ORIGIN, "https://unrelated.example".parse().unwrap());
        assert!(!same_origin(&h, None));
        h.remove(header::ORIGIN);
        h.insert("sec-fetch-site", "cross-site".parse().unwrap());
        assert!(!same_origin(&h, None));
    }
}
