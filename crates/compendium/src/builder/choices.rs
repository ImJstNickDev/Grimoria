use std::collections::{BTreeMap, BTreeSet};

use serde::Deserialize;
use serde_json::{Value, json};

use super::mechanics::{Grant, PredicateContext, Target, invalid_rule, values};
use super::progression;
use super::stats::{self, ClassStatsInput};
use super::{
    AppliedGrant, AppliedReplacement, Benefit, BuilderInput, BuilderResult, Catalog, CatalogEntry,
    ChoiceOptionView, ChoiceView, ClassLevel, Diagnostic, EntryRef, GrantOrigin, Modifier,
    ReplacementInput, ReplacementView,
};

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Group {
    id: String,
    min: usize,
    max: usize,
    options: Vec<OptionRule>,
    selection_track: Option<String>,
    label: Option<String>,
    #[serde(default)]
    dynamic: bool,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct OptionRule {
    id: String,
    label: Option<String>,
    entry: Option<Target>,
    resolved_entry: Option<EntryRef>,
    exclude_track: Option<String>,
    requires_track: Option<String>,
    #[serde(default)]
    exclude_owned: bool,
    #[serde(default)]
    prerequisites: Vec<Value>,
    #[serde(default)]
    grants: Vec<Value>,
    #[serde(default)]
    choices: Vec<Value>,
}

struct Choice<'a> {
    id: String,
    source: &'a CatalogEntry,
    level: u8,
    rule: Group,
}

struct Pending<'a> {
    entry: &'a CatalogEntry,
    source: &'a CatalogEntry,
    scope: String,
    quantity: u64,
    repeatable: bool,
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
}

#[derive(Clone)]
struct Declaration<'a> {
    id: String,
    level: u8,
    source: &'a CatalogEntry,
    rule: Value,
}

struct Evaluation<'a> {
    catalog: &'a Catalog<'a>,
    input: &'a BuilderInput,
    baseline: u8,
    level: u8,
    issues: Vec<Diagnostic>,
    levels: Vec<super::LevelStep>,
    class_levels: BTreeMap<EntryRef, u8>,
    class_stats: Vec<ClassStatsInput<'a>>,
    subclasses: BTreeMap<EntryRef, &'a CatalogEntry>,
    choices: Vec<Choice<'a>>,
    choice_views: Vec<ChoiceView>,
    choice_keys: BTreeSet<String>,
    retained: BTreeMap<String, Vec<String>>,
    selected: Vec<SelectedOption<'a>>,
    tracks: BTreeMap<String, BTreeSet<EntryRef>>,
    acquired: BTreeSet<EntryRef>,
    unique_grants: BTreeMap<(bool, EntryRef), usize>,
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

fn is_equipment(kind: &str) -> bool {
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
        suppressed: &'a BTreeSet<(String, String)>,
    ) -> Self {
        Self {
            catalog,
            input,
            baseline,
            level: 1,
            issues: Vec::new(),
            levels: Vec::new(),
            class_levels: BTreeMap::new(),
            class_stats: Vec::new(),
            subclasses: BTreeMap::new(),
            choices: Vec::new(),
            choice_views: Vec::new(),
            choice_keys: BTreeSet::new(),
            retained: BTreeMap::new(),
            selected: Vec::new(),
            tracks: BTreeMap::new(),
            acquired: BTreeSet::new(),
            unique_grants: BTreeMap::new(),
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
        }
    }

    fn predicates<'s>(&'s self, scores: &'s BTreeMap<String, i32>) -> PredicateContext<'s> {
        PredicateContext {
            catalog: self.catalog,
            level: self.level,
            class_levels: &self.class_levels,
            abilities: scores,
            acquired: &self.acquired,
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
        let mut problems =
            context.check_values(&row.reference, values(&row.data, "prerequisites"), path);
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

    fn add_grant(&mut self, source: &CatalogEntry, benefit: Benefit) {
        self.references.insert(source.reference.clone());
        let identity = match &benefit {
            Benefit::Entry { entry, .. }
                if self.catalog.get(entry).is_some_and(|row| {
                    row.kind != "currency"
                        && !is_equipment(&row.kind)
                        && !(row.kind == "feat" && row.data["repeatable"] == true)
                }) =>
            {
                Some((false, entry.clone()))
            }
            Benefit::Proficiency { entry } => Some((true, entry.clone())),
            _ => None,
        };
        if let Some(identity) = identity {
            if let Some(index) = self.unique_grants.get(&identity) {
                let acquired = &mut self.grants[*index];
                let origin = GrantOrigin {
                    source: source.reference.clone(),
                    level: self.level,
                };
                if (acquired.source != origin.source || acquired.level != origin.level)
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
            benefit,
            also_granted_by: Vec::new(),
        });
    }

    fn add_target(
        &mut self,
        source: &'a CatalogEntry,
        target: &'a CatalogEntry,
        scope: &str,
        quantity: u64,
        repeatable: bool,
    ) {
        self.pending.push(Pending {
            entry: target,
            source,
            scope: scope.to_owned(),
            quantity,
            repeatable,
        });
    }

    fn start_root(&mut self, row: &'a CatalogEntry, scope: &str) {
        self.add_target(row, row, scope, 1, false);
    }

    fn acquire(&mut self, pending: Pending<'a>) {
        let row = pending.entry;
        let first = self.acquired.insert(row.reference.clone());
        self.references.insert(row.reference.clone());
        if pending.source.reference != row.reference {
            self.add_grant(
                pending.source,
                Benefit::Entry {
                    entry: row.reference.clone(),
                    quantity: pending.quantity,
                },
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
                self.mechanics(row, &row.data, &pending.scope);
                for edge in &row.relations {
                    if edge.kind == "grants" {
                        self.target_grant(row, &edge.target, &pending.scope, 1);
                    }
                }
            }
        }
    }

    fn target_grant(&mut self, source: &'a CatalogEntry, id: &str, scope: &str, quantity: u64) {
        if let Some(row) = self.catalog.target(&source.reference, id) {
            self.add_target(source, row, scope, quantity, false);
        } else {
            self.issues.push(unavailable(scope));
        }
    }

    fn apply_grant(&mut self, source: &'a CatalogEntry, grant: Grant, scope: &str) {
        match grant {
            Grant::Entry { entry, quantity } => {
                self.target_grant(source, &entry.target, scope, quantity.unwrap_or(1))
            }
            Grant::Proficiency { entry } => {
                match self.catalog.target(&source.reference, &entry.target) {
                    Some(row) => {
                        self.references.insert(row.reference.clone());
                        self.acquired.insert(row.reference.clone());
                        self.add_grant(
                            source,
                            Benefit::Proficiency {
                                entry: row.reference.clone(),
                            },
                        );
                    }
                    None => self.issues.push(unavailable(scope)),
                }
            }
            Grant::Modifier { modifier } => self.add_grant(source, Benefit::Modifier { modifier }),
            Grant::Resource { entry, amount } => {
                match self.catalog.target(&source.reference, &entry.target) {
                    Some(row) if row.kind == "resource" => {
                        self.references.insert(row.reference.clone());
                        self.acquired.insert(row.reference.clone());
                        self.add_grant(
                            source,
                            Benefit::Resource {
                                entry: row.reference.clone(),
                                amount,
                            },
                        );
                    }
                    _ => self.issues.push(unavailable(scope)),
                }
            }
            Grant::Rule { description } => self.add_grant(source, Benefit::Rule { description }),
        }
    }

    fn decode_grants(
        &mut self,
        source: &'a CatalogEntry,
        row: &Value,
        scope: &str,
    ) -> BTreeSet<String> {
        let mut targets = BTreeSet::new();
        for value in values(row, "grants") {
            match serde_json::from_value::<Grant>(value.clone()) {
                Ok(grant) => {
                    if let Some(target) = grant.target() {
                        targets.insert(target.to_owned());
                    }
                    self.apply_grant(source, grant, scope);
                }
                Err(_) => self.issues.push(invalid_rule(scope)),
            }
        }
        targets
    }

    fn mechanics(&mut self, source: &'a CatalogEntry, row: &Value, scope: &str) {
        let targets = self.decode_grants(source, row, scope);
        for field in ["features", "traits", "feats", "equipment"] {
            for target in values(row, field)
                .iter()
                .filter_map(|row| row["target"].as_str())
            {
                if !targets.contains(target) {
                    self.target_grant(source, target, scope, 1);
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
                Ok(modifier) => self.add_grant(source, Benefit::Modifier { modifier }),
                Err(_) => self.issues.push(invalid_rule(scope)),
            }
        }
        for definition in values(row, "choices") {
            self.add_choice(source, scope, definition);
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
            self.add_choice(
                source,
                scope,
                &json!({
                    "id":format!("ability-increase-{}",index+1),
                    "min":definition["choose"], "max":definition["choose"], "options":options
                }),
            );
        }
    }

    fn add_choice(&mut self, source: &'a CatalogEntry, scope: &str, definition: &Value) {
        match serde_json::from_value::<Group>(definition.clone()) {
            Ok(rule)
                if rule.min <= rule.max
                    && rule.max > 0
                    && (rule.dynamic || rule.max <= rule.options.len()) =>
            {
                let id = format!("{}/{scope}/{}", source.reference.key(), rule.id);
                if self.choice_keys.insert(id.clone()) {
                    self.choices.push(Choice {
                        id,
                        source,
                        level: self.level,
                        rule,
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
            self.catalog.get(reference)
        } else {
            option
                .entry
                .as_ref()
                .and_then(|entry| self.catalog.target(&source.reference, &entry.target))
        }
    }

    fn option_is_visible(&self, source: &CatalogEntry, option: &OptionRule) -> bool {
        (!optional_entry(option) || self.option_target(source, option).is_some())
            && option
                .grants
                .iter()
                .chain(&option.prerequisites)
                .all(|rule| {
                    crate::domain_schema::references(rule)
                        .iter()
                        .all(|(_, id)| self.catalog.target(&source.reference, id).is_some())
                })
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
        if accepted {
            return Vec::new();
        }
        let mut problems = Vec::new();
        if let Some(row) = self.option_target(source, option) {
            if !self.catalog.is_selectable(&row.reference)
                && self.level > self.baseline
                && !self.input.historical_references.contains(&row.reference)
            {
                problems.push(unavailable(path));
            }
            if (option.exclude_owned || row.kind == "feat" && row.data["repeatable"] != true)
                && self.acquired.contains(&row.reference)
            {
                problems.push(issue(
                    path,
                    "already_acquired",
                    "Questa opzione è già stata acquisita.",
                ));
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
        problems.extend(self.predicates(&scores).check_values(
            &source.reference,
            &option.prerequisites,
            path,
        ));
        for grant in &option.grants {
            if serde_json::from_value::<Grant>(grant.clone()).is_err() {
                problems.push(invalid_rule(path));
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
    ) -> Option<&'a CatalogEntry> {
        let target = self.option_target(source, option);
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
            .filter_map(|grant| serde_json::from_value::<Grant>(grant.clone()).ok())
            .collect::<Vec<_>>();
        let mut ordinary = Vec::new();
        for grant in grants {
            if let Some(row) = target
                && let Grant::Entry { entry, quantity } = &grant
                && entry.target == row.reference.entry_id
            {
                self.add_target(
                    source,
                    row,
                    scope,
                    quantity.unwrap_or(1),
                    row.kind == "feat" && row.data["repeatable"] == true,
                );
            } else {
                ordinary.push(grant);
            }
        }
        if let Some(row) = target
            && !option
                .grants
                .iter()
                .any(|grant| grant["entry"]["target"] == row.reference.entry_id)
        {
            self.add_target(
                source,
                row,
                scope,
                1,
                row.kind == "feat" && row.data["repeatable"] == true,
            );
        }
        for grant in ordinary {
            self.apply_grant(source, grant, scope);
        }
        for nested in &option.choices {
            self.add_choice(source, scope, nested);
        }
        target
    }

    fn round(&mut self, first_choice: usize) {
        loop {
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
            for index in first_choice..self.choices.len() {
                let choice = &self.choices[index];
                let Some(ids) = self.input.choices.get(&choice.id) else {
                    continue;
                };
                let source = choice.source;
                let id = choice.id.clone();
                let track = choice.rule.selection_track.clone();
                let mut options = Vec::new();
                for selection in ids.iter().take(choice.rule.max) {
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
                    let suppressed = self.suppressed.contains(&(id.clone(), option.id.clone()));
                    if suppressed || self.option_issues(source, &option, &id, false).is_empty() {
                        self.retained
                            .entry(id.clone())
                            .or_default()
                            .push(option.id.clone());
                        if !suppressed {
                            let scope = format!("{id}/{}", option.id);
                            if let Some(entry) =
                                self.apply_option(source, &option, &scope, track.as_deref())
                            {
                                self.selected.push(SelectedOption {
                                    origin: SelectionOrigin::Choice(index),
                                    option_id: option.id,
                                    entry,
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
                            self.selected.push(SelectedOption {
                                origin: SelectionOrigin::Choice(index),
                                option_id: option.id,
                                entry,
                            });
                        }
                        changed = true;
                    }
                }
            }
            if !changed {
                break;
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
            entry: entry.map(|row| row.reference.clone()),
            name,
            available: issues.is_empty(),
            issues,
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
                            || self
                                .retained
                                .get(&choice.id)
                                .is_some_and(|values| values.contains(&option.id))
                    })
            })
            .map(|option| {
                self.option_view(
                    choice.source,
                    option,
                    &choice.id,
                    self.retained
                        .get(&choice.id)
                        .is_some_and(|values| values.contains(&option.id)),
                )
            })
            .collect();
        ChoiceView {
            id: choice.id.clone(),
            level: choice.level,
            source: choice.source.reference.clone(),
            selection_track: choice.rule.selection_track.clone(),
            label: choice
                .rule
                .label
                .clone()
                .unwrap_or_else(|| label(&choice.rule.id)),
            min: choice.rule.min,
            max: choice.rule.max,
            options,
        }
    }

    fn finalize_step(&mut self, first_choice: usize) {
        for pending in std::mem::take(&mut self.pending) {
            self.issues
                .extend(self.entry_issues(pending.entry, &pending.scope));
        }
        for choice in &self.choices[first_choice..] {
            let view = self.choice_view(choice);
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
            if choice.level > self.baseline && accepted < choice.rule.min {
                self.issues.push(issue(
                    &choice.id,
                    "required_choices",
                    format!("Seleziona almeno {} opzioni.", choice.rule.min),
                ));
            }
            for id in ids.iter().take(choice.rule.max) {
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
                    label: "Sostituzione".to_owned(),
                    selection_track: view.selection_track.clone(),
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
                .map(|option| self.option_view(declaration.source, &option, &declaration.id, false))
                .collect::<Vec<_>>();
            let replacement_index = self.replacement_views.len();
            self.replacement_views.push(ReplacementView {
                id: declaration.id.clone(),
                level: declaration.level,
                source: declaration.source.reference.clone(),
                kind: declaration.rule["kind"].as_str().unwrap_or("").to_owned(),
                selection_track: declaration.rule["selectionTrack"]
                    .as_str()
                    .map(str::to_owned),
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
                    .map(|row| row.entry)
            });
            let option = old
                .and_then(|old| {
                    progression::replacement_option(&declaration.rule, old, &replacement.new_option)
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
            let issues = self.option_issues(declaration.source, &option, &declaration.id, false);
            if !issues.is_empty() {
                self.issues.extend(issues);
                continue;
            }
            let suppressed = self
                .suppressed
                .contains(&(declaration.id.clone(), option.id.clone()));
            let acquired = if suppressed {
                self.option_target(declaration.source, &option)
            } else {
                self.apply_option(
                    declaration.source,
                    &option,
                    &declaration.id,
                    declaration.rule["selectionTrack"].as_str(),
                )
            };
            if let Some(acquired) = acquired {
                consumed.insert((
                    replacement.choice_id.clone(),
                    replacement.old_option.clone(),
                ));
                self.selected.push(SelectedOption {
                    origin: SelectionOrigin::Replacement(replacement_index),
                    option_id: option.id,
                    entry: acquired,
                });
                self.retained_replacements
                    .insert(declaration.id.clone(), replacement.clone());
                self.references
                    .extend([old.reference.clone(), acquired.reference.clone()]);
                self.applied_replacements.push(AppliedReplacement {
                    id: declaration.id,
                    source: declaration.source.reference.clone(),
                    level: declaration.level,
                    removed: old.reference.clone(),
                    acquired: acquired.reference.clone(),
                });
                self.round(first_choice);
            }
        }
    }

    fn dynamic_rules(&mut self, owner: &'a CatalogEntry, scope: &str, class_level: u8) {
        use super::dynamic_choices::{class_choices, class_progressions, spell_replacements};

        self.references
            .extend(class_progressions(self.catalog, owner).into_iter().cloned());
        for definition in class_choices(self.catalog, owner, class_level) {
            self.add_choice(owner, scope, &definition);
        }
        for replacement in spell_replacements(self.catalog, owner, class_level) {
            self.add_declaration(owner, scope, replacement);
        }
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
            .filter(|row| row.kind == "class")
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
        self.acquired.insert(step.class.clone());
        self.references.insert(step.class.clone());
        let scope = format!("levels/{}/{}", class.reference.key(), step.class_level);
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
            self.mechanics(class, &class.data, &initial);
            for edge in &class.relations {
                if edge.kind == "grants" {
                    self.target_grant(class, &edge.target, &scope, 1);
                }
            }
        }
        let record = progression::level_records(class, step.class_level);
        if step.class_level == 1 {
            self.mechanics(
                class,
                &progression::first_level(class, record, step.level == 1),
                &scope,
            );
        } else if let Some(record) = record {
            self.mechanics(class, record, &scope);
        }
        if let Some(record) = record {
            self.add_declarations(class, &scope, record);
        }
        self.dynamic_rules(class, &scope, step.class_level);
        self.round(first);
        if !self.subclasses.contains_key(&step.class)
            && let Some(definition) =
                progression::subclass_choice(self.catalog, class, step.class_level)
        {
            self.add_choice(class, &scope, &definition);
            self.round(first);
        }

        let subclass = self.subclasses.get(&step.class).copied();
        if let Some(subclass) = subclass {
            for row in
                progression::subclass_level_records(subclass, step.class_level, before.is_none())
            {
                let scope = format!(
                    "levels/{}/{}",
                    subclass.reference.key(),
                    row["level"].as_u64().unwrap_or_default()
                );
                self.mechanics(subclass, row, &scope);
                self.add_declarations(subclass, &scope, row);
            }
            let scope = format!("levels/{}/{}", subclass.reference.key(), step.class_level);
            self.dynamic_rules(subclass, &scope, step.class_level);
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

    fn finish(mut self) -> BuilderResult {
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
            self.round(0);
            self.finalize_step(0);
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
        for id in self.input.choices.keys() {
            if !self.choice_keys.contains(id) {
                self.issues.push(issue(
                    "/choices",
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

        let mut equipped = BTreeSet::new();
        for (index, reference) in self.input.equipped.iter().enumerate() {
            let path = format!("/equipped/{index}");
            match self.catalog.get(reference) {
                Some(row)
                    if is_equipment(&row.kind)
                        && (self.baseline > 0 || self.acquired.contains(reference)) =>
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
        let stats = stats::derive_statistics(
            self.catalog,
            self.input,
            abilities.as_ref(),
            &self.class_stats,
            species,
            &grants,
            self.baseline,
        );
        self.references.extend(stats.references.iter().cloned());
        self.issues.extend(stats.diagnostics.clone());
        let mut dedup = BTreeSet::new();
        self.issues.retain(|issue| {
            dedup.insert((
                issue.path.clone(),
                issue.code.clone(),
                issue.message.clone(),
            ))
        });
        let class_levels = self
            .class_levels
            .into_iter()
            .map(|(class, level)| ClassLevel { class, level })
            .collect();
        BuilderResult {
            complete: self.issues.is_empty(),
            issues: self.issues,
            references: self.references.into_iter().collect(),
            levels: self.levels,
            class_levels,
            choices: self.choice_views,
            retained_choices: self.retained,
            replacements: self.replacement_views,
            applied_replacements: self.applied_replacements,
            retained_replacements: self.retained_replacements,
            abilities,
            stats,
            grants,
        }
    }
}

pub(super) fn evaluate(catalog: &Catalog<'_>, input: &BuilderInput, baseline: u8) -> BuilderResult {
    let mut suppressed = BTreeSet::new();
    let mut result = Evaluation::new(catalog, input, baseline, &suppressed).finish();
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
        result = Evaluation::new(catalog, &allowed, baseline, &suppressed).finish();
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
