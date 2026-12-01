use std::collections::{BTreeMap, BTreeSet};

use axum::{
    Json, Router,
    extract::{Path, State},
    http::HeaderMap,
    routing::post,
};
use grimoria_compendium::builder::{BuilderInput, EntryRef};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::{PgPool, types::Json as DbJson};
use uuid::Uuid;

use super::{catalog::ResolvedCatalog, storage};
use crate::platform::{
    Problem, Result,
    catalog::transcribed_item::{Publication, publish_definition},
};

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct Transcription {
    pub(super) level: u8,
    #[serde(skip_serializing_if = "Option::is_none")]
    ability_scores: Option<AbilityScores>,
    hit_points: HitPoints,
    #[serde(default)]
    resources: Vec<Resource>,
    #[serde(default)]
    coins: Coins,
    #[serde(default)]
    items: Vec<OwnedItem>,
    #[serde(default)]
    effects: Vec<Effect>,
    #[serde(default)]
    corrections: Vec<Correction>,
    #[serde(default)]
    references: Vec<EntryRef>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct AbilityScores {
    strength: u8,
    dexterity: u8,
    constitution: u8,
    intelligence: u8,
    wisdom: u8,
    charisma: u8,
}

impl AbilityScores {
    fn engine_values(&self) -> [(&'static str, i32); 6] {
        [
            ("str", self.strength.into()),
            ("dex", self.dexterity.into()),
            ("con", self.constitution.into()),
            ("int", self.intelligence.into()),
            ("wis", self.wisdom.into()),
            ("cha", self.charisma.into()),
        ]
    }

    fn valid(&self) -> bool {
        self.engine_values()
            .iter()
            .all(|(_, score)| (1..=30).contains(score))
    }
}

pub(super) fn transcribed_scores(state: &Value) -> BTreeMap<String, i32> {
    state
        .get("abilityScores")
        .and_then(|value| serde_json::from_value::<AbilityScores>(value.clone()).ok())
        .filter(AbilityScores::valid)
        .into_iter()
        .flat_map(|scores| scores.engine_values())
        .map(|(key, score)| (key.to_owned(), score))
        .collect()
}

impl Transcription {
    pub(super) fn explicit_references(&self) -> impl Iterator<Item = &EntryRef> {
        self.references
            .iter()
            .chain(self.items.iter().filter_map(|item| item.reference.as_ref()))
            .chain(
                self.effects
                    .iter()
                    .filter_map(|effect| effect.reference.as_ref()),
            )
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct HitPoints {
    current: u32,
    maximum: u32,
    #[serde(default)]
    temporary: u32,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Resource {
    id: Uuid,
    kind: ResourceKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    slot_level: Option<u8>,
    current: u32,
    maximum: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
enum ResourceKind {
    SpellSlot,
    PactSlot,
    Custom,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
struct Coins {
    cp: u32,
    sp: u32,
    ep: u32,
    gp: u32,
    pp: u32,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct OwnedItem {
    id: Uuid,
    #[serde(default)]
    name: String,
    #[serde(default)]
    description: String,
    quantity: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    reference: Option<EntryRef>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Effect {
    id: Uuid,
    #[serde(default)]
    name: String,
    #[serde(default)]
    description: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    reference: Option<EntryRef>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Correction {
    id: Uuid,
    label: String,
    value: String,
}

pub(super) struct TranscriptionEvaluation {
    pub(super) state: Value,
    pub(super) references: Vec<EntryRef>,
    pub(super) evaluation: Option<Value>,
}

fn check_text(value: &str, required: bool, max: usize, message: &str) -> Result<()> {
    if (required && value.trim().is_empty()) || value.chars().count() > max || value.contains('\0')
    {
        return Err(Problem::bad(message));
    }
    Ok(())
}

fn unique_ids(mut ids: impl Iterator<Item = Uuid>) -> Result<()> {
    let mut seen = BTreeSet::new();
    if ids.any(|id| !seen.insert(id)) {
        return Err(Problem::bad(
            "Ogni riga trascritta deve avere un identificativo distinto.",
        ));
    }
    Ok(())
}

fn validate_resources(resources: &[Resource]) -> Result<()> {
    unique_ids(resources.iter().map(|resource| resource.id))?;
    let mut slots = BTreeSet::new();
    for resource in resources {
        if resource.current > resource.maximum {
            return Err(Problem::bad(
                "Il valore corrente di una risorsa supera il massimo.",
            ));
        }
        match (resource.kind, resource.slot_level) {
            (ResourceKind::Custom, None) => check_text(
                resource.name.as_deref().unwrap_or_default(),
                true,
                100,
                "Indica un nome per ogni risorsa personalizzata.",
            )?,
            (ResourceKind::SpellSlot | ResourceKind::PactSlot, Some(level @ 1..=9)) => {
                if !slots.insert((resource.kind, level)) {
                    return Err(Problem::bad(
                        "Indica ogni tipo e livello di slot una sola volta.",
                    ));
                }
                check_text(
                    resource.name.as_deref().unwrap_or_default(),
                    false,
                    100,
                    "Il nome dello slot è troppo lungo o non valido.",
                )?;
            }
            _ => {
                return Err(Problem::bad(
                    "Indica un livello da 1 a 9 per gli slot. Le risorse personalizzate hanno un nome.",
                ));
            }
        }
    }
    Ok(())
}

fn validate_state(state: &Transcription) -> Result<()> {
    if !(1..=20).contains(&state.level) {
        return Err(Problem::bad(
            "Il livello del personaggio deve essere compreso tra 1 e 20.",
        ));
    }
    if state.hit_points.maximum == 0 || state.hit_points.current > state.hit_points.maximum {
        return Err(Problem::bad(
            "I PF massimi devono essere positivi e i PF attuali non possono superarli.",
        ));
    }
    if state
        .ability_scores
        .as_ref()
        .is_some_and(|scores| !scores.valid())
    {
        return Err(Problem::bad(
            "I punteggi di caratteristica devono essere compresi tra 1 e 30.",
        ));
    }
    validate_resources(&state.resources)?;
    unique_ids(state.items.iter().map(|item| item.id))?;
    unique_ids(state.effects.iter().map(|effect| effect.id))?;
    unique_ids(state.corrections.iter().map(|correction| correction.id))?;
    for item in &state.items {
        check_text(
            &item.name,
            item.reference.is_none(),
            100,
            "Indica un nome valido per gli oggetti senza riferimento al Compendium.",
        )?;
        check_text(
            &item.description,
            item.reference.is_none(),
            10_000,
            "Indica una descrizione valida per ogni oggetto assente dal Compendium.",
        )?;
        if item.quantity == 0 {
            return Err(Problem::bad(
                "La quantità di un oggetto deve essere almeno 1.",
            ));
        }
    }
    for effect in &state.effects {
        check_text(
            &effect.name,
            effect.reference.is_none(),
            100,
            "Indica un nome valido per gli effetti senza riferimento al Compendium.",
        )?;
        check_text(
            &effect.description,
            false,
            10_000,
            "La descrizione dell’effetto è troppo lunga o non valida.",
        )?;
    }
    for correction in &state.corrections {
        check_text(
            &correction.label,
            true,
            100,
            "Indica una voce per ogni correzione.",
        )?;
        check_text(
            &correction.value,
            true,
            10_000,
            "Indica il valore o la nota di ogni correzione.",
        )?;
    }
    Ok(())
}

pub(super) fn requested_references(input: &Transcription, build: &BuilderInput) -> Vec<EntryRef> {
    input
        .explicit_references()
        .chain(build.explicit_references())
        .cloned()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}

pub(super) fn evaluate(
    input: &Transcription,
    build: &BuilderInput,
    catalog: &ResolvedCatalog,
) -> Result<TranscriptionEvaluation> {
    validate_state(input)?;
    if !build.purchases.is_empty() {
        return Err(Problem::bad(
            "Registra nella trascrizione l’inventario e le monete già posseduti.",
        ));
    }
    if build.classes.len() > usize::from(input.level) {
        return Err(Problem::bad(
            "I livelli di classe indicati superano il livello trascritto.",
        ));
    }

    for (references, kind) in [
        (build.species.as_slice(), "species"),
        (build.background.as_slice(), "background"),
        (build.classes.as_slice(), "class"),
    ] {
        for reference in references {
            let entry = catalog
                .find_active(reference)
                .ok_or_else(missing_reference)?;
            if entry.metadata.kind != kind {
                return Err(Problem::bad(
                    "I riferimenti di classe, specie e background devono corrispondere alla categoria scelta.",
                ));
            }
        }
    }
    for reference in input
        .items
        .iter()
        .filter_map(|row| row.reference.as_ref())
        .chain(&build.equipped)
    {
        let entry = catalog
            .find_active(reference)
            .ok_or_else(missing_reference)?;
        if !matches!(
            entry.metadata.kind.as_str(),
            "item" | "equipment" | "armor" | "weapon" | "shield" | "magic-item"
        ) {
            return Err(Problem::bad(
                "Il riferimento dell’oggetto deve indicare un equipaggiamento del Compendium.",
            ));
        }
    }
    let references = requested_references(input, build);
    if references
        .iter()
        .any(|reference| catalog.find_active(reference).is_none())
    {
        return Err(missing_reference());
    }
    // The transcribed values are already in play. Guided calculations and
    // starting grants would recreate state the player has entered here.
    let state = storage::serialize(input)?;
    Ok(TranscriptionEvaluation {
        state,
        references,
        evaluation: None,
    })
}

fn missing_reference() -> Problem {
    Problem::bad("Un riferimento trascritto non è disponibile nel Compendium attivo.")
}

pub(super) fn routes() -> Router<PgPool> {
    Router::new().route(
        "/api/v1/campaigns/{campaign}/characters/{character}/transcription/items/{item}/definition",
        post(save_definition),
    )
}

async fn save_definition(
    State(pool): State<PgPool>,
    Path((campaign, character, item)): Path<(Uuid, Uuid, Uuid)>,
    headers: HeaderMap,
) -> Result<Json<Publication>> {
    let (mut tx, viewer) = storage::context(&pool, &headers, campaign).await?;
    if !viewer.is_dm {
        return Err(Problem::forbidden());
    }
    let DbJson(items): DbJson<Vec<OwnedItem>> = sqlx::query_scalar(
        "SELECT coalesce(s.state->'items', '[]'::jsonb)
         FROM grimoria.characters c JOIN grimoria.character_sheets s
           ON (s.campaign_id, s.character_id) = (c.campaign_id, c.id)
         WHERE c.campaign_id=$1 AND c.id=$2 AND s.mode='transcription' AND c.status='active'
         FOR SHARE OF c, s",
    )
    .bind(campaign)
    .bind(character)
    .fetch_one(&mut *tx)
    .await?;
    let item = items
        .iter()
        .find(|row| row.id == item)
        .ok_or_else(Problem::missing)?;
    if item.reference.is_some() {
        return Err(Problem::conflict(
            "L’oggetto ha già una definizione del Compendium.",
        ));
    }
    let definition = publish_definition(
        &mut tx,
        campaign,
        viewer.account,
        character,
        item.id,
        &item.name,
        &item.description,
    )
    .await?;
    tx.commit().await?;
    Ok(Json(definition))
}
