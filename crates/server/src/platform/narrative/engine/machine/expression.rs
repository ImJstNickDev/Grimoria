use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::graph::{ReferenceKind, Scope, Variable};
use crate::platform::narrative::valid_id;

const MAX_MAGNITUDE: f64 = 2_147_483_648.0;
const MAX_CONDITION_DEPTH: usize = 6;

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum ValueType {
    Boolean,
    Integer,
    Number,
    Text,
    Choice,
    #[serde(alias = "choices")]
    ChoiceSet,
    RollResult,
    Reference,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PhysicalResult {
    #[serde(rename = "total")]
    _total: i32,
    #[serde(rename = "outcome")]
    _outcome: RollOutcome,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
enum RollOutcome {
    Success,
    Failure,
}

impl ValueType {
    pub fn accepts(self, value: &Value) -> bool {
        match self {
            Self::Boolean => value.is_boolean(),
            Self::Integer => value
                .as_i64()
                .is_some_and(|value| i32::try_from(value).is_ok()),
            Self::Number => value
                .as_f64()
                .is_some_and(|value| value.abs() <= MAX_MAGNITUDE),
            Self::Text => value
                .as_str()
                .is_some_and(|text| text.len() <= 4000 && !text.contains('\0')),
            Self::Choice => value.as_str().is_some_and(valid_id),
            Self::ChoiceSet => choice_set(value).is_some(),
            Self::RollResult => serde_json::from_value::<PhysicalResult>(value.clone()).is_ok(),
            Self::Reference => ReferenceKind::parse(value).is_some(),
        }
    }

    pub fn can_edit_wait(self) -> bool {
        !matches!(self, Self::Reference | Self::RollResult)
    }

    pub fn is_numeric(self) -> bool {
        matches!(self, Self::Integer | Self::Number)
    }
}

fn choice_set(value: &Value) -> Option<BTreeSet<&str>> {
    let choices = value.as_array().filter(|choices| choices.len() <= 16)?;
    let ids = choices
        .iter()
        .map(|value| value.as_str().filter(|id| valid_id(id)))
        .collect::<Option<BTreeSet<_>>>()?;
    (ids.len() == choices.len()).then_some(ids)
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(untagged)]
pub(super) enum Condition {
    Group(Group),
    Compare(Comparison),
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Group {
    operator: Junction,
    conditions: Vec<Condition>,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Junction {
    And,
    Or,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Comparison {
    variable: String,
    operator: Operator,
    #[serde(skip_serializing_if = "Option::is_none")]
    field: Option<RollField>,
    #[serde(skip_serializing_if = "Option::is_none")]
    value: Option<Value>,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
enum RollField {
    Total,
    Outcome,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Operator {
    Eq,
    Ne,
    Lt,
    Lte,
    Gt,
    Gte,
    Contains,
    In,
    Exists,
    Missing,
}

impl Condition {
    pub fn validate(&self, variables: &BTreeMap<String, Variable>) -> bool {
        self.validate_at(variables, 1)
    }

    fn validate_at(&self, variables: &BTreeMap<String, Variable>, depth: usize) -> bool {
        if depth > MAX_CONDITION_DEPTH {
            return false;
        }
        match self {
            Self::Group(group) => {
                (2..=8).contains(&group.conditions.len())
                    && group
                        .conditions
                        .iter()
                        .all(|condition| condition.validate_at(variables, depth + 1))
            }
            Self::Compare(comparison) => variables
                .get(&comparison.variable)
                .is_some_and(|variable| comparison.accepts(variable.kind)),
        }
    }

    pub fn uses_variable(&self, variable: &str) -> bool {
        match self {
            Self::Group(group) => group
                .conditions
                .iter()
                .any(|condition| condition.uses_variable(variable)),
            Self::Compare(comparison) => comparison.variable == variable,
        }
    }

    pub fn uses_player(&self, variables: &BTreeMap<String, Variable>) -> bool {
        match self {
            Self::Group(group) => group
                .conditions
                .iter()
                .any(|condition| condition.uses_player(variables)),
            Self::Compare(comparison) => variables[&comparison.variable].scope == Scope::Player,
        }
    }

    pub fn references(
        &self,
        variables: &BTreeMap<String, Variable>,
        references: &mut Vec<ReferenceKind>,
    ) {
        match self {
            Self::Group(group) => group
                .conditions
                .iter()
                .for_each(|condition| condition.references(variables, references)),
            Self::Compare(comparison)
                if variables[&comparison.variable].kind == ValueType::Reference =>
            {
                if let Some(value) = &comparison.value {
                    if let Some(values) = value.as_array() {
                        references.extend(values.iter().filter_map(ReferenceKind::parse));
                    } else {
                        references.extend(ReferenceKind::parse(value));
                    }
                }
            }
            _ => {}
        }
    }

    pub fn evaluate<'a>(
        &self,
        lookup: &impl Fn(&str) -> Option<&'a Value>,
    ) -> Result<bool, String> {
        match self {
            Self::Group(group) => {
                let expected = matches!(group.operator, Junction::Or);
                for condition in &group.conditions {
                    if condition.evaluate(lookup)? == expected {
                        return Ok(expected);
                    }
                }
                Ok(!expected)
            }
            Self::Compare(comparison) => comparison.evaluate(lookup(&comparison.variable)),
        }
    }
}

impl Comparison {
    fn accepts(&self, kind: ValueType) -> bool {
        let kind = match self.field {
            Some(_) if kind != ValueType::RollResult => return false,
            Some(RollField::Total) => ValueType::Integer,
            Some(RollField::Outcome) => ValueType::Choice,
            None => kind,
        };
        let Some(value) = &self.value else {
            return matches!(self.operator, Operator::Exists | Operator::Missing);
        };
        match self.operator {
            Operator::Eq | Operator::Ne => kind.accepts(value),
            Operator::Lt | Operator::Lte | Operator::Gt | Operator::Gte => {
                kind.is_numeric() && kind.accepts(value)
            }
            Operator::Contains => match kind {
                ValueType::Text => ValueType::Text.accepts(value),
                ValueType::ChoiceSet => ValueType::Choice.accepts(value),
                _ => false,
            },
            Operator::In => value.as_array().is_some_and(|values| {
                (1..=16).contains(&values.len()) && values.iter().all(|value| kind.accepts(value))
            }),
            Operator::Exists | Operator::Missing => false,
        }
    }

    fn evaluate(&self, raw: Option<&Value>) -> Result<bool, String> {
        let present = raw.filter(|value| !value.is_null());
        let current = match self.field {
            Some(RollField::Total) => present.and_then(|value| value.get("total")),
            Some(RollField::Outcome) => present.and_then(|value| value.get("outcome")),
            None => present,
        };
        match self.operator {
            Operator::Exists => return Ok(current.is_some()),
            Operator::Missing => return Ok(current.is_none()),
            _ => {}
        }
        let current = current.ok_or_else(|| self.variable.clone())?;
        let rhs = self.value.as_ref().expect("validated comparison operand");
        let numbers = || current.as_f64().zip(rhs.as_f64());
        Ok(match self.operator {
            Operator::Eq => equal(current, rhs),
            Operator::Ne => !equal(current, rhs),
            Operator::Lt => numbers().is_some_and(|(left, right)| left < right),
            Operator::Lte => numbers().is_some_and(|(left, right)| left <= right),
            Operator::Gt => numbers().is_some_and(|(left, right)| left > right),
            Operator::Gte => numbers().is_some_and(|(left, right)| left >= right),
            Operator::Contains => match current {
                Value::Array(values) => values.contains(rhs),
                Value::String(value) => rhs.as_str().is_some_and(|needle| value.contains(needle)),
                _ => false,
            },
            Operator::In => rhs
                .as_array()
                .is_some_and(|values| values.iter().any(|value| equal(current, value))),
            Operator::Exists | Operator::Missing => unreachable!(),
        })
    }
}

fn equal(left: &Value, right: &Value) -> bool {
    if let Some((left, right)) = left.as_f64().zip(right.as_f64()) {
        return left == right;
    }
    if let Some((left, right)) = choice_set(left).zip(choice_set(right)) {
        return left == right;
    }
    if let Some((left, right)) = ReferenceKind::parse(left).zip(ReferenceKind::parse(right)) {
        return left == right;
    }
    left == right
}
