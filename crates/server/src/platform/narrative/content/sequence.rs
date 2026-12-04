use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::{Problem, Result};

#[derive(Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Kind {
    Text,
    Image,
    Video,
    Animation,
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Effect {
    #[default]
    None,
    Fade,
    Reveal,
    Zoom,
}

#[derive(Clone, Copy, Default, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Fit {
    #[default]
    Contain,
    Cover,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(in crate::platform::narrative) enum Ending {
    End,
    Hold,
}
impl Ending {
    pub(in crate::platform::narrative) fn holds(self) -> bool {
        matches!(self, Self::Hold)
    }
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Segment {
    id: Uuid,
    #[serde(rename = "type")]
    kind: Kind,
    duration_ms: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    asset_id: Option<Uuid>,
    #[serde(default)]
    fit: Fit,
    #[serde(default)]
    effect: Effect,
    #[serde(default)]
    muted: bool,
    #[serde(default)]
    start_ms: i64,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(in crate::platform::narrative) struct Sequence {
    segments: Vec<Segment>,
    pub ending: Ending,
}

impl Sequence {
    pub fn project_assets(&mut self, authorized: &BTreeSet<Uuid>) {
        for segment in &mut self.segments {
            segment.asset_id = segment.asset_id.filter(|id| authorized.contains(id));
        }
    }

    pub fn clean(&self) -> Result<BTreeSet<Uuid>> {
        if self.segments.len() > 80 {
            return Err(Problem::bad("Puoi aggiungere fino a 80 segmenti."));
        }
        let mut ids = BTreeSet::new();
        let mut assets = BTreeSet::new();
        for segment in &self.segments {
            if !ids.insert(segment.id)
                || !(100..=3_600_000).contains(&segment.duration_ms)
                || !(0..=3_600_000).contains(&segment.start_ms)
                || segment
                    .text
                    .as_ref()
                    .is_some_and(|s| s.len() > 6000 || s.contains('\0'))
                || (segment.kind != Kind::Video && (segment.muted || segment.start_ms != 0))
                || (segment.kind == Kind::Text && segment.asset_id.is_some())
                || (segment.effect == Effect::Zoom
                    && !matches!(segment.kind, Kind::Image | Kind::Animation))
                || (segment.effect == Effect::Reveal
                    && !matches!(segment.kind, Kind::Text | Kind::Animation))
            {
                return Err(Problem::bad("Le proprietà del segmento non sono valide."));
            }
            assets.extend(segment.asset_id);
        }
        if self.duration_ms() > 7_200_000 {
            return Err(Problem::bad("La sequenza può durare fino a due ore."));
        }
        Ok(assets)
    }

    pub fn duration_ms(&self) -> i64 {
        self.segments
            .iter()
            .map(|segment| segment.duration_ms)
            .sum()
    }

    pub fn validate_assets(
        &self,
        media: &BTreeMap<Uuid, (String, Option<i64>)>,
        publishing: bool,
    ) -> Result<()> {
        if publishing && self.segments.is_empty() {
            return Err(Problem::bad(
                "Aggiungi almeno un segmento prima di pubblicare.",
            ));
        }
        for segment in &self.segments {
            let asset = segment.asset_id.and_then(|id| media.get(&id));
            let has_text = segment
                .text
                .as_ref()
                .is_some_and(|text| !text.trim().is_empty());
            if let Some((media_type, duration)) = asset {
                if segment.kind == Kind::Video {
                    if !matches!(media_type.as_str(), "video/mp4" | "video/webm")
                        || !duration.is_some_and(|ms| segment.start_ms + segment.duration_ms <= ms)
                    {
                        return Err(Problem::bad(
                            "Scegli un video convalidato e un intervallo compreso nella sua durata.",
                        ));
                    }
                } else if !media_type.starts_with("image/") {
                    return Err(Problem::bad("Usa un’immagine per questo segmento."));
                }
            }
            let complete = match segment.kind {
                Kind::Text => has_text,
                Kind::Image | Kind::Video => asset.is_some(),
                Kind::Animation => asset.is_some() || has_text,
            };
            if publishing
                && (!complete
                    || (segment.effect == Effect::Reveal && !has_text)
                    || (segment.effect == Effect::Zoom && asset.is_none()))
            {
                return Err(Problem::bad(
                    "Completa il contenuto e gli effetti dei segmenti prima di pubblicare.",
                ));
            }
        }
        Ok(())
    }
}
