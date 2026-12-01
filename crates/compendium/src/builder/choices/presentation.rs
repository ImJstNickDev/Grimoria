use super::{
    Benefit, CatalogEntry, ChoiceStep, Evaluation, Grant, Group, OptionRule, Value, is_equipment,
    label, values,
};
use crate::builder::{ChoiceBenefit, ChoiceSummary};

#[derive(Clone, Copy)]
pub(super) struct Presentation {
    pub step: ChoiceStep,
    pub equipment: bool,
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

fn grant_step(source: &CatalogEntry, grant: &Value) -> Option<ChoiceStep> {
    match grant["kind"].as_str()? {
        "proficiency" => Some(ChoiceStep::Proficiencies),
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

fn legacy_kit(id: &str) -> bool {
    // Older manual releases generated this ID even for branches described only by rules.
    id == "starting-equipment"
        || id
            .strip_prefix("starting-equipment-")
            .is_some_and(|number| number.parse::<u32>().is_ok())
}

impl<'a> Evaluation<'a> {
    pub(super) fn choice_presentation(
        &self,
        source: &CatalogEntry,
        group: &Group,
        parent: Option<&ChoiceParent>,
    ) -> Presentation {
        let inferred = self.infer_group_step(source, group);
        let equipment = group.equipment.unwrap_or_else(|| {
            group.step == Some(ChoiceStep::Equipment)
                || inferred == Some(ChoiceStep::Equipment)
                || legacy_kit(&group.id)
                || parent.is_some_and(|parent| parent.presentation.equipment)
        });
        let step = group.step.unwrap_or_else(|| {
            if equipment || inferred == Some(ChoiceStep::Equipment) {
                ChoiceStep::Options
            } else if let Some(step) = inferred {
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
        });
        Presentation { step, equipment }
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
                        if nested.equipment == Some(true) {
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
    ) -> Vec<ChoiceBenefit> {
        let implicit_entry = entry.filter(|row| !option.grants_target(&row.reference.entry_id));
        implicit_entry
            .map(|row| Self::entry_benefit(row, 1))
            .into_iter()
            .chain(
                option
                    .grants
                    .iter()
                    .filter_map(|grant| self.declared_benefit(source, grant, entry)),
            )
            .chain(
                entry
                    .filter(|row| row.kind == "option")
                    .into_iter()
                    .flat_map(|row| {
                        values(&row.data, "grants")
                            .iter()
                            .filter_map(|grant| self.declared_benefit(row, grant, None))
                    }),
            )
            .collect()
    }

    fn entry_benefit(row: &CatalogEntry, quantity: u64) -> ChoiceBenefit {
        ChoiceBenefit {
            benefit: Benefit::Entry {
                entry: row.reference.clone(),
                quantity,
            },
            name: Some(row.name.clone()),
        }
    }

    fn declared_benefit(
        &self,
        source: &CatalogEntry,
        definition: &Value,
        entry: Option<&CatalogEntry>,
    ) -> Option<ChoiceBenefit> {
        let target = |id: &str| self.catalog.target(&source.reference, id);
        if crate::domain_schema::references(definition)
            .iter()
            .any(|(_, id)| target(id).is_none())
        {
            return None;
        }
        let grant = serde_json::from_value::<Grant>(definition.clone()).ok()?;
        let (benefit, name) = match grant {
            Grant::Entry {
                entry: reference,
                quantity,
                ..
            } => {
                let row = entry
                    .filter(|row| row.reference.entry_id == reference.target)
                    .or_else(|| target(&reference.target))?;
                return Some(Self::entry_benefit(row, quantity.unwrap_or(1)));
            }
            Grant::Proficiency { entry } => {
                let row = target(&entry.target)?;
                (
                    Benefit::Proficiency {
                        entry: row.reference.clone(),
                    },
                    Some(row.name.clone()),
                )
            }
            Grant::Resource { entry, amount } => {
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
            Grant::Rule { description } => (Benefit::Rule { description }, None),
        };
        Some(ChoiceBenefit { benefit, name })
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
                group
                    .options
                    .iter()
                    .any(|option| self.option_is_visible(source, option))
                    .then(|| ChoiceSummary {
                        label: group.label.unwrap_or_else(|| label(&group.id)),
                        min: group.min,
                        max: group.max,
                    })
            })
            .collect()
    }
}
