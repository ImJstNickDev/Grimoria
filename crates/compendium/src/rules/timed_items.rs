use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::{builder::Ability, hit_points::DamageType};

#[derive(Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Presence {
    Touch,
    Held,
    Worn,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Timing {
    Action,
    BonusAction,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Defense {
    pub kind: DefenseKind,
    pub damage_type: DamageType,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum DefenseKind {
    Resistance,
    Immunity,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AttackReplacement {
    pub range_feet: u16,
    pub save_ability: Ability,
    pub dc_ability: Ability,
    pub damage: Vec<ReplacementDamage>,
    pub success_damage: SuccessDamage,
    pub failed_condition: Option<FailedCondition>,
}

impl AttackReplacement {
    fn valid(&self) -> bool {
        self.range_feet > 0
            && (1..=13).contains(&self.damage.len())
            && self.damage.iter().all(|part| {
                (1..=100).contains(&part.dice.count) && (2..=100).contains(&part.dice.sides)
            })
            && self
                .damage
                .iter()
                .map(|part| part.kind)
                .collect::<BTreeSet<_>>()
                .len()
                == self.damage.len()
    }
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ReplacementDamage {
    #[serde(rename = "type")]
    pub kind: DamageType,
    pub dice: DamageDice,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct DamageDice {
    pub count: u16,
    pub sides: u16,
    #[serde(default)]
    pub bonus: i16,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum SuccessDamage {
    Half,
    None,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum FailedCondition {
    Blinded,
    Deafened,
    Poisoned,
    Prone,
}

impl FailedCondition {
    pub fn key(self) -> &'static str {
        match self {
            Self::Blinded => "blinded",
            Self::Deafened => "deafened",
            Self::Poisoned => "poisoned",
            Self::Prone => "prone",
        }
    }
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ConditionCleansing {
    pub timing: Timing,
    pub range_feet: u16,
    pub allow_self: bool,
    pub conditions: BTreeSet<CleansableCondition>,
    #[serde(default)]
    pub disease_at_table: bool,
}

#[derive(Clone, Copy, Eq, Ord, PartialEq, PartialOrd, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum CleansableCondition {
    Blinded,
    Charmed,
    Deafened,
    Poisoned,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Definition {
    pub version: u8,
    pub timing: Timing,
    pub presence: Presence,
    pub duration_rounds: u8,
    #[serde(default)]
    pub while_equipped: bool,
    #[serde(default)]
    pub ends_on_incapacitated: bool,
    #[serde(default)]
    pub dismissible: bool,
    #[serde(default)]
    pub defenses: Vec<Defense>,
    pub fly_speed: Option<u16>,
    pub attack_replacement: Option<AttackReplacement>,
    pub condition_cleansing: Option<ConditionCleansing>,
}

impl Definition {
    pub fn valid(&self) -> bool {
        self.version == 1
            && matches!(self.duration_rounds, 1 | 10)
            && (!self.while_equipped || self.presence != Presence::Touch)
            && (self.fly_speed.is_some()
                || !self.defenses.is_empty()
                || self.attack_replacement.is_some()
                || self.condition_cleansing.is_some())
            && self
                .attack_replacement
                .as_ref()
                .is_none_or(|attack| attack.valid() && self.while_equipped)
            && self.condition_cleansing.as_ref().is_none_or(|cleansing| {
                self.while_equipped && cleansing.range_feet > 0 && !cleansing.conditions.is_empty()
            })
            && self
                .fly_speed
                .is_none_or(|feet| (5..=120).contains(&feet) && feet % 5 == 0)
            && self.defenses.len() <= 13
            && self
                .defenses
                .iter()
                .map(|defense| defense.damage_type)
                .collect::<BTreeSet<_>>()
                .len()
                == self.defenses.len()
    }
}
