//! Publish the reusable definition of one existing possession using the normal pack store.
use grimoria_compendium::{builder::EntryRef, parse_pack};
use serde::Serialize;
use serde_json::{Value, json};
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use super::store;
use crate::platform::{Problem, Result, events};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::platform) struct Publication {
    reference: Reference,
    created: bool,
}

impl Publication {
    pub(in crate::platform) fn existing(entry: EntryRef, release_id: Uuid) -> Self {
        Self {
            reference: Reference { entry, release_id },
            created: false,
        }
    }

    pub(in crate::platform) fn release_id(&self) -> Uuid {
        self.reference.release_id
    }

    pub(in crate::platform) fn entry_reference(&self) -> &EntryRef {
        &self.reference.entry
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Reference {
    #[serde(flatten)]
    entry: EntryRef,
    release_id: Uuid,
}

pub(in crate::platform) async fn publish_definition(
    tx: &mut Transaction<'_, Postgres>,
    campaign: Uuid,
    actor: Uuid,
    character: Uuid,
    item: Uuid,
    name: &str,
    description: &str,
) -> Result<Publication> {
    publish_possession(
        tx,
        campaign,
        actor,
        character,
        item,
        PossessionDefinition {
            name,
            description,
            kind: "item",
            data: json!({}),
        },
    )
    .await
}

pub(in crate::platform) struct PossessionDefinition<'a> {
    pub name: &'a str,
    pub description: &'a str,
    pub kind: &'a str,
    pub data: Value,
}

pub(in crate::platform) async fn publish_possession(
    tx: &mut Transaction<'_, Postgres>,
    campaign: Uuid,
    actor: Uuid,
    character: Uuid,
    item: Uuid,
    definition: PossessionDefinition<'_>,
) -> Result<Publication> {
    let PossessionDefinition {
        name,
        description,
        kind,
        data,
    } = definition;
    const SOURCE: &str = "transcribed-items";
    const VERSION: &str = "1.0.0";
    // The identity is scoped to the possession. Retries enter the same store
    // transaction as other publications and compare the canonical digest.
    let slug = format!("item-{}-{}", character.simple(), item.simple());
    let pack_id = format!("table.{SOURCE}.{slug}");
    let entry_id = format!("{kind}.{SOURCE}.{slug}");
    let text = json!({"name": name, "description": description});
    let pack = parse_pack(&json!({
        "manifest": {
            "id": pack_id, "version": VERSION, "name": name, "schemaVersion": 1,
            "sources": [{"id": SOURCE, "name": "Oggetti trascritti", "edition": "system", "family": SOURCE}],
            "languages": ["en", "it"], "dependencies": []
        },
        "entries": [{
            "id": entry_id, "kind": kind, "source": SOURCE, "revision": 1, "visibility": "dm",
            "translations": {"en": text, "it": text}, "data": data, "relations": []
        }]
    })).map_err(|errors| {
        let first = &errors[0];
        Problem::bad(&format!("{} · {}", first.path, first.message))
    })?;
    let (release_id, created) =
        store::install(tx, pack, store::Assets::new(), Some(campaign)).await?;
    if created {
        events::audit(tx, actor, Some(campaign), "catalog.published", release_id).await?;
    }
    Ok(Publication {
        reference: Reference {
            entry: EntryRef {
                pack_id,
                pack_version: VERSION.into(),
                entry_id,
                revision: 1,
            },
            release_id,
        },
        created,
    })
}
