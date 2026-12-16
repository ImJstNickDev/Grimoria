use std::collections::{BTreeMap, BTreeSet};

use axum::{
    Json, Router,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    routing::post,
};
use grimoria_compendium::builder::{
    BuilderInput, EntryRef, ProficiencyRank, TranscribedProficiencies,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{PgPool, types::Json as DbJson};
use uuid::Uuid;

use super::{catalog::ResolvedCatalog, storage};
use crate::platform::{
    Problem, Result,
    catalog::transcribed_item::{Publication, publish_definition},
    game::{self, CommandMeta, GameEvent},
    options::require_module_tx,
};

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct Transcription {
    pub(super) level: u8,
    #[serde(skip_serializing_if = "Option::is_none")]
    ability_scores: Option<AbilityScores>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    proficiency_ranks: BTreeMap<String, ProficiencyRank>,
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

pub(super) fn transcribed_proficiencies(state: &Value) -> Option<TranscribedProficiencies> {
    let level = u8::try_from(state["proficiencyRanksLevel"].as_u64()?).ok()?;
    if !(1..=20).contains(&level) {
        return None;
    }
    let mut ranks: BTreeMap<String, ProficiencyRank> =
        serde_json::from_value(state.get("proficiencyRanks")?.clone()).ok()?;
    ranks.retain(|key, rank| rank.valid_for(key));
    Some(TranscribedProficiencies { ranks, level })
}

impl Transcription {
    pub(super) fn validate_proficiency_ranks(&self) -> Result<()> {
        if self
            .proficiency_ranks
            .iter()
            .any(|(key, rank)| !rank.valid_for(key))
        {
            return Err(Problem::bad(
                "Indica un grado di competenza valido per questa abilità o tiro salvezza.",
            ));
        }
        Ok(())
    }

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
    #[serde(skip_serializing_if = "Option::is_none")]
    die: Option<HitDie>,
    current: u32,
    maximum: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
enum ResourceKind {
    SpellSlot,
    PactSlot,
    HitDie,
    Custom,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
enum HitDie {
    D6,
    D8,
    D10,
    D12,
}

impl HitDie {
    fn key(self) -> &'static str {
        match self {
            Self::D6 => "hit-dice.d6",
            Self::D8 => "hit-dice.d8",
            Self::D10 => "hit-dice.d10",
            Self::D12 => "hit-dice.d12",
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct HitDiceBalance {
    die: HitDie,
    current: u32,
    maximum: u32,
}

impl HitDiceBalance {
    fn resource(self, id: Uuid) -> Resource {
        Resource {
            id,
            kind: ResourceKind::HitDie,
            name: None,
            slot_level: None,
            die: Some(self.die),
            current: self.current,
            maximum: self.maximum,
        }
    }
}

impl Resource {
    fn state_row(&self) -> Result<Value> {
        let mut row = storage::serialize(self)?;
        if let Some(die) = self.die {
            row["key"] = json!(die.key());
        }
        Ok(row)
    }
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

fn validate_resources(resources: &[Resource], character_level: u8) -> Result<()> {
    unique_ids(resources.iter().map(|resource| resource.id))?;
    let mut slots = BTreeSet::new();
    let mut hit_dice = BTreeSet::new();
    let mut hit_dice_maximum = 0u64;
    for resource in resources {
        if resource.current > resource.maximum {
            return Err(Problem::bad(
                "Il valore corrente di una risorsa supera il massimo.",
            ));
        }
        match (resource.kind, resource.slot_level, resource.die) {
            (ResourceKind::Custom, None, None) => check_text(
                resource.name.as_deref().unwrap_or_default(),
                true,
                100,
                "Indica un nome per ogni risorsa personalizzata.",
            )?,
            (ResourceKind::SpellSlot | ResourceKind::PactSlot, Some(level @ 1..=9), None) => {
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
            (ResourceKind::HitDie, None, Some(die)) if resource.name.is_none() => {
                if resource.maximum == 0 || !hit_dice.insert(die) {
                    return Err(Problem::bad(
                        "Indica un massimo positivo e una sola riserva per ciascun tipo di dado vita.",
                    ));
                }
                hit_dice_maximum += u64::from(resource.maximum);
            }
            _ => {
                return Err(Problem::bad(
                    "Indica il livello per gli slot, il tipo di dado per i dadi vita o un nome per le risorse personalizzate.",
                ));
            }
        }
    }
    if hit_dice_maximum > u64::from(character_level) {
        return Err(Problem::bad(
            "Il totale dei dadi vita massimi supera il livello del personaggio.",
        ));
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
    state.validate_proficiency_ranks()?;
    validate_resources(&state.resources, state.level)?;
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
    let mut state = storage::serialize(input)?;
    if !input.proficiency_ranks.is_empty() {
        state["proficiencyRanksLevel"] = json!(input.level);
    }
    state["resources"] = Value::Array(
        input
            .resources
            .iter()
            .map(Resource::state_row)
            .collect::<Result<_>>()?,
    );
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
    Router::new()
        .route(
            "/api/v1/campaigns/{campaign}/characters/{character}/transcription/items/{item}/definition",
            post(save_definition),
        )
        .route(
            "/api/v1/campaigns/{campaign}/characters/{character}/transcription/hit-dice",
            post(record_hit_dice),
        )
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct RecordHitDice {
    protocol_version: u32,
    command_id: Uuid,
    expected_revision: i32,
    #[serde(deserialize_with = "Deserialize::deserialize")]
    expected_session_id: Option<Uuid>,
    expected_membership_epoch: Uuid,
    dice: Vec<HitDiceBalance>,
}

async fn record_hit_dice(
    State(pool): State<PgPool>,
    Path((campaign, character)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
    Json(input): Json<RecordHitDice>,
) -> Result<Json<Value>> {
    let (mut tx, actor) = game::begin(&pool, &headers, campaign).await?;
    if !actor.is_dm {
        return Err(Problem::forbidden());
    }
    require_module_tx(&mut tx, campaign, "character-builder").await?;
    let (owner, revision, level, resources): (Uuid, i32, i16, Value) = sqlx::query_as(
        "SELECT c.account_id, s.revision, (s.state->>'level')::smallint,
                COALESCE(s.state->'resources', '[]'::jsonb)
         FROM grimoria.characters c JOIN grimoria.character_sheets s
             ON (s.campaign_id, s.character_id) = (c.campaign_id, c.id)
         WHERE c.campaign_id=$1 AND c.id=$2 AND s.mode='transcription' AND c.status='active'
         FOR UPDATE OF c, s",
    )
    .bind(campaign)
    .bind(character)
    .fetch_one(&mut *tx)
    .await?;
    if super::lifecycle::view(&mut tx, character)
        .await?
        .death_state
        != super::lifecycle::DeathState::Alive
    {
        return Err(Problem::forbidden());
    }
    let session_id = game::require_session(&mut tx, campaign, input.expected_session_id).await?;
    game::require_enrollment(&actor, input.expected_membership_epoch)?;
    let meta = CommandMeta {
        protocol_version: input.protocol_version,
        command_id: input.command_id,
    };
    const EVENT: &str = "character.hit_dice.transcribed";
    if let Some(previous) = game::reserve(
        &mut tx,
        campaign,
        &actor,
        &meta,
        EVENT,
        &(character, &input),
    )
    .await?
    {
        tx.commit().await?;
        return Ok(Json(previous));
    }
    if revision != input.expected_revision {
        return Err(Problem::new(
            StatusCode::CONFLICT,
            "revision_conflict",
            "La scheda è stata aggiornata. Aggiornala prima di registrare i dadi vita.",
        ));
    }

    let (next_resources, before, after) = merge_hit_dice(
        resources,
        &input.dice,
        u8::try_from(level).map_err(|_| Problem::internal())?,
    )?;
    let revision: i32 = sqlx::query_scalar(
        "UPDATE grimoria.character_sheets
         SET state = jsonb_set(state, '{resources}', $3), revision = revision + 1,
             updated_at = clock_timestamp()
         WHERE campaign_id = $1 AND character_id = $2 RETURNING revision",
    )
    .bind(campaign)
    .bind(character)
    .bind(next_resources)
    .fetch_one(&mut *tx)
    .await?;
    let event_id = game::record_event(
        &mut tx,
        campaign,
        &actor,
        GameEvent {
            kind: EVENT,
            session_id,
            character_id: Some(character),
            command_id: Some(meta.command_id),
            before: json!({"hitDice": before}),
            after: json!({"hitDice": after}),
            disclosure: None,
        },
    )
    .await?;
    let result = json!({"revision":revision,"eventId":event_id,"commandId":meta.command_id});
    game::complete(&mut tx, campaign, &actor, &meta, &result).await?;
    game::changed_for_character(&mut tx, campaign, owner, "character.sheet_changed").await?;
    tx.commit().await?;
    Ok(Json(result))
}

fn merge_hit_dice(
    mut resources: Value,
    dice: &[HitDiceBalance],
    level: u8,
) -> Result<(Value, Vec<Value>, Vec<Value>)> {
    if dice.is_empty()
        || dice.len() > 4
        || dice
            .iter()
            .map(|balance| balance.die)
            .collect::<BTreeSet<_>>()
            .len()
            != dice.len()
    {
        return Err(Problem::bad(
            "Registra da uno a quattro tipi distinti di dadi vita.",
        ));
    }
    let rows = resources.as_array_mut().ok_or_else(Problem::internal)?;
    let hit_die = |row: &Value| {
        [HitDie::D6, HitDie::D8, HitDie::D10, HitDie::D12]
            .into_iter()
            .find(|die| row["key"].as_str() == Some(die.key()))
    };
    let before: Vec<_> = rows
        .iter()
        .filter(|row| hit_die(row).is_some())
        .cloned()
        .collect();
    for balance in dice {
        if let Some(row) = rows
            .iter_mut()
            .find(|row| hit_die(row) == Some(balance.die))
        {
            row["current"] = json!(balance.current);
            row["maximum"] = json!(balance.maximum);
        } else {
            rows.push(balance.resource(Uuid::new_v4()).state_row()?);
        }
    }
    let after: Vec<_> = rows
        .iter()
        .filter(|row| hit_die(row).is_some())
        .cloned()
        .collect();
    let checked = after
        .iter()
        .map(|row| {
            let id = Uuid::parse_str(row["id"].as_str().ok_or_else(Problem::internal)?)
                .map_err(|_| Problem::internal())?;
            let number = |name| {
                row[name]
                    .as_u64()
                    .and_then(|value| u32::try_from(value).ok())
                    .ok_or_else(Problem::internal)
            };
            Ok(HitDiceBalance {
                die: hit_die(row).ok_or_else(Problem::internal)?,
                current: number("current")?,
                maximum: number("maximum")?,
            }
            .resource(id))
        })
        .collect::<Result<Vec<_>>>()?;
    validate_resources(&checked, level)?;
    Ok((resources, before, after))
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
    game::inventory::lock_campaign(&mut tx, campaign, true).await?;
    let DbJson(items): DbJson<Vec<OwnedItem>> = sqlx::query_scalar(
        "SELECT coalesce((SELECT jsonb_agg(item-'grantCustody')
                          FROM jsonb_array_elements(s.state->'items') item), '[]'::jsonb)
         FROM grimoria.characters c JOIN grimoria.character_sheets s
           ON (s.campaign_id, s.character_id) = (c.campaign_id, c.id)
         WHERE c.campaign_id=$1 AND c.id=$2 AND s.mode='transcription' AND c.status='active'
         FOR SHARE OF c, s",
    )
    .bind(campaign)
    .bind(character)
    .fetch_one(&mut *tx)
    .await?;
    let legacy = items
        .iter()
        .find(|row| row.id == item)
        .ok_or_else(Problem::missing)?;
    if legacy.reference.is_some() {
        return Err(Problem::conflict(
            "L’oggetto ha già una definizione del Compendium.",
        ));
    }
    let definition = match game::inventory::publish_transcribed_possession(
        &mut tx,
        campaign,
        character,
        item,
        viewer.account,
    )
    .await?
    {
        Some(publication) => publication,
        None => {
            publish_definition(
                &mut tx,
                campaign,
                viewer.account,
                character,
                item,
                &legacy.name,
                &legacy.description,
            )
            .await?
        }
    };
    tx.commit().await?;
    Ok(Json(definition))
}
