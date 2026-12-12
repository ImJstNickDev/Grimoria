use std::{collections::BTreeMap, num::NonZeroU8};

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

struct Authority {
    class: EntryRef,
    release: Uuid,
}

#[derive(sqlx::FromRow)]
struct RuleBinding {
    path: String,
    release_id: Uuid,
    pack_id: String,
    pack_version: String,
    entry_id: String,
    revision: i32,
    kind: String,
    data: Value,
    wallet_currency: bool,
}

impl RuleBinding {
    fn reference(&self) -> EntryRef {
        EntryRef {
            pack_id: self.pack_id.clone(),
            pack_version: self.pack_version.clone(),
            entry_id: self.entry_id.clone(),
            revision: self.revision,
        }
    }
}

async fn declared_authority(
    tx: &mut Tx<'_>,
    item: &Item,
    policy: &Policy,
) -> Result<Option<Authority>> {
    let Some((source, release)) = book_reference(item) else {
        return Ok(None);
    };
    let bindings: Vec<RuleBinding> = sqlx::query_as(
        "SELECT recording.kind AS path,e.release_id,e.pack_id,e.version AS pack_version,e.entry_id,e.revision,e.kind,
                e.entry->'data' AS data,
                (e.entry #> '{data,exchange}' IS NULL OR EXISTS(
                    SELECT FROM grimoria.catalog_relations peg
                    JOIN grimoria.catalog_entry_details gold
                      ON (gold.release_id,gold.entry_id)=(peg.target_release_id,peg.target_entry_id)
                    WHERE (peg.release_id,peg.entry_id)=(e.release_id,e.entry_id)
                      AND peg.kind='/exchange/currency/target'
                      AND gold.release_id=e.release_id AND gold.kind='currency'
                      AND gold.entry_id=e.entry #>> '{data,exchange,currency,target}'
                      AND gold.entry #>> '{data,symbol}'='GP' AND gold.entry #> '{data,exchange}' IS NULL
                )) AS wallet_currency
         FROM grimoria.catalog_relations recording
         JOIN grimoria.catalog_entry_details book USING (release_id,entry_id)
         JOIN grimoria.catalog_entry_details e
           ON (e.release_id,e.entry_id)=(recording.target_release_id,recording.target_entry_id)
         WHERE (recording.release_id,recording.entry_id)=($1,$2)
           AND (book.revision,book.version,book.pack_id)=($3,$4,$5)
           AND book.entry #> '{data,spellbookStudy,recording}'=$6
           AND (recording.kind LIKE '/spellbookStudy/recording/%'
                OR recording.kind ~ '^/spellbookStudy/classes/[0-9]+/target$')",
    ).bind(release).bind(&source.entry_id).bind(source.revision).bind(&source.pack_version).bind(&source.pack_id)
        .bind(item.definition.pointer("/mechanics/data/spellbookStudy/recording"))
        .fetch_all(&mut **tx).await?;
    let Some(class) = bindings.iter().find(|row| {
        row.path == "/spellbookStudy/recording/class/target"
            && row.kind == "class"
            && row.entry_id == policy.class.target
    }) else {
        return Ok(None);
    };
    let class_ref = class.reference();
    let study_class = bindings.iter().any(|row| {
        row.path.starts_with("/spellbookStudy/classes/")
            && row.kind == "class"
            && row.release_id == class.release_id
            && row.reference() == class_ref
    });
    let rates_bound = [
        (
            "/spellbookStudy/recording/copy/costPerLevel/currency/target",
            &policy.copy,
        ),
        (
            "/spellbookStudy/recording/backup/costPerLevel/currency/target",
            &policy.backup,
        ),
    ]
    .into_iter()
    .all(|(path, rate)| {
        bindings.iter().any(|currency| {
            currency.path == path
                && currency.kind == "currency"
                && currency.wallet_currency
                && currency.entry_id == rate.cost_per_level.currency.target
                && currency
                    .entry_id
                    .strip_prefix("currency.")
                    .and_then(|id| id.split('.').next())
                    == currency.pack_id.strip_prefix("official.")
                && inventory::catalog_currency_matches(&currency.entry_id, &currency.data)
        })
    });
    Ok((study_class && rates_bound).then_some(Authority {
        class: class_ref,
        release: class.release_id,
    }))
}

#[derive(sqlx::FromRow)]
struct ModifierBinding {
    release_id: Uuid,
    pack_id: String,
    pack_version: String,
    entry_id: String,
    revision: i32,
    modifier: Value,
}

async fn modifier_bindings(
    tx: &mut Tx<'_>,
    active: &[&SheetReference],
) -> Result<Vec<ModifierBinding>> {
    if active.is_empty() {
        return Ok(Vec::new());
    }
    Ok(sqlx::query_as(
        "SELECT class.release_id,class.pack_id,class.version AS pack_version,class.entry_id,class.revision,
                feature.entry #> '{data,spellbookRecordingModifier}' AS modifier
         FROM unnest($1::uuid[],$2::text[],$3::integer[]) AS pin(release_id,entry_id,revision)
         JOIN grimoria.catalog_entries feature USING(release_id,entry_id,revision)
         JOIN grimoria.catalog_relations declared ON (declared.release_id,declared.entry_id)=(feature.release_id,feature.entry_id)
         JOIN grimoria.catalog_entry_details class ON (class.release_id,class.entry_id)=(declared.target_release_id,declared.target_entry_id)
         WHERE declared.kind='/spellbookRecordingModifier/class/target' AND class.kind='class'
           AND feature.kind IN ('feature','feat') AND feature.entry #> '{data,spellbookRecordingModifier}' IS NOT NULL",
    ).bind(active.iter().map(|pin| pin.release_id).collect::<Vec<_>>())
        .bind(active.iter().map(|pin| pin.entry_id.as_str()).collect::<Vec<_>>())
        .bind(active.iter().map(|pin| pin.revision).collect::<Vec<_>>())
        .fetch_all(&mut **tx).await?)
}

fn rate_divisor(
    class: &EntryRef,
    release: Uuid,
    school: Option<&str>,
    modifiers: &[ModifierBinding],
) -> Option<NonZeroU8> {
    let mut divisor = NonZeroU8::MIN;
    for row in modifiers
        .iter()
        .filter(|row| row.pack_id == class.pack_id && row.entry_id == class.entry_id)
    {
        if school.is_none() {
            return None;
        }
        if row.modifier["school"].as_str() != school {
            continue;
        }
        if (row.release_id, row.pack_version.as_str(), row.revision)
            != (release, class.pack_version.as_str(), class.revision)
            || row.modifier["version"] != 1
            || row.modifier["class"]["target"] != class.entry_id
            || divisor != NonZeroU8::MIN
        {
            return None;
        }
        divisor = row.modifier["divisor"]
            .as_u64()
            .and_then(|value| u8::try_from(value).ok())
            .filter(|value| *value > 1)
            .and_then(NonZeroU8::new)?;
    }
    Some(divisor)
}

fn price(rate: &Rate, level: i32, divisor: NonZeroU8) -> Result<(u32, Coins)> {
    let level = u32::try_from(level)
        .ok()
        .filter(|level| (1..=9).contains(level))
        .ok_or_else(|| {
            Problem::conflict("La registrazione richiede una magia di cerchia positiva.")
        })?;
    let parts = u32::from(divisor.get());
    let minutes = rate
        .minutes_per_level
        .checked_mul(level)
        .filter(|value| *value > 0 && value % parts == 0)
        .ok_or_else(|| Problem::conflict("Il tempo di trascrizione non è rappresentabile."))?
        / parts;
    let amount = rate
        .cost_per_level
        .amount
        .checked_mul(i64::from(level))
        .ok_or_else(|| Problem::conflict("Il costo di trascrizione è fuori intervallo."))?;
    Ok((
        minutes,
        inventory::catalog_price(&rate.cost_per_level.currency.target, amount, divisor)?,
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
            && let Some(authority) = declared_authority(tx, item, &policy).await?
        {
            destinations.insert(item.id, (authority, policy));
        }
    }
    if destinations.is_empty() {
        return Ok(BTreeMap::new());
    }
    let mut classes = BTreeMap::<EntryRef, u8>::new();
    for class in rows(&sheet.build["classes"]).filter_map(read_reference) {
        if destinations
            .values()
            .any(|(authority, _)| authority.class == class)
        {
            let level = classes.entry(class).or_default();
            *level = level.saturating_add(1);
        }
    }
    let ranks =
        rest_preparation::study_ranks(tx, campaign, sheet.account_id, sheet.id, &classes).await?;
    let active: Vec<_> = pins
        .iter()
        .filter(|pin| {
            matches!(pin.kind.as_str(), "feature" | "feat")
                && acquired(pin, &sheet.report).is_some()
        })
        .collect();
    let modifiers = if can_copy {
        modifier_bindings(tx, &active).await?
    } else {
        Vec::new()
    };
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
                    exact_native_membership: true,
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
        for (destination, (authority, policy)) in &destinations {
            if authority.class != class || authority.release != pin.release_id {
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
            // A mixed historical class source needs its own compatibility rule before quoting a rate.
            let can_copy = can_copy
                && !active.iter().any(|feature| {
                    feature.pack_id == class.pack_id && feature.release_id != pin.release_id
                });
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
                    let Some(divisor) =
                        rate_divisor(&class, pin.release_id, spell.school.as_deref(), &modifiers)
                    else {
                        continue;
                    };
                    let rate = if mode == Mode::Backup {
                        &policy.backup
                    } else {
                        &policy.copy
                    };
                    let Ok((minutes, cost)) = price(rate, spell.level, divisor) else {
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
