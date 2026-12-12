//! Grip is resolved from the acquired weapon's profile and an authorized physical fact.
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

use super::mechanics;
use crate::platform::{
    Problem, Result,
    combat::AbilityCombat,
    game::{self, GameActor, Tx, inventory},
};

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(in crate::platform::game::runtime) struct Requirement {
    hands: u8,
    while_mounted: u8,
}

impl Requirement {
    pub(in crate::platform::game::runtime) fn minimum(self, mounted: bool) -> u8 {
        if mounted {
            self.while_mounted
        } else {
            self.hands
        }
    }
}

pub(in crate::platform::game::runtime) fn profiled(data: &Value) -> bool {
    data.get("gripRequirement").is_some()
}

pub(in crate::platform::game::runtime) fn requirement(data: &Value) -> Option<Requirement> {
    let profile: Requirement = serde_json::from_value(data.get("gripRequirement")?.clone()).ok()?;
    (profile.hands == 2 && profile.while_mounted == 1).then_some(profile)
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Attestation {
    hands: u8,
    #[serde(skip_serializing_if = "Option::is_none")]
    mounted_at_table: Option<bool>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::platform) struct ResolvedGrip {
    hands: u8,
    mounted: Option<bool>,
    evidence: &'static str,
}

pub(super) fn require(
    item: &inventory::Item,
    items: &[inventory::Item],
    character_state: &Value,
    mounted: bool,
    attestation: Option<Attestation>,
) -> Result<Option<ResolvedGrip>> {
    let data = mechanics::base_data(&item.definition);
    if !profiled(data) && attestation.is_none() {
        return Ok(None);
    }
    let rule = requirement(data)
        .filter(|_| mechanics::kind(&item.definition) == Some("weapon"))
        .ok_or_else(|| Problem::bad("Quest’arma non ha il profilo di impugnatura dichiarato."))?;
    let attestation = attestation
        .ok_or_else(|| Problem::conflict("Attesta l’impugnatura fisica per usare quest’arma."))?;
    let (mounted, evidence) = match attestation.mounted_at_table {
        Some(fact) => (Some(fact), "table"),
        None if mounted => (Some(true), "encounter"),
        None => (None, "unobserved"),
    };
    if !(rule.minimum(mounted == Some(true))..=2).contains(&attestation.hands) {
        return Err(Problem::conflict(
            "L’impugnatura attestata non è disponibile in questa posizione.",
        ));
    }
    let mut occupied = usize::from(attestation.hands);
    for other in items
        .iter()
        .filter(|other| other.id != item.id && other.runtime["equipped"] == true)
    {
        if matches!(
            mechanics::kind(&other.definition),
            Some("weapon" | "shield")
        ) && game::transformation::equipment_available(character_state, Some(other.id))?
        {
            occupied += 1;
        }
    }
    if occupied > 2 {
        return Err(Problem::conflict(
            "Libera una mano prima di usare quest’impugnatura.",
        ));
    }
    Ok(Some(ResolvedGrip {
        hands: attestation.hands,
        mounted,
        evidence,
    }))
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(in crate::platform) struct PhysicalGrip {
    item_id: Uuid,
    item_revision: i32,
    grip: Attestation,
}

pub(in crate::platform) async fn attest(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    session: Uuid,
    character: Uuid,
    actor: &GameActor,
    physical: &PhysicalGrip,
) -> Result<ResolvedGrip> {
    if !actor.is_dm {
        return Err(Problem::forbidden());
    }
    let mounted = AbilityCombat::read(tx, campaign, character, actor, true)
        .await?
        .is_some_and(|combat| combat.mounted(Some(session)));
    let state: Value = sqlx::query_scalar(
        "SELECT state FROM grimoria.character_sheets WHERE (campaign_id,character_id)=($1,$2) FOR UPDATE",
    ).bind(campaign).bind(character).fetch_optional(&mut **tx).await?.ok_or_else(Problem::missing)?;
    let items = inventory::items(tx, campaign, character).await?;
    let item = items
        .iter()
        .find(|item| item.id == physical.item_id && item.quantity > 0)
        .ok_or_else(Problem::missing)?;
    if item.revision != physical.item_revision
        || item.runtime["equipped"] != true
        || !game::transformation::equipment_available(&state, Some(item.id))?
    {
        return Err(Problem::conflict(
            "Aggiorna l’arma equipaggiata prima di attestare l’impugnatura.",
        ));
    }
    require(item, &items, &state, mounted, Some(physical.grip))?.ok_or_else(Problem::internal)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn item(kind: &str, profile: Value) -> inventory::Item {
        inventory::Item {
            id: Uuid::new_v4(),
            character_id: None,
            deposit_id: None,
            quantity: 1,
            revision: 1,
            definition: json!({"mechanics":{"kind":kind,"data":profile}}),
            runtime: json!({"equipped":true}),
            secrets: json!([]),
            acquired_at: time::OffsetDateTime::UNIX_EPOCH,
        }
    }

    #[test]
    fn conditional_grip_uses_evidence_and_all_held_equipment() {
        let weapon = item(
            "weapon",
            json!({"gripRequirement":{"hands":2,"whileMounted":1}}),
        );
        let shield = item("shield", json!({}));
        let state = json!({});
        let hands = |hands, mounted_at_table| {
            Some(Attestation {
                hands,
                mounted_at_table,
            })
        };
        assert!(require(&weapon, &[], &state, false, None).is_err());
        assert!(require(&weapon, &[], &state, false, hands(1, None)).is_err());
        let ordinary = require(&weapon, &[], &state, false, hands(2, None))
            .unwrap()
            .unwrap();
        assert_eq!((ordinary.mounted, ordinary.evidence), (None, "unobserved"));
        assert!(require(&weapon, &[], &state, true, hands(1, Some(false))).is_err());
        let held = [shield];
        assert!(require(&weapon, &held, &state, true, hands(2, None)).is_err());
        let mounted = require(&weapon, &held, &state, true, hands(1, None))
            .unwrap()
            .unwrap();
        assert_eq!((mounted.hands, mounted.evidence), (1, "encounter"));
        let table = require(&weapon, &held, &state, false, hands(1, Some(true)))
            .unwrap()
            .unwrap();
        assert_eq!((table.mounted, table.evidence), (Some(true), "table"));
        assert!(require(&weapon, &held, &state, false, hands(1, None)).is_err());
        let unprofiled = item("weapon", json!({}));
        assert!(
            require(&unprofiled, &held, &state, false, None)
                .unwrap()
                .is_none()
        );
    }
}
