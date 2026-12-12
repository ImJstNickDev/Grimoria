use std::collections::{BTreeMap, BTreeSet};

use grimoria_compendium::builder::EntryRef;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

use super::{CastingClass, book_reference, book_spells, visible_book};
use crate::platform::{
    Problem, Result,
    builder::{
        rest_preparation,
        storage::{SheetReference, sheet_references},
    },
    game::{
        GameActor, Tx, enroll,
        inventory::{self, Coins, Item, Sheet},
        runtime::{
            equipment::attunement,
            resources::{acquired, read_reference, rows, same_reference},
        },
    },
};

type Identity = (String, String);

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Target {
    target: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Cost {
    amount: i64,
    currency: Target,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Rate {
    minutes_per_level: u32,
    cost_per_level: Cost,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Policy {
    version: u8,
    class: Target,
    copy: Rate,
    backup: Rate,
}

impl Policy {
    fn declared(item: &Item) -> Option<Self> {
        let study = item.definition.pointer("/mechanics/data/spellbookStudy")?;
        let rules: Self = serde_json::from_value(study.get("recording")?.clone()).ok()?;
        (study["version"] == 1
            && rules.version == 1
            && rows(&study["classes"]).any(|class| class["target"] == rules.class.target))
        .then_some(rules)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
enum Mode {
    Copy,
    Backup,
}

impl Mode {
    fn from_author(written_by: Option<Uuid>, student: Uuid) -> Self {
        if written_by == Some(student) {
            Self::Backup
        } else {
            Self::Copy
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct OptionView {
    source_item_id: Uuid,
    source_item_revision: i32,
    source_name: String,
    spell: EntryRef,
    name: String,
    spell_level: i32,
    mode: Mode,
    minutes: u32,
    cost: Coins,
    wallet_affordable: bool,
    #[serde(skip)]
    spell_release: Uuid,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct CopiedSpell {
    reference: EntryRef,
    name: String,
    spell_level: i32,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::platform::game) struct View {
    class: EntryRef,
    can_copy: bool,
    copied_spells: Vec<CopiedSpell>,
    options: Vec<OptionView>,
}

#[derive(Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub(in crate::platform::game) enum Payment {
    Wallet,
    AttestedMaterials { reason: String },
}

pub(in crate::platform::game) struct Request<'a> {
    pub item: &'a Item,
    pub source: &'a Item,
    pub class: &'a EntryRef,
    pub spell: &'a EntryRef,
    pub completed_minutes: u32,
    pub confirmed: bool,
    pub payment: &'a Payment,
}

pub(in crate::platform::game) struct Recording {
    pub item_revision: i32,
    pub wallet_cost: Option<Coins>,
    pub details: Value,
    pub quote: Value,
}

async fn accessible(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &GameActor,
    sheet: &Sheet,
    item: &Item,
    pins: &[SheetReference],
) -> Result<bool> {
    Ok(item.quantity == 1
        && item.runtime["attuned"] == true
        && crate::platform::game::transformation::equipment_available(&sheet.state, Some(item.id))?
        && !crate::platform::game::effects::suppression::item_suppressed(
            &sheet.state,
            item.id,
            &item.definition,
        )?
        && visible_book(tx, campaign, actor, item).await?
        && attunement::permits(tx, campaign, actor, &super::snapshot(sheet), pins, item).await?)
}

async fn declared_class(tx: &mut Tx<'_>, item: &Item, policy: &Policy) -> Result<Option<Identity>> {
    let Some((source, release)) = book_reference(item) else {
        return Ok(None);
    };
    Ok(sqlx::query_as(
        "SELECT class.pack_id,class.entry_id FROM grimoria.catalog_relations recording
         JOIN grimoria.catalog_entry_details class
           ON (class.release_id,class.entry_id)=(recording.target_release_id,recording.target_entry_id)
         WHERE (recording.release_id,recording.entry_id)=($1,$2)
           AND recording.kind='/spellbookStudy/recording/class/target'
           AND class.kind='class' AND class.entry_id=$3
           AND EXISTS (SELECT FROM grimoria.catalog_relations study
                       WHERE (study.release_id,study.entry_id)=(recording.release_id,recording.entry_id)
                         AND study.kind ~ '^/spellbookStudy/classes/[0-9]+/target$'
                         AND (study.target_release_id,study.target_entry_id)=(class.release_id,class.entry_id))",
    ).bind(release).bind(&source.entry_id).bind(&policy.class.target).fetch_optional(&mut **tx).await?)
}

#[derive(Default)]
struct CopyFeatures<'a> {
    savant_schools: BTreeSet<&'a str>,
    wizardly_quill: bool,
}

const SCHOOLS: [&str; 8] = [
    "abjuration",
    "conjuration",
    "divination",
    "enchantment",
    "evocation",
    "illusion",
    "necromancy",
    "transmutation",
];

fn copy_features<'a>(pins: &'a [SheetReference], report: &Value) -> CopyFeatures<'a> {
    let mut features = CopyFeatures::default();
    for pin in pins
        .iter()
        .filter(|pin| pin.kind == "feature" && acquired(pin, report).is_some())
    {
        let identity = pin.entry_id.as_str();
        if pin.pack_id == "official.tasha"
            && identity == "feature.tasha.subclassfeature-wizard-phb-scribes-tce-2-wizardly-quill"
        {
            features.wizardly_quill = true;
        }
        if pin.pack_id == "official.phb-2014"
            && let Some(savant) =
                identity.strip_prefix("feature.phb-2014.subclassfeature-wizard-phb-")
            && let Some((school, suffix)) = savant.split_once("-phb-2-")
            && SCHOOLS.contains(&school)
            && suffix.strip_suffix("-savant") == Some(school)
        {
            features.savant_schools.insert(school);
        }
    }
    features
}

fn price(rate: &Rate, level: i32, half: bool) -> Result<(u32, Coins)> {
    let level = u32::try_from(level)
        .ok()
        .filter(|level| (1..=9).contains(level))
        .ok_or_else(|| {
            Problem::conflict("La registrazione richiede una magia di cerchia positiva.")
        })?;
    let divisor = if half { 2 } else { 1 };
    let minutes = rate
        .minutes_per_level
        .checked_mul(level)
        .filter(|value| *value > 0 && value % divisor == 0)
        .ok_or_else(|| Problem::conflict("Il tempo di trascrizione non è rappresentabile."))?
        / divisor;
    let amount = rate
        .cost_per_level
        .amount
        .checked_mul(i64::from(level))
        .ok_or_else(|| Problem::conflict("Il costo di trascrizione è fuori intervallo."))?;
    Ok((
        minutes,
        inventory::catalog_price(&rate.cost_per_level.currency.target, amount, half)?,
    ))
}

async fn read_plans(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &GameActor,
    sheet: &Sheet,
    books: &[&Item],
    destination: Option<Uuid>,
    can_copy: bool,
) -> Result<BTreeMap<Uuid, View>> {
    if !books.iter().any(|book| Policy::declared(book).is_some()) {
        return Ok(BTreeMap::new());
    }
    // Both the destinations and the sources must be readable by the wizard,
    // even when the Dungeon Master confirms the operation.
    let owner = if actor.is_dm {
        Some(enroll(tx, campaign, sheet.account_id, false).await?)
    } else {
        None
    };
    let reader = owner.as_ref().unwrap_or(actor);
    let pins = sheet_references(tx, campaign, reader.account_id, reader.is_dm, sheet.id).await?;
    let mut accessible_books = Vec::new();
    for book in books {
        if accessible(tx, campaign, reader, sheet, book, &pins).await? {
            accessible_books.push(*book);
        }
    }
    let mut destinations = BTreeMap::new();
    for item in &accessible_books {
        if destination.is_none_or(|id| id == item.id)
            && let Some(policy) = Policy::declared(item)
            && let Some(identity) = declared_class(tx, item, &policy).await?
        {
            destinations.insert(item.id, (identity, policy));
        }
    }
    if destinations.is_empty() {
        return Ok(BTreeMap::new());
    }
    let mut classes = BTreeMap::<EntryRef, u8>::new();
    for class in rows(&sheet.build["classes"]).filter_map(read_reference) {
        if destinations
            .values()
            .any(|(identity, _)| identity.0 == class.pack_id && identity.1 == class.entry_id)
        {
            let level = classes.entry(class).or_default();
            *level = level.saturating_add(1);
        }
    }
    let ranks =
        rest_preparation::study_ranks(tx, campaign, sheet.account_id, sheet.id, &classes).await?;
    let features = copy_features(&pins, &sheet.report);
    let balance = sheet.wallet()?.value()?;
    let mut views = BTreeMap::new();
    for (class, rank) in ranks {
        let Some(pin) = pins
            .iter()
            .find(|pin| pin.kind == "class" && same_reference(pin, &class))
        else {
            continue;
        };
        let mut contents = BTreeMap::new();
        for item in &accessible_books {
            let spells = book_spells(
                tx,
                campaign,
                reader,
                item,
                CastingClass {
                    reference: &class,
                    rank: 9,
                    release: pin.release_id,
                },
                None,
            )
            .await?;
            let name = inventory::view_item(tx, campaign, reader, item).await?["name"]
                .as_str()
                .unwrap_or("Grimorio")
                .to_owned();
            contents.insert(item.id, (*item, name, spells));
        }
        for (destination, (identity, policy)) in &destinations {
            if identity.0 != class.pack_id || identity.1 != class.entry_id {
                continue;
            }
            let (_, _, written) = &contents[destination];
            let copied_spells = written
                .iter()
                .filter(|spell| spell.written_by.is_some())
                .map(|spell| CopiedSpell {
                    reference: spell.reference(),
                    name: spell.name.clone(),
                    spell_level: spell.level,
                })
                .collect();
            let mut options = Vec::new();
            for (item, source_name, spells) in contents
                .values()
                .filter(|(item, ..)| can_copy && item.id != *destination)
            {
                for spell in spells
                    .iter()
                    .filter(|spell| spell.native && spell.level <= i32::from(rank))
                {
                    if written.iter().any(|current| {
                        current.pack_id == spell.pack_id && current.entry_id == spell.entry_id
                    }) {
                        continue;
                    }
                    let mode = Mode::from_author(spell.written_by, sheet.id);
                    // This first increment models the PHB school discount. The order's
                    // quill requires an independently active quill and a separate rate.
                    if features.wizardly_quill && mode == Mode::Copy {
                        continue;
                    }
                    if class.pack_id == "official.phb-2014"
                        && !features.savant_schools.is_empty()
                        && spell.school.is_none()
                    {
                        continue;
                    }
                    let half = class.pack_id == "official.phb-2014"
                        && spell
                            .school
                            .as_deref()
                            .is_some_and(|school| features.savant_schools.contains(school));
                    let rate = if mode == Mode::Backup {
                        &policy.backup
                    } else {
                        &policy.copy
                    };
                    let Ok((minutes, cost)) = price(rate, spell.level, half) else {
                        continue;
                    };
                    options.push(OptionView {
                        source_item_id: item.id,
                        source_item_revision: item.revision,
                        source_name: source_name.clone(),
                        spell: spell.reference(),
                        name: spell.name.clone(),
                        spell_level: spell.level,
                        mode,
                        minutes,
                        cost,
                        wallet_affordable: balance >= cost.value()?,
                        spell_release: spell.release_id,
                    });
                }
            }
            if views
                .insert(
                    *destination,
                    View {
                        class: class.clone(),
                        can_copy,
                        copied_spells,
                        options,
                    },
                )
                .is_some()
            {
                return Err(Problem::conflict(
                    "Seleziona un riferimento univoco alla classe del grimorio.",
                ));
            }
        }
    }
    Ok(views)
}

pub(in crate::platform::game) async fn views(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &GameActor,
    sheet: &Sheet,
    items: &[Item],
    can_copy: bool,
) -> Result<BTreeMap<Uuid, View>> {
    read_plans(
        tx,
        campaign,
        actor,
        sheet,
        &items.iter().collect::<Vec<_>>(),
        None,
        can_copy,
    )
    .await
}

pub(in crate::platform::game) async fn copy(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &GameActor,
    sheet: &Sheet,
    request: Request<'_>,
) -> Result<Recording> {
    if !actor.is_dm
        && (actor.account_id != sheet.account_id || !matches!(request.payment, Payment::Wallet))
    {
        return Err(Problem::forbidden());
    }
    if !request.confirmed || request.completed_minutes == 0 || request.item.id == request.source.id
    {
        return Err(Problem::bad(
            "Conferma il tempo trascorso e seleziona due grimori distinti.",
        ));
    }
    let material_reason = match request.payment {
        Payment::Wallet => None,
        Payment::AttestedMaterials { reason }
            if (1..=500).contains(&reason.trim().chars().count()) =>
        {
            Some(reason.trim())
        }
        Payment::AttestedMaterials { .. } => {
            return Err(Problem::bad(
                "Indica i materiali consumati, da 1 a 500 caratteri.",
            ));
        }
    };
    let mut plans = read_plans(
        tx,
        campaign,
        actor,
        sheet,
        &[request.item, request.source],
        Some(request.item.id),
        true,
    )
    .await?;
    let plan = plans
        .remove(&request.item.id)
        .ok_or_else(Problem::missing)?;
    let option = plan
        .options
        .into_iter()
        .find(|choice| {
            plan.class == *request.class
                && choice.source_item_id == request.source.id
                && choice.spell == *request.spell
        })
        .ok_or_else(|| {
            Problem::conflict("La fonte, la magia o il costo applicabile non sono disponibili.")
        })?;
    if request.completed_minutes < option.minutes {
        return Err(Problem::conflict(
            "Il tempo di trascrizione completato è insufficiente.",
        ));
    }
    if material_reason.is_none() && !option.wallet_affordable {
        return Err(Problem::conflict("Monete insufficienti."));
    }
    let Some((destination, book_release)) = book_reference(request.item) else {
        return Err(Problem::missing());
    };
    let result = sqlx::query(
        "INSERT INTO grimoria.inventory_spellbook_entries
         (campaign_id,item_id,spell_release_id,spell_entry_id,spell_revision,written_by_character_id,source_item_id)
         SELECT $1,$2,$3,$4,$5,$6,$7
         WHERE NOT EXISTS (
           SELECT FROM grimoria.inventory_spellbook_entries written
           JOIN grimoria.catalog_entry_details known ON (known.release_id,known.entry_id)=(written.spell_release_id,written.spell_entry_id)
           WHERE (written.campaign_id,written.item_id)=($1,$2) AND (known.pack_id,known.entry_id)=($8,$4)
         ) AND NOT EXISTS (
           SELECT FROM grimoria.catalog_relations seeded
           JOIN grimoria.catalog_entry_details known ON (known.release_id,known.entry_id)=(seeded.target_release_id,seeded.target_entry_id)
           WHERE (seeded.release_id,seeded.entry_id)=($9,$10) AND (known.pack_id,known.entry_id)=($8,$4)
             AND seeded.kind ~ '^/spellbookStudy/spells/[0-9]+/target$'
         )",
    ).bind(campaign).bind(request.item.id).bind(option.spell_release).bind(&option.spell.entry_id)
        .bind(option.spell.revision).bind(sheet.id).bind(request.source.id).bind(&option.spell.pack_id)
        .bind(book_release).bind(destination.entry_id)
        .execute(&mut **tx).await?;
    if result.rows_affected() != 1 {
        return Err(Problem::conflict(
            "La magia è già registrata in questo esemplare.",
        ));
    }
    let item_revision = sqlx::query_scalar(
        "UPDATE grimoria.inventory_items SET revision=revision+1
         WHERE (campaign_id,id,revision)=($1,$2,$3) RETURNING revision",
    )
    .bind(campaign)
    .bind(request.item.id)
    .bind(request.item.revision)
    .fetch_optional(&mut **tx)
    .await?
    .ok_or_else(|| Problem::conflict("L’esemplare è cambiato."))?;
    let quote = json!({"sourceItemId":request.source.id,"spell":option.spell,"mode":option.mode,
                       "minutes":option.minutes,"completedMinutes":request.completed_minutes,
                       "cost":option.cost,"payment":if material_reason.is_some() { "attestedMaterials" } else { "wallet" }});
    let mut details = quote.clone();
    if let Some(reason) = material_reason {
        details["materialAttestation"] = json!(reason);
    }
    Ok(Recording {
        item_revision,
        wallet_cost: material_reason.is_none().then_some(option.cost),
        details,
        quote,
    })
}
