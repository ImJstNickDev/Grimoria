use super::super::mechanics::EquipmentFromChoice;
use super::{Benefit, CatalogEntry, Evaluation, Grant};

pub(super) struct PendingEquipment<'a> {
    pub source: &'a CatalogEntry,
    pub scope: String,
    pub definition: EquipmentFromChoice,
    pub gaming_set: bool,
}

pub(super) const MANUAL_SET: &str =
    "Set da gioco da definire con il Dungeon Master secondo la sua fonte.";

pub(super) fn legacy_set_note(description: &str) -> Option<&'static str> {
    description.contains("setGaming").then_some(MANUAL_SET)
}

impl<'a> Evaluation<'a> {
    pub(super) fn linked_equipment(
        &self,
        source: &'a CatalogEntry,
        scope: &str,
        definition: &EquipmentFromChoice,
        gaming_set: bool,
    ) -> Option<&'a CatalogEntry> {
        if definition.quantity == 0 {
            return None;
        }
        let source_key = source.reference.key();
        let scoped = scope
            .strip_prefix(&source_key)
            .and_then(|path| path.strip_prefix('/'))
            .unwrap_or(scope);
        let suffix = format!("/{}", definition.from_choice);
        let choice = self
            .choices
            .iter()
            .filter(|choice| choice.source.reference == source.reference && choice.rule.max == 1)
            .filter(|choice| choice.presentation.step == super::ChoiceStep::Proficiencies)
            .filter_map(|choice| {
                let owner = choice
                    .id
                    .strip_prefix(&source_key)?
                    .strip_prefix('/')?
                    .strip_suffix(&suffix)?;
                (scoped == owner
                    || scoped
                        .strip_prefix(owner)
                        .is_some_and(|tail| tail.starts_with('/')))
                .then_some((owner.len(), choice))
            })
            .max_by_key(|(length, _)| *length)?
            .1;
        let selected = self.retained.get(&choice.id)?.first()?;
        if self
            .suppressed
            .contains(&(choice.id.clone(), selected.clone()))
        {
            return None;
        }
        let selection = choice.rule.options.iter().find(|row| row.id == *selected)?;
        let target = self.option_target(source, selection);
        definition.options.iter().find_map(|option| {
            let proficiency = self
                .catalog
                .target(&source.reference, &option.proficiency.target)?;
            let direct = super::proficiencies::direct(&proficiency.kind);
            let implicit = direct
                && target.is_some_and(|row| row.reference == proficiency.reference)
                && !selection.grants_target(&proficiency.reference.entry_id);
            let declared = selection.grants.iter().any(|value| {
                match serde_json::from_value::<Grant>(value.clone()) {
                    Ok(Grant::Proficiency { entry }) => {
                        entry.target == proficiency.reference.entry_id
                    }
                    Ok(Grant::Entry {
                        entry,
                        prepared_for: None,
                        ..
                    }) if direct => {
                        entry.target == proficiency.reference.entry_id
                            && target
                                .filter(|row| row.reference.entry_id == entry.target)
                                .is_none_or(|row| row.reference == proficiency.reference)
                    }
                    _ => false,
                }
            });
            if !implicit && !declared {
                return None;
            }
            self.catalog
                .target(&source.reference, &option.entry.target)
                .filter(|row| {
                    row.kind == "equipment" && (!gaming_set || row.data["category"] == "gaming-set")
                })
        })
    }

    pub(super) fn resolve_linked_equipment(&mut self) -> bool {
        let mut changed = false;
        for pending in std::mem::take(&mut self.pending_equipment) {
            if let Some(item) = self.linked_equipment(
                pending.source,
                &pending.scope,
                &pending.definition,
                pending.gaming_set,
            ) {
                self.add_target(
                    pending.source,
                    item,
                    &pending.scope,
                    pending.definition.quantity,
                    false,
                    false,
                );
                changed = true;
            } else {
                self.pending_equipment.push(pending);
            }
        }
        changed
    }

    pub(super) fn starting_gear_note(
        &mut self,
        source: &'a CatalogEntry,
        scope: &str,
        description: String,
    ) {
        if !self.replay && self.level == 1 {
            let root = self.starting_source(source, scope);
            self.starting_notes.push((root, description.clone()));
        }
        self.add_grant(source, Benefit::Rule { description });
    }
}
