//! Optional numeric timing of QA requests. Each request owns its measurements.
use std::{
    cell::RefCell,
    collections::BTreeMap,
    time::{Duration, Instant},
};

use axum::{extract::Request, http::HeaderValue, middleware::Next, response::Response};

tokio::task_local! {
    static MEASUREMENTS: RefCell<Measurements>;
}

#[derive(Default)]
struct Measurements {
    durations: BTreeMap<&'static str, Duration>,
    counts: BTreeMap<&'static str, usize>,
}

pub(super) fn enabled() -> bool {
    std::env::var_os("GRIMORIA_BUILDER_TIMING").is_some_and(|value| value == "1")
}

pub(super) struct Phase {
    name: &'static str,
    started: Option<Instant>,
}

pub(super) fn phase(name: &'static str) -> Phase {
    Phase {
        name,
        started: MEASUREMENTS.try_with(|_| Instant::now()).ok(),
    }
}

impl Drop for Phase {
    fn drop(&mut self) {
        if let Some(started) = self.started {
            let _ = MEASUREMENTS.try_with(|metrics| {
                *metrics.borrow_mut().durations.entry(self.name).or_default() += started.elapsed();
            });
        }
    }
}

pub(super) fn count(name: &'static str, value: usize) {
    let _ = MEASUREMENTS.try_with(|metrics| {
        *metrics.borrow_mut().counts.entry(name).or_default() += value;
    });
}

fn duration(name: &str, time: Duration) -> String {
    format!("{name};dur={:.3}", time.as_secs_f64() * 1000.0)
}

pub(super) async fn timing(request: Request, next: Next) -> Response {
    let started = Instant::now();
    MEASUREMENTS
        .scope(RefCell::default(), async {
            let mut response = next.run(request).await;
            let mut fields = vec![duration("server", started.elapsed())];
            MEASUREMENTS.with(|measurements| {
                let measurements = measurements.borrow();
                fields.extend(
                    measurements
                        .durations
                        .iter()
                        .map(|(name, elapsed)| duration(name, *elapsed)),
                );
                fields.extend(
                    measurements
                        .counts
                        .iter()
                        .map(|(name, value)| format!(r#"{name};desc="{value}""#)),
                );
            });
            if let Ok(value) = HeaderValue::from_str(&fields.join(", ")) {
                response.headers_mut().insert("server-timing", value);
            }
            response
        })
        .await
}

#[cfg(test)]
mod tests {
    use axum::{Router, body::Body, http::StatusCode, middleware, routing::get};
    use tower::ServiceExt;

    use super::*;

    #[tokio::test]
    async fn detailed_timing_covers_a_successful_response() {
        let app = Router::new()
            .route(
                "/",
                get(|| async {
                    let _phase = phase("catalog_sql");
                    count("catalog_rows", 3);
                    "ok"
                }),
            )
            .route_layer(middleware::from_fn(timing));
        let response = app.oneshot(Request::new(Body::empty())).await.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let header = response
            .headers()
            .get("server-timing")
            .expect("QA middleware must measure the completed handler");
        let header = header.to_str().unwrap();
        assert!(header.starts_with("server;dur="));
        assert!(header.contains(", catalog_sql;dur="));
        assert!(header.contains(r#", catalog_rows;desc="3""#));
    }

    #[tokio::test]
    async fn concurrent_requests_keep_their_own_measurements() {
        async fn record(rows: usize) -> &'static str {
            count("catalog_rows", rows);
            tokio::task::yield_now().await;
            "ok"
        }

        let app = Router::new()
            .route("/one", get(|| record(1)))
            .route("/two", get(|| record(2)))
            .route_layer(middleware::from_fn(timing));
        let request = |path| Request::builder().uri(path).body(Body::empty()).unwrap();
        let (one, two) = tokio::join!(
            app.clone().oneshot(request("/one")),
            app.oneshot(request("/two")),
        );
        for (result, expected) in [(one, 1), (two, 2)] {
            let response = result.unwrap();
            let header = response.headers()["server-timing"].to_str().unwrap();
            assert!(header.ends_with(&format!(r#";desc="{expected}""#)));
        }
    }
}
