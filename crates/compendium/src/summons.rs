//! Data for a creature granted by a pinned spell or item property.
use crate::builder::EntryRef;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Action {
    Action,
    BonusAction,
    Free,
}

impl Action {
    pub fn pool(self) -> Option<&'static str> {
        match self {
            Self::Action => Some("action"),
            Self::BonusAction => Some("bonusAction"),
            Self::Free => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Initiative {
    Independent,
    WithController,
    AfterController,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum ConcentrationEnd {
    Dismiss,
    LoseControl,
    KeepControl,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum DurationAnchor {
    Caster,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Recast {
    ReplaceActive,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Variations {
    pub creature_type: Option<String>,
    pub alignment: Option<String>,
    #[serde(default)]
    pub shares_controller_languages: bool,
    #[serde(default)]
    pub action_descriptions: Vec<ActionDescription>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ActionDescription {
    pub index: usize,
    pub description: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ItemActivation {
    pub action: Action,
    #[serde(default)]
    pub requires_equipped: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub requires_held: bool,
    pub instance_property: Option<String>,
    #[serde(default)]
    pub limit_per_creator: bool,
    #[serde(default)]
    pub recover_at_dawn: bool,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Definition {
    pub version: u8,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stat_block: Option<EntryRef>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub variants: Vec<SummonVariant>,
    pub initiative: Initiative,
    pub max_active: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub recast: Option<Recast>,
    pub range_feet: u32,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub requires_visible_space: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub shares_resistance: bool,
    #[serde(default)]
    pub ends_at_zero: bool,
    #[serde(default)]
    pub ends_on_death: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub persists_between_encounters: bool,
    pub duration_minutes: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub duration_anchor: Option<DurationAnchor>,
    pub dismiss_action: Option<Action>,
    pub concentration_end: Option<ConcentrationEnd>,
    pub item_activation: Option<ItemActivation>,
    #[serde(default)]
    pub variations: Variations,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SummonVariant {
    pub id: String,
    pub name: String,
    pub stat_block: EntryRef,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PhaseSummon {
    pub stat_block: EntryRef,
    pub range_feet: u32,
    pub variants: Vec<PhaseSummonVariant>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PhaseSummonVariant {
    pub name: String,
    pub action_index: usize,
}

impl PhaseSummon {
    pub fn valid(&self) -> bool {
        let mut indexes = std::collections::BTreeSet::new();
        (1..=6).contains(&self.variants.len())
            && self.range_feet <= 52800
            && self.variants.iter().all(|variant| {
                indexes.insert(variant.action_index)
                    && variant.action_index <= 255
                    && (1..=100).contains(&variant.name.trim().chars().count())
                    && !variant.name.chars().any(char::is_control)
            })
    }
}

impl Definition {
    pub fn provider(&self, variant: Option<&str>) -> Option<&EntryRef> {
        match (self.stat_block.as_ref(), variant) {
            (Some(provider), None) if self.variants.is_empty() => Some(provider),
            (None, Some(id)) => self
                .variants
                .iter()
                .find(|row| row.id == id)
                .map(|row| &row.stat_block),
            _ => None,
        }
    }

    pub fn tracks_caster_duration(&self) -> bool {
        self.duration_minutes.is_some()
            && self.concentration_end == Some(ConcentrationEnd::Dismiss)
            && (!self.variants.is_empty() || self.duration_anchor == Some(DurationAnchor::Caster))
    }

    fn matches_cast_duration(&self, data: &serde_json::Value) -> bool {
        let Some(expected) = self
            .duration_minutes
            .and_then(|minutes| minutes.checked_mul(10))
        else {
            return false;
        };
        let duration_matches = |record: &serde_json::Value| {
            record["concentration"] == true
                && crate::magic::timed_concentration_rounds(&record["duration"]) == Some(expected)
        };
        duration_matches(data)
            && data["castDurationSteps"]
                .as_array()
                .is_none_or(|steps| steps.iter().all(duration_matches))
    }

    pub(crate) fn valid_source(&self, kind: &str, data: &serde_json::Value) -> bool {
        let concentrated = data["concentration"] == true
            || data["castDurationSteps"]
                .as_array()
                .is_some_and(|steps| steps.iter().any(|step| step["concentration"] == true));
        let source = match kind {
            "magic-item" => self.item_activation.is_some() && self.concentration_end.is_none(),
            "spell" => {
                self.item_activation.is_none() && concentrated == self.concentration_end.is_some()
            }
            _ => false,
        };
        let mut indexes = std::collections::BTreeSet::new();
        let mut choices = std::collections::BTreeSet::new();
        let providers = self.stat_block.is_some() && self.variants.is_empty()
            || self.stat_block.is_none()
                && kind == "spell"
                && (1..=24).contains(&self.variants.len())
                && self.variants.iter().all(|variant| {
                    choices.insert(&variant.id)
                        && !variant.name.trim().is_empty()
                        && !variant.name.chars().any(char::is_control)
                });
        source
            && providers
            && (self.recast.is_none()
                || (kind == "spell"
                    && !concentrated
                    && self.max_active == Some(1)
                    && self.duration_minutes.is_none()
                    && data["duration"]["kind"] == "instantaneous"
                    && data["castTraits"]["automaticProjectiles"] != true
                    && data["castDurationSteps"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .all(|step| step["duration"]["kind"] == "instantaneous")))
            && (self.duration_anchor.is_none()
                || (kind == "spell"
                    && self.stat_block.is_some()
                    && self.tracks_caster_duration()
                    && self.matches_cast_duration(data)))
            && (!self.shares_resistance
                || (!self.variants.is_empty()
                    && self.duration_minutes.is_some()
                    && self.concentration_end == Some(ConcentrationEnd::Dismiss)))
            && self.item_activation.as_ref().is_none_or(|activation| {
                !activation.limit_per_creator || activation.instance_property.is_some()
            })
            && self
                .variations
                .action_descriptions
                .iter()
                .all(|edit| indexes.insert(edit.index))
            && (self.concentration_end != Some(ConcentrationEnd::LoseControl)
                || self.duration_minutes.is_some())
    }
}
