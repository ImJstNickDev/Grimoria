use std::collections::BTreeSet;

use axum::{
    Json, Router,
    extract::{Path, State, rejection::JsonRejection},
    http::{HeaderMap, StatusCode},
    routing::get,
};
use grimoria_compendium::{
    builder::{Contribution, EntryRef, ModifierOperation, RuntimeStatistics},
    hit_points::{Applicability, DamageType, Defense, DefenseKind},
    magic::Edition,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{PgPool, types::Json as DbJson};
use uuid::Uuid;

use super::{
    CommandMeta, GameActor, GameEvent, Tx, begin_mechanics, changed_for_character, complete,
    concentration, live_session, record_event, require_enrollment, require_session, reserve,
};
use crate::platform::{
    Problem, Result,
    builder::storage::{SheetReference, append_history, pin_reference, sheet_references},
    combat::{AbilityCombat, AbilityTurn},
    options::require_module_tx,
};

pub(in crate::platform) mod attacks;
pub(in crate::platform) mod combat;
mod conditions;
mod declarative;
mod environmental_suppression;
pub(in crate::platform) mod exhaustion;
pub(in crate::platform) mod item_curse;
mod lifecycle;
mod qualified_bindings;
pub(in crate::platform) mod rest_reduction;
pub(in crate::platform) mod suppression;
pub(in crate::platform::game) mod timed_items;
use declarative::StackKey;
pub(in crate::platform) use declarative::{
    activation_incapacitated, active_activations, attach_activation, end_activation,
};
use grimoria_compendium::rules::Definition;
pub(in crate::platform) use lifecycle::{
    BonusDie, CheckScope, NextPhysicalDice, armor_formulas, bonus_dice, casting_restrictions,
    consume_next_physical_dice, next_physical_dice, recovery_restrictions,
    remove_unarmored_formulas, verify_physical_dice,
};
pub(in crate::platform) mod timing;
pub(in crate::platform) mod typed_hit;
use conditions::Condition;
use timing::Duration;

pub(super) fn routes() -> Router<PgPool> {
    Router::new()
        .route(
            "/api/v1/campaigns/{campaign}/characters/{character}/effects",
            get(view).post(command),
        )
        .merge(environmental_suppression::routes())
}

#[derive(Clone, Copy, PartialEq, Deserialize, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
enum Modifier {
    TypedHit {
        consequence: typed_hit::Consequence,
    },
    ArmorClass {
        amount: i32,
    },
    ArmorFloor {
        amount: i32,
    },
    Initiative {
        amount: i32,
    },
    Walk {
        amount: i32,
    },
    Fly {
        amount: i32,
    },
    Speed {
        amount: i32,
    },
    SpeedCap {
        amount: i32,
    },
    SpeedFactor {
        amount: i32,
    },
    Resistance {
        damage_type: Option<DamageType>,
    },
    Immunity {
        damage_type: Option<DamageType>,
    },
    Vulnerability {
        damage_type: Option<DamageType>,
    },
    Disadvantage {
        scope: RollScope,
    },
    Advantage {
        scope: RollScope,
    },
    SavingThrowAdvantage {
        ability: grimoria_compendium::builder::Ability,
    },
    RestReduction {
        amount: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        profile: Option<rest_reduction::Profile>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cause_effect_id: Option<Uuid>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cause_source: Option<Uuid>,
    },
}

#[derive(Clone, Copy, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
enum RollScope {
    AbilityCheck,
    Attack,
    DexteritySave,
    Initiative,
}

impl RollScope {
    fn matches(self, key: &str) -> bool {
        match self {
            Self::AbilityCheck => {
                key == "initiative"
                    || key.starts_with("skill.")
                    || key.starts_with("check.ability.")
            }
            Self::Attack => key == "roll.attack",
            Self::DexteritySave => key == "saving-throw.dex",
            Self::Initiative => key == "initiative",
        }
    }
}

impl Modifier {
    fn valid_declaration(self) -> bool {
        match self {
            Self::ArmorClass { amount } | Self::Initiative { amount } => {
                (-20..=20).contains(&amount) && amount != 0
            }
            Self::Walk { amount } => (-300..=300).contains(&amount) && amount != 0,
            Self::ArmorFloor { .. }
            | Self::Fly { .. }
            | Self::Speed { .. }
            | Self::SpeedCap { .. }
            | Self::SpeedFactor { .. }
            | Self::Disadvantage { .. }
            | Self::SavingThrowAdvantage { .. }
            | Self::Advantage { .. }
            | Self::TypedHit { .. } => false,
            Self::Resistance { .. } | Self::Immunity { .. } | Self::Vulnerability { .. } => true,
            Self::RestReduction { amount, .. } => amount > 0,
        }
    }

    fn damage_defense(self) -> Option<Defense> {
        let (kind, damage_type) = match self {
            Self::Resistance { damage_type } => (DefenseKind::Resistance, damage_type),
            Self::Immunity { damage_type } => (DefenseKind::Immunity, damage_type),
            Self::Vulnerability { damage_type } => (DefenseKind::Vulnerability, damage_type),
            _ => return None,
        };
        Some(Defense {
            kind,
            damage_type,
            applicability: Applicability::Applies,
        })
    }

    fn stat_adjustment(self, key: &str) -> Option<(ModifierOperation, f64)> {
        use ModifierOperation::{Add, Advantage, Disadvantage, Maximum, Multiply};
        match self {
            Self::TypedHit { consequence } => consequence.modifier()?.stat_adjustment(key),
            Self::Disadvantage { scope } if scope.matches(key) => Some((Disadvantage, 0.0)),
            Self::Advantage { scope } if scope.matches(key) => Some((Advantage, 0.0)),
            Self::SavingThrowAdvantage { ability }
                if key.strip_prefix("saving-throw.") == Some(ability.key()) =>
            {
                Some((Advantage, 0.0))
            }
            Self::ArmorFloor { amount } if key == "armor.class" => {
                Some((ModifierOperation::Minimum, f64::from(amount)))
            }
            Self::ArmorClass { amount } if key == "armor.class" => Some((Add, f64::from(amount))),
            Self::Initiative { amount } if key == "initiative" => Some((Add, f64::from(amount))),
            Self::Walk { amount } if key == "movement.walk" => Some((Add, f64::from(amount))),
            Self::Fly { amount } if key == "movement.fly" => {
                Some((ModifierOperation::Minimum, f64::from(amount)))
            }
            Self::Speed { amount } if key.starts_with("movement.") => {
                Some((Add, f64::from(amount)))
            }
            Self::SpeedCap { amount } if key.starts_with("movement.") => {
                Some((Maximum, f64::from(amount)))
            }
            Self::SpeedFactor { amount } if key.starts_with("movement.") => {
                Some((Multiply, f64::from(amount) / 100.0))
            }
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Eq, Ord, PartialEq, PartialOrd)]
enum QualifiedRule {
    Shield,
    Longstrider,
    Haste,
    Slow,
    Stunned2014,
    Incapacitated2024(Condition),
    Grappled2024,
    Invisible2024,
    Surprised2024,
    Condition(Condition),
}

impl QualifiedRule {
    fn declared_condition(condition: Condition, edition: Edition) -> Self {
        match (condition, edition) {
            (Condition::Stunned, Edition::Classic) => Self::Stunned2014,
            (Condition::Grappled, Edition::Revised) => Self::Grappled2024,
            (Condition::Invisible, Edition::Revised) => Self::Invisible2024,
            (condition, Edition::Revised) if condition.prevents_actions() => {
                Self::Incapacitated2024(condition)
            }
            _ => Self::Condition(condition),
        }
    }

    fn for_reference(reference: &EntryRef) -> Option<Self> {
        let edition = match reference.pack_id.as_str() {
            "official.phb-2014" => "phb-2014",
            "official.phb-2024" => "phb-2024",
            _ => return None,
        };
        let (kind, id) = reference.entry_id.split_once('.')?;
        let (namespace, slug) = id.split_once('.')?;
        if namespace != edition {
            return None;
        }
        if let Some(rule) = qualified_bindings::resolve(reference) {
            return Some(rule);
        }
        match (kind, slug, reference.legacy_revision()?) {
            ("spell", "n-1-shield", 3) => Some(Self::Shield),
            ("spell", "n-1-longstrider", 3) => Some(Self::Longstrider),
            ("spell", "n-3-haste", 3) => Some(Self::Haste),
            ("spell", "n-3-slow", 3) => Some(Self::Slow),
            ("condition", "condition-grappled", 3) if edition == "phb-2014" => {
                Some(Self::Condition(Condition::Grappled))
            }
            ("condition", "condition-stunned", 1) if edition == "phb-2014" => {
                Some(Self::Stunned2014)
            }
            ("condition", "condition-invisible", 1) if edition == "phb-2024" => {
                Some(Self::Invisible2024)
            }
            ("condition", "status-surprised", 1) if edition == "phb-2024" => {
                Some(Self::Surprised2024)
            }
            ("condition", slug, 1) => {
                let code = slug.strip_prefix("condition-")?;
                if edition == "phb-2014" && code == "grappled" {
                    return None;
                }
                let condition = serde_json::from_value::<Condition>(json!(code)).ok()?;
                let edition = if edition == "phb-2024" {
                    Edition::Revised
                } else {
                    Edition::Classic
                };
                Some(Self::declared_condition(condition, edition))
            }
            _ => None,
        }
    }

    fn condition(self) -> Option<Condition> {
        match self {
            Self::Condition(condition) => Some(condition),
            Self::Stunned2014 => Some(Condition::Stunned),
            Self::Incapacitated2024(condition) => Some(condition),
            Self::Grappled2024 => Some(Condition::Grappled),
            Self::Invisible2024 => Some(Condition::Invisible),
            _ => None,
        }
    }

    fn applies_mechanics(self) -> bool {
        !self.modifiers().is_empty()
            || self.condition().is_some_and(|condition| {
                condition.prevents_actions() || condition == Condition::Prone
            })
    }

    fn modifiers(self) -> &'static [Modifier] {
        match self {
            Self::Shield => &[Modifier::ArmorClass { amount: 5 }],
            Self::Longstrider => &[Modifier::Speed { amount: 10 }],
            Self::Haste => &[
                Modifier::ArmorClass { amount: 2 },
                Modifier::SpeedFactor { amount: 200 },
                Modifier::Advantage {
                    scope: RollScope::DexteritySave,
                },
            ],
            Self::Slow => &[
                Modifier::ArmorClass { amount: -2 },
                Modifier::SpeedFactor { amount: 50 },
            ],
            Self::Stunned2014 | Self::Grappled2024 => &[Modifier::SpeedCap { amount: 0 }],
            Self::Incapacitated2024(Condition::Petrified) => &[
                Modifier::Disadvantage {
                    scope: RollScope::Initiative,
                },
                Modifier::SpeedCap { amount: 0 },
                Modifier::Resistance { damage_type: None },
            ],
            Self::Incapacitated2024(condition) if condition.blocks_movement() => &[
                Modifier::Disadvantage {
                    scope: RollScope::Initiative,
                },
                Modifier::SpeedCap { amount: 0 },
            ],
            Self::Incapacitated2024(_) | Self::Surprised2024 => &[Modifier::Disadvantage {
                scope: RollScope::Initiative,
            }],
            Self::Invisible2024 => &[Modifier::Advantage {
                scope: RollScope::Initiative,
            }],
            Self::Condition(Condition::Blinded | Condition::Prone) => &[Modifier::Disadvantage {
                scope: RollScope::Attack,
            }],
            Self::Condition(Condition::Poisoned) => &[
                Modifier::Disadvantage {
                    scope: RollScope::Attack,
                },
                Modifier::Disadvantage {
                    scope: RollScope::AbilityCheck,
                },
            ],
            Self::Condition(Condition::Restrained) => &[
                Modifier::SpeedCap { amount: 0 },
                Modifier::Disadvantage {
                    scope: RollScope::Attack,
                },
                Modifier::Disadvantage {
                    scope: RollScope::DexteritySave,
                },
            ],
            Self::Condition(Condition::Petrified) => &[
                Modifier::SpeedCap { amount: 0 },
                Modifier::Resistance { damage_type: None },
            ],
            Self::Condition(condition) if condition.blocks_movement() => {
                &[Modifier::SpeedCap { amount: 0 }]
            }
            Self::Condition(_) => &[],
        }
    }
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct Effect {
    id: Uuid,
    #[serde(default)]
    name: String,
    #[serde(default)]
    description: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    reference: Option<EntryRef>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    source_release_id: Option<Uuid>,
    // Legacy transcription records remain manual until Il Dungeon Master
    // explicitly applies or corrects the entry as an operational effect.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    operational: bool,
    #[serde(default)]
    concentration: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    concentration_id: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    declared_modifiers: Vec<Modifier>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    summon_resistance: Option<DamageType>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    condition: Option<Condition>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    duration: Option<Duration>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    item_control: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    timed_item: Option<timed_items::Origin>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    definition: Option<Definition>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    exhaustion: Option<exhaustion::Exhaustion>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    lifecycle: Option<lifecycle::Lifecycle>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    physical_bonus_nonce: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    item_curse: Option<item_curse::Source>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    restrict_movement_and_actions: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    forced_incapacitation: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    whole_target_inside: bool,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    suppressed_by: BTreeSet<Uuid>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    suppression_source: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    antimagic_area_immune: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    cast_origin: Option<suppression::Origin>,
}

impl Effect {
    fn typed_hit(&self, consequence: typed_hit::Consequence) -> bool {
        self.operational
            && self
                .modifiers()
                .any(|modifier| modifier == Modifier::TypedHit { consequence })
    }

    fn suppressed(&self) -> bool {
        !self.suppressed_by.is_empty()
    }

    fn lifecycle_defenses(&self) -> impl Iterator<Item = Modifier> + '_ {
        self.lifecycle
            .iter()
            .filter(|_| self.operational && !self.suppressed())
            .flat_map(lifecycle::Lifecycle::defense_modifiers)
    }

    fn modifiers(&self) -> impl Iterator<Item = Modifier> + '_ {
        self.declared_modifiers
            .iter()
            .copied()
            .chain(
                self.summon_resistance
                    .map(|damage_type| Modifier::Resistance {
                        damage_type: Some(damage_type),
                    }),
            )
            .filter(|_| !self.suppressed())
            .chain(self.lifecycle_defenses())
    }

    fn protect_summon_resistance(&self) -> Result<()> {
        if self.summon_resistance.is_some() {
            return Err(Problem::conflict(
                "La resistenza condivisa segue l’incantesimo che l’ha creata.",
            ));
        }
        Ok(())
    }

    fn rule(&self) -> Option<QualifiedRule> {
        if self.suppressed() || self.summon_resistance.is_some() {
            return None;
        }
        if self.operational && self.forced_incapacitation {
            return Some(QualifiedRule::Incapacitated2024(Condition::Incapacitated));
        }
        if !self.operational || self.restrict_movement_and_actions {
            return None;
        }
        if let Some(condition) = self.lifecycle.as_ref().and_then(|rule| rule.condition) {
            return Some(QualifiedRule::declared_condition(
                condition.kind,
                condition.edition,
            ));
        }
        let attributed = self
            .reference
            .as_ref()
            .and_then(QualifiedRule::for_reference);
        // Exact Haste bindings own the benefit until their pack migration is qualified.
        if self.definition.is_some() && attributed != Some(QualifiedRule::Haste) {
            return None;
        }
        if self.area_consequences().is_some_and(|area| area.deafened) {
            return Some(QualifiedRule::Condition(Condition::Deafened));
        }
        self.condition.map_or(attributed, |condition| {
            attributed
                .filter(|rule| rule.condition() == Some(condition))
                .or(Some(QualifiedRule::Condition(condition)))
        })
    }

    fn ends_on_damage(&self) -> bool {
        !self.suppressed()
            && self
                .lifecycle
                .as_ref()
                .is_some_and(|definition| definition.end_on_damage)
    }

    fn area_consequences(&self) -> Option<lifecycle::AreaConsequences> {
        (self.whole_target_inside && !self.suppressed()).then_some(())?;
        self.lifecycle.as_ref()?.area_consequences()
    }

    fn area_defense(&self) -> Option<Modifier> {
        self.area_consequences()
            .filter(|area| area.thunder_immunity)
            .map(|_| Modifier::Immunity {
                damage_type: Some(DamageType::Thunder),
            })
    }

    fn visible_reference<'a>(&self, pins: &'a [SheetReference]) -> Option<&'a SheetReference> {
        // A catalog pin is independent of permission to read an inventory instance.
        if self.timed_item.is_some() {
            return None;
        }
        let r = self.reference.as_ref()?;
        pins.iter().find(|pin| {
            self.source_release_id
                .is_none_or(|release| pin.release_id == release)
                && (
                    pin.pack_id.as_str(),
                    pin.pack_version.as_str(),
                    pin.entry_id.as_str(),
                    pin.revision,
                ) == (
                    r.pack_id.as_str(),
                    r.pack_version.as_str(),
                    r.entry_id.as_str(),
                    r.revision,
                )
        })
    }

    fn title(&self, pin: Option<&SheetReference>) -> String {
        if self.reference.is_some() && pin.is_none() {
            "Effetto riservato".to_owned()
        } else if !self.name.is_empty() {
            self.name.clone()
        } else if let Some(condition) = self.condition {
            condition.label().to_owned()
        } else {
            pin.map_or_else(|| "Effetto".to_owned(), |pin| pin.name.clone())
        }
    }

    fn view(
        &self,
        pins: &[SheetReference],
        active_rules: &mut BTreeSet<StackKey>,
        show_anchor: bool,
    ) -> Value {
        let pin = self.visible_reference(pins);
        let hidden = self.reference.is_some() && pin.is_none();
        let rule = self.rule();
        let key = self.stack_key();
        let stackable = key.is_some();
        let qualified = stackable
            || self.lifecycle.is_some()
            || self.restrict_movement_and_actions
            || self.item_curse.is_some()
            || self.timed_item.is_some()
            || self.summon_resistance.is_some();
        let counted = key.is_some_and(|key| active_rules.insert(key));
        let modifiers = self
            .modifiers()
            .chain(
                rule.filter(|_| counted)
                    .into_iter()
                    .flat_map(QualifiedRule::modifiers)
                    .copied(),
            )
            .chain(self.displayed_modifiers().filter(|_| counted))
            .chain(item_curse::modifiers(self))
            .chain(self.area_defense());
        let mut view = json!({
            "id":self.id,
            "name":self.title(pin),
            "description": if hidden { "" } else { self.description.as_str() },
            "reference":pin.and(self.reference.as_ref()),
            "source":pin.map(|pin| format!("{} · {}",pin.source_name,pin.pack_version)),
            "concentration":self.concentration,
            "declaredModifiers":if hidden {&[][..]} else {&self.declared_modifiers},
            "modifiers":if hidden {vec![]} else {modifiers.collect::<Vec<_>>()},
            "qualified":qualified && !hidden,
            "qualifiedContributionSuppressed":stackable && !counted && !hidden,
            "magicallySuppressed":self.suppressed(),
            "condition":(!hidden).then_some(rule.and_then(QualifiedRule::condition)).flatten(),
        });
        if self.item_curse.is_some() && (!hidden || show_anchor) {
            view["itemCurse"] = json!(true);
        }
        if self.summon_resistance.is_some() && (!hidden || show_anchor) {
            view["summonResistance"] = json!(true);
        }
        if let Some(duration) = &self.duration {
            view["duration"] = duration.view(show_anchor);
        }
        if !hidden {
            if self.concentration_id.is_none()
                && let Some(boundary) = self.lifecycle.as_ref().and_then(|rule| rule.end_on_rest)
            {
                view["endOnRest"] = json!(boundary);
            }
            if let Some(bonus) = lifecycle::display_dice(self) {
                view["physicalRollBonus"] = bonus;
            }
            if self.restrict_movement_and_actions {
                view["ruling"] = json!("automatic");
                view["description"] =
                    json!("Movimento e azioni non disponibili fino alla fine del prossimo turno.");
            }
        }
        if !hidden && let Some(exhaustion) = self.exhaustion {
            view["exhaustionLevel"] = json!(exhaustion.level);
            view["edition"] = json!(exhaustion.edition);
            view["ruling"] = json!("automatic");
            if let Some(causes) = exhaustion.view_causes() {
                view["exhaustionCauses"] = causes;
            }
        }
        view
    }

    // Public references can later become restricted. The game log records the
    // movement without catalog labels. Versioned details stay in sheet history.
    fn event_snapshot(&self) -> Value {
        json!({
            "id": self.id,
            "name": self.reference.is_none().then_some(&self.name),
            "concentration": self.concentration,
            "magicallySuppressed": self.suppressed(),
            "modifiers": if self.reference.is_none() {
                self.modifiers()
                    .chain(self.rule().into_iter().flat_map(QualifiedRule::modifiers).copied()).collect::<Vec<_>>()
            } else { Vec::new() },
            "duration":self.duration.as_ref().map(|duration| duration.view(false)),
        })
    }
}

fn decode_effects(effects: Option<&Value>) -> Result<Vec<Effect>> {
    match effects {
        Some(value) => {
            let mut rows: Vec<Effect> =
                serde_json::from_value(value.clone()).map_err(|_| Problem::internal())?;
            rest_reduction::remove_without_cause(&mut rows);
            Ok(rows)
        }
        None => Ok(Vec::new()),
    }
}

pub(in crate::platform) fn redact_turn_anchor(effect: &mut Value) {
    if let Some(obj) = effect.as_object_mut() {
        obj.remove("itemControl");
        if obj.remove("timedItem").is_some() {
            obj.remove("reference");
            obj.remove("declaredModifiers");
            obj.insert("name".into(), json!("Effetto riservato"));
        }
        obj.remove("definition");
        obj.remove("lifecycle");
        obj.remove("physicalBonusNonce");
        obj.remove("itemCurse");
        obj.remove("sourceReleaseId");
        obj.remove("suppressionSource");
        obj.remove("antimagicAreaImmune");
        obj.remove("castOrigin");
        obj.remove("summonResistance");
        if obj.remove("suppressedBy").is_some() {
            obj.insert("magicallySuppressed".into(), json!(true));
        }
        if obj.remove("concentrationId").is_some() {
            obj.insert("dependsOnConcentration".into(), json!(true));
        }
    }
    if let Some(duration) = effect.get_mut("duration").and_then(Value::as_object_mut) {
        for field in ["anchorParticipantId", "anchorCharacterId", "encounterId"] {
            duration.remove(field);
        }
    }
}

pub(in crate::platform) fn redact_turn_anchors(state: &mut Value) {
    if let Some(state) = state.as_object_mut() {
        state.remove("magicSuppression");
    }
    if let Some(effects) = state.get_mut("effects").and_then(Value::as_array_mut) {
        for effect in effects {
            redact_turn_anchor(effect);
        }
    }
}

pub(in crate::platform) fn damage_defenses(effects: Option<&Value>) -> Result<Vec<Defense>> {
    Ok(defenses_from_effects(&decode_effects(effects)?))
}

pub(super) fn damage_defenses_for_sheet(state: &Value) -> Result<Vec<Defense>> {
    Ok(defenses_from_effects(&timed_items::for_projection(state)?))
}

fn defenses_from_effects(effects: &[Effect]) -> Vec<Defense> {
    effects
        .iter()
        .flat_map(|effect| {
            effect
                .modifiers()
                .chain(item_curse::modifiers(effect))
                .chain(effect.area_defense())
                .chain(
                    effect
                        .rule()
                        .into_iter()
                        .flat_map(QualifiedRule::modifiers)
                        .copied(),
                )
        })
        .filter_map(Modifier::damage_defense)
        .collect()
}

pub(in crate::platform) fn prevents_healing(effects: Option<&Value>) -> Result<bool> {
    Ok(decode_effects(effects)?.iter().any(|effect| {
        effect.operational
            && !effect.suppressed()
            && effect
                .lifecycle
                .as_ref()
                .is_some_and(|rule| rule.prevent_healing)
    }))
}

pub(super) async fn end_on_damage(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    character: Uuid,
    state: &mut Value,
) -> Result<(usize, bool)> {
    let (ended, mut kept): (Vec<_>, Vec<_>) = decode_effects(state.get("effects"))?
        .into_iter()
        .partition(Effect::ends_on_damage);
    if ended.is_empty() {
        return Ok((0, false));
    }
    let outcome = lifecycle::on_end(
        tx,
        campaign,
        character,
        &mut kept,
        ended.iter().collect(),
        false,
    )
    .await?;
    state["effects"] = json!(kept);
    Ok((
        ended.len() + outcome.linked_reductions.len(),
        outcome.breaks_concentration,
    ))
}

pub(in crate::platform) fn automatic_save_failure(state: &Value, key: &str) -> Result<bool> {
    if !matches!(key, "saving-throw.str" | "saving-throw.dex") {
        return Ok(false);
    }
    Ok(decode_effects(state.get("effects"))?
        .iter()
        .filter_map(Effect::rule)
        .filter_map(QualifiedRule::condition)
        .any(|condition| {
            matches!(
                condition,
                Condition::Paralyzed
                    | Condition::Petrified
                    | Condition::Stunned
                    | Condition::Unconscious
            )
        }))
}

pub(in crate::platform) fn roll_condition_modes(state: &Value, key: &str) -> Result<(bool, bool)> {
    Ok(condition_modes(&decode_effects(state.get("effects"))?, key))
}

fn condition_modes(effects: &[Effect], key: &str) -> (bool, bool) {
    let mut advantage = false;
    let mut disadvantage = false;
    for (operation, _) in effects
        .iter()
        .flat_map(|effect| {
            effect
                .rule()
                .into_iter()
                .flat_map(QualifiedRule::modifiers)
                .copied()
                .chain(effect.lifecycle_defenses())
                .chain(
                    effect
                        .modifiers()
                        .filter(|modifier| matches!(modifier, Modifier::TypedHit { .. })),
                )
        })
        .filter_map(|modifier| modifier.stat_adjustment(key))
        .chain(exhaustion::active(effects).and_then(|value| value.adjust(key)))
    {
        advantage |= operation == ModifierOperation::Advantage;
        disadvantage |= operation == ModifierOperation::Disadvantage;
    }
    (advantage, disadvantage)
}

#[cfg(test)]
#[test]
fn haste_save_advantage_requires_an_eligible_source_and_dexterity() {
    let active = |version, revision, entry| {
        json!({"effects":[{"id":Uuid::new_v4(),"operational":true,"reference":{
            "packId":"official.phb-2024","packVersion":version,
            "entryId":entry,"revision":revision
        }}]})
    };
    let haste = "spell.phb-2024.n-3-haste";
    for (version, revision) in [
        ("1.6.0-alpha.7", 11),
        ("1.6.0-alpha.10.consolidated.1", 14),
        ("1.6.0-alpha.11.consolidated.1", 15),
        ("1.6.0-alpha.12.consolidated.1", 16),
        ("1.6.0-alpha.13.consolidated.1", 17),
    ] {
        let exact = active(version, revision, haste);
        assert_eq!(
            roll_condition_modes(&exact, "saving-throw.dex").unwrap(),
            (true, false)
        );
        for key in ["saving-throw.wis", "check.ability.dex"] {
            assert_eq!(roll_condition_modes(&exact, key).unwrap(), (false, false));
        }
        let mut other_pack = exact.clone();
        other_pack["effects"][0]["reference"]["packId"] = json!("homebrew.fixture");
        assert_eq!(
            roll_condition_modes(&other_pack, "saving-throw.dex").unwrap(),
            (false, false)
        );
        for unqualified in [
            active(version, revision - 1, haste),
            active(version, revision, "spell.phb-2024.haste-lookalike"),
            active("1.6.0-alpha.10", revision, haste),
            active("1.6.0-alpha.14.consolidated.1", revision, haste),
        ] {
            assert_eq!(
                roll_condition_modes(&unqualified, "saving-throw.dex").unwrap(),
                (false, false)
            );
        }
    }
}

#[cfg(test)]
#[test]
fn typed_defenses_require_unique_valid_traits_and_respect_suppression() {
    for data in [
        json!({"version":1,"savingThrowAdvantages":["int","int"]}),
        json!({"version":1,"savingThrowAdvantages":["all"]}),
        json!({"version":1,"damageResistances":["psychic","psychic"]}),
        json!({"version":1,"damageResistances":["generic"]}),
    ] {
        assert!(lifecycle::definition(data).is_err());
    }
    let rule = json!({"version":1,"damageResistances":["psychic"],
        "savingThrowAdvantages":["int","wis","cha"]});
    let effect = json!({"id":Uuid::new_v4(),"operational":true,"lifecycle":rule});
    let state = json!({"effects":[effect]});
    assert_eq!(
        roll_condition_modes(&state, "saving-throw.int").unwrap(),
        (true, false)
    );
    assert_eq!(
        roll_condition_modes(&state, "ability.int.modifier").unwrap(),
        (false, false)
    );
    assert_eq!(damage_defenses(state.get("effects")).unwrap().len(), 1);
    let mut suppressed = state.clone();
    suppressed["effects"][0]["suppressedBy"] = json!([Uuid::new_v4()]);
    assert_eq!(
        roll_condition_modes(&suppressed, "saving-throw.int").unwrap(),
        (false, false)
    );
    assert!(
        damage_defenses(suppressed.get("effects"))
            .unwrap()
            .is_empty()
    );
}

pub(super) fn concentration_incapacitated(state: &Value) -> Result<bool> {
    Ok(decode_effects(state.get("effects"))?
        .iter()
        .filter_map(Effect::rule)
        .filter_map(QualifiedRule::condition)
        .any(Condition::prevents_actions))
}

pub(super) fn is_unconscious(state: &Value) -> Result<bool> {
    Ok(decode_effects(state.get("effects"))?
        .iter()
        .filter_map(Effect::rule)
        .filter_map(QualifiedRule::condition)
        .any(|condition| condition == Condition::Unconscious))
}

/// Ability modifiers feed other calculations. Use a separate check key
/// when applying penalties that modify the roll and leave the ability intact.
pub(in crate::platform) fn ability_check_effects(state: &Value, key: &str) -> Result<(f64, bool)> {
    let effects = decode_effects(state.get("effects"))?;
    let key = format!("check.{key}");
    let active_exhaustion = exhaustion::active_with_effect(&effects);
    let mut bonus = 0.0;
    let mut disadvantage = false;
    for effect in &effects {
        let changes = effect
            .rule()
            .into_iter()
            .flat_map(QualifiedRule::modifiers)
            .copied()
            .filter_map(|modifier| modifier.stat_adjustment(&key))
            .chain(
                active_exhaustion
                    .filter(|(id, _)| *id == effect.id)
                    .and_then(|(_, exhaustion)| exhaustion.adjust(&key)),
            );
        for (operation, value) in changes {
            match operation {
                ModifierOperation::Add => bonus += value,
                ModifierOperation::Disadvantage => disadvantage = true,
                _ => {}
            }
        }
    }
    Ok((bonus, disadvantage))
}

pub(super) fn entry_suppressed(row: &Value) -> Result<bool> {
    let effect: Effect = serde_json::from_value(row.clone()).map_err(|_| Problem::internal())?;
    Ok(effect.suppressed())
}

pub(in crate::platform) fn apply_statistics(
    statistics: &mut RuntimeStatistics,
    state: &Value,
    pins: &[SheetReference],
) -> Result<()> {
    super::transformation::apply_statistics(statistics, state)?;
    if super::transformation::object::is_effective(state) {
        return Ok(());
    }
    let effects = timed_items::for_projection(state)?;
    if effects.is_empty() {
        return Ok(());
    }
    if effects.iter().any(|effect| {
        effect
            .modifiers()
            .any(|modifier| matches!(modifier, Modifier::Fly { .. }))
    }) {
        statistics
            .values
            .entry("movement.fly".into())
            .or_insert_with(|| grimoria_compendium::builder::DerivedValue {
                base: 0.0,
                value: 0.0,
                unit: Some("feet".to_owned()),
                contributions: Vec::new(),
                override_value: None,
            });
    }

    let evaluated = declarative::evaluate(&effects, statistics)?;
    let active_exhaustion = exhaustion::active_with_effect(&effects);
    if active_exhaustion.is_some()
        || effects.iter().any(|effect| {
            effect
                .rule()
                .into_iter()
                .flat_map(QualifiedRule::modifiers)
                .any(|modifier| modifier.stat_adjustment("roll.attack").is_some())
        })
    {
        statistics
            .values
            .entry("roll.attack".into())
            .or_insert_with(|| grimoria_compendium::builder::DerivedValue {
                base: 0.0,
                value: 0.0,
                unit: None,
                contributions: Vec::new(),
                override_value: None,
            });
    }
    for (key, value) in &mut statistics.values {
        if key == "hp.maximum" {
            rest_reduction::adjust_maximum(value, &effects, pins);
        }
        let mut caps = Vec::new();
        let mut floors = Vec::new();
        let mut factors = Vec::new();
        let mut typed_hit_speed = false;
        for (effect, (rule, rows)) in effects.iter().zip(&evaluated) {
            let pin = effect.visible_reference(pins);
            let adjustments = effect
                .modifiers()
                .chain(
                    rule.iter()
                        .copied()
                        .flat_map(QualifiedRule::modifiers)
                        .copied(),
                )
                .filter_map(|m| {
                    if key.starts_with("movement.")
                        && m == (Modifier::TypedHit {
                            consequence: typed_hit::Consequence::ReduceSpeed,
                        })
                        && std::mem::replace(&mut typed_hit_speed, true)
                    {
                        return None;
                    }
                    m.stat_adjustment(key)
                })
                .chain(rows.iter().filter_map(|r| r.adjustment(key)))
                .chain(
                    active_exhaustion
                        .filter(|(id, _)| *id == effect.id)
                        .and_then(|(_, exhaustion)| exhaustion.adjust(key)),
                )
                .chain(
                    (!effect.suppressed()
                        && effect.restrict_movement_and_actions
                        && key.starts_with("movement."))
                    .then_some((ModifierOperation::Maximum, 0.0)),
                );
            for (operation, amount) in adjustments {
                let change = Contribution {
                    source: pin.and(effect.reference.as_ref()).cloned(),
                    level: None,
                    operation,
                    amount,
                    description: effect.title(pin),
                    applied: true,
                };
                if operation == ModifierOperation::Maximum {
                    // Speed caps apply after speed bonuses regardless of application order.
                    caps.push((change, pin.is_none() && effect.reference.is_some()));
                } else if operation == ModifierOperation::Minimum {
                    floors.push((change, pin.is_none() && effect.reference.is_some()));
                } else if operation == ModifierOperation::Multiply {
                    factors.push((change, pin.is_none() && effect.reference.is_some()));
                } else {
                    value.apply_runtime_contribution(change);
                    if pin.is_none() && effect.reference.is_some() {
                        value.contributions.pop();
                    }
                }
            }
        }
        for (change, hidden) in factors.into_iter().chain(floors).chain(caps) {
            value.apply_runtime_contribution(change);
            if hidden {
                value.contributions.pop();
            }
        }
        if active_exhaustion.is_some_and(|(_, exhaustion)| exhaustion.rounds_down(key))
            && value.override_value.is_none()
        {
            value.value = value
                .value
                .floor()
                .max(if key == "hp.maximum" { 1.0 } else { 0.0 });
        }
        if key.starts_with("movement.") && value.value < 0.0 && value.override_value.is_none() {
            value.apply_runtime_contribution(Contribution {
                source: None,
                level: None,
                operation: ModifierOperation::Minimum,
                amount: 0.0,
                description: "Velocità minima".into(),
                applied: true,
            });
        }
    }
    Ok(())
}

#[derive(sqlx::FromRow)]
struct Sheet {
    revision: i32,
    account_id: Uuid,
    state: Value,
    active: bool,
    playable: bool,
}

async fn load(
    tx: &mut Tx<'_>,
    actor: &GameActor,
    campaign: Uuid,
    character: Uuid,
    write: bool,
) -> Result<Sheet> {
    require_module_tx(tx, campaign, "character-builder").await?;
    let sql = "SELECT s.revision, s.account_id, s.state,
            c.status='active' AS active, c.status='active' AND COALESCE(l.death_state='alive',true) AS playable
         FROM grimoria.character_sheets s
         JOIN grimoria.characters c ON (c.campaign_id,c.id)=(s.campaign_id,s.character_id)
         LEFT JOIN grimoria.character_sheet_lifecycle l ON l.character_id=c.id
         WHERE s.campaign_id=$1 AND c.id=$2 AND ($3 OR s.account_id=$4)";
    let lock = if write {
        " FOR UPDATE OF c,s"
    } else {
        " FOR SHARE OF c,s"
    };
    sqlx::query_as(sqlx::AssertSqlSafe(format!("{sql}{lock}")))
        .bind(campaign)
        .bind(character)
        .bind(actor.is_dm)
        .bind(actor.account_id)
        .fetch_optional(&mut **tx)
        .await?
        .ok_or_else(Problem::missing)
}

async fn view(
    State(pool): State<PgPool>,
    Path((campaign, character)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
) -> Result<Json<Value>> {
    let (mut tx, actor) = begin_mechanics(&pool, &headers, campaign).await?;
    let sheet = load(&mut tx, &actor, campaign, character, false).await?;
    let effects = timed_items::for_projection(&sheet.state)?;
    let concentration_id = concentration::current(&mut tx, campaign, character).await?;
    let references =
        if concentration_id.is_some() || effects.iter().any(|effect| effect.reference.is_some()) {
            sheet_references(&mut tx, campaign, actor.account_id, actor.is_dm, character).await?
        } else {
            Vec::new()
        };
    let session_id = live_session(&mut tx, campaign).await?;
    let concentration_targets = if actor.is_dm {
        concentration::targets(&mut tx, campaign).await?
    } else {
        Vec::new()
    };
    let exhaustion_sources = if actor.is_dm {
        exhaustion_sources(&mut tx, campaign, actor.account_id).await?
    } else {
        Vec::new()
    };
    let turn_saves = if actor.is_dm
        && !super::transformation::object::is_effective(&sheet.state)
        && effects.iter().any(|effect| {
            effect
                .lifecycle
                .as_ref()
                .is_some_and(|rule| rule.end_on_save.is_some())
        }) {
        crate::platform::combat::effect_saves::available_character(&mut tx, campaign, character)
            .await?
    } else {
        None
    };
    let concentration = if concentration_id.is_some() {
        let target = super::policy::CharacterAccess {
            id: character,
            account_id: sheet.account_id,
            active: sheet.active,
            alive: sheet.playable,
        };
        let can_end = super::policy::effective(&mut tx, campaign, &actor, &target)
            .await?
            .runtime[&super::policy::RuntimeAction::EndAbility];
        let mut current =
            concentration::projection(&mut tx, campaign, character, &references, can_end).await?;
        if actor.is_dm
            && sheet.playable
            && let Some(id) = concentration_id
            && let Some(window) =
                concentration::form_completion(&mut tx, campaign, character, id).await?
        {
            current["formCompletion"] = window;
        }
        current
    } else {
        Value::Null
    };
    let can_request_concentration_check = actor.is_dm
        && sheet.playable
        && concentration_id.is_some()
        && crate::platform::options::module_available_tx(&mut tx, campaign, "rtdungeon").await?;
    let form_exit = if let Some(effect) = super::transformation::bonus_exit(&sheet.state)?
        && session_id.is_some()
        && sheet.playable
        && !activation_incapacitated(&sheet.state)?
    {
        let target = super::policy::CharacterAccess {
            id: character,
            account_id: sheet.account_id,
            active: sheet.active,
            alive: sheet.playable,
        };
        if super::policy::effective(&mut tx, campaign, &actor, &target)
            .await?
            .runtime[&super::policy::RuntimeAction::EndAbility]
        {
            let combat = AbilityCombat::read(&mut tx, campaign, character, &actor, false).await?;
            let available = if let Some(combat) = &combat {
                combat.bonus_available(&mut tx, campaign, &actor).await?
            } else {
                true
            };
            Some(
                json!({"effectId":effect,"expectedTurn":combat.as_ref().map(AbilityCombat::turn),
                "available":available}),
            )
        } else {
            None
        }
    } else {
        None
    };
    let mut active_rules = BTreeSet::new();
    let mut response = json!({
        "revision":sheet.revision,
        "membershipEpoch":actor.membership_epoch,
        "sessionId":session_id,
        "canManage":actor.is_dm && (sheet.playable || (sheet.active && exhaustion::level(&sheet.state)? == Some(6))),
        "canRequestConcentrationCheck":can_request_concentration_check,
        "canResolveExhaustion":actor.is_dm && exhaustion::active(&effects).is_some_and(|value|value.has_locked_cause()),
        "concentration":concentration,
        "transformation":super::transformation::Active::read(sheet.state.get("transformation"))?
            .map(|form| form.view(&references)),
        "concentrationTargets":concentration_targets,
        "magicBlocked":suppression::blocks_casting(&sheet.state)?,
        "magicActionBlocked":suppression::blocks_magic_action(&sheet.state)?,
        "exhaustionSources":exhaustion_sources,
        "effects":effects.iter().map(|effect| {
            let mut view = effect.view(&references, &mut active_rules, false);
            if actor.is_dm && effect.visible_reference(&references).is_some()
                && effect.lifecycle.as_ref().and_then(lifecycle::Lifecycle::area_consequences).is_some()
            {
                view["wholeTargetInside"] = json!(effect.whole_target_inside);
            }
            if actor.is_dm {
                view["suppressible"] = json!(effect.operational && effect.exhaustion.is_none() && !effect.suppression_source);
                if effect.antimagic_area_immune {
                    view["antimagicAreaImmune"] = json!(true);
                }
                view["suppressingSources"] = json!(effect.suppressed_by);
            }
            if actor.is_dm && !effect.suppressed() && let Some(save) = effect.lifecycle.as_ref().and_then(|rule| rule.end_on_save) {
                view["endOnSave"] = json!(save);
                let window = turn_saves.as_ref().and_then(|windows| windows.iter()
                    .find_map(|(id, window)| (*id == effect.id).then_some(*window)));
                view["endOnSave"]["available"] = json!(turn_saves.is_none() || window.is_some());
                if let Some(window) = window {
                    view["endOnSave"]["opportunityId"] = json!(window);
                }
            }
            if let Some(id) = effect.concentration_id {
                view["dependsOnConcentration"] = json!(true);
                if actor.is_dm {
                    view["concentrationId"] = json!(id);
                }
            }
            view
        }).collect::<Vec<_>>(),
    });
    if let Some(exit) = form_exit {
        response["formExit"] = exit;
    }
    if actor.is_dm && sheet.playable {
        let sources = suppression::source_views(&mut tx, campaign, &actor).await?;
        if !sources.is_empty() {
            let presence = suppression::Presence::read(&sheet.state)?;
            let mut items = Vec::new();
            for item in super::inventory::items(&mut tx, campaign, character).await? {
                if suppression::magical_item(&item.definition) {
                    let item_view =
                        super::inventory::view_item(&mut tx, campaign, &actor, &item).await?;
                    items.push(json!({"id":item.id, "name":item_view["name"],
                        "sources":presence.items.get(&item.id)}));
                }
            }
            response["suppressionSources"] = json!(sources);
            response["suppressingZones"] =
                json!(presence.character.into_keys().collect::<Vec<_>>());
            response["suppressibleItems"] = json!(items);
        }
    }
    tx.commit().await?;
    Ok(Json(response))
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct EffectInput {
    name: String,
    description: String,
    reference: Option<EntryRef>,
    concentration: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    concentration_id: Option<Uuid>,
    modifiers: Vec<Modifier>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    condition: Option<Condition>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    exhaustion_level: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    whole_target_inside: Option<bool>,
}

impl EffectInput {
    fn effect(self, id: Uuid) -> Result<Effect> {
        let name = self.name.trim().to_owned();
        let description = self.description.trim().to_owned();
        let duplicate = self.modifiers.iter().enumerate().any(|(index, modifier)| {
            self.modifiers[..index].iter().any(|other| {
                other == modifier
                    || (std::mem::discriminant(other) == std::mem::discriminant(modifier)
                        && modifier.damage_defense().is_none())
            })
        });
        if (name.is_empty() && self.reference.is_none() && self.condition.is_none())
            || name.chars().count() > 160
            || description.chars().count() > 8_000
            || duplicate
            || self
                .modifiers
                .iter()
                .any(|modifier| !modifier.valid_declaration())
        {
            return Err(Problem::bad(
                "Nome, descrizione o modificatori dell’effetto non validi.",
            ));
        }
        let exhaustion = self
            .exhaustion_level
            .map(|level| exhaustion::Exhaustion::declared(self.reference.as_ref(), level))
            .transpose()?;
        if self
            .modifiers
            .iter()
            .any(|modifier| matches!(modifier, Modifier::RestReduction { .. }))
            && (self.reference.is_none()
                || self.modifiers.len() != 1
                || self.concentration
                || self.concentration_id.is_some()
                || self.condition.is_some()
                || exhaustion.is_some())
        {
            return Err(Problem::bad(
                "Registra la riduzione con la sua fonte in un effetto autonomo.",
            ));
        }
        if exhaustion.is_some()
            && (self.concentration_id.is_some()
                || self.condition.is_some()
                || !self.modifiers.is_empty())
        {
            return Err(Problem::bad(
                "Registra gli altri effetti separatamente dall’Esaurimento.",
            ));
        }
        Ok(Effect {
            id,
            name,
            description,
            reference: self.reference,
            source_release_id: None,
            operational: true,
            concentration: self.concentration || self.concentration_id.is_some(),
            concentration_id: self.concentration_id,
            declared_modifiers: self.modifiers,
            summon_resistance: None,
            condition: self.condition,
            duration: None,
            item_control: None,
            timed_item: None,
            definition: None,
            exhaustion,
            lifecycle: None,
            physical_bonus_nonce: None,
            item_curse: None,
            restrict_movement_and_actions: false,
            forced_incapacitation: false,
            whole_target_inside: self.whole_target_inside.unwrap_or_default(),
            suppressed_by: BTreeSet::new(),
            suppression_source: false,
            antimagic_area_immune: false,
            cast_origin: None,
        })
    }
}

#[derive(Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
enum Operation {
    Apply {
        effect: EffectInput,
    },
    Correct {
        effect_id: Uuid,
        effect: EffectInput,
    },
    End {
        effect_id: Uuid,
    },
    EndForm {
        effect_id: Uuid,
        expected_turn: Option<AbilityTurn>,
        #[serde(default)]
        confirmed_at_table: bool,
    },
    CompleteFormConcentration {
        concentration_id: Uuid,
        maintained_rounds: u32,
        #[serde(default)]
        confirmed_at_table: bool,
    },
    SetSuppression {
        source_id: Uuid,
        target: suppression::Target,
        enabled: bool,
    },
    LiftItemCurse {
        effect_id: Uuid,
        reason: String,
    },
    RecordExhaustionCause {
        effect_id: Option<Uuid>,
        reference: Option<EntryRef>,
        exposure: exhaustion::Exposure,
        total: Option<i32>,
    },
    ResolveExhaustionCause {
        effect_id: Uuid,
        cause: exhaustion::Cause,
    },
    EndConcentration {
        concentration_id: Uuid,
    },
    ResumeConcentration {
        concentration_id: Uuid,
    },
    RequestConcentrationCheck {
        concentration_id: Uuid,
        dc: i32,
        circumstance: String,
    },
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Command {
    protocol_version: u32,
    command_id: Uuid,
    expected_revision: i32,
    #[serde(deserialize_with = "Deserialize::deserialize")]
    expected_session_id: Option<Uuid>,
    expected_membership_epoch: Uuid,
    operation: Operation,
}

async fn bind_source(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    owner: Uuid,
    character: Uuid,
    before: Option<&Effect>,
    after: &Effect,
) -> Result<()> {
    let Some(reference) = after.reference.as_ref() else {
        return Ok(());
    };
    let existing = before.is_some_and(|effect| effect.reference.as_ref() == Some(reference));
    if existing {
        return Ok(());
    }
    let release: Uuid = sqlx::query_scalar(
        "SELECT e.release_id FROM grimoria.campaign_catalog_entries e
         WHERE e.campaign_id=$1
           AND (e.pack_id,e.version,e.entry_id,e.revision)=($2,$3,$4,$5)
           AND e.kind IN ('spell','condition','feat','feature','trait','effect')
           AND NOT EXISTS (
               SELECT FROM grimoria.catalog_references p JOIN grimoria.catalog_releases r
                 ON r.id=p.release_id
               WHERE p.campaign_id=$1 AND p.character_id=$6
                 AND (r.pack_id,r.version,p.entry_id,p.revision)=($2,$3,$4,$5)
                 AND p.release_id<>e.release_id
           )",
    )
    .bind(campaign)
    .bind(&reference.pack_id)
    .bind(&reference.pack_version)
    .bind(&reference.entry_id)
    .bind(reference.revision)
    .bind(character)
    .fetch_optional(&mut **tx)
    .await?
    .ok_or_else(|| Problem::bad("Fonte dell’effetto non disponibile."))?;
    pin_reference(tx, campaign, owner, character, release, reference).await
}

async fn exhaustion_sources(tx: &mut Tx<'_>, campaign: Uuid, account: Uuid) -> Result<Vec<Value>> {
    let rows: Vec<(String, String, String, i32, String)> = sqlx::query_as(
        "SELECT e.pack_id,e.version,e.entry_id,e.revision,n.summary->>'name'
         FROM grimoria.campaign_catalog_entries e
         CROSS JOIN LATERAL grimoria.catalog_localized_entry(e.release_id,e.entry_id,
            COALESCE((SELECT language FROM grimoria.catalog_language_preferences WHERE account_id=$2),'it')) n
         WHERE e.campaign_id=$1 AND e.kind='condition' AND e.entry_id IN
              ('condition.phb-2014.condition-exhaustion','condition.phb-2024.condition-exhaustion')
         ORDER BY e.entry_id",
    )
    .bind(campaign)
    .bind(account)
    .fetch_all(&mut **tx)
    .await?;
    Ok(rows
        .into_iter()
        .filter_map(|(pack_id, pack_version, entry_id, revision, title)| {
            let reference = EntryRef {
                pack_id,
                pack_version,
                entry_id,
                revision,
            };
            exhaustion::edition(&reference)
                .map(|edition| json!({"reference":reference,"title":title,"edition":edition}))
        })
        .collect())
}

async fn command(
    State(pool): State<PgPool>,
    Path((campaign, character)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
    input: std::result::Result<Json<Command>, JsonRejection>,
) -> Result<Json<Value>> {
    let (mut tx, actor) = begin_mechanics(&pool, &headers, campaign).await?;
    let Json(input) = input.map_err(|_| Problem::bad("Comando effetti non valido."))?;
    if !actor.is_dm
        && !matches!(
            input.operation,
            Operation::EndConcentration { .. } | Operation::EndForm { .. }
        )
    {
        return Err(Problem::forbidden());
    }
    require_enrollment(&actor, input.expected_membership_epoch)?;
    concentration::lock(&mut tx, campaign).await?;
    if let Operation::CompleteFormConcentration {
        concentration_id, ..
    } = &input.operation
    {
        crate::platform::combat::lock_concentration_forms(&mut tx, campaign, *concentration_id)
            .await?;
    }
    let mut combat = if matches!(
        input.operation,
        Operation::ResumeConcentration { .. } | Operation::EndForm { .. }
    ) {
        AbilityCombat::read(&mut tx, campaign, character, &actor, true).await?
    } else {
        None
    };
    let sheet = load(&mut tx, &actor, campaign, character, true).await?;
    let fatal_exhaustion = exhaustion::level(&sheet.state)? == Some(6);
    let correcting_fatal = fatal_exhaustion
        && sheet.active
        && actor.is_dm
        && matches!(
            input.operation,
            Operation::Correct { .. } | Operation::End { .. }
        );
    let meta = CommandMeta {
        protocol_version: input.protocol_version,
        command_id: input.command_id,
    };
    if let Some(outcome) = reserve(
        &mut tx,
        campaign,
        &actor,
        &meta,
        "character.effects",
        &(character, &input),
    )
    .await?
    {
        tx.commit().await?;
        return Ok(Json(outcome));
    }
    if !sheet.playable
        && !correcting_fatal
        && !matches!(input.operation, Operation::ResolveExhaustionCause { .. })
    {
        return Err(Problem::forbidden());
    }
    let session_id = require_session(&mut tx, campaign, input.expected_session_id).await?;
    if input.expected_revision != sheet.revision {
        return Err(Problem::new(
            StatusCode::CONFLICT,
            "revision_conflict",
            "La scheda è cambiata. Aggiorna gli effetti e riprova.",
        ));
    }
    if let Operation::RequestConcentrationCheck {
        concentration_id,
        dc,
        ref circumstance,
    } = input.operation
    {
        require_module_tx(&mut tx, campaign, "rtdungeon").await?;
        let circumstance = circumstance.trim();
        if circumstance.is_empty() || circumstance.chars().count() > 400 {
            return Err(Problem::bad(
                "Descrivi la circostanza ambientale in massimo 400 caratteri.",
            ));
        }
        let roll = concentration::request_environment(
            &mut tx,
            &actor,
            concentration::Environment {
                campaign,
                character,
                session: session_id,
                command: meta.command_id,
                concentration: concentration_id,
                difficulty: dc,
            },
        )
        .await?;
        let event_id = record_event(&mut tx, campaign, &actor, GameEvent {
            kind: "narrative.roll.concentration_environment",
            session_id, character_id: Some(character), command_id: Some(meta.command_id),
            before: Value::Null,
            after: json!({"rollId":roll,"concentrationId":concentration_id,"dc":dc,"circumstance":circumstance}),
            disclosure: None,
        }).await?;
        let result = json!({"commandId":meta.command_id,"revision":sheet.revision,"eventId":event_id,"rollId":roll});
        complete(&mut tx, campaign, &actor, &meta, &result).await?;
        tx.commit().await?;
        return Ok(Json(result));
    }
    if let Operation::ResumeConcentration {
        concentration_id: id,
    } = input.operation
    {
        let combat = combat.as_ref().ok_or_else(|| {
            Problem::conflict("Avvia il combattimento per riprendere la concentrazione.")
        })?;
        concentration::resume(&mut tx, campaign, character, id, combat).await?;
        let event_id = record_event(
            &mut tx,
            campaign,
            &actor,
            GameEvent {
                kind: "character.concentration_resumed",
                session_id,
                character_id: Some(character),
                command_id: Some(meta.command_id),
                before: Value::Null,
                after: json!({"concentrationId":id}),
                disclosure: None,
            },
        )
        .await?;
        let result =
            json!({"commandId":meta.command_id,"revision":sheet.revision+1,"eventId":event_id});
        complete(&mut tx, campaign, &actor, &meta, &result).await?;
        tx.commit().await?;
        return Ok(Json(result));
    }
    if let Operation::EndConcentration {
        concentration_id: id,
    } = input.operation
    {
        let target = super::policy::CharacterAccess {
            id: character,
            account_id: sheet.account_id,
            active: sheet.active,
            alive: sheet.playable,
        };
        super::policy::authorize(
            &mut tx,
            campaign,
            &actor,
            &target,
            super::policy::Action::Runtime(super::policy::RuntimeAction::EndAbility),
            session_id,
        )
        .await?;
        let event_id = concentration::finish(
            &mut tx,
            &actor,
            concentration::End {
                campaign,
                character,
                id,
                session: session_id,
                command: meta.command_id,
                reason: "voluntary",
                bump_caster: true,
            },
        )
        .await?
        .ok_or_else(concentration::stale)?;
        let outcome =
            json!({"commandId":meta.command_id,"revision": sheet.revision + 1,"eventId": event_id});
        complete(&mut tx, campaign, &actor, &meta, &outcome).await?;
        tx.commit().await?;
        return Ok(Json(outcome));
    }
    if let Operation::CompleteFormConcentration {
        concentration_id,
        maintained_rounds,
        confirmed_at_table,
    } = input.operation
    {
        let (event, effect) = concentration::complete_form(
            &mut tx,
            &actor,
            concentration::End {
                campaign,
                character,
                id: concentration_id,
                session: session_id,
                command: meta.command_id,
                reason: "maintainedDuration",
                bump_caster: true,
            },
            maintained_rounds,
            confirmed_at_table,
        )
        .await?;
        let outcome = json!({"commandId":meta.command_id,"revision":sheet.revision+1,
            "eventId":event,"effectId":effect});
        complete(&mut tx, campaign, &actor, &meta, &outcome).await?;
        tx.commit().await?;
        return Ok(Json(outcome));
    }
    if let Operation::EndForm {
        effect_id,
        expected_turn,
        confirmed_at_table,
    } = &input.operation
    {
        let target = super::policy::CharacterAccess {
            id: character,
            account_id: sheet.account_id,
            active: sheet.active,
            alive: sheet.playable,
        };
        super::policy::authorize(
            &mut tx,
            campaign,
            &actor,
            &target,
            super::policy::Action::Runtime(super::policy::RuntimeAction::EndAbility),
            session_id,
        )
        .await?;
        if super::transformation::bonus_exit(&sheet.state)? != Some(*effect_id) {
            return Err(Problem::missing());
        }
        if activation_incapacitated(&sheet.state)?
            || combat.as_ref().map(AbilityCombat::turn) != *expected_turn
        {
            return Err(Problem::conflict(
                "Lo stato o il turno del destinatario è cambiato.",
            ));
        }
        if let Some(combat) = &mut combat {
            combat.spend_bonus(&mut tx, campaign, &actor).await?;
        } else if !confirmed_at_table {
            return Err(Problem::bad(
                "Conferma l’azione bonus del destinatario al tavolo.",
            ));
        }
    }
    if matches!(
        &input.operation,
        Operation::Apply { .. } | Operation::Correct { .. }
    ) && super::transformation::object::is_effective(&sheet.state)
    {
        return Err(Problem::conflict(
            "Questo effetto richiede un bersaglio creatura.",
        ));
    }
    let mut effects = decode_effects(sheet.state.get("effects"))?;
    let mut suppression_presence = None;
    let suppression_audit = match &input.operation {
        Operation::SetSuppression {
            source_id,
            target,
            enabled,
        } => {
            Some(json!({"sourceId":source_id,"target":target,"enabled":enabled,"_dmDetails":true}))
        }
        _ => None,
    };
    let curse_reason = match &input.operation {
        Operation::LiftItemCurse { reason, .. } => Some(reason.trim().to_owned()),
        _ => None,
    };
    let attribution = match &input.operation {
        Operation::RecordExhaustionCause {
            exposure, total, ..
        } => Some(json!({"exposure":exposure,"physicalTotal":total})),
        Operation::ResolveExhaustionCause { cause, .. } => Some(json!({"resolvedCause":cause})),
        _ => None,
    };
    let (kind, previous, mut next) = match input.operation {
        Operation::Apply { effect } => {
            let mut effect = effect.effect(Uuid::new_v4())?;
            declarative::hydrate(&mut tx, campaign, Some(character), None, &mut effect).await?;
            effects.push(effect.clone());
            ("character.effect_applied", None, Some(effect))
        }
        Operation::Correct { effect_id, effect } => {
            if super::transformation::Active::read(sheet.state.get("transformation"))?
                .is_some_and(|form| form.belongs_to(effect_id))
            {
                return Err(Problem::conflict(
                    "Termina la forma prima di modificare il suo effetto.",
                ));
            }
            let current = effects
                .iter_mut()
                .find(|row| row.id == effect_id)
                .ok_or_else(Problem::missing)?;
            item_curse::protect(current)?;
            if current.timed_item.is_some() {
                return Err(Problem::conflict(
                    "Il profilo di questo effetto appartiene all’esemplare che lo ha attivato.",
                ));
            }
            current.protect_summon_resistance()?;
            let area_attestation = effect.whole_target_inside;
            let mut effect = effect.effect(effect_id)?;
            if area_attestation.is_none() && effect.reference == current.reference {
                effect.whole_target_inside = current.whole_target_inside;
            }
            effect.duration = current.duration.clone();
            if effect.exhaustion.is_none() && effect.reference == current.reference {
                effect.exhaustion = current.exhaustion;
            }
            if let Some(previous) = current.exhaustion {
                if let Some(value) = &mut effect.exhaustion {
                    value.preserve_attribution(previous)?;
                } else if previous.view_causes().is_some() {
                    return Err(Problem::conflict(
                        "La correzione deve conservare i livelli attribuiti e la loro edizione.",
                    ));
                }
            }
            effect.concentration_id = effect.concentration_id.or(current.concentration_id);
            effect.concentration |= effect.concentration_id.is_some();
            effect.condition = effect.condition.or(current.condition);
            declarative::hydrate(
                &mut tx,
                campaign,
                Some(character),
                Some(current),
                &mut effect,
            )
            .await?;
            if current.suppressed() && effect.reference != current.reference {
                return Err(Problem::conflict(
                    "Rimuovi la soppressione prima di sostituire la fonte dell’effetto.",
                ));
            }
            effect.suppressed_by = current.suppressed_by.clone();
            let previous = std::mem::replace(current, effect.clone());
            ("character.effect_corrected", Some(previous), Some(effect))
        }
        Operation::End { effect_id } | Operation::EndForm { effect_id, .. } => {
            let index = effects
                .iter()
                .position(|row| row.id == effect_id)
                .ok_or_else(Problem::missing)?;
            item_curse::protect(&effects[index])?;
            effects[index].protect_summon_resistance()?;
            ("character.effect_ended", Some(effects.remove(index)), None)
        }
        Operation::SetSuppression {
            source_id,
            target,
            enabled,
        } => {
            let source = suppression::source(&mut tx, campaign, &actor, source_id).await?;
            let mut presence = suppression::Presence::read(&sheet.state)?;
            let (changed, previous, next) = match target {
                suppression::Target::Character => {
                    if source.caster == Some(character) {
                        return Err(Problem::bad(
                            "Il lanciatore occupa il centro della propria zona.",
                        ));
                    }
                    let changed = if enabled {
                        presence
                            .character
                            .insert(source.id, source.profile.0)
                            .is_none()
                    } else {
                        presence.character.remove(&source.id).is_some()
                    };
                    // Exiting the zone also lifts any particular intersections on this recipient.
                    let released = if enabled {
                        for effect in &mut effects {
                            suppression::link_recorded_spell(effect, source.id, source.profile.0);
                        }
                        false
                    } else {
                        effects.iter_mut().fold(false, |released, effect| {
                            effect.suppressed_by.remove(&source.id) || released
                        })
                    };
                    (changed || released, None, None)
                }
                suppression::Target::Item { item_id } => {
                    if enabled
                        && !super::inventory::items(&mut tx, campaign, character)
                            .await?
                            .iter()
                            .any(|item| {
                                item.id == item_id && suppression::magical_item(&item.definition)
                            })
                    {
                        return Err(Problem::missing());
                    }
                    let links = presence.items.entry(item_id).or_default();
                    let changed = suppression::update_links(links, source.id, enabled);
                    if links.is_empty() {
                        presence.items.remove(&item_id);
                    }
                    (changed, None, None)
                }
                suppression::Target::Effect {
                    effect_id,
                    origin,
                    intersection,
                } => {
                    let target = effects
                        .iter_mut()
                        .find(|row| row.id == effect_id)
                        .ok_or_else(Problem::missing)?;
                    let previous = target.clone();
                    let changed =
                        suppression::set_effect(target, &source, origin, intersection, enabled)?;
                    (changed, Some(previous), Some(target.clone()))
                }
            };
            if !changed {
                return Err(Problem::conflict(
                    "La posizione attestata coincide con quella già registrata.",
                ));
            }
            suppression_presence = Some(presence);
            ("character.effect_suppression_changed", previous, next)
        }
        Operation::LiftItemCurse {
            effect_id,
            ref reason,
        } => {
            if reason.trim().is_empty() || reason.chars().count() > 400 {
                return Err(Problem::bad("Motiva la rimozione della maledizione."));
            }
            let index = effects
                .iter()
                .position(|row| row.id == effect_id && row.item_curse.is_some())
                .ok_or_else(Problem::missing)?;
            (
                "character.item_curse_lifted",
                Some(effects.remove(index)),
                None,
            )
        }
        Operation::RecordExhaustionCause {
            effect_id,
            reference,
            exposure,
            total,
        } => {
            if exhaustion::has_cause_immunity(
                &mut tx,
                campaign,
                sheet.account_id,
                character,
                exposure.cause(),
            )
            .await?
            {
                return Err(Problem::new(
                    StatusCode::CONFLICT,
                    "exhaustion_cause_immune",
                    "Un privilegio acquisito impedisce di guadagnare Esaurimento da questa causa.",
                ));
            }
            let (previous, next) =
                exhaustion::record_cause(&mut effects, effect_id, reference, exposure, total)?;
            ("character.exhaustion_exposure_recorded", previous, next)
        }
        Operation::ResolveExhaustionCause { effect_id, cause } => {
            let (previous, next) = exhaustion::resolve_cause(&mut effects, effect_id, cause)?;
            ("character.exhaustion_cause_resolved", Some(previous), next)
        }
        Operation::EndConcentration { .. }
        | Operation::CompleteFormConcentration { .. }
        | Operation::ResumeConcentration { .. }
        | Operation::RequestConcentrationCheck { .. } => {
            unreachable!()
        }
    };
    if (correcting_fatal
        && previous
            .as_ref()
            .and_then(|effect| effect.exhaustion)
            .is_none())
        || effects
            .iter()
            .filter(|effect| effect.exhaustion.is_some())
            .count()
            > 1
    {
        return Err(Problem::conflict(
            "Correggi l’effetto di Esaurimento già presente.",
        ));
    }
    if suppression_presence.is_none()
        && let Some(next) = &mut next
    {
        if rest_reduction::hydrate(
            &mut tx,
            campaign,
            character,
            &effects,
            previous.as_ref(),
            next,
        )
        .await?
        {
            if next.condition.is_some()
                || next.concentration
                || next.lifecycle.is_some()
                || next.definition.is_some()
            {
                return Err(Problem::bad(
                    "Usa una fonte dedicata alla riduzione come effetto autonomo.",
                ));
            }
            let record = effects
                .iter_mut()
                .find(|row| row.id == next.id)
                .ok_or_else(Problem::internal)?;
            *record = next.clone();
            rest_reduction::validate_ability(&mut tx, character, &sheet.state, &effects, next)
                .await?;
        }
        if next.whole_target_inside && next.area_consequences().is_none() {
            return Err(Problem::bad(
                "La fonte non definisce conseguenze per un bersaglio interamente nell’area.",
            ));
        }
        if let Some(id) = next.concentration_id {
            if next
                .lifecycle
                .as_ref()
                .and_then(|rule| rule.end_on_rest)
                .is_some()
            {
                return Err(Problem::bad(
                    "Registra la condizione che termina al riposo senza collegarla alla concentrazione.",
                ));
            }
            let active: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT FROM grimoria.character_concentrations
                 WHERE campaign_id=$1 AND id=$2 AND ended_at IS NULL)",
            )
            .bind(campaign)
            .bind(id)
            .fetch_one(&mut *tx)
            .await?;
            if !active {
                return Err(concentration::stale());
            }
        }
        bind_source(
            &mut tx,
            campaign,
            sheet.account_id,
            character,
            previous.as_ref(),
            next,
        )
        .await?;
        require_unarmored(&mut tx, campaign, &actor, character, &sheet.state, next).await?;
    }
    let ended = declarative::end_incompatible(&mut effects);
    let linked = lifecycle::on_end(
        &mut tx,
        campaign,
        character,
        &mut effects,
        ended
            .iter()
            .chain(previous.iter().filter(|_| next.is_none()))
            .collect(),
        false,
    )
    .await?
    .linked_reductions;
    let presence_changed = suppression_presence.is_some();
    let was_object = super::transformation::object::is_effective(&sheet.state);
    let mut state = sheet.state;
    if let Some(presence) = suppression_presence {
        presence.store(&mut state);
    }
    state["effects"] = json!(effects);
    let had_exhaustion = previous
        .as_ref()
        .is_some_and(|effect| effect.exhaustion.is_some());
    let has_exhaustion = next
        .as_ref()
        .is_some_and(|effect| effect.exhaustion.is_some());
    let level = exhaustion::active(&effects).map(|value| value.level);
    if (had_exhaustion
        || has_exhaustion
        || previous
            .as_ref()
            .is_some_and(rest_reduction::affects_maximum)
        || next.as_ref().is_some_and(rest_reduction::affects_maximum))
        && state.get("hitPoints").is_some()
    {
        let points = exhaustion::hit_points(&state)?;
        if points.maximum == 0 && next.as_ref().is_some_and(rest_reduction::affects_maximum) {
            return Err(Problem::conflict(
                "Risolvi al tavolo l’esito di un massimo dei punti ferita pari a zero.",
            ));
        }
        state["hitPoints"]["current"] = json!(points.current);
    }
    let incapacitated = concentration_incapacitated(&state)?;
    super::transformation::reconcile_effects(&mut state, incapacitated)?;
    if level == Some(6) && !fatal_exhaustion {
        super::transformation::end_on_death(&mut state)?;
        sqlx::query(
            "INSERT INTO grimoria.character_sheet_lifecycle (character_id,death_state)
             VALUES($1,'pending') ON CONFLICT(character_id) DO UPDATE SET
             death_state='pending',stable=false,death_save_successes=0,death_save_failures=0",
        )
        .bind(character)
        .execute(&mut *tx)
        .await?;
    }
    let revision: i32 = sqlx::query_scalar(
        "UPDATE grimoria.character_sheets
         SET state=$3, revision=revision+1, updated_at=clock_timestamp()
         WHERE campaign_id=$1 AND character_id=$2 RETURNING revision",
    )
    .bind(campaign)
    .bind(character)
    .bind(DbJson(&state))
    .fetch_one(&mut *tx)
    .await?;
    if (level == Some(6)
        || effects.iter().any(|effect| {
            effect
                .rule()
                .and_then(QualifiedRule::condition)
                .is_some_and(Condition::prevents_actions)
        }))
        && let Some(id) = concentration::current(&mut tx, campaign, character).await?
    {
        concentration::finish(
            &mut tx,
            &actor,
            concentration::End {
                campaign,
                character,
                id,
                session: session_id,
                command: meta.command_id,
                reason: "incapacitated",
                bump_caster: false,
            },
        )
        .await?;
    }
    let snapshot = |effect: Option<&Effect>| {
        json!(effect.map(|effect| {
            let mut view = effect.event_snapshot();
            if let Some(attribution) = &attribution {
                view["exhaustionLevel"] = json!(effect.exhaustion.map(|value| value.level));
                view["exhaustionCauses"] = json!(
                    effect
                        .exhaustion
                        .and_then(exhaustion::Exhaustion::view_causes)
                );
                view["attribution"] = attribution.clone();
            }
            view
        }))
    };
    let event_id = record_event(
        &mut tx,
        campaign,
        &actor,
        GameEvent {
            kind,
            session_id,
            character_id: Some(character),
            command_id: Some(meta.command_id),
            before: snapshot(previous.as_ref()),
            after: if let Some(mut audit) = suppression_audit {
                audit["effect"] = snapshot(next.as_ref());
                audit
            } else if let Some(reason) = &curse_reason {
                json!({"reason":reason,"_dmDetails":true})
            } else if next.is_none() && attribution.is_some() {
                json!({"attribution":attribution,"exhaustionLevel":level})
            } else if !linked.is_empty() {
                let mut after = snapshot(next.as_ref());
                after["linkedReductionsEnded"] = json!(linked.len());
                after
            } else {
                snapshot(next.as_ref())
            },
            disclosure: None,
        },
    )
    .await?;
    let mut details = json!({"before":previous,"after":next,
        "endedEffectIds":ended.iter().map(|e|e.id).chain(linked.iter().copied()).collect::<Vec<_>>(),"gameEventId":event_id});
    if let Some(attribution) = attribution {
        details["attribution"] = attribution;
    }
    if let Some(reason) = curse_reason {
        details["reason"] = json!(reason);
    }
    append_history(
        &mut tx,
        campaign,
        character,
        revision,
        actor.account_id,
        kind,
        details,
    )
    .await?;
    let outcome = json!({"commandId":meta.command_id,"revision":revision,"eventId":event_id});
    complete(&mut tx, campaign, &actor, &meta, &outcome).await?;
    changed_for_character(
        &mut tx,
        campaign,
        sheet.account_id,
        "character.sheet_changed",
    )
    .await?;
    if presence_changed {
        changed_for_character(&mut tx, campaign, sheet.account_id, "inventory.changed").await?;
    }
    crate::platform::combat::notify_character_object_transition(
        &mut tx,
        campaign,
        character,
        was_object,
        super::transformation::object::is_effective(&state),
    )
    .await?;
    tx.commit().await?;
    Ok(Json(outcome))
}

pub(in crate::platform) fn stabilize_form(
    state: &mut Value,
    effects_field: &str,
    concentration: Uuid,
    instance: Uuid,
) -> Result<bool> {
    let mut effects = decode_effects(state.get(effects_field))?;
    let Some(effect) = effects
        .iter_mut()
        .find(|effect| effect.id == instance && effect.concentration_id == Some(concentration))
    else {
        return Ok(false);
    };
    if !super::transformation::stabilize(state, instance)? {
        return Ok(false);
    }
    effect.concentration = false;
    effect.concentration_id = None;
    effect.duration = None;
    state[effects_field] = json!(effects);
    Ok(true)
}

/// Remove only effects that point to this cast, and materialize their
/// qualified consequences before the source transaction commits.
pub(super) async fn remove_concentration_dependents(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    caster: Uuid,
    id: Uuid,
    bump_caster: bool,
    at_start: bool,
    was_suppression: bool,
) -> Result<Vec<(Uuid, Uuid, bool)>> {
    let affected: Vec<(Uuid, Uuid, Value)> = sqlx::query_as(
        "SELECT character_id,account_id,state FROM grimoria.character_sheets
         WHERE campaign_id=$1 AND (
             state->'effects' @> jsonb_build_array(jsonb_build_object('concentrationId',$2::text))
             OR ($3 AND (state->'effects' @> jsonb_build_array(jsonb_build_object('suppressedBy',jsonb_build_array($2::text)))
                 OR state#>'{magicSuppression,character}' ? $2::text
                 OR EXISTS (SELECT FROM jsonb_each(COALESCE(state#>'{magicSuppression,items}','{}')) i WHERE i.value ? $2::text))))
         ORDER BY character_id FOR UPDATE",
    )
    .bind(campaign)
    .bind(id)
    .bind(was_suppression)
    .fetch_all(&mut **tx)
    .await?;
    let mut modified = Vec::with_capacity(affected.len());
    for (character, owner, mut state) in affected {
        let was_object = super::transformation::object::is_effective(&state);
        let (ended, mut effects): (Vec<_>, Vec<_>) = decode_effects(state.get("effects"))?
            .into_iter()
            .partition(|effect| effect.concentration_id == Some(id));
        let breaks_concentration = lifecycle::on_end(
            tx,
            campaign,
            character,
            &mut effects,
            ended.iter().collect(),
            at_start,
        )
        .await?
        .breaks_concentration;
        let mut reenabled_incapacitation = false;
        if was_suppression {
            let mut presence = suppression::Presence::read(&state)?;
            let gear_affected = presence.character.contains_key(&id)
                || presence.items.values().any(|links| links.contains(&id));
            presence.remove(id);
            presence.store(&mut state);
            for effect in &mut effects {
                if effect.suppressed_by.remove(&id) {
                    reenabled_incapacitation |= effect
                        .rule()
                        .and_then(QualifiedRule::condition)
                        .is_some_and(Condition::prevents_actions);
                }
            }
            if gear_affected {
                changed_for_character(tx, campaign, owner, "inventory.changed").await?;
            }
        }
        state["effects"] = json!(effects);
        super::transformation::reconcile_effects(&mut state, breaks_concentration)?;
        sqlx::query(
            "UPDATE grimoria.character_sheets
             SET state=$3, revision=revision+$4, updated_at=clock_timestamp()
             WHERE campaign_id=$1 AND character_id=$2",
        )
        .bind(campaign)
        .bind(character)
        .bind(DbJson(&state))
        .bind(i32::from(character != caster || bump_caster))
        .execute(&mut **tx)
        .await?;
        crate::platform::combat::notify_character_object_transition(
            tx,
            campaign,
            character,
            was_object,
            super::transformation::object::is_effective(&state),
        )
        .await?;
        modified.push((
            character,
            owner,
            breaks_concentration || reenabled_incapacitation,
        ));
    }
    Ok(modified)
}

pub(in crate::platform) async fn retire_creature_concentration_dependents(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    session: Uuid,
    actor: &GameActor,
    command: Uuid,
    id: Uuid,
    at_start: bool,
) -> Result<()> {
    let affected =
        remove_concentration_dependents(tx, campaign, Uuid::nil(), id, true, at_start, false)
            .await?;
    for (character, owner, incapacitated) in affected {
        if incapacitated && let Some(id) = concentration::current(tx, campaign, character).await? {
            concentration::finish(
                tx,
                actor,
                concentration::End {
                    campaign,
                    character,
                    id,
                    session: Some(session),
                    command,
                    reason: "incapacitated",
                    bump_caster: false,
                },
            )
            .await?;
        }
        changed_for_character(tx, campaign, owner, "character.sheet_changed").await?;
    }
    Ok(())
}

async fn require_unarmored(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &GameActor,
    character: Uuid,
    state: &Value,
    effect: &Effect,
) -> Result<()> {
    use crate::platform::game::equipment;
    let Some(definition) = &effect.lifecycle else {
        return Ok(());
    };
    if !definition.requires_unarmored() {
        return Ok(());
    }
    let build: Value = sqlx::query_scalar(
        "SELECT build FROM grimoria.character_sheets WHERE campaign_id=$1 AND character_id=$2",
    )
    .bind(campaign)
    .bind(character)
    .fetch_one(&mut **tx)
    .await?;
    let pins = sheet_references(tx, campaign, actor.account_id, actor.is_dm, character).await?;
    let inventory = equipment::sheet_items(tx, campaign, character).await?;
    let (_, items) = equipment::combat_items(
        tx, campaign, actor, character, state, &build, &pins, &inventory,
    )
    .await?;
    if items.iter().any(|item| item.worn_armor()) {
        return Err(Problem::conflict(
            "L’effetto richiede un bersaglio senza armatura indossata.",
        ));
    }
    Ok(())
}

pub(in crate::platform) fn cast_source_operational(source: &EntryRef, data: &Value) -> bool {
    data.pointer("/rules/trigger")
        .is_some_and(|trigger| trigger == "effectApplied")
        || data.get("effectLifecycle").is_some()
        || data.get("transformation").is_some()
        || item_curse::removes(source, data)
        || QualifiedRule::for_reference(source).is_some()
}

pub(in crate::platform) struct CastEffect<'a> {
    pub campaign: Uuid,
    pub character: Uuid,
    pub source: &'a EntryRef,
    pub release: Uuid,
    pub session: Uuid,
    pub command: Uuid,
    pub duration: Option<timing::Duration>,
    pub concentration: Option<Uuid>,
    pub whole_target_inside: bool,
}

pub(in crate::platform) struct CatalogEffect<'a> {
    pub source: &'a EntryRef,
    pub release: Uuid,
    pub instance: Uuid,
    pub concentration: Option<Uuid>,
    pub duration: Option<Duration>,
    pub whole_target_inside: bool,
    pub willing_attested: bool,
}

fn require_willing_attestation(required: bool, attested: bool) -> Result<()> {
    if required && !attested {
        return Err(Problem::conflict(
            "Applica l’effetto dal lancio e attesta il consenso del destinatario.",
        ));
    }
    Ok(())
}

pub(in crate::platform) async fn require_effect_without_recipient_consent(
    tx: &mut Tx<'_>,
    release: Uuid,
    source: &EntryRef,
) -> Result<()> {
    let required = sqlx::query_scalar(
        "SELECT COALESCE(entry#>>'{data,castEffectWindow,on}' = 'willing',false)
         FROM grimoria.catalog_entry_details
         WHERE (release_id,pack_id,version,entry_id,revision)=($1,$2,$3,$4,$5)",
    )
    .bind(release)
    .bind(&source.pack_id)
    .bind(&source.pack_version)
    .bind(&source.entry_id)
    .bind(source.revision)
    .fetch_one(&mut **tx)
    .await?;
    require_willing_attestation(required, false)
}

async fn exact_effect(
    tx: &mut Tx<'_>,
    entry: CatalogEffect<'_>,
    has_form: bool,
    summon_resistance: Option<DamageType>,
    cast_outcome_attested: bool,
) -> Result<Effect> {
    let (
        data,
        lifecycle_data,
        suppression_source,
        antimagic_area_immune,
        transformation,
        requires_consent,
        cast_window,
    ): (
        Option<Value>,
        Option<Value>,
        bool,
        bool,
        bool,
        bool,
        Option<Value>,
    ) = sqlx::query_as(
        "SELECT e.entry#>'{data,rules}', e.entry#>'{data,effectLifecycle}',
                e.entry#>'{data,magicSuppression}' IS NOT NULL,
                COALESCE(e.entry#>'{data,antimagicAreaImmune}' = 'true'::jsonb,false),
                e.entry#>'{data,transformation}' IS NOT NULL,
                COALESCE(e.entry#>>'{data,castEffectWindow,on}' = 'willing',false),
                e.entry#>'{data,castEffectWindow}'
         FROM grimoria.catalog_entry_details e
         WHERE (e.release_id,e.pack_id,e.version,e.entry_id,e.revision)=($1,$2,$3,$4,$5)",
    )
    .bind(entry.release)
    .bind(&entry.source.pack_id)
    .bind(&entry.source.pack_version)
    .bind(&entry.source.entry_id)
    .bind(entry.source.revision)
    .fetch_one(&mut **tx)
    .await?;
    if summon_resistance.is_none() {
        require_willing_attestation(requires_consent, entry.willing_attested)?;
    }
    if summon_resistance.is_none() && transformation != has_form {
        return Err(Problem::conflict(
            "L’effetto richiede il profilo della sua trasformazione.",
        ));
    }
    let (definition, lifecycle) = if summon_resistance.is_some() {
        (None, None)
    } else {
        (
            data.map(declarative::applied_definition).transpose()?,
            lifecycle_data.map(lifecycle::definition).transpose()?,
        )
    };
    if let Some(window) = cast_window
        && lifecycle
            .as_ref()
            .is_some_and(lifecycle::Lifecycle::has_next_physical_bonus)
    {
        if !cast_outcome_attested {
            return Err(Problem::conflict(
                "Questo percorso non può applicare i dadi monouso di questo lancio.",
            ));
        }
        if (window.get("until").is_some() || window.get("rounds").is_some())
            && entry.duration.is_none()
        {
            return Err(Problem::conflict(
                "Il lancio deve stabilire la durata dei dadi fisici monouso.",
            ));
        }
    }
    let physical_bonus_nonce = lifecycle
        .as_ref()
        .is_some_and(lifecycle::Lifecycle::has_next_physical_bonus)
        .then(Uuid::new_v4);
    let effect = Effect {
        id: entry.instance,
        name: String::new(),
        description: String::new(),
        reference: Some(entry.source.clone()),
        source_release_id: Some(entry.release),
        operational: true,
        concentration: entry.concentration.is_some(),
        concentration_id: entry.concentration,
        declared_modifiers: Vec::new(),
        summon_resistance,
        condition: None,
        duration: entry.duration,
        item_control: None,
        timed_item: None,
        definition,
        exhaustion: None,
        lifecycle,
        physical_bonus_nonce,
        item_curse: None,
        restrict_movement_and_actions: false,
        forced_incapacitation: false,
        whole_target_inside: entry.whole_target_inside,
        suppressed_by: BTreeSet::new(),
        suppression_source,
        antimagic_area_immune,
        cast_origin: None,
    };
    if effect.whole_target_inside && effect.area_consequences().is_none() {
        return Err(Problem::bad(
            "La fonte non definisce conseguenze per un bersaglio interamente nell’area.",
        ));
    }
    if effect.rule().is_none()
        && effect.definition.is_none()
        && effect.lifecycle.is_none()
        && !transformation
        && effect.summon_resistance.is_none()
    {
        return Err(Problem::conflict(
            "La fonte del lancio non contiene un effetto operativo.",
        ));
    }
    Ok(effect)
}

pub(in crate::platform) async fn apply_cast_effect(
    tx: &mut Tx<'_>,
    actor: &GameActor,
    cast: CastEffect<'_>,
) -> Result<()> {
    let instance = cast.command;
    apply_cast_effect_instance(tx, actor, cast, instance).await
}

pub(in crate::platform) async fn apply_cast_effect_instance(
    tx: &mut Tx<'_>,
    actor: &GameActor,
    cast: CastEffect<'_>,
    instance: Uuid,
) -> Result<()> {
    apply_cast_effect_to_instance(tx, actor, cast, instance, CastEffectOptions::default()).await
}

pub(in crate::platform) async fn apply_summon_resistance(
    tx: &mut Tx<'_>,
    actor: &GameActor,
    cast: CastEffect<'_>,
    instance: Uuid,
    damage_type: DamageType,
    origin: suppression::Origin,
) -> Result<()> {
    if cast.concentration.is_none() {
        return Err(Problem::internal());
    }
    apply_cast_effect_to_instance(
        tx,
        actor,
        cast,
        instance,
        CastEffectOptions {
            summon_resistance: Some(damage_type),
            origin: Some(origin),
            ..CastEffectOptions::default()
        },
    )
    .await
}

pub(in crate::platform::game) async fn attach_feature_transformation(
    tx: &mut Tx<'_>,
    state: &mut Value,
    catalog: CatalogEffect<'_>,
) -> Result<()> {
    let effect = exact_effect(tx, catalog, true, None, false).await?;
    let mut effects = decode_effects(state.get("effects"))?;
    effects.push(effect);
    state["effects"] = json!(effects);
    Ok(())
}

pub(in crate::platform) async fn apply_cast_effect_with_form(
    tx: &mut Tx<'_>,
    actor: &GameActor,
    cast: CastEffect<'_>,
    transformation: Option<(
        super::transformation::Definition,
        &super::transformation::Selection,
    )>,
    object_form: Option<(&super::transformation::object::Form<'_>, Option<f64>)>,
    origin: Option<suppression::Origin>,
    willing_attested: bool,
    cast_outcome_attested: bool,
) -> Result<()> {
    let instance = cast.command;
    apply_cast_effect_to_instance(
        tx,
        actor,
        cast,
        instance,
        CastEffectOptions {
            transformation,
            object_form,
            origin,
            willing_attested,
            cast_outcome_attested,
            ..CastEffectOptions::default()
        },
    )
    .await
}

pub(in crate::platform::game) async fn apply_item_cast_effect(
    tx: &mut Tx<'_>,
    actor: &GameActor,
    cast: CastEffect<'_>,
    instance: Uuid,
    item_control: Option<Uuid>,
) -> Result<()> {
    apply_cast_effect_to_instance(
        tx,
        actor,
        cast,
        instance,
        CastEffectOptions {
            item_control,
            ..CastEffectOptions::default()
        },
    )
    .await
}

#[derive(Default)]
struct CastEffectOptions<'a> {
    transformation: Option<(
        super::transformation::Definition,
        &'a super::transformation::Selection,
    )>,
    object_form: Option<(&'a super::transformation::object::Form<'a>, Option<f64>)>,
    item_control: Option<Uuid>,
    origin: Option<suppression::Origin>,
    summon_resistance: Option<DamageType>,
    willing_attested: bool,
    cast_outcome_attested: bool,
}

async fn apply_cast_effect_to_instance(
    tx: &mut Tx<'_>,
    actor: &GameActor,
    cast: CastEffect<'_>,
    instance: Uuid,
    options: CastEffectOptions<'_>,
) -> Result<()> {
    let (owner, mut state, revision): (Uuid, Value, i32) = sqlx::query_as(
        "SELECT account_id,state,revision FROM grimoria.character_sheets
         WHERE campaign_id=$1 AND character_id=$2 FOR UPDATE",
    )
    .bind(cast.campaign)
    .bind(cast.character)
    .fetch_one(&mut **tx)
    .await?;
    if options.summon_resistance.is_none()
        && item_curse::remove_with_cast(tx, actor, &cast, owner, &mut state, revision).await?
    {
        return Ok(());
    }
    let mut effect = exact_effect(
        tx,
        CatalogEffect {
            source: cast.source,
            release: cast.release,
            instance,
            concentration: cast.concentration,
            duration: cast.duration,
            whole_target_inside: cast.whole_target_inside,
            willing_attested: options.willing_attested,
        },
        options.transformation.is_some() || options.object_form.is_some(),
        options.summon_resistance,
        options.cast_outcome_attested,
    )
    .await?;
    effect.item_control = options.item_control;
    effect.cast_origin = options.origin;
    suppression::Presence::read(&state)?.suppress_recorded_spell(&mut effect);
    pin_reference(
        tx,
        cast.campaign,
        owner,
        cast.character,
        cast.release,
        cast.source,
    )
    .await?;
    require_unarmored(tx, cast.campaign, actor, cast.character, &state, &effect).await?;
    let mut effects = decode_effects(state.get("effects"))?;
    effects.push(effect.clone());
    state["effects"] = json!(effects);
    if let Some((definition, selected)) = options.transformation {
        super::transformation::start(
            tx,
            &mut state,
            super::transformation::Start {
                campaign: cast.campaign,
                character: cast.character,
                owner,
                effect: cast.command,
                definition,
                selected,
            },
        )
        .await?;
        super::transformation::reconcile_effects(&mut state, false)?;
    } else if let Some((form, size)) = options.object_form {
        super::transformation::object::start_character(&mut state, size, instance, form)?;
        super::transformation::reconcile_effects(&mut state, false)?;
    }
    let revision: i32 = sqlx::query_scalar(
        "UPDATE grimoria.character_sheets SET state=$3,revision=revision+$4,updated_at=clock_timestamp()
        WHERE campaign_id=$1 AND character_id=$2 RETURNING revision",
    )
    .bind(cast.campaign)
    .bind(cast.character)
    .bind(DbJson(&state))
    .bind(i32::from(options.summon_resistance.is_some()))
    .fetch_one(&mut **tx)
    .await?;
    if concentration_incapacitated(&state)?
        && let Some(id) = concentration::current(tx, cast.campaign, cast.character).await?
    {
        concentration::finish(
            tx,
            actor,
            concentration::End {
                campaign: cast.campaign,
                character: cast.character,
                id,
                session: Some(cast.session),
                command: cast.command,
                reason: "incapacitated",
                bump_caster: false,
            },
        )
        .await?;
    }
    let event_id = record_event(
        tx,
        cast.campaign,
        actor,
        GameEvent {
            kind: "character.effect_applied",
            session_id: Some(cast.session),
            character_id: Some(cast.character),
            command_id: Some(cast.command),
            before: Value::Null,
            after: effect.event_snapshot(),
            disclosure: None,
        },
    )
    .await?;
    append_history(
        tx,
        cast.campaign,
        cast.character,
        revision,
        actor.account_id,
        "character.effect_applied",
        json!({"after":effect,"gameEventId":event_id}),
    )
    .await?;
    if options.object_form.is_some() {
        crate::platform::combat::notify_character_object_transition(
            tx,
            cast.campaign,
            cast.character,
            false,
            super::transformation::object::is_effective(&state),
        )
        .await?;
    }
    changed_for_character(tx, cast.campaign, owner, "character.sheet_changed").await
}

pub(in crate::platform) async fn prune_item_control_effects(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    character: Uuid,
    state: &mut Value,
) -> Result<()> {
    let Some(rows) = state.get_mut("effects").and_then(Value::as_array_mut) else {
        return Ok(());
    };
    let items: Vec<_> = rows
        .iter()
        .filter_map(|row| {
            row["itemControl"]
                .as_str()
                .and_then(|id| Uuid::parse_str(id).ok())
        })
        .collect();
    if items.is_empty() {
        return Ok(());
    }
    let attached: Vec<Uuid> = sqlx::query_scalar("SELECT id FROM grimoria.inventory_items
        WHERE campaign_id=$1 AND character_id=$2 AND id=ANY($3) AND quantity=1 AND runtime @> '{\"attuned\":true}'")
        .bind(campaign).bind(character).bind(&items).fetch_all(&mut **tx).await?;
    rows.retain(|row| {
        row["itemControl"]
            .as_str()
            .and_then(|id| Uuid::parse_str(id).ok())
            .is_none_or(|id| attached.contains(&id))
    });
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub(in crate::platform::game) async fn end_item_cast(
    tx: &mut Tx<'_>,
    actor: &GameActor,
    campaign: Uuid,
    character: Uuid,
    session: Option<Uuid>,
    command: Uuid,
    cast: Uuid,
    at_boundary: bool,
) -> Result<()> {
    let Some(session) = session else {
        return Ok(());
    };
    let Some(mut sheet) = combat::sheets(tx, campaign, &[character], true, None)
        .await?
        .pop()
    else {
        return Ok(());
    };
    if !decode_effects(Some(&sheet.effects.value()))?
        .iter()
        .any(|effect| effect.id == cast)
    {
        return Ok(());
    }
    let change = sheet.effects.edit(combat::Edit::End(cast))?;
    sheet
        .effects
        .on_ended(
            tx,
            campaign,
            character,
            std::slice::from_ref(&change),
            at_boundary,
        )
        .await?;
    sheet
        .persist(tx, campaign, session, actor, Some(command), &[change])
        .await?;
    if sheet.effects.breaks_concentration()
        && let Some(id) = concentration::current(tx, campaign, character).await?
    {
        concentration::finish(
            tx,
            actor,
            concentration::End {
                campaign,
                character,
                id,
                session: Some(session),
                command,
                reason: "incapacitated",
                bump_caster: false,
            },
        )
        .await?;
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub(in crate::platform::game) async fn sync_item_cast_duration(
    tx: &mut Tx<'_>,
    actor: &GameActor,
    campaign: Uuid,
    character: Uuid,
    session: Uuid,
    command: Uuid,
    cast: Uuid,
    duration: Duration,
    kind: &'static str,
) -> Result<()> {
    let Some(mut sheet) = combat::sheets(tx, campaign, &[character], true, None)
        .await?
        .pop()
    else {
        return Ok(());
    };
    if let Some(change) = sheet.effects.set_item_cast_duration(cast, duration, kind) {
        sheet
            .persist(tx, campaign, session, actor, Some(command), &[change])
            .await?;
    }
    Ok(())
}
