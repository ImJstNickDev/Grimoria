//! Rules v1. All observations come from the authoritative domain applying the rule.
use crate::builder::{Ability, Target};
use serde::{Deserialize, Serialize};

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
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(tag = "op", rename_all = "camelCase", deny_unknown_fields)]
pub enum Predicate {
    EquippedTag { tag: String },
    Incapacitated,
    All { terms: Vec<Self> },
    Any { terms: Vec<Self> },
    Not { term: Box<Self> },
}

impl Predicate {
    pub fn evaluate(&self, ctx: &impl Context) -> Truth {
        use Truth::{False, True, Unknown};
        match self {
            Self::EquippedTag { tag } => ctx.equipped_tag(tag),
            Self::Incapacitated => ctx.incapacitated(),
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
        match self {
            Self::EquippedTag { tag } => known(tag),
            Self::Incapacitated => true,
            Self::All { terms } | Self::Any { terms } => terms.iter().all(|p| p.tags_known(known)),
            Self::Not { term } => term.tags_known(known),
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
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Operation {
    Add,
    Minimum,
    Advantage,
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
    pub fn validate(&self) -> Result<(), &'static str> {
        if self.version != 1 {
            return Err("Versione del contratto regole non supportata.");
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
                (Operation::Minimum, Stat::ArmorClass, Some(expr))
                    if self.trigger == Trigger::EffectApplied
                        && expr
                            .constant_value()
                            .is_some_and(|minimum| (1..=30).contains(&minimum)) =>
                {
                    ()
                }
                (Operation::Add, stat, Some(expr))
                    if stat != Stat::Acrobatics && expr.bounds().is_some() =>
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
