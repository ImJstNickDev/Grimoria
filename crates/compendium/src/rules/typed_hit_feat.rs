//! Benefits triggered by a confirmed attack dealing a declared damage type.

use crate::hit_points::DamageType;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Profile {
    pub version: u8,
    pub damage_type: DamageType,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exclusive_group: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub on_hit: Option<Hit>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub on_critical: Option<Critical>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Hit {
    MoveFiveFeet,
    RerollDamageDie,
    ReduceSpeedTenFeet,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Critical {
    AttacksAgainstAdvantage,
    ExtraTypedDamageDie,
    TargetAttackDisadvantage,
}

impl Profile {
    pub fn validate(&self) -> Result<(), &'static str> {
        if self.version != 1 || (self.on_hit.is_none() && self.on_critical.is_none()) {
            return Err("Dichiara almeno un beneficio per colpo o critico nella versione 1.");
        }
        if self.exclusive_group.as_deref().is_some_and(|group| {
            group.len() > 96
                || group.split('.').count() < 2
                || group.split('.').any(|part| {
                    !part.as_bytes().first().is_some_and(u8::is_ascii_lowercase)
                        || !part.bytes().all(|byte| {
                            byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-'
                        })
                })
        }) {
            return Err("Indica un gruppo di esclusione con uno spazio dei nomi.");
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use crate::domain_schema::validate_data;

    #[test]
    fn typed_hit_schema_accepts_independent_branches_and_checks_each_operator() {
        for kind in ["feat", "feature", "trait"] {
            for consequence in [
                json!({"onHit":"rerollDamageDie"}),
                json!({"onCritical":"extraTypedDamageDie"}),
            ] {
                let mut data = json!({"typedHitFeat":{"version":1,"damageType":"piercing"}});
                data["typedHitFeat"]
                    .as_object_mut()
                    .unwrap()
                    .extend(consequence.as_object().unwrap().clone());
                assert!(validate_data(kind, &data, "/data").is_empty());
                data["typedHitFeat"]["onHit"] = json!("extraTypedDamageDie");
                assert!(!validate_data(kind, &data, "/data").is_empty());
            }
        }
        assert!(
            !validate_data(
                "feat",
                &json!({"typedHitFeat":{"version":1,"damageType":"piercing"}}),
                "/data"
            )
            .is_empty()
        );
    }
}
