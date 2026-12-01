use std::collections::BTreeSet;

use crate::builder::{EntryRef, SpellPurpose};

use super::{CatalogEntry, Evaluation, Grant, Group, dynamic_choices};

impl<'a> Evaluation<'a> {
    pub(super) fn prepare_declared_spell_choice(
        &self,
        source: &'a CatalogEntry,
        group: &mut Group,
    ) {
        // A single spell granted by an option is the candidate itself. Preserve its
        // authored ID and original grant so earlier drafts and quantities remain valid.
        for option in &mut group.options {
            if option.entry.is_none()
                && option.resolved_entry.is_none()
                && option.choices.is_empty()
                && let [grant] = option.grants.as_slice()
                && let Ok(Grant::Entry {
                    entry,
                    prepared_for: None,
                    ..
                }) = serde_json::from_value::<Grant>(grant.clone())
                && self
                    .catalog
                    .target(&source.reference, &entry.target)
                    .is_some_and(|row| row.kind == "spell")
            {
                option.entry = Some(entry);
            }
        }

        if group.spell_purpose != Some(SpellPurpose::Book) {
            return;
        }
        let class = match source.kind.as_str() {
            "class" => Some(source),
            "subclass" => source
                .data
                .pointer("/parent/target")
                .and_then(serde_json::Value::as_str)
                .and_then(|id| self.catalog.target(&source.reference, id)),
            _ => None,
        };
        let Some(level) = class.and_then(|class| self.class_levels.get(&class.reference).copied())
        else {
            return;
        };
        let Some((track, candidates)) =
            dynamic_choices::declared_book_choices(self.catalog, source, level).or_else(|| {
                class.and_then(|owner| {
                    dynamic_choices::declared_book_choices(self.catalog, owner, level)
                })
            })
        else {
            return;
        };
        group.options.retain_mut(|option| {
            let eligible = self
                .option_target(source, option)
                .is_some_and(|spell| candidates.contains(&spell.reference));
            if eligible {
                option.exclude_track = Some(track.clone());
            }
            eligible
        });
        group.selection_track = Some(track);
    }

    pub(super) fn add_preparation_refills(
        &mut self,
        current_class: &EntryRef,
        new_preparations: usize,
    ) {
        let mut refills = Vec::new();
        for (reference, automatic) in &self.always_prepared {
            let Some(&class_level) = self.class_levels.get(reference) else {
                continue;
            };
            let class_key = reference.key();
            let track = format!("{}/{}", class_key, dynamic_choices::PREPARED_SELECTION);
            let Some(choices) = self.tracks.get(&track) else {
                continue;
            };
            let scope = format!(
                "levels/{class_key}/{class_level}/preparation/{}",
                self.level
            );
            let id = format!(
                "{class_key}/{scope}/{}",
                dynamic_choices::PREPARATION_REFILL
            );
            let recorded = if self.replay && self.level <= self.baseline {
                // Replay a recovery already recorded by newer builds. An older
                // frozen sheet can reclaim the slot at its first new level.
                let Some(options) = self
                    .input
                    .choices
                    .get(&id)
                    .filter(|options| !options.is_empty())
                else {
                    continue;
                };
                Some(options.len())
            } else {
                None
            };
            let released: BTreeSet<_> = automatic
                .keys()
                .filter(|entry| choices.contains(*entry))
                .cloned()
                .collect();
            if !released.is_empty() {
                refills.push((
                    reference.clone(),
                    track,
                    scope,
                    class_level,
                    id,
                    recorded,
                    released,
                ));
            }
        }

        for (class, track, scope, class_level, id, recorded, released) in refills {
            let Some(owner) = self.catalog.get(&class) else {
                continue;
            };
            let mut definition = dynamic_choices::restore_preparation(
                self.catalog,
                owner,
                class_level,
                released.len(),
                &track,
            );
            let capacity = recorded.unwrap_or_else(|| {
                // Keep enough candidates for the ordinary preparations gained
                // at this level. An unavailable recovery can be offered later.
                let reserved = if &class == current_class {
                    new_preparations
                } else {
                    0
                };
                let eligible =
                    serde_json::from_value::<Group>(definition.clone()).map_or(0, |group| {
                        group
                            .options
                            .iter()
                            .filter(|option| {
                                self.option_issues(owner, option, &id, false).is_empty()
                            })
                            .count()
                    });
                eligible.saturating_sub(reserved)
            });
            let released: BTreeSet<_> = released.into_iter().take(capacity).collect();
            if released.is_empty() {
                continue;
            }
            for entry in &released {
                if let Some(known) = self.tracks.get_mut(&track) {
                    known.remove(entry);
                }
                if let Some(grant) = self
                    .always_prepared
                    .get_mut(&class)
                    .and_then(|automatic| automatic.get_mut(entry))
                    .and_then(|grants| grants.first_mut())
                {
                    grant.releases_preparation = true;
                }
            }
            // Keep the earlier choices in history. The automatic spell can no
            // longer serve as an ordinary preparation or as the target of a swap.
            self.selected = std::mem::take(&mut self.selected)
                .into_iter()
                .filter(|selection| {
                    !released.contains(&selection.entry.reference)
                        || self.selection_track(selection.origin) != Some(track.as_str())
                })
                .collect();
            definition["min"] = released.len().into();
            definition["max"] = released.len().into();
            self.add_choice(owner, &scope, &definition);
        }
    }
}
