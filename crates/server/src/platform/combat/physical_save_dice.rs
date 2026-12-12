use super::{Result, Uuid, Value, game, json};
use game::effects::{self, BonusDie, CheckScope};

pub(in crate::platform) fn consume_creature(
    member: &mut Value,
    scope: CheckScope,
    roll: Uuid,
    expected_token: Option<&str>,
) -> Result<Vec<BonusDie>> {
    let mut state = member
        .get("ruleEffects")
        .map_or_else(|| json!({}), |rows| json!({"effects":rows}));
    let dice = effects::consume_next_physical_dice(&mut state, scope, roll, expected_token)?;
    if !dice.is_empty() {
        member["ruleEffects"] = std::mem::take(&mut state["effects"]);
    }
    Ok(dice)
}
