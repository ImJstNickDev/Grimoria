//! Deterministic Character Builder over an already authorized, versioned catalog.
use std::cell::OnceCell;
use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::Relation;

pub(crate) mod armor_training;
mod choices;
mod dynamic_choices;
mod mechanics;
mod origin;
mod origin_abilities;
mod profile;
mod progression;
mod rest_proficiency;
mod shop;
mod stats;

pub use armor_training::ArmorTraining;
pub use choices::proficiency_equivalences;
pub use dynamic_choices::{
    PreparationOptions, legacy_asi_printing_options, preparation_options,
    preparation_options_with_modifier, preparation_rank,
};
pub use mechanics::{Ability, CastingFeature, Modifier, ModifierOperation, Prerequisite, Target};
pub use origin::guided_background_issue;
pub use origin_abilities::{
    INVALID_ALLOCATION, OriginAbilityAllocation, OriginAbilityCombination, OriginAbilityPlan,
};
pub use profile::{CharacterProfile, ProfileAlignment, ProfileMeasure, ProfileValue};
pub use progression::{LevelStep, ReplacementInput};
pub use rest_proficiency::{
    RestProficiencyOption, RestProficiencyOptions, rest_proficiency_profile,
};
pub use shop::{Coin, PurchaseInput, Shop};
pub use stats::runtime::{
    ProficiencyRank, QualifiedDefense, RuntimeSources, RuntimeStatistics,
    derive_runtime_statistics, qualified_defenses,
};
pub use stats::{
    AbilityAssignment, AbilityEvaluation, AbilityMethod, Contribution, DerivedResource,
    DerivedStatistics, DerivedValue, PointBuy, Proficiency, WeaponMastery,
};

#[derive(Clone, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct EntryRef {
    pub pack_id: String,
    pub pack_version: String,
    pub entry_id: String,
    pub revision: i32,
}

impl EntryRef {
    pub fn key(&self) -> String {
        format!(
            "{}@{}@{}@{}",
            self.entry_id, self.pack_id, self.pack_version, self.revision
        )
    }
}

/// The server supplies only content visible to the requesting member. A historical
/// reference can participate in replay but may not be offered as a fresh selection.
#[derive(Clone, Debug)]
pub struct CatalogEntry {
    pub reference: EntryRef,
    pub kind: String,
    pub name: String,
    pub edition: String,
    pub homebrew: bool,
    pub data: Value,
    pub relations: Vec<Relation>,
    pub dependencies: BTreeMap<String, String>,
    pub selectable: bool,
    pub operational: OperationalBindings,
}

#[derive(Clone, Debug, Default)]
pub struct OperationalBindings {
    pub provider: bool,
    pub grants: BTreeMap<String, EntryRef>,
    pub qualified_grants: BTreeMap<String, BTreeMap<String, EntryRef>>,
}

/// Classify a candidate from the already authorized catalog. Callers must also
/// enforce the campaign lock and availability of its exact revision.
pub fn is_skill_or_tool_proficiency(kind: &str, data: &Value) -> bool {
    kind == "skill"
        || kind == "equipment"
            && (matches!(data["category"].as_str(), Some("tool" | "gaming-set"))
                || mechanics::values(data, "tags").iter().any(|tag| tag == "t")
                || mechanics::values(data, "semanticTags").iter().any(|tag| {
                    matches!(
                        tag.as_str(),
                        Some(
                            "grimoria:focus/artisan-tool"
                                | "grimoria:focus/instrument"
                                | "grimoria:focus/thieves-tools"
                        )
                    )
                }))
}

pub(crate) struct Catalog<'a> {
    entries: BTreeMap<&'a EntryRef, &'a CatalogEntry>,
    by_id: BTreeMap<&'a str, Vec<&'a CatalogEntry>>,
    historical: BTreeSet<EntryRef>,
    feat_equivalents: OnceCell<BTreeMap<EntryRef, EntryRef>>,
}

impl<'a> Catalog<'a> {
    fn new(rows: &'a [CatalogEntry]) -> Self {
        let entries: BTreeMap<_, _> = rows.iter().map(|row| (&row.reference, row)).collect();
        let mut by_id = BTreeMap::<_, Vec<_>>::new();
        for row in entries.values() {
            by_id
                .entry(row.reference.entry_id.as_str())
                .or_default()
                .push(*row);
        }
        Self {
            entries,
            by_id,
            historical: BTreeSet::new(),
            feat_equivalents: OnceCell::new(),
        }
    }

    pub(crate) fn entries(&self) -> impl Iterator<Item = &'a CatalogEntry> + '_ {
        self.entries.values().copied()
    }

    pub(crate) fn get(&self, reference: &EntryRef) -> Option<&'a CatalogEntry> {
        self.entries.get(reference).copied()
    }

    pub(crate) fn is_selectable(&self, reference: &EntryRef) -> bool {
        self.get(reference)
            .is_some_and(|entry| entry.selectable && !entry.operational.provider)
    }

    fn with_history(mut self, references: &BTreeSet<EntryRef>) -> Self {
        self.historical.clone_from(references);
        self
    }

    pub(crate) fn target(&self, source: &EntryRef, id: &str) -> Option<&'a CatalogEntry> {
        let source = self.get(source)?;
        self.target_matching(source, id, |row| {
            !row.operational.provider
                && (row.selectable
                    || !source.selectable && !source.operational.provider
                    || self.historical.contains(&row.reference))
        })
    }

    pub(crate) fn grant_target(
        &self,
        source: &EntryRef,
        id: &str,
        path: Option<&str>,
    ) -> Option<(&'a CatalogEntry, Option<&'a str>)> {
        let owner = self.get(source)?;
        if let Some(path) = path {
            if let Some((path, targets)) = owner.operational.qualified_grants.get_key_value(path)
                && let Some(reference) = targets.get(id)
            {
                return self.get(reference).map(|row| (row, Some(path.as_str())));
            }
        } else if let Some(reference) = owner.operational.grants.get(id) {
            return self.get(reference).map(|row| (row, None));
        }
        (!owner.operational.provider)
            .then(|| self.target(source, id).map(|row| (row, None)))
            .flatten()
    }

    fn target_matching(
        &self,
        source: &CatalogEntry,
        id: &str,
        allowed: impl Fn(&&CatalogEntry) -> bool,
    ) -> Option<&'a CatalogEntry> {
        let rows = self.by_id.get(id)?;
        if let Some(local) = rows.iter().copied().filter(&allowed).find(|row| {
            row.reference.pack_id == source.reference.pack_id
                && row.reference.pack_version == source.reference.pack_version
        }) {
            return Some(local);
        }

        let mut dependencies = rows.iter().copied().filter(allowed).filter(|row| {
            source.dependencies.get(&row.reference.pack_id) == Some(&row.reference.pack_version)
        });
        let choice = dependencies.next()?;
        dependencies.next().is_none().then_some(choice)
    }

    /// Alternate identities share an acquisition rule while benefits keep their pinned refs.
    fn equivalents(&self, includes: fn(&str) -> bool) -> BTreeMap<EntryRef, EntryRef> {
        let mut groups = BTreeMap::<_, BTreeSet<_>>::new();
        let mut connect = |left, right| {
            groups.entry(left).or_default().insert(right);
            groups.entry(right).or_default().insert(left);
        };
        for revisions in self.by_id.values().filter(|rows| rows.len() > 1) {
            let mut releases = BTreeMap::new();
            for row in revisions.iter().filter(|row| includes(&row.kind)) {
                if let Some(previous) = releases.insert(&row.reference.pack_id, &row.reference) {
                    connect(previous, &row.reference);
                }
            }
        }
        for row in self.entries().filter(|row| includes(&row.kind)) {
            for edge in &row.relations {
                if !matches!(edge.kind.as_str(), "revisionOf" | "equivalentTo") {
                    continue;
                }
                let target = self.target(&row.reference, &edge.target).or_else(|| {
                    // A DM-authorized older feat may be loaded solely for this sheet.
                    // Its exact dependency still identifies a reprint for acquisition.
                    (row.kind == "feat")
                        .then(|| self.target_matching(row, &edge.target, |_| true))
                        .flatten()
                });
                if let Some(other) = target.filter(|other| other.kind == row.kind) {
                    connect(&row.reference, &other.reference);
                }
            }
        }
        let mut canonical = BTreeMap::new();
        for root in groups.keys().copied() {
            let mut pending = vec![root];
            while let Some(member) = pending.pop() {
                if let std::collections::btree_map::Entry::Vacant(slot) =
                    canonical.entry(member.clone())
                {
                    slot.insert(root.clone());
                    pending.extend(groups[member].iter().copied());
                }
            }
        }
        canonical
    }

    fn feat_identity<'r>(&'r self, reference: &'r EntryRef) -> &'r EntryRef {
        self.feat_equivalents
            .get_or_init(|| self.equivalents(|kind| kind == "feat"))
            .get(reference)
            .unwrap_or(reference)
    }
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub enum OriginRules {
    #[default]
    #[serde(rename = "2024")]
    Compatibility2024,
    #[serde(rename = "historical")]
    Historical,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
pub enum OriginAbilityToken {
    A,
    B,
    C,
}

/// Ranks recorded on a transcribed sheet at its original level.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TranscribedProficiencies {
    pub ranks: BTreeMap<String, ProficiencyRank>,
    pub level: u8,
}

impl TranscribedProficiencies {
    pub fn skill_rank(&self, entry: &EntryRef) -> Option<ProficiencyRank> {
        let slug = stats::runtime::skill_key(&entry.entry_id)?;
        let key = format!("skill.{slug}");
        self.ranks
            .get(&key)
            .copied()
            .filter(|rank| rank.valid_for(&key))
    }
}

/// A recorded rest proficiency applied only while evaluating a particular advancement level.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AdvancementProficiency {
    pub source: EntryRef,
    pub choice_id: String,
    pub initial: EntryRef,
    pub selected: EntryRef,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct BuilderInput {
    pub species: Option<EntryRef>,
    pub background: Option<EntryRef>,
    pub classes: Vec<EntryRef>,
    pub abilities: Option<AbilityAssignment>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub origin_ability_allocation: Option<OriginAbilityAllocation>,
    /// Draft UI metadata. The allocator derives rules exclusively from choices or increases.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub origin_ability_tokens: BTreeMap<OriginAbilityToken, String>,
    pub choices: BTreeMap<String, Vec<String>>,
    pub equipped: Vec<EntryRef>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub purchases: Vec<PurchaseInput>,
    pub hp_rolls: BTreeMap<u8, u8>,
    pub replacements: BTreeMap<String, ReplacementInput>,
    #[serde(skip)]
    pub origin_rules: OriginRules,
    /// Only the campaign policy can open fresh legacy feat choices.
    #[serde(skip)]
    pub legacy_asi_feats: bool,
    /// Exact older printings authorized by Il Dungeon Master for fresh optional feat choices.
    #[serde(skip)]
    pub legacy_feat_printing_overrides: BTreeSet<EntryRef>,
    /// Choices supplied by the server from the already confirmed sheet.
    #[serde(skip)]
    pub confirmed_legacy_asi_choices: BTreeMap<String, Vec<String>>,
    #[serde(skip)]
    pub language_choice_permissions: BTreeSet<LanguageChoicePermission>,
    #[serde(skip)]
    pub acquired_language_choices: BTreeSet<LanguageChoicePermission>,
    #[serde(skip)]
    pub show_language_permission_candidates: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub profile: Option<CharacterProfile>,
    #[serde(skip)]
    pub historical_references: BTreeSet<EntryRef>,
    #[serde(skip)]
    pub transcribed_scores: BTreeMap<String, i32>,
    #[serde(skip)]
    pub transcribed_proficiencies: Option<TranscribedProficiencies>,
    /// Server-attested choices at confirmed levels, plus the active choices for a preview.
    #[serde(skip)]
    pub advancement_proficiencies: BTreeMap<u8, Vec<AdvancementProficiency>>,
    #[serde(skip)]
    pub overrides: BTreeMap<String, f64>,
    #[serde(skip)]
    pub prerequisite_waivers: BTreeSet<EntryRef>,
}

#[derive(Clone, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LanguageChoicePermission {
    pub choice_id: String,
    pub option_id: String,
    pub source: EntryRef,
    pub language: EntryRef,
}

impl BuilderInput {
    pub fn explicit_references(&self) -> impl Iterator<Item = &EntryRef> {
        self.species
            .iter()
            .chain(&self.background)
            .chain(&self.classes)
            .chain(&self.equipped)
            .chain(self.purchases.iter().map(|purchase| &purchase.entry))
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Diagnostic {
    pub path: String,
    pub code: String,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub count: Option<usize>,
}

impl Diagnostic {
    pub fn new(
        path: impl Into<String>,
        code: impl Into<String>,
        message: impl Into<String>,
    ) -> Self {
        Self {
            path: path.into(),
            code: code.into(),
            message: message.into(),
            count: None,
        }
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Benefit {
    Entry { entry: EntryRef, quantity: u64 },
    Proficiency { entry: EntryRef },
    Expertise { entry: EntryRef },
    WeaponMastery { entry: EntryRef, mastery: EntryRef },
    Modifier { modifier: Modifier },
    Resource { entry: EntryRef, amount: u64 },
    Rule { description: String },
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppliedGrant {
    pub source: EntryRef,
    pub level: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grant_path: Option<String>,
    pub benefit: Benefit,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub also_granted_by: Vec<GrantOrigin>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GrantOrigin {
    pub source: EntryRef,
    pub level: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grant_path: Option<String>,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ChoiceStep {
    Species,
    Class,
    Background,
    Abilities,
    Features,
    Proficiencies,
    Options,
    Hp,
    Spells,
    Equipment,
    Profile,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum SpellPurpose {
    Cantrips,
    Book,
    Prepared,
    Known,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum SpellSchoolChoice {
    Restricted,
    Unrestricted,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChoiceView {
    pub id: String,
    pub level: u8,
    pub source: EntryRef,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_name: Option<String>,
    pub label: String,
    pub step: ChoiceStep,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub subclass: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub lineage: bool,
    #[serde(skip)]
    pub skill_or_tool_proficiency: bool,
    pub equipment: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub equipment_note: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent_choice_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent_option_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub selection_track: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spell_purpose: Option<SpellPurpose>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spell_school_choice: Option<SpellSchoolChoice>,
    pub min: usize,
    pub max: usize,
    pub options: Vec<ChoiceOptionView>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChoiceOptionView {
    pub id: String,
    #[serde(skip)]
    pub authorized_printing: bool,
    #[serde(skip)]
    pub language_permission: Option<LanguageChoicePermission>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub entry: Option<EntryRef>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thumbnail_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spell_level: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub edition: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub family: Option<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub historical: bool,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    pub available: bool,
    pub issues: Vec<Diagnostic>,
    pub benefits: Vec<ChoiceBenefit>,
    pub pending_choices: Vec<ChoiceSummary>,
}

#[derive(Clone, Debug, Serialize)]
pub struct ChoiceBenefit {
    #[serde(flatten)]
    pub benefit: Benefit,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub coin: Option<Coin>,
    #[serde(
        rename = "proficiencyCategory",
        skip_serializing_if = "Option::is_none"
    )]
    pub proficiency_category: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct ChoiceSummary {
    pub label: String,
    pub min: usize,
    pub max: usize,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClassLevel {
    pub class: EntryRef,
    pub level: u8,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SubclassUnlocks {
    pub class: EntryRef,
    pub class_levels: Vec<u8>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReplacementView {
    pub id: String,
    pub level: u8,
    pub source: EntryRef,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_name: Option<String>,
    pub kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub selection_track: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub school_restriction: Option<ReplacementSchoolRestriction>,
    pub options: Vec<ChoiceOptionView>,
    pub candidates: Vec<ChoiceView>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReplacementSchoolRestriction {
    pub eligible_options: BTreeSet<String>,
    pub unrestricted_candidates: BTreeMap<String, BTreeSet<String>>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppliedReplacement {
    pub id: String,
    pub level: u8,
    pub source: EntryRef,
    pub removed: EntryRef,
    pub acquired: EntryRef,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AlwaysPreparedSpell {
    pub class: EntryRef,
    pub class_name: String,
    pub entry: EntryRef,
    pub source: EntryRef,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub grant_path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub grant_level: Option<u8>,
    pub source_name: String,
    pub name: String,
    pub spell_level: Option<u8>,
    pub releases_preparation: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GrantedSpell {
    pub entry: EntryRef,
    pub name: String,
    pub source: EntryRef,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub grant_path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub grant_level: Option<u8>,
    pub source_name: String,
    pub spell_level: Option<u8>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BuilderResult {
    #[serde(skip)]
    pub acquired_language_choices: BTreeSet<LanguageChoicePermission>,
    pub origin_rules: OriginRules,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub armor_training: Option<ArmorTraining>,
    pub origin_choices_need_review: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub origin_ability_plan: Option<OriginAbilityPlan>,
    #[serde(skip)]
    pub draft_origin_ability_allocation: Option<OriginAbilityAllocation>,
    pub complete: bool,
    pub issues: Vec<Diagnostic>,
    pub references: Vec<EntryRef>,
    pub levels: Vec<LevelStep>,
    pub class_levels: Vec<ClassLevel>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub subclass_unlocks: Vec<SubclassUnlocks>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub species_sizes: Vec<String>,
    pub choices: Vec<ChoiceView>,
    pub retained_choices: BTreeMap<String, Vec<String>>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub spell_selection_tracks: BTreeMap<String, BTreeSet<EntryRef>>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub formula_preparation_sources: BTreeSet<EntryRef>,
    pub replacements: Vec<ReplacementView>,
    pub applied_replacements: Vec<AppliedReplacement>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub always_prepared_spells: Vec<AlwaysPreparedSpell>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub granted_spells: Vec<GrantedSpell>,
    pub retained_replacements: BTreeMap<String, ReplacementInput>,
    pub abilities: Option<AbilityEvaluation>,
    pub stats: DerivedStatistics,
    pub grants: Vec<AppliedGrant>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shop: Option<Shop>,
    #[serde(skip)]
    pub standard_coins: BTreeMap<EntryRef, Coin>,
}

pub fn evaluate(catalog: &[CatalogEntry], input: &BuilderInput) -> BuilderResult {
    choices::evaluate(
        &Catalog::new(catalog).with_history(&input.historical_references),
        input,
        0,
        false,
    )
}

pub fn evaluate_draft(
    catalog: &[CatalogEntry],
    input: &BuilderInput,
    saved_allocation: Option<&OriginAbilityAllocation>,
) -> BuilderResult {
    origin_abilities::evaluate(
        &Catalog::new(catalog).with_history(&input.historical_references),
        input,
        saved_allocation,
    )
}

/// In a transcription the past need not be reconstructed. This leaves historical
/// choices optional while applying any known previous choices at their own levels.
pub fn evaluate_advancement(
    catalog: &[CatalogEntry],
    input: &BuilderInput,
    baseline: u8,
) -> BuilderResult {
    choices::evaluate(
        &Catalog::new(catalog).with_history(&input.historical_references),
        input,
        baseline,
        true,
    )
}
