use std::collections::{BTreeMap, BTreeSet};

use serde::Deserialize;
use serde_json::{Value, json};

use super::mechanics::{Grant, PredicateContext, Target, invalid_rule, values};
use super::shop::{Shop, StartingGrant, standard_coins};
use super::stats::{self, ClassStatsInput};
use super::{
    AlwaysPreparedSpell, AppliedGrant, AppliedReplacement, Benefit, BuilderInput, BuilderResult,
    Catalog, CatalogEntry, ChoiceOptionView, ChoiceStep, ChoiceView, ClassLevel, Diagnostic,
    EntryRef, GrantOrigin, Modifier, OriginRules, ReplacementInput, ReplacementView,
};
use super::{dynamic_choices, origin, progression};

mod presentation;

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Group {
    id: String,
    min: usize,
    max: usize,
    options: Vec<OptionRule>,
    selection_track: Option<String>,
    label: Option<String>,
    step: Option<ChoiceStep>,
    equipment: Option<bool>,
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
}

struct Choice<'a> {
    id: String,
    source: &'a CatalogEntry,
    level: u8,
    rule: Group,
    presentation: presentation::Presentation,
    parent: Option<presentation::ChoiceParent>,
}

struct Pending<'a> {
    entry: &'a CatalogEntry,
    source: &'a CatalogEntry,
    scope: String,
    quantity: u64,
    repeatable: bool,
    prepared_for: Option<&'a CatalogEntry>,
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
    replay: bool,
    starting_grants: Vec<StartingGrant<'a>>,
    level: u8,
    issues: Vec<Diagnostic>,
    levels: Vec<super::LevelStep>,
    class_levels: BTreeMap<EntryRef, u8>,
    class_stats: Vec<ClassStatsInput<'a>>,
    subclasses: BTreeMap<EntryRef, &'a CatalogEntry>,
    choices: Vec<Choice<'a>>,
    choice_parents: BTreeMap<String, presentation::ChoiceParent>,
    choice_views: Vec<ChoiceView>,
    choice_keys: BTreeSet<String>,
    retained: BTreeMap<String, Vec<String>>,
    selected: Vec<SelectedOption<'a>>,
    tracks: BTreeMap<String, BTreeSet<EntryRef>>,
    always_prepared: BTreeMap<EntryRef, BTreeMap<EntryRef, AlwaysPreparedSpell>>,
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
    superseded_origin_choices: BTreeSet<String>,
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
    ) -> Self {
        Self {
            catalog,
            input,
            baseline,
            replay,
            starting_grants: Vec::new(),
            level: 1,
            issues: Vec::new(),
            levels: Vec::new(),
            class_levels: BTreeMap::new(),
            class_stats: Vec::new(),
            subclasses: BTreeMap::new(),
            choices: Vec::new(),
            choice_parents: BTreeMap::new(),
            choice_views: Vec::new(),
            choice_keys: BTreeSet::new(),
            retained: BTreeMap::new(),
            selected: Vec::new(),
            tracks: BTreeMap::new(),
            always_prepared: BTreeMap::new(),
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
            superseded_origin_choices: BTreeSet::new(),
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

    fn uses_origin_rules(&self) -> bool {
        self.input.origin_rules == OriginRules::Compatibility2024
            && (self.baseline == 0 || self.input.abilities.is_some())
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
            prepared_for: None,
        });
    }

    fn start_root(&mut self, row: &'a CatalogEntry, scope: &str) {
        self.add_target(row, row, scope, 1, false);
    }

    fn acquire(&mut self, pending: Pending<'a>) {
        let row = pending.entry;
        let first = self.acquired.insert(row.reference.clone());
        self.references.insert(row.reference.clone());
        if let Some(class) = pending.prepared_for {
            self.references.insert(class.reference.clone());
            self.always_prepared
                .entry(class.reference.clone())
                .or_default()
                .entry(row.reference.clone())
                .or_insert_with(|| AlwaysPreparedSpell {
                    class: class.reference.clone(),
                    entry: row.reference.clone(),
                    source: pending.source.reference.clone(),
                    name: row.name.clone(),
                });
        }
        if pending.source.reference != row.reference {
            if !self.replay
                && self.level == 1
                && (is_equipment(&row.kind) || row.kind == "currency")
            {
                // Nested options and granted features retain the starting root in their scope.
                let origin = pending
                    .scope
                    .split('/')
                    .find(|segment| !segment.contains('@'));
                let source = match origin {
                    Some("background") => self.input.background.as_ref(),
                    Some("species") => self.input.species.as_ref(),
                    Some("levels") => self.input.classes.first(),
                    _ => None,
                }
                .unwrap_or(&pending.source.reference);
                self.starting_grants.push((source, row, pending.quantity));
            }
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
                let definition = if self.uses_origin_rules() {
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
                self.mechanics(row, &definition, &pending.scope);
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
            Grant::Entry {
                entry,
                quantity,
                prepared_for: None,
            } => self.target_grant(source, &entry.target, scope, quantity.unwrap_or(1)),
            Grant::Entry {
                entry,
                quantity,
                prepared_for: Some(class),
            } => {
                match (
                    self.catalog.target(&source.reference, &entry.target),
                    self.catalog.target(&source.reference, &class.target),
                ) {
                    (Some(spell), Some(class))
                        if spell.kind == "spell" && class.kind == "class" =>
                    {
                        self.pending.push(Pending {
                            entry: spell,
                            source,
                            scope: scope.to_owned(),
                            quantity: quantity.unwrap_or(1),
                            repeatable: false,
                            prepared_for: Some(class),
                        });
                    }
                    _ => self.issues.push(unavailable(scope)),
                }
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
            Grant::Modifier { modifier } => self.add_declared_modifier(source, modifier),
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
                Ok(modifier) => self.add_declared_modifier(source, modifier),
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
        match serde_json::from_value::<Group>(definition.clone()) {
            Ok(rule)
                if rule.min <= rule.max
                    && rule.max > 0
                    && (rule.dynamic || rule.max <= rule.options.len()) =>
            {
                let id = format!("{}/{scope}/{}", source.reference.key(), rule.id);
                if self.choice_keys.insert(id.clone()) {
                    let parent = self.choice_parents.get(scope);
                    let presentation = self.choice_presentation(source, &rule, parent);
                    self.choices.push(Choice {
                        id,
                        source,
                        level: self.level,
                        rule,
                        presentation,
                        parent: parent.cloned(),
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
                );
            } else {
                ordinary.push(grant);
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
                let presentation = choice.presentation;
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
                            self.choice_parents.insert(
                                scope.clone(),
                                presentation::ChoiceParent {
                                    choice_id: id.clone(),
                                    option_id: option.id.clone(),
                                    presentation,
                                },
                            );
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
            benefits: self.choice_benefits(source, option, entry),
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
            step: choice.presentation.step,
            equipment: choice.presentation.equipment,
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
                let problem = if self.uses_origin_rules()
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
                    step: if view.kind == "spell" {
                        ChoiceStep::Spells
                    } else {
                        ChoiceStep::Features
                    },
                    equipment: false,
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
        let preparation = self.dynamic_rules(class, &scope, step.class_level);
        self.round(first);
        if !self.subclasses.contains_key(&step.class)
            && let Some(definition) =
                progression::subclass_choice(self.catalog, class, step.class_level)
        {
            self.add_choice(class, &scope, &definition);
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
                self.mechanics(subclass, row, &scope);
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
        if let Some(definition) = preparation {
            self.add_choice(class, &scope, &definition);
        }
        if let Some((source, scope, definition)) = subclass_preparation {
            self.add_choice(source, &scope, &definition);
        }
        self.round(first);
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

        let shop = if self.replay {
            // Existing sheets own these acquisitions already. A catalog update can
            // change a price without repricing a completed purchase.
            for (index, purchase) in self.input.purchases.iter().enumerate() {
                match self.catalog.get(&purchase.entry) {
                    Some(row) if is_equipment(&row.kind) => {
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
        BuilderResult {
            origin_rules: self.input.origin_rules,
            origin_choices_need_review: self
                .superseded_origin_choices
                .iter()
                .any(|id| !self.choice_keys.contains(id)),
            subclass_unlocks,
            complete: self.issues.is_empty(),
            issues: self.issues,
            references: self.references.into_iter().collect(),
            levels: self.levels,
            class_levels,
            choices: self.choice_views,
            retained_choices: self.retained,
            replacements: self.replacement_views,
            applied_replacements: self.applied_replacements,
            always_prepared_spells: self
                .always_prepared
                .into_values()
                .flat_map(BTreeMap::into_values)
                .collect(),
            retained_replacements: self.retained_replacements,
            abilities,
            stats,
            grants,
            shop,
            standard_coins: standard_coins(self.catalog),
        }
    }
}

pub(super) fn evaluate(
    catalog: &Catalog<'_>,
    input: &BuilderInput,
    baseline: u8,
    replay: bool,
) -> BuilderResult {
    let mut suppressed = BTreeSet::new();
    let mut result = Evaluation::new(catalog, input, baseline, replay, &suppressed).finish();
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
        result = Evaluation::new(catalog, &allowed, baseline, replay, &suppressed).finish();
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
