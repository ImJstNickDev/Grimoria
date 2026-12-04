//! Optional qualification timestamps. Log only opaque command IDs and replay cursors.
use std::{
    sync::OnceLock,
    time::{SystemTime, UNIX_EPOCH},
};

use uuid::Uuid;

pub(super) fn now() -> Option<u128> {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    if *ENABLED.get_or_init(|| std::env::var("GRIMORIA_RUNTIME_TIMING").as_deref() == Ok("1")) {
        return SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .ok()
            .map(|elapsed| elapsed.as_micros());
    }
    None
}

pub(super) fn command(phase: &str, command: Uuid, revision: Option<i32>) {
    if let Some(at_us) = now() {
        let revision = revision.map_or_else(|| "-".to_owned(), |value| value.to_string());
        eprintln!("runtime_timing {phase} {at_us} {command} {revision}");
    }
}

pub(super) fn cursor(phase: &str, cursor: Uuid, at_us: Option<u128>) {
    if let Some(at_us) = at_us {
        eprintln!("runtime_timing {phase} {at_us} {cursor} -");
    }
}
