use std::collections::BTreeSet;

use crate::builder::SpellPurpose;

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

    pub(super) fn add_preparation_refills(&mut self) {
        let mut refills = Vec::new();
        for (reference, automatic) in &mut self.always_prepared {
            let Some(&class_level) = self.class_levels.get(reference) else {
                continue;
            };
            let class_key = reference.key();
            let track = format!("{}/{}", class_key, dynamic_choices::PREPARED_SELECTION);
            let Some(choices) = self.tracks.get_mut(&track) else {
                continue;
            };
            let scope = format!(
                "levels/{class_key}/{class_level}/preparation/{}",
                self.level
            );
            if self.replay && self.level <= self.baseline {
                // Replay a recovery already recorded by newer builds. An older
                // frozen sheet can reclaim the slot at its first new level.
                let id = format!(
                    "{class_key}/{scope}/{}",
                    dynamic_choices::PREPARATION_REFILL
                );
                if self.input.choices.get(&id).is_none_or(Vec::is_empty) {
                    continue;
                }
            }
            let mut released = BTreeSet::new();
            for (entry, grants) in automatic {
                if choices.remove(entry) {
                    if let Some(grant) = grants.first_mut() {
                        grant.releases_preparation = true;
                    }
                    released.insert(entry.clone());
                }
            }
            if !released.is_empty() {
                refills.push((reference.clone(), track, scope, class_level, released));
            }
        }

        for (class, track, scope, class_level, released) in refills {
            let Some(owner) = self.catalog.get(&class) else {
                continue;
            };
            // Keep the earlier choices in history. The automatic spell can no
            // longer serve as an ordinary preparation or as the target of a swap.
            self.selected = std::mem::take(&mut self.selected)
                .into_iter()
                .filter(|selection| {
                    !released.contains(&selection.entry.reference)
                        || self.selection_track(selection.origin) != Some(track.as_str())
                })
                .collect();
            let definition = dynamic_choices::restore_preparation(
                self.catalog,
                owner,
                class_level,
                released.len(),
                &track,
            );
            self.add_choice(owner, &scope, &definition);
        }
    }
}
