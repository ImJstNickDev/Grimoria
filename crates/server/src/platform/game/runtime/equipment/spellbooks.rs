//! Study permissions follow the pinned book and the character's own class preparation.

use std::collections::{BTreeMap, BTreeSet};

use grimoria_compendium::builder::EntryRef;
use serde::Serialize;
use serde_json::{Value, json};
use uuid::Uuid;

use super::{attunement, charges};
pub(in crate::platform::game) mod recording;
use crate::platform::{
    Problem, Result,
    builder::{
        rest_preparation,
        storage::{SheetReference, pin_reference, sheet_references},
    },
    game::{
        GameActor, Tx,
        inventory::{self, Field, Item, Sheet},
        runtime::{
            LockedSheet,
            resources::{BalanceChange, read_reference, rows},
            rest_rules,
        },
    },
};

pub(super) fn declared(item: &Value) -> bool {
    item.pointer("/mechanics/data/spellbookStudy/version") == Some(&json!(1))
}

fn held(item: &Item) -> bool {
    item.runtime["equipped"] == true && item.runtime["attuned"] == true
}

async fn visible_book(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &GameActor,
    item: &Item,
) -> Result<bool> {
    Ok(declared(&item.definition)
        && inventory::definition_visible(tx, campaign, actor, item).await?
        && inventory::has_property_access(tx, campaign, actor, item, Field::Mechanics).await?
        && inventory::has_property_access(tx, campaign, actor, item, Field::Reference).await?)
}

pub(in super::super) async fn attuned_sources(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &GameActor,
    sheet: &LockedSheet,
    inventory: &[Item],
) -> Result<BTreeSet<Uuid>> {
    let bound = rest_rules::study_sources(sheet);
    let mut active = BTreeSet::new();
    for item in inventory {
        if bound.contains(&item.id)
            && crate::platform::game::transformation::equipment_available(
                &sheet.state,
                Some(item.id),
            )?
            && item.runtime["attuned"] == true
            && !crate::platform::game::effects::suppression::item_suppressed(
                &sheet.state,
                item.id,
                &item.definition,
            )?
            && visible_book(tx, campaign, actor, item).await?
        {
            active.insert(item.id);
        }
    }
    Ok(active)
}

#[derive(sqlx::FromRow)]
struct BookSpell {
    release_id: Uuid,
    pack_id: String,
    pack_version: String,
    entry_id: String,
    revision: i32,
    name: String,
    level: i32,
    school: Option<String>,
    written_by: Option<Uuid>,
    native: bool,
}

impl BookSpell {
    fn reference(&self) -> EntryRef {
        EntryRef {
            pack_id: self.pack_id.clone(),
            pack_version: self.pack_version.clone(),
            entry_id: self.entry_id.clone(),
            revision: self.revision,
        }
    }
}

fn book_reference(item: &Item) -> Option<(EntryRef, Uuid)> {
    read_reference(&item.definition["reference"]).zip(
        item.definition
            .pointer("/mechanics/releaseId")
            .and_then(Value::as_str)
            .and_then(|id| Uuid::parse_str(id).ok()),
    )
}

struct CastingClass<'a> {
    reference: &'a EntryRef,
    rank: u8,
    release: Uuid,
    exact_native_membership: bool,
}

async fn book_spells(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &GameActor,
    item: &Item,
    class: CastingClass<'_>,
    school: Option<&str>,
) -> Result<Vec<BookSpell>> {
    let Some((source, release)) = book_reference(item) else {
        return Ok(Vec::new());
    };
    Ok(sqlx::query_as(include_str!("spellbooks.sql"))
        .bind(release)
        .bind(source.entry_id)
        .bind(campaign)
        .bind(actor.account_id)
        .bind(actor.is_dm)
        .bind(&class.reference.pack_id)
        .bind(&class.reference.entry_id)
        .bind(i32::from(class.rank))
        .bind(school)
        .bind(class.release)
        .bind(item.id)
        .bind(class.exact_native_membership)
        .bind(class.reference.revision)
        .bind(source.pack_version)
        .bind(source.pack_id)
        .bind(source.revision)
        .fetch_all(&mut **tx)
        .await?)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct StudyPlan {
    class: EntryRef,
    class_name: String,
    removals: Vec<rest_rules::StudySpell>,
    candidates: Vec<StudyChoice>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct StudyChoice {
    reference: EntryRef,
    name: String,
    spell_level: i32,
    #[serde(skip)]
    release_id: Uuid,
    #[serde(skip)]
    requires_attuned_source: bool,
}

#[derive(Default)]
struct StudyReads {
    pins: Option<Vec<SheetReference>>,
    ranks: BTreeMap<EntryRef, Option<u8>>,
}

async fn options(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &GameActor,
    sheet: &LockedSheet,
    item: &Item,
    reads: &mut StudyReads,
) -> Result<Vec<StudyPlan>> {
    let rule = &item.definition["mechanics"]["data"]["spellbookStudy"];
    if !crate::platform::game::transformation::equipment_available(&sheet.state, Some(item.id))?
        || !held(item)
        || !declared(&item.definition)
        || crate::platform::game::effects::suppression::item_suppressed(
            &sheet.state,
            item.id,
            &item.definition,
        )?
        || rule["minutes"] != 1
        || rule["charges"] != 1
        || charges::blocked(item)
        || item.runtime["charges"]["current"]
            .as_u64()
            .unwrap_or_default()
            == 0
        || !visible_book(tx, campaign, actor, item).await?
        || !inventory::has_property_access(tx, campaign, actor, item, Field::Charges).await?
    {
        return Ok(Vec::new());
    }
    let Some((source, release)) = book_reference(item) else {
        return Ok(Vec::new());
    };
    let class_ids: Vec<(String, String)> = sqlx::query_as(
        "SELECT e.pack_id,e.entry_id FROM grimoria.catalog_relations r
         JOIN grimoria.catalog_entry_details e ON (e.release_id,e.entry_id)=(r.target_release_id,r.target_entry_id)
         WHERE (r.release_id,r.entry_id)=($1,$2) AND r.kind ~ '^/spellbookStudy/classes/[0-9]+/target$'
           AND e.kind='class'",
    ).bind(release).bind(&source.entry_id).fetch_all(&mut **tx).await?;
    if reads.pins.is_none() {
        reads.pins = Some(
            sheet_references(
                tx,
                campaign,
                actor.account_id,
                actor.is_dm,
                sheet.character_id,
            )
            .await?,
        );
    }
    let pins = reads.pins.as_deref().ok_or_else(Problem::internal)?;
    if !attunement::permits(tx, campaign, actor, sheet, pins, item).await? {
        return Ok(Vec::new());
    }
    let mut classes = BTreeMap::<EntryRef, u8>::new();
    for class in rows(&sheet.build["classes"]).filter_map(read_reference) {
        if class_ids
            .iter()
            .any(|(pack, id)| pack == &class.pack_id && id == &class.entry_id)
        {
            let level = classes.entry(class).or_default();
            *level = level.saturating_add(1);
        }
    }
    let uncached = classes
        .iter()
        .filter(|(class, _)| !reads.ranks.contains_key(*class))
        .map(|(class, &level)| (class.clone(), level))
        .collect::<BTreeMap<_, _>>();
    if !uncached.is_empty() {
        let ranks = rest_preparation::study_ranks(
            tx,
            campaign,
            sheet.account_id,
            sheet.character_id,
            &uncached,
        )
        .await?;
        reads.ranks.extend(uncached.into_keys().map(|class| {
            let rank = ranks.get(&class).copied();
            (class, rank)
        }));
    }
    let mut plans = Vec::new();
    for class in classes.into_keys() {
        let Some(rank) = reads.ranks.get(&class).copied().flatten() else {
            continue;
        };
        let Some(pin) = pins
            .iter()
            .find(|pin| pin.kind == "class" && super::super::same_reference(pin, &class))
        else {
            continue;
        };
        let Some((removals, retained)) = rest_rules::study_preparation(sheet, pins, &class) else {
            continue;
        };
        if removals.is_empty() || rank == 0 {
            continue;
        }
        let spells = book_spells(
            tx,
            campaign,
            actor,
            item,
            CastingClass {
                reference: &class,
                rank,
                release: pin.release_id,
                // Legacy findings already use the settled class identity compatibility.
                // Written additions are checked against the exact class release in SQL.
                exact_native_membership: false,
            },
            rule["school"].as_str(),
        )
        .await?;
        let candidates: Vec<_> = spells
            .into_iter()
            .filter(|spell| {
                (spell.written_by.is_none() || spell.native) && {
                    !retained.iter().any(|reference| {
                        reference.pack_id == spell.pack_id && reference.entry_id == spell.entry_id
                    })
                }
            })
            .map(|spell| StudyChoice {
                reference: spell.reference(),
                name: spell.name,
                spell_level: spell.level,
                release_id: spell.release_id,
                requires_attuned_source: spell.written_by.is_none()
                    && rule["extendsClassList"] == true
                    && !spell.native,
            })
            .collect();
        if !candidates.is_empty() {
            plans.push(StudyPlan {
                class,
                class_name: pin.name.clone(),
                removals,
                candidates,
            });
        }
    }
    Ok(plans)
}

fn snapshot(sheet: &Sheet) -> LockedSheet {
    LockedSheet {
        character_id: sheet.id,
        account_id: sheet.account_id,
        active: sheet.active,
        mode: sheet.mode.clone(),
        revision: sheet.revision,
        build: sheet.build.clone(),
        state: sheet.state.clone(),
        report: sheet.report.clone(),
    }
}

/// Share only character-side reads across the items in one inventory projection.
/// The actor, campaign and immutable sheet bind this value to that projection.
pub(super) struct StudyView<'a> {
    campaign: Uuid,
    actor: &'a GameActor,
    sheet: &'a Sheet,
    snapshot: Option<LockedSheet>,
    reads: StudyReads,
}

impl<'a> StudyView<'a> {
    pub(super) fn new(campaign: Uuid, actor: &'a GameActor, sheet: &'a Sheet) -> Self {
        Self {
            campaign,
            actor,
            sheet,
            snapshot: None,
            reads: StudyReads::default(),
        }
    }

    pub(super) async fn plans(&mut self, tx: &mut Tx<'_>, item: &Item) -> Result<Vec<StudyPlan>> {
        if !declared(&item.definition) || !held(item) {
            return Ok(Vec::new());
        }
        let sheet = self.snapshot.get_or_insert_with(|| snapshot(self.sheet));
        options(tx, self.campaign, self.actor, sheet, item, &mut self.reads).await
    }
}

pub(super) struct StudySelection<'a> {
    pub class: &'a EntryRef,
    pub removed: &'a EntryRef,
    pub prepared: &'a EntryRef,
    pub confirmed: bool,
}

pub(super) async fn study(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &GameActor,
    sheet: &mut Sheet,
    item: &Item,
    selection: StudySelection<'_>,
) -> Result<(Value, Value)> {
    if !selection.confirmed {
        return Err(Problem::bad(
            "Conferma di avere impugnato e studiato il grimorio per un minuto.",
        ));
    }
    let mut snap = snapshot(sheet);
    let plans = options(tx, campaign, actor, &snap, item, &mut StudyReads::default()).await?;
    let plan = plans
        .iter()
        .find(|plan| plan.class == *selection.class)
        .ok_or_else(|| {
            Problem::conflict(
                "Lo studio richiede il grimorio impugnato, la sintonia e una carica disponibile.",
            )
        })?;
    let added = plan
        .candidates
        .iter()
        .find(|spell| spell.reference == *selection.prepared)
        .filter(|_| {
            plan.removals
                .iter()
                .any(|spell| spell.reference == *selection.removed)
        })
        .ok_or_else(|| {
            Problem::conflict(
                "Controlla la magia preparata e quelle ammissibili nel grimorio scelto.",
            )
        })?;
    pin_reference(
        tx,
        campaign,
        sheet.account_id,
        sheet.id,
        added.release_id,
        &added.reference,
    )
    .await?;
    rest_rules::replace_from_spellbook(
        &mut snap,
        selection.class,
        selection.removed,
        selection.prepared,
        added.requires_attuned_source.then_some(item.id),
    )?;
    let pool = charges::authorized_pool(item, "", false).ok_or_else(Problem::missing)?;
    let (before, after) =
        charges::change_balance(tx, campaign, item, pool, BalanceChange::Spend(1)).await?;
    sheet.state = snap.state;
    Ok((
        json!({"itemId":item.id,"class":selection.class,"removed":selection.removed,"charges":before}),
        json!({"itemId":item.id,"class":selection.class,"prepared":selection.prepared,"charges":after,"studyMinutes":1}),
    ))
}
