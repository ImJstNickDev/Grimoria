//! Declaration and explicit target outcome for a qualified spell damage roll.
use super::{consequences::Cast, *};
use grimoria_compendium::{
    builder::Ability,
    hit_points::{DamageBasis, DamagePart, DamageType},
    magic::Edition,
};

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct SavingThrow {
    ability: Ability,
    success: Success,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
enum Success {
    Negates,
    Half,
    Unchanged,
    Custom,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum Outcome {
    Failed,
    Succeeded,
}

impl Outcome {
    pub(super) fn key(self) -> &'static str {
        match self {
            Self::Failed => "failed",
            Self::Succeeded => "succeeded",
        }
    }
}

pub(super) fn declaration(data: &Value) -> Option<SavingThrow> {
    serde_json::from_value(data.get("save")?.clone()).ok()
}

pub(super) fn independent_damage(cast: &Cast) -> bool {
    cast.spell_definition()
        .and_then(|(data, _)| declaration(data))
        .is_some_and(|save| matches!(save.success, Success::Unchanged))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Damage {
    #[serde(flatten)]
    save: SavingThrow,
    edition: Edition,
    #[serde(rename = "type")]
    damage_type: DamageType,
    failed: u32,
    succeeded: u32,
}

impl Damage {
    fn new(
        save: SavingThrow,
        edition: Edition,
        damage_type: DamageType,
        rolled: u32,
    ) -> Option<Self> {
        let succeeded = match (edition, save.success) {
            (_, Success::Negates) => 0,
            (Edition::Classic | Edition::Revised, Success::Half) => rolled / 2,
            (_, Success::Unchanged) => rolled,
            (_, Success::Custom) => return None,
        };
        Some(Self {
            save,
            edition,
            damage_type,
            failed: rolled,
            succeeded,
        })
    }

    pub(super) fn for_result(cast: &Cast, entry: &Value) -> Result<Option<Self>> {
        let Some((data, edition)) = cast.spell_definition() else {
            return Ok(None);
        };
        if !cast.legal_target()
            || entry["kind"] != "damage"
            || data.get("saves").is_some()
            || data.pointer("/castTraits/attackRoll") == Some(&Value::Bool(true))
            || data.pointer("/castTraits/automaticProjectiles") == Some(&Value::Bool(true))
            || cast
                .preview
                .pointer("/metamagicEffect/save")
                .and_then(Value::as_str)
                == Some("automaticSuccess")
        {
            return Ok(None);
        }
        let Some(save) = declaration(data) else {
            return Ok(None);
        };
        let Some(rolled) = entry["total"].as_u64().and_then(|n| u32::try_from(n).ok()) else {
            return Ok(None);
        };
        let damage_type = if let Some(components) = entry.get("damageComponents") {
            damage::monotype(components, rolled)?
        } else if cast
            .preview
            .pointer("/option/formula/kind")
            .and_then(Value::as_str)
            == Some("damage")
        {
            single_formula_type(data, entry)
        } else {
            None
        };
        Ok(damage_type.and_then(|kind| Self::new(save, edition, kind, rolled)))
    }

    pub(super) fn require_amount(
        &self,
        outcome: Option<Outcome>,
        basis: DamageBasis,
        parts: &[DamagePart],
    ) -> Result<()> {
        let amount = match (self.save.success, outcome) {
            (Success::Unchanged, None) => self.failed,
            (Success::Unchanged, Some(_)) => {
                return Err(Problem::bad(
                    "Questo danno è indipendente dal tiro salvezza.",
                ));
            }
            (_, Some(Outcome::Failed)) => self.failed,
            (_, Some(Outcome::Succeeded)) => self.succeeded,
            (_, None) => return Err(Problem::bad("Conferma l’esito del tiro salvezza.")),
        };
        if basis != DamageBasis::Original {
            return Err(Problem::bad("Usa i danni prima delle difese."));
        }
        if parts
            != [DamagePart {
                damage_type: Some(self.damage_type),
                amount,
            }]
        {
            return Err(Problem::bad(
                "Tipo o quantità non corrispondono al danno previsto.",
            ));
        }
        Ok(())
    }
}

fn single_formula_type(data: &Value, entry: &Value) -> Option<DamageType> {
    let [component] = data["damage"].as_array()?.as_slice() else {
        return None;
    };
    let kind = component
        .pointer("/type/target")?
        .as_str()?
        .strip_prefix("damage-type.")?
        .split_once('.')?
        .1
        .strip_prefix("damagetype-")?;
    let original = serde_json::from_value::<DamageType>(json!(kind)).ok()?;
    let substitution = &entry["damageSubstitution"];
    if substitution
        .get("from")
        .is_some_and(|from| from == &json!(original))
    {
        serde_json::from_value(substitution["to"].clone()).ok()
    } else {
        Some(original)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_editions_floor_a_single_typed_damage_pool() {
        for edition in [Edition::Classic, Edition::Revised] {
            let rule = Damage::new(
                declaration(&json!({"save":{"ability":"dex","success":"half"}})).unwrap(),
                edition,
                DamageType::Fire,
                11,
            )
            .unwrap();
            let part = DamagePart {
                damage_type: Some(DamageType::Fire),
                amount: 5,
            };
            assert!(
                rule.require_amount(Some(Outcome::Succeeded), DamageBasis::Original, &[part])
                    .is_ok()
            );
            assert!(
                rule.require_amount(Some(Outcome::Succeeded), DamageBasis::Final, &[part])
                    .is_err()
            );
            assert!(
                rule.require_amount(Some(Outcome::Failed), DamageBasis::Original, &[part])
                    .is_err()
            );
        }
    }

    #[test]
    fn independent_damage_preserves_the_full_roll_without_selecting_a_save_outcome() {
        for edition in [Edition::Classic, Edition::Revised] {
            let rule = Damage::new(
                declaration(&json!({"save":{"ability":"int","success":"unchanged"}})).unwrap(),
                edition,
                DamageType::Psychic,
                11,
            )
            .unwrap();
            let part = DamagePart {
                damage_type: Some(DamageType::Psychic),
                amount: 11,
            };
            assert_eq!(rule.failed, rule.succeeded);
            assert!(
                rule.require_amount(None, DamageBasis::Original, &[part])
                    .is_ok()
            );
            for outcome in [Outcome::Failed, Outcome::Succeeded] {
                assert!(
                    rule.require_amount(Some(outcome), DamageBasis::Original, &[part])
                        .is_err()
                );
            }
        }
    }

    #[test]
    fn a_mixed_damage_roll_and_a_custom_save_have_no_suggested_damage() {
        let custom = declaration(&json!({"save":{"ability":"int","success":"custom"}})).unwrap();
        assert!(Damage::new(custom, Edition::Revised, DamageType::Psychic, 11).is_none());
        let pool = json!([
            {"type":"fire","originalType":"fire","total":5,"diceCount":1},
            {"type":"radiant","originalType":"radiant","total":6,"diceCount":1}
        ]);
        assert_eq!(damage::monotype(&pool, 11).unwrap(), None);
        let mut pool = pool;
        pool[1]["type"] = json!("fire");
        assert_eq!(damage::monotype(&pool, 11).unwrap(), Some(DamageType::Fire));
        assert_eq!(damage::monotype(&pool, 12).unwrap(), None);
    }
}
