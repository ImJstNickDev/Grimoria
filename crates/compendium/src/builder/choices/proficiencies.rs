use std::collections::{BTreeMap, BTreeSet};

use serde::Deserialize;
use serde_json::Value;

use super::{
    Benefit, BuilderResult, Catalog, CatalogEntry, ChoiceStep, EntryRef, Grant, ProficiencyScope,
    Target, issue, values,
};
use crate::builder::{
    AdvancementProficiency, ProficiencyRank, TranscribedProficiencies, is_skill_or_tool_proficiency,
};

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub(super) enum Selection {
    SkillExpertise,
    SkillOrToolProficiency,
    WeaponMastery,
}

impl Selection {
    pub(super) fn step(self) -> ChoiceStep {
        match self {
            Self::SkillExpertise | Self::SkillOrToolProficiency => ChoiceStep::Proficiencies,
            Self::WeaponMastery => ChoiceStep::Options,
        }
    }

    pub(super) fn label(self) -> &'static str {
        match self {
            Self::SkillExpertise => "Maestria nelle abilità",
            Self::SkillOrToolProficiency => "Competenza in un’abilità o con uno strumento",
            Self::WeaponMastery => "Maestria delle armi",
        }
    }

    pub(super) fn kind(self) -> Kind {
        match self {
            Self::SkillExpertise => Kind::Expertise,
            Self::SkillOrToolProficiency => Kind::Proficiency,
            Self::WeaponMastery => Kind::WeaponMastery,
        }
    }

    pub(super) fn rows<'a>(
        self,
        catalog: &'_ Catalog<'a>,
    ) -> impl Iterator<Item = &'a CatalogEntry> {
        catalog.entries().filter(move |entry| match self {
            Self::SkillExpertise => entry.kind == "skill",
            Self::SkillOrToolProficiency => is_skill_or_tool_proficiency(&entry.kind, &entry.data),
            Self::WeaponMastery => weapon_mastery(catalog, entry).is_some(),
        })
    }

    pub(super) fn benefit(self, catalog: &Catalog<'_>, row: &CatalogEntry) -> Option<Benefit> {
        let entry = row.reference.clone();
        match self {
            Self::SkillExpertise if row.kind == "skill" => Some(Benefit::Expertise { entry }),
            Self::SkillOrToolProficiency if is_skill_or_tool_proficiency(&row.kind, &row.data) => {
                Some(Benefit::Proficiency { entry })
            }
            Self::WeaponMastery => Some(Benefit::WeaponMastery {
                entry,
                mastery: weapon_mastery(catalog, row)?.reference.clone(),
            }),
            _ => None,
        }
    }
}

fn weapon_mastery<'a>(catalog: &Catalog<'a>, weapon: &CatalogEntry) -> Option<&'a CatalogEntry> {
    (weapon.kind == "weapon").then_some(())?;
    catalog
        .target(
            &weapon.reference,
            weapon.data["mastery"]["target"].as_str()?,
        )
        .filter(|property| matches!(property.kind.as_str(), "feature" | "option"))
}

pub(super) fn direct(kind: &str) -> bool {
    matches!(kind, "skill" | "language" | "proficiency")
}

pub(super) fn valid_target(kind: &str) -> bool {
    direct(kind) || matches!(kind, "weapon" | "armor" | "shield" | "equipment")
}

#[derive(Clone, Copy, Eq, Ord, PartialEq, PartialOrd)]
pub(super) enum Kind {
    Proficiency,
    Expertise,
    WeaponMastery,
}

impl Kind {
    fn skill_rank(self) -> Option<ProficiencyRank> {
        match self {
            Self::Proficiency => Some(ProficiencyRank::Proficient),
            Self::Expertise => Some(ProficiencyRank::Expertise),
            Self::WeaponMastery => None,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Proficiency => "duplicate_proficiency",
            Self::Expertise => "duplicate_expertise",
            Self::WeaponMastery => "duplicate_weapon_mastery",
        }
    }

    fn message(self) -> &'static str {
        match self {
            Self::Proficiency => "Questa competenza è già concessa da un'altra fonte o scelta.",
            Self::Expertise => "Questa abilità possiede già Maestria.",
            Self::WeaponMastery => "Hai già acquisito la Maestria per questo tipo di arma.",
        }
    }
}

pub(super) type Key = (String, String);
pub(super) type Blocked = BTreeMap<Key, Kind>;

#[derive(Clone, Eq, Ord, PartialEq, PartialOrd)]
pub(super) struct Identity(Kind, EntryRef);

struct Claim {
    level: u8,
    owners: Vec<Key>,
    identity: Identity,
    conditional: bool,
    fixed_feature: Option<EntryRef>,
}

fn feature_with_fixed_grants(entry: &CatalogEntry) -> bool {
    matches!(entry.kind.as_str(), "feature" | "feat" | "trait")
}

pub(super) fn equivalents(catalog: &Catalog<'_>) -> BTreeMap<EntryRef, EntryRef> {
    catalog.equivalents(valid_target)
}

pub(in crate::builder) struct Rules {
    equivalents: BTreeMap<EntryRef, EntryRef>,
    advancement: BTreeMap<u8, BTreeMap<String, (Identity, Identity)>>,
    claims: Vec<Claim>,
    recorded: Option<(u8, BTreeMap<EntryRef, ProficiencyRank>)>,
    trained_weapons: BTreeSet<String>,
    offered: BTreeMap<Key, BTreeSet<Identity>>,
    fixed_lineage_grants: BTreeMap<Key, BTreeSet<Identity>>,
    shared_features: BTreeSet<EntryRef>,
    groups: BTreeSet<String>,
}

impl Rules {
    pub(super) fn new(
        catalog: &Catalog<'_>,
        transcription: Option<&TranscribedProficiencies>,
        advancement: &BTreeMap<u8, Vec<AdvancementProficiency>>,
    ) -> Self {
        let equivalents = equivalents(catalog);
        let proficiency = |reference: &EntryRef| {
            Identity(
                Kind::Proficiency,
                equivalents.get(reference).unwrap_or(reference).clone(),
            )
        };
        let advancement = advancement
            .iter()
            .map(|(level, swaps)| {
                let groups = swaps
                    .iter()
                    .filter(|swap| {
                        swap.choice_id
                            .starts_with(&format!("{}/", swap.source.key()))
                            && [&swap.initial, &swap.selected]
                                .into_iter()
                                .all(|reference| {
                                    catalog.get(reference).is_some_and(|row| {
                                        is_skill_or_tool_proficiency(&row.kind, &row.data)
                                    })
                                })
                    })
                    .map(|swap| {
                        (
                            swap.choice_id.clone(),
                            (proficiency(&swap.initial), proficiency(&swap.selected)),
                        )
                    })
                    .collect();
                (*level, groups)
            })
            .collect();
        let recorded = transcription.map(|transcription| {
            let ranks = catalog
                .entries()
                .filter(|entry| entry.kind == "skill")
                .filter_map(|entry| {
                    let reference = &entry.reference;
                    let canonical = equivalents.get(reference).unwrap_or(reference);
                    Some((canonical.clone(), transcription.skill_rank(reference)?))
                })
                .collect();
            (transcription.level, ranks)
        });
        Self {
            equivalents,
            advancement,
            recorded,
            claims: Vec::new(),
            trained_weapons: BTreeSet::new(),
            offered: BTreeMap::new(),
            fixed_lineage_grants: BTreeMap::new(),
            shared_features: BTreeSet::new(),
            groups: BTreeSet::new(),
        }
    }

    pub(super) fn equivalents(&self) -> &BTreeMap<EntryRef, EntryRef> {
        &self.equivalents
    }

    pub(super) fn canonical<'a>(&'a self, entry: &'a EntryRef) -> &'a EntryRef {
        self.equivalents.get(entry).unwrap_or(entry)
    }

    fn identity(&self, kind: Kind, entry: &EntryRef) -> Identity {
        Identity(kind, self.canonical(entry).clone())
    }

    pub(super) fn record(
        &mut self,
        catalog: &Catalog<'_>,
        level: u8,
        source: &CatalogEntry,
        selection: Option<&ProficiencyScope<'_>>,
        benefit: &Benefit,
    ) {
        let (kind, entry) = match benefit {
            Benefit::Proficiency { entry } => {
                if let Some(row) = catalog.get(entry).filter(|row| row.kind == "proficiency") {
                    self.trained_weapons.extend(
                        values(&row.data, "weaponCategories")
                            .iter()
                            .filter_map(Value::as_str)
                            .map(str::to_owned),
                    );
                }
                (Kind::Proficiency, entry)
            }
            Benefit::Expertise { entry } => (Kind::Expertise, entry),
            Benefit::WeaponMastery { entry, .. } => (Kind::WeaponMastery, entry),
            _ => return,
        };
        self.claims.push(Claim {
            identity: self.identity(kind, entry),
            level,
            owners: selection
                .map(|scope| scope.owners.clone())
                .unwrap_or_default(),
            conditional: false,
            fixed_feature: (kind == Kind::Proficiency
                && feature_with_fixed_grants(source)
                && selection.is_some_and(|scope| scope.choice_source != &source.reference))
            .then(|| source.reference.clone()),
        });
    }

    pub(super) fn mark_conditional(&mut self) {
        self.claims
            .last_mut()
            .expect("conditional skill grant")
            .conditional = true;
    }

    pub(super) fn record_shared_source(
        &mut self,
        catalog: &Catalog<'_>,
        source: &CatalogEntry,
        level: u8,
        owners: Vec<Key>,
        acquired: &BTreeSet<EntryRef>,
    ) {
        if !matches!(
            source.kind.as_str(),
            "feature" | "feat" | "trait" | "option"
        ) {
            return;
        }
        if self.claims.iter().any(|claim| {
            claim.fixed_feature.as_ref() == Some(&source.reference) && claim.owners != owners
        }) {
            self.shared_features.insert(source.reference.clone());
        }
        // Mechanics are applied once per entry. A second route to the same entry
        // still carries the active automatic benefits for choice precedence.
        let benefits = self.preview(catalog, source, Some(source), &[], None, Some(acquired));
        for identity in benefits {
            if self.claims.iter().any(|claim| claim.identity == identity)
                && !self.claims.iter().any(|claim| {
                    claim.identity == identity && claim.owners == owners && claim.level == level
                })
            {
                self.claims.push(Claim {
                    identity,
                    level,
                    owners: owners.clone(),
                    conditional: false,
                    fixed_feature: None,
                });
            }
        }
    }

    fn identity_at<'a>(&'a self, claim: &'a Claim, level: u8) -> &'a Identity {
        self.advancement
            .get(&level)
            .and_then(|groups| groups.get(&claim.owners.last()?.0))
            .filter(|(initial, _)| initial == &claim.identity)
            .map_or(&claim.identity, |(_, selected)| selected)
    }

    pub(in crate::builder) fn rest_skill_acquired(
        &self,
        entry: &CatalogEntry,
        level: u8,
    ) -> Option<bool> {
        if entry.kind != "skill" {
            return None;
        }
        let reference = self.canonical(&entry.reference);
        self.advancement
            .get(&level)?
            .values()
            .any(|(initial, selected)| &initial.1 == reference || &selected.1 == reference)
            .then(|| {
                self.skill_rank(entry, level)
                    .is_some_and(|rank| rank >= ProficiencyRank::Proficient)
            })
    }

    pub(super) fn skill_rank(&self, entry: &CatalogEntry, level: u8) -> Option<ProficiencyRank> {
        let reference = self.canonical(&entry.reference);
        let snapshot = self.recorded.as_ref().filter(|(at, _)| *at < level);
        let recorded = snapshot.and_then(|(at, ranks)| Some((*at, *ranks.get(reference)?)));
        self.claims
            .iter()
            .filter(|claim| {
                &self.identity_at(claim, level).1 == reference
                    && claim.level <= level
                    && recorded.is_none_or(|(at, _)| claim.level > at)
            })
            .filter_map(|claim| self.identity_at(claim, level).0.skill_rank())
            .chain(recorded.map(|(_, rank)| rank))
            .max()
            .or_else(|| snapshot.is_none().then_some(ProficiencyRank::None))
    }

    pub(super) fn conditional_kind(
        &self,
        entry: &CatalogEntry,
        level: u8,
        path: &str,
    ) -> Result<Kind, super::Diagnostic> {
        match self.skill_rank(entry, level) {
            Some(ProficiencyRank::None | ProficiencyRank::Half) => Ok(Kind::Proficiency),
            Some(ProficiencyRank::Proficient) => Ok(Kind::Expertise),
            Some(ProficiencyRank::Expertise) => Err(conflict_issue(path, Kind::Expertise)),
            None => Err(issue(
                path,
                "skill_rank_unverified",
                "La trascrizione non indica il grado di competenza per questa abilità.",
            )),
        }
    }

    pub(super) fn claimed_kind(
        &self,
        entry: &CatalogEntry,
        choice: &str,
        option: &str,
    ) -> Option<Kind> {
        let reference = self.canonical(&entry.reference);
        self.claims
            .iter()
            .rev()
            .find(|claim| {
                &claim.identity.1 == reference
                    && claim
                        .owners
                        .last()
                        .is_some_and(|(group, item)| group == choice && item == option)
            })
            .map(|claim| claim.identity.0)
    }

    pub(super) fn eligible(&self, selection: Selection, entry: &CatalogEntry, level: u8) -> bool {
        match selection {
            Selection::SkillOrToolProficiency => {
                is_skill_or_tool_proficiency(&entry.kind, &entry.data)
            }
            Selection::SkillExpertise => self
                .skill_rank(entry, level)
                .is_some_and(|rank| rank >= ProficiencyRank::Proficient),
            Selection::WeaponMastery => {
                let trained = self.identity(Kind::Proficiency, &entry.reference);
                self.claims.iter().any(|claim| claim.identity == trained)
                    || entry.data["category"]
                        .as_str()
                        .is_some_and(|category| self.trained_weapons.contains(category))
            }
        }
    }

    fn recorded_identities(&self, baseline: u8) -> impl Iterator<Item = Identity> + '_ {
        self.recorded
            .iter()
            .filter(move |(level, _)| *level <= baseline)
            .flat_map(|(_, ranks)| ranks)
            .flat_map(|(reference, rank)| {
                [Kind::Proficiency, Kind::Expertise]
                    .into_iter()
                    .filter(|kind| kind.skill_rank().is_some_and(|value| value <= *rank))
                    .map(|kind| Identity(kind, reference.clone()))
            })
    }

    pub(super) fn overrides_earlier_rank(
        &self,
        entry: &EntryRef,
        rank: ProficiencyRank,
        earlier: u8,
        later: u8,
    ) -> bool {
        self.recorded.as_ref().is_some_and(|(level, ranks)| {
            earlier <= *level
                && *level < later
                && ranks
                    .get(self.canonical(entry))
                    .is_some_and(|recorded| *recorded < rank)
        })
    }

    fn effective_claim(&self, claim: &Claim, baseline: u8) -> bool {
        let Some((at, ranks)) = &self.recorded else {
            return true;
        };
        *at > baseline
            || claim.level > *at
            || claim
                .identity
                .0
                .skill_rank()
                .zip(ranks.get(&claim.identity.1))
                .is_none_or(|(rank, recorded)| rank <= *recorded)
    }

    pub(super) fn offer(
        &mut self,
        key: Key,
        mut claims: BTreeSet<Identity>,
        fixed_lineage_grants: BTreeSet<Identity>,
    ) {
        if !fixed_lineage_grants.is_empty() {
            claims.retain(|identity| !fixed_lineage_grants.contains(identity));
            self.fixed_lineage_grants
                .insert(key.clone(), fixed_lineage_grants);
        }
        if !claims.is_empty() {
            self.groups.insert(key.0.clone());
            self.offered.insert(key, claims);
        }
    }

    pub(super) fn group(&mut self, id: &str) {
        self.groups.insert(id.to_owned());
    }

    /// Confirmed historical selections and fixed grants reserve their identities before any
    /// draft selection. An option's descendants follow their parent, then compete by level
    /// and stable IDs. A conflicting option cannot reserve its other benefits.
    pub(super) fn conflicts(&self, baseline: u8) -> Blocked {
        let mut owned: BTreeSet<_> = self.recorded_identities(baseline).collect();
        let mut choices = BTreeMap::<_, BTreeSet<_>>::new();
        for claim in self
            .claims
            .iter()
            .filter(|claim| self.effective_claim(claim, baseline))
        {
            let identity = self.identity_at(claim, baseline.saturating_add(1));
            let fixed_lineage = claim
                .owners
                .last()
                .and_then(|owner| self.fixed_lineage_grants.get(owner))
                .is_some_and(|fixed| fixed.contains(&claim.identity));
            // A feature owns its fixed training independently of the choice that acquired it.
            // A second acquisition of the same feature still competes with the existing route.
            let fixed_feature = !claim.conditional
                && claim
                    .fixed_feature
                    .as_ref()
                    .is_some_and(|source| !self.shared_features.contains(source));
            if claim.level <= baseline || claim.owners.is_empty() || fixed_lineage || fixed_feature
            {
                owned.insert(identity.clone());
            } else {
                choices
                    .entry((claim.level, claim.owners.len(), &claim.owners))
                    .or_default()
                    .insert(identity.clone());
            }
        }
        let mut rejected = Blocked::new();
        for ((_, _, owners), benefits) in choices {
            let (owner, ancestors) = owners.split_last().expect("chosen grant");
            if ancestors
                .iter()
                .any(|ancestor| rejected.contains_key(ancestor))
            {
                continue;
            }
            if let Some(conflict) = benefits.iter().find(|identity| owned.contains(*identity)) {
                rejected.insert(owner.clone(), conflict.0);
            } else {
                owned.extend(benefits);
            }
        }
        rejected
    }

    pub(super) fn restorable<'a>(
        &'a self,
        blocked: &'a Blocked,
        baseline: u8,
    ) -> impl Iterator<Item = &'a Key> {
        blocked.keys().filter(move |key| {
            self.offered.get(*key).is_some_and(|offered| {
                !offered.iter().any(|identity| {
                    self.claims.iter().any(|claim| {
                        self.identity_at(claim, baseline.saturating_add(1)) == identity
                    })
                })
            })
        })
    }

    pub(super) fn annotate(&self, result: &mut BuilderResult, baseline: u8) {
        let mut owned: BTreeSet<_> = self.recorded_identities(baseline).collect();
        let mut conditional = BTreeMap::<_, u8>::new();
        for claim in self
            .claims
            .iter()
            .filter(|claim| self.effective_claim(claim, baseline))
        {
            let identity = self.identity_at(claim, baseline.saturating_add(1));
            if claim.conditional {
                conditional
                    .entry(identity)
                    .and_modify(|level| *level = (*level).min(claim.level))
                    .or_insert(claim.level);
            } else {
                owned.insert(identity.clone());
            }
        }
        for choice in &mut result.choices {
            if !self.groups.contains(&choice.id) || choice.level <= baseline {
                continue;
            }
            let accepted = result.retained_choices.get(&choice.id);
            let mut distinct = BTreeSet::new();
            let mut other_options = 0;
            for option in &mut choice.options {
                let key = (choice.id.clone(), option.id.clone());
                let offered = self.offered.get(&key);
                if !accepted.is_some_and(|accepted| accepted.contains(&option.id))
                    && let Some(conflict) = offered.and_then(|offered| {
                        offered.iter().find(|identity| {
                            owned.contains(*identity)
                                || conditional
                                    .get(*identity)
                                    .is_some_and(|level| *level < choice.level)
                        })
                    })
                {
                    option.available = false;
                    let diagnostic = conflict_issue(&choice.id, conflict.0);
                    if !option.issues.contains(&diagnostic) {
                        option.issues.push(diagnostic);
                    }
                }
                if option.available {
                    if let Some(offered) = offered {
                        distinct.insert(offered);
                    } else {
                        other_options += 1;
                    }
                }
            }
            if distinct.len() + other_options < choice.min {
                result.issues.push(issue(
                    &choice.id,
                    "proficiency_options_unavailable",
                    "Le opzioni di catalogo idonee non bastano a completare questa scelta.",
                ));
                result.complete = false;
            }
        }
    }

    pub(super) fn lineage_grants(
        &self,
        catalog: &Catalog<'_>,
        source: &CatalogEntry,
        target: Option<&CatalogEntry>,
        grants: &[Value],
    ) -> BTreeSet<Identity> {
        let lineage_targets = grants.iter().filter_map(|grant| {
            if grant["kind"] != "entry" {
                return None;
            }
            catalog
                .target(&source.reference, grant["entry"]["target"].as_str()?)
                .filter(|entry| entry.kind == "lineage")
        });
        let mut lineage_targets = target.into_iter().chain(lineage_targets);
        let Some(lineage) = lineage_targets.next() else {
            return BTreeSet::new();
        };
        if source.kind != "species"
            || lineage.kind != "lineage"
            || lineage_targets.any(|entry| entry.reference != lineage.reference)
            || lineage.data["parent"]["target"]
                .as_str()
                .and_then(|id| catalog.target(&lineage.reference, id))
                .is_none_or(|parent| parent.reference != source.reference)
        {
            return BTreeSet::new();
        }

        // A lineage supplies its fixed proficiencies automatically. Grants added
        // by the option itself still participate in the ordinary choice quotas.
        let extra_grants: Vec<_> = grants
            .iter()
            .filter(|grant| {
                grant["kind"] != "entry"
                    || grant["entry"]["target"].as_str()
                        != Some(lineage.reference.entry_id.as_str())
            })
            .cloned()
            .collect();
        let explicit = self.preview(catalog, source, None, &extra_grants, None, None);
        self.preview(catalog, source, Some(lineage), &[], None, None)
            .into_iter()
            .filter(|identity| identity.0 == Kind::Proficiency && !explicit.contains(identity))
            .collect()
    }

    pub(super) fn offered_proficiencies(
        &self,
        catalog: &Catalog<'_>,
        source: &CatalogEntry,
        target: Option<&CatalogEntry>,
        grants: &[Value],
        selection: Option<Selection>,
        acquired: &BTreeSet<EntryRef>,
    ) -> BTreeSet<Identity> {
        let is_new_feature = |entry: &CatalogEntry| {
            feature_with_fixed_grants(entry) && !acquired.contains(&entry.reference)
        };
        let is_new_feature_grant = |grant: &Value| {
            grant["kind"] == "entry"
                && grant["entry"]["target"]
                    .as_str()
                    .and_then(|id| catalog.target(&source.reference, id))
                    .is_some_and(is_new_feature)
        };
        let mut offered = self.preview(catalog, source, target, grants, selection, None);
        if selection.is_none()
            && (target.is_some_and(is_new_feature) || grants.iter().any(is_new_feature_grant))
        {
            // The option can also declare direct picks. Keep those claims and the older
            // expertise and mastery handling while excluding fixed training of new features.
            let direct_grants: Vec<_> = grants
                .iter()
                .filter(|grant| !is_new_feature_grant(grant))
                .cloned()
                .collect();
            let direct = self.preview(
                catalog,
                source,
                target.filter(|entry| !is_new_feature(entry)),
                &direct_grants,
                None,
                None,
            );
            offered.retain(|identity| identity.0 != Kind::Proficiency || direct.contains(identity));
        }
        offered
    }

    pub(super) fn preview(
        &self,
        catalog: &Catalog<'_>,
        source: &CatalogEntry,
        target: Option<&CatalogEntry>,
        grants: &[Value],
        selection: Option<Selection>,
        acquired: Option<&BTreeSet<EntryRef>>,
    ) -> BTreeSet<Identity> {
        if let Some(selection) = selection {
            return target
                .into_iter()
                .map(|row| self.identity(selection.kind(), &row.reference))
                .collect();
        }
        let mut targets = Vec::new();
        let mut claimed = BTreeSet::new();
        self.preview_grants(catalog, source, grants, &mut targets, &mut claimed);
        targets.extend(target);
        let mut visited = BTreeSet::new();
        while let Some(row) = targets.pop() {
            if !visited.insert(&row.reference)
                || acquired.is_some_and(|acquired| !acquired.contains(&row.reference))
            {
                continue;
            }
            if direct(&row.kind) {
                claimed.insert(self.identity(Kind::Proficiency, &row.reference));
            } else if matches!(
                row.kind.as_str(),
                "option" | "feature" | "feat" | "trait" | "lineage"
            ) {
                self.preview_grants(
                    catalog,
                    row,
                    values(&row.data, "grants"),
                    &mut targets,
                    &mut claimed,
                );
                targets.extend(
                    ["features", "traits", "feats"]
                        .into_iter()
                        .flat_map(|key| values(&row.data, key))
                        .filter_map(|reference| {
                            catalog.target(&row.reference, reference["target"].as_str()?)
                        }),
                );
                targets.extend(
                    row.relations
                        .iter()
                        .filter(|edge| edge.kind == "grants")
                        .filter_map(|edge| catalog.target(&row.reference, &edge.target)),
                );
            }
        }
        claimed
    }

    fn preview_grants<'a>(
        &self,
        catalog: &Catalog<'a>,
        source: &CatalogEntry,
        grants: &[Value],
        targets: &mut Vec<&'a CatalogEntry>,
        claimed: &mut BTreeSet<Identity>,
    ) {
        for grant in grants
            .iter()
            .filter_map(|value| serde_json::from_value::<Grant>(value.clone()).ok())
        {
            let row = |entry: Target| catalog.target(&source.reference, &entry.target);
            let (kind, target) = match grant {
                Grant::Proficiency { entry } => (Kind::Proficiency, row(entry)),
                Grant::Expertise { entry } => (Kind::Expertise, row(entry)),
                Grant::WeaponMastery { entry } => (Kind::WeaponMastery, row(entry)),
                Grant::Entry { entry, .. } => {
                    targets.extend(row(entry));
                    continue;
                }
                _ => continue,
            };
            if let Some(target) = target {
                claimed.insert(self.identity(kind, &target.reference));
            }
        }
    }
}

pub(super) fn conflict_issue(path: &str, kind: Kind) -> super::Diagnostic {
    issue(path, kind.name(), kind.message())
}

pub(super) fn base_languages<'a>(
    catalog: &Catalog<'a>,
    replay: bool,
    input: &crate::builder::BuilderInput,
) -> Option<&'a CatalogEntry> {
    catalog
        .entries()
        .filter(|row| {
            !row.operational.provider
                && row.kind == "rule"
                && row.edition == "2024"
                && row.data["characterLanguages"] == "2024"
        })
        .filter_map(|row| {
            if !replay {
                return row.selectable.then_some((false, row));
            }
            // A release adoption remaps saved choice IDs to the approved revision.
            let prefix = format!("{}/character-languages/", row.reference.key());
            let selected = input
                .choices
                .range(prefix.clone()..)
                .next()
                .is_some_and(|(key, _)| key.starts_with(&prefix));
            (selected || input.historical_references.contains(&row.reference))
                .then_some((selected, row))
        })
        .min_by_key(|(selected, row)| {
            (
                !selected,
                row.reference.entry_id != "rule.phb-2024.character-languages",
                &row.reference,
            )
        })
        .map(|(_, row)| row)
}

pub(super) fn without_legacy_languages(
    source: &CatalogEntry,
    definition: &mut Value,
) -> Option<Vec<String>> {
    if source.edition != "2014" || !matches!(source.kind.as_str(), "species" | "lineage") {
        return None;
    }
    let defaults = source.data.get("legacyDefaultLanguages")?;
    let entries: BTreeSet<_> = values(defaults, "entries")
        .iter()
        .filter_map(|entry| entry["target"].as_str())
        .filter(|id| id.starts_with("language."))
        .collect();
    if let Some(grants) = definition["grants"].as_array_mut() {
        grants.retain(|grant| {
            !(matches!(grant["kind"].as_str(), Some("proficiency" | "entry"))
                && grant["entry"]["target"]
                    .as_str()
                    .is_some_and(|id| entries.contains(id)))
        });
    }
    let ids: BTreeSet<_> = values(defaults, "choices")
        .iter()
        .filter_map(Value::as_str)
        .collect();
    if let Some(groups) = definition["choices"].as_array_mut() {
        groups.retain(|group| !group["id"].as_str().is_some_and(|id| ids.contains(id)));
    }
    Some(ids.into_iter().map(str::to_owned).collect())
}
