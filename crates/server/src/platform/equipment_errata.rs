//! Effective definitions for historical archives with flattened item modifiers.

use grimoria_compendium::{
    rules::{
        AttackMode, Definition, Expr, ItemState, Operation, Predicate, RuleContribution, Stat,
        ThresholdComparison, Trigger,
    },
    semantic::{ARMOR, SHIELD},
};
use serde_json::Value;

pub(super) const BOW_TAG: &str = "grimoria:weapon/bow";

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum EquipmentRule {
    ArrowCatchingShield,
    BloodrageGreataxe,
    BracersOfArchery,
    BracersOfDefense,
    UnboundTemplate,
    VariantModel,
    DeferredArmorBonus(i64),
    PlantedAura,
    MissileAttractionShield,
    StaffOfPower,
    SwordOfKas,
}

impl EquipmentRule {
    pub(super) fn for_entry(pack: &str, version: &str, id: &str, revision: i32) -> Option<Self> {
        let (archive, revision) = match version {
            "1.1.0" => (1, revision),
            "1.2.0" => (2, revision),
            "1.3.0" => (3, revision),
            "1.4.0" => (4, revision),
            "1.5.0" => (5, revision),
            _ => (
                5,
                grimoria_compendium::legacy::equipment_revision(pack, version, id, revision)?,
            ),
        };
        match (pack, id) {
            (
                "official.book-of-many-things",
                "magic-item.book-of-many-things.bloodrage-greataxe",
            ) if revision == 1 => Some(Self::BloodrageGreataxe),
            (
                "official.dmg",
                "magic-item.dmg.armor-of-vulnerability-bludgeoning"
                | "magic-item.dmg.armor-of-vulnerability-piercing"
                | "magic-item.dmg.armor-of-vulnerability-slashing",
            ) if archive == 5 && revision == 1 => Some(Self::UnboundTemplate),
            ("official.dmg", id) if revision == archive => match id {
                "magic-item.dmg.arrow-catching-shield" => Some(Self::ArrowCatchingShield),
                "magic-item.dmg.bracers-of-archery" => Some(Self::BracersOfArchery),
                "magic-item.dmg.bracers-of-defense" => Some(Self::BracersOfDefense),
                "magic-item.dmg.defender"
                    if matches!(
                        version,
                        "1.6.0-alpha.12.consolidated.1" | "1.6.0-alpha.13.consolidated.1"
                    ) =>
                {
                    Some(Self::VariantModel)
                }
                "magic-item.dmg.defender"
                | "magic-item.dmg.armor-of-vulnerability"
                | "magic-item.dmg.dragon-scale-mail"
                | "magic-item.dmg.demon-armor"
                | "magic-item.dmg.dwarven-plate"
                | "magic-item.dmg.efreeti-chain"
                | "magic-item.dmg.elven-chain"
                | "magic-item.dmg.plus-1-armor"
                | "magic-item.dmg.plus-2-armor"
                | "magic-item.dmg.plus-3-armor"
                | "magic-item.dmg.plus-1-shield"
                | "magic-item.dmg.plus-2-shield"
                | "magic-item.dmg.plus-3-shield" => Some(Self::UnboundTemplate),
                "magic-item.dmg.ioun-stone-protection" => Some(Self::DeferredArmorBonus(1)),
                "magic-item.dmg.rod-of-alertness" => Some(Self::PlantedAura),
                "magic-item.dmg.shield-of-missile-attraction" => {
                    Some(Self::MissileAttractionShield)
                }
                "magic-item.dmg.staff-of-power" => Some(Self::StaffOfPower),
                "magic-item.dmg.sword-of-kas" => Some(Self::SwordOfKas),
                _ => None,
            },
            ("official.fizban", "magic-item.fizban.scaled-ornament") if revision == 1 => {
                Some(Self::UnboundTemplate)
            }
            ("official.fizban", "magic-item.fizban.platinum-scarf") if revision == 1 => {
                Some(Self::DeferredArmorBonus(1))
            }
            ("official.tasha", "magic-item.tasha.teeth-of-dahlver-nar") if revision == archive => {
                Some(Self::DeferredArmorBonus(2))
            }
            _ => None,
        }
    }

    pub(super) fn for_item(definition: &Value) -> Option<Self> {
        let reference = definition.get("reference")?;
        Self::for_entry(
            reference["packId"].as_str()?,
            reference["packVersion"].as_str()?,
            reference["entryId"].as_str()?,
            reference["revision"].as_i64()?.try_into().ok()?,
        )
    }

    pub(super) fn wears_bracers(self) -> bool {
        matches!(self, Self::BracersOfArchery | Self::BracersOfDefense)
    }

    pub(super) fn passive_definition(self) -> Option<Definition> {
        let add_two = |stat| RuleContribution {
            stat,
            operation: Operation::Add,
            value: Some(Expr::Constant { value: 2 }),
        };
        let item_state = |state| Predicate::ItemState { state };
        let not_equipped = |tag: &str| Predicate::Not {
            term: Box::new(Predicate::EquippedTag { tag: tag.into() }),
        };
        let equipped = item_state(ItemState::Equipped);
        let attuned = item_state(ItemState::Attuned);
        let (terms, contributions) = match self {
            Self::ArrowCatchingShield => (
                vec![
                    equipped,
                    attuned,
                    item_state(ItemState::Held),
                    Predicate::IncomingAttackMode {
                        mode: AttackMode::Ranged,
                    },
                ],
                vec![add_two(Stat::DefenseArmorClass)],
            ),
            Self::BracersOfDefense => (
                vec![equipped, attuned, not_equipped(ARMOR), not_equipped(SHIELD)],
                vec![add_two(Stat::ArmorClass)],
            ),
            Self::BracersOfArchery => (
                vec![
                    equipped,
                    attuned,
                    Predicate::AttackWeaponTag {
                        tag: BOW_TAG.into(),
                    },
                ],
                vec![
                    add_two(Stat::WeaponDamage),
                    RuleContribution {
                        stat: Stat::WeaponProficiency,
                        operation: Operation::Grant,
                        value: None,
                    },
                ],
            ),
            Self::BloodrageGreataxe => (
                vec![
                    equipped,
                    Predicate::AttackWithSource,
                    item_state(ItemState::Held),
                    Predicate::HpThreshold {
                        percent: 50,
                        comparison: ThresholdComparison::AtOrBelow,
                    },
                ],
                vec![add_two(Stat::WeaponAttack), add_two(Stat::WeaponDamage)],
            ),
            _ => return None,
        };
        Some(Definition {
            version: 1,
            trigger: Trigger::ItemPassive,
            cost: None,
            requires: Some(Predicate::All { terms }),
            duration_rounds: None,
            ends_on_table_event: None,
            contributions,
        })
    }

    pub(super) fn catalog_only(self) -> bool {
        matches!(self, Self::UnboundTemplate | Self::VariantModel)
    }

    pub(super) fn requires_concrete_variant(self) -> bool {
        self == Self::VariantModel
    }

    pub(super) fn suppresses(self, modifier: &Value) -> bool {
        if self.catalog_only() {
            return true;
        }
        let statistic = modifier["stat"].as_str();
        let value = modifier["value"].as_i64();
        modifier["operation"] == "add"
            && match self {
                Self::ArrowCatchingShield | Self::BracersOfDefense => {
                    statistic == Some("armorClass") && value == Some(2)
                }
                Self::DeferredArmorBonus(expected) => {
                    statistic == Some("armorClass") && value == Some(expected)
                }
                Self::BloodrageGreataxe => {
                    matches!(statistic, Some("attack" | "damage")) && value == Some(2)
                }
                Self::BracersOfArchery => statistic == Some("damage") && value == Some(2),
                Self::PlantedAura => {
                    matches!(statistic, Some("armorClass" | "savingThrow")) && value == Some(1)
                }
                Self::StaffOfPower => {
                    matches!(
                        statistic,
                        Some("armorClass" | "savingThrow" | "spellAttack")
                    ) && value == Some(2)
                }
                Self::SwordOfKas => {
                    matches!(statistic, Some("attack" | "damage")) && value == Some(3)
                }
                Self::UnboundTemplate | Self::VariantModel | Self::MissileAttractionShield => false,
            }
    }

    pub(super) fn project_data(self, data: &mut Value) {
        let Some(fields) = data.as_object_mut() else {
            return;
        };
        if let Some(modifiers) = fields.get_mut("modifiers").and_then(Value::as_array_mut) {
            modifiers.retain(|modifier| !self.suppresses(modifier));
            if modifiers.is_empty() {
                fields.remove("modifiers");
            }
        }
        if self.catalog_only() {
            fields.remove("base");
        }
    }

    pub(super) fn project_mechanics(self, mechanics: &mut Value) {
        if let Some(data) = mechanics.get_mut("data") {
            self.project_data(data);
        }
        if self.catalog_only()
            && let Some(fields) = mechanics.as_object_mut()
        {
            for key in ["baseKind", "baseData", "baseReleaseId", "baseEntryId"] {
                fields.remove(key);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn preview_groups_hide_nominal_mechanics_without_touching_concrete_variants() {
        for (version, revision) in [
            ("1.6.0-alpha.1", 6),
            ("1.6.0-alpha.2", 7),
            ("1.6.0-alpha.3", 8),
        ] {
            for (pack, group, group_revision, concrete) in [
                (
                    "official.dmg",
                    "magic-item.dmg.dragon-scale-mail",
                    revision,
                    "magic-item.dmg.black-dragon-scale-mail",
                ),
                (
                    "official.fizban",
                    "magic-item.fizban.scaled-ornament",
                    1,
                    "magic-item.fizban.stirring-scaled-ornament",
                ),
            ] {
                let rule = EquipmentRule::for_entry(pack, version, group, group_revision).unwrap();
                assert!(rule.catalog_only());
                let mut mechanics = json!({
                    "kind":"magic-item","baseKind":"armor","baseData":{"armorClass":14},
                    "data":{"attunement":true,"base":{"target":"armor.synthetic.scale"},
                        "modifiers":[{"stat":"armorClass","operation":"add","value":1}]}
                });
                rule.project_mechanics(&mut mechanics);
                assert_eq!(
                    mechanics,
                    json!({"kind":"magic-item","data":{"attunement":true}})
                );
                assert!(EquipmentRule::for_entry(pack, version, concrete, 1).is_none());
                assert!(
                    EquipmentRule::for_entry(pack, version, group, group_revision + 1).is_none()
                );
                assert!(
                    EquipmentRule::for_entry(pack, "1.6.0-alpha.30", group, group_revision)
                        .is_none()
                );
            }
        }
    }

    #[test]
    fn preview_contextual_items_keep_exactly_one_source_of_mechanics() {
        let shield = "magic-item.dmg.arrow-catching-shield";
        let dmg = "official.dmg";
        assert!(
            EquipmentRule::for_entry(dmg, "1.6.0-alpha.1", shield, 6)
                .unwrap()
                .passive_definition()
                .is_some()
        );
        assert!(EquipmentRule::for_entry(dmg, "1.6.0-alpha.2", shield, 7).is_none());
        assert!(EquipmentRule::for_entry(dmg, "1.6.0-alpha.3", shield, 8).is_none());
        assert!(
            EquipmentRule::for_entry(dmg, "1.6.0-alpha.3", "magic-item.dmg.bracers-of-defense", 8)
                .is_none()
        );
    }

    #[test]
    fn consolidated_equipment_projection_applies_only_the_recorded_errata() {
        let dmg = "official.dmg";
        let consolidated = "1.6.0-alpha.10.consolidated.1";
        let wave_11 = "1.6.0-alpha.11.consolidated.1";
        let staff = "magic-item.dmg.staff-of-power";
        assert!(matches!(
            EquipmentRule::for_entry(dmg, consolidated, staff, 15),
            Some(EquipmentRule::StaffOfPower)
        ));
        assert!(EquipmentRule::for_entry(dmg, consolidated, staff, 14).is_none());
        assert!(EquipmentRule::for_entry(dmg, "1.6.0-alpha.10", staff, 15).is_none());
        assert!(EquipmentRule::for_entry(dmg, wave_11, staff, 16).is_none());

        let ioun_stone = "magic-item.dmg.ioun-stone-protection";
        assert!(matches!(
            EquipmentRule::for_entry(dmg, wave_11, ioun_stone, 16),
            Some(EquipmentRule::DeferredArmorBonus(1))
        ));
        assert!(EquipmentRule::for_entry(dmg, wave_11, ioun_stone, 15).is_none());
        assert!(EquipmentRule::for_entry("official.phb-2024", wave_11, ioun_stone, 16).is_none());
        assert!(EquipmentRule::for_entry(dmg, "1.6.0-alpha.11", ioun_stone, 16).is_none());
    }

    #[test]
    fn alpha_four_groups_use_their_cleaned_catalog_definitions() {
        let version = "1.6.0-alpha.4";
        let dmg = "official.dmg";
        assert!(
            EquipmentRule::for_entry(dmg, version, "magic-item.dmg.dragon-scale-mail", 9).is_none()
        );
        assert!(
            EquipmentRule::for_entry(
                "official.fizban",
                version,
                "magic-item.fizban.scaled-ornament",
                2
            )
            .is_none()
        );
        assert!(
            EquipmentRule::for_entry(dmg, version, "magic-item.dmg.defender", 9)
                .unwrap()
                .catalog_only()
        );
    }

    #[test]
    fn rebound_defender_models_expose_selection_without_static_bonuses() {
        for (version, revision) in [
            ("1.6.0-alpha.12.consolidated.1", 17),
            ("1.6.0-alpha.13.consolidated.1", 18),
        ] {
            let rule = EquipmentRule::for_entry(
                "official.dmg",
                version,
                "magic-item.dmg.defender",
                revision,
            )
            .unwrap();
            assert!(rule.catalog_only());
            assert!(rule.requires_concrete_variant());
            let mut data = json!({"attunement":true,"modifiers":[{"stat":"armorClass","operation":"add","value":1}]});
            rule.project_data(&mut data);
            assert_eq!(data, json!({"attunement":true}));
            assert!(
                EquipmentRule::for_entry(
                    "official.dmg",
                    version,
                    "magic-item.dmg.defender",
                    revision - 1
                )
                .is_none()
            );
        }
    }

    #[test]
    fn deferred_contributions_leave_other_item_data_intact() {
        let cases = [
            (
                "official.dmg",
                "magic-item.dmg.rod-of-alertness",
                5,
                "savingThrow",
                1,
            ),
            (
                "official.dmg",
                "magic-item.dmg.ioun-stone-protection",
                5,
                "armorClass",
                1,
            ),
            (
                "official.dmg",
                "magic-item.dmg.staff-of-power",
                5,
                "savingThrow",
                2,
            ),
            (
                "official.tasha",
                "magic-item.tasha.teeth-of-dahlver-nar",
                5,
                "armorClass",
                2,
            ),
            (
                "official.fizban",
                "magic-item.fizban.platinum-scarf",
                1,
                "armorClass",
                1,
            ),
        ];
        for (pack, item, revision, stat, modifier) in cases {
            let rule = EquipmentRule::for_entry(pack, "1.5.0", item, revision).unwrap();
            let mut view = json!({"attunement":true,"itemCasting":[{}],"modifiers":[
                {"stat":stat,"operation":"add","value":modifier},
                {"stat":"attack","operation":"add","value":2}
            ]});
            rule.project_data(&mut view);
            assert_eq!(
                view,
                json!({"attunement":true,"itemCasting":[{}],"modifiers":[
                    {"stat":"attack","operation":"add","value":2}
                ]})
            );
            assert!(EquipmentRule::for_entry("another.pack", "1.5.0", item, revision).is_none());
            assert!(EquipmentRule::for_entry(pack, "1.5.1", item, revision).is_none());
        }
    }
}
