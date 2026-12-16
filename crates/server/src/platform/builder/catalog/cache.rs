use std::{
    collections::{BTreeMap, VecDeque},
    mem::size_of,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use grimoria_compendium::{Relation, builder::EntryRef};
use serde_json::Value;
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use super::{ResolvedCatalog, ResolvedEntry, Selection, resolve};
use crate::platform::{Result, builder::performance};

const MAX_SCOPES: usize = 8;
const MAX_ENTRIES: usize = 32_768;
const MAX_RETAINED_WEIGHT: usize = 128 * 1024 * 1024;
const IDLE_TIMEOUT: Duration = Duration::from_secs(120);

#[derive(Default)]
pub(in crate::platform::builder) struct PreviewCache {
    entries: Mutex<VecDeque<CachedCatalog>>,
}

#[derive(PartialEq, Eq)]
struct Projection {
    campaign: Uuid,
    fingerprint: Vec<u8>,
}

struct CachedCatalog {
    projection: Projection,
    catalog: Arc<ResolvedCatalog>,
    entries: usize,
    bytes: usize,
    last_used: Instant,
}

impl PreviewCache {
    pub(in crate::platform::builder) async fn resolve(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        campaign: Uuid,
        account: Uuid,
    ) -> Result<Arc<ResolvedCatalog>> {
        let phase = performance::phase("catalog_scope");
        let fingerprint = sqlx::query_scalar(
            "SELECT grimoria.builder_catalog_fingerprint($1,$2)
             FROM grimoria.memberships
             WHERE campaign_id=$1 AND account_id=$2 AND revoked_at IS NULL",
        )
        .bind(campaign)
        .bind(account)
        .fetch_one(&mut **tx)
        .await?;
        // Each request checks its own membership, revelation epoch, and
        // language. Only equal authorized projections in one campaign can
        // share immutable entries; the request still evaluates its own draft.
        let projection = Projection {
            campaign,
            fingerprint,
        };
        let cached = self.get(&projection);
        drop(phase);

        if let Some(catalog) = cached {
            performance::count("catalog_cache_hits", 1);
            performance::count("catalog_rows", catalog.active.len());
            return Ok(catalog);
        }
        performance::count("catalog_cache_misses", 1);
        let catalog =
            Arc::new(resolve(tx, campaign, account, false, Selection::Guided(None), true).await?);
        // A concurrent lock, revelation, or locale change can occur between the
        // two statements. Cache only rows from the snapshot that produced the key.
        if catalog.fingerprint.as_ref() == Some(&projection.fingerprint)
            && let Some((entries, bytes)) = catalog_size(&catalog)
        {
            performance::count("catalog_retained_weight", bytes);
            self.insert(projection, Arc::clone(&catalog), entries, bytes);
        }
        Ok(catalog)
    }

    fn get(&self, projection: &Projection) -> Option<Arc<ResolvedCatalog>> {
        // Preserve the last Arc of evicted catalogs until the lock is released.
        let mut retired = Vec::new();
        let mut entries = self
            .entries
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        let now = Instant::now();
        entries.retain(|entry| {
            let keep = now.duration_since(entry.last_used) < IDLE_TIMEOUT;
            if !keep {
                retired.push(Arc::clone(&entry.catalog));
            }
            keep
        });
        let index = entries
            .iter()
            .position(|entry| entry.projection == *projection)?;
        let mut entry = entries.remove(index)?;
        let catalog = Arc::clone(&entry.catalog);
        entry.last_used = now;
        entries.push_back(entry);
        Some(catalog)
    }

    fn insert(
        &self,
        projection: Projection,
        catalog: Arc<ResolvedCatalog>,
        count: usize,
        bytes: usize,
    ) {
        let mut retired = Vec::new();
        let mut entries = self
            .entries
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        if entries.iter().any(|entry| entry.projection == projection) {
            return;
        }
        entries.push_back(CachedCatalog {
            projection,
            catalog,
            entries: count,
            bytes,
            last_used: Instant::now(),
        });
        while entries.len() > MAX_SCOPES
            || entries.iter().map(|entry| entry.entries).sum::<usize>() > MAX_ENTRIES
            || entries.iter().map(|entry| entry.bytes).sum::<usize>() > MAX_RETAINED_WEIGHT
        {
            retired.extend(entries.pop_front());
        }
    }
}

fn catalog_size(catalog: &ResolvedCatalog) -> Option<(usize, usize)> {
    let count = catalog.active.len() + catalog.pinned.len();
    if count > MAX_ENTRIES {
        return None;
    }
    let mut bytes = size_of::<ResolvedCatalog>() + map_weight::<EntryRef, ResolvedEntry>(count);
    for (reference, entry) in catalog.active.iter().chain(&catalog.pinned) {
        let metadata = &entry.metadata;
        let engine = &entry.engine;
        bytes += reference_weight(reference)
            + reference_weight(&engine.reference)
            + reference_weight(&metadata.reference)
            + [
                &metadata.kind,
                &metadata.name,
                &metadata.source,
                &metadata.source_name,
                &metadata.edition,
                &metadata.family,
                &engine.kind,
                &engine.name,
                &engine.edition,
            ]
            .into_iter()
            .map(String::capacity)
            .sum::<usize>()
            + json_weight(&engine.data)
            + engine.relations.capacity() * size_of::<Relation>()
            + engine
                .relations
                .iter()
                .map(|relation| relation.kind.capacity() + relation.target.capacity())
                .sum::<usize>()
            + map_weight::<String, String>(engine.dependencies.len())
            + engine
                .dependencies
                .iter()
                .map(|(key, value)| key.capacity() + value.capacity())
                .sum::<usize>()
            + map_weight::<String, EntryRef>(engine.operational.grants.len())
            + engine
                .operational
                .grants
                .iter()
                .map(|(key, reference)| key.capacity() + reference_weight(reference))
                .sum::<usize>()
            + map_weight::<String, BTreeMap<String, EntryRef>>(
                engine.operational.qualified_grants.len(),
            )
            + engine
                .operational
                .qualified_grants
                .iter()
                .map(|(path, targets)| {
                    path.capacity()
                        + map_weight::<String, EntryRef>(targets.len())
                        + targets
                            .iter()
                            .map(|(key, reference)| key.capacity() + reference_weight(reference))
                            .sum::<usize>()
                })
                .sum::<usize>();
        if bytes > MAX_RETAINED_WEIGHT {
            return None;
        }
    }
    Some((count, bytes))
}

fn reference_weight(reference: &EntryRef) -> usize {
    reference.pack_id.capacity() + reference.pack_version.capacity() + reference.entry_id.capacity()
}

fn json_weight(value: &Value) -> usize {
    match value {
        Value::String(value) => value.capacity(),
        Value::Array(values) => {
            values.capacity() * size_of::<Value>() + values.iter().map(json_weight).sum::<usize>()
        }
        Value::Object(values) => {
            map_weight::<String, Value>(values.len())
                + values
                    .iter()
                    .map(|(key, value)| key.capacity() + json_weight(value))
                    .sum::<usize>()
        }
        _ => 0,
    }
}

// Allow for sparse nodes, their child pointers, and an underfilled root.
// This is a conservative weight for retained decoded allocations, not RSS.
fn map_weight<K, V>(len: usize) -> usize {
    if len == 0 {
        return 0;
    }
    let nodes = if len <= 11 { 1 } else { 1 + (len - 1) / 5 };
    nodes * 11 * (size_of::<K>() + size_of::<V>() + 2 * size_of::<usize>())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn projection(id: u128) -> Projection {
        Projection {
            campaign: Uuid::from_u128(id),
            fingerprint: vec![0; 32],
        }
    }

    #[test]
    fn using_an_old_snapshot_does_not_extend_its_expiration() {
        let cache = PreviewCache::default();
        cache.insert(projection(1), Arc::new(ResolvedCatalog::default()), 1, 1);
        cache.entries.lock().unwrap()[0].last_used -= IDLE_TIMEOUT;
        assert!(cache.get(&projection(1)).is_none());
        assert!(cache.entries.lock().unwrap().is_empty());
    }

    #[test]
    fn memory_budget_evicts_the_oldest_catalog() {
        let cache = PreviewCache::default();
        let catalog = Arc::new(ResolvedCatalog::default());
        cache.insert(projection(1), Arc::clone(&catalog), 1, 1);
        cache.insert(projection(2), Arc::clone(&catalog), 1, 1);
        cache.insert(projection(3), catalog, 1, MAX_RETAINED_WEIGHT - 1);
        assert!(cache.get(&projection(1)).is_none());
        assert!(cache.get(&projection(2)).is_some());
        assert!(cache.get(&projection(3)).is_some());
    }
}
