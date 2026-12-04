use grimoria_compendium::builder::Ability;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

use super::{
    Effect, Problem, Result, Tx, decode_effects,
    timing::{Anchor, Duration},
};

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Lifecycle {
    version: u8,
    armor_class: Option<ArmorFormula>,
    on_end: Option<EndRule>,
    physical_roll_bonus: Option<PhysicalBonus>,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ArmorFormula {
    base: i32,
    ability: Ability,
    requires_unarmored: bool,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct EndRule {
    kind: EndKind,
    until: EndBoundary,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
enum EndKind {
    RestrictMovementAndActions,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
enum EndBoundary {
    EndOfTargetNextTurn,
}

#[derive(Clone, Copy, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::platform) enum CheckScope {
    Attack,
    Save,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PhysicalBonus {
    scopes: Vec<CheckScope>,
    count: u8,
    sides: u8,
    #[serde(default)]
    sign: DieSign,
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub(in crate::platform) enum DieSign {
    #[default]
    Add,
    Subtract,
}

#[derive(Clone, Copy, Deserialize, Serialize, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(in crate::platform) struct BonusDie {
    pub count: u8,
    pub sides: u8,
    pub sign: DieSign,
}

pub(super) fn definition(data: Value) -> Result<Lifecycle> {
    let bad = || Problem::bad("Regola degli effetti non valida.");
    let definition: Lifecycle = serde_json::from_value(data).map_err(|_| bad())?;
    if definition.version != 1
        || (definition.armor_class.is_none()
            && definition.on_end.is_none()
            && definition.physical_roll_bonus.is_none())
        || definition
            .armor_class
            .as_ref()
            .is_some_and(|formula| !formula.requires_unarmored || !(1..=30).contains(&formula.base))
        || definition.physical_roll_bonus.as_ref().is_some_and(|dice| {
            dice.scopes.is_empty()
                || !(1..=20).contains(&dice.count)
                || !matches!(dice.sides, 4 | 6 | 8 | 10 | 12 | 20 | 100)
        })
    {
        return Err(bad());
    }
    Ok(definition)
}

impl Lifecycle {
    pub(super) fn requires_unarmored(&self) -> bool {
        self.armor_class
            .as_ref()
            .is_some_and(|formula| formula.requires_unarmored)
    }
}

pub(in crate::platform) fn armor_formulas(state: &Value) -> Vec<(Uuid, String, i32, String)> {
    let Ok(effects) = decode_effects(state.get("effects")) else {
        return Vec::new();
    };
    let mut counted = std::collections::BTreeSet::new();
    effects
        .into_iter()
        .filter_map(|effect| {
            let formula = effect.lifecycle?.armor_class?;
            if !counted.insert(effect.reference?) {
                return None;
            }
            Some((
                effect.id,
                "Formula da effetto".into(),
                formula.base,
                formula.ability.key().to_owned(),
            ))
        })
        .collect()
}

pub(in crate::platform) fn remove_unarmored_formulas(state: &mut Value) -> Result<Vec<Uuid>> {
    let Some(rows) = state.get_mut("effects") else {
        return Ok(Vec::new());
    };
    let mut effects = decode_effects(Some(rows))?;
    let mut removed = Vec::new();
    effects.retain(|effect| {
        let ends = effect
            .lifecycle
            .as_ref()
            .and_then(|value| value.armor_class.as_ref())
            .is_some_and(|formula| formula.requires_unarmored);
        if ends {
            removed.push(effect.id);
        }
        !ends
    });
    if !removed.is_empty() {
        *rows = json!(effects);
    }
    Ok(removed)
}

pub(in crate::platform) fn bonus_dice(state: &Value, scope: CheckScope) -> Result<Vec<BonusDie>> {
    let effects = decode_effects(state.get("effects"))?;
    let mut counted = std::collections::BTreeSet::new();
    Ok(effects
        .iter()
        .filter_map(|effect| {
            let dice = effect.lifecycle.as_ref()?.physical_roll_bonus.as_ref()?;
            if !dice.scopes.contains(&scope) || !counted.insert(effect.reference.as_ref()?) {
                return None;
            }
            Some(BonusDie {
                count: dice.count,
                sides: dice.sides,
                sign: dice.sign,
            })
        })
        .collect())
}

/// Transforms an ended instance into its qualified consequence. A creature
/// without an anchored turn keeps a suspended consequence for the table.
pub(super) async fn on_end(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    character: Uuid,
    effects: &mut Vec<Effect>,
    ended: Vec<&Effect>,
    at_start: bool,
) -> Result<()> {
    for previous in ended {
        if previous
            .lifecycle
            .as_ref()
            .and_then(|value| value.on_end.as_ref())
            .is_none()
        {
            continue;
        }
        let turn: Option<(Uuid, Uuid, bool)> = sqlx::query_as(
            "SELECT e.id,(p->>'id')::uuid,e.state->'turnMembers' @> jsonb_build_array(p->>'id')
             FROM grimoria.combat_encounters e
             CROSS JOIN LATERAL jsonb_array_elements(e.state->'participants') AS p
             WHERE e.campaign_id=$1 AND e.ended_at IS NULL AND e.state->>'phase'='running'
             AND e.state->>'cursor'=e.state->>'frontier' AND p->>'characterId'=$2",
        )
        .bind(campaign)
        .bind(character.to_string())
        .fetch_optional(&mut **tx)
        .await?;
        let duration = turn.map_or_else(
            || Duration::unanchored_at(character, Anchor::TurnEnd, 1),
            |(encounter, participant, owns_turn)| {
                Duration::new(
                    encounter,
                    participant,
                    Some(character),
                    Anchor::TurnEnd,
                    if owns_turn && !at_start { 2 } else { 1 },
                )
            },
        );
        effects.push(Effect {
            id: Uuid::new_v4(),
            name: "Recupero dall’effetto".into(),
            description: String::new(),
            reference: previous.reference.clone(),
            operational: true,
            concentration: false,
            concentration_id: None,
            declared_modifiers: Vec::new(),
            condition: None,
            duration: Some(duration),
            definition: None,
            exhaustion: None,
            lifecycle: None,
            restrict_movement_and_actions: true,
        });
    }
    Ok(())
}

pub(super) fn display_dice(effect: &Effect) -> Option<Value> {
    let bonus = effect.lifecycle.as_ref()?.physical_roll_bonus.as_ref()?;
    Some(json!({"scopes":bonus.scopes,"count":bonus.count,"sides":bonus.sides,"sign":bonus.sign}))
}
