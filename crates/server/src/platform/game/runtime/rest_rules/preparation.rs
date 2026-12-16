use super::*;
use crate::platform::{
    builder::{rest_preparation, storage::pin_reference},
    game::Tx,
};

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(in super::super) struct PreparationPlan {
    pub class: EntryRef,
    name: String,
    capacity: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    limit: Option<u8>,
    prepared: Vec<Spell>,
    candidates: Vec<Spell>,
    always_prepared: Vec<Spell>,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(in super::super) struct Spell {
    pub(in super::super) reference: EntryRef,
    name: String,
    spell_level: u8,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(in super::super) struct PreparedSpells {
    pub(in super::super) class: EntryRef,
    pub(in super::super) prepared: Vec<EntryRef>,
}

#[derive(Deserialize, Serialize)]
struct SavedPreparation {
    class: EntryRef,
    prepared: Vec<EntryRef>,
    baseline: BTreeSet<EntryRef>,
    #[serde(default, rename = "itemSources", skip_serializing_if = "Vec::is_empty")]
    item_sources: Vec<StudySource>,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct StudySource {
    spell: EntryRef,
    item_id: Uuid,
}

pub(in super::super) fn tracked_spells(
    report: &Value,
    class: &EntryRef,
    key: &str,
) -> Option<BTreeSet<EntryRef>> {
    let track = format!("{}/{}", class.key(), key);
    if let Some(selected) = report["spellSelectionTracks"].get(&track) {
        return serde_json::from_value(selected.clone()).ok();
    }

    let mut spells = BTreeSet::new();
    for choice in rows(&report["choices"]).filter(|choice| choice["selectionTrack"] == track) {
        let id = choice["id"].as_str()?;
        for selected in rows(&report["retainedChoices"][id]) {
            let option = rows(&choice["options"]).find(|option| option["id"] == *selected)?;
            spells.insert(read_reference(&option["entry"])?);
        }
    }
    if key == "spells-prepared" {
        for replacement in rows(&report["appliedReplacements"]).filter(|replacement| {
            read_reference(&replacement["source"]).as_ref() == Some(class)
                && replacement["id"]
                    .as_str()
                    .is_some_and(|id| id.ends_with("/replacement-spells-prepared"))
        }) {
            spells.remove(&read_reference(&replacement["removed"])?);
            spells.insert(read_reference(&replacement["acquired"])?);
        }
    }
    (!spells.is_empty()).then_some(spells)
}

fn stored(sheet: &LockedSheet) -> Vec<SavedPreparation> {
    rows(&sheet.state["restPreparedSpells"])
        .filter_map(|row| serde_json::from_value(row.clone()).ok())
        .collect()
}

fn updated_selection(
    saved: &SavedPreparation,
    baseline: &BTreeSet<EntryRef>,
) -> BTreeSet<EntryRef> {
    saved
        .prepared
        .iter()
        .filter(|spell| !saved.baseline.contains(*spell) || baseline.contains(*spell))
        .cloned()
        .chain(baseline.difference(&saved.baseline).cloned())
        .collect()
}

fn is_automatic(report: &Value, class: &EntryRef) -> BTreeSet<EntryRef> {
    rows(&report["alwaysPreparedSpells"])
        .filter(|spell| read_reference(&spell["class"]).as_ref() == Some(class))
        .filter_map(|spell| read_reference(&spell["entry"]))
        .collect()
}

fn spell_from_pin(references: &[SheetReference], reference: &EntryRef) -> Option<Spell> {
    let pin = references
        .iter()
        .find(|pin| same_reference(pin, reference) && pin.kind == "spell")?;
    let spell_level = u8::try_from(pin.spell_level?)
        .ok()
        .filter(|level| (1..=9).contains(level))?;
    Some(Spell {
        reference: reference.clone(),
        name: pin.name.clone(),
        spell_level,
    })
}

pub(in super::super) fn prepared_spells(
    sheet: &LockedSheet,
    references: &[SheetReference],
    attuned_books: &BTreeSet<Uuid>,
) -> Vec<PreparedSpells> {
    stored(sheet)
        .into_iter()
        .filter_map(|saved| {
            let class = &saved.class;
            if !references.iter().any(|pin| same_reference(pin, class)) {
                return None;
            }
            let baseline = tracked_spells(&sheet.report, class, "spells-prepared")?;
            let always = is_automatic(&sheet.report, class);
            let prepared = updated_selection(&saved, &baseline)
                .into_iter()
                .filter(|spell| {
                    !always.contains(spell)
                        && spell_from_pin(references, spell).is_some()
                        && saved
                            .item_sources
                            .iter()
                            .find(|source| source.spell == *spell)
                            .is_none_or(|source| attuned_books.contains(&source.item_id))
                })
                .collect();
            Some(PreparedSpells {
                class: class.clone(),
                prepared,
            })
        })
        .collect()
}

pub(in super::super) fn study_sources(sheet: &LockedSheet) -> BTreeSet<Uuid> {
    stored(sheet)
        .into_iter()
        .flat_map(|saved| saved.item_sources.into_iter().map(|source| source.item_id))
        .collect()
}

pub(in super::super) fn study_preparation(
    sheet: &LockedSheet,
    references: &[SheetReference],
    class: &EntryRef,
) -> Option<(Vec<Spell>, BTreeSet<EntryRef>)> {
    let baseline = tracked_spells(&sheet.report, class, "spells-prepared")?;
    let mut current = stored(sheet)
        .iter()
        .find(|saved| saved.class == *class)
        .map_or_else(
            || baseline.clone(),
            |saved| updated_selection(saved, &baseline),
        );
    let always = is_automatic(&sheet.report, class);
    let ordinary = current
        .difference(&always)
        .filter_map(|spell| spell_from_pin(references, spell))
        .collect();
    current.extend(always);
    Some((ordinary, current))
}

pub(in super::super) fn replace_from_spellbook(
    sheet: &mut LockedSheet,
    class: &EntryRef,
    removed: &EntryRef,
    prepared: &EntryRef,
    source: Option<Uuid>,
) -> Result<()> {
    let baseline =
        tracked_spells(&sheet.report, class, "spells-prepared").ok_or_else(Problem::missing)?;
    let mut stored = stored(sheet);
    let index = stored.iter().position(|saved| saved.class == *class);
    let previous = index.map(|i| stored.remove(i));
    let mut current = previous.as_ref().map_or_else(
        || baseline.clone(),
        |saved| updated_selection(saved, &baseline),
    );
    let always = is_automatic(&sheet.report, class);
    if always.contains(removed)
        || always.contains(prepared)
        || !current.remove(removed)
        || !current.insert(prepared.clone())
    {
        return Err(Problem::conflict(
            "Le selezioni di preparazione sono cambiate.",
        ));
    }
    let mut item_sources = previous.map(|saved| saved.item_sources).unwrap_or_default();
    item_sources.retain(|source| current.contains(&source.spell));
    if let Some(item_id) = source {
        item_sources.push(StudySource {
            spell: prepared.clone(),
            item_id,
        });
    }
    stored.push(SavedPreparation {
        class: class.clone(),
        prepared: current.into_iter().collect(),
        baseline,
        item_sources,
    });
    sheet.state["restPreparedSpells"] = json!(stored);
    Ok(())
}

async fn plans(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    kind: RestKind,
    sheet: &LockedSheet,
    references: &[SheetReference],
) -> Result<(
    Vec<PreparationPlan>,
    BTreeMap<EntryRef, rest_preparation::OptionSet>,
)> {
    if sheet.mode != "guided" {
        return Ok((Vec::new(), BTreeMap::new()));
    }
    let sources = traits::preparation_sources(kind, sheet, references);
    let classes: BTreeMap<_, u8> = rows(&sheet.build["classes"])
        .filter_map(read_reference)
        .fold(BTreeMap::new(), |mut classes, class| {
            *classes.entry(class).or_default() += 1;
            classes
        });
    let inputs: Vec<_> = sources
        .into_iter()
        .filter_map(|source| {
            let (class, &level) = if kind == RestKind::Short {
                classes
                    .iter()
                    .find(|(class, _)| class.entry_id == "class.phb-2024.wizard")?
            } else {
                classes.get_key_value(&source.reference)?
            };
            let class_pin = references.iter().find(|pin| same_reference(pin, class))?;
            let baseline = tracked_spells(&sheet.report, class, "spells-prepared")?;
            let book = tracked_spells(&sheet.report, class, "spellbook");
            Some((
                class,
                level,
                class_pin.name.clone(),
                source.limit,
                baseline,
                book,
            ))
        })
        .collect();
    let formula_classes: BTreeSet<_> = rows(&sheet.report["formulaPreparationSources"])
        .filter_map(read_reference)
        .collect();
    let runtime = if inputs
        .iter()
        .any(|(class, ..)| formula_classes.contains(*class))
    {
        let owner = crate::platform::game::enroll(tx, campaign, sheet.account_id, false).await?;
        crate::platform::builder::storage::combat_runtime(
            tx,
            campaign,
            &owner,
            sheet.character_id,
            false,
        )
        .await?
    } else {
        None
    };
    let requests: Vec<_> = inputs
        .iter()
        .map(|(class, level, _, _, _, book)| rest_preparation::Class {
            reference: class,
            level: *level,
            modifier: references
                .iter()
                .find(|pin| same_reference(pin, class))
                .and_then(|pin| pin.casting_ability.as_deref())
                .and_then(|ability| {
                    runtime
                        .as_ref()?
                        .statistics
                        .values
                        .get(&format!("ability.{ability}.modifier"))
                        .map(|v| v.value)
                })
                .filter(|value| value.is_finite() && value.fract() == 0. && value.abs() <= 100.)
                .map(|value| value as i32),
            spellbook: book.as_ref(),
        })
        .collect();
    let options = rest_preparation::options(
        tx,
        campaign,
        sheet.account_id,
        sheet.character_id,
        &requests,
    )
    .await?;
    let saved = stored(sheet);
    let plans = inputs
        .into_iter()
        .filter_map(|(class, _, name, limit, baseline, _)| {
            let options = options.get(class)?;
            let always = is_automatic(&sheet.report, class);
            let current = saved.iter().find(|prep| prep.class == *class).map_or_else(
                || baseline.clone(),
                |prep| updated_selection(prep, &baseline),
            );
            let ordinary: Vec<_> = current.difference(&always).collect();
            if ordinary.len() as u64 != options.capacity && !formula_classes.contains(class) {
                return None;
            }
            let sort = |mut spells: Vec<Spell>| {
                spells.sort_by(|a, b| {
                    (a.spell_level, &a.name, &a.reference).cmp(&(
                        b.spell_level,
                        &b.name,
                        &b.reference,
                    ))
                });
                spells
            };
            let prepared = sort(
                ordinary
                    .iter()
                    .map(|reference| spell_from_pin(references, reference))
                    .collect::<Option<_>>()?,
            );
            let candidates = sort(
                options
                    .selectable
                    .iter()
                    .filter(|(reference, _)| {
                        !always.contains(*reference) && !current.contains(*reference)
                    })
                    .map(|(reference, spell)| Spell {
                        reference: reference.clone(),
                        name: spell.name.clone(),
                        spell_level: spell.level,
                    })
                    .collect(),
            );
            let always_prepared = sort(
                always
                    .iter()
                    .filter_map(|reference| spell_from_pin(references, reference))
                    .collect(),
            );
            Some(PreparationPlan {
                class: class.clone(),
                name,
                capacity: options.capacity,
                limit,
                prepared,
                candidates,
                always_prepared,
            })
        })
        .collect();
    Ok((plans, options))
}

impl PreparationPlan {
    fn can_change(&self) -> bool {
        !self.candidates.is_empty() || self.prepared.len() as u64 > self.capacity
    }
}

pub(in super::super) async fn prepare_choices(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    kind: RestKind,
    sheet: &LockedSheet,
    references: &[SheetReference],
    outcome: &mut Outcome,
) -> Result<()> {
    if !outcome
        .pending
        .iter()
        .any(|choice| matches!(choice, Choice::AcknowledgePreparation { .. }))
    {
        return Ok(());
    }
    let (mut classes, _) = plans(tx, campaign, kind, sheet, references).await?;
    if !classes.is_empty() {
        for choice in &mut outcome.pending {
            if let Choice::AcknowledgePreparation { sources } = choice {
                if kind == RestKind::Short {
                    sources.clear();
                }
                sources
                    .retain(|source| !classes.iter().any(|class| class.class == source.reference));
            }
        }
        outcome.pending.retain(|choice| !matches!(choice, Choice::AcknowledgePreparation {sources} if sources.is_empty()));
        classes.retain(PreparationPlan::can_change);
        if !classes.is_empty() {
            outcome.pending.push(Choice::PrepareSpells { classes });
        }
    }
    Ok(())
}

fn intersect_plans(
    current: Vec<PreparationPlan>,
    offered: &[PreparationPlan],
) -> Vec<PreparationPlan> {
    current
        .into_iter()
        .filter_map(|mut class| {
            let previous = offered
                .iter()
                .find(|offered| offered.class == class.class)?;
            class.candidates.retain(|spell| {
                previous
                    .candidates
                    .iter()
                    .any(|old| old.reference == spell.reference)
            });
            class.can_change().then_some(class)
        })
        .collect()
}

pub(in super::super) async fn refresh_preparation_choice(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    kind: RestKind,
    sheet: &LockedSheet,
    references: &[SheetReference],
    choice: &mut Choice,
) -> Result<bool> {
    let Choice::PrepareSpells { classes } = choice else {
        return Ok(true);
    };
    let (current, _) = plans(tx, campaign, kind, sheet, references).await?;
    *classes = intersect_plans(current, classes);
    Ok(!classes.is_empty())
}

pub(in super::super) async fn validate_preparation(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    kind: RestKind,
    sheet: &LockedSheet,
    references: &[SheetReference],
    choice: &mut Choice,
    resolution: &Resolution,
) -> Result<()> {
    let (Choice::PrepareSpells { classes }, Resolution::PrepareSpells { changes }) =
        (choice, resolution)
    else {
        return Ok(());
    };
    let (current, options) = plans(tx, campaign, kind, sheet, references).await?;
    *classes = intersect_plans(current, classes);
    for (class, added) in additions(classes, changes)? {
        let options = options.get(class).ok_or_else(Problem::missing)?;
        for reference in added {
            let selected = options
                .selectable
                .get(reference)
                .ok_or_else(Problem::missing)?;
            pin_reference(
                tx,
                campaign,
                sheet.account_id,
                sheet.character_id,
                selected.release,
                reference,
            )
            .await?;
        }
    }
    Ok(())
}

fn additions<'a>(
    classes: &'a [PreparationPlan],
    changes: &'a [PreparedSpells],
) -> Result<Vec<(&'a EntryRef, Vec<&'a EntryRef>)>> {
    let mut seen = BTreeSet::new();
    let invalid = || {
        Problem::bad(
            "Controlla la capienza, gli scambi e gli incantesimi disponibili per la classe.",
        )
    };
    if changes.is_empty() {
        return Err(invalid());
    }
    changes
        .iter()
        .map(|change| {
            let plan = classes
                .iter()
                .find(|class| class.class == change.class)
                .ok_or_else(invalid)?;
            let selected: BTreeSet<_> = change.prepared.iter().collect();
            let old: BTreeSet<_> = plan.prepared.iter().map(|spell| &spell.reference).collect();
            let added: Vec<_> = selected.difference(&old).copied().collect();
            if !seen.insert(&change.class)
                || selected.len() != change.prepared.len()
                || selected.len() as u64 != plan.capacity
                || selected == old
                || plan
                    .limit
                    .is_some_and(|limit| added.len() > usize::from(limit))
                || added.iter().any(|reference| {
                    !plan
                        .candidates
                        .iter()
                        .any(|spell| &spell.reference == *reference)
                })
            {
                return Err(invalid());
            }
            Ok((&change.class, added))
        })
        .collect()
}

pub(super) fn apply(
    sheet: &mut LockedSheet,
    classes: &[PreparationPlan],
    changes: Vec<PreparedSpells>,
) -> Result<()> {
    additions(classes, &changes)?;
    let mut stored = stored(sheet);
    for selection in changes {
        let baseline = tracked_spells(&sheet.report, &selection.class, "spells-prepared")
            .ok_or_else(Problem::missing)?;
        let item_sources = stored
            .iter()
            .position(|old| old.class == selection.class)
            .map(|index| {
                stored
                    .remove(index)
                    .item_sources
                    .into_iter()
                    .filter(|source| selection.prepared.contains(&source.spell))
                    .collect()
            })
            .unwrap_or_default();
        stored.push(SavedPreparation {
            class: selection.class,
            prepared: selection.prepared,
            baseline,
            item_sources,
        });
    }
    sheet.state["restPreparedSpells"] = json!(stored);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lower_formula_capacity_allows_removal_even_without_a_new_candidate() {
        let reference = |entry: &str| EntryRef {
            entry_id: entry.to_owned(),
            pack_id: "homebrew.atelier".into(),
            pack_version: "1.0.0".into(),
            revision: 1,
        };
        let class = reference("class.atelier.scholar");
        let a = reference("spell.atelier.reflection");
        let b = reference("spell.atelier.echo");
        let plan = PreparationPlan {
            class: class.clone(),
            name: "Studioso".into(),
            capacity: 1,
            limit: None,
            prepared: [&a, &b]
                .into_iter()
                .map(|r| Spell {
                    reference: r.clone(),
                    name: r.entry_id.clone(),
                    spell_level: 1,
                })
                .collect(),
            candidates: vec![],
            always_prepared: vec![],
        };
        assert!(plan.can_change());
        let changes = [PreparedSpells {
            class,
            prepared: vec![a],
        }];
        let plans = [plan];
        assert!(additions(&plans, &changes).unwrap()[0].1.is_empty());
    }
}
