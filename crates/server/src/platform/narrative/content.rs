mod editor_layout;
mod sequence;

use std::collections::{BTreeMap, BTreeSet};

pub(super) use editor_layout::EditorLayout;
pub(super) use sequence::Sequence;

use serde::{Deserialize, Serialize};
use sqlx::FromRow;
use uuid::Uuid;

use super::{Actor, Problem, Result, Tx};
use crate::platform::options;

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Kind {
    Text,
    Markdown,
    Image,
    Gallery,
    Document,
    Sequence,
    Experience,
}

impl Kind {
    pub(super) fn as_str(self) -> &'static str {
        match self {
            Self::Experience => "experience",
            Self::Text => "text",
            Self::Markdown => "markdown",
            Self::Image => "image",
            Self::Gallery => "gallery",
            Self::Document => "document",
            Self::Sequence => "sequence",
        }
    }
}

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub(super) enum Reference {
    Compendium {
        entry_id: String,
        release_id: Uuid,
        revision: i32,
    },
    Publication {
        publication_id: Uuid,
    },
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Content {
    pub title: String,
    pub kind: Kind,
    #[serde(default)]
    pub markdown: String,
    #[serde(default)]
    pub asset_ids: Vec<Uuid>,
    #[serde(default)]
    pub references: Vec<Reference>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sequence: Option<Sequence>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub experience: Option<serde_json::Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub editor_layout: Option<EditorLayout>,
}

#[derive(FromRow, Serialize)]
#[serde(rename_all = "camelCase")]
struct Asset {
    id: Uuid,
    name: String,
    media_type: String,
    size_bytes: i32,
    #[serde(skip_serializing_if = "Option::is_none")]
    duration_ms: Option<i64>,
}

#[derive(Serialize)]
struct Link {
    #[serde(flatten)]
    reference: Reference,
    title: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct ContentView {
    title: String,
    kind: Kind,
    markdown: String,
    assets: Vec<Asset>,
    references: Vec<Link>,
    #[serde(skip_serializing_if = "Option::is_none")]
    sequence: Option<Sequence>,
    #[serde(skip_serializing_if = "Option::is_none")]
    experience: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    editor_layout: Option<EditorLayout>,
}

impl Content {
    pub(super) fn clean(&mut self) -> Result<()> {
        self.title = self.title.trim().to_owned();
        if self.title.is_empty() || self.title.chars().count() > 160 || self.title.contains('\0') {
            return Err(Problem::bad(
                "Il titolo deve contenere da 1 a 160 caratteri validi.",
            ));
        }
        if self.markdown.contains('\0') || self.markdown.len() > 48_000 {
            return Err(Problem::bad("Il testo supera la dimensione consentita."));
        }
        if self.kind == Kind::Experience {
            let graph = self
                .experience
                .as_ref()
                .filter(|v| v.is_object())
                .ok_or_else(|| Problem::bad("Manca la composizione dell’esperienza."))?;
            if serde_json::to_vec(graph)
                .map_err(|_| Problem::bad("Esperienza non valida."))?
                .len()
                > 262_144
            {
                return Err(Problem::bad("La bozza supera 256 KiB."));
            }
            if !self.asset_ids.is_empty()
                || !self.references.is_empty()
                || !self.markdown.is_empty()
            {
                return Err(Problem::bad(
                    "Inserisci testo e riferimenti nei blocchi dell’esperienza.",
                ));
            }
        } else if self.experience.is_some() {
            return Err(Problem::bad(
                "Il grafo richiede una definizione di tipo esperienza.",
            ));
        }
        if let Some(layout) = &self.editor_layout {
            if self.kind != Kind::Experience {
                return Err(Problem::bad(
                    "La disposizione richiede una definizione di tipo esperienza.",
                ));
            }
            layout.validate()?;
        }
        match (&self.sequence, self.kind) {
            (Some(sequence), Kind::Sequence) => {
                self.asset_ids = sequence.clean()?.into_iter().collect();
            }
            (None, Kind::Sequence) | (Some(_), _) => {
                return Err(Problem::bad("Indica i segmenti soltanto per una sequenza."));
            }
            _ => {}
        }
        if self.asset_ids.len() > if self.sequence.is_some() { 80 } else { 12 }
            || self.references.len() > 12
        {
            return Err(Problem::bad(
                "Puoi aggiungere fino a 12 allegati e 12 riferimenti.",
            ));
        }
        if self.asset_ids.iter().collect::<BTreeSet<_>>().len() != self.asset_ids.len()
            || self.references.iter().collect::<BTreeSet<_>>().len() != self.references.len()
        {
            return Err(Problem::bad(
                "Allegati e riferimenti devono essere distinti.",
            ));
        }
        Ok(())
    }

    pub(super) async fn validate_references(
        &self,
        tx: &mut Tx<'_>,
        campaign: Uuid,
        actor: &Actor,
    ) -> Result<()> {
        for reference in &self.references {
            if reference_title(tx, campaign, actor, reference)
                .await?
                .is_none()
            {
                return Err(Problem::missing());
            }
        }
        Ok(())
    }

    pub(super) async fn validate_assets(
        &self,
        tx: &mut Tx<'_>,
        campaign: Uuid,
        publishing: bool,
    ) -> Result<()> {
        if self.asset_ids.is_empty() {
            if publishing && matches!(self.kind, Kind::Image | Kind::Gallery) {
                return Err(Problem::bad("Allega un’immagine prima di pubblicare."));
            }
            if let Some(sequence) = &self.sequence {
                sequence.validate_assets(&BTreeMap::new(), publishing)?;
            }
            return Ok(());
        }
        options::require_module_tx(tx, campaign, "campaign-assets").await?;
        let media_rows: Vec<(Uuid,String,Option<i64>)> = sqlx::query_as(
            "SELECT a.id,a.media_type,a.duration_ms FROM grimoria.assets a
             WHERE a.campaign_id = $1 AND a.id = ANY($2) AND a.audience = 'private'
               AND NOT EXISTS (SELECT FROM grimoria.narrative_chat_uploads u WHERE u.asset_id = a.id)
             ORDER BY a.id FOR SHARE OF a",
        )
        .bind(campaign)
        .bind(&self.asset_ids)
        .fetch_all(&mut **tx)
        .await?;
        if media_rows.len() != self.asset_ids.len() {
            return Err(Problem::bad("Usa allegati privati di questa campagna."));
        }
        if matches!(self.kind, Kind::Image | Kind::Gallery)
            && !media_rows
                .iter()
                .any(|(_, media, _)| media.starts_with("image/"))
        {
            return Err(Problem::bad("Seleziona almeno un PNG, JPEG o WebP."));
        }
        if let Some(sequence) = &self.sequence {
            let media = media_rows
                .into_iter()
                .map(|(id, kind, duration)| (id, (kind, duration)))
                .collect();
            sequence.validate_assets(&media, publishing)?;
        }
        Ok(())
    }

    pub(super) async fn project(
        self,
        tx: &mut Tx<'_>,
        campaign: Uuid,
        actor: &Actor,
        details: bool,
    ) -> Result<ContentView> {
        let assets = if !self.asset_ids.is_empty()
            && options::module_available_tx(tx, campaign, "campaign-assets").await?
        {
            sqlx::query_as(
                "SELECT id, name, media_type, size_bytes, duration_ms FROM grimoria.assets a
                 WHERE a.campaign_id = $1 AND a.id = ANY($2) AND a.audience = 'private'
                   AND ($3 OR EXISTS (
                       SELECT FROM grimoria.narrative_asset_grants grant_row
                       WHERE (grant_row.campaign_id, grant_row.account_id, grant_row.asset_id)
                           = (a.campaign_id, $4, a.id)
                   ))
                 ORDER BY (NOT $6 AND media_type LIKE 'image/%') DESC,array_position($2,id)
                 LIMIT $5",
            )
            .bind(campaign)
            .bind(&self.asset_ids)
            .bind(actor.is_dm)
            .bind(actor.account_id)
            .bind(if details {
                self.asset_ids.len() as i64
            } else {
                1
            })
            .bind(details)
            .fetch_all(&mut **tx)
            .await?
        } else {
            Vec::new()
        };
        let mut references = Vec::new();
        if details {
            for reference in self.references {
                if let Some(title) = reference_title(tx, campaign, actor, &reference).await? {
                    references.push(Link { reference, title });
                }
            }
        }
        let mut sequence = self.sequence.filter(|_| details);
        if let Some(sequence) = sequence.as_mut() {
            sequence.project_assets(&assets.iter().map(|asset: &Asset| asset.id).collect());
        }
        Ok(ContentView {
            title: self.title,
            kind: self.kind,
            markdown: if details {
                self.markdown
            } else {
                String::new()
            },
            assets,
            references,
            sequence,
            experience: self.experience.filter(|_| actor.is_dm && details),
            editor_layout: self.editor_layout.filter(|_| actor.is_dm && details),
        })
    }
}

async fn reference_title(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &Actor,
    reference: &Reference,
) -> Result<Option<String>> {
    match reference {
        Reference::Compendium {
            entry_id,
            release_id,
            revision,
        } => compendium_title(tx, campaign, actor, entry_id, *release_id, *revision).await,
        Reference::Publication { publication_id } => {
            publication_title(tx, campaign, actor, *publication_id).await
        }
    }
}

pub(in crate::platform) async fn compendium_title(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &Actor,
    entry_id: &str,
    release_id: Uuid,
    revision: i32,
) -> Result<Option<String>> {
    if entry_id.trim().is_empty()
        || entry_id.len() > 250
        || entry_id.contains('\0')
        || revision <= 0
        || !options::module_available_tx(tx, campaign, "compendium").await?
    {
        return Ok(None);
    }
    Ok(sqlx::query_scalar(concat!(
        include_str!("../catalog/browse/authorized_revision.sql"),
        "SELECT localized.summary->>'name'
         FROM chosen c CROSS JOIN LATERAL grimoria.catalog_localized_entry(
             c.release_id, c.entry_id, coalesce(
                 (SELECT language FROM grimoria.catalog_language_preferences WHERE account_id = $2),
                 'it'
             )
         ) localized
         WHERE $7::text IS NULL"
    ))
    .bind(campaign)
    .bind(actor.account_id)
    .bind(actor.is_dm)
    .bind(entry_id)
    .bind(release_id)
    .bind(revision)
    .bind(None::<String>)
    .bind(None::<String>)
    .bind(None::<String>)
    .fetch_optional(&mut **tx)
    .await?)
}

pub(in crate::platform) async fn publication_title(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &Actor,
    publication: Uuid,
) -> Result<Option<String>> {
    Ok(sqlx::query_scalar(
        "SELECT r.content ->> 'title'
         FROM grimoria.narrative_publications p JOIN grimoria.narrative_revisions r
            ON (r.campaign_id, r.id) = (p.campaign_id, p.revision_id)
         WHERE p.campaign_id = $1 AND p.id = $2 AND ($3 OR EXISTS (
             SELECT FROM grimoria.narrative_visible_targets t
             WHERE (t.campaign_id, t.publication_id, t.account_id) = (p.campaign_id, p.id, $4)
         ))",
    )
    .bind(campaign)
    .bind(publication)
    .bind(actor.is_dm)
    .bind(actor.account_id)
    .fetch_optional(&mut **tx)
    .await?)
}
