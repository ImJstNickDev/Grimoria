//! Assemble inherited assets only from attachments of an exact, authorized catalog entry.
use std::collections::{BTreeMap, BTreeSet};

use grimoria_compendium::{ValidationError, archive::MAX_UNPACKED_BYTES};
use sha2::{Digest, Sha256};

use super::*;

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct CatalogOrigin {
    pub(super) release_id: Uuid,
    pub(super) entry_id: String,
}

pub(super) fn origin(draft: &Draft) -> Option<CatalogOrigin> {
    let source = draft.provenance.as_ref()?;
    // Only the server writes provenance. A copy of another unpublished draft
    // retains its immediate draft parent plus the immutable catalog ancestor.
    serde_json::from_value(source.get("catalogOrigin").unwrap_or(source).clone()).ok()
}

struct Blob {
    release: Uuid,
    path: String,
    digest: String,
    size: u64,
}

pub(super) struct Plan {
    campaign: Uuid,
    scope: Option<Uuid>,
    committed_retry: bool,
    files: BTreeMap<String, Blob>,
    size: u64,
    pub(super) errors: Vec<ValidationError>,
}

impl Plan {
    pub(super) fn new(campaign: Uuid, scope: Option<Uuid>, committed_retry: bool) -> Self {
        Self {
            campaign,
            scope,
            committed_retry,
            files: BTreeMap::new(),
            size: 0,
            errors: Vec::new(),
        }
    }

    pub(super) fn manifest(&self) -> Value {
        json!(
            self.files
                .iter()
                .map(|(path, file)| json!({"path":path,"sha256":file.digest}))
                .collect::<Vec<_>>()
        )
    }

    pub(super) async fn load(
        &self,
        tx: &mut Transaction<'_, Postgres>,
    ) -> Result<BTreeMap<String, Vec<u8>>> {
        if self.files.is_empty() {
            return Ok(BTreeMap::new());
        }
        let locations: Vec<_> = self.files.iter().map(|(destination, blob)| json!({
            "destination":destination,"path":blob.path,"release_id":blob.release,"digest":blob.digest
        })).collect();
        let rows: Vec<(String, Vec<u8>)> = sqlx::query_as(
            "SELECT req.destination,a.content FROM jsonb_to_recordset($1)
             AS req(destination text,path text,release_id uuid,digest text)
             JOIN grimoria.catalog_assets a ON a.release_id=req.release_id AND a.path=req.path AND a.sha256=req.digest",
        ).bind(json!(locations)).fetch_all(&mut **tx).await?;
        if rows.len() != self.files.len() {
            return Err(Problem::internal());
        }
        Ok(rows.into_iter().collect())
    }

    fn reject(&mut self, field: &str, message: &str) {
        self.errors
            .push(ValidationError::new(field, "inherited_asset", message));
    }

    fn add(&mut self, blob: Blob, field: &str) -> Option<String> {
        // Include both the original path and the content digest. Separate books
        // routinely use the same filename for different illustrations.
        let name = format!(
            "{:x}",
            Sha256::digest(format!("{}:{}", blob.digest, blob.path))
        );
        let extension = blob
            .path
            .rsplit_once('.')
            .map(|(_, ext)| ext)
            .filter(|ext| ext.len() <= 16 && ext.bytes().all(|b| b.is_ascii_alphanumeric()));
        let path = extension.map_or_else(
            || format!("assets/{name}"),
            |ext| format!("assets/{name}.{ext}"),
        );
        if !self.files.contains_key(&path) {
            if self.size + blob.size > MAX_UNPACKED_BYTES {
                self.reject(
                    field,
                    "Gli allegati superano la dimensione consentita per un manuale.",
                );
                return None;
            }
            self.size += blob.size;
            self.files.insert(path.clone(), blob);
        }
        Some(path)
    }

    pub(super) async fn entry(
        &mut self,
        tx: &mut Transaction<'_, Postgres>,
        draft: &Draft,
        index: usize,
        entry: &mut Value,
    ) -> Result<()> {
        let mut slots: Vec<(String, String)> = Vec::new();
        if let Some(images) = entry["illustrations"].as_array() {
            for (i, image) in images.iter().enumerate() {
                if let Some(path) = image["path"].as_str() {
                    slots.push((format!("/illustrations/{i}/path"), path.to_owned()));
                }
            }
        }
        const TOKEN: &str = "/data/vtt/tokenAsset";
        const THUMBNAIL: &str = "/thumbnail";
        if let Some(path) = entry.pointer(TOKEN).and_then(Value::as_str) {
            slots.push((TOKEN.into(), path.into()));
        }
        if let Some(path) = entry.pointer(THUMBNAIL).and_then(Value::as_str) {
            slots.push((THUMBNAIL.into(), path.into()));
        }
        if slots.is_empty() {
            return Ok(());
        }
        let field = format!("/entries/{index}{}", slots[0].0);
        let Some(origin) = origin(draft) else {
            self.reject(
                &field,
                "L’allegato deve provenire dalla voce originale duplicata.",
            );
            return Ok(());
        };
        let source:Option<(Value,Option<Uuid>)>=sqlx::query_as(
            "SELECT e.entry,r.campaign_id FROM grimoria.catalog_entries e JOIN grimoria.catalog_releases r ON r.id=e.release_id
             WHERE e.release_id=$1 AND e.entry_id=$2 AND (r.campaign_id IS NULL OR r.campaign_id=$3)
             AND NOT e.operational
             AND ($4 OR EXISTS (SELECT FROM grimoria.campaign_catalog_entries v
                 WHERE v.campaign_id=$3 AND v.release_id=e.release_id AND v.entry_id=e.entry_id))",
        ).bind(origin.release_id).bind(&origin.entry_id).bind(self.campaign).bind(self.committed_retry)
            .fetch_optional(&mut **tx).await?;
        let Some((source, source_campaign)) = source else {
            self.reject(
                &field,
                "Attiva la release originale nella campagna per ereditare l’allegato.",
            );
            return Ok(());
        };
        if (source_campaign.is_some() && self.scope != source_campaign)
            || (source["visibility"] == "dm" && entry["visibility"] != "dm")
        {
            self.reject(&field,"Per mantenere l’allegato, conserva la riservatezza e l’ambito della voce originale.");
            return Ok(());
        }
        let allowed: BTreeSet<_> = source["illustrations"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|image| image["path"].as_str())
            .collect();
        let mut approved = BTreeMap::<String, Vec<String>>::new();
        for (slot, path) in slots {
            let attached = if slot == THUMBNAIL && source.get("thumbnailSource").is_some() {
                false
            } else if slot == TOKEN || slot == THUMBNAIL {
                source.pointer(&slot).and_then(Value::as_str) == Some(path.as_str())
            } else {
                allowed.contains(path.as_str())
            };
            if attached {
                approved.entry(path).or_default().push(slot);
            } else {
                self.reject(
                    &format!("/entries/{index}{slot}"),
                    "L’allegato non appartiene a questo campo della voce originale.",
                );
            }
        }
        let metadata: Vec<(String, String, i32)> = sqlx::query_as(
            "SELECT path,sha256,octet_length(content) FROM grimoria.catalog_assets
            WHERE release_id=$1 AND path=ANY($2)",
        )
        .bind(origin.release_id)
        .bind(approved.keys().collect::<Vec<_>>())
        .fetch_all(&mut **tx)
        .await?;
        for (path, digest, size) in metadata {
            let slots = approved.remove(&path).ok_or_else(Problem::internal)?;
            let blob = Blob {
                release: origin.release_id,
                path,
                digest,
                size: size as u64,
            };
            if let Some(generated) = self.add(blob, &format!("/entries/{index}{}", slots[0])) {
                for slot in slots {
                    *entry.pointer_mut(&slot).ok_or_else(Problem::internal)? = json!(generated);
                }
            }
        }
        if !approved.is_empty() {
            return Err(Problem::internal());
        }
        Ok(())
    }
}
