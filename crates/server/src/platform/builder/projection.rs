//! Keep the stored replay inputs intact while applying today's catalog visibility.
use std::collections::BTreeSet;

use grimoria_compendium::builder::EntryRef;
use serde_json::Value;
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use super::storage::{SheetReference, serialize};
use crate::platform::Result;

pub(super) struct Projection {
    inaccessible: BTreeSet<EntryRef>,
    inaccessible_ids: BTreeSet<String>,
}

pub(super) async fn visible<'a>(
    tx: &mut Transaction<'_, Postgres>,
    campaign: Uuid,
    account: Uuid,
    is_dm: bool,
    character: Option<Uuid>,
    documents: impl IntoIterator<Item = &'a Value>,
    visible_pins: &[SheetReference],
) -> Result<Projection> {
    let mut requested = BTreeSet::new();
    for value in documents {
        collect(value, &mut requested);
    }
    let mut allowed: BTreeSet<_> = visible_pins
        .iter()
        .map(|pin| EntryRef {
            pack_id: pin.pack_id.clone(),
            pack_version: pin.pack_version.clone(),
            entry_id: pin.entry_id.clone(),
            revision: pin.revision,
        })
        .collect();
    let lookup: Vec<_> = requested.difference(&allowed).cloned().collect();
    if !lookup.is_empty() {
        let rows: Vec<(String, String, String, i32)> =
            sqlx::query_as(include_str!("projection.sql"))
                .bind(campaign)
                .bind(account)
                .bind(is_dm)
                .bind(character)
                .bind(serialize(lookup)?)
                .fetch_all(&mut **tx)
                .await?;
        allowed.extend(
            rows.into_iter()
                .map(|(pack_id, pack_version, entry_id, revision)| EntryRef {
                    pack_id,
                    pack_version,
                    entry_id,
                    revision,
                }),
        );
    }
    let inaccessible: BTreeSet<_> = requested.difference(&allowed).cloned().collect();
    let allowed_ids: BTreeSet<_> = allowed
        .iter()
        .map(|reference| reference.entry_id.as_str())
        .collect();
    let inaccessible_ids = inaccessible
        .iter()
        .filter(|reference| !allowed_ids.contains(reference.entry_id.as_str()))
        .map(|reference| reference.entry_id.clone())
        .collect();
    Ok(Projection {
        inaccessible,
        inaccessible_ids,
    })
}

fn object_reference(value: &Value) -> Option<EntryRef> {
    let object = value.as_object()?;
    Some(EntryRef {
        pack_id: object.get("packId")?.as_str()?.to_owned(),
        pack_version: object.get("packVersion")?.as_str()?.to_owned(),
        entry_id: object.get("entryId")?.as_str()?.to_owned(),
        revision: i32::try_from(object.get("revision")?.as_i64()?).ok()?,
    })
}

fn key_references(value: &str) -> impl Iterator<Item = EntryRef> + '_ {
    // A group path can contain the exact keys of several nested definitions.
    value.split('/').filter_map(|segment| {
        let mut parts = segment.split('@');
        let entry_id = parts.next()?;
        let pack_id = parts.next()?;
        let pack_version = parts.next()?;
        let revision = parts.next()?.parse().ok()?;
        if parts.next().is_some() {
            return None;
        }
        Some(EntryRef {
            entry_id: entry_id.into(),
            pack_id: pack_id.into(),
            pack_version: pack_version.into(),
            revision,
        })
    })
}

fn collect(value: &Value, out: &mut BTreeSet<EntryRef>) {
    match value {
        Value::Array(values) => values.iter().for_each(|child| collect(child, out)),
        Value::Object(object) => {
            if let Some(reference) = object_reference(value) {
                out.insert(reference);
            }
            for (key, child) in object {
                out.extend(key_references(key));
                collect(child, out);
            }
        }
        Value::String(key) => out.extend(key_references(key)),
        _ => {}
    }
}

impl Projection {
    pub(super) fn restricts_entries(&self) -> bool {
        !self.inaccessible.is_empty()
    }

    pub(super) fn restricts_any<'a>(&self, documents: impl IntoIterator<Item = &'a Value>) -> bool {
        if !self.restricts_entries() {
            return false;
        }
        let mut references = BTreeSet::new();
        for document in documents {
            collect(document, &mut references);
        }
        !self.inaccessible.is_disjoint(&references)
    }

    fn hidden_text(&self, value: &str) -> bool {
        self.inaccessible_ids.contains(value)
            || key_references(value).any(|reference| self.inaccessible.contains(&reference))
    }

    fn denied(&self, value: &Value) -> bool {
        object_reference(value).is_some_and(|reference| self.inaccessible.contains(&reference))
            || value.as_str().is_some_and(|value| self.hidden_text(value))
    }

    pub(super) fn redact_runtime_statistics(
        &self,
        statistics: &mut grimoria_compendium::builder::RuntimeStatistics,
    ) {
        statistics
            .defenses
            .retain(|entry| !self.inaccessible.contains(&entry.source));
        for value in statistics.values.values_mut() {
            value.contributions.retain(|entry| {
                entry
                    .source
                    .as_ref()
                    .is_none_or(|source| !self.inaccessible.contains(source))
            });
        }
    }

    pub(super) fn redact_report(&self, report: &mut Value) {
        if self.restricts_entries()
            && let Some(grants) = report.get_mut("grants").and_then(Value::as_array_mut)
        {
            for grant in grants {
                if self.denied(&grant["source"])
                    && let Some(origins) =
                        grant.get_mut("alsoGrantedBy").and_then(Value::as_array_mut)
                    && let Some(index) = origins
                        .iter()
                        .position(|origin| !self.denied(&origin["source"]))
                {
                    let origin = origins.remove(index);
                    grant["source"] = origin["source"].clone();
                    grant["level"] = origin["level"].clone();
                }
            }
        }
        if let Some(shop) = report.get("shop")
            && self.restricts_any([shop])
            && let Some(report) = report.as_object_mut()
        {
            report.remove("shop");
        }
        let blocked_maxima: BTreeSet<_> = report["stats"]["resources"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|resource| self.denied(&resource["entry"]))
            .filter_map(|resource| resource["key"].as_str().map(|key| format!("{key}.maximum")))
            .collect();
        if let Some(values) = report
            .pointer_mut("/stats/values")
            .and_then(Value::as_object_mut)
        {
            values.retain(|key, _| !blocked_maxima.contains(key));
        }
        self.redact(report);
    }

    pub(super) fn redact(&self, value: &mut Value) {
        if self.restricts_entries() && !self.project(value, true) {
            *value = Value::Null;
        }
    }

    fn project(&self, value: &mut Value, root: bool) -> bool {
        if self.denied(value) {
            return false;
        }
        match value {
            Value::Object(object) => {
                // A related label, description or annotation belongs to the same
                // record as its now-inaccessible attachment or provenance.
                if !root && object.values().any(|child| self.denied(child)) {
                    return false;
                }
                object.retain(|key, child| !self.hidden_text(key) && self.project(child, false));
            }
            Value::Array(values) => values.retain_mut(|child| self.project(child, false)),
            _ => {}
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn revoking_a_resource_removes_its_key_from_the_derived_values() {
        let entry = json!({"entryId":"resource.example.sealed","packId":"example.resource","packVersion":"1.0.0","revision":1});
        let reference = object_reference(&entry).unwrap();
        let projection = Projection {
            inaccessible: BTreeSet::from([reference.clone()]),
            inaccessible_ids: BTreeSet::from([reference.entry_id.clone()]),
        };
        let mut report = json!({"stats": {
            "resources":[{"entry":entry,"key":"resource.example.sealed","maximum":3}],
            "values":{"resource.example.sealed.maximum":{"value":3},"hp.maximum":{"value":10}}
        }});
        projection.redact_report(&mut report);
        assert_eq!(report["stats"]["resources"], json!([]));
        assert_eq!(
            report["stats"]["values"],
            json!({"hp.maximum":{"value":10}})
        );
    }

    #[test]
    fn a_revoked_primary_grant_keeps_its_available_alternate() {
        let hidden = json!({"entryId":"feature.example.custodian","packId":"example.feature","packVersion":"1.0.0","revision":1});
        let other = json!({"entryId":"feature.example.alternative","packId":"example.feature","packVersion":"1.0.0","revision":1});
        let reference = object_reference(&hidden).unwrap();
        let projection = Projection {
            inaccessible: BTreeSet::from([reference.clone()]),
            inaccessible_ids: BTreeSet::from([reference.entry_id]),
        };
        let mut report = json!({"grants":[{"source":hidden,"level":1,"benefit":{"kind":"rule","description":"Shared benefit"},
            "alsoGrantedBy":[{"source":other,"level":2}]}]});
        projection.redact_report(&mut report);
        let grants = report["grants"].as_array().unwrap();
        assert_eq!(grants.len(), 1);
        assert_eq!(grants[0]["source"], other);
        assert_eq!(grants[0]["level"], 2);
        assert_eq!(grants[0]["benefit"]["description"], "Shared benefit");
        assert!(!report.to_string().contains("feature.example.custodian"));
    }
}
