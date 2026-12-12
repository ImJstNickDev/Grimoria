use super::{saving_throw, target_usage};
use grimoria_compendium::{
    builder::EntryRef,
    magic::{Edition, Roll},
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

#[derive(Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum Mode {
    Cantrip,
    Ritual,
    Slot,
    Pact,
    Resource,
    Item,
    DmException,
}

#[derive(Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub(super) enum Target {
    #[serde(rename = "self")]
    Caster,
    Person {
        id: Uuid,
    },
    Creature {
        id: Uuid,
    },
    Object {
        id: Uuid,
    },
    Description {
        text: String,
    },
    Area {
        text: String,
    },
}

#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Attestations {
    pub voice: bool,
    pub hands: bool,
    pub material: bool,
    pub ritual_time: bool,
    pub casting_time: bool,
    pub table_turn: bool,
    pub wild_shape: bool,
    pub occupied_by_weapon_or_shield: bool,
    pub tool_proficiency: bool,
    pub own_focus_work: bool,
    pub armor_training: bool,
    pub sequence_complete: bool,
    pub no_casting_ability: bool,
    pub tracked_creature_present: bool,
}

#[derive(Clone, Default, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct MetaChoices {
    #[serde(default)]
    pub target_indices: Vec<usize>,
    pub from_damage: Option<grimoria_compendium::hit_points::DamageType>,
    pub to_damage: Option<grimoria_compendium::hit_points::DamageType>,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct MaterialPartSelection {
    pub index: usize,
    pub item_id: Option<Uuid>,
    #[serde(default)]
    pub attested: bool,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct CreatedMaterialSelection {
    pub object_id: Uuid,
    pub object_revision: i32,
    pub part_index: Option<usize>,
    pub attested: bool,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Selection {
    pub spell: EntryRef,
    pub source: EntryRef,
    pub mode: Mode,
    pub level: u8,
    pub resource_id: Option<Uuid>,
    pub item_id: Option<Uuid>,
    pub grant_choice_id: Option<Uuid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub casting_time_variant: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub damage_scaling_component: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub summon_variant: Option<String>,
    #[serde(default)]
    pub targets: Vec<Target>,
    #[serde(default)]
    pub allocations: Vec<u16>,
    pub focus_id: Option<Uuid>,
    pub material_id: Option<Uuid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created_material: Option<CreatedMaterialSelection>,
    #[serde(default)]
    pub material_parts: Vec<MaterialPartSelection>,
    #[serde(default)]
    pub consume_optional_material: bool,
    #[serde(default)]
    pub attestations: Attestations,
    #[serde(default)]
    pub metamagic: Vec<EntryRef>,
    #[serde(default)]
    pub meta_choices: MetaChoices,
    pub turn_pool: Option<String>,
    pub recorded_action: Option<Uuid>,
    pub reaction_id: Option<Uuid>,
    pub exception_reason: Option<String>,
}

impl Selection {
    pub(super) fn with_created_material(
        &self,
        material: &CreatedMaterialSelection,
        requires_focus: bool,
    ) -> Self {
        let mut choice = self.clone();
        if !requires_focus {
            choice.focus_id = None;
        }
        if let Some(index) = material.part_index {
            choice.material_parts.retain(|part| part.index != index);
        } else {
            choice.material_id = None;
        }
        choice.created_material = Some(material.clone());
        choice
    }
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct ResourceCost {
    pub resource_id: Uuid,
    pub name: String,
    pub cost: u32,
    pub remaining: u64,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct OptionView {
    pub spell: EntryRef,
    pub spell_name: String,
    pub source: EntryRef,
    pub source_name: String,
    pub mode: Mode,
    pub level: u8,
    pub edition: Edition,
    pub resource_id: Option<Uuid>,
    pub item_id: Option<Uuid>,
    pub grant_choice_id: Option<Uuid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub casting_time_variant: Option<usize>,
    pub cost: u32,
    pub consume_item: bool,
    pub remaining: Option<u64>,
    pub available: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub additional_costs: Vec<ResourceCost>,
    pub armor_training: Option<bool>,
    pub ability: Option<String>,
    pub save_dc: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub saving_throw: Option<saving_throw::SavingThrow>,
    pub attack_bonus: Option<i32>,
    pub attack_bonus_dice: Vec<crate::platform::game::effects::BonusDie>,
    pub attack_mode: &'static str,
    pub formula: Option<Roll>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub damage_profile: Vec<grimoria_compendium::magic::DamageRoll>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub damage_upcast: Option<grimoria_compendium::magic::DamageUpcast>,
    pub casting_time: Value,
    pub additional_casting_minutes: u8,
    pub requires_casting_time_attestation: bool,
    pub components: Value,
    pub range: Value,
    pub duration: Value,
    pub concentration: bool,
    pub applies_effect: bool,
    pub meta_profile: grimoria_compendium::magic::SpellTraits,
    pub effective_level: u8,
    pub focuses: Vec<Value>,
    pub required_focus: Option<grimoria_compendium::magic::RequiredFocus>,
    pub component_exceptions: Vec<String>,
    pub target_limit: Option<Value>,
    pub target_scope: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target_usage: Option<target_usage::Rule>,
    pub requires_no_casting_ability_attestation: bool,
    pub compatible_metamagic: Vec<EntryRef>,
}

impl OptionView {
    pub(super) fn costs(&self) -> impl Iterator<Item = (Uuid, u32)> + '_ {
        self.resource_id
            .map(|id| (id, self.cost))
            .into_iter()
            .chain(
                self.additional_costs
                    .iter()
                    .map(|row| (row.resource_id, row.cost)),
            )
            .filter(|(_, cost)| *cost > 0)
    }

    pub fn matches(&self, chosen: &Selection) -> bool {
        self.source == chosen.source
            && self.spell == chosen.spell
            && self.level == chosen.level
            && self.mode == chosen.mode
            && self.resource_id == chosen.resource_id
            && self.item_id == chosen.item_id
            && self.grant_choice_id == chosen.grant_choice_id
            && self.casting_time_variant == chosen.casting_time_variant
    }

    pub(super) fn with_casting_times(self, alternatives: &Value) -> Vec<Self> {
        let mut rows = vec![self];
        for (index, time) in super::resources::rows(alternatives).enumerate() {
            if time == &rows[0].casting_time {
                continue;
            }
            rows.push(Self {
                casting_time: time.clone(),
                casting_time_variant: Some(index),
                ..rows[0].clone()
            });
        }
        rows
    }

    pub fn turn_pool(&self) -> Option<&'static str> {
        if self.mode == Mode::Ritual {
            return None;
        }
        match self.casting_time["unit"].as_str()? {
            "action" => Some("action"),
            "bonus-action" => Some("bonusAction"),
            "reaction" => Some("reaction"),
            _ => None,
        }
    }

    pub fn requires_continuous_casting(&self) -> bool {
        self.mode == Mode::Ritual
            || matches!(
                self.casting_time["unit"].as_str(),
                Some("round" | "minute" | "hour" | "day")
            )
            || self.casting_time["unit"] == "action"
                && self.casting_time["amount"].as_u64().unwrap_or(1) > 1
    }
}

pub(super) fn core_edition(report: &Value, source: Edition) -> Edition {
    match report["originRules"].as_str() {
        Some("2024") => Edition::Revised,
        Some("2014") => Edition::Classic,
        _ => source,
    }
}
