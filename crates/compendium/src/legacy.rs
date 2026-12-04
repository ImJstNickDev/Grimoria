//! Revision correspondence for already qualified, specialized 1.3.0 handlers.
//! The private qualification checks the content of each selected source against both archives.
use crate::builder::EntryRef;
use sha2::{Digest, Sha256};
use std::sync::LazyLock;

static BINDINGS: LazyLock<Vec<(String, i32, i32)>> = LazyLock::new(|| {
    serde_json::from_str(include_str!(
        "../../../contracts/rules/legacy-bindings.v1.json"
    ))
    .expect("validated legacy adapter bindings")
});

pub fn revision(pack: &str, version: &str, entry: &str, revision: i32) -> Option<i32> {
    match version {
        "1.3.0" => Some(revision),
        "1.4.0" => {
            let mut hash = Sha256::new();
            hash.update(pack.as_bytes());
            hash.update(b"/");
            hash.update(entry.as_bytes());
            let key = hex::encode(hash.finalize());
            let index = BINDINGS
                .binary_search_by(|(digest, _, _)| digest.cmp(&key))
                .ok()?;
            let (_, qualified, old) = &BINDINGS[index];
            (*qualified == revision).then_some(*old)
        }
        _ => None,
    }
}

impl EntryRef {
    pub fn legacy_revision(&self) -> Option<i32> {
        revision(
            &self.pack_id,
            &self.pack_version,
            &self.entry_id,
            self.revision,
        )
    }
}
