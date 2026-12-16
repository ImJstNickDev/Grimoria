use std::collections::{BTreeMap, BTreeSet};

use serde::Deserialize;
use serde_json::{Value, json};

use super::mechanics::{Grant, PredicateContext, Target, invalid_rule, values};
use super::shop::{Shop, StartingGrant, standard_coins};
use super::stats::{self, ClassStatsInput, ProgressionStatsInput};
use super::{
    AlwaysPreparedSpell, AppliedGrant, AppliedReplacement, Benefit, BuilderInput, BuilderResult,
    Catalog, CatalogEntry, ChoiceOptionView, ChoiceStep, ChoiceView, ClassLevel, Diagnostic,
    EntryRef, GrantOrigin, GrantedSpell, Modifier, OriginRules, ProficiencyRank, ReplacementInput,
    ReplacementSchoolRestriction, ReplacementView, SpellPurpose, SpellSchoolChoice,
};
use super::{dynamic_choices, origin, progression};

mod gaming;
mod presentation;
pub(super) mod proficiencies;
mod spells;

/// Return the declared canonical proficiency identities of active and authorized historical entries.
pub fn proficiency_equivalences(entries: &[CatalogEntry]) -> BTreeMap<EntryRef, EntryRef> {
    let history = entries
        .iter()
        .filter(|entry| !entry.selectable)
        .map(|entry| entry.reference.clone())
        .collect();
    proficiencies::equivalents(&Catalog::new(entries).with_history(&history))
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Group {
    id: String,
    min: usize,
    max: usize,
    #[serde(default)]
    options: Vec<OptionRule>,
    selection: Option<proficiencies::Selection>,
    selection_track: Option<String>,
    spell_purpose: Option<SpellPurpose>,
    spell_school_choice: Option<SpellSchoolChoice>,
    label: Option<String>,
    step: Option<ChoiceStep>,
    equipment: Option<bool>,
    ability_increase_cap: Option<u8>,
    #[serde(default)]
    dynamic: bool,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct OptionRule {
    id: String,
    label: Option<String>,
    entry: Option<Target>,
    resolved_entry: Option<EntryRef>,
    #[serde(skip)]
    specialization: Option<proficiencies::Selection>,
    #[serde(skip)]
    authorized_printing: bool,
    #[serde(skip)]
    ability_increase_cap: Option<u8>,
    #[serde(skip)]
    source_path: Option<String>,
    #[serde(default)]
    requires_language_permission: bool,
    #[serde(skip)]
    language_permission: Option<super::LanguageChoicePermission>,
    #[serde(skip)]
    language_permitted: bool,
    exclude_track: Option<String>,
    requires_track: Option<String>,
    #[serde(default)]
    exclude_always_prepared: bool,
    #[serde(default)]
    exclude_owned: bool,
    #[serde(default)]
    prerequisites: Vec<Value>,
    #[serde(default)]
    grants: Vec<Value>,
    #[serde(default)]
    choices: Vec<Value>,
}

impl OptionRule {
    fn grants_target(&self, id: &str) -> bool {
        self.grants
            .iter()
            .any(|grant| grant["entry"]["target"] == id)
    }

    fn grant_path(&self, source: &CatalogEntry, index: usize) -> Option<String> {
        let option_path = self.source_path.as_deref()?;
        let original = source.data.pointer(option_path)?;
        let grant = self.grants.get(index)?;
        // Only a supported target at its original pointer can consume scoped consent.
        (matches!(grant["kind"].as_str(), Some("entry" | "proficiency"))
            && original["id"] == self.id
            && original["grants"].get(index) == Some(grant))
        .then(|| format!("{option_path}/grants/{index}/entry/target"))
    }
}

#[derive(Clone, Copy, PartialEq)]
enum ChoiceKind {
    Ordinary,
    Subclass,
    LegacyAsi,
}

struct Choice<'a> {
    id: String,
    source: &'a CatalogEntry,
    level: u8,
    subclass: bool,
    rule: Group,
    presentation: presentation::Presentation,
    parent: Option<presentation::ChoiceParent>,
    proficiency_owners: Vec<proficiencies::Key>,
    proficiency_choice: bool,
}

struct ProficiencyScope<'a> {
    owners: Vec<proficiencies::Key>,
    choice_source: &'a EntryRef,
}

struct Pending<'a> {
    entry: &'a CatalogEntry,
    source: &'a CatalogEntry,
    scope: String,
    quantity: u64,
    grant_path: Option<&'a str>,
    repeatable: bool,
    prepared_for: Option<&'a CatalogEntry>,
    projected_as_spell_choice: bool,
}

#[derive(Clone, Copy, Eq, Ord, PartialEq, PartialOrd)]
enum SelectionOrigin {
    Choice(usize),
    Replacement(usize),
}

#[derive(Clone)]
struct SelectedOption<'a> {
    origin: SelectionOrigin,
    option_id: String,
    entry: &'a CatalogEntry,
    unrestricted_school: bool,
}

#[derive(Clone)]
struct Declaration<'a> {
    id: String,
    level: u8,
    source: &'a CatalogEntry,
    rule: Value,
}

struct PendingSpecialization<'a> {
    source: &'a CatalogEntry,
    entry: &'a CatalogEntry,
    selection: proficiencies::Selection,
    scope: String,
}

struct PendingSkillTraining<'a> {
    source: &'a CatalogEntry,
    entry: Target,
    scope: String,
}

struct PendingResource<'a> {
    source: &'a CatalogEntry,
    resource: &'a CatalogEntry,
    amount: u64,
    min_level: u8,
    class: Option<&'a CatalogEntry>,
}

struct Evaluation<'a> {
    catalog: &'a Catalog<'a>,
    input: &'a BuilderInput,
    baseline: u8,
    replay: bool,
    starting_grants: Vec<StartingGrant<'a>>,
    starting_notes: Vec<(&'a EntryRef, String)>,
    pending_equipment: Vec<gaming::PendingEquipment<'a>>,
    level: u8,
    issues: Vec<Diagnostic>,
    unavailable_grants: BTreeMap<String, BTreeSet<UnavailableGrant<'a>>>,
    levels: Vec<super::LevelStep>,
    class_levels: BTreeMap<EntryRef, u8>,
    class_stats: Vec<ClassStatsInput<'a>>,
    subclasses: BTreeMap<EntryRef, &'a CatalogEntry>,
    choices: Vec<Choice<'a>>,
    choice_parents: BTreeMap<String, presentation::ChoiceParent>,
    choice_views: Vec<ChoiceView>,
    choice_keys: BTreeSet<String>,
    retained: BTreeMap<String, Vec<String>>,
    acquired_language_choices: BTreeSet<super::LanguageChoicePermission>,
    selected: Vec<SelectedOption<'a>>,
    tracks: BTreeMap<String, BTreeSet<EntryRef>>,
    preparation_limits: BTreeMap<EntryRef, u64>,
    always_prepared: BTreeMap<EntryRef, BTreeMap<EntryRef, Vec<AlwaysPreparedSpell>>>,
    granted_spells: BTreeMap<(EntryRef, EntryRef, Option<&'a str>), GrantedSpell>,
    acquired: BTreeSet<EntryRef>,
    unique_grants: BTreeMap<(u8, EntryRef), usize>,
    proficiency_rules: proficiencies::Rules,
    blocked_proficiencies: &'a proficiencies::Blocked,
    proficiency_owners: BTreeMap<String, ProficiencyScope<'a>>,
    pending_specializations: Vec<PendingSpecialization<'a>>,
    pending_skill_training: Vec<PendingSkillTraining<'a>>,
    pending_resources: Vec<PendingResource<'a>>,
    base_languages: Option<&'a CatalogEntry>,
    references: BTreeSet<EntryRef>,
    grants: Vec<AppliedGrant>,
    pending: Vec<Pending<'a>>,
    declarations: Vec<Declaration<'a>>,
    replacement_views: Vec<ReplacementView>,
    applied_replacements: Vec<AppliedReplacement>,
    retained_replacements: BTreeMap<String, ReplacementInput>,
    suppressed: &'a BTreeSet<(String, String)>,
    ability_scores: BTreeMap<String, i32>,
    transcribed: bool,
    superseded_origin_choices: BTreeSet<String>,
}

#[derive(Eq, Ord, PartialEq, PartialOrd)]
struct UnavailableGrant<'a> {
    source: &'a EntryRef,
    kind: &'static str,
    target: String,
    prepared_for: Option<String>,
    quantity: u64,
}

fn issue(path: &str, code: &str, message: impl Into<String>) -> Diagnostic {
    Diagnostic::new(path, code, message)
}

fn unavailable(path: &str) -> Diagnostic {
    issue(
        path,
        "reference_unavailable",
        "Voce di catalogo non disponibile.",
    )
}

fn already_acquired(path: &str) -> Diagnostic {
    issue(
        path,
        "already_acquired",
        "Questa opzione è già stata acquisita.",
    )
}

pub(super) fn is_equipment(kind: &str) -> bool {
    matches!(
        kind,
        "weapon" | "armor" | "shield" | "equipment" | "item" | "magic-item"
    )
}

fn label(id: &str) -> String {
    id.replace('-', " ")
}

fn optional_entry(option: &OptionRule) -> bool {
    option.entry.is_some() || option.resolved_entry.is_some()
}

fn root_scope(scope: &str) -> Option<&str> {
    scope.split('/').find(|segment| !segment.contains('@'))
}

fn multiclass_issues(
    class: &CatalogEntry,
    context: &PredicateContext<'_>,
    path: &str,
) -> Vec<Diagnostic> {
    let declared = progression::multiclass_prerequisites(class);
    if class.data.get("multiclassPrerequisites").is_some() || !declared.is_empty() {
        return context.check_values(&class.reference, declared, path);
    }
    legacy_multiclass_prerequisite(&class.reference)
        .and_then(|predicate| context.check(&class.reference, &predicate, path).err())
        .into_iter()
        .collect()
}

fn legacy_multiclass_prerequisite(reference: &EntryRef) -> Option<super::Prerequisite> {
    use super::{Ability::*, Prerequisite};

    let ability = |ability| Prerequisite::Ability {
        ability,
        minimum: 13,
    };
    let (source, class) = reference.entry_id.strip_prefix("class.")?.split_once('.')?;
    if reference.pack_id.strip_prefix("official.")? != source {
        return None;
    }
    let condition = match (reference.pack_id.as_str(), class) {
        ("official.phb-2024" | "official.phb-2014", "barbarian") => ability(Str),
        ("official.phb-2024" | "official.phb-2014", "bard" | "sorcerer" | "warlock") => {
            ability(Cha)
        }
        ("official.phb-2024" | "official.phb-2014", "cleric" | "druid") => ability(Wis),
        ("official.phb-2024" | "official.phb-2014", "fighter") => Prerequisite::Any {
            conditions: vec![ability(Str), ability(Dex)],
        },
        ("official.phb-2024" | "official.phb-2014", "monk" | "ranger") => Prerequisite::All {
            conditions: vec![ability(Dex), ability(Wis)],
        },
        ("official.phb-2024" | "official.phb-2014", "paladin") => Prerequisite::All {
            conditions: vec![ability(Str), ability(Cha)],
        },
        ("official.phb-2024" | "official.phb-2014", "rogue") => ability(Dex),
        ("official.phb-2024" | "official.phb-2014", "wizard")
        | ("official.forge-of-the-artificer" | "official.tasha", "artificer") => ability(Int),
        _ => return None,
    };
    Some(condition)
}

impl<'a> Evaluation<'a> {
    fn new(
        catalog: &'a Catalog<'a>,
        input: &'a BuilderInput,
        baseline: u8,
        replay: bool,
        suppressed: &'a BTreeSet<(String, String)>,
        blocked_proficiencies: &'a proficiencies::Blocked,
    ) -> Self {
        Self {
            catalog,
            input,
            baseline,
            replay,
            starting_grants: Vec::new(),
            starting_notes: Vec::new(),
            pending_equipment: Vec::new(),
            level: 1,
            issues: Vec::new(),
            unavailable_grants: BTreeMap::new(),
            levels: Vec::new(),
            class_levels: BTreeMap::new(),
            class_stats: Vec::new(),
            subclasses: BTreeMap::new(),
            choices: Vec::new(),
            choice_parents: BTreeMap::new(),
            choice_views: Vec::new(),
            choice_keys: BTreeSet::new(),
            retained: BTreeMap::new(),
            acquired_language_choices: BTreeSet::new(),
            selected: Vec::new(),
            tracks: BTreeMap::new(),
            preparation_limits: BTreeMap::new(),
            always_prepared: BTreeMap::new(),
            granted_spells: BTreeMap::new(),
            acquired: BTreeSet::new(),
            unique_grants: BTreeMap::new(),
            proficiency_rules: proficiencies::Rules::new(
                catalog,
                input.transcribed_proficiencies.as_ref(),
                &input.advancement_proficiencies,
            ),
            blocked_proficiencies,
            proficiency_owners: BTreeMap::new(),
            pending_specializations: Vec::new(),
            pending_skill_training: Vec::new(),
            pending_resources: Vec::new(),
            base_languages: if input.origin_rules == OriginRules::Compatibility2024 {
                proficiencies::base_languages(catalog, replay, input)
            } else {
                None
            },
            references: BTreeSet::new(),
            grants: Vec::new(),
            pending: Vec::new(),
            declarations: Vec::new(),
            replacement_views: Vec::new(),
            applied_replacements: Vec::new(),
            retained_replacements: BTreeMap::new(),
            suppressed,
            ability_scores: input.abilities.as_ref().map_or_else(
                || {
                    if baseline > 0 {
                        input.transcribed_scores.clone()
                    } else {
                        BTreeMap::new()
                    }
                },
                |value| value.scores.clone(),
            ),
            transcribed: baseline > 0
                && input.abilities.is_none()
                && !input.transcribed_scores.is_empty(),
            superseded_origin_choices: BTreeSet::new(),
        }
    }

    fn predicates<'s>(&'s self, scores: &'s BTreeMap<String, i32>) -> PredicateContext<'s> {
        PredicateContext {
            catalog: self.catalog,
            level: self.level,
            class_levels: &self.class_levels,
            subclasses: &self.subclasses,
            abilities: scores,
            acquired: &self.acquired,
            proficiency_rules: &self.proficiency_rules,
        }
    }

    fn ability_grants(&self, grants: &[AppliedGrant]) -> BTreeMap<String, i32> {
        if self.transcribed {
            let recent: Vec<_> = grants
                .iter()
                .filter(|grant| grant.level > self.baseline)
                .cloned()
                .collect();
            stats::effective_abilities(&self.ability_scores, &recent)
        } else {
            stats::effective_abilities(&self.ability_scores, grants)
        }
    }

    fn active_grants(&self) -> Vec<AppliedGrant> {
        let base: Vec<_> = self.grants.iter().filter(|grant| {
            !matches!(&grant.benefit, Benefit::Modifier { modifier } if modifier.condition.is_some())
        }).cloned().collect();
        let scores = self.ability_grants(&base);
        let context = self.predicates(&scores);
        self.grants
            .iter()
            .filter(|grant| {
                if let Benefit::Modifier { modifier } = &grant.benefit
                    && let Some(condition) = &modifier.condition
                {
                    return context.check(&grant.source, condition, "").is_ok();
                }
                true
            })
            .cloned()
            .collect()
    }

    fn scores(&self) -> BTreeMap<String, i32> {
        self.ability_grants(&self.active_grants())
    }

    fn uses_origin_rules(&self) -> bool {
        self.input.origin_rules == OriginRules::Compatibility2024
            && (self.baseline == 0 || self.input.abilities.is_some())
    }

    fn feat_ability_increase_cap(&self, source: &CatalogEntry) -> Option<u8> {
        if source.kind != "feat" || (self.replay && self.level <= self.baseline) {
            return None;
        }
        source.data["abilityIncreaseCap"]
            .as_u64()
            .and_then(|value| u8::try_from(value).ok())
            .filter(|value| (1..=30).contains(value))
    }

    fn origin_cap_issue(
        &self,
        source: &CatalogEntry,
        path: &str,
        modifiers: impl Iterator<Item = (usize, f64)>,
        preview: bool,
    ) -> Option<Diagnostic> {
        if !self.uses_origin_rules() || !origin::background_matches(source) {
            return None;
        }
        let mut increase = [0.0; 6];
        for (index, amount) in modifiers {
            increase[index] += amount;
        }
        if increase == [0.0; 6] {
            return None;
        }
        for grant in &self.grants {
            if grant.source == source.reference
                && let Benefit::Modifier { modifier } = &grant.benefit
                && let Some((index, amount)) = origin::modifier_increase(modifier)
                && increase[index] > 0.0
            {
                increase[index] += amount;
            }
        }
        if preview
            && let Some(choice) = self
                .choices
                .iter()
                .find(|choice| choice.id == path && choice.rule.max == 1)
            && let Some(selected) = self.retained.get(path).and_then(|values| values.first())
            && let Some(option) = choice
                .rule
                .options
                .iter()
                .find(|option| &option.id == selected)
        {
            for (index, amount) in option.grants.iter().filter_map(origin::grant_increase) {
                increase[index] -= amount;
            }
        }
        increase
            .iter()
            .enumerate()
            .any(|(index, amount)| origin::exceeds_cap(index, *amount, &self.ability_scores))
            .then(|| {
                issue(
                    path,
                    "origin_ability_cap",
                    "Gli aumenti di origine possono portare una caratteristica al massimo a 20.",
                )
            })
    }

    fn add_declared_modifier(&mut self, source: &CatalogEntry, modifier: Modifier) {
        if let Some(problem) = self.origin_cap_issue(
            source,
            "/abilities",
            origin::modifier_increase(&modifier).into_iter(),
            false,
        ) {
            self.issues.push(problem);
        } else {
            self.add_grant(source, Benefit::Modifier { modifier });
        }
    }

    fn selected_root(
        &mut self,
        selection: Option<&EntryRef>,
        kind: &str,
    ) -> Option<&'a CatalogEntry> {
        let path = format!("/{kind}");
        let Some(reference) = selection else {
            if self.baseline == 0 {
                self.issues.push(issue(
                    &path,
                    "required",
                    "Seleziona una voce per continuare.",
                ));
            }
            return None;
        };
        let row = self.catalog.get(reference).filter(|row| {
            row.kind == kind
                && !row.operational.provider
                && (row.selectable
                    || self.baseline > 0
                    || self.input.historical_references.contains(reference))
        });
        if row.is_none() {
            self.issues.push(unavailable(&path));
        }
        row
    }

    fn entry_issues(&self, row: &CatalogEntry, path: &str) -> Vec<Diagnostic> {
        let scores = self.scores();
        let context = self.predicates(&scores);
        let waive = row.kind == "feat" && self.input.prerequisite_waivers.contains(&row.reference);
        let mut problems = context.check_entry(row, path);
        for edge in &row.relations {
            if edge.kind == "prerequisite"
                && let Err(diagnostic) = context.check(
                    &row.reference,
                    &super::Prerequisite::Entry {
                        entry: Target {
                            target: edge.target.clone(),
                        },
                    },
                    path,
                )
            {
                problems.push(diagnostic);
            }
        }
        if row.kind == "feat" && self.level > self.baseline && !self.feat_grants_available(row) {
            problems.push(issue(
                path,
                "feat_grant_unavailable",
                "Una concessione obbligatoria di questo talento non è disponibile nei manuali attivi.",
            ));
        }
        if let Some(cap) = self.feat_ability_increase_cap(row) {
            let fixed_increases = values(&row.data, "modifiers")
                .iter()
                .filter_map(origin::raw_increase)
                .chain(
                    values(&row.data, "grants")
                        .iter()
                        .filter_map(origin::grant_increase),
                );
            problems.extend(self.ability_cap_issue(path, &scores, cap, fixed_increases, [0.0; 6]));
        }
        if waive {
            problems.retain(|problem| {
                !matches!(
                    problem.code.as_str(),
                    "prerequisite" | "manual_prerequisite"
                )
            });
        }
        problems
    }

    fn feat_grants_available(&self, source: &CatalogEntry) -> bool {
        let target_available =
            |target: &str| self.catalog.target(&source.reference, target).is_some();
        let fixed = ["grants", "features", "traits", "feats", "equipment"]
            .into_iter()
            .flat_map(|key| values(&source.data, key))
            .all(|rule| self.rule_targets_visible(source, rule, None));
        fixed
            && source
                .relations
                .iter()
                .filter(|relation| relation.kind == "grants")
                .all(|relation| target_available(&relation.target))
            && values(&source.data, "spellGrants")
                .iter()
                .filter(|grant| {
                    grant["minLevel"]
                        .as_u64()
                        .is_some_and(|level| level <= u64::from(self.level))
                })
                .all(|grant| {
                    let Some(id) = grant["targetChoice"].as_str() else {
                        return self.rule_targets_visible(source, grant, None);
                    };
                    let Some(group) = values(&source.data, "choices")
                        .iter()
                        .find(|group| group["id"] == id)
                    else {
                        return false;
                    };
                    let needed = group["min"].as_u64().unwrap_or(1);
                    if needed == 0 {
                        return true;
                    }
                    self.rule_targets_visible(source, grant, None)
                        && values(group, "options")
                            .iter()
                            .filter_map(|option| {
                                serde_json::from_value::<OptionRule>(option.clone()).ok()
                            })
                            .filter(|option| self.option_is_visible(source, option))
                            .filter_map(|option| option.entry.map(|entry| entry.target))
                            .collect::<BTreeSet<_>>()
                            .len() as u64
                            >= needed
                })
    }

    fn add_grant(&mut self, source: &CatalogEntry, benefit: Benefit) {
        self.add_grant_at(source, benefit, None);
    }

    fn add_grant_at(&mut self, source: &CatalogEntry, benefit: Benefit, grant_path: Option<&str>) {
        self.references.insert(source.reference.clone());
        let identity = match &benefit {
            Benefit::Entry { entry, .. }
                if self.catalog.get(entry).is_some_and(|row| {
                    row.kind != "currency"
                        && !is_equipment(&row.kind)
                        && !(row.kind == "feat" && row.data["repeatable"] == true)
                }) =>
            {
                Some((0, entry.clone()))
            }
            Benefit::Proficiency { entry } => {
                Some((1, self.proficiency_rules.canonical(entry).clone()))
            }
            Benefit::Expertise { entry } => {
                Some((2, self.proficiency_rules.canonical(entry).clone()))
            }
            Benefit::WeaponMastery { entry, .. } => {
                Some((3, self.proficiency_rules.canonical(entry).clone()))
            }
            _ => None,
        };
        if let Some(identity) = identity {
            if let Some(index) = self.unique_grants.get(&identity)
                && !self.transcription_overrides_grant(&benefit, self.grants[*index].level)
            {
                let acquired = &mut self.grants[*index];
                let origin = GrantOrigin {
                    source: source.reference.clone(),
                    level: self.level,
                    grant_path: grant_path.map(str::to_owned),
                };
                if (acquired.source != origin.source
                    || acquired.level != origin.level
                    || acquired.grant_path != origin.grant_path)
                    && !acquired.also_granted_by.contains(&origin)
                {
                    acquired.also_granted_by.push(origin);
                }
                return;
            }
            self.unique_grants.insert(identity, self.grants.len());
        }
        self.grants.push(AppliedGrant {
            source: source.reference.clone(),
            level: self.level,
            grant_path: grant_path.map(str::to_owned),
            benefit,
            also_granted_by: Vec::new(),
        });
    }

    fn transcription_overrides_grant(&self, benefit: &Benefit, earlier: u8) -> bool {
        let (entry, rank) = match benefit {
            Benefit::Proficiency { entry } => (entry, ProficiencyRank::Proficient),
            Benefit::Expertise { entry } => (entry, ProficiencyRank::Expertise),
            _ => return false,
        };
        // Keep the new acquisition at its level when a newer transcription superseded
        // an earlier derived grant. The older acquisition still carries its provenance.
        self.proficiency_rules
            .overrides_earlier_rank(entry, rank, earlier, self.level)
    }

    fn add_proficiency_grant(
        &mut self,
        source: &CatalogEntry,
        benefit: Benefit,
        scope: &str,
        grant_path: Option<&str>,
    ) {
        let selection = self.proficiency_owners.get(scope);
        self.proficiency_rules
            .record(self.catalog, self.level, source, selection, &benefit);
        self.add_grant_at(source, benefit, grant_path);
    }

    fn train(
        &mut self,
        source: &CatalogEntry,
        row: &CatalogEntry,
        scope: &str,
        grant_path: Option<&str>,
    ) {
        self.references.insert(row.reference.clone());
        if proficiencies::direct(&row.kind) {
            self.acquired.insert(row.reference.clone());
        }
        self.add_proficiency_grant(
            source,
            Benefit::Proficiency {
                entry: row.reference.clone(),
            },
            scope,
            grant_path,
        );
    }

    fn apply_specialization(&mut self, source: &CatalogEntry, benefit: Benefit, scope: &str) {
        match &benefit {
            Benefit::Expertise { entry } => {
                self.references.insert(entry.clone());
            }
            Benefit::WeaponMastery { entry, mastery } => {
                self.references.insert(entry.clone());
                self.references.insert(mastery.clone());
            }
            _ => unreachable!("specialization grant"),
        }
        self.add_proficiency_grant(source, benefit, scope, None);
    }

    fn conditional_skill(&self, source: &CatalogEntry, entry: &Target) -> Option<&'a CatalogEntry> {
        self.catalog
            .target(&source.reference, &entry.target)
            .filter(|row| row.kind == "skill")
    }

    fn apply_skill_training(&mut self, source: &'a CatalogEntry, entry: &Target, scope: &str) {
        let Some(row) = self.conditional_skill(source, entry) else {
            self.unavailable_grant(
                source,
                scope,
                "proficiencyOrExpertise",
                &entry.target,
                None,
                1,
            );
            return;
        };
        match self
            .proficiency_rules
            .conditional_kind(row, self.level, scope)
        {
            Ok(proficiencies::Kind::Proficiency) => self.train(source, row, scope, None),
            Ok(proficiencies::Kind::Expertise) => self.apply_specialization(
                source,
                Benefit::Expertise {
                    entry: row.reference.clone(),
                },
                scope,
            ),
            Ok(proficiencies::Kind::WeaponMastery) => unreachable!("skill training"),
            Err(problem) => {
                self.issues.push(problem);
                return;
            }
        }
        self.proficiency_rules.mark_conditional();
    }

    fn add_target(
        &mut self,
        source: &'a CatalogEntry,
        target: &'a CatalogEntry,
        scope: &str,
        quantity: u64,
        repeatable: bool,
        projected_as_spell_choice: bool,
    ) {
        if crate::semantic::requires_concrete_variant(&target.data) {
            self.unavailable_grant(
                source,
                scope,
                "entry",
                &target.reference.entry_id,
                None,
                quantity,
            );
            return;
        }
        self.pending.push(Pending {
            entry: target,
            source,
            scope: scope.to_owned(),
            quantity,
            grant_path: None,
            repeatable,
            prepared_for: None,
            projected_as_spell_choice,
        });
    }

    fn start_root(&mut self, row: &'a CatalogEntry, scope: &str) {
        self.add_target(row, row, scope, 1, false, false);
    }

    fn recorded_feat(&self, reference: &EntryRef) -> bool {
        self.replay
            && (self.baseline == 0 || self.level <= self.baseline)
            && self.input.historical_references.contains(reference)
    }

    fn other_feat_print_owned(&self, row: &CatalogEntry) -> bool {
        row.kind == "feat"
            && row.data["repeatable"] != true
            && self.acquired.iter().any(|reference| {
                reference != &row.reference
                    && self.catalog.feat_identity(reference)
                        == self.catalog.feat_identity(&row.reference)
            })
    }

    fn acquire(&mut self, pending: Pending<'a>) {
        let row = pending.entry;
        if self.other_feat_print_owned(row) && !self.recorded_feat(&row.reference) {
            self.issues.push(already_acquired(&pending.scope));
            return;
        }
        let first = self.acquired.insert(row.reference.clone());
        self.references.insert(row.reference.clone());
        if let Some(class) = pending.prepared_for {
            self.references.insert(class.reference.clone());
            let grants = self
                .always_prepared
                .entry(class.reference.clone())
                .or_default()
                .entry(row.reference.clone())
                .or_default();
            if !grants.iter().any(|grant| {
                grant.source == pending.source.reference
                    && grant.grant_path.as_deref() == pending.grant_path
            }) {
                grants.push(AlwaysPreparedSpell {
                    class: class.reference.clone(),
                    class_name: class.name.clone(),
                    entry: row.reference.clone(),
                    source: pending.source.reference.clone(),
                    grant_path: pending.grant_path.map(str::to_owned),
                    grant_level: pending.grant_path.map(|_| self.level),
                    source_name: pending.source.name.clone(),
                    name: row.name.clone(),
                    spell_level: dynamic_choices::spell_level(row),
                    releases_preparation: false,
                });
            }
        } else if row.kind == "spell" && !pending.projected_as_spell_choice {
            self.granted_spells
                .entry((
                    pending.source.reference.clone(),
                    row.reference.clone(),
                    pending.grant_path,
                ))
                .or_insert_with(|| GrantedSpell {
                    entry: row.reference.clone(),
                    name: row.name.clone(),
                    source: pending.source.reference.clone(),
                    grant_path: pending.grant_path.map(str::to_owned),
                    grant_level: pending.grant_path.map(|_| self.level),
                    source_name: pending.source.name.clone(),
                    spell_level: dynamic_choices::spell_level(row),
                });
        }
        if proficiencies::direct(&row.kind) {
            self.train(pending.source, row, &pending.scope, pending.grant_path);
            return;
        }
        if pending.source.reference != row.reference {
            if !self.replay
                && self.level == 1
                && (is_equipment(&row.kind) || row.kind == "currency")
            {
                let source = self.starting_source(pending.source, &pending.scope);
                self.starting_grants.push((source, row, pending.quantity));
            }
            self.add_grant_at(
                pending.source,
                Benefit::Entry {
                    entry: row.reference.clone(),
                    quantity: pending.quantity,
                },
                pending.grant_path,
            );
        }
        if first || pending.repeatable {
            if row.kind == "subclass"
                && let Some(parent) = row
                    .data
                    .pointer("/parent/target")
                    .and_then(Value::as_str)
                    .and_then(|id| self.catalog.target(&row.reference, id))
            {
                self.subclasses.insert(parent.reference.clone(), row);
            }
            if !is_equipment(&row.kind) {
                let mut definition = if self.uses_origin_rules() {
                    origin::note_superseded_selections(
                        row,
                        &pending.scope,
                        &self.input.choices,
                        &mut self.superseded_origin_choices,
                    );
                    origin::prepare(self.catalog, row, &mut self.issues)
                } else {
                    std::borrow::Cow::Borrowed(&row.data)
                };
                if self.base_languages.is_some()
                    && row.data.get("legacyDefaultLanguages").is_some()
                    && let Some(superseded) =
                        proficiencies::without_legacy_languages(row, definition.to_mut())
                {
                    self.superseded_origin_choices
                        .extend(superseded.into_iter().filter_map(|id| {
                            let key = format!("{}/{}/{id}", row.reference.key(), pending.scope);
                            self.input.choices.contains_key(&key).then_some(key)
                        }));
                }
                self.mechanics(row, &definition, &pending.scope, Some("/grants"));
                for edge in &row.relations {
                    if edge.kind == "grants" {
                        self.target_grant(row, &edge.target, &pending.scope, 1, Some("grants"));
                    }
                }
            }
        } else {
            let owners = self
                .proficiency_owners
                .get(&pending.scope)
                .map(|scope| scope.owners.clone())
                .unwrap_or_default();
            self.proficiency_rules.record_shared_source(
                self.catalog,
                row,
                self.level,
                owners,
                &self.acquired,
            );
        }
    }

    fn starting_source(&self, source: &'a CatalogEntry, scope: &str) -> &'a EntryRef {
        // Nested options and granted features retain the starting root in their scope.
        match root_scope(scope) {
            Some("background") => self.input.background.as_ref(),
            Some("species") => self.input.species.as_ref(),
            Some("levels") => self.input.classes.first(),
            _ => None,
        }
        .unwrap_or(&source.reference)
    }

    fn target_grant(
        &mut self,
        source: &'a CatalogEntry,
        id: &str,
        scope: &str,
        quantity: u64,
        path: Option<&str>,
    ) {
        if let Some((row, grant_path)) = self.catalog.grant_target(&source.reference, id, path) {
            self.pending.push(Pending {
                entry: row,
                source,
                scope: scope.to_owned(),
                quantity,
                grant_path,
                repeatable: false,
                prepared_for: None,
                projected_as_spell_choice: false,
            });
        } else if id
            .split_once('.')
            .is_some_and(|(kind, _)| proficiencies::direct(kind))
        {
            // These entry grants resolve to a proficiency when their target is visible.
            self.unavailable_grant(source, scope, "proficiency", id, None, 1);
        } else {
            self.unavailable_grant(source, scope, "entry", id, None, quantity);
        }
    }

    fn unavailable_grant(
        &mut self,
        source: &'a CatalogEntry,
        scope: &str,
        kind: &'static str,
        target: &str,
        prepared_for: Option<String>,
        quantity: u64,
    ) {
        self.unavailable_grants
            .entry(scope.to_owned())
            .or_default()
            .insert(UnavailableGrant {
                source: &source.reference,
                kind,
                target: target.to_owned(),
                prepared_for,
                quantity,
            });
    }

    fn apply_grant(
        &mut self,
        source: &'a CatalogEntry,
        grant: Grant,
        scope: &str,
        path: Option<&str>,
    ) {
        let grant_kind_expertise = matches!(grant, Grant::Expertise { .. });
        match grant {
            Grant::GamingSet(definition) => self.pending_equipment.push(gaming::PendingEquipment {
                source,
                scope: scope.to_owned(),
                definition,
                gaming_set: true,
            }),
            Grant::EquipmentFromProficiency(definition) => {
                self.pending_equipment.push(gaming::PendingEquipment {
                    source,
                    scope: scope.to_owned(),
                    definition,
                    gaming_set: false,
                })
            }
            Grant::Entry {
                entry,
                quantity,
                prepared_for: None,
            } => self.target_grant(source, &entry.target, scope, quantity.unwrap_or(1), path),
            Grant::Entry {
                entry,
                quantity,
                prepared_for: Some(class),
            } => {
                match (
                    self.catalog
                        .grant_target(&source.reference, &entry.target, path),
                    self.catalog.target(&source.reference, &class.target),
                ) {
                    (Some((spell, grant_path)), Some(class))
                        if spell.kind == "spell" && class.kind == "class" =>
                    {
                        self.pending.push(Pending {
                            entry: spell,
                            source,
                            scope: scope.to_owned(),
                            quantity: quantity.unwrap_or(1),
                            grant_path,
                            repeatable: false,
                            prepared_for: Some(class),
                            projected_as_spell_choice: false,
                        });
                    }
                    _ => self.unavailable_grant(
                        source,
                        scope,
                        "entry",
                        &entry.target,
                        Some(class.target),
                        quantity.unwrap_or(1),
                    ),
                }
            }
            Grant::Proficiency { entry } => {
                match self
                    .catalog
                    .grant_target(&source.reference, &entry.target, path)
                {
                    Some((row, grant_path)) if proficiencies::valid_target(&row.kind) => {
                        self.train(source, row, scope, grant_path)
                    }
                    _ => {
                        self.unavailable_grant(source, scope, "proficiency", &entry.target, None, 1)
                    }
                }
            }
            Grant::ProficiencyOrExpertise { entry } => {
                self.pending_skill_training.push(PendingSkillTraining {
                    source,
                    entry,
                    scope: scope.to_owned(),
                });
            }
            Grant::Expertise { entry } | Grant::WeaponMastery { entry } => {
                let selection = if grant_kind_expertise {
                    proficiencies::Selection::SkillExpertise
                } else {
                    proficiencies::Selection::WeaponMastery
                };
                if let Some(row) = self.catalog.target(&source.reference, &entry.target)
                    && let Some(benefit) = selection.benefit(self.catalog, row)
                {
                    if self.proficiency_rules.eligible(selection, row, self.level) {
                        self.apply_specialization(source, benefit, scope);
                    } else {
                        self.pending_specializations.push(PendingSpecialization {
                            source,
                            entry: row,
                            selection,
                            scope: scope.to_owned(),
                        });
                    }
                } else {
                    let kind = if grant_kind_expertise {
                        "expertise"
                    } else {
                        "weaponMastery"
                    };
                    self.unavailable_grant(source, scope, kind, &entry.target, None, 1);
                }
            }
            Grant::Modifier { modifier } => self.add_declared_modifier(source, modifier),
            Grant::Resource {
                entry,
                amount,
                min_level,
                class,
            } => {
                let resource = self
                    .catalog
                    .target(&source.reference, &entry.target)
                    .filter(|row| row.kind == "resource");
                match (
                    resource,
                    self.resource_requirement(source, min_level, class.as_ref()),
                ) {
                    (Some(resource), Some((min_level, class))) => {
                        let grant = PendingResource {
                            source,
                            resource,
                            amount,
                            min_level,
                            class,
                        };
                        if self.resource_level_reached(min_level, class) {
                            self.grant_resource(grant);
                        } else {
                            self.pending_resources.push(grant);
                        }
                    }
                    _ => self.unavailable_grant(
                        source,
                        scope,
                        "resource",
                        &entry.target,
                        None,
                        amount,
                    ),
                }
            }
            Grant::Rule { description } => {
                if let Some(note) = gaming::legacy_set_note(&description) {
                    self.starting_gear_note(source, scope, note.to_owned());
                } else {
                    self.add_grant(source, Benefit::Rule { description });
                }
            }
        }
    }

    fn resource_requirement(
        &self,
        source: &CatalogEntry,
        min_level: Option<u8>,
        class: Option<&Target>,
    ) -> Option<(u8, Option<&'a CatalogEntry>)> {
        match (min_level, class) {
            (None, None) => Some((1, None)),
            (Some(level @ 1..=20), None) => Some((level, None)),
            (Some(level @ 1..=20), Some(class)) => self
                .catalog
                .target(&source.reference, &class.target)
                .filter(|row| row.kind == "class")
                .map(|class| (level, Some(class))),
            _ => None,
        }
    }

    fn resource_level_reached(&self, minimum: u8, class: Option<&CatalogEntry>) -> bool {
        class.map_or(self.level, |class| {
            self.class_levels
                .get(&class.reference)
                .copied()
                .unwrap_or_default()
        }) >= minimum
    }

    fn grant_resource(&mut self, grant: PendingResource<'a>) {
        let entry = grant.resource.reference.clone();
        self.references.insert(entry.clone());
        self.acquired.insert(entry.clone());
        self.add_grant(
            grant.source,
            Benefit::Resource {
                entry,
                amount: grant.amount,
            },
        );
    }

    fn decode_grants(
        &mut self,
        source: &'a CatalogEntry,
        row: &Value,
        scope: &str,
        grant_prefix: Option<&str>,
    ) -> BTreeSet<String> {
        let mut targets = BTreeSet::new();
        for (index, value) in values(row, "grants").iter().enumerate() {
            match serde_json::from_value::<Grant>(value.clone()) {
                Ok(grant) => {
                    if let Some(target) = grant.target() {
                        targets.insert(target.to_owned());
                    }
                    let path = grant_prefix.and_then(|prefix| {
                        let pointer = format!("{prefix}/{index}");
                        // Some campaign rules synthesize or filter grant lists. Only
                        // a grant at its original pointer can consume scoped consent.
                        (source.data.pointer(&pointer) == Some(value))
                            .then(|| format!("{pointer}/entry/target"))
                    });
                    self.apply_grant(source, grant, scope, path.as_deref());
                }
                Err(_) => self.issues.push(invalid_rule(scope)),
            }
        }
        targets
    }

    fn mechanics(
        &mut self,
        source: &'a CatalogEntry,
        row: &Value,
        scope: &str,
        grant_prefix: Option<&str>,
    ) {
        let targets = self.decode_grants(source, row, scope, grant_prefix);
        for field in ["features", "traits", "feats", "equipment"] {
            for target in values(row, field)
                .iter()
                .filter_map(|row| row["target"].as_str())
            {
                if !targets.contains(target) {
                    self.target_grant(source, target, scope, 1, None);
                }
            }
        }
        for reference in values(row, "resources") {
            if let Some(target) = reference["target"]
                .as_str()
                .and_then(|id| self.catalog.target(&source.reference, id))
            {
                self.references.insert(target.reference.clone());
                if target.kind == "progression"
                    && let Some(resource) = target
                        .data
                        .pointer("/resource/target")
                        .and_then(Value::as_str)
                        .and_then(|id| self.catalog.target(&target.reference, id))
                {
                    self.references.insert(resource.reference.clone());
                }
            }
        }
        for definition in values(row, "modifiers") {
            match serde_json::from_value::<Modifier>(definition.clone()) {
                Ok(modifier) => self.add_declared_modifier(source, modifier),
                Err(_) => self.issues.push(invalid_rule(scope)),
            }
        }
        for (index, definition) in values(row, "choices").iter().enumerate() {
            let source_path = grant_prefix
                .and_then(|path| path.strip_suffix("/grants"))
                .map(|path| format!("{path}/choices/{index}"))
                .filter(|path| source.data.pointer(path) == Some(definition));
            let expanded = if source.edition == "2014" && row.get("featChoices").is_some() {
                let allow_fresh = self.input.legacy_asi_feats
                    && (!self.replay || self.baseline > 0 && self.level > self.baseline);
                let id = format!(
                    "{}/{scope}/{}",
                    source.reference.key(),
                    definition["id"].as_str().unwrap_or_default()
                );
                let confirmed = if self.replay {
                    self.input
                        .confirmed_legacy_asi_choices
                        .get(&id)
                        .map_or(&[][..], Vec::as_slice)
                } else {
                    &[]
                };
                dynamic_choices::with_legacy_feat_alternatives(
                    self.catalog,
                    source,
                    row,
                    definition,
                    allow_fresh,
                    confirmed,
                    &self.input.legacy_feat_printing_overrides,
                )
            } else {
                None
            };
            if let Some(expanded) = expanded {
                self.add_choice_with_kind(
                    source,
                    scope,
                    &expanded,
                    ChoiceKind::LegacyAsi,
                    source_path.as_deref(),
                );
            } else {
                self.add_choice_with_kind(
                    source,
                    scope,
                    definition,
                    ChoiceKind::Ordinary,
                    source_path.as_deref(),
                );
            }
        }
        for (index, definition) in values(row, "abilityOptions").iter().enumerate() {
            let Some(amount) = definition["increase"].as_u64() else {
                self.issues.push(invalid_rule(scope));
                continue;
            };
            let options: Vec<_> = values(definition,"abilities").iter().filter_map(Value::as_str)
                .map(|ability| json!({"id":ability,"grants":[{
                    "kind":"modifier","modifier":{"stat":format!("ability.{ability}"),"operation":"add","value":amount}
                }]})).collect();
            let mut choice = json!({
                "id":format!("ability-increase-{}",index+1),
                "min":definition["choose"], "max":definition["choose"], "options":options
            });
            if self.uses_origin_rules() && origin::background_matches(source) {
                choice["step"] = "abilities".into();
            }
            self.add_choice(source, scope, &choice);
        }
    }

    fn add_choice(&mut self, source: &'a CatalogEntry, scope: &str, definition: &Value) {
        self.add_choice_with_kind(source, scope, definition, ChoiceKind::Ordinary, None);
    }

    fn add_choice_with_kind(
        &mut self,
        source: &'a CatalogEntry,
        scope: &str,
        definition: &Value,
        kind: ChoiceKind,
        source_path: Option<&str>,
    ) {
        match serde_json::from_value::<Group>(definition.clone()) {
            Ok(mut rule)
                if rule.min <= rule.max
                    && rule.max > 0
                    && (rule.selection
                        != Some(proficiencies::Selection::SkillOrToolProficiency)
                        || (rule.min, rule.max) == (1, 1)
                            && rule.options.is_empty()
                            && rule.equipment != Some(true))
                    && (rule.dynamic
                        || rule.selection.is_some() && rule.options.is_empty()
                        || rule.max <= rule.options.len()) =>
            {
                let id = format!("{}/{scope}/{}", source.reference.key(), rule.id);
                if crate::domain_schema::choice_requires_language_permission(definition) {
                    let mut options = BTreeSet::new();
                    if rule
                        .options
                        .iter()
                        .any(|option| !options.insert(&option.id))
                    {
                        self.issues.push(issue(
                            &id,
                            "ambiguous_language_choice_options",
                            "Il gruppo con permessi linguistici contiene opzioni con lo stesso identificativo.",
                        ));
                        return;
                    }
                }
                if let Some(cap) = self.feat_ability_increase_cap(source) {
                    rule.ability_increase_cap = Some(
                        rule.ability_increase_cap
                            .map_or(cap, |group| group.min(cap)),
                    );
                }
                if let Some(selection) = rule.selection {
                    rule.step = Some(selection.step());
                    rule.label.get_or_insert_with(|| selection.label().into());
                    rule.options = selection
                        .rows(self.catalog)
                        .filter(|row| {
                            !row.operational.provider
                                && (row.selectable
                                    || if selection
                                        == proficiencies::Selection::SkillOrToolProficiency
                                    {
                                        // Guided sheets replay their stored build with a zero baseline.
                                        self.replay
                                            && (self.baseline == 0 || self.level <= self.baseline)
                                            && self
                                                .input
                                                .historical_references
                                                .contains(&row.reference)
                                            && self.input.choices.get(&id).is_some_and(|saved| {
                                                saved.contains(&row.reference.key())
                                            })
                                    } else {
                                        self.input.historical_references.contains(&row.reference)
                                            || self.replay && self.level <= self.baseline
                                    })
                        })
                        .map(|row| OptionRule {
                            id: row.reference.key(),
                            resolved_entry: Some(row.reference.clone()),
                            specialization: Some(selection),
                            ..Default::default()
                        })
                        .collect();
                }
                for (index, option) in rule.options.iter_mut().enumerate() {
                    if rule.selection.is_none() {
                        option.source_path = source_path
                            .map(|path| format!("{path}/options/{index}"))
                            .filter(|path| {
                                source.data.pointer(path).is_some_and(|original| {
                                    definition["options"].get(index) == Some(original)
                                })
                            });
                    }
                    option.ability_increase_cap = rule.ability_increase_cap;
                    if option.requires_language_permission {
                        option.language_permission = self.language_permission(source, option, &id);
                        option.language_permitted = option
                            .language_permission
                            .as_ref()
                            .is_some_and(|permission| {
                                self.input.language_choice_permissions.contains(permission)
                                    || self.replay
                                        && (self.baseline == 0 || self.level <= self.baseline)
                                        && self.input.acquired_language_choices.contains(permission)
                            });
                    }
                    option.authorized_printing = kind == ChoiceKind::LegacyAsi
                        && option.resolved_entry.as_ref().is_some_and(|reference| {
                            self.input
                                .legacy_feat_printing_overrides
                                .contains(reference)
                        });
                }
                if self.choice_keys.insert(id.clone()) {
                    let parent = self.choice_parents.get(scope);
                    let presentation =
                        self.choice_presentation(source, &rule, parent, root_scope(scope));
                    if presentation.step == ChoiceStep::Spells && !rule.dynamic {
                        self.prepare_declared_spell_choice(source, &mut rule);
                    }
                    let proficiency_choice =
                        presentation.step == ChoiceStep::Proficiencies || rule.selection.is_some();
                    if proficiency_choice {
                        self.proficiency_rules.group(&id);
                    }
                    self.choices.push(Choice {
                        id,
                        source,
                        level: self.level,
                        subclass: kind == ChoiceKind::Subclass,
                        rule,
                        presentation,
                        parent: parent.cloned(),
                        proficiency_owners: self
                            .proficiency_owners
                            .get(scope)
                            .map(|scope| scope.owners.clone())
                            .unwrap_or_default(),
                        proficiency_choice,
                    });
                } else {
                    self.issues.push(invalid_rule(scope));
                }
            }
            _ => self.issues.push(invalid_rule(scope)),
        }
    }

    fn option_target(
        &self,
        source: &CatalogEntry,
        option: &OptionRule,
    ) -> Option<&'a CatalogEntry> {
        if let Some(reference) = &option.resolved_entry {
            self.catalog
                .get(reference)
                .filter(|row| !row.operational.provider)
        } else {
            option
                .entry
                .as_ref()
                .and_then(|entry| self.catalog.target(&source.reference, &entry.target))
        }
    }

    fn rule_targets_visible(
        &self,
        source: &CatalogEntry,
        rule: &Value,
        grant_path: Option<&str>,
    ) -> bool {
        matches!(
            rule["kind"].as_str(),
            Some("gamingSet" | "equipmentFromProficiency"),
        ) || crate::domain_schema::references(rule)
            .iter()
            .all(|(target_path, id)| {
                if target_path == "/entry/target"
                    && let Some(path) = grant_path
                {
                    self.catalog
                        .grant_target(&source.reference, id, Some(path))
                        .is_some()
                } else {
                    self.catalog.target(&source.reference, id).is_some()
                }
            })
    }

    fn language_permission(
        &self,
        source: &CatalogEntry,
        option: &OptionRule,
        id: &str,
    ) -> Option<super::LanguageChoicePermission> {
        let [grant] = option.grants.as_slice() else {
            return None;
        };
        if option.entry.is_some() || !option.choices.is_empty() || grant["kind"] != "proficiency" {
            return None;
        }
        let target = grant["entry"]["target"].as_str()?;
        let language = self.catalog.target(&source.reference, target)?;
        (language.kind == "language" && option.source_path.is_some()).then(|| {
            super::LanguageChoicePermission {
                choice_id: id.to_owned(),
                option_id: option.id.clone(),
                source: source.reference.clone(),
                language: language.reference.clone(),
            }
        })
    }

    fn option_is_visible(&self, source: &CatalogEntry, option: &OptionRule) -> bool {
        (!option.requires_language_permission
            || option.language_permitted
            || self.input.show_language_permission_candidates
                && option.language_permission.is_some())
            && (!optional_entry(option) || self.option_target(source, option).is_some())
            && option.grants.iter().enumerate().all(|(index, rule)| {
                self.rule_targets_visible(source, rule, option.grant_path(source, index).as_deref())
            })
            && option
                .prerequisites
                .iter()
                .all(|rule| self.rule_targets_visible(source, rule, None))
    }

    fn ability_increase_issue(
        &self,
        option: &OptionRule,
        path: &str,
        scores: &BTreeMap<String, i32>,
    ) -> Option<Diagnostic> {
        let cap = option.ability_increase_cap?;
        if self.input.abilities.is_none() && self.level <= self.baseline {
            // A transcription records the score after past advances.
            return None;
        }
        let mut previous = [0.0; 6];
        if let Some(selected) = self.retained.get(path).and_then(|values| values.first())
            && let Some(group) = self
                .choices
                .iter()
                .find(|choice| choice.id == path && choice.rule.max == 1)
            && let Some(old) = group.rule.options.iter().find(|row| row.id == *selected)
        {
            for (index, amount) in old.grants.iter().filter_map(origin::grant_increase) {
                previous[index] += amount;
            }
        }
        self.ability_cap_issue(
            path,
            scores,
            cap,
            option.grants.iter().filter_map(origin::grant_increase),
            previous,
        )
    }

    fn ability_cap_issue(
        &self,
        path: &str,
        scores: &BTreeMap<String, i32>,
        cap: u8,
        modifiers: impl Iterator<Item = (usize, f64)>,
        previous: [f64; 6],
    ) -> Option<Diagnostic> {
        let mut increases = [0.0; 6];
        for (index, amount) in modifiers {
            increases[index] += amount;
        }
        for (index, amount) in increases
            .into_iter()
            .enumerate()
            .filter(|(_, amount)| *amount > 0.0)
        {
            if let Some(&score) = scores.get(origin::ABILITIES[index]) {
                if f64::from(score) - previous[index] + amount > f64::from(cap) {
                    return Some(issue(
                        path,
                        "ability_increase_cap",
                        format!("Questo aumento porterebbe una caratteristica oltre {cap}."),
                    ));
                }
            } else if self.baseline > 0 {
                return Some(issue(
                    path,
                    "ability_score_required",
                    "Registra i punteggi attuali della scheda prima di applicare questo aumento.",
                ));
            }
        }
        None
    }

    fn option_issues(
        &self,
        source: &CatalogEntry,
        option: &OptionRule,
        path: &str,
        accepted: bool,
    ) -> Vec<Diagnostic> {
        if !self.option_is_visible(source, option) {
            return vec![unavailable(path)];
        }
        if option.requires_language_permission && !option.language_permitted {
            return vec![issue(
                path,
                "language_permission_required",
                "Il Dungeon Master deve autorizzare questa lingua per la scelta.",
            )];
        }
        if accepted {
            return Vec::new();
        }
        let mut problems = Vec::new();
        if let Some(kind) = self
            .blocked_proficiencies
            .get(&(path.to_owned(), option.id.clone()))
        {
            problems.push(proficiencies::conflict_issue(path, *kind));
        }
        if let Some(issue) = self.origin_cap_issue(
            source,
            path,
            option.grants.iter().filter_map(origin::grant_increase),
            true,
        ) {
            problems.push(issue);
        }
        if let Some(row) = self.option_target(source, option) {
            if !self.catalog.is_selectable(&row.reference)
                && !option.authorized_printing
                && self.level > self.baseline
                && !self.input.historical_references.contains(&row.reference)
            {
                problems.push(unavailable(path));
            }
            if let Some(selection) = option.specialization
                && !self.proficiency_rules.eligible(selection, row, self.level)
            {
                problems.push(issue(
                    path,
                    "prerequisite",
                    "Questa Maestria richiede la competenza corrispondente.",
                ));
            }
            let same_feat_owned = row.kind == "feat"
                && row.data["repeatable"] != true
                && self.acquired.iter().any(|reference| {
                    reference.pack_id == row.reference.pack_id
                        && reference.entry_id == row.reference.entry_id
                });
            let recorded = self.recorded_feat(&row.reference)
                && self
                    .input
                    .choices
                    .get(path)
                    .is_some_and(|options| options.contains(&option.id));
            if same_feat_owned
                || (self.other_feat_print_owned(row) && !recorded)
                || (option.exclude_owned
                    && !proficiencies::direct(&row.kind)
                    && self.acquired.contains(&row.reference))
            {
                problems.push(already_acquired(path));
            }
            let in_track = |track: &str| {
                self.tracks
                    .get(track)
                    .is_some_and(|members| members.contains(&row.reference))
            };
            if option
                .requires_track
                .as_deref()
                .is_some_and(|track| !in_track(track))
            {
                problems.push(issue(
                    path,
                    "prerequisite",
                    "Acquisisci prima questa opzione nel gruppo previsto.",
                ));
            }
            if option.exclude_always_prepared
                && self
                    .always_prepared
                    .get(&source.reference)
                    .is_some_and(|spells| spells.contains_key(&row.reference))
            {
                problems.push(issue(
                    path,
                    "already_prepared",
                    "Questo incantesimo è sempre preparato.",
                ));
            }
            if option.exclude_track.as_deref().is_some_and(in_track) {
                problems.push(issue(
                    path,
                    "already_acquired",
                    "Questa opzione è già stata acquisita.",
                ));
            }
            problems.extend(self.entry_issues(row, path));
        }
        let scores = self.scores();
        problems.extend(self.ability_increase_issue(option, path, &scores));
        problems.extend(self.predicates(&scores).check_values(
            &source.reference,
            &option.prerequisites,
            path,
        ));
        for grant in &option.grants {
            match serde_json::from_value::<Grant>(grant.clone()) {
                Err(_) => problems.push(invalid_rule(path)),
                Ok(Grant::ProficiencyOrExpertise { entry }) => {
                    let result = self
                        .conditional_skill(source, &entry)
                        .ok_or_else(|| unavailable(path))
                        .and_then(|row| {
                            self.proficiency_rules
                                .conditional_kind(row, self.level, path)
                        });
                    problems.extend(result.err());
                }
                Ok(grant @ (Grant::Expertise { .. } | Grant::WeaponMastery { .. })) => {
                    let selection = if matches!(grant, Grant::Expertise { .. }) {
                        proficiencies::Selection::SkillExpertise
                    } else {
                        proficiencies::Selection::WeaponMastery
                    };
                    if let Some(row) = grant
                        .target()
                        .and_then(|id| self.catalog.target(&source.reference, id))
                        && selection.benefit(self.catalog, row).is_some()
                    {
                        if !self.proficiency_rules.eligible(selection, row, self.level) {
                            problems.push(issue(
                                path,
                                "prerequisite",
                                "Questa Maestria richiede la competenza corrispondente.",
                            ));
                        }
                    } else {
                        problems.push(unavailable(path));
                    }
                }
                _ => {}
            }
        }
        problems
    }

    fn apply_option(
        &mut self,
        source: &'a CatalogEntry,
        option: &OptionRule,
        scope: &str,
        track: Option<&str>,
        projected_as_spell_choice: bool,
    ) -> Option<&'a CatalogEntry> {
        if option.requires_language_permission {
            if option.language_permitted
                && let Some(permission) = &option.language_permission
                && let Some(language) = self.catalog.get(&permission.language)
            {
                self.train(source, language, scope, None);
                self.acquired_language_choices.insert(permission.clone());
            }
            return None;
        }
        let target = self.option_target(source, option);
        if let Some(selection) = option.specialization {
            if let Some(row) = target {
                match selection.benefit(self.catalog, row) {
                    Some(Benefit::Proficiency { .. }) => self.train(source, row, scope, None),
                    Some(benefit) => self.apply_specialization(source, benefit, scope),
                    None => {}
                }
            }
            return target;
        }
        if let Some(row) = target
            && let Some(track) = track
        {
            self.tracks
                .entry(track.to_owned())
                .or_default()
                .insert(row.reference.clone());
        }
        let grants = option
            .grants
            .iter()
            .enumerate()
            .filter_map(|(index, grant)| {
                serde_json::from_value::<Grant>(grant.clone())
                    .ok()
                    .map(|grant| (index, grant))
            })
            .collect::<Vec<_>>();
        let mut ordinary = Vec::new();
        for (index, grant) in grants {
            if let Some(row) = target
                && let Grant::Entry {
                    entry,
                    quantity,
                    prepared_for: None,
                } = &grant
                && entry.target == row.reference.entry_id
            {
                self.add_target(
                    source,
                    row,
                    scope,
                    quantity.unwrap_or(1),
                    row.kind == "feat" && row.data["repeatable"] == true,
                    projected_as_spell_choice,
                );
            } else {
                ordinary.push((index, grant));
            }
        }
        if let Some(row) = target
            && !option.grants_target(&row.reference.entry_id)
        {
            self.add_target(
                source,
                row,
                scope,
                1,
                row.kind == "feat" && row.data["repeatable"] == true,
                projected_as_spell_choice,
            );
        }
        for (index, grant) in ordinary {
            if let Grant::ProficiencyOrExpertise { entry } = &grant {
                self.apply_skill_training(source, entry, scope);
            } else {
                self.apply_grant(
                    source,
                    grant,
                    scope,
                    option.grant_path(source, index).as_deref(),
                );
            }
        }
        for (index, nested) in option.choices.iter().enumerate() {
            let source_path = option
                .source_path
                .as_ref()
                .map(|path| format!("{path}/choices/{index}"));
            self.add_choice_with_kind(
                source,
                scope,
                nested,
                ChoiceKind::Ordinary,
                source_path.as_deref(),
            );
        }
        target
    }

    fn round(&mut self, first_choice: usize) {
        let mut resolve_conditional = false;
        loop {
            if resolve_conditional && !self.pending_skill_training.is_empty() {
                for pending in std::mem::take(&mut self.pending_skill_training) {
                    self.apply_skill_training(pending.source, &pending.entry, &pending.scope);
                }
                resolve_conditional = false;
            }
            let mut changed = false;
            for pending in std::mem::take(&mut self.pending) {
                if (self.acquired.contains(&pending.entry.reference) && !pending.repeatable)
                    || self.entry_issues(pending.entry, &pending.scope).is_empty()
                {
                    self.acquire(pending);
                    changed = true;
                } else {
                    self.pending.push(pending);
                }
            }
            for pending in std::mem::take(&mut self.pending_specializations) {
                if self
                    .proficiency_rules
                    .eligible(pending.selection, pending.entry, self.level)
                {
                    if let Some(benefit) = pending.selection.benefit(self.catalog, pending.entry) {
                        self.apply_specialization(pending.source, benefit, &pending.scope);
                        changed = true;
                    }
                } else {
                    self.pending_specializations.push(pending);
                }
            }
            for index in first_choice..self.choices.len() {
                let choice = &self.choices[index];
                let Some(ids) = self.input.choices.get(&choice.id) else {
                    continue;
                };
                let source = choice.source;
                let id = choice.id.clone();
                let track = choice.rule.selection_track.clone();
                let school_choice = choice.rule.spell_school_choice;
                let presentation = choice.presentation;
                let proficiency_owners = choice.proficiency_owners.clone();
                let mut selections: Vec<_> = ids.iter().collect();
                if choice.proficiency_choice && ids.len() > choice.rule.max {
                    selections.sort_unstable();
                }
                let mut options = Vec::new();
                for selection in selections.into_iter().take(choice.rule.max) {
                    if !self
                        .retained
                        .get(&id)
                        .is_some_and(|current| current.contains(selection))
                        && let Some(option) =
                            choice.rule.options.iter().find(|row| &row.id == selection)
                    {
                        options.push(option.clone());
                    }
                }
                for option in options {
                    if self
                        .retained
                        .get(&id)
                        .is_some_and(|current| current.contains(&option.id))
                    {
                        continue;
                    }
                    if !resolve_conditional
                        && option
                            .grants
                            .iter()
                            .any(|grant| grant["kind"] == "proficiencyOrExpertise")
                    {
                        continue;
                    }
                    let suppressed = self.suppressed.contains(&(id.clone(), option.id.clone()));
                    if suppressed || self.option_issues(source, &option, &id, false).is_empty() {
                        self.retained
                            .entry(id.clone())
                            .or_default()
                            .push(option.id.clone());
                        if !suppressed {
                            let scope = format!("{id}/{}", option.id);
                            let mut owners = proficiency_owners.clone();
                            owners.push((id.clone(), option.id.clone()));
                            self.proficiency_owners.insert(
                                scope.clone(),
                                ProficiencyScope {
                                    owners,
                                    choice_source: &source.reference,
                                },
                            );
                            self.choice_parents.insert(
                                scope.clone(),
                                presentation::ChoiceParent {
                                    choice_id: id.clone(),
                                    option_id: option.id.clone(),
                                    presentation,
                                },
                            );
                            if let Some(entry) = self.apply_option(
                                source,
                                &option,
                                &scope,
                                track.as_deref(),
                                presentation.step == ChoiceStep::Spells,
                            ) {
                                self.selected.push(SelectedOption {
                                    origin: SelectionOrigin::Choice(index),
                                    option_id: option.id,
                                    entry,
                                    unrestricted_school: school_choice
                                        == Some(SpellSchoolChoice::Unrestricted),
                                });
                            }
                            // Install the selected option before evaluating another option, to make
                            // exclusive choices deterministic within the same level.
                            let queued = std::mem::take(&mut self.pending);
                            for pending in queued {
                                if self.entry_issues(pending.entry, &pending.scope).is_empty() {
                                    self.acquire(pending);
                                } else {
                                    self.pending.push(pending);
                                }
                            }
                        } else if let Some(entry) = self.option_target(source, &option) {
                            // Keep the spell in its repertoire until the level that replaces it.
                            // Its effects are suppressed for the resulting sheet.
                            if (school_choice.is_some()
                                || dynamic_choices::cantrip_replacement_track(
                                    source,
                                    track.as_deref(),
                                ))
                                && let Some(track) = &track
                            {
                                self.tracks
                                    .entry(track.clone())
                                    .or_default()
                                    .insert(entry.reference.clone());
                            }
                            self.selected.push(SelectedOption {
                                origin: SelectionOrigin::Choice(index),
                                option_id: option.id,
                                entry,
                                unrestricted_school: school_choice
                                    == Some(SpellSchoolChoice::Unrestricted),
                            });
                        }
                        changed = true;
                    }
                }
            }
            if changed || self.resolve_linked_equipment() {
                resolve_conditional = false;
            } else if resolve_conditional {
                break;
            } else {
                // A conditional training choice sees ordinary proficiency picks at this level.
                resolve_conditional = true;
            }
        }
    }

    fn option_view(
        &self,
        source: &CatalogEntry,
        option: &OptionRule,
        path: &str,
        accepted: bool,
    ) -> ChoiceOptionView {
        let entry = self.option_target(source, option);
        let name = entry.map(|row| row.name.clone()).unwrap_or_else(|| {
            if let Some(label) = &option.label {
                return label.clone();
            }
            let names: Vec<_> = option
                .grants
                .iter()
                .filter_map(|value| {
                    value["entry"]["target"]
                        .as_str()
                        .and_then(|id| self.catalog.target(&source.reference, id))
                        .map(|row| row.name.as_str())
                })
                .collect();
            if names.is_empty() {
                label(&option.id)
            } else {
                names.join(" + ")
            }
        });
        let issues = self.option_issues(source, option, path, accepted);
        ChoiceOptionView {
            id: option.id.clone(),
            authorized_printing: option.authorized_printing,
            language_permission: option.language_permission.clone(),
            entry: entry.map(|row| row.reference.clone()),
            thumbnail_url: None,
            spell_level: entry.and_then(dynamic_choices::spell_level),
            source: None,
            source_name: None,
            edition: None,
            family: None,
            historical: false,
            name,
            available: issues.is_empty(),
            issues,
            benefits: self.choice_benefits(source, option, entry, path),
            label: option.label.clone(),
            pending_choices: self.pending_components(source, &option.choices, entry),
        }
    }

    fn choice_view(&self, choice: &Choice<'a>) -> ChoiceView {
        let options: Vec<_> = choice
            .rule
            .options
            .iter()
            .filter(|option| self.option_is_visible(choice.source, option))
            .filter(|option| {
                self.option_target(choice.source, option)
                    .is_none_or(|entry| {
                        entry.selectable
                            || option.authorized_printing
                            || self
                                .retained
                                .get(&choice.id)
                                .is_some_and(|values| values.contains(&option.id))
                    })
            })
            .map(|option| {
                let mut view = self.option_view(
                    choice.source,
                    option,
                    &choice.id,
                    self.retained
                        .get(&choice.id)
                        .is_some_and(|values| values.contains(&option.id)),
                );
                if choice.presentation.lineage && view.entry.is_none() {
                    view.entry = view
                        .benefits
                        .iter()
                        .find_map(|benefit| match &benefit.benefit {
                            Benefit::Entry { entry, .. }
                                if entry.entry_id.starts_with("lineage.") =>
                            {
                                Some(entry.clone())
                            }
                            _ => None,
                        });
                }
                view
            })
            .collect();
        let fallback =
            choice.presentation.equipment && choice.rule.id == "gaming-set" && options.is_empty();
        ChoiceView {
            id: choice.id.clone(),
            level: choice.level,
            source: choice.source.reference.clone(),
            source_name: (choice.presentation.step == ChoiceStep::Spells)
                .then(|| choice.source.name.clone()),
            spell_purpose: if choice.presentation.step == ChoiceStep::Spells {
                choice.rule.spell_purpose.or_else(|| {
                    dynamic_choices::legacy_spell_purpose(choice.source, &choice.rule.id)
                })
            } else {
                None
            },
            spell_school_choice: choice.rule.spell_school_choice,
            selection_track: choice.rule.selection_track.clone(),
            step: choice.presentation.step,
            subclass: choice.subclass,
            lineage: choice.presentation.lineage,
            skill_or_tool_proficiency: choice.rule.selection
                == Some(proficiencies::Selection::SkillOrToolProficiency),
            equipment: choice.presentation.equipment,
            equipment_note: fallback.then(|| gaming::MANUAL_SET.to_owned()),
            parent_choice_id: choice
                .parent
                .as_ref()
                .map(|parent| parent.choice_id.clone()),
            parent_option_id: choice
                .parent
                .as_ref()
                .map(|parent| parent.option_id.clone()),
            label: choice
                .rule
                .label
                .clone()
                .unwrap_or_else(|| label(&choice.rule.id)),
            min: if fallback { 0 } else { choice.rule.min },
            max: choice.rule.max,
            options,
        }
    }

    fn finalize_step(&mut self, first_choice: usize) {
        for pending in std::mem::take(&mut self.pending_equipment) {
            self.starting_gear_note(pending.source, &pending.scope, pending.definition.note);
        }
        for pending in std::mem::take(&mut self.pending_specializations) {
            self.issues.push(issue(
                &pending.scope,
                "prerequisite",
                "Questa Maestria richiede la competenza corrispondente.",
            ));
        }
        for pending in std::mem::take(&mut self.pending) {
            self.issues
                .extend(self.entry_issues(pending.entry, &pending.scope));
        }
        for choice in &self.choices[first_choice..] {
            let view = self.choice_view(choice);
            for option in choice
                .rule
                .options
                .iter()
                .filter(|option| self.option_is_visible(choice.source, option))
                .cloned()
                .collect::<Vec<_>>()
            {
                let target = self.option_target(choice.source, &option);
                let offered = self.proficiency_rules.offered_proficiencies(
                    self.catalog,
                    choice.source,
                    target.filter(|row| !option.grants_target(&row.reference.entry_id)),
                    &option.grants,
                    option.specialization,
                    &self.acquired,
                );
                let fixed_lineage_grants = if choice.presentation.lineage {
                    self.proficiency_rules.lineage_grants(
                        self.catalog,
                        choice.source,
                        target,
                        &option.grants,
                    )
                } else {
                    BTreeSet::new()
                };
                self.proficiency_rules.offer(
                    (choice.id.clone(), option.id),
                    offered,
                    fixed_lineage_grants,
                );
            }
            let accepted = self.retained.get(&choice.id).map_or(0, Vec::len);
            let ids = self
                .input
                .choices
                .get(&choice.id)
                .map_or(&[][..], Vec::as_slice);
            let unique: BTreeSet<_> = ids.iter().collect();
            if unique.len() != ids.len() {
                self.issues.push(issue(
                    &choice.id,
                    "duplicate_choice",
                    "Una scelta non ammette opzioni duplicate.",
                ));
            }
            if ids.len() > choice.rule.max {
                self.issues.push(issue(
                    &choice.id,
                    "too_many_choices",
                    format!("Seleziona al massimo {} opzioni.", choice.rule.max),
                ));
            }
            if choice.level > self.baseline && accepted < view.min {
                let problem = if choice.subclass
                    && !view.options.iter().any(|option| option.available)
                {
                    issue(
                        &choice.id,
                        "subclass_unavailable",
                        "Nessuna sottoclasse disponibile. Verifica i manuali con il Dungeon Master o torna alla tappa Classe.",
                    )
                } else if self.uses_origin_rules()
                    && choice.source.kind == "background"
                    && choice.source.edition == "2014"
                    && choice.rule.id == origin::ORIGIN_FEAT_CHOICE
                    && view.options.is_empty()
                {
                    issue(
                        &choice.id,
                        "origin_feat_unavailable",
                        "Per questo background serve un talento di origine accessibile. Il Dungeon Master può attivare nella campagna un manuale che ne contenga uno.",
                    )
                } else {
                    issue(
                        &choice.id,
                        "required_choices",
                        format!("Seleziona almeno {} opzioni.", choice.rule.min),
                    )
                };
                self.issues.push(problem);
            }
            for id in ids {
                if !self
                    .retained
                    .get(&choice.id)
                    .is_some_and(|selections| selections.contains(id))
                {
                    if let Some(option) = view.options.iter().find(|option| &option.id == id) {
                        self.issues.extend(option.issues.clone());
                    } else {
                        self.issues.push(issue(
                            &choice.id,
                            "invalid_choice",
                            "Un'opzione selezionata non è più disponibile.",
                        ));
                    }
                }
            }
            self.choice_views.push(view);
        }
    }

    fn add_declaration(&mut self, source: &'a CatalogEntry, scope: &str, rule: Value) {
        if let Some(id) = rule["id"].as_str() {
            self.declarations.push(Declaration {
                id: format!("{}/{scope}/replacement-{id}", source.reference.key()),
                level: self.level,
                rule,
                source,
            });
        }
    }

    fn add_declarations(&mut self, source: &'a CatalogEntry, scope: &str, row: &Value) {
        for rule in values(row, "replacements") {
            self.add_declaration(source, scope, rule.clone());
        }
    }

    fn selection_track(&self, origin: SelectionOrigin) -> Option<&str> {
        match origin {
            SelectionOrigin::Choice(index) => self.choices[index].rule.selection_track.as_deref(),
            SelectionOrigin::Replacement(index) => {
                self.replacement_views[index].selection_track.as_deref()
            }
        }
    }

    fn selected_origin(&self, origin: SelectionOrigin) -> (&str, u8, &EntryRef) {
        match origin {
            SelectionOrigin::Choice(index) => {
                let choice = &self.choices[index];
                (&choice.id, choice.level, &choice.source.reference)
            }
            SelectionOrigin::Replacement(index) => {
                let replacement = &self.replacement_views[index];
                (&replacement.id, replacement.level, &replacement.source)
            }
        }
    }

    fn replacement_candidate_view(&self, origin: SelectionOrigin) -> ChoiceView {
        match origin {
            SelectionOrigin::Choice(index) => self.choice_view(&self.choices[index]),
            SelectionOrigin::Replacement(index) => {
                let view = &self.replacement_views[index];
                ChoiceView {
                    id: view.id.clone(),
                    level: view.level,
                    source: view.source.clone(),
                    source_name: view.source_name.clone(),
                    spell_purpose: None,
                    spell_school_choice: None,
                    label: "Sostituzione".to_owned(),
                    selection_track: view.selection_track.clone(),
                    step: if view.kind == "spell" {
                        ChoiceStep::Spells
                    } else {
                        ChoiceStep::Features
                    },
                    equipment: false,
                    equipment_note: None,
                    subclass: false,
                    lineage: false,
                    skill_or_tool_proficiency: false,
                    parent_choice_id: None,
                    parent_option_id: None,
                    min: 1,
                    max: 1,
                    options: view.options.clone(),
                }
            }
        }
    }

    fn replacement_candidates(
        &self,
        declaration: &Declaration<'a>,
        consumed: &BTreeSet<(String, String)>,
    ) -> BTreeMap<SelectionOrigin, Vec<SelectedOption<'a>>> {
        let owner_scope = format!("/levels/{}/", declaration.source.reference.key());
        let kind = declaration.rule["kind"].as_str().unwrap_or("");
        let track = declaration.rule["selectionTrack"].as_str();
        let mut candidates = BTreeMap::<_, Vec<_>>::new();
        for selected in &self.selected {
            let (id, level, source) = self.selected_origin(selected.origin);
            if level < declaration.level
                && (source == &declaration.source.reference || id.contains(&owner_scope))
                && selected.entry.kind == kind
                && track.is_none_or(|track| self.selection_track(selected.origin) == Some(track))
                && !consumed.contains(&(id.to_owned(), selected.option_id.clone()))
            {
                candidates
                    .entry(selected.origin)
                    .or_default()
                    .push(selected.clone());
            }
        }
        candidates
    }

    fn resolve_replacements(
        &mut self,
        first_choice: usize,
        consumed: &mut BTreeSet<(String, String)>,
    ) {
        for declaration in std::mem::take(&mut self.declarations) {
            let candidates = self.replacement_candidates(&declaration, consumed);
            let track = declaration.rule["selectionTrack"].as_str();
            let known_track = format!(
                "{}/{}",
                declaration.source.reference.key(),
                dynamic_choices::KNOWN_SELECTION
            );
            let replaces_cantrip =
                dynamic_choices::cantrip_replacement_track(declaration.source, track);
            let repertoire = (track == Some(known_track.as_str()))
                .then(|| dynamic_choices::KnownRepertoire::for_source(declaration.source))
                .flatten();
            let views = candidates
                .iter()
                .map(|(index, selected)| {
                    let mut view = self.replacement_candidate_view(*index);
                    view.options.retain(|option| {
                        selected
                            .iter()
                            .any(|selection| selection.option_id == option.id)
                    });
                    view
                })
                .collect::<Vec<_>>();
            let options = values(&declaration.rule, "options")
                .iter()
                .filter_map(|row| serde_json::from_value::<OptionRule>(row.clone()).ok())
                .filter(|option| self.option_is_visible(declaration.source, option))
                .filter(|option| {
                    self.option_target(declaration.source, option)
                        .is_none_or(|entry| {
                            entry.selectable
                                || self.input.historical_references.contains(&entry.reference)
                        })
                })
                .collect::<Vec<_>>();
            let school_restriction = repertoire.as_ref().map(|repertoire| {
                let eligible_options = options
                    .iter()
                    .filter(|option| {
                        self.option_target(declaration.source, option)
                            .is_some_and(|entry| repertoire.admits_school(entry))
                    })
                    .map(|option| option.id.clone())
                    .collect();
                let unrestricted_candidates = candidates
                    .iter()
                    .filter_map(|(origin, options)| {
                        let unrestricted: BTreeSet<_> = options
                            .iter()
                            .filter(|option| option.unrestricted_school)
                            .map(|option| option.option_id.clone())
                            .collect();
                        (!unrestricted.is_empty())
                            .then(|| (self.selected_origin(*origin).0.to_owned(), unrestricted))
                    })
                    .collect();
                ReplacementSchoolRestriction {
                    eligible_options,
                    unrestricted_candidates,
                }
            });
            let options = options
                .iter()
                .map(|option| self.option_view(declaration.source, option, &declaration.id, false))
                .collect();
            let replacement_index = self.replacement_views.len();
            self.replacement_views.push(ReplacementView {
                id: declaration.id.clone(),
                level: declaration.level,
                source: declaration.source.reference.clone(),
                source_name: (declaration.rule["kind"] == "spell")
                    .then(|| declaration.source.name.clone()),
                kind: declaration.rule["kind"].as_str().unwrap_or("").to_owned(),
                selection_track: track.map(str::to_owned),
                school_restriction,
                options,
                candidates: views,
            });
            let Some(replacement) = self.input.replacements.get(&declaration.id) else {
                continue;
            };
            let old = candidates.iter().find_map(|(index, options)| {
                if self.selected_origin(*index).0 != replacement.choice_id {
                    return None;
                }
                options
                    .iter()
                    .find(|option| option.option_id == replacement.old_option)
            });
            let option = old
                .and_then(|old| {
                    progression::replacement_option(
                        &declaration.rule,
                        old.entry,
                        &replacement.new_option,
                    )
                })
                .and_then(|row| serde_json::from_value::<OptionRule>(row.clone()).ok());
            let (Some(old), Some(option)) = (old, option) else {
                self.issues.push(issue(
                    &declaration.id,
                    "invalid_replacement",
                    "La sostituzione non è prevista da questo livello.",
                ));
                continue;
            };
            if let Some(repertoire) = &repertoire
                && !old.unrestricted_school
                && !self
                    .option_target(declaration.source, &option)
                    .is_some_and(|spell| repertoire.admits_school(spell))
            {
                self.issues.push(issue(
                    &declaration.id,
                    "invalid_replacement",
                    "La sostituzione deve appartenere a una delle scuole ammesse.",
                ));
                continue;
            }
            let issues = self.option_issues(declaration.source, &option, &declaration.id, false);
            if !issues.is_empty() {
                self.issues.extend(issues);
                continue;
            }
            let suppressed = self
                .suppressed
                .contains(&(declaration.id.clone(), option.id.clone()));
            let previous = old.entry;
            let unrestricted_school = old.unrestricted_school;
            let acquired = if suppressed {
                self.option_target(declaration.source, &option)
            } else {
                self.apply_option(
                    declaration.source,
                    &option,
                    &declaration.id,
                    track,
                    declaration.rule["kind"] == "spell",
                )
            };
            if let Some(acquired) = acquired {
                if (repertoire.is_some() || replaces_cantrip)
                    && let Some(track) = track
                {
                    let members = self.tracks.entry(track.to_owned()).or_default();
                    members.remove(&previous.reference);
                    members.insert(acquired.reference.clone());
                }
                consumed.insert((
                    replacement.choice_id.clone(),
                    replacement.old_option.clone(),
                ));
                self.selected.push(SelectedOption {
                    origin: SelectionOrigin::Replacement(replacement_index),
                    option_id: option.id,
                    entry: acquired,
                    unrestricted_school,
                });
                self.retained_replacements
                    .insert(declaration.id.clone(), replacement.clone());
                self.references
                    .extend([previous.reference.clone(), acquired.reference.clone()]);
                self.applied_replacements.push(AppliedReplacement {
                    id: declaration.id,
                    source: declaration.source.reference.clone(),
                    level: declaration.level,
                    removed: previous.reference.clone(),
                    acquired: acquired.reference.clone(),
                });
                self.round(first_choice);
            }
        }
    }

    fn dynamic_rules(
        &mut self,
        owner: &'a CatalogEntry,
        scope: &str,
        class_level: u8,
    ) -> Option<Value> {
        use dynamic_choices::{
            PREPARED_SELECTION, class_choices, class_progressions, spell_replacements,
        };

        self.references
            .extend(class_progressions(self.catalog, owner).into_iter().cloned());
        if !dynamic_choices::valid_known_gain(self.catalog, owner, class_level) {
            self.issues.push(invalid_rule(scope));
        }
        for cantrip in dynamic_choices::fixed_cantrips(self.catalog, owner, class_level) {
            let Some(cantrip) = cantrip else {
                self.issues.push(invalid_rule(scope));
                continue;
            };
            let track = format!(
                "{}/{}",
                owner.reference.key(),
                dynamic_choices::CANTRIP_SELECTION
            );
            self.tracks
                .entry(track)
                .or_default()
                .insert(cantrip.reference.clone());
            self.add_target(owner, cantrip, scope, 1, false, false);
        }
        let mut preparation = None;
        for definition in class_choices(self.catalog, owner, class_level) {
            if definition["id"] == PREPARED_SELECTION {
                preparation = Some(definition);
            } else {
                self.add_choice(owner, scope, &definition);
            }
        }
        for replacement in spell_replacements(self.catalog, owner, class_level) {
            self.add_declaration(owner, scope, replacement);
        }
        preparation
    }

    fn class_step(
        &mut self,
        step: &super::LevelStep,
        consumed: &mut BTreeSet<(String, String)>,
    ) -> bool {
        let path = format!("/classes/{}", step.level - 1);
        let Some(class) = self
            .catalog
            .get(&step.class)
            .filter(|row| row.kind == "class" && !row.operational.provider)
        else {
            self.issues.push(unavailable(&path));
            return false;
        };
        if !class.selectable
            && !self.class_levels.contains_key(&step.class)
            && !self.input.historical_references.contains(&step.class)
            && step.level > self.baseline
        {
            self.issues.push(unavailable(&path));
            return false;
        }
        if self.class_levels.keys().any(|previous| {
            previous.pack_id == step.class.pack_id
                && previous.entry_id == step.class.entry_id
                && previous != &step.class
        }) {
            self.issues.push(issue(
                &path,
                "class_revision_conflict",
                "Prosegui con la revisione della classe già scelta.",
            ));
            return false;
        }

        self.level = step.level;
        let first = self.choices.len();
        if step.level > 1 && step.class_level == 1 && step.level > self.baseline {
            let scores = self.scores();
            let context = self.predicates(&scores);
            let mut issues = multiclass_issues(class, &context, &path);
            for previous in self
                .class_levels
                .keys()
                .filter_map(|reference| self.catalog.get(reference))
            {
                issues.extend(multiclass_issues(previous, &context, &path));
            }
            if !issues.is_empty() {
                self.issues.extend(issues);
                return false;
            }
        }

        self.class_levels
            .insert(step.class.clone(), step.class_level);
        for grant in std::mem::take(&mut self.pending_resources) {
            if self.resource_level_reached(grant.min_level, grant.class) {
                self.grant_resource(grant);
            } else {
                self.pending_resources.push(grant);
            }
        }
        self.acquired.insert(step.class.clone());
        self.references.insert(step.class.clone());
        let scope = progression::class_level_scope(class, step.class_level);
        let before = self.subclasses.get(&step.class).copied();
        if step.level == 1 {
            self.round(first);
            if self.baseline == 0 {
                let issues = self.entry_issues(class, &path);
                if !issues.is_empty() {
                    self.issues.extend(issues);
                }
            }
            let initial = format!("{scope}/class-start");
            self.mechanics(class, &class.data, &initial, Some("/grants"));
            for edge in &class.relations {
                if edge.kind == "grants" {
                    self.target_grant(class, &edge.target, &scope, 1, Some("grants"));
                }
            }
        }
        let record = progression::level_records(class, step.class_level);
        let grant_path = record.and_then(|row| progression::level_grant_path(class, row));
        if step.class_level == 1 {
            self.mechanics(
                class,
                &progression::first_level(class, record, step.level == 1),
                &scope,
                if step.level == 1 {
                    grant_path.as_deref()
                } else {
                    None
                },
            );
        } else if let Some(record) = record {
            self.mechanics(class, record, &scope, grant_path.as_deref());
        }
        if let Some(record) = record {
            self.add_declarations(class, &scope, record);
        }
        let preparation = self.dynamic_rules(class, &scope, step.class_level);
        self.round(first);
        if !self.subclasses.contains_key(&step.class)
            && let Some(definition) =
                progression::subclass_choice(self.catalog, class, step.class_level)
        {
            self.add_choice_with_kind(class, &scope, &definition, ChoiceKind::Subclass, None);
            self.round(first);
        }

        let subclass = self.subclasses.get(&step.class).copied();
        let mut subclass_preparation = None;
        if let Some(subclass) = subclass {
            for row in
                progression::subclass_level_records(subclass, step.class_level, before.is_none())
            {
                let scope = format!(
                    "levels/{}/{}",
                    subclass.reference.key(),
                    row["level"].as_u64().unwrap_or_default()
                );
                let grant_path = progression::level_grant_path(subclass, row);
                self.mechanics(subclass, row, &scope, grant_path.as_deref());
                self.add_declarations(subclass, &scope, row);
            }
            let scope = format!("levels/{}/{}", subclass.reference.key(), step.class_level);
            if let Some(definition) = self.dynamic_rules(subclass, &scope, step.class_level) {
                subclass_preparation = Some((subclass, scope, definition));
            }
            self.round(first);
        }
        // A subclass can grant always-prepared spells at this same level. Resolve those
        // grants before accepting optional preparation, which must not spend that quota.
        let new_preparations = preparation
            .as_ref()
            .and_then(|choice| choice["min"].as_u64())
            .unwrap_or_default();
        self.add_preparation_refills(&class.reference, new_preparations as usize);
        if let Some(definition) = preparation {
            self.add_choice(class, &scope, &definition);
        }
        if let Some((source, scope, definition)) = subclass_preparation {
            self.add_choice(source, &scope, &definition);
        }
        self.round(first);
        if self.add_formula_preparations(&scope) {
            self.round(first);
        }
        self.resolve_replacements(first, consumed);
        self.finalize_step(first);
        self.class_stats.push(ClassStatsInput {
            class,
            class_level: step.class_level,
            subclass,
        });
        self.levels.push(step.clone());
        true
    }

    fn finish(mut self) -> (BuilderResult, proficiencies::Rules) {
        if let Some(rule) = self.base_languages {
            self.start_root(rule, "character-languages");
        }
        let species = self.selected_root(self.input.species.as_ref(), "species");
        let background = self.selected_root(self.input.background.as_ref(), "background");
        if let Some(species) = species {
            self.start_root(species, "species");
        }
        if let Some(background) = background {
            self.start_root(background, "background");
        }
        let mut consumed = BTreeSet::new();
        let levels = progression::plan(self.catalog, &self.input.classes);
        if levels.is_empty() {
            self.issues.push(issue(
                "/classes",
                "required",
                "Seleziona almeno una classe.",
            ));
        }
        if self.input.classes.len() > 20 {
            self.issues
                .push(issue("/classes", "level_limit", "Il livello massimo è 20."));
        }
        for step in &levels {
            if !self.class_step(step, &mut consumed) {
                break;
            }
        }
        if self.levels.is_empty() {
            self.round(0);
            self.finalize_step(0);
        }
        for id in self.input.choices.keys() {
            if !self.choice_keys.contains(id) && !self.superseded_origin_choices.contains(id) {
                self.issues.push(issue(
                    if presentation::is_legacy_kit_path(id)
                        || self.choices.iter().any(|choice| {
                            choice.presentation.equipment
                                && (id.starts_with(&format!("{}/", choice.id))
                                    || id.contains(&format!("/{}/", choice.id)))
                        })
                    {
                        "/equipment"
                    } else {
                        "/choices"
                    },
                    "obsolete_choice",
                    "Una scelta precedente non si applica più alla progressione.",
                ));
            }
        }
        for id in self.input.replacements.keys() {
            if !self.replacement_views.iter().any(|view| &view.id == id) {
                self.issues.push(issue(
                    "/replacements",
                    "obsolete_replacement",
                    "Una sostituzione non si applica più alla progressione.",
                ));
            }
        }

        let shop = if self.replay {
            // Existing sheets own these acquisitions already. A catalog update can
            // change a price without repricing a completed purchase.
            for (index, purchase) in self.input.purchases.iter().enumerate() {
                match self.catalog.get(&purchase.entry) {
                    Some(row) if is_equipment(&row.kind) && !row.operational.provider => {
                        self.acquired.insert(purchase.entry.clone());
                        self.references.insert(purchase.entry.clone());
                    }
                    _ => self
                        .issues
                        .push(unavailable(&format!("/purchases/{index}"))),
                }
            }
            None
        } else {
            let before = self.issues.len();
            let shop = Shop::evaluate(
                self.catalog,
                &self.starting_grants,
                &self.starting_notes,
                &self.input.purchases,
                &mut self.issues,
            );
            if self.issues.len() == before {
                self.acquired
                    .extend(shop.purchases.iter().map(|purchase| purchase.entry.clone()));
                self.references
                    .extend(shop.purchases.iter().map(|purchase| purchase.entry.clone()));
            }
            Some(shop)
        };
        let mut equipped = BTreeSet::new();
        for (index, reference) in self.input.equipped.iter().enumerate() {
            let path = format!("/equipped/{index}");
            match self.catalog.get(reference) {
                Some(row)
                    if is_equipment(&row.kind)
                        && (self.baseline > 0 && !row.operational.provider
                            || self.acquired.contains(reference)) =>
                {
                    if equipped.insert(reference.clone()) {
                        self.references.insert(reference.clone());
                        for definition in values(&row.data, "modifiers") {
                            match serde_json::from_value::<Modifier>(definition.clone()) {
                                Ok(modifier) => self.add_grant(row, Benefit::Modifier { modifier }),
                                Err(_) => self.issues.push(invalid_rule(&path)),
                            }
                        }
                    } else {
                        self.issues.push(issue(
                            &path,
                            "duplicate_equipment",
                            "L'oggetto è già equipaggiato.",
                        ));
                    }
                }
                _ => self.issues.push(unavailable(&path)),
            }
        }

        let abilities = self.input.abilities.as_ref().map(stats::evaluate_abilities);
        if let Some(abilities) = &abilities {
            self.issues.extend(abilities.diagnostics.clone());
        } else if self.baseline == 0 {
            self.issues.push(issue(
                "/abilities",
                "required",
                "Assegna i punteggi di caratteristica.",
            ));
        }
        let mut grants = self.active_grants();
        for grant in &mut grants {
            if let Benefit::Modifier { modifier } = &mut grant.benefit {
                modifier.condition = None;
            }
        }
        let lineage_sizes: BTreeSet<_> = grants
            .iter()
            .filter_map(|grant| {
                let Benefit::Entry { entry, .. } = &grant.benefit else {
                    return None;
                };
                self.catalog
                    .get(entry)
                    .filter(|row| row.kind == "lineage" || row.kind == "species")
            })
            .flat_map(|row| values(&row.data, "size").iter().filter_map(Value::as_str))
            .collect();
        let species_sizes = if lineage_sizes.is_empty() {
            species
                .into_iter()
                .flat_map(|row| values(&row.data, "size").iter().filter_map(Value::as_str))
                .map(str::to_owned)
                .collect()
        } else {
            lineage_sizes.into_iter().map(str::to_owned).collect()
        };
        let armor_training = self.class_stats.first().and_then(|first| {
            super::armor_training::evaluate(
                self.catalog,
                first.class,
                &grants,
                self.proficiency_rules.equivalents(),
                self.transcribed,
            )
        });
        if let Some(training) = &armor_training {
            self.references.extend(training.references().cloned());
        }
        let stats = stats::derive_statistics(
            self.catalog,
            self.input,
            abilities.as_ref(),
            ProgressionStatsInput {
                classes: &self.class_stats,
                baseline: self.baseline,
                armor_training: armor_training.as_ref(),
            },
            species,
            &grants,
            self.proficiency_rules.equivalents(),
        );
        self.references.extend(stats.references.iter().cloned());
        self.issues.extend(stats.diagnostics.clone());
        self.issues.extend(self.unavailable_grants.into_iter().map(|(scope, grants)| {
            let count = grants.len();
            let message = if count == 1 {
                "Un beneficio non è disponibile. Il Dungeon Master può verificare i manuali attivi.".to_owned()
            } else {
                format!("{count} benefici non disponibili. Il Dungeon Master può verificare i manuali attivi.")
            };
            Diagnostic {
                count: Some(count),
                ..issue(&scope, "grant_unavailable", message)
            }
        }));
        let mut dedup = BTreeSet::new();
        self.issues.retain(|issue| {
            dedup.insert((
                issue.path.clone(),
                issue.code.clone(),
                issue.message.clone(),
                issue.count,
            ))
        });
        let subclass_unlocks = self
            .class_levels
            .keys()
            .filter_map(|reference| {
                let class = self.catalog.get(reference)?;
                let class_levels = progression::subclass_unlock_levels(self.catalog, class);
                (!class_levels.is_empty()).then(|| super::SubclassUnlocks {
                    class: reference.clone(),
                    class_levels,
                })
            })
            .collect();
        let class_levels = self
            .class_levels
            .into_iter()
            .map(|(class, level)| ClassLevel { class, level })
            .collect();
        let result = BuilderResult {
            acquired_language_choices: self.acquired_language_choices,
            origin_rules: self.input.origin_rules,
            armor_training,
            origin_ability_plan: None,
            draft_origin_ability_allocation: None,
            origin_choices_need_review: self
                .superseded_origin_choices
                .iter()
                .any(|id| !self.choice_keys.contains(id)),
            subclass_unlocks,
            species_sizes,
            complete: self.issues.is_empty(),
            issues: self.issues,
            references: self.references.into_iter().collect(),
            levels: self.levels,
            class_levels,
            choices: self.choice_views,
            retained_choices: self.retained,
            formula_preparation_sources: self.preparation_limits.keys().cloned().collect(),
            spell_selection_tracks: self
                .tracks
                .into_iter()
                .filter(|(track, _)| {
                    [
                        "/spellbook",
                        "/spells-prepared",
                        "/spells-known",
                        "/spell-cantrips",
                    ]
                    .iter()
                    .any(|suffix| track.ends_with(suffix))
                })
                .collect(),
            replacements: self.replacement_views,
            applied_replacements: self.applied_replacements,
            always_prepared_spells: self
                .always_prepared
                .into_values()
                .flat_map(BTreeMap::into_values)
                .flatten()
                .collect(),
            granted_spells: self.granted_spells.into_values().collect(),
            retained_replacements: self.retained_replacements,
            abilities,
            stats,
            grants,
            shop,
            standard_coins: standard_coins(self.catalog),
        };
        (result, self.proficiency_rules)
    }
}

fn evaluate_proficiencies(
    catalog: &Catalog<'_>,
    input: &BuilderInput,
    baseline: u8,
    replay: bool,
    suppressed: &BTreeSet<(String, String)>,
) -> BuilderResult {
    let mut blocked = proficiencies::Blocked::new();
    let mut retried = BTreeSet::new();
    loop {
        let (mut result, rules) =
            Evaluation::new(catalog, input, baseline, replay, suppressed, &blocked).finish();
        let proficiency_baseline = if replay && baseline == 0 {
            result.levels.len() as u8
        } else {
            baseline
        };
        let conflicts = rules.conflicts(proficiency_baseline);
        if !conflicts.is_empty() {
            blocked.extend(conflicts);
            continue;
        }
        // A winning choice may depend on a different choice that was rejected. Allow
        // a contender to return once the claim that displaced it has disappeared.
        let restored: Vec<_> = rules
            .restorable(&blocked, proficiency_baseline)
            .filter(|key| retried.insert((*key).clone()))
            .cloned()
            .collect();
        if !restored.is_empty() {
            for key in restored {
                blocked.remove(&key);
            }
            continue;
        }
        rules.annotate(&mut result, proficiency_baseline);
        return result;
    }
}

pub(super) fn evaluate(
    catalog: &Catalog<'_>,
    input: &BuilderInput,
    baseline: u8,
    replay: bool,
) -> BuilderResult {
    let mut suppressed = BTreeSet::new();
    let mut result = evaluate_proficiencies(catalog, input, baseline, replay, &suppressed);
    if result.retained_replacements.is_empty() {
        return result;
    }

    // Recalculate descendants without the replaced options. A replacement that
    // becomes illegal on that replay cannot withdraw its original option.
    let mut allowed = input.clone();
    let mut rejected = Vec::new();
    allowed.replacements = result.retained_replacements.clone();
    for issue in &result.issues {
        if result
            .replacements
            .iter()
            .any(|view| view.id == issue.path && input.replacements.contains_key(&view.id))
            && !result.retained_replacements.contains_key(&issue.path)
        {
            rejected.push(issue.clone());
        }
    }
    loop {
        suppressed.extend(
            allowed
                .replacements
                .values()
                .map(|row| (row.choice_id.clone(), row.old_option.clone())),
        );
        result = evaluate_proficiencies(catalog, &allowed, baseline, replay, &suppressed);
        if allowed.replacements == result.retained_replacements {
            break;
        }
        rejected.extend(
            result
                .issues
                .iter()
                .filter(|issue| {
                    allowed.replacements.contains_key(&issue.path)
                        && !result.retained_replacements.contains_key(&issue.path)
                })
                .cloned(),
        );
        allowed.replacements = result.retained_replacements.clone();
        suppressed.clear();
    }
    if !rejected.is_empty() || input.replacements != result.retained_replacements {
        result.complete = false;
        result.issues.extend(rejected);
        if !result
            .issues
            .iter()
            .any(|issue| issue.path == "/replacements")
        {
            result.issues.push(issue(
                "/replacements",
                "invalid_replacement",
                "Almeno una sostituzione non è applicabile.",
            ));
        }
    }
    result
}
