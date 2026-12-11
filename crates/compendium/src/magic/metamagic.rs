use crate::hit_points::DamageType;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{Alteration, Edition};

pub fn elemental(kind: DamageType) -> bool {
    use DamageType::*;
    matches!(kind, Acid | Cold | Fire | Lightning | Poison | Thunder)
}

pub fn target_max(data: &Value, rank: u8, level: u8) -> Option<u64> {
    let table = data.get("castTargetLimit")?;
    let at = if table["scale"] == "characterLevel" {
        level
    } else {
        rank
    };
    table["steps"]
        .as_array()?
        .iter()
        .rev()
        .find(|step| step["at"].as_u64().is_some_and(|n| n <= u64::from(at)))?["maximum"]
        .as_u64()
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpellTraits {
    pub requires_save: bool,
    pub attack_roll: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub automatic_projectiles: bool,
    pub damage_dice: bool,
    pub single_creature: bool,
    pub upcast_target: bool,
    pub damage_types: Vec<DamageType>,
    pub charisma_limit: Option<u8>,
}

impl SpellTraits {
    pub fn read(data: &Value, rank: u8, level: u8, charisma: Option<i32>) -> Self {
        let traits = &data["castTraits"];
        let recipients = data
            .pointer("/castTargetLimit/kind")
            .is_some_and(|k| k == "recipients");
        let current = target_max(data, rank, level);
        let damage = data["damage"].as_array();
        let components = data
            .pointer("/castDamageProfile/components")
            .and_then(Value::as_array);
        let damage_types = if let Some(components) = components {
            let types: std::collections::BTreeSet<_> = components
                .iter()
                .filter_map(|component| component["types"].as_array())
                .flatten()
                .filter_map(|kind| serde_json::from_value(kind.clone()).ok())
                .collect();
            types.into_iter().collect()
        } else {
            traits["damageTypes"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|kind| serde_json::from_value(kind.clone()).ok())
                .collect()
        };
        Self {
            requires_save: traits["requiresSave"] == true
                || data.get("save").is_some()
                || data["saves"].as_array().is_some_and(|s| !s.is_empty()),
            attack_roll: traits["attackRoll"] == true,
            automatic_projectiles: traits["automaticProjectiles"] == true,
            damage_dice: traits["damageDice"] == true
                || components.is_some_and(|components| !components.is_empty())
                || data
                    .pointer("/castFormula/kind")
                    .is_some_and(|k| k == "damage")
                || damage.is_some_and(|d| d.iter().any(|d| d.get("dice").is_some())),
            single_creature: traits["singleCreature"] == true
                && data["range"]["kind"] != "self"
                && data.get("area").is_none()
                && current.is_none_or(|n| n == 1),
            upcast_target: rank < 9
                && recipients
                && data
                    .pointer("/castTargetLimit/scale")
                    .is_some_and(|s| s == "castLevel")
                && target_max(data, rank + 1, level)
                    .zip(current)
                    .is_some_and(|(next, now)| next > now),
            damage_types,
            charisma_limit: charisma.and_then(|m| u8::try_from(m.max(1)).ok()),
        }
    }

    pub fn permits(&self, kind: Alteration, edition: Edition) -> bool {
        match kind {
            Alteration::Careful | Alteration::Heightened => self.requires_save,
            Alteration::Transmuted => self.damage_types.iter().copied().any(elemental),
            Alteration::Twinned => {
                if edition == Edition::Classic {
                    self.single_creature
                } else {
                    self.upcast_target
                }
            }
            Alteration::Empowered => self.damage_dice,
            Alteration::Seeking => self.attack_roll,
            _ => true,
        }
    }
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PhysicalDie {
    pub sides: u8,
    pub value: u8,
}

impl PhysicalDie {
    pub fn valid(self) -> bool {
        matches!(self.sides, 4 | 6 | 8 | 10 | 12 | 20 | 100)
            && (1..=self.sides).contains(&self.value)
    }
}
