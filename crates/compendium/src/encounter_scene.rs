//! Source-defined quantities for physical rolls in encounter scenes.

use serde::{Deserialize, Serialize};
use std::ops::RangeInclusive;

pub const MAX_CREATURES: i32 = 100;

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct QuantityDice {
    pub count: u16,
    pub sides: u16,
    #[serde(default)]
    pub bonus: i16,
}

impl QuantityDice {
    /// Every possible roll must introduce between one and one hundred creatures.
    pub fn bounds(self) -> Option<RangeInclusive<i32>> {
        if self.count == 0 || self.sides < 2 {
            return None;
        }
        let count = i32::from(self.count);
        let bonus = i32::from(self.bonus);
        let min = count.checked_add(bonus)?;
        let max = count
            .checked_mul(i32::from(self.sides))?
            .checked_add(bonus)?;
        (min >= 1 && max <= MAX_CREATURES).then_some(min..=max)
    }
}
