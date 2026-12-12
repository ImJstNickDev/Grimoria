use std::collections::{BTreeMap, BTreeSet};

use grimoria_compendium::builder::{EntryRef, preparation_options_with_modifier, preparation_rank};
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use super::catalog;
use crate::platform::Result;

pub(in crate::platform) struct Class<'a> {
    pub reference: &'a EntryRef,
    pub level: u8,
    pub modifier: Option<i32>,
    pub spellbook: Option<&'a BTreeSet<EntryRef>>,
}

pub(in crate::platform) struct OptionSet {
    pub capacity: u64,
    pub selectable: BTreeMap<EntryRef, Spell>,
}

pub(in crate::platform) struct Spell {
    pub name: String,
    pub level: u8,
    pub release: Uuid,
}

pub(in crate::platform) async fn study_ranks(
    tx: &mut Transaction<'_, Postgres>,
    campaign: Uuid,
    account: Uuid,
    character: Uuid,
    classes: &BTreeMap<EntryRef, u8>,
) -> Result<BTreeMap<EntryRef, u8>> {
    if classes.is_empty() {
        return Ok(BTreeMap::new());
    }
    let class_references: Vec<_> = classes.keys().cloned().collect();
    let entries = catalog::spell_progressions(tx, campaign, account, character, &class_references)
        .await?
        .entries();
    Ok(classes
        .iter()
        .filter_map(|(class, level)| {
            Some((class.clone(), preparation_rank(&entries, class, *level)?))
        })
        .collect())
}

pub(in crate::platform) async fn options(
    tx: &mut Transaction<'_, Postgres>,
    campaign: Uuid,
    account: Uuid,
    character: Uuid,
    classes: &[Class<'_>],
) -> Result<BTreeMap<EntryRef, OptionSet>> {
    if classes.is_empty() {
        return Ok(BTreeMap::new());
    }
    let catalog = catalog::with_pins(tx, campaign, account, false, character).await?;
    let entries = catalog.entries();
    Ok(classes
        .iter()
        .filter_map(|class| {
            let options = preparation_options_with_modifier(
                &entries,
                class.reference,
                class.level,
                class.spellbook,
                class.modifier,
            )?;
            let selectable = options
                .candidates
                .into_iter()
                .filter_map(|(spell, level)| {
                    let entry = catalog.find(&spell.reference)?;
                    Some((
                        spell.reference.clone(),
                        Spell {
                            level,
                            name: entry.metadata.name.clone(),
                            release: entry.release_id,
                        },
                    ))
                })
                .collect();
            Some((
                class.reference.clone(),
                OptionSet {
                    capacity: options.capacity,
                    selectable,
                },
            ))
        })
        .collect())
}
