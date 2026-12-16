//! Choices whose candidates come from a typed catalog selection rather than a fixed list.
use std::collections::{BTreeMap, BTreeSet};

use serde::Deserialize;
use serde_json::{Value, json};

use super::{
    BuilderInput, Catalog, CatalogEntry, EntryRef, SpellPurpose, SpellSchoolChoice, Target,
    progression,
};

pub(super) const KNOWN_SELECTION: &str = "spells-known";
pub(super) const CANTRIP_SELECTION: &str = "spell-cantrips";
pub(super) const PREPARED_SELECTION: &str = "spells-prepared";
pub(super) const PREPARATION_REFILL: &str = "spells-preparation-refill";

pub(super) fn cantrip_replacement_track(owner: &CatalogEntry, track: Option<&str>) -> bool {
    owner.data["spellcasting"]["cantripReplacement"] == true
        && track == Some(format!("{}/{}", owner.reference.key(), CANTRIP_SELECTION).as_str())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct KnownRepertoire {
    schools: BTreeSet<String>,
    #[serde(default)]
    unrestricted: Vec<UnrestrictedGain>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct UnrestrictedGain {
    level: u8,
    count: u64,
}

impl KnownRepertoire {
    pub(super) fn for_source(owner: &CatalogEntry) -> Option<Self> {
        let declaration = owner.data.pointer("/spellcasting/knownRepertoire")?;
        serde_json::from_value(declaration.clone()).ok()
    }

    fn unrestricted_gain(&self, class_level: u8) -> u64 {
        self.unrestricted
            .iter()
            .find(|gain| gain.level == class_level)
            .map_or(0, |gain| gain.count)
    }

    pub(super) fn admits_school(&self, entry: &CatalogEntry) -> bool {
        entry.data["school"]
            .as_str()
            .is_some_and(|school| self.schools.contains(school))
    }
}

pub(super) fn spell_level(entry: &CatalogEntry) -> Option<u8> {
    if entry.kind == "spell" {
        entry.data["level"]
            .as_u64()
            .filter(|level| *level <= 9)
            .map(|level| level as u8)
    } else {
        None
    }
}

pub(super) fn legacy_spell_purpose(source: &CatalogEntry, group_id: &str) -> Option<SpellPurpose> {
    if source.homebrew
        || !source.reference.pack_id.starts_with("official.")
        // The 2024 Wizard subclass converter used "known" for the Savant spellbook groups.
        || source.reference.entry_id.starts_with("subclass.phb-2024.wizard-xphb-")
    {
        return None;
    }
    // Older manual releases encode the declared mode in the converter's stable group ID.
    let (index, group) = group_id.strip_prefix("spell-")?.split_once('-')?;
    let gate = group.strip_prefix("known-")?;
    (index.parse::<u16>().is_ok() && !gate.is_empty()).then_some(SpellPurpose::Known)
}

fn rows<'a>(object: &'a Value, key: &str) -> impl Iterator<Item = &'a Value> {
    object[key].as_array().into_iter().flatten()
}

fn target<'a>(
    catalog: &Catalog<'a>,
    owner: &CatalogEntry,
    reference: &Value,
) -> Option<&'a CatalogEntry> {
    catalog.target(&owner.reference, reference["target"].as_str()?)
}

fn progression_maximum(track: &CatalogEntry, class_level: u8) -> u64 {
    rows(&track.data, "levels")
        .take_while(|row| {
            row["level"]
                .as_u64()
                .is_some_and(|level| level <= class_level.into())
        })
        .last()
        .and_then(|row| row["maximum"].as_u64())
        .unwrap_or_default()
}

fn track_maximum(
    catalog: &Catalog<'_>,
    owner: &CatalogEntry,
    reference: &Value,
    class_level: u8,
) -> u64 {
    target(catalog, owner, reference)
        .filter(|entry| entry.kind == "progression")
        .map_or(0, |track| progression_maximum(track, class_level))
}

fn track_gain(
    catalog: &Catalog<'_>,
    owner: &CatalogEntry,
    reference: &Value,
    class_level: u8,
) -> u64 {
    track_maximum(catalog, owner, reference, class_level).saturating_sub(track_maximum(
        catalog,
        owner,
        reference,
        class_level.saturating_sub(1),
    ))
}

pub(super) fn valid_known_gain(
    catalog: &Catalog<'_>,
    owner: &CatalogEntry,
    class_level: u8,
) -> bool {
    let casting = &owner.data["spellcasting"];
    if casting.get("knownRepertoire").is_none() {
        return true;
    }
    let gain = track_gain(catalog, owner, &casting["known"], class_level);
    KnownRepertoire::for_source(owner)
        .is_some_and(|repertoire| repertoire.unrestricted_gain(class_level) <= gain)
}

pub(super) fn fixed_cantrips<'a>(
    catalog: &Catalog<'a>,
    owner: &CatalogEntry,
    class_level: u8,
) -> Vec<Option<&'a CatalogEntry>> {
    let casting = &owner.data["spellcasting"];
    let cantrips = &casting["cantrips"];
    let first_gain = track_maximum(catalog, owner, cantrips, class_level) > 0
        && track_maximum(catalog, owner, cantrips, class_level.saturating_sub(1)) == 0;
    if first_gain
        && rows(casting, "fixedCantrips").count() as u64
            > track_gain(catalog, owner, cantrips, class_level)
    {
        return vec![None];
    }
    rows(casting, "fixedCantrips")
        .filter(move |_| first_gain)
        .map(|reference| {
            target(catalog, owner, reference).filter(|row| spell_level(row) == Some(0))
        })
        .collect()
}

fn spell_ceiling(
    catalog: &Catalog<'_>,
    owner: &CatalogEntry,
    declaration: &Value,
    class_level: u8,
) -> u64 {
    rows(declaration, "slots")
        .filter(|row| track_maximum(catalog, owner, &row["progression"], class_level) > 0)
        .filter_map(|row| row["level"].as_u64())
        .max()
        .unwrap_or_else(|| {
            let pact = &declaration["pact"];
            if track_maximum(catalog, owner, &pact["count"], class_level) > 0 {
                track_maximum(catalog, owner, &pact["level"], class_level)
            } else {
                0
            }
        })
}

pub(crate) fn class_progressions<'a>(
    catalog: &Catalog<'a>,
    owner: &CatalogEntry,
) -> BTreeSet<&'a EntryRef> {
    let declaration = &owner.data["spellcasting"];
    ["cantrips", "known", "prepared", "spellbook"]
        .into_iter()
        .map(|field| &declaration[field])
        .chain(rows(declaration, "slots").map(|slot| &slot["progression"]))
        .chain([&declaration["pact"]["count"], &declaration["pact"]["level"]])
        .filter_map(|reference| target(catalog, owner, reference))
        .flat_map(|track| {
            let resource = target(catalog, track, &track.data["resource"]);
            std::iter::once(&track.reference).chain(resource.map(|entry| &entry.reference))
        })
        .collect()
}

fn spell_list<'a>(
    catalog: &Catalog<'a>,
    owner: &CatalogEntry,
    list: &Value,
) -> Vec<&'a CatalogEntry> {
    let related_class = match list.get("class") {
        None if list.is_null() && owner.kind == "class" => Some(&owner.reference),
        Some(reference) => target(catalog, owner, reference).map(|row| &row.reference),
        None => None,
    };
    let explicit: BTreeSet<_> = rows(list, "entries")
        .filter_map(|reference| target(catalog, owner, reference))
        .map(|row| &row.reference)
        .collect();
    catalog
        .entries()
        .filter(|spell| {
            spell.kind == "spell"
                && !spell.operational.provider
                && (explicit.contains(&spell.reference)
                    || related_class.is_some_and(|class| {
                        spell.relations.iter().any(|edge| {
                            edge.kind == "addToSpellList"
                                && edge.target == class.entry_id
                                && catalog
                                    .target(&spell.reference, &edge.target)
                                    .is_some_and(|row| row.reference == *class)
                        })
                    }))
        })
        .collect()
}

pub struct PreparationOptions<'a> {
    pub capacity: u64,
    pub candidates: Vec<(&'a CatalogEntry, u8)>,
}

/// A separate spellbook can widen the list but keeps the class's own slot ceiling.
pub fn preparation_rank(entries: &[CatalogEntry], class: &EntryRef, level: u8) -> Option<u8> {
    let catalog = Catalog::new(entries);
    let owner = catalog.get(class)?;
    u8::try_from(spell_ceiling(
        &catalog,
        owner,
        &owner.data["spellcasting"],
        level,
    ))
    .ok()
}

pub(super) fn formula_capacity(
    catalog: &Catalog<'_>,
    owner: &CatalogEntry,
    class_level: u8,
    modifier: Option<i32>,
) -> Option<u64> {
    let casting = &owner.data["spellcasting"];
    let formula = casting.get("preparedFormula")?;
    if spell_ceiling(catalog, owner, casting, class_level) == 0 {
        return None;
    }
    let levels = match formula["classLevels"].as_str()? {
        "full" => class_level,
        "halfDown" => class_level / 2,
        _ => return None,
    };
    u64::try_from(i32::from(levels).checked_add(modifier?)?.max(1)).ok()
}

/// Use the same scoped catalog list and slot progression used at character creation.
pub fn preparation_options<'a>(
    entries: &'a [CatalogEntry],
    class: &EntryRef,
    class_level: u8,
    spellbook: Option<&BTreeSet<EntryRef>>,
) -> Option<PreparationOptions<'a>> {
    preparation_options_with_modifier(entries, class, class_level, spellbook, None)
}

pub fn preparation_options_with_modifier<'a>(
    entries: &'a [CatalogEntry],
    class: &EntryRef,
    class_level: u8,
    spellbook: Option<&BTreeSet<EntryRef>>,
    modifier: Option<i32>,
) -> Option<PreparationOptions<'a>> {
    let catalog = Catalog::new(entries);
    let owner = catalog.get(class)?;
    let casting = &owner.data["spellcasting"];
    let capacity = if casting.get("preparedFormula").is_some() {
        formula_capacity(&catalog, owner, class_level, modifier)?
    } else {
        track_maximum(&catalog, owner, &casting["prepared"], class_level)
    };
    let ceiling = spell_ceiling(&catalog, owner, casting, class_level);
    if capacity == 0 || ceiling == 0 {
        return None;
    }
    let book = if casting.get("spellbook").is_some() {
        Some(spellbook?)
    } else {
        None
    };
    let candidates = spell_list(&catalog, owner, &casting["list"])
        .into_iter()
        .filter(|entry| book.map_or(entry.selectable, |book| book.contains(&entry.reference)))
        .filter_map(|entry| {
            let level = spell_level(entry)?;
            (level > 0 && u64::from(level) <= ceiling).then_some((entry, level))
        })
        .collect();
    Some(PreparationOptions {
        capacity,
        candidates,
    })
}

pub(super) fn declared_book_choices<'a>(
    catalog: &Catalog<'a>,
    owner: &CatalogEntry,
    level: u8,
) -> Option<(String, BTreeSet<&'a EntryRef>)> {
    let casting = &owner.data["spellcasting"];
    target(catalog, owner, &casting["spellbook"]).filter(|row| row.kind == "progression")?;
    let ceiling = spell_ceiling(catalog, owner, casting, level);
    let candidates = spell_list(catalog, owner, &casting["list"])
        .into_iter()
        .filter(|spell| {
            spell_level(spell).is_some_and(|rank| (1..=ceiling).contains(&u64::from(rank)))
        })
        .map(|spell| &spell.reference)
        .collect();
    Some((format!("{}/spellbook", owner.reference.key()), candidates))
}

fn option(entry: &CatalogEntry) -> Value {
    json!({
        "id": entry.reference.key(),
        "entry": {"target": entry.reference.entry_id},
        "resolvedEntry": entry.reference,
    })
}

fn group(id: &str, label: &str, count: u64, options: Vec<Value>) -> Value {
    json!({"id": id, "label": label, "min": count, "max": count, "options": options, "dynamic": true})
}

fn spell_options(
    spells: &[&CatalogEntry],
    ranks: std::ops::RangeInclusive<u64>,
    track: &str,
    required_track: Option<&str>,
    exclude_always_prepared: bool,
) -> Vec<Value> {
    spells
        .iter()
        .filter_map(|entry| {
            let level = u64::from(spell_level(entry)?);
            if !ranks.contains(&level) {
                return None;
            }
            let mut choice = option(entry);
            choice["excludeTrack"] = json!(track);
            if exclude_always_prepared {
                choice["excludeAlwaysPrepared"] = json!(true);
            }
            if let Some(required_track) = required_track {
                choice["requiresTrack"] = json!(required_track);
            }
            Some(choice)
        })
        .collect()
}

fn spell_group(
    id: &str,
    label: &str,
    count: u64,
    options: Vec<Value>,
    track: &str,
    purpose: SpellPurpose,
) -> Value {
    let mut choice = group(id, label, count, options);
    choice["step"] = json!("spells");
    choice["spellPurpose"] = json!(purpose);
    choice["selectionTrack"] = json!(track);
    choice
}

fn spell_choices(catalog: &Catalog<'_>, owner: &CatalogEntry, class_level: u8) -> Vec<Value> {
    let Some(declaration) = owner.data.get("spellcasting") else {
        return Vec::new();
    };
    let fields = [
        (
            "known",
            KNOWN_SELECTION,
            "Incantesimi conosciuti",
            SpellPurpose::Known,
        ),
        (
            "cantrips",
            CANTRIP_SELECTION,
            "Trucchetti",
            SpellPurpose::Cantrips,
        ),
        (
            "spellbook",
            "spellbook",
            "Libro degli incantesimi",
            SpellPurpose::Book,
        ),
        (
            "prepared",
            PREPARED_SELECTION,
            "Incantesimi preparati",
            SpellPurpose::Prepared,
        ),
    ];
    let gains: Vec<_> = fields
        .into_iter()
        .filter_map(|(field, id, label, purpose)| {
            let reference = &declaration[field];
            let mut count = track_gain(catalog, owner, reference, class_level);
            if field == "cantrips"
                && track_maximum(catalog, owner, reference, class_level.saturating_sub(1)) == 0
            {
                count = count.saturating_sub(rows(declaration, "fixedCantrips").count() as u64);
            }
            (count > 0).then_some((id, label, purpose, count))
        })
        .collect();
    if gains.is_empty() {
        return Vec::new();
    }
    let spells = spell_list(catalog, owner, &declaration["list"]);
    let ceiling = spell_ceiling(catalog, owner, declaration, class_level);
    let scope = owner.reference.key();
    let repertoire = KnownRepertoire::for_source(owner);
    let mut choices = Vec::new();
    for (id, label, purpose, count) in gains {
        let track = format!("{scope}/{id}");
        if purpose == SpellPurpose::Known
            && let Some(repertoire) = &repertoire
        {
            let unrestricted = repertoire.unrestricted_gain(class_level).min(count);
            if count > unrestricted {
                let restricted = spells
                    .iter()
                    .copied()
                    .filter(|spell| repertoire.admits_school(spell))
                    .collect::<Vec<_>>();
                let mut choice = spell_group(
                    id,
                    "Incantesimi delle scuole ammesse",
                    count - unrestricted,
                    spell_options(&restricted, 1..=ceiling, &track, None, false),
                    &track,
                    purpose,
                );
                choice["spellSchoolChoice"] = json!(SpellSchoolChoice::Restricted);
                choices.push(choice);
            }
            if unrestricted > 0 {
                let mut choice = spell_group(
                    "spells-known-any-school",
                    "Incantesimi di qualsiasi scuola",
                    unrestricted,
                    spell_options(&spells, 1..=ceiling, &track, None, false),
                    &track,
                    purpose,
                );
                choice["spellSchoolChoice"] = json!(SpellSchoolChoice::Unrestricted);
                choices.push(choice);
            }
            continue;
        }
        let book = (purpose == SpellPurpose::Prepared && declaration.get("spellbook").is_some())
            .then(|| format!("{scope}/spellbook"));
        let ranks = if purpose == SpellPurpose::Cantrips {
            0..=0
        } else {
            1..=ceiling
        };
        let options = spell_options(
            &spells,
            ranks,
            &track,
            book.as_deref(),
            purpose == SpellPurpose::Prepared,
        );
        choices.push(spell_group(id, label, count, options, &track, purpose));
    }
    choices
}

pub(crate) fn spell_replacements(
    catalog: &Catalog<'_>,
    owner: &CatalogEntry,
    class_level: u8,
) -> Vec<Value> {
    let Some(previous_level) = class_level.checked_sub(1).filter(|level| *level > 0) else {
        return Vec::new();
    };
    let declaration = &owner.data["spellcasting"];
    let levelled = if declaration["knownReplacement"] == true {
        Some(("known", KNOWN_SELECTION))
    } else if declaration["preparedReplacement"] == true {
        Some(("prepared", PREPARED_SELECTION))
    } else {
        None
    };
    let levelled = levelled.filter(|(progression, _)| {
        track_maximum(catalog, owner, &declaration[*progression], previous_level) > 0
    });
    let cantrips = declaration["cantripReplacement"] == true
        && track_maximum(catalog, owner, &declaration["cantrips"], previous_level)
            > rows(declaration, "fixedCantrips").count() as u64;
    if levelled.is_none() && !cantrips {
        return Vec::new();
    }
    let spells = spell_list(catalog, owner, &declaration["list"]);
    let scope = owner.reference.key();
    let book = declaration
        .get("spellbook")
        .map(|_| format!("{scope}/spellbook"));
    let replacement = |selection, ranks, levelled| {
        let track = format!("{scope}/{selection}");
        let required_track = if levelled { book.as_deref() } else { None };
        json!({
            "id": selection,
            "kind": "spell",
            "selectionTrack": track,
            "options": spell_options(&spells, ranks, &track, required_track, levelled),
        })
    };
    let mut choices = Vec::new();
    if let Some((_, selection)) = levelled {
        let ceiling = spell_ceiling(catalog, owner, declaration, class_level);
        choices.push(replacement(selection, 1..=ceiling, true));
    }
    if cantrips {
        choices.push(replacement(CANTRIP_SELECTION, 0..=0, false));
    }
    choices
}

pub(super) fn restore_preparation(
    catalog: &Catalog<'_>,
    owner: &CatalogEntry,
    class_level: u8,
    count: usize,
    track: &str,
) -> Value {
    let declaration = &owner.data["spellcasting"];
    let spells = spell_list(catalog, owner, &declaration["list"]);
    let ceiling = spell_ceiling(catalog, owner, declaration, class_level);
    let book = declaration
        .get("spellbook")
        .map(|_| format!("{}/spellbook", owner.reference.key()));
    let options = spell_options(&spells, 1..=ceiling, track, book.as_deref(), true);
    let mut choice = group(
        PREPARATION_REFILL,
        "Riassegna la preparazione",
        count as u64,
        options,
    );
    choice["step"] = json!("spells");
    choice["spellPurpose"] = json!(SpellPurpose::Prepared);
    choice["selectionTrack"] = json!(track);
    choice
}

#[derive(Clone, Copy, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "camelCase")]
enum ChoicePolicy {
    LegacyAsiFeats,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct FeatChoice {
    id: String,
    count: Option<u64>,
    #[serde(default)]
    any_eligible: bool,
    #[serde(default)]
    categories: BTreeSet<String>,
    #[serde(default)]
    entries: Vec<Target>,
    alternative_to: Option<String>,
    requires_policy: Option<ChoicePolicy>,
}

impl FeatChoice {
    fn in_level(level: &Value) -> impl Iterator<Item = Self> {
        rows(level, "featChoices").filter_map(|rule| serde_json::from_value(rule.clone()).ok())
    }

    fn candidates<'a>(
        &self,
        catalog: &Catalog<'a>,
        owner: &CatalogEntry,
        printing_overrides: Option<&BTreeSet<EntryRef>>,
    ) -> Vec<&'a CatalogEntry> {
        let explicit: BTreeSet<_> = self
            .entries
            .iter()
            .filter_map(|reference| {
                catalog
                    .target(&owner.reference, &reference.target)
                    .or_else(|| {
                        let allowed = printing_overrides?;
                        catalog.target_matching(owner, &reference.target, |row| {
                            allowed.contains(&row.reference)
                        })
                    })
            })
            .map(|entry| &entry.reference)
            .collect();
        catalog
            .entries()
            .filter(|entry| {
                entry.kind == "feat"
                    && (explicit.contains(&entry.reference)
                        || self.any_eligible
                        || entry.data["category"]
                            .as_str()
                            .is_some_and(|category| self.categories.contains(category)))
            })
            .collect()
    }
}

fn feat_option(entry: &CatalogEntry) -> Value {
    let mut choice = option(entry);
    choice["excludeOwned"] = json!(entry.data["repeatable"] != true);
    choice
}

fn legacy_asi_rule(level: &Value, group: &Value) -> Option<FeatChoice> {
    if group["min"] != 1 || group["max"] != 1 {
        return None;
    }
    let group_id = group["id"].as_str()?;
    let mut matching = FeatChoice::in_level(level).filter(|rule| {
        rule.alternative_to.as_deref() == Some(group_id)
            && rule.requires_policy == Some(ChoicePolicy::LegacyAsiFeats)
            && rule.count.unwrap_or(1) == 1
    });
    let rule = matching.next()?;
    matching.next().is_none().then_some(rule)
}

fn legacy_asi_entries<'a>(
    catalog: &Catalog<'a>,
    owner: &CatalogEntry,
    rule: &FeatChoice,
    allow_fresh: bool,
    confirmed: &[String],
    printing_overrides: &BTreeSet<EntryRef>,
) -> Vec<&'a CatalogEntry> {
    let candidates = rule.candidates(catalog, owner, Some(printing_overrides));
    let preferred: BTreeSet<_> = candidates
        .iter()
        .filter(|entry| entry.selectable && entry.edition == "2024")
        .map(|entry| catalog.feat_identity(&entry.reference))
        .collect();
    candidates
        .iter()
        .copied()
        .filter(|entry| {
            if confirmed.contains(&entry.reference.key()) {
                return true;
            }
            let compatible = matches!(entry.edition.as_str(), "2014" | "2024") || entry.homebrew;
            let superseded = entry.edition != "2024"
                && preferred.contains(catalog.feat_identity(&entry.reference));
            let authorized_printing =
                entry.edition != "2024" && printing_overrides.contains(&entry.reference);
            allow_fresh && compatible && (authorized_printing || entry.selectable && !superseded)
        })
        .collect()
}

pub(super) fn with_legacy_feat_alternatives(
    catalog: &Catalog<'_>,
    owner: &CatalogEntry,
    level: &Value,
    group: &Value,
    allow_fresh: bool,
    confirmed: &[String],
    printing_overrides: &BTreeSet<EntryRef>,
) -> Option<Value> {
    if owner.edition != "2014" || (!allow_fresh && confirmed.is_empty()) {
        return None;
    }
    let rule = legacy_asi_rule(level, group)?;
    let candidates = legacy_asi_entries(
        catalog,
        owner,
        &rule,
        allow_fresh,
        confirmed,
        printing_overrides,
    );
    if candidates.is_empty() {
        return None;
    }
    let mut expanded = group.clone();
    expanded["options"]
        .as_array_mut()?
        .extend(candidates.into_iter().map(feat_option));
    expanded["label"] = json!("Aumento di caratteristica o talento");
    Some(expanded)
}

/// Revisions that would add an alternative to a reachable, new legacy ASI.
/// The caller supplies only visible releases and the pins it may authorize.
/// A pending advancement uses the next level of any available or pinned class.
/// Eligibility and repeats are still checked when the character makes a choice.
pub fn legacy_asi_printing_options(
    entries: &[CatalogEntry],
    build: &BuilderInput,
    advancing_from: Option<u8>,
    current: &BTreeSet<EntryRef>,
    proposed: &BTreeSet<EntryRef>,
) -> BTreeSet<EntryRef> {
    let classes = &build.classes;
    let mut class_counts = BTreeMap::<_, u8>::new();
    for class in classes.iter().take(20) {
        *class_counts.entry(class.clone()).or_default() += 1;
    }
    let mut historical = build.historical_references.clone();
    if advancing_from.is_some() {
        historical.extend(classes.iter().cloned());
    }
    let catalog = Catalog::new(entries).with_history(&historical);
    let expanded = current.union(proposed).cloned().collect();
    let mut result = BTreeSet::new();
    let mut record = |source: &CatalogEntry, level: &Value| {
        if source.edition != "2014" {
            return;
        }
        for group in rows(level, "choices").filter(|group| group["options"].is_array()) {
            let Some(rule) = legacy_asi_rule(level, group) else {
                continue;
            };
            let before: BTreeSet<_> =
                legacy_asi_entries(&catalog, source, &rule, true, &[], current)
                    .into_iter()
                    .map(|entry| &entry.reference)
                    .collect();
            result.extend(
                legacy_asi_entries(&catalog, source, &rule, true, &[], &expanded)
                    .into_iter()
                    .map(|entry| &entry.reference)
                    .filter(|reference| {
                        proposed.contains(*reference) && !before.contains(reference)
                    })
                    .cloned(),
            );
        }
    };
    for class in catalog.entries().filter(|class| class.kind == "class") {
        if advancing_from.is_some()
            && classes.iter().any(|previous| {
                previous.entry_id == class.reference.entry_id && previous != &class.reference
            })
        {
            continue;
        }
        let count = class_counts.get(&class.reference).copied().unwrap_or(0);
        let levels = match advancing_from {
            Some(from) if from < 20 && (class.selectable || count > 0) => {
                let unrecorded = if class.selectable {
                    from.saturating_sub(classes.len().min(20) as u8)
                } else {
                    0
                };
                count + 1..=count + unrecorded + 1
            }
            None if class.selectable => 1..=count,
            _ => continue,
        };
        if levels.is_empty() {
            continue;
        }
        for level in levels.clone().filter(|level| {
            *level > 1 || (advancing_from.is_none() && classes.first() == Some(&class.reference))
        }) {
            if let Some(level) = progression::level_records(class, level) {
                record(class, level);
            }
        }
        let subclasses: Vec<_> = progression::subclasses(&catalog, class).collect();
        let saved = subclasses.iter().find(|(subclass, activation)| {
            historical.contains(&subclass.reference)
                || build
                    .choices
                    .get(&progression::subclass_choice_key(class, *activation))
                    .is_some_and(|options| options.contains(&subclass.reference.key()))
        });
        for (subclass, activation) in subclasses.iter().copied() {
            if saved.is_some_and(|(selected, _)| selected.reference != subclass.reference)
                || (saved.is_none() && !subclass.selectable)
            {
                continue;
            }
            if advancing_from.is_none() && activation <= count {
                for level in progression::subclass_level_records(subclass, count, true) {
                    record(subclass, level);
                }
            } else if advancing_from.is_some() {
                for next in levels.clone().filter(|level| {
                    if saved.is_some() {
                        *level > activation
                    } else {
                        *level == activation
                    }
                }) {
                    for level in
                        progression::subclass_level_records(subclass, next, saved.is_none())
                    {
                        record(subclass, level);
                    }
                }
            }
        }
    }
    result
}

pub(crate) fn class_choices(
    catalog: &Catalog<'_>,
    owner: &CatalogEntry,
    class_level: u8,
) -> Vec<Value> {
    let mut choices = spell_choices(catalog, owner, class_level);
    if let Some(level) = progression::level_records(owner, class_level) {
        choices.extend(
            FeatChoice::in_level(level)
                .filter(|rule| rule.alternative_to.is_none() && rule.requires_policy.is_none())
                .map(|rule| {
                    group(
                        &format!("feat-{}", rule.id),
                        "Talento",
                        rule.count.unwrap_or(1),
                        rule.candidates(catalog, owner, None)
                            .into_iter()
                            .map(feat_option)
                            .collect(),
                    )
                }),
        );
    }
    choices
}
