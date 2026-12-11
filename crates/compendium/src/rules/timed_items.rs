use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::hit_points::DamageType;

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

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ShieldBash {
    pub range_feet: u8,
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
    pub shield_bash: Option<ShieldBash>,
}

impl Definition {
    pub fn valid(&self) -> bool {
        self.version == 1
            && matches!(self.duration_rounds, 1 | 10)
            && (!self.while_equipped || self.presence != Presence::Touch)
            && (self.fly_speed.is_some() || !self.defenses.is_empty())
            && self.shield_bash.is_none_or(|bash| {
                bash.range_feet == 5 && self.presence == Presence::Held && self.while_equipped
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
