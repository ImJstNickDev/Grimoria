//! Keep the stored replay inputs intact while applying today's catalog visibility.
use std::collections::BTreeSet;

use grimoria_compendium::builder::EntryRef;
use serde_json::Value;
use sqlx::{Postgres, Transaction, types::Json};
use uuid::Uuid;

use super::storage::{SheetReference, serialize};
use crate::platform::Result;

pub(super) struct Projection {
    inaccessible: BTreeSet<EntryRef>,
    inaccessible_ids: BTreeSet<String>,
}

#[derive(Default)]
pub(in crate::platform) struct OperationalAccess {
    providers: BTreeSet<EntryRef>,
    paths: BTreeSet<(EntryRef, EntryRef, Option<String>)>,
}

pub(in crate::platform) async fn acquired_grants(
    tx: &mut Transaction<'_, Postgres>,
    campaign: Uuid,
    account: Uuid,
    is_dm: bool,
    character: Uuid,
) -> Result<OperationalAccess> {
    let rows: Vec<(Json<EntryRef>, Option<Json<EntryRef>>, Option<String>)> = sqlx::query_as(
        "WITH pins AS MATERIALIZED (
            SELECT e.release_id,e.entry_id,e.operational,
                   jsonb_build_object('packId',e.pack_id,'packVersion',e.version,'entryId',e.entry_id,'revision',e.revision) AS ref
            FROM grimoria.catalog_references p JOIN grimoria.catalog_entry_details e
              ON (p.release_id,p.entry_id,p.revision)=(e.release_id,e.entry_id,e.revision)
            WHERE p.campaign_id=$1 AND p.character_id=$4 AND ($3 OR p.account_id=$2)
         )
         SELECT e.ref,NULL::jsonb,NULL::text FROM pins e WHERE e.operational
         UNION ALL
         SELECT target.ref,source.ref,b.recorded_path
         FROM grimoria.catalog_sheet_grant_bindings($1,$2,$3,$4) b
         JOIN pins source ON (source.release_id,source.entry_id)=(b.source_release_id,b.source_entry_id)
         JOIN pins target ON (target.release_id,target.entry_id)=(b.release_id,b.entry_id)",
    )
    .bind(campaign).bind(account).bind(is_dm).bind(character).fetch_all(&mut **tx).await?;
    let mut access = OperationalAccess::default();
    for (Json(target), source, path) in rows {
        if let Some(Json(source)) = source {
            access.paths.insert((source, target, path));
        } else {
            access.providers.insert(target);
        }
    }
    Ok(access)
}

impl OperationalAccess {
    pub(in crate::platform) fn needs_paths(report: &Value) -> bool {
        ["grants", "alwaysPreparedSpells", "grantedSpells"]
            .into_iter()
            .flat_map(|key| report[key].as_array().into_iter().flatten())
            .any(|grant| {
                grant["grantPath"].is_string()
                    || grant["alsoGrantedBy"].as_array().is_some_and(|origins| {
                        origins.iter().any(|origin| origin["grantPath"].is_string())
                    })
            })
    }

    fn allows(&self, origin: &Value, target: &EntryRef) -> bool {
        let Some(source) = object_reference(&origin["source"]) else {
            return !self.providers.contains(target);
        };
        if !self.providers.contains(&source) && !self.providers.contains(target) {
            return true;
        }
        let path = origin["grantPath"].as_str().map(str::to_owned);
        self.paths.contains(&(source, target.clone(), path))
    }

    pub(in crate::platform) fn redact(&self, report: &mut Value) {
        if self.providers.is_empty() {
            return;
        }
        for field in ["grants", "additions"] {
            let Some(grants) = report.get_mut(field).and_then(Value::as_array_mut) else {
                continue;
            };
            grants.retain_mut(|grant| {
                if !matches!(
                    grant["benefit"]["kind"].as_str(),
                    Some("entry" | "proficiency")
                ) {
                    return true;
                }
                let Some(target) = object_reference(&grant["benefit"]["entry"]) else {
                    return true;
                };
                let primary = self.allows(grant, &target);
                let alternate = grant
                    .get_mut("alsoGrantedBy")
                    .and_then(Value::as_array_mut)
                    .and_then(|origins| {
                        origins.retain(|origin| self.allows(origin, &target));
                        (!primary && !origins.is_empty()).then(|| origins.remove(0))
                    });
                if let Some(origin) = alternate {
                    grant["source"] = origin["source"].clone();
                    grant["level"] = origin["level"].clone();
                    let Some(grant) = grant.as_object_mut() else {
                        return false;
                    };
                    grant.remove("grantPath");
                    if let Some(path) = origin.get("grantPath") {
                        grant.insert("grantPath".to_owned(), path.clone());
                    }
                    return true;
                }
                primary
            });
        }
        for field in ["alwaysPreparedSpells", "grantedSpells"] {
            if let Some(spells) = report.get_mut(field).and_then(Value::as_array_mut) {
                spells.retain(|spell| {
                    object_reference(&spell["entry"])
                        .is_none_or(|target| self.allows(spell, &target))
                });
            }
        }
        if let Some(training) = report
            .pointer_mut("/stats/proficiencies")
            .and_then(Value::as_array_mut)
        {
            for rank in training {
                let Some(target) = object_reference(&rank["entry"])
                    .filter(|target| self.providers.contains(target))
                else {
                    continue;
                };
                for field in ["sources", "expertiseSources"] {
                    if let Some(sources) = rank.get_mut(field).and_then(Value::as_array_mut) {
                        sources.retain(|source| {
                            object_reference(source).is_some_and(|source| {
                                self.paths
                                    .iter()
                                    .any(|(owner, entry, _)| owner == &source && entry == &target)
                            })
                        });
                    }
                }
            }
        }
    }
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

    #[test]
    fn a_revealed_path_keeps_only_its_own_historical_grant_and_spell() {
        let source = json!({"entryId":"class.example.guide","packId":"example.pack","packVersion":"1.0.0","revision":1});
        let target = json!({"entryId":"spell.example.reserved","packId":"example.pack","packVersion":"1.0.0","revision":1});
        let first = "/levels/0/grants/0/entry/target";
        let second = "/levels/1/grants/0/entry/target";
        let access = OperationalAccess {
            providers: BTreeSet::from([object_reference(&target).unwrap()]),
            paths: BTreeSet::from([(
                object_reference(&source).unwrap(),
                object_reference(&target).unwrap(),
                Some(second.to_owned()),
            )]),
        };
        let mut report = json!({"grants":[
            {"source":source,"level":1,"grantPath":first,"benefit":{"kind":"entry","entry":target},
             "alsoGrantedBy":[{"source":source,"level":2,"grantPath":second}]}
        ],"alwaysPreparedSpells":[
            {"source":source,"entry":target,"grantPath":first},
            {"source":source,"entry":target,"grantPath":second}
        ],"additions":[
            {"source":source,"level":1,"benefit":{"kind":"entry","entry":target}}
        ]});
        access.redact(&mut report);
        assert_eq!(report["grants"][0]["grantPath"], second);
        assert_eq!(report["grants"][0]["level"], 2);
        assert_eq!(report["alwaysPreparedSpells"].as_array().unwrap().len(), 1);
        assert_eq!(report["alwaysPreparedSpells"][0]["grantPath"], second);
        assert_eq!(report["additions"], json!([]));
    }

    #[test]
    fn a_pathless_report_keeps_the_independent_unambiguous_origin() {
        let ambiguous = json!({"entryId":"class.example.guide","packId":"example.pack","packVersion":"1.0.0","revision":1});
        let authorized = json!({"entryId":"class.example.other","packId":"example.pack","packVersion":"1.0.0","revision":1});
        let target = json!({"entryId":"spell.example.reserved","packId":"example.pack","packVersion":"1.0.0","revision":1});
        let language = json!({"entryId":"language.example.reserved","packId":"example.pack","packVersion":"1.0.0","revision":1});
        let access = OperationalAccess {
            providers: [&target, &language]
                .into_iter()
                .map(|reference| object_reference(reference).unwrap())
                .collect(),
            paths: [&target, &language]
                .into_iter()
                .map(|reference| {
                    (
                        object_reference(&authorized).unwrap(),
                        object_reference(reference).unwrap(),
                        None,
                    )
                })
                .collect(),
        };
        let mut report = json!({"grants":[
            {"source":ambiguous,"level":1,"benefit":{"kind":"entry","entry":target},
             "alsoGrantedBy":[{"source":authorized,"level":2}]}
        ],"stats":{"proficiencies":[{"entry":language,"sources":[ambiguous,authorized]}]},"alwaysPreparedSpells":[
            {"source":ambiguous,"entry":target,"class":ambiguous},
            {"source":authorized,"entry":target,"class":authorized}
        ]});
        assert!(!OperationalAccess::needs_paths(&report));
        access.redact(&mut report);
        assert_eq!(report["grants"][0]["source"], authorized);
        assert_eq!(report["grants"][0]["level"], 2);
        assert_eq!(report["grants"][0]["alsoGrantedBy"], json!([]));
        assert_eq!(report["alwaysPreparedSpells"].as_array().unwrap().len(), 1);
        assert_eq!(report["alwaysPreparedSpells"][0]["class"], authorized);
        assert_eq!(
            report["stats"]["proficiencies"][0]["sources"],
            json!([authorized])
        );
    }
}
