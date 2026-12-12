//! Rules v1. All observations come from the authoritative domain applying the rule.
use crate::builder::{Ability, Target};
use crate::hit_points::{DamageType, HitPoints};
use serde::{Deserialize, Serialize};

pub mod timed_items;
pub mod typed_hit_feat;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum BonusActionCapability {
    #[serde(skip)]
    Attack,
    Dash,
    Disengage,
    Hide,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BonusActionOptions {
    version: u8,
    actions: Vec<BonusActionCapability>,
}

impl BonusActionOptions {
    pub fn into_actions(self) -> Result<Vec<BonusActionCapability>, &'static str> {
        let valid = self.version == 1
            && (1..=3).contains(&self.actions.len())
            && self.actions.iter().enumerate().all(|(index, action)| {
                *action != BonusActionCapability::Attack && !self.actions[..index].contains(action)
            });
        if !valid {
            return Err("Opzioni di azione bonus non valide.");
        }
        Ok(self.actions)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Truth {
    True,
    False,
    Unknown,
}

impl From<bool> for Truth {
    fn from(value: bool) -> Self {
        if value { Self::True } else { Self::False }
    }
}

pub trait Context {
    fn equipped_tag(&self, tag: &str) -> Truth;
    fn incapacitated(&self) -> Truth;
    fn ability_modifier(&self, ability: Ability) -> Option<i32>;
    fn hit_points(&self) -> Option<HitPoints> {
        None
    }
    fn item_state(&self, _state: ItemState) -> Truth {
        Truth::Unknown
    }
    fn attack_weapon_tag(&self, _tag: &str) -> Truth {
        Truth::Unknown
    }
    fn attack_with_source(&self) -> Truth {
        Truth::Unknown
    }
    fn incoming_attack_mode(&self) -> Option<AttackMode> {
        None
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum AttackMode {
    Melee,
    Ranged,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WeaponBonusAllocation {
    pub version: u8,
    pub total: u8,
    #[serde(default)]
    pub trigger: WeaponAllocationTrigger,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum WeaponAllocationTrigger {
    #[default]
    FirstAttackOnOwnTurn,
    AttackAction,
}

impl WeaponBonusAllocation {
    pub fn validate(self) -> Result<(), &'static str> {
        if self.version != 1 || !(1..=3).contains(&self.total) {
            return Err("La ripartizione richiede la versione 1 e un totale da 1 a 3.");
        }
        Ok(())
    }

    pub fn remaining(self, armor: u8) -> Option<u8> {
        self.total.checked_sub(armor)
    }

    pub fn damage(self, armor: u8) -> Option<u8> {
        match self.trigger {
            WeaponAllocationTrigger::FirstAttackOnOwnTurn => self.remaining(armor),
            WeaponAllocationTrigger::AttackAction => Some(self.total),
        }
    }

    pub fn requires_held(self) -> bool {
        self.trigger == WeaponAllocationTrigger::FirstAttackOnOwnTurn
    }
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AttackRedirection {
    pub version: u8,
    pub distance_feet: u8,
}

impl AttackRedirection {
    pub fn valid(self) -> bool {
        self.version == 1 && self.distance_feet == 5
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ItemCurse {
    pub version: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ranged_weapon_attraction: Option<u8>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub vulnerabilities: Vec<DamageType>,
}

impl ItemCurse {
    pub fn valid_for(&self, base: &str) -> bool {
        let unique: std::collections::BTreeSet<_> = self.vulnerabilities.iter().collect();
        self.version == 1
            && match self.ranged_weapon_attraction {
                Some(10) => base.starts_with("shield.") && unique.is_empty(),
                None => {
                    base.starts_with("armor.")
                        && !unique.is_empty()
                        && unique.len() == self.vulnerabilities.len()
                }
                _ => false,
            }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum ItemDamageDefense {
    HeldRangedWeaponResistance {
        version: u8,
    },
    WornResistance {
        version: u8,
        damage_type: DamageType,
    },
}

impl ItemDamageDefense {
    pub fn valid_for(self, base: &str) -> bool {
        match self {
            Self::HeldRangedWeaponResistance { version: 1 } => base.starts_with("shield."),
            Self::WornResistance { version: 1, .. } => base.starts_with("armor."),
            _ => false,
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RemoveItemCurses {
    pub version: u8,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ItemState {
    Possessed,
    Equipped,
    Attuned,
    Held,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ThresholdComparison {
    Below,
    AtOrBelow,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(tag = "op", rename_all = "camelCase", deny_unknown_fields)]
pub enum Predicate {
    EquippedTag {
        tag: String,
    },
    Incapacitated,
    ItemState {
        state: ItemState,
    },
    HpThreshold {
        percent: u8,
        comparison: ThresholdComparison,
    },
    AttackWeaponTag {
        tag: String,
    },
    AttackWithSource,
    IncomingAttackMode {
        mode: AttackMode,
    },
    All {
        terms: Vec<Self>,
    },
    Any {
        terms: Vec<Self>,
    },
    Not {
        term: Box<Self>,
    },
}

impl Predicate {
    pub fn evaluate(&self, ctx: &impl Context) -> Truth {
        use Truth::{False, True, Unknown};
        match self {
            Self::EquippedTag { tag } => ctx.equipped_tag(tag),
            Self::Incapacitated => ctx.incapacitated(),
            Self::ItemState { state } => ctx.item_state(*state),
            Self::AttackWeaponTag { tag } => ctx.attack_weapon_tag(tag),
            Self::AttackWithSource => ctx.attack_with_source(),
            Self::IncomingAttackMode { mode } => ctx
                .incoming_attack_mode()
                .map_or(Unknown, |observed| (observed == *mode).into()),
            Self::HpThreshold {
                percent,
                comparison,
            } => {
                let Some(points) = ctx.hit_points().filter(|points| points.maximum > 0) else {
                    return Unknown;
                };
                let current = u64::from(points.current) * 100;
                let threshold = u64::from(points.maximum) * u64::from(*percent);
                match comparison {
                    ThresholdComparison::Below => current < threshold,
                    ThresholdComparison::AtOrBelow => current <= threshold,
                }
                .into()
            }
            Self::Not { term } => match term.evaluate(ctx) {
                True => False,
                False => True,
                Unknown => Unknown,
            },
            Self::All { terms } | Self::Any { terms } => {
                let (decisive, initial) = if matches!(self, Self::All { .. }) {
                    (False, True)
                } else {
                    (True, False)
                };
                let mut result = initial;
                for child in terms {
                    let truth = child.evaluate(ctx);
                    if truth == decisive {
                        return decisive;
                    }
                    if truth == Unknown {
                        result = Unknown;
                    }
                }
                result
            }
        }
    }
    pub(crate) fn tags_known(&self, known: &impl Fn(&str) -> bool) -> bool {
        !self.contains(|predicate| match predicate {
            Self::EquippedTag { tag } | Self::AttackWeaponTag { tag } => !known(tag),
            _ => false,
        })
    }

    fn contains(&self, test: impl Fn(&Self) -> bool + Copy) -> bool {
        test(self)
            || match self {
                Self::All { terms } | Self::Any { terms } => {
                    terms.iter().any(|term| term.contains(test))
                }
                Self::Not { term } => term.contains(test),
                _ => false,
            }
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(tag = "op", rename_all = "camelCase", deny_unknown_fields)]
pub enum Expr {
    Constant { value: i32 },
    AbilityModifier { ability: Ability },
    Maximum { left: Box<Self>, right: Box<Self> },
    Add { left: Box<Self>, right: Box<Self> },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EvalError {
    MissingAbility,
    Overflow,
}

impl Expr {
    pub fn evaluate(&self, ctx: &impl Context) -> Result<i32, EvalError> {
        match self {
            Self::Constant { value } => Ok(*value),
            Self::AbilityModifier { ability } => ctx
                .ability_modifier(*ability)
                .ok_or(EvalError::MissingAbility),
            Self::Maximum { left, right } => Ok(left.evaluate(ctx)?.max(right.evaluate(ctx)?)),
            Self::Add { left, right } => left
                .evaluate(ctx)?
                .checked_add(right.evaluate(ctx)?)
                .ok_or(EvalError::Overflow),
        }
    }
    pub fn constant_value(&self) -> Option<i32> {
        match self {
            Self::Constant { value } => Some(*value),
            Self::AbilityModifier { .. } => None,
            Self::Maximum { left, right } => {
                Some(left.constant_value()?.max(right.constant_value()?))
            }
            Self::Add { left, right } => {
                left.constant_value()?.checked_add(right.constant_value()?)
            }
        }
    }

    // An imported formula must be defined over every supported character score (1..=30).
    fn bounds(&self) -> Option<(i32, i32)> {
        match self {
            Self::Constant { value } => Some((*value, *value)),
            Self::AbilityModifier { .. } => Some((-5, 10)),
            Self::Maximum { left, right } | Self::Add { left, right } => {
                let (a, b) = left.bounds()?;
                let (c, d) = right.bounds()?;
                if matches!(self, Self::Add { .. }) {
                    Some((a.checked_add(c)?, b.checked_add(d)?))
                } else {
                    Some((a.max(c), b.max(d)))
                }
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Trigger {
    Activate,
    EffectApplied,
    ItemPassive,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Action {
    BonusAction,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum TableEvent {
    TwoHandedWeaponAttack,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Cost {
    pub resource: Target,
    pub amount: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub action: Option<Action>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
pub enum Stat {
    #[serde(rename = "armor.class")]
    ArmorClass,
    #[serde(rename = "movement.walk")]
    Walk,
    #[serde(rename = "movement.all")]
    AllSpeeds,
    #[serde(rename = "check.acrobatics")]
    Acrobatics,
    #[serde(rename = "save.concentration")]
    Concentration,
    #[serde(rename = "weapon.attack")]
    WeaponAttack,
    #[serde(rename = "weapon.damage")]
    WeaponDamage,
    #[serde(rename = "weapon.proficiency")]
    WeaponProficiency,
    #[serde(rename = "defense.armorClass")]
    DefenseArmorClass,
}

impl Stat {
    fn for_weapon(self) -> bool {
        matches!(
            self,
            Self::WeaponAttack | Self::WeaponDamage | Self::WeaponProficiency
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Operation {
    Add,
    Minimum,
    MultiplyPercent,
    Advantage,
    Grant,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RuleContribution {
    pub stat: Stat,
    pub operation: Operation,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value: Option<Expr>,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Definition {
    pub version: u32,
    pub trigger: Trigger,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cost: Option<Cost>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub requires: Option<Predicate>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub duration_rounds: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ends_on_table_event: Option<TableEvent>,
    pub contributions: Vec<RuleContribution>,
}

impl Definition {
    pub fn requirement(&self, ctx: &impl Context) -> Truth {
        self.requires
            .as_ref()
            .map_or(Truth::True, |predicate| predicate.evaluate(ctx))
    }

    pub(crate) fn requires_held_shield_context(&self) -> bool {
        self.contributions
            .iter()
            .any(|row| row.stat == Stat::DefenseArmorClass)
            && self.requires.as_ref().is_some_and(|predicate| {
                predicate.contains(|p| {
                    matches!(
                        p,
                        Predicate::ItemState {
                            state: ItemState::Held
                        }
                    )
                })
            })
    }

    pub fn validate(&self) -> Result<(), &'static str> {
        if self.version != 1 {
            return Err("Versione del contratto regole non supportata.");
        }
        if self.trigger == Trigger::ItemPassive {
            self.validate_item()?;
        } else if self
            .contributions
            .iter()
            .any(|row| row.stat.for_weapon() || row.stat == Stat::DefenseArmorClass)
            || self.requires.as_ref().is_some_and(|predicate| {
                predicate.contains(|p| {
                    matches!(
                        p,
                        Predicate::ItemState { .. }
                            | Predicate::HpThreshold { .. }
                            | Predicate::AttackWeaponTag { .. }
                            | Predicate::AttackWithSource
                            | Predicate::IncomingAttackMode { .. }
                    )
                })
            })
        {
            return Err("Il fatto o il contributo richiede una regola d’inventario.");
        }
        if self.trigger == Trigger::EffectApplied
            && (self.cost.is_some()
                || self.requires.is_some()
                || self.duration_rounds.is_some()
                || self.ends_on_table_event.is_some())
        {
            return Err("Il contributo di un effetto usa il lifecycle dell’effetto applicato.");
        }
        if self.ends_on_table_event.is_some()
            && self.duration_rounds.is_none()
            && self.contributions.is_empty()
        {
            return Err("Un evento dichiarato al tavolo richiede un effetto attivo.");
        }
        if self.trigger == Trigger::EffectApplied
            && (self.contributions.is_empty()
                || self.contributions.iter().any(|row| {
                    !matches!(row.stat, Stat::ArmorClass | Stat::Walk | Stat::AllSpeeds)
                        || row.value.as_ref().and_then(Expr::constant_value).is_none()
                }))
        {
            return Err(
                "Il contributo all’applicazione richiede un valore determinabile per schede e creature.",
            );
        }
        let mut stats = std::collections::BTreeSet::new();
        for row in &self.contributions {
            if !stats.insert(row.stat) {
                return Err("Contributo duplicato alla stessa statistica.");
            }
            match (&row.operation, row.stat, &row.value) {
                (Operation::Advantage, Stat::Acrobatics, None) => (),
                (Operation::Grant, Stat::WeaponProficiency, None) => (),
                (Operation::Minimum, Stat::ArmorClass, Some(expr))
                    if self.trigger == Trigger::EffectApplied
                        && expr
                            .constant_value()
                            .is_some_and(|minimum| (1..=30).contains(&minimum)) =>
                {
                    ()
                }
                (Operation::MultiplyPercent, Stat::AllSpeeds, Some(Expr::Constant { value }))
                    if self.trigger == Trigger::EffectApplied && (1..=300).contains(value) =>
                {
                    ()
                }
                (Operation::Add, stat, Some(expr))
                    if !matches!(stat, Stat::Acrobatics | Stat::WeaponProficiency)
                        && expr.bounds().is_some() =>
                {
                    ()
                }
                _ => {
                    return Err(
                        "Operazione, espressione o intervallo incompatibile con la statistica.",
                    );
                }
            }
        }
        Ok(())
    }

    fn validate_item(&self) -> Result<(), &'static str> {
        if self.cost.is_some()
            || self.duration_rounds.is_some()
            || self.ends_on_table_event.is_some()
        {
            return Err("Il bonus d’inventario usa lo stato corrente dell’oggetto.");
        }
        if self.contributions.is_empty()
            || self.contributions.iter().any(|row| {
                !matches!(row.stat, Stat::ArmorClass | Stat::DefenseArmorClass)
                    && !row.stat.for_weapon()
            })
        {
            return Err("Il contributo d’inventario richiede una statistica supportata.");
        }
        if let Some(predicate) = &self.requires {
            if predicate.contains(|p| {
                matches!(p, Predicate::HpThreshold { percent, .. } if *percent > 100)
                    || matches!(p, Predicate::Incapacitated)
            }) {
                return Err("Il predicato d’inventario richiede un fatto supportato.");
            }
            if self.contributions.iter().any(|row| !row.stat.for_weapon())
                && predicate.contains(|p| {
                    matches!(
                        p,
                        Predicate::AttackWeaponTag { .. } | Predicate::AttackWithSource
                    )
                })
            {
                return Err("Il predicato richiede il contesto dell’attacco con arma.");
            }
            if self
                .contributions
                .iter()
                .any(|row| row.stat != Stat::DefenseArmorClass)
                && predicate.contains(|p| matches!(p, Predicate::IncomingAttackMode { .. }))
            {
                return Err("Il predicato richiede il contesto di difesa dall’attacco.");
            }
            if self
                .contributions
                .iter()
                .any(|row| row.stat == Stat::ArmorClass)
                && predicate.contains(|p| {
                    matches!(
                        p,
                        Predicate::ItemState {
                            state: ItemState::Held
                        }
                    )
                })
            {
                return Err("L’impugnatura richiede il contesto di un attacco.");
            }
        }
        Ok(())
    }
}

pub(crate) fn within_limits(value: &serde_json::Value) -> bool {
    fn visit(value: &serde_json::Value, depth: usize, remaining: &mut usize) -> bool {
        if depth > 16 || *remaining == 0 {
            return false;
        }
        *remaining -= 1;
        match value {
            serde_json::Value::Object(o) => o.values().all(|v| visit(v, depth + 1, remaining)),
            serde_json::Value::Array(a) => a.iter().all(|v| visit(v, depth + 1, remaining)),
            _ => true,
        }
    }
    visit(value, 0, &mut 256)
}
