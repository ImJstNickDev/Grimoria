//! Base statistics supplied by a creature's qualifying source.
use crate::builder::{Ability, Target};
use serde::Deserialize;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ArmorClassFormula {
    pub base: u16,
    pub input: ArmorClassInput,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum ArmorClassInput {
    CastLevel,
    CreatorAbility { ability: Ability, feature: Target },
    CreatorProficiency { feature: Target },
}

impl ArmorClassFormula {
    pub fn resolve(&self, input: i64) -> Option<i64> {
        let value = i64::from(self.base).checked_add(input)?;
        (0..=1000).contains(&value).then_some(value)
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CastHitPointsFormula {
    pub base: u32,
    pub minimum_level: u8,
    pub per_level_above_minimum: u32,
}

impl CastHitPointsFormula {
    pub fn resolve(&self, level: u8) -> Option<i64> {
        if !(1..=9).contains(&level) {
            return None;
        }
        let above_minimum = level.checked_sub(self.minimum_level)?;
        let value = self.base.checked_add(
            self.per_level_above_minimum
                .checked_mul(u32::from(above_minimum))?,
        )?;
        (1..=1_000_000).contains(&value).then_some(i64::from(value))
    }
}
