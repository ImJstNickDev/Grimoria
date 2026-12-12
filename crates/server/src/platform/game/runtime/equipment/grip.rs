//! Grip is resolved from the acquired weapon's profile and an authorized physical fact.
use grimoria_compendium::hit_points::AttackSource;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

use super::{
    mechanics,
    weapon_allocation::{self, Active, Holding},
};
use crate::platform::{
    Problem, Result,
    combat::AbilityCombat,
    game::{self, GameActor, Tx, inventory},
};

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(in crate::platform::game::runtime) struct Requirement {
    hands: u8,
    #[serde(skip_serializing_if = "Option::is_none")]
    while_mounted: Option<u8>,
}

impl Requirement {
    pub(in crate::platform::game::runtime) fn minimum(self, mounted: bool) -> u8 {
        if mounted {
            self.while_mounted.unwrap_or(self.hands)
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
    (profile.hands == 2 && matches!(profile.while_mounted, None | Some(1))).then_some(profile)
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Attestation {
    hands: u8,
    #[serde(skip_serializing_if = "Option::is_none")]
    mounted_at_table: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    other_hands_at_table: Option<u8>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::platform) struct ResolvedGrip {
    hands: u8,
    mounted: Option<bool>,
    evidence: &'static str,
    other_hands: u8,
    other_hands_at_table: bool,
}

#[derive(Default)]
pub(in crate::platform::game::runtime) struct OtherHands {
    pub(in crate::platform::game::runtime) observed_minimum: usize,
    pub(in crate::platform::game::runtime) needs_attestation: bool,
}

impl OtherHands {
    pub(in crate::platform::game::runtime) fn observe(
        &mut self,
        kind: Option<&str>,
        holding: Holding,
    ) {
        match (kind, holding) {
            (Some("shield"), _) => self.observed_minimum += 1,
            (Some("weapon"), Holding::Held) => {
                self.observed_minimum += 1;
                self.needs_attestation = true;
            }
            (Some("weapon"), Holding::Unobserved) => self.needs_attestation = true,
            _ => {}
        }
    }

    fn resolve(&self, attested: Option<u8>) -> Result<usize> {
        match attested.map(usize::from) {
            Some(count) if (self.observed_minimum..=2).contains(&count) => Ok(count),
            Some(_) => Err(Problem::conflict(
                "Le mani attestate non corrispondono all’equipaggiamento osservato.",
            )),
            None if self.needs_attestation => Err(Problem::conflict(
                "Attesta quante mani sono occupate da altri oggetti.",
            )),
            None => Ok(self.observed_minimum),
        }
    }
}

pub(super) fn require(
    item: &inventory::Item,
    items: &[inventory::Item],
    character_state: &Value,
    allocations: &[Active],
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
    let (mounted, evidence) = match (rule.while_mounted, attestation.mounted_at_table) {
        (None, _) => (None, "notApplicable"),
        (_, Some(fact)) => (Some(fact), "table"),
        (_, None) if mounted => (Some(true), "encounter"),
        (_, None) => (None, "unobserved"),
    };
    if !(rule.minimum(mounted == Some(true))..=2).contains(&attestation.hands) {
        return Err(Problem::conflict(if rule.while_mounted.is_some() {
            "L’impugnatura attestata non è disponibile in questa posizione."
        } else {
            "Per attaccare con quest’arma servono due mani."
        }));
    }
    let mut other_hands = OtherHands::default();
    for other in items
        .iter()
        .filter(|other| other.id != item.id && other.runtime["equipped"] == true)
    {
        if game::transformation::equipment_available(character_state, Some(other.id))? {
            let holding = allocations
                .iter()
                .find(|allocation| {
                    allocation.item_id == other.id && allocation.matches(&other.definition)
                })
                .map_or(Holding::Unobserved, |allocation| {
                    allocation.holding(other.revision)
                });
            other_hands.observe(mechanics::kind(&other.definition), holding);
        }
    }
    let occupied = other_hands.resolve(attestation.other_hands_at_table)?;
    if occupied.saturating_add(usize::from(attestation.hands)) > 2 {
        return Err(Problem::conflict(
            "Libera una mano prima di usare quest’impugnatura.",
        ));
    }
    Ok(Some(ResolvedGrip {
        hands: attestation.hands,
        mounted,
        evidence,
        other_hands: occupied as u8,
        other_hands_at_table: attestation.other_hands_at_table.is_some(),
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
    source: AttackSource,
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
    let data = mechanics::base_data(&item.definition);
    let mode = super::super::offense::weapon_mode(data);
    let allowed = match (mode, source) {
        (Some("melee"), AttackSource::MeleeWeapon)
        | (Some("ranged"), AttackSource::RangedWeapon) => true,
        (Some("melee"), AttackSource::RangedWeapon) => {
            super::super::offense::property(data, "thrown")
        }
        _ => false,
    };
    if !allowed {
        return Err(Problem::bad(
            "Il tipo di attacco non corrisponde all’arma impugnata.",
        ));
    }
    if item.revision != physical.item_revision
        || item.runtime["equipped"] != true
        || !game::transformation::equipment_available(&state, Some(item.id))?
    {
        return Err(Problem::conflict(
            "Aggiorna l’arma equipaggiata prima di attestare l’impugnatura.",
        ));
    }
    let allocations = if items.iter().any(|other| {
        other.id != item.id
            && other.runtime["equipped"] == true
            && weapon_allocation::definition(&other.definition).is_some()
    }) {
        weapon_allocation::active(tx, campaign, character).await?
    } else {
        Vec::new()
    };
    require(
        item,
        &items,
        &state,
        &allocations,
        mounted,
        Some(physical.grip),
    )?
    .ok_or_else(Problem::internal)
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
                other_hands_at_table: None,
            })
        };
        assert!(require(&weapon, &[], &state, &[], false, None).is_err());
        assert!(require(&weapon, &[], &state, &[], false, hands(1, None)).is_err());
        let ordinary = require(&weapon, &[], &state, &[], false, hands(2, None))
            .unwrap()
            .unwrap();
        assert_eq!((ordinary.mounted, ordinary.evidence), (None, "unobserved"));
        assert!(require(&weapon, &[], &state, &[], true, hands(1, Some(false))).is_err());
        let held = [shield];
        assert!(require(&weapon, &held, &state, &[], true, hands(2, None)).is_err());
        let mounted = require(&weapon, &held, &state, &[], true, hands(1, None))
            .unwrap()
            .unwrap();
        assert_eq!((mounted.hands, mounted.evidence), (1, "encounter"));
        let table = require(&weapon, &held, &state, &[], false, hands(1, Some(true)))
            .unwrap()
            .unwrap();
        assert_eq!((table.mounted, table.evidence), (Some(true), "table"));
        assert!(require(&weapon, &held, &state, &[], false, hands(1, None)).is_err());
        let unprofiled = item("weapon", json!({}));
        assert!(
            require(&unprofiled, &held, &state, &[], false, None)
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn fixed_grip_requires_two_free_hands_even_when_mounted() {
        let weapon = item("weapon", json!({"gripRequirement":{"hands":2}}));
        let shield = item("shield", json!({}));
        let grip = |hands| {
            Some(Attestation {
                hands,
                mounted_at_table: Some(true),
                other_hands_at_table: None,
            })
        };
        let state = json!({});
        for mounted in [false, true] {
            assert!(require(&weapon, &[], &state, &[], mounted, grip(1)).is_err());
            let actual = require(&weapon, &[], &state, &[], mounted, grip(2))
                .unwrap()
                .unwrap();
            assert_eq!(
                (actual.hands, actual.mounted, actual.evidence),
                (2, None, "notApplicable")
            );
            assert!(
                require(
                    &weapon,
                    std::slice::from_ref(&shield),
                    &state,
                    &[],
                    mounted,
                    grip(2)
                )
                .is_err()
            );
        }
    }

    #[test]
    fn other_hands_distinguish_release_from_unknown_and_preserve_known_occupancy() {
        let mut hands = OtherHands::default();
        hands.observe(Some("weapon"), Holding::Released);
        assert_eq!(hands.resolve(None).unwrap(), 0);
        hands.observe(Some("weapon"), Holding::Unobserved);
        assert!(hands.resolve(None).is_err());
        assert_eq!(hands.resolve(Some(0)).unwrap(), 0);
        assert_eq!(hands.resolve(Some(2)).unwrap(), 2);
        assert!(hands.resolve(Some(3)).is_err());
        hands.observe(Some("weapon"), Holding::Held);
        assert!(hands.resolve(Some(0)).is_err());
        assert_eq!(hands.resolve(Some(1)).unwrap(), 1);
        hands.observe(Some("shield"), Holding::Unobserved);
        assert!(hands.resolve(Some(1)).is_err());
        assert_eq!(hands.resolve(Some(2)).unwrap(), 2);
    }
}
