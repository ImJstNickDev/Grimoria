use super::{
    Benefit, CatalogEntry, ChoiceStep, Evaluation, Grant, Group, OptionRule, Value, gaming,
    is_equipment, label, values,
};
use crate::builder::{ChoiceBenefit, ChoiceSummary};

#[derive(Clone, Copy)]
pub(super) struct Presentation {
    pub step: ChoiceStep,
    pub equipment: bool,
    pub lineage: bool,
}

#[derive(Clone)]
pub(super) struct ChoiceParent {
    pub choice_id: String,
    pub option_id: String,
    pub presentation: Presentation,
}

fn entry_step(kind: &str) -> Option<ChoiceStep> {
    use ChoiceStep::*;
    match kind {
        "species" | "lineage" => Some(Species),
        "class" | "subclass" => Some(Class),
        "feat" | "feature" => Some(Features),
        "language" | "skill" | "proficiency" => Some(Proficiencies),
        "spell" => Some(Spells),
        kind if kind == "currency" || is_equipment(kind) => Some(Equipment),
        _ => None,
    }
}

fn target_step(id: &str) -> Option<ChoiceStep> {
    let (kind, _) = id.split_once('.')?;
    entry_step(kind)
}

fn is_lineage_option(option: &OptionRule) -> bool {
    let is_lineage = |id: &str| id.starts_with("lineage.");
    // The catalog validates the kind prefix, even when a target is hidden here.
    if let Some(target) = &option.entry {
        return is_lineage(&target.target);
    }
    if let Some(reference) = &option.resolved_entry {
        return is_lineage(&reference.entry_id);
    }
    option.grants.iter().any(|grant| {
        grant["kind"] == "entry" && grant["entry"]["target"].as_str().is_some_and(is_lineage)
    })
}

fn grant_step(source: &CatalogEntry, grant: &Value) -> Option<ChoiceStep> {
    match grant["kind"].as_str()? {
        "proficiency" | "expertise" | "proficiencyOrExpertise" => Some(ChoiceStep::Proficiencies),
        "weaponMastery" => Some(ChoiceStep::Options),
        "gamingSet" | "equipmentFromProficiency" => Some(ChoiceStep::Equipment),
        "entry" => target_step(grant["entry"]["target"].as_str()?),
        "modifier"
            if matches!(source.kind.as_str(), "species" | "lineage" | "background")
                && grant["modifier"]["stat"]
                    .as_str()
                    .is_some_and(|stat| stat.starts_with("ability.")) =>
        {
            Some(ChoiceStep::Abilities)
        }
        _ => None,
    }
}

fn common_step(mut steps: impl Iterator<Item = ChoiceStep>) -> Option<ChoiceStep> {
    let first = steps.next()?;
    steps.all(|step| step == first).then_some(first)
}

pub(super) fn legacy_kit(id: &str) -> bool {
    // Older manual releases generated this ID even for branches described only by rules.
    id == "starting-equipment"
        || id
            .strip_prefix("starting-equipment-")
            .is_some_and(|number| number.parse::<u32>().is_ok())
}

pub(super) fn is_legacy_kit_path(path: &str) -> bool {
    path.split('/').any(legacy_kit)
}

impl<'a> Evaluation<'a> {
    pub(super) fn choice_presentation(
        &self,
        source: &CatalogEntry,
        group: &Group,
        parent: Option<&ChoiceParent>,
        root: Option<&str>,
    ) -> Presentation {
        let inferred = self.infer_group_step(source, group);
        let equipment = group.equipment == Some(true)
            || group.step == Some(ChoiceStep::Equipment)
            || legacy_kit(&group.id)
            || parent.is_some_and(|parent| parent.presentation.equipment)
            || (group.step.is_none()
                && group.equipment != Some(false)
                && inferred == Some(ChoiceStep::Equipment));
        let lineage = !equipment
            && root == Some("species")
            && group.step.is_none_or(|step| step == ChoiceStep::Species)
            && !group.options.is_empty()
            && group.options.iter().all(is_lineage_option);
        let step = if equipment {
            ChoiceStep::Equipment
        } else if lineage {
            ChoiceStep::Species
        } else {
            group.step.unwrap_or_else(|| {
                if let Some(step) = inferred.filter(|step| *step != ChoiceStep::Equipment) {
                    step
                } else if matches!(
                    source.kind.as_str(),
                    "class" | "subclass" | "feature" | "feat"
                ) || parent
                    .is_some_and(|parent| parent.presentation.step == ChoiceStep::Features)
                {
                    ChoiceStep::Features
                } else {
                    ChoiceStep::Options
                }
            })
        };
        Presentation {
            step,
            equipment,
            lineage,
        }
    }

    fn infer_group_step(&self, source: &CatalogEntry, group: &Group) -> Option<ChoiceStep> {
        common_step(group.options.iter().filter_map(|option| {
            self.option_target(source, option)
                .filter(|row| !option.grants_target(&row.reference.entry_id))
                .and_then(|row| entry_step(&row.kind))
                .or_else(|| {
                    // Catalog IDs carry a typed kind even if the entry is unavailable to this player.
                    option
                        .entry
                        .as_ref()
                        .filter(|entry| !option.grants_target(&entry.target))
                        .and_then(|entry| target_step(&entry.target))
                })
                .or_else(|| {
                    common_step(
                        option
                            .grants
                            .iter()
                            .filter_map(|grant| grant_step(source, grant)),
                    )
                })
                .or_else(|| {
                    common_step(option.choices.iter().filter_map(|definition| {
                        let nested = serde_json::from_value::<Group>(definition.clone()).ok()?;
                        if nested.equipment == Some(true) || legacy_kit(&nested.id) {
                            Some(ChoiceStep::Equipment)
                        } else {
                            nested
                                .step
                                .or_else(|| self.infer_group_step(source, &nested))
                        }
                    }))
                })
        }))
    }

    pub(super) fn choice_benefits(
        &self,
        source: &CatalogEntry,
        option: &OptionRule,
        entry: Option<&CatalogEntry>,
        scope: &str,
    ) -> Vec<ChoiceBenefit> {
        if let Some(selection) = option.specialization {
            return entry
                .and_then(|row| self.specialization_benefit(selection, row))
                .into_iter()
                .collect();
        }
        let implicit_entry = entry.filter(|row| !option.grants_target(&row.reference.entry_id));
        implicit_entry
            .map(|row| self.entry_benefit(row, 1))
            .into_iter()
            .chain(
                option
                    .grants
                    .iter()
                    .enumerate()
                    .filter_map(|(index, grant)| {
                        self.declared_benefit(
                            source,
                            grant,
                            entry,
                            scope,
                            &option.id,
                            option.grant_path(source, index).as_deref(),
                        )
                    }),
            )
            .chain(
                entry
                    .filter(|row| row.kind == "option")
                    .into_iter()
                    .flat_map(|row| {
                        values(&row.data, "grants").iter().filter_map(|grant| {
                            self.declared_benefit(row, grant, None, scope, &option.id, None)
                        })
                    }),
            )
            .collect()
    }

    fn entry_benefit(&self, row: &CatalogEntry, quantity: u64) -> ChoiceBenefit {
        if super::proficiencies::direct(&row.kind) {
            return Self::proficiency_benefit(row);
        }
        ChoiceBenefit {
            benefit: Benefit::Entry {
                entry: row.reference.clone(),
                quantity,
            },
            name: Some(row.name.clone()),
            coin: crate::builder::shop::currency(self.catalog, row).map(|(coin, _)| coin),
            proficiency_category: None,
        }
    }

    fn proficiency_benefit(row: &CatalogEntry) -> ChoiceBenefit {
        let proficiency_category = if row.kind == "proficiency" {
            row.data["category"].as_str().map(str::to_owned)
        } else {
            None
        };
        ChoiceBenefit {
            benefit: Benefit::Proficiency {
                entry: row.reference.clone(),
            },
            name: Some(row.name.clone()),
            coin: None,
            proficiency_category,
        }
    }

    fn specialization_benefit(
        &self,
        selection: super::proficiencies::Selection,
        row: &CatalogEntry,
    ) -> Option<ChoiceBenefit> {
        let benefit = selection.benefit(self.catalog, row)?;
        let name = match &benefit {
            Benefit::WeaponMastery { mastery, .. } => self.catalog.get(mastery)?.name.clone(),
            _ => row.name.clone(),
        };
        Some(ChoiceBenefit {
            benefit,
            name: Some(name),
            coin: None,
            proficiency_category: None,
        })
    }

    fn declared_benefit(
        &self,
        source: &CatalogEntry,
        definition: &Value,
        entry: Option<&CatalogEntry>,
        scope: &str,
        option: &str,
        grant_path: Option<&str>,
    ) -> Option<ChoiceBenefit> {
        let target = |id: &str| match grant_path {
            Some(path) => self
                .catalog
                .grant_target(&source.reference, id, Some(path))
                .map(|(row, _)| row),
            None => self.catalog.target(&source.reference, id),
        };
        let grant = serde_json::from_value::<Grant>(definition.clone()).ok()?;
        if let Grant::GamingSet(set) | Grant::EquipmentFromProficiency(set) = &grant {
            let rule = || ChoiceBenefit {
                benefit: Benefit::Rule {
                    description: set.note.clone(),
                },
                name: None,
                coin: None,
                proficiency_category: None,
            };
            return Some(
                self.linked_equipment(source, scope, set, matches!(grant, Grant::GamingSet(_)))
                    .map_or_else(rule, |item| self.entry_benefit(item, set.quantity)),
            );
        }
        if !self.rule_targets_visible(source, definition, grant_path) {
            return None;
        }
        let (benefit, name) = match grant {
            Grant::Entry {
                entry: reference,
                quantity,
                ..
            } => {
                let row = entry
                    .filter(|row| row.reference.entry_id == reference.target)
                    .or_else(|| target(&reference.target))?;
                return Some(self.entry_benefit(row, quantity.unwrap_or(1)));
            }
            Grant::Proficiency { entry } => {
                return Some(Self::proficiency_benefit(target(&entry.target)?));
            }
            Grant::ProficiencyOrExpertise { entry } => {
                let row = self.conditional_skill(source, &entry)?;
                let kind = self
                    .proficiency_rules
                    .claimed_kind(row, scope, option)
                    .or_else(|| {
                        self.proficiency_rules
                            .conditional_kind(row, self.level, scope)
                            .ok()
                    })?;
                return match kind {
                    super::proficiencies::Kind::Proficiency => Some(Self::proficiency_benefit(row)),
                    super::proficiencies::Kind::Expertise => self.specialization_benefit(
                        super::proficiencies::Selection::SkillExpertise,
                        row,
                    ),
                    super::proficiencies::Kind::WeaponMastery => None,
                };
            }
            grant @ (Grant::Expertise { .. } | Grant::WeaponMastery { .. }) => {
                let selection = if matches!(grant, Grant::Expertise { .. }) {
                    super::proficiencies::Selection::SkillExpertise
                } else {
                    super::proficiencies::Selection::WeaponMastery
                };
                return self.specialization_benefit(selection, target(grant.target()?)?);
            }
            Grant::Resource {
                entry,
                amount,
                min_level,
                class,
            } => {
                let (min_level, class) =
                    self.resource_requirement(source, min_level, class.as_ref())?;
                if !self.resource_level_reached(min_level, class) {
                    return None;
                }
                let row = target(&entry.target).filter(|row| row.kind == "resource")?;
                (
                    Benefit::Resource {
                        entry: row.reference.clone(),
                        amount,
                    },
                    Some(row.name.clone()),
                )
            }
            Grant::Modifier { modifier } => (Benefit::Modifier { modifier }, None),
            Grant::Rule { description } => (
                Benefit::Rule {
                    description: gaming::legacy_set_note(&description)
                        .map_or(description, str::to_owned),
                },
                None,
            ),
            Grant::GamingSet(_) | Grant::EquipmentFromProficiency(_) => return None,
        };
        Some(ChoiceBenefit {
            benefit,
            name,
            coin: None,
            proficiency_category: None,
        })
    }

    pub(super) fn pending_components(
        &self,
        source: &CatalogEntry,
        nested: &[Value],
        entry: Option<&CatalogEntry>,
    ) -> Vec<ChoiceSummary> {
        nested
            .iter()
            .map(|definition| (source, definition))
            .chain(
                entry
                    .filter(|row| row.kind == "option")
                    .into_iter()
                    .flat_map(|row| {
                        values(&row.data, "choices")
                            .iter()
                            .map(move |definition| (row, definition))
                    }),
            )
            .filter_map(|(source, definition)| {
                let group = serde_json::from_value::<Group>(definition.clone()).ok()?;
                (group.selection.is_some()
                    || group
                        .options
                        .iter()
                        .any(|option| self.option_is_visible(source, option)))
                .then(|| ChoiceSummary {
                    label: group.label.unwrap_or_else(|| label(&group.id)),
                    min: group.min,
                    max: group.max,
                })
            })
            .collect()
    }
}
