use grimoria_compendium::{
    builder::Ability, hit_points::DamageType, magic::Edition, rests::RestKind,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use super::{
    Condition, Effect, Modifier, Problem, Result, Tx, decode_effects,
    timing::{Anchor, Duration},
};

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Lifecycle {
    version: u8,
    armor_class: Option<ArmorFormula>,
    on_end: Option<EndRule>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) additional_action: Option<AdditionalAction>,
    physical_roll_bonus: Option<PhysicalBonus>,
    casting_restriction: Option<CastingRestriction>,
    recovery_restriction: Option<RecoveryRestriction>,
    whole_target_inside: Option<AreaConsequences>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    tracks_effect_state: bool,
    pub(super) condition: Option<GrantedCondition>,
    pub(super) end_on_save: Option<SaveEnd>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) end_on_rest: Option<RestBoundary>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(super) end_on_damage: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(super) prevent_healing: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    damage_resistances: Vec<DamageType>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    saving_throw_advantages: Vec<Ability>,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct GrantedCondition {
    pub(super) kind: Condition,
    pub(super) edition: Edition,
}

#[derive(Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum AdditionalActionChoice {
    AttackOnce,
    Dash,
    Disengage,
    Dodge,
    Hide,
    Utilize,
    WeaponAttackOnce,
    UseObject,
}

impl AdditionalActionChoice {
    pub(crate) fn key(self) -> &'static str {
        match self {
            Self::AttackOnce => "attackOnce",
            Self::Dash => "dash",
            Self::Disengage => "disengage",
            Self::Dodge => "dodge",
            Self::Hide => "hide",
            Self::Utilize => "utilize",
            Self::WeaponAttackOnce => "weaponAttackOnce",
            Self::UseObject => "useObject",
        }
    }
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct AdditionalAction {
    pub(super) choices: Vec<AdditionalActionChoice>,
}

impl Lifecycle {
    pub(super) fn condition_only(&self) -> bool {
        self.condition.is_some()
            && self.armor_class.is_none()
            && self.on_end.is_none()
            && self.additional_action.is_none()
            && self.physical_roll_bonus.is_none()
            && self.casting_restriction.is_none()
            && self.recovery_restriction.is_none()
            && self.whole_target_inside.is_none()
            && !self.tracks_effect_state
            && !self.prevent_healing
            && !self.has_defenses()
    }

    pub(super) fn has_defenses(&self) -> bool {
        !self.damage_resistances.is_empty() || !self.saving_throw_advantages.is_empty()
    }

    pub(super) fn defense_modifiers(&self) -> impl Iterator<Item = Modifier> + '_ {
        self.damage_resistances
            .iter()
            .map(|&damage_type| Modifier::Resistance {
                damage_type: Some(damage_type),
            })
            .chain(
                self.saving_throw_advantages
                    .iter()
                    .map(|&ability| Modifier::SavingThrowAdvantage { ability }),
            )
    }
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct SaveEnd {
    pub(super) ability: Ability,
    when: SaveBoundary,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
enum SaveBoundary {
    EndOfTargetTurn,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum RestBoundary {
    ShortOrLong,
    Long,
}

pub(super) fn ends_at_rest(effect: &Effect, kind: RestKind) -> bool {
    effect.operational
        && effect.concentration_id.is_none()
        && effect
            .lifecycle
            .as_ref()
            .is_some_and(|lifecycle| match lifecycle.end_on_rest {
                Some(RestBoundary::ShortOrLong) => true,
                Some(RestBoundary::Long) => kind == RestKind::Long,
                None => false,
            })
}
#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CastingRestriction {
    kind: CastingRestrictionKind,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
enum CastingRestrictionKind {
    VerbalUnavailable,
    SlowCast2014,
    SlowCast2024,
}

#[derive(Default)]
pub(in crate::platform) struct CastingRestrictions {
    pub verbal_unavailable: bool,
    pub classic_slow: bool,
    pub revised_slow: bool,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct RecoveryRestriction {
    kind: RecoveryRestrictionKind,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
enum RecoveryRestrictionKind {
    NoLongRestHealingOrExhaustion,
    ExhaustionFloorOne,
}

#[derive(Default)]
pub(in crate::platform) struct RecoveryRestrictions {
    pub no_long_rest_healing_or_exhaustion: bool,
    pub exhaustion_floor_one: bool,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct AreaConsequences {
    pub(super) thunder_immunity: bool,
    pub(super) deafened: bool,
}

pub(in crate::platform) fn casting_restrictions(state: &Value) -> Result<CastingRestrictions> {
    let effects = decode_effects(state.get("effects"))?;
    let mut restrictions = CastingRestrictions::default();
    for rule in effects
        .iter()
        .filter(|effect| !effect.suppressed())
        .filter_map(|effect| effect.lifecycle.as_ref()?.casting_restriction)
    {
        match rule.kind {
            CastingRestrictionKind::VerbalUnavailable => restrictions.verbal_unavailable = true,
            CastingRestrictionKind::SlowCast2014 => restrictions.classic_slow = true,
            CastingRestrictionKind::SlowCast2024 => restrictions.revised_slow = true,
        }
    }
    Ok(restrictions)
}

pub(in crate::platform) fn recovery_restrictions(state: &Value) -> Result<RecoveryRestrictions> {
    let effects = decode_effects(state.get("effects"))?;
    let mut restrictions = RecoveryRestrictions::default();
    for rule in effects
        .iter()
        .filter(|effect| !effect.suppressed())
        .filter_map(|effect| effect.lifecycle.as_ref()?.recovery_restriction)
    {
        match rule.kind {
            RecoveryRestrictionKind::NoLongRestHealingOrExhaustion => {
                restrictions.no_long_rest_healing_or_exhaustion = true
            }
            RecoveryRestrictionKind::ExhaustionFloorOne => restrictions.exhaustion_floor_one = true,
        }
    }
    Ok(restrictions)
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
    IncapacitatedAndZeroSpeed,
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
    AbilityCheck,
    Concentration,
}

impl CheckScope {
    pub(in crate::platform) fn for_stat(key: &str) -> Option<Self> {
        if key == "roll.attack" {
            Some(Self::Attack)
        } else if key.starts_with("saving-throw.") {
            Some(Self::Save)
        } else if key == "initiative" || key.starts_with("skill.") || key.starts_with("ability.") {
            Some(Self::AbilityCheck)
        } else {
            None
        }
    }

    fn includes(self, scope: Self) -> bool {
        self == scope || (self == Self::Concentration && scope == Self::Save)
    }
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PhysicalBonus {
    scopes: Vec<CheckScope>,
    count: u8,
    sides: u8,
    #[serde(default)]
    sign: DieSign,
    #[serde(skip_serializing_if = "Option::is_none")]
    consume: Option<Consumption>,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
enum Consumption {
    NextEligibleRoll,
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
        || definition.end_on_rest.is_some()
            && (definition.condition.is_none() || definition.on_end.is_some())
        || (definition.armor_class.is_none()
            && definition.on_end.is_none()
            && definition.additional_action.is_none()
            && definition.physical_roll_bonus.is_none()
            && definition.casting_restriction.is_none()
            && definition.recovery_restriction.is_none()
            && definition.whole_target_inside.is_none()
            && definition.condition.is_none()
            && definition.end_on_save.is_none()
            && !definition.tracks_effect_state
            && !definition.prevent_healing
            && !definition.end_on_damage
            && !definition.has_defenses())
        || repeated(&definition.damage_resistances)
        || repeated(&definition.saving_throw_advantages)
        || definition
            .additional_action
            .as_ref()
            .is_some_and(|action| action.choices.is_empty() || repeated(&action.choices))
        || definition
            .armor_class
            .as_ref()
            .is_some_and(|formula| !formula.requires_unarmored || !(1..=30).contains(&formula.base))
        || definition.physical_roll_bonus.as_ref().is_some_and(|dice| {
            dice.scopes.is_empty()
                || dice
                    .scopes
                    .iter()
                    .enumerate()
                    .any(|(index, scope)| dice.scopes[..index].contains(scope))
                || dice.consume.is_some()
                    && (dice.scopes.iter().any(|scope| {
                        !matches!(scope, CheckScope::Save | CheckScope::Concentration)
                    }) || !(1..=10).contains(&dice.count)
                        || dice.sides == 100)
                || !(1..=20).contains(&dice.count)
                || !matches!(dice.sides, 4 | 6 | 8 | 10 | 12 | 20 | 100)
        })
    {
        return Err(bad());
    }
    Ok(definition)
}

fn repeated<T: PartialEq>(values: &[T]) -> bool {
    values
        .iter()
        .enumerate()
        .any(|(index, value)| values[..index].contains(value))
}

impl Lifecycle {
    pub(super) fn area_consequences(&self) -> Option<AreaConsequences> {
        self.whole_target_inside
    }

    pub(super) fn exhaustion_floor_one(&self) -> bool {
        self.recovery_restriction
            .is_some_and(|rule| matches!(rule.kind, RecoveryRestrictionKind::ExhaustionFloorOne))
    }

    pub(super) fn has_next_physical_bonus(&self) -> bool {
        self.physical_roll_bonus
            .as_ref()
            .is_some_and(|rule| rule.consume.is_some())
    }

    pub(super) fn has_next_general_save_bonus(&self) -> bool {
        self.physical_roll_bonus
            .as_ref()
            .is_some_and(|rule| rule.consume.is_some() && rule.scopes.contains(&CheckScope::Save))
    }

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
            if effect.suppressed() {
                return None;
            }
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
    let mut dice: Vec<_> = effects
        .iter()
        .rev()
        .filter(|effect| !effect.suppressed())
        .filter_map(|effect| {
            let dice = effect.lifecycle.as_ref()?.physical_roll_bonus.as_ref()?;
            let reference = effect.reference.as_ref()?;
            if dice.consume.is_some()
                || !dice.scopes.iter().any(|&declared| scope.includes(declared))
                || !counted.insert((&reference.pack_id, &reference.entry_id))
            {
                return None;
            }
            Some(BonusDie {
                count: dice.count,
                sides: dice.sides,
                sign: dice.sign,
            })
        })
        .collect();
    dice.reverse();
    Ok(dice)
}

#[derive(Serialize)]
pub(in crate::platform) struct NextPhysicalDice {
    pub token: String,
    pub dice: Vec<BonusDie>,
}

fn select_next_dice(
    effects: &[Effect],
    scope: CheckScope,
    roll: Uuid,
) -> (Option<NextPhysicalDice>, Vec<usize>) {
    let mut counted = std::collections::BTreeSet::new();
    let mut applicable = Vec::new();
    let mut hash = Sha256::new();
    hash.update(b"grimoria.physical-save.v1");
    hash.update(roll.as_bytes());
    let mut dice = Vec::new();
    for (index, effect) in effects.iter().enumerate().rev() {
        if !effect.operational || effect.suppressed() {
            continue;
        }
        let (Some(nonce), Some(bonus), Some(reference)) = (
            effect.physical_bonus_nonce,
            effect
                .lifecycle
                .as_ref()
                .and_then(|rule| rule.physical_roll_bonus.as_ref()),
            effect.reference.as_ref(),
        ) else {
            continue;
        };
        if bonus.consume.is_none()
            || !bonus
                .scopes
                .iter()
                .any(|&declared| scope.includes(declared))
        {
            continue;
        }
        applicable.push(index);
        hash.update(nonce.as_bytes());
        hash.update([
            bonus.count,
            bonus.sides,
            u8::from(bonus.sign == DieSign::Subtract),
        ]);
        // Reapplications of the same source contribute once to this roll.
        if counted.insert((&reference.pack_id, &reference.entry_id)) {
            dice.push(BonusDie {
                count: bonus.count,
                sides: bonus.sides,
                sign: bonus.sign,
            });
        }
    }
    dice.reverse();
    for die in &dice {
        hash.update([
            die.count,
            die.sides,
            u8::from(die.sign == DieSign::Subtract),
        ]);
    }
    let offer = (!dice.is_empty()).then(|| NextPhysicalDice {
        token: format!("{:x}", hash.finalize()),
        dice,
    });
    (offer, applicable)
}

pub(in crate::platform) fn next_physical_dice(
    effects: Option<&Value>,
    scope: CheckScope,
    roll: Uuid,
) -> Result<Option<NextPhysicalDice>> {
    Ok(select_next_dice(&decode_effects(effects)?, scope, roll).0)
}

pub(in crate::platform) fn verify_physical_dice(
    offer: Option<&NextPhysicalDice>,
    expected_token: Option<&str>,
) -> Result<()> {
    if offer.map(|offer| offer.token.as_str()) != expected_token {
        return Err(Problem::new(
            axum::http::StatusCode::CONFLICT,
            "physical_dice_changed",
            "I dadi fisici per questo tiro sono cambiati. Verificali e inserisci di nuovo il totale.",
        ));
    }
    Ok(())
}

pub(in crate::platform) fn consume_next_physical_dice(
    state: &mut Value,
    scope: CheckScope,
    roll: Uuid,
    expected_token: Option<&str>,
) -> Result<Vec<BonusDie>> {
    let mut effects = decode_effects(state.get("effects"))?;
    let (offer, applicable) = select_next_dice(&effects, scope, roll);
    verify_physical_dice(offer.as_ref(), expected_token)?;
    let Some(offer) = offer else {
        return Ok(Vec::new());
    };
    for index in applicable {
        effects[index].physical_bonus_nonce = None;
    }
    state["effects"] = json!(effects);
    Ok(offer.dice)
}

pub(super) fn consequence(previous: &Effect, duration: Duration) -> Option<Effect> {
    let rule = (!previous.suppressed())
        .then_some(previous)?
        .lifecycle
        .as_ref()?
        .on_end
        .as_ref()?;
    Some(Effect {
        id: Uuid::new_v4(),
        name: "Recupero dall’effetto".into(),
        description: String::new(),
        reference: previous.reference.clone(),
        source_release_id: previous.source_release_id,
        operational: true,
        concentration: false,
        concentration_id: None,
        declared_modifiers: Vec::new(),
        summon_resistance: None,
        condition: None,
        duration: Some(duration),
        item_control: None,
        timed_item: None,
        definition: None,
        exhaustion: None,
        lifecycle: None,
        physical_bonus_nonce: None,
        item_curse: None,
        restrict_movement_and_actions: true,
        forced_incapacitation: matches!(rule.kind, EndKind::IncapacitatedAndZeroSpeed),
        whole_target_inside: false,
        suppressed_by: Default::default(),
        suppression_source: false,
        antimagic_area_immune: false,
        cast_origin: None,
    })
}

pub(super) struct EndOutcome {
    pub(super) breaks_concentration: bool,
    pub(super) linked_reductions: Vec<Uuid>,
}

/// Transforms an ended instance into its qualified consequence. A creature
/// without an anchored turn keeps a suspended consequence for the table.
pub(super) async fn on_end(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    character: Uuid,
    effects: &mut Vec<Effect>,
    ended: Vec<&Effect>,
    at_boundary: bool,
) -> Result<EndOutcome> {
    let mut breaks_concentration = false;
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
                    if owns_turn && !at_boundary { 2 } else { 1 },
                )
            },
        );
        if let Some(after) = consequence(previous, duration) {
            breaks_concentration |= after.forced_incapacitation;
            effects.push(after);
        }
    }
    Ok(EndOutcome {
        breaks_concentration,
        linked_reductions: super::rest_reduction::remove_without_cause(effects),
    })
}

pub(super) fn display_dice(effect: &Effect) -> Option<Value> {
    if effect.suppressed() {
        return None;
    }
    let bonus = effect.lifecycle.as_ref()?.physical_roll_bonus.as_ref()?;
    (bonus.consume.is_none() || effect.physical_bonus_nonce.is_some()).then(|| json!(bonus))
}
