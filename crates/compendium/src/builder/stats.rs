//! Deterministic character statistics from resolved, revision-pinned builder inputs.
use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{
    AppliedGrant, ArmorTraining, Benefit, BuilderInput, CastingFeature, Catalog, CatalogEntry,
    Diagnostic, EntryRef, Modifier, ModifierOperation,
};

mod class_recovery;
pub(super) mod runtime;

const ABILITIES: [&str; 6] = ["str", "dex", "con", "int", "wis", "cha"];
const POINT_BUY_COSTS: [i32; 8] = [0, 1, 2, 3, 4, 5, 7, 9];
const STANDARD_ARRAY: [i32; 6] = [8, 10, 12, 13, 14, 15];
const POINT_BUY_BUDGET: i32 = 27;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum AbilityMethod {
    PointBuy,
    PhysicalRolls,
    StandardArray,
}

#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AbilityAssignment {
    pub method: AbilityMethod,
    pub scores: BTreeMap<String, i32>,
}

#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PointBuy {
    pub costs: BTreeMap<String, i32>,
    pub spent: i32,
    pub budget: i32,
    pub remaining: i32,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AbilityEvaluation {
    pub method: AbilityMethod,
    pub scores: BTreeMap<String, i32>,
    pub point_buy: Option<PointBuy>,
    pub diagnostics: Vec<Diagnostic>,
}

pub fn evaluate_abilities(assignment: &AbilityAssignment) -> AbilityEvaluation {
    let mut diagnostics = Vec::new();
    let mut costs = BTreeMap::new();
    for key in assignment
        .scores
        .keys()
        .filter(|key| !ABILITIES.contains(&key.as_str()))
    {
        diagnostics.push(Diagnostic::new(
            format!("/abilities/scores/{}", crate::pointer_component(key)),
            "unknown_ability",
            "Questa caratteristica non è riconosciuta.",
        ));
    }
    for key in ABILITIES {
        let path = format!("/abilities/scores/{key}");
        let Some(&score) = assignment.scores.get(key) else {
            diagnostics.push(Diagnostic::new(
                path,
                "missing_ability_score",
                "Assegna un punteggio a questa caratteristica.",
            ));
            continue;
        };
        match assignment.method {
            AbilityMethod::PointBuy => {
                if (8..=15).contains(&score) {
                    costs.insert(key.to_owned(), POINT_BUY_COSTS[(score - 8) as usize]);
                } else {
                    diagnostics.push(Diagnostic::new(
                        path,
                        "invalid_point_buy_score",
                        "I punteggi del point buy devono essere compresi tra 8 e 15.",
                    ));
                }
            }
            AbilityMethod::PhysicalRolls if !(3..=18).contains(&score) => {
                diagnostics.push(Diagnostic::new(
                    path,
                    "invalid_physical_roll_total",
                    "Il totale dei tre dadi tenuti deve essere compreso tra 3 e 18.",
                ));
            }
            _ => {}
        }
    }
    if assignment.method == AbilityMethod::StandardArray && diagnostics.is_empty() {
        let mut scores: Vec<_> = assignment.scores.values().copied().collect();
        scores.sort_unstable();
        if scores != STANDARD_ARRAY {
            diagnostics.push(Diagnostic::new(
                "/abilities/scores",
                "invalid_standard_array",
                "Assegna una sola volta ciascun valore della serie 15, 14, 13, 12, 10 e 8.",
            ));
        }
    }
    let point_buy = (assignment.method == AbilityMethod::PointBuy).then(|| {
        let spent = costs.values().sum();
        if spent > POINT_BUY_BUDGET {
            diagnostics.push(Diagnostic::new(
                "/abilities/scores",
                "point_buy_budget_exceeded",
                "I punteggi assegnati superano il budget del point buy.",
            ));
        }
        PointBuy {
            costs,
            spent,
            budget: POINT_BUY_BUDGET,
            remaining: POINT_BUY_BUDGET - spent,
        }
    });
    AbilityEvaluation {
        method: assignment.method,
        scores: assignment.scores.clone(),
        point_buy,
        diagnostics,
    }
}

pub struct ClassStatsInput<'a> {
    pub class: &'a CatalogEntry,
    pub class_level: u8,
    pub subclass: Option<&'a CatalogEntry>,
}

pub(super) struct ProgressionStatsInput<'a> {
    pub classes: &'a [ClassStatsInput<'a>],
    pub baseline: u8,
    pub armor_training: Option<&'a ArmorTraining>,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Contribution {
    pub source: Option<EntryRef>,
    pub level: Option<u8>,
    pub operation: ModifierOperation,
    pub amount: f64,
    pub description: String,
    pub applied: bool,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DerivedValue {
    pub base: f64,
    pub value: f64,
    pub unit: Option<String>,
    pub contributions: Vec<Contribution>,
    pub override_value: Option<f64>,
}

#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Proficiency {
    pub key: String,
    pub entry: Option<EntryRef>,
    pub sources: Vec<EntryRef>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub expertise_sources: Vec<EntryRef>,
}

#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WeaponMastery {
    pub entry: EntryRef,
    pub mastery: EntryRef,
    pub sources: Vec<EntryRef>,
}

#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DerivedResource {
    pub key: String,
    pub entry: Option<EntryRef>,
    pub maximum: u64,
    pub recovery: Option<String>,
    pub unit: Option<String>,
    pub spell_level: Option<u8>,
    pub sources: Vec<EntryRef>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DerivedStatistics {
    pub values: BTreeMap<String, DerivedValue>,
    pub proficiencies: Vec<Proficiency>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub weapon_masteries: Vec<WeaponMastery>,
    pub resources: Vec<DerivedResource>,
    pub diagnostics: Vec<Diagnostic>,
    #[serde(skip)]
    pub(super) references: BTreeSet<EntryRef>,
}

#[derive(Clone)]
struct SourcedModifier<'a> {
    source: &'a EntryRef,
    level: u8,
    modifier: &'a Modifier,
}

fn sourced_modifiers(grants: &[AppliedGrant]) -> BTreeMap<&str, Vec<SourcedModifier<'_>>> {
    let mut modifiers: BTreeMap<_, Vec<_>> = BTreeMap::new();
    for grant in grants {
        if let Benefit::Modifier { modifier } = &grant.benefit {
            modifiers
                .entry(modifier.stat.as_str())
                .or_default()
                .push(SourcedModifier {
                    source: &grant.source,
                    level: grant.level,
                    modifier,
                });
        }
    }
    modifiers
}

fn priority(operation: &ModifierOperation) -> u8 {
    match operation {
        ModifierOperation::Set => 0,
        ModifierOperation::Add => 1,
        ModifierOperation::Multiply => 2,
        ModifierOperation::Minimum => 3,
        ModifierOperation::Maximum => 4,
        ModifierOperation::Advantage => 5,
        ModifierOperation::Disadvantage => 6,
    }
}

impl DerivedValue {
    fn new(base: f64, unit: Option<&str>) -> Self {
        Self {
            base,
            value: base,
            unit: unit.map(str::to_owned),
            contributions: Vec::new(),
            override_value: None,
        }
    }

    fn origin(
        &mut self,
        source: Option<&EntryRef>,
        level: Option<u8>,
        amount: f64,
        description: &str,
    ) {
        self.contributions.push(Contribution {
            source: source.cloned(),
            level,
            operation: ModifierOperation::Set,
            amount,
            description: description.to_owned(),
            applied: true,
        });
    }

    fn add(
        &mut self,
        source: Option<&EntryRef>,
        level: Option<u8>,
        amount: f64,
        description: &str,
    ) {
        self.value += amount;
        self.contributions.push(Contribution {
            source: source.cloned(),
            level,
            operation: ModifierOperation::Add,
            amount,
            description: description.to_owned(),
            applied: true,
        });
    }
}

fn apply_stat_modifiers(
    key: &str,
    stat: &mut DerivedValue,
    modifiers: &[SourcedModifier<'_>],
    equipment_bonus: Option<(&EntryRef, f64)>,
    override_value: Option<f64>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let mut ordered: Vec<_> = modifiers.iter().collect();
    ordered.sort_by(|left, right| {
        priority(&left.modifier.operation)
            .cmp(&priority(&right.modifier.operation))
            .then(left.level.cmp(&right.level))
            .then(left.source.cmp(right.source))
            .then(left.modifier.value.total_cmp(&right.modifier.value))
            .then(left.modifier.unit.cmp(&right.modifier.unit))
    });
    let path = format!("/statistics/{}", crate::pointer_component(key));
    let mut previous_set: Option<usize> = None;
    let mut equipment_bonus = equipment_bonus;
    for change in ordered {
        let modifier = change.modifier;
        if modifier.operation != ModifierOperation::Set
            && let Some((source, bonus)) = equipment_bonus.take()
        {
            stat.add(Some(source), None, bonus, "Scudo equipaggiato");
        }
        if !modifier.value.is_finite() {
            diagnostics.push(Diagnostic::new(
                &path,
                "invalid_modifier_value",
                "Il modificatore richiede un valore numerico finito.",
            ));
            continue;
        }
        if let Some(unit) = &modifier.unit
            && !matches!(
                modifier.operation,
                ModifierOperation::Multiply
                    | ModifierOperation::Advantage
                    | ModifierOperation::Disadvantage
            )
        {
            if stat.unit.as_ref().is_some_and(|expected| expected != unit) {
                diagnostics.push(Diagnostic::new(
                    &path,
                    "incompatible_modifier_unit",
                    "Il modificatore usa un’unità diversa da quella del valore a cui si applica.",
                ));
                continue;
            }
            stat.unit.get_or_insert_with(|| unit.clone());
        }
        let next = modifier_value(stat.value, modifier.operation, modifier.value);
        if !next.is_finite() {
            diagnostics.push(Diagnostic::new(
                &path,
                "modifier_overflow",
                "Il risultato del modificatore supera l’intervallo numerico disponibile.",
            ));
            continue;
        }
        if modifier.operation == ModifierOperation::Set {
            match previous_set.replace(stat.contributions.len()) {
                Some(previous) => stat.contributions[previous].applied = false,
                None => stat
                    .contributions
                    .iter_mut()
                    .for_each(|origin| origin.applied = false),
            }
        }
        stat.value = next;
        stat.contributions.push(Contribution {
            source: Some(change.source.clone()),
            level: Some(change.level),
            operation: modifier.operation,
            amount: modifier.value,
            description: "Modificatore dichiarato".to_owned(),
            applied: true,
        });
    }
    if let Some((source, bonus)) = equipment_bonus {
        stat.add(Some(source), None, bonus, "Scudo equipaggiato");
    }
    if let Some(value) = override_value {
        if value.is_finite() {
            stat.override_value = Some(value);
            stat.value = value;
        } else {
            diagnostics.push(Diagnostic::new(
                format!("/overrides/{}", crate::pointer_component(key)),
                "invalid_override_value",
                "La correzione richiede un numero finito.",
            ));
        }
    }
}

fn modifier_value(value: f64, operation: ModifierOperation, amount: f64) -> f64 {
    match operation {
        ModifierOperation::Set => amount,
        ModifierOperation::Add => value + amount,
        ModifierOperation::Multiply => value * amount,
        ModifierOperation::Minimum => value.max(amount),
        ModifierOperation::Maximum => value.min(amount),
        ModifierOperation::Advantage | ModifierOperation::Disadvantage => value,
    }
}

impl DerivedValue {
    /// Temporary effects extend the already derived value. A final DM override
    /// keeps precedence, but the suppressed contribution remains inspectable.
    pub fn apply_runtime_contribution(&mut self, mut change: Contribution) {
        let next = modifier_value(self.value, change.operation, change.amount);
        change.applied = self.override_value.is_none() && next.is_finite();
        if change.applied {
            self.value = next;
        }
        self.contributions.push(change);
    }
}

fn ability_modifier(score: i32) -> i32 {
    (score - 10).div_euclid(2)
}

pub fn effective_abilities(
    scores: &BTreeMap<String, i32>,
    grants: &[AppliedGrant],
) -> BTreeMap<String, i32> {
    let modifiers = sourced_modifiers(grants);
    scores
        .iter()
        .filter_map(|(ability, &score)| {
            let key = format!("ability.{ability}");
            let mut stat = DerivedValue::new(f64::from(score), None);
            apply_stat_modifiers(
                &key,
                &mut stat,
                modifiers
                    .get(key.as_str())
                    .map(Vec::as_slice)
                    .unwrap_or_default(),
                None,
                None,
                &mut Vec::new(),
            );
            valid_ability(stat.value).map(|score| (ability.clone(), score))
        })
        .collect()
}

fn valid_ability(score: f64) -> Option<i32> {
    ((1.0..=30.0).contains(&score) && score.fract() == 0.0).then_some(score as i32)
}

struct Statistics<'a> {
    input: &'a BuilderInput,
    modifiers: BTreeMap<&'a str, Vec<SourcedModifier<'a>>>,
    result: DerivedStatistics,
}

impl Statistics<'_> {
    fn insert(&mut self, key: String, stat: DerivedValue) -> f64 {
        self.insert_with_bonus(key, stat, None)
    }

    fn insert_with_bonus(
        &mut self,
        key: String,
        mut stat: DerivedValue,
        equipment_bonus: Option<(&EntryRef, f64)>,
    ) -> f64 {
        let modifiers = self.modifiers.remove(key.as_str()).unwrap_or_default();
        apply_stat_modifiers(
            &key,
            &mut stat,
            &modifiers,
            equipment_bonus,
            self.input.overrides.get(&key).copied(),
            &mut self.result.diagnostics,
        );
        let value = stat.value;
        self.result.values.insert(key, stat);
        value
    }

    fn ability(&mut self, key: &str, score: i32, method: Option<AbilityMethod>) {
        let mut stat = DerivedValue::new(f64::from(score), None);
        let origin = match method {
            Some(AbilityMethod::PointBuy) => "Point buy",
            Some(AbilityMethod::PhysicalRolls) => "Totale dei dadi fisici",
            Some(AbilityMethod::StandardArray) => "Serie standard",
            None => "Trascrizione",
        };
        stat.origin(None, None, f64::from(score), origin);
        let ability_key = format!("ability.{key}");
        let value = self.insert(ability_key.clone(), stat);
        if let Some(score) = valid_ability(value) {
            let base = f64::from(ability_modifier(score));
            let mut modifier = DerivedValue::new(base, None);
            modifier.origin(None, None, base, &ability_key);
            self.insert(format!("{ability_key}.modifier"), modifier);
        } else {
            self.result.diagnostics.push(Diagnostic::new(
                format!("/statistics/{ability_key}"),
                "invalid_effective_ability_score",
                "Il punteggio effettivo deve essere un intero compreso tra 1 e 30.",
            ));
        }
    }

    fn ability_value(&self, key: &str) -> Option<f64> {
        self.result
            .values
            .get(&format!("ability.{key}"))
            .map(|stat| stat.value)
    }

    fn add_skill_bonuses(&mut self, catalog: &Catalog<'_>, proficiencies: &[Proficiency]) {
        let Some(bonus) = self
            .result
            .values
            .get("proficiency.bonus")
            .map(|stat| stat.value)
        else {
            return;
        };
        for proficiency in proficiencies {
            let Some(skill) = proficiency
                .entry
                .as_ref()
                .and_then(|entry| catalog.get(entry))
                .filter(|row| row.kind == "skill")
            else {
                continue;
            };
            let Some(base) = skill.data["ability"]
                .as_str()
                .and_then(|ability| self.ability_modifier(ability))
            else {
                continue;
            };
            let mut stat = DerivedValue::new(base, None);
            stat.origin(
                Some(&skill.reference),
                None,
                base,
                "Modificatore di caratteristica",
            );
            stat.add(proficiency.sources.first(), None, bonus, "Competenza");
            if let Some(source) = proficiency.expertise_sources.first() {
                stat.add(Some(source), None, bonus, "Maestria");
            }
            self.insert(proficiency.key.clone(), stat);
        }
    }

    fn ability_modifier(&self, key: &str) -> Option<f64> {
        self.result
            .values
            .get(&format!("ability.{key}.modifier"))
            .map(|stat| stat.value)
    }
}

pub(super) fn derive_statistics(
    catalog: &Catalog<'_>,
    input: &BuilderInput,
    abilities: Option<&AbilityEvaluation>,
    progression: ProgressionStatsInput<'_>,
    species: Option<&CatalogEntry>,
    grants: &[AppliedGrant],
    proficiency_equivalents: &BTreeMap<EntryRef, EntryRef>,
) -> DerivedStatistics {
    let ProgressionStatsInput {
        classes,
        baseline,
        armor_training,
    } = progression;
    let mut stats = Statistics {
        input,
        modifiers: sourced_modifiers(grants),
        result: DerivedStatistics::default(),
    };
    if let Some(abilities) = abilities.filter(|evaluation| evaluation.diagnostics.is_empty()) {
        for (ability, &score) in &abilities.scores {
            stats.ability(ability, score, Some(abilities.method));
        }
    } else if abilities.is_none() && baseline > 0 {
        for ability in ABILITIES {
            if let Some(&score) = input.transcribed_scores.get(ability) {
                let key = format!("ability.{ability}");
                if let Some(modifiers) = stats.modifiers.get_mut(key.as_str()) {
                    modifiers.retain(|change| change.level > baseline);
                }
                stats.ability(ability, score, None);
            }
        }
    }
    if let Ok(level @ 1..=20) = u8::try_from(classes.len()) {
        let base = f64::from((level - 1) / 4 + 2);
        let mut proficiency = DerivedValue::new(base, None);
        proficiency.origin(None, Some(level), base, "Livello del personaggio");
        stats.insert("proficiency.bonus".to_owned(), proficiency);
    }
    stats.add_hit_points(classes);
    let equipment = equipped_entries(catalog, input, &mut stats.result.diagnostics);
    let shield_allowed = armor_training
        .and_then(|training| training.trained(&classes.first()?.class.reference, "shield", None))
        != Some(false);
    stats.add_armor_and_movement(species, &equipment, catalog, grants, shield_allowed);
    let proficiencies = proficiencies(classes, grants, proficiency_equivalents);
    stats.add_skill_bonuses(catalog, &proficiencies);
    stats.result.proficiencies = proficiencies;
    stats.result.weapon_masteries = weapon_masteries(grants);
    let mut resources = class_resources(
        catalog,
        classes,
        &mut stats.result.references,
        &mut stats.result.diagnostics,
    );
    let proficiency = stats
        .result
        .values
        .get("proficiency.bonus")
        .map(|stat| stat.value);
    add_resource_grants(catalog, &mut resources, grants, proficiency);
    class_recovery::add_bardic_inspiration(
        catalog,
        &mut resources,
        grants,
        stats.ability_modifier("cha"),
    );
    add_hit_dice(&mut resources, classes);
    stats.add_resources(resources);
    let remaining_keys: Vec<_> = stats
        .modifiers
        .keys()
        .map(|key| (*key).to_owned())
        .collect();
    for key in remaining_keys {
        if key.starts_with("ability.") || key == "hp.maximum" || key == "armor.class" {
            continue;
        }
        stats.insert(key, DerivedValue::new(0.0, None));
    }
    stats.result
}

pub(super) fn hit_die(class: &CatalogEntry) -> Option<u8> {
    match class.data["hitDie"].as_str()? {
        "d4" => Some(4),
        "d6" => Some(6),
        "d8" => Some(8),
        "d10" => Some(10),
        "d12" => Some(12),
        "d20" => Some(20),
        _ => None,
    }
}

impl Statistics<'_> {
    fn add_hit_points(&mut self, classes: &[ClassStatsInput<'_>]) {
        for (&level, &roll) in &self.input.hp_rolls {
            let class = level
                .checked_sub(1)
                .and_then(|index| classes.get(usize::from(index)));
            let die = class.and_then(|step| hit_die(step.class));
            if level < 2 || die.is_none_or(|die| roll == 0 || roll > die) {
                self.result.diagnostics.push(Diagnostic::new(
                    format!("/hpRolls/{level}"),
                    "invalid_hit_point_roll",
                    "Per un livello raggiunto dopo il primo, inserisci un tiro da 1 al massimo del Dado Vita di classe.",
                ));
            }
        }
        let Some(constitution) = self.ability_modifier("con") else {
            return;
        };
        if classes.is_empty() || classes.iter().any(|step| hit_die(step.class).is_none()) {
            return;
        }
        let mut hp = DerivedValue::new(0.0, Some("hp"));
        for (index, step) in classes.iter().enumerate() {
            let level = index as u8 + 1;
            let die = hit_die(step.class).expect("validated Hit Die");
            let (base, description) = if level == 1 {
                (
                    die,
                    "Massimo del Dado Vita al primo livello del personaggio",
                )
            } else if let Some(&roll) = self
                .input
                .hp_rolls
                .get(&level)
                .filter(|&&roll| (1..=die).contains(&roll))
            {
                (roll, "Tiro del Dado Vita registrato")
            } else {
                (die / 2 + 1, "Aumento fisso del Dado Vita")
            };
            let base = f64::from(base);
            hp.base += base;
            hp.value += base;
            hp.origin(Some(&step.class.reference), Some(level), base, description);
            hp.add(
                None,
                Some(level),
                constitution,
                "Modificatore di Costituzione",
            );
            if level > 1 && base + constitution < 1.0 {
                hp.add(
                    None,
                    Some(level),
                    1.0 - base - constitution,
                    "Aumento minimo di Punti Ferita",
                );
            }
        }
        self.insert("hp.maximum".to_owned(), hp);
    }
}

fn entry_kind(reference: &EntryRef) -> &str {
    reference.entry_id.split('.').next().unwrap_or_default()
}

fn equipped_entries<'a>(
    catalog: &'a Catalog<'_>,
    input: &BuilderInput,
    diagnostics: &mut Vec<Diagnostic>,
) -> Vec<&'a CatalogEntry> {
    let mut entries = BTreeMap::new();
    for (index, reference) in input.equipped.iter().enumerate() {
        match catalog.get(reference) {
            Some(entry)
                if matches!(
                    entry_kind(reference),
                    "armor" | "shield" | "item" | "equipment" | "magic-item" | "weapon"
                ) =>
            {
                entries.insert(reference, entry);
            }
            _ => diagnostics.push(Diagnostic::new(
                format!("/equipped/{index}"),
                "invalid_equipped_entry",
                "Gli oggetti equipaggiati devono essere disponibili alla revisione selezionata.",
            )),
        }
    }
    let entries: Vec<_> = entries.into_values().collect();
    for kind in ["armor", "shield"] {
        if entries
            .iter()
            .filter(|entry| entry_kind(&entry.reference) == kind)
            .count()
            > 1
        {
            diagnostics.push(Diagnostic::new(
                "/equipped",
                "conflicting_equipment",
                format!("Equipaggia un solo elemento di categoria {kind} per calcolare la Classe Armatura."),
            ));
        }
    }
    entries
}

#[derive(Clone, Copy)]
enum Movement<'a> {
    Rate(f64, &'a EntryRef),
    Linked(&'a str, &'a EntryRef),
}

impl Statistics<'_> {
    fn add_armor_and_movement(
        &mut self,
        species: Option<&CatalogEntry>,
        equipped: &[&CatalogEntry],
        catalog: &Catalog<'_>,
        grants: &[AppliedGrant],
        shield_allowed: bool,
    ) {
        let armor = equipped.iter().copied().find(|entry| {
            entry_kind(&entry.reference) == "armor" && entry.data["armorClass"].is_number()
        });
        let shield = equipped.iter().copied().find(|entry| {
            shield_allowed
                && entry_kind(&entry.reference) == "shield"
                && entry.data["armorBonus"].is_number()
        });
        if let Some(dexterity) = self.ability_modifier("dex") {
            let base = armor
                .and_then(|item| item.data["armorClass"].as_f64())
                .unwrap_or(10.0);
            let mut armor_class = DerivedValue::new(base, None);
            armor_class.origin(
                armor.map(|item| &item.reference),
                None,
                base,
                if armor.is_some() {
                    "Armatura equipaggiata"
                } else {
                    "Base senza armatura"
                },
            );
            let dexterity = match armor {
                Some(item) if item.data["category"].as_str() == Some("heavy") => 0.0,
                Some(item) => item.data["dexterityCap"]
                    .as_f64()
                    .map_or(dexterity, |cap| dexterity.min(cap)),
                None => dexterity,
            };
            armor_class.add(None, None, dexterity, "Modificatore di Destrezza");
            let shield_bonus = shield.and_then(|item| {
                item.data["armorBonus"]
                    .as_f64()
                    .map(|bonus| (&item.reference, bonus))
            });
            self.insert_with_bonus("armor.class".to_owned(), armor_class, shield_bonus);
        }

        let mut movement = BTreeMap::new();
        let mut alternatives = BTreeSet::new();
        for grant in grants {
            if let Benefit::Entry { entry, .. } = &grant.benefit
                && matches!(entry_kind(entry), "species" | "lineage")
                && let Some(entry) = catalog.get(entry)
            {
                alternatives.insert(&entry.reference);
            }
        }
        for entry in species.into_iter().chain(
            alternatives
                .into_iter()
                .filter_map(|reference| catalog.get(reference)),
        ) {
            for rate in entry.data["movement"].as_array().into_iter().flatten() {
                let Some(mode) = rate["mode"].as_str() else {
                    continue;
                };
                let rate = if let Some(feet) = rate["feet"].as_f64() {
                    Movement::Rate(feet, &entry.reference)
                } else if let Some(other) = rate["equals"].as_str() {
                    Movement::Linked(other, &entry.reference)
                } else {
                    continue;
                };
                movement.insert(mode, rate);
            }
        }
        let penalty = armor.filter(|item| {
            item.data["strengthRequired"]
                .as_f64()
                .zip(self.ability_value("str"))
                .is_some_and(|(required, strength)| strength < required)
        });
        for &mode in movement.keys() {
            self.add_movement(mode, &movement, penalty, &mut BTreeSet::new());
        }
    }

    fn add_movement(
        &mut self,
        mode: &str,
        movement: &BTreeMap<&str, Movement<'_>>,
        penalty: Option<&CatalogEntry>,
        visiting: &mut BTreeSet<String>,
    ) -> Option<f64> {
        let key = format!("movement.{mode}");
        if let Some(stat) = self.result.values.get(&key) {
            return Some(stat.value);
        }
        if !visiting.insert(mode.to_owned()) {
            return None;
        }
        let (base, source, description, independent) = match movement.get(mode) {
            Some(Movement::Rate(feet, source)) => (*feet, Some(*source), "Velocità base", true),
            Some(Movement::Linked(other, source)) => {
                let Some(value) = self.add_movement(other, movement, penalty, visiting) else {
                    self.result.diagnostics.push(Diagnostic::new(
                        format!("/statistics/{key}"),
                        "invalid_movement_dependency",
                        format!(
                            "Il movimento {mode} dipende da una velocità {other} che non può essere determinata."
                        ),
                    ));
                    visiting.remove(mode);
                    return None;
                };
                (value, Some(*source), "Velocità collegata", false)
            }
            None if self.modifiers.contains_key(key.as_str())
                || self.input.overrides.contains_key(&key) =>
            {
                (0.0, None, "Velocità base", true)
            }
            None => {
                visiting.remove(mode);
                return None;
            }
        };
        visiting.remove(mode);
        let mut stat = DerivedValue::new(base, Some("feet"));
        stat.origin(source, None, base, description);
        if independent && let Some(item) = penalty {
            stat.add(
                Some(&item.reference),
                None,
                -10.0,
                "Requisito di Forza dell’armatura equipaggiata",
            );
        }
        let value = self.insert(key.clone(), stat);
        if value < 0.0 {
            let stat = self.result.values.get_mut(&key).expect("inserted movement");
            stat.add(None, None, -value, "Velocità minima");
            return Some(0.0);
        }
        Some(value)
    }
}

fn grant_sources(grant: &AppliedGrant) -> impl Iterator<Item = &EntryRef> {
    std::iter::once(&grant.source).chain(grant.also_granted_by.iter().map(|origin| &origin.source))
}

fn proficiencies(
    classes: &[ClassStatsInput<'_>],
    grants: &[AppliedGrant],
    equivalents: &BTreeMap<EntryRef, EntryRef>,
) -> Vec<Proficiency> {
    let mut entries = BTreeMap::new();
    let mut masteries = BTreeMap::<_, BTreeSet<_>>::new();
    let canonical = |entry| equivalents.get(entry).unwrap_or(entry);
    for grant in grants {
        match &grant.benefit {
            Benefit::Proficiency { entry } => {
                entries.insert(
                    canonical(entry),
                    (
                        entry,
                        grant_sources(grant).cloned().collect::<BTreeSet<_>>(),
                    ),
                );
            }
            Benefit::Expertise { entry } => {
                masteries
                    .entry(canonical(entry))
                    .or_default()
                    .extend(grant_sources(grant).cloned());
            }
            _ => {}
        }
    }
    let mut entries: Vec<_> = entries
        .into_iter()
        .map(|(identity, (entry, sources))| Proficiency {
            key: entry.entry_id.clone(),
            entry: Some(entry.clone()),
            sources: sources.into_iter().collect(),
            expertise_sources: masteries
                .remove(identity)
                .unwrap_or_default()
                .into_iter()
                .collect(),
        })
        .collect();
    if let Some(first) = classes.first() {
        for ability in first.class.data["savingThrows"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
        {
            entries.push(Proficiency {
                key: format!("saving-throw.{ability}"),
                entry: None,
                sources: vec![first.class.reference.clone()],
                expertise_sources: Vec::new(),
            });
        }
    }
    entries.sort_by(|left, right| left.key.cmp(&right.key).then(left.entry.cmp(&right.entry)));
    entries.dedup();
    entries
}

fn weapon_masteries(grants: &[AppliedGrant]) -> Vec<WeaponMastery> {
    let mut result: Vec<_> = grants
        .iter()
        .filter_map(|grant| {
            let Benefit::WeaponMastery { entry, mastery } = &grant.benefit else {
                return None;
            };
            let sources = grant_sources(grant).cloned().collect::<BTreeSet<_>>();
            Some(WeaponMastery {
                entry: entry.clone(),
                mastery: mastery.clone(),
                sources: sources.into_iter().collect(),
            })
        })
        .collect();
    result.sort_by(|left, right| left.entry.cmp(&right.entry));
    result
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum ResourceRole {
    General,
    ChoiceCapacity,
    SpellSlot(u8),
    PactCount,
    PactLevel,
}

const SLOTS: [[u64; 9]; 21] = [
    [0, 0, 0, 0, 0, 0, 0, 0, 0],
    [2, 0, 0, 0, 0, 0, 0, 0, 0],
    [3, 0, 0, 0, 0, 0, 0, 0, 0],
    [4, 2, 0, 0, 0, 0, 0, 0, 0],
    [4, 3, 0, 0, 0, 0, 0, 0, 0],
    [4, 3, 2, 0, 0, 0, 0, 0, 0],
    [4, 3, 3, 0, 0, 0, 0, 0, 0],
    [4, 3, 3, 1, 0, 0, 0, 0, 0],
    [4, 3, 3, 2, 0, 0, 0, 0, 0],
    [4, 3, 3, 3, 1, 0, 0, 0, 0],
    [4, 3, 3, 3, 2, 0, 0, 0, 0],
    [4, 3, 3, 3, 2, 1, 0, 0, 0],
    [4, 3, 3, 3, 2, 1, 0, 0, 0],
    [4, 3, 3, 3, 2, 1, 1, 0, 0],
    [4, 3, 3, 3, 2, 1, 1, 0, 0],
    [4, 3, 3, 3, 2, 1, 1, 1, 0],
    [4, 3, 3, 3, 2, 1, 1, 1, 0],
    [4, 3, 3, 3, 2, 1, 1, 1, 1],
    [4, 3, 3, 3, 3, 1, 1, 1, 1],
    [4, 3, 3, 3, 3, 2, 1, 1, 1],
    [4, 3, 3, 3, 3, 2, 2, 1, 1],
];

fn spellcasting_weight(owner: &CatalogEntry, level: u8) -> Option<usize> {
    if let Some(contribution) = owner.data.pointer("/spellcasting/contribution") {
        let divisor = u8::try_from(contribution["divisor"].as_u64()?).ok()?;
        let whole = level.checked_div(divisor)?;
        return match contribution["rounding"].as_str()? {
            "up" => Some(usize::from(level.div_ceil(divisor))),
            "down" => Some(usize::from(whole)),
            _ => None,
        };
    }
    let (kind, id) = owner.reference.entry_id.split_once('.')?;
    let (namespace, id) = id.split_once('.')?;
    if owner.reference.pack_id.strip_prefix("official.") != Some(namespace) {
        return None;
    }
    let weight = match (kind, namespace, id) {
        ("class", "phb-2014" | "phb-2024", "bard" | "cleric" | "druid" | "sorcerer" | "wizard") => {
            level
        }
        ("class", "phb-2024", "paladin" | "ranger")
        | ("class", "forge-of-the-artificer" | "tasha", "artificer") => level.div_ceil(2),
        ("class", "phb-2014", "paladin" | "ranger") => level / 2,
        ("subclass", "phb-2014", "fighter-phb-eldritch-knight" | "rogue-phb-arcane-trickster")
        | (
            "subclass",
            "phb-2024",
            "fighter-xphb-eldritch-knight" | "rogue-xphb-arcane-trickster",
        ) => level / 3,
        _ => return None,
    };
    Some(usize::from(weight))
}

struct ResourceCandidate<'a> {
    entry: &'a CatalogEntry,
    progression: Option<&'a EntryRef>,
    role: ResourceRole,
    maximum: u64,
}

fn declared_resources(owner: &CatalogEntry, level: u8) -> BTreeMap<&str, ResourceRole> {
    let mut targets = BTreeMap::new();
    for record in owner.data["levels"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|record| {
            record["level"]
                .as_u64()
                .is_some_and(|step| step <= u64::from(level))
        })
    {
        for target in record["resources"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|reference| reference["target"].as_str())
        {
            targets.insert(target, ResourceRole::General);
        }
    }
    let spellcasting = &owner.data["spellcasting"];
    for key in ["cantrips", "known", "prepared", "spellbook"] {
        if let Some(target) = spellcasting[key]["target"].as_str() {
            targets.insert(target, ResourceRole::ChoiceCapacity);
        }
    }
    for slot in spellcasting["slots"].as_array().into_iter().flatten() {
        if let Some(level @ 1..=9) = slot["level"].as_u64()
            && let Some(target) = slot["progression"]["target"].as_str()
        {
            targets.insert(target, ResourceRole::SpellSlot(level as u8));
        }
    }
    for (key, role) in [
        ("count", ResourceRole::PactCount),
        ("level", ResourceRole::PactLevel),
    ] {
        if let Some(target) = spellcasting["pact"][key]["target"].as_str() {
            targets.insert(target, role);
        }
    }
    targets
}

/// The v1 converter encoded numeric spellcasting columns as resource units.
/// Use that convention only for those exact declarative columns when role metadata is absent.
fn resource_role(owner: &CatalogEntry, entry: &CatalogEntry) -> ResourceRole {
    match entry.data["unit"].as_str() {
        Some(
            "Cantrips" | "Cantrips Known" | "Infused Items" | "Infusions Known" | "Invocations"
            | "Invocations Known" | "Prepared Spells" | "Spells Known" | "Spells Prepared"
            | "Weapon Mastery",
        ) if owner.reference.pack_id.starts_with("official.") => ResourceRole::ChoiceCapacity,
        Some("Spell Slots") if owner.reference.entry_id.rsplit('.').next() == Some("warlock") => {
            ResourceRole::PactCount
        }
        Some("Slot Level") if owner.reference.entry_id.rsplit('.').next() == Some("warlock") => {
            ResourceRole::PactLevel
        }
        Some(unit) if let Some(label) = unit.strip_suffix(" Spell Slots") => {
            let digits = ["st", "nd", "rd", "th"]
                .iter()
                .find_map(|suffix| label.strip_suffix(suffix))
                .unwrap_or(label);
            match digits.parse::<u8>() {
                Ok(level @ 1..=9) => ResourceRole::SpellSlot(level),
                _ => ResourceRole::General,
            }
        }
        _ => ResourceRole::General,
    }
}

pub(super) fn has_casting_feature(
    catalog: &Catalog<'_>,
    owner: &CatalogEntry,
    level: u8,
    feature: CastingFeature,
) -> bool {
    let legacy = owner.reference.pack_id.starts_with("official.")
        && owner.data.get("spellcasting").is_none();
    let mut references = BTreeSet::new();
    let mut diagnostics = Vec::new();
    let is_relevant = |role| match (feature, role) {
        (CastingFeature::Spellcasting, ResourceRole::SpellSlot(_))
        | (CastingFeature::PactMagic, ResourceRole::PactCount | ResourceRole::PactLevel) => true,
        (_, ResourceRole::General) => legacy,
        _ => false,
    };
    let mut candidates = declared_resources(owner, level)
        .into_iter()
        .filter(|&(_, role)| is_relevant(role))
        .filter_map(|(id, role)| {
            resource_candidate(
                catalog,
                owner,
                id,
                level,
                role,
                &mut references,
                &mut diagnostics,
            )
        });
    match feature {
        CastingFeature::Spellcasting => {
            candidates.any(|row| matches!(row.role, ResourceRole::SpellSlot(_)) && row.maximum > 0)
        }
        CastingFeature::PactMagic => {
            let mut has_count = false;
            let mut has_level = false;
            for row in candidates {
                has_count |= row.role == ResourceRole::PactCount && row.maximum > 0;
                has_level |= row.role == ResourceRole::PactLevel && (1..=9).contains(&row.maximum);
            }
            has_count && has_level
        }
    }
}

fn resource_candidate<'a>(
    catalog: &'a Catalog<'_>,
    owner: &CatalogEntry,
    target: &str,
    level: u8,
    role: ResourceRole,
    references: &mut BTreeSet<EntryRef>,
    diagnostics: &mut Vec<Diagnostic>,
) -> Option<ResourceCandidate<'a>> {
    let entry = catalog.target(&owner.reference, target);
    references.extend(entry.map(|entry| entry.reference.clone()));
    let result = match entry.map(|entry| (entry_kind(&entry.reference), entry)) {
        Some(("progression", progression)) => {
            let next = progression.data["resource"]["target"]
                .as_str()
                .and_then(|target| catalog.target(&progression.reference, target));
            if let Some(entry) = next.filter(|entry| entry_kind(&entry.reference) == "resource") {
                references.insert(entry.reference.clone());
                let maximum = progression.data["levels"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|record| {
                        let step = record["level"].as_u64()?;
                        let maximum = record["maximum"].as_u64()?;
                        (step <= u64::from(level)).then_some((step, maximum))
                    })
                    .max()
                    .map(|(_, maximum)| maximum);
                return maximum.map(|maximum| ResourceCandidate {
                    entry,
                    progression: Some(&progression.reference),
                    maximum,
                    role: if role == ResourceRole::General {
                        resource_role(owner, entry)
                    } else {
                        role
                    },
                });
            }
            None
        }
        Some(("resource", entry)) => {
            return entry.data["maximum"]
                .as_u64()
                .map(|maximum| ResourceCandidate {
                    entry,
                    progression: None,
                    maximum,
                    role: if role == ResourceRole::General {
                        resource_role(owner, entry)
                    } else {
                        role
                    },
                });
        }
        _ => None,
    };
    if result.is_none() {
        diagnostics.push(Diagnostic::new(
            "/classes",
            "unresolved_resource_progression",
            "Una risorsa di classe non è disponibile alla revisione autorizzata.",
        ));
    }
    result
}

fn insert_maximum(resources: &mut BTreeMap<String, DerivedResource>, resource: DerivedResource) {
    match resources.entry(resource.key.clone()) {
        std::collections::btree_map::Entry::Vacant(slot) => {
            slot.insert(resource);
        }
        std::collections::btree_map::Entry::Occupied(mut slot) => {
            let previous = slot.get_mut();
            previous.sources.extend(resource.sources);
            previous.sources.sort();
            previous.sources.dedup();
            previous.maximum = previous.maximum.max(resource.maximum);
        }
    }
}

fn string_field(data: &Value, field: &str) -> Option<String> {
    data[field].as_str().map(str::to_owned)
}

fn resource_definition(
    key: String,
    entry: Option<&CatalogEntry>,
    maximum: u64,
    sources: Vec<EntryRef>,
) -> DerivedResource {
    DerivedResource {
        key,
        entry: entry.map(|entry| entry.reference.clone()),
        maximum,
        spell_level: None,
        sources,
        recovery: entry.and_then(|entry| string_field(&entry.data, "recovery")),
        unit: entry.and_then(|entry| string_field(&entry.data, "unit")),
    }
}

fn casting_pool(
    key: String,
    spell_level: u8,
    maximum: u64,
    recovery: &str,
    entry: Option<&CatalogEntry>,
    sources: Vec<EntryRef>,
) -> DerivedResource {
    let mut pool = resource_definition(key, entry, maximum, sources);
    pool.spell_level = Some(spell_level);
    pool.recovery.get_or_insert_with(|| recovery.to_owned());
    pool.unit = Some("slots".to_owned());
    pool
}

fn class_resources(
    catalog: &Catalog<'_>,
    classes: &[ClassStatsInput<'_>],
    references: &mut BTreeSet<EntryRef>,
    diagnostics: &mut Vec<Diagnostic>,
) -> BTreeMap<String, DerivedResource> {
    let mut latest = BTreeMap::new();
    for step in classes {
        latest.insert(&step.class.reference, (step.class, step.class_level));
        if let Some(subclass) = step.subclass {
            latest.insert(&subclass.reference, (subclass, step.class_level));
        }
    }

    let mut resources = BTreeMap::new();
    let mut spellcasters = Vec::new();
    for (owner, class_level) in latest.into_values() {
        references.extend(
            super::dynamic_choices::class_progressions(catalog, owner)
                .into_iter()
                .cloned(),
        );
        let mut common = BTreeMap::new();
        let mut pact_count = None;
        let mut pact_level = None;
        for (target, role) in declared_resources(owner, class_level) {
            if role == ResourceRole::ChoiceCapacity {
                continue;
            }
            let Some(resource) = resource_candidate(
                catalog,
                owner,
                target,
                class_level,
                role,
                references,
                diagnostics,
            ) else {
                continue;
            };
            let sources = || {
                let mut sources = vec![owner.reference.clone(), resource.entry.reference.clone()];
                sources.extend(resource.progression.cloned());
                sources.sort();
                sources.dedup();
                sources
            };
            match resource.role {
                ResourceRole::General => {
                    let value = resource_definition(
                        resource.entry.reference.entry_id.clone(),
                        Some(resource.entry),
                        resource.maximum,
                        sources(),
                    );
                    insert_maximum(&mut resources, value);
                }
                ResourceRole::SpellSlot(level) if resource.maximum > 0 => {
                    let slot = common
                        .entry(level)
                        .or_insert((resource.entry, 0, BTreeSet::new()));
                    if resource.maximum > slot.1 {
                        slot.0 = resource.entry;
                        slot.1 = resource.maximum;
                    }
                    slot.2.extend(sources());
                }
                ResourceRole::PactCount
                    if pact_count
                        .as_ref()
                        .is_none_or(|(count, _, _)| resource.maximum > *count) =>
                {
                    pact_count = Some((resource.maximum, resource.entry, sources()));
                }
                ResourceRole::PactLevel
                    if pact_level
                        .as_ref()
                        .is_none_or(|(level, _)| resource.maximum > *level) =>
                {
                    pact_level = Some((resource.maximum, sources()));
                }
                _ => {}
            }
        }
        if let Some((count, entry, mut sources)) = pact_count.filter(|(count, _, _)| *count > 0) {
            match pact_level {
                Some((level @ 1..=9, level_sources)) => {
                    sources.extend(level_sources);
                    sources.sort();
                    sources.dedup();
                    let slot = casting_pool(
                        "pact-magic.slots".to_owned(),
                        level as u8,
                        count,
                        "short-rest",
                        Some(entry),
                        sources,
                    );
                    insert_maximum(&mut resources, slot);
                }
                _ => diagnostics.push(Diagnostic::new(
                    "/classes",
                    "invalid_pact_slot_level",
                    "Il Patto Magico indica un numero di slot senza un livello di incantesimo valido.",
                )),
            }
        }
        if !common.is_empty() {
            spellcasters.push((owner, spellcasting_weight(owner, class_level), common));
        }
    }

    let combined = spellcasters.len() > 1;
    let qualifying_level = spellcasters
        .iter()
        .map(|(_, weight, _)| weight)
        .try_fold(0, |sum, weight| weight.map(|weight| sum + weight));
    if combined && let Some(row) = qualifying_level.and_then(|level| SLOTS.get(level)) {
        let mut sources = BTreeSet::new();
        for (_, _, slots) in spellcasters {
            for (_, _, slot_sources) in slots.into_values() {
                sources.extend(slot_sources);
            }
        }
        let sources: Vec<_> = sources.into_iter().collect();
        for (index, &maximum) in row.iter().enumerate().filter(|(_, maximum)| **maximum > 0) {
            let level = index as u8 + 1;
            let slot = casting_pool(
                format!("spell-slots.{level}"),
                level,
                maximum,
                "long-rest",
                None,
                sources.clone(),
            );
            resources.insert(slot.key.clone(), slot);
        }
    } else {
        if combined {
            diagnostics.push(Diagnostic::new(
                "/classes",
                "missing_multiclass_spellcasting_rule",
                "Per una classe con Incantesimi manca il contributo alla tabella degli slot condivisi.",
            ));
        }
        for (owner, _, slots) in spellcasters {
            for (level, (entry, maximum, sources)) in slots {
                let key = if combined {
                    format!("spell-slots.{}.{level}", owner.reference.entry_id)
                } else {
                    format!("spell-slots.{level}")
                };
                let slot = casting_pool(
                    key,
                    level,
                    maximum,
                    "long-rest",
                    Some(entry),
                    sources.into_iter().collect(),
                );
                resources.insert(slot.key.clone(), slot);
            }
        }
    }
    resources
}

fn add_resource_grants(
    catalog: &Catalog<'_>,
    resources: &mut BTreeMap<String, DerivedResource>,
    grants: &[AppliedGrant],
    proficiency: Option<f64>,
) {
    for grant in grants {
        if let Benefit::Resource { entry, amount } = &grant.benefit
            && let Some(resource) = catalog.get(entry)
        {
            let key = resources
                .values()
                .find(|resource| resource.entry.as_ref() == Some(entry))
                .map_or_else(|| entry.entry_id.clone(), |resource| resource.key.clone());
            let value = resources.entry(key).or_insert_with(|| {
                resource_definition(
                    entry.entry_id.clone(),
                    Some(resource),
                    0,
                    vec![entry.clone()],
                )
            });
            if resource.data["maximumByProficiency"] == true {
                let multiplier = resource.data["proficiencyMultiplier"]
                    .as_u64()
                    .filter(|value| (1..=10).contains(value))
                    .unwrap_or(1);
                if let Some(bonus) = proficiency.filter(|bonus| {
                    *bonus >= 0.0 && bonus.fract() == 0.0 && *bonus < u64::MAX as f64
                }) {
                    value.maximum = (bonus as u64).saturating_mul(multiplier);
                }
            } else {
                value.maximum = value.maximum.saturating_add(*amount);
            }
            value.sources.push(grant.source.clone());
            value.sources.sort();
            value.sources.dedup();
        }
    }
}

fn add_hit_dice(
    resources: &mut BTreeMap<String, DerivedResource>,
    classes: &[ClassStatsInput<'_>],
) {
    for step in classes {
        if let Some(die) = hit_die(step.class) {
            let key = format!("hit-dice.d{die}");
            let pool = resources.entry(key.clone()).or_insert_with(|| {
                let mut resource = resource_definition(key, None, 0, Vec::new());
                resource.unit = Some(format!("d{die}"));
                resource
            });
            pool.maximum += 1;
            if !pool.sources.contains(&step.class.reference) {
                pool.sources.push(step.class.reference.clone());
            }
        }
    }
}

impl Statistics<'_> {
    fn add_resources(&mut self, resources: BTreeMap<String, DerivedResource>) {
        for mut resource in resources.into_values() {
            let key = format!("{}.maximum", resource.key);
            let mut maximum = DerivedValue::new(resource.maximum as f64, resource.unit.as_deref());
            for source in &resource.sources {
                maximum.origin(
                    Some(source),
                    None,
                    resource.maximum as f64,
                    "Fonte del massimo della risorsa",
                );
            }
            let value = self.insert(key.clone(), maximum);
            if value >= 0.0 && value.fract() == 0.0 && value < u64::MAX as f64 {
                if value != resource.maximum as f64 {
                    resource.maximum = value as u64;
                }
            } else {
                self.result.diagnostics.push(Diagnostic::new(
                    format!("/statistics/{key}"),
                    "invalid_resource_maximum",
                    "Il massimo della risorsa deve essere un intero non negativo.",
                ));
            }
            self.result.resources.push(resource);
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    fn assignment(method: AbilityMethod, scores: [i32; 6]) -> AbilityAssignment {
        AbilityAssignment {
            method,
            scores: ABILITIES
                .into_iter()
                .zip(scores)
                .map(|(key, score)| (key.to_owned(), score))
                .collect(),
        }
    }

    #[test]
    fn physical_roll_totals_are_preserved_with_their_method() {
        let evaluation = evaluate_abilities(&assignment(
            AbilityMethod::PhysicalRolls,
            [14, 14, 3, 18, 12, 9],
        ));
        assert_eq!(evaluation.method, AbilityMethod::PhysicalRolls);
        assert_eq!(evaluation.scores["str"], 14);
        assert!(evaluation.diagnostics.is_empty());
        assert!(evaluation.point_buy.is_none());
    }

    #[test]
    fn standard_array_rejects_repeated_scores_and_point_buy_shows_costs() {
        let invalid = evaluate_abilities(&assignment(
            AbilityMethod::StandardArray,
            [15, 14, 13, 12, 10, 10],
        ));
        assert_eq!(invalid.diagnostics[0].code, "invalid_standard_array");
        let valid = evaluate_abilities(&assignment(
            AbilityMethod::PointBuy,
            [15, 14, 13, 12, 10, 8],
        ));
        let costs = valid.point_buy.unwrap();
        assert_eq!(costs.costs["str"], 9);
        assert_eq!(costs.remaining, 0);
        assert!(valid.diagnostics.is_empty());
        let overspent = evaluate_abilities(&assignment(AbilityMethod::PointBuy, [15; 6]));
        assert_eq!(overspent.point_buy.unwrap().remaining, -27);
        assert_eq!(overspent.diagnostics[0].code, "point_buy_budget_exceeded");
    }

    #[test]
    fn ability_modifier_rounds_negative_values_down() {
        assert_eq!(ability_modifier(9), -1);
        assert_eq!(ability_modifier(13), 1);
    }

    fn catalog_entry(pack_id: &str, id: &str, data: Value) -> CatalogEntry {
        CatalogEntry {
            reference: EntryRef {
                pack_id: pack_id.to_owned(),
                pack_version: "1.0.0".to_owned(),
                entry_id: id.to_owned(),
                revision: 1,
            },
            kind: id.split('.').next().unwrap().to_owned(),
            name: id.to_owned(),
            edition: "system".into(),
            data,
            relations: Vec::new(),
            dependencies: BTreeMap::new(),
            homebrew: false,
            selectable: true,
            operational: Default::default(),
        }
    }

    #[test]
    fn stats_replay_keeps_stacking_provenance_and_changes_only_dependent_values() {
        use serde_json::json;

        let mut rows = vec![
            catalog_entry(
                "test",
                "class.test.first",
                json!({"hitDie": "d8", "savingThrows": ["con"]}),
            ),
            catalog_entry("test", "class.test.second", json!({"hitDie": "d6"})),
            catalog_entry(
                "test",
                "species.test.example",
                json!({"movement": [{"mode": "walk", "feet": 30}, {"mode": "climb", "equals": "walk"}]}),
            ),
            catalog_entry(
                "test",
                "armor.test.example",
                json!({"category": "heavy", "armorClass": 16, "dexterityCap": 0}),
            ),
            catalog_entry("test", "shield.test.example", json!({"armorBonus": 2})),
            catalog_entry("test", "skill.test.example", json!({})),
        ];
        let armor = rows[3].reference.clone();
        let shield = rows[4].reference.clone();
        let input = BuilderInput {
            equipped: vec![armor, shield.clone(), shield],
            hp_rolls: [(2, 5)].into(),
            overrides: [("armor.class".to_owned(), 19.0)].into(),
            ..BuilderInput::default()
        };
        let make_grant =
            |source: &CatalogEntry, operation: ModifierOperation, value| AppliedGrant {
                source: source.reference.clone(),
                level: 1,
                grant_path: None,
                also_granted_by: Vec::new(),
                benefit: Benefit::Modifier {
                    modifier: Modifier {
                        stat: "movement.walk".to_owned(),
                        operation,
                        value,
                        unit: None,
                        condition: None,
                    },
                },
            };
        let mut grants = vec![
            make_grant(&rows[2], ModifierOperation::Multiply, 2.0),
            make_grant(&rows[1], ModifierOperation::Add, 5.0),
            make_grant(&rows[0], ModifierOperation::Minimum, 80.0),
            AppliedGrant {
                source: rows[0].reference.clone(),
                level: 1,
                grant_path: None,
                also_granted_by: Vec::new(),
                benefit: Benefit::Proficiency {
                    entry: rows[5].reference.clone(),
                },
            },
        ];
        let calculate = |scores, rows: &[CatalogEntry], grants: &[AppliedGrant]| {
            let catalog = Catalog::new(rows);
            let classes = [
                ClassStatsInput {
                    class: &rows[0],
                    class_level: 1,
                    subclass: None,
                },
                ClassStatsInput {
                    class: &rows[1],
                    class_level: 1,
                    subclass: None,
                },
            ];
            let evaluation = evaluate_abilities(&assignment(AbilityMethod::PhysicalRolls, scores));
            derive_statistics(
                &catalog,
                &input,
                Some(&evaluation),
                ProgressionStatsInput {
                    classes: &classes,
                    baseline: 0,
                    armor_training: None,
                },
                Some(&rows[2]),
                grants,
                &BTreeMap::new(),
            )
        };
        let original = calculate([15, 8, 14, 12, 10, 9], &rows, &grants);
        assert!(original.diagnostics.is_empty());
        assert_eq!(original.values["hp.maximum"].base, 13.0);
        assert_eq!(original.values["hp.maximum"].value, 17.0);
        assert_eq!(original.values["armor.class"].base, 16.0);
        assert_eq!(original.values["armor.class"].contributions[1].amount, 0.0);
        assert_eq!(original.values["armor.class"].contributions[2].amount, 2.0);
        assert_eq!(original.values["armor.class"].override_value, Some(19.0));
        assert_eq!(original.values["movement.walk"].value, 80.0);
        assert_eq!(original.values["movement.climb"].value, 80.0);
        assert_eq!(original.values["proficiency.bonus"].value, 2.0);
        assert_eq!(original.proficiencies.len(), 2);
        assert_eq!(original.resources.len(), 2);
        grants.reverse();
        assert_eq!(calculate([15, 8, 14, 12, 10, 9], &rows, &grants), original);
        let changed = calculate([15, 8, 16, 12, 10, 9], &rows, &grants);
        assert_eq!(changed.values["hp.maximum"].value, 19.0);
        for (key, value) in original.values {
            if !matches!(
                key.as_str(),
                "ability.con" | "ability.con.modifier" | "hp.maximum"
            ) {
                assert_eq!(changed.values[&key], value, "{key}");
            }
        }
        rows[3].data["strengthRequired"] = json!(17);
        assert_eq!(
            calculate([15, 8, 16, 12, 10, 9], &rows, &[]).values["movement.climb"].value,
            20.0
        );
    }

    #[test]
    fn reported_abilities_apply_only_new_level_changes() {
        let source = catalog_entry("test", "feature.test.ability", serde_json::json!({})).reference;
        let input = BuilderInput {
            transcribed_scores: [("con".to_owned(), 15)].into(),
            ..BuilderInput::default()
        };
        let grants = [1, 4].map(|level| AppliedGrant {
            source: source.clone(),
            level,
            grant_path: None,
            also_granted_by: Vec::new(),
            benefit: Benefit::Modifier {
                modifier: Modifier {
                    stat: "ability.con".to_owned(),
                    operation: ModifierOperation::Add,
                    value: 1.0,
                    unit: None,
                    condition: None,
                },
            },
        });
        let stats = derive_statistics(
            &Catalog::new(&[]),
            &input,
            None,
            ProgressionStatsInput {
                classes: &[],
                baseline: 3,
                armor_training: None,
            },
            None,
            &grants,
            &BTreeMap::new(),
        );
        assert_eq!(stats.values["ability.con"].base, 15.0);
        assert_eq!(stats.values["ability.con"].value, 16.0);
        assert_eq!(
            stats.values["ability.con"].contributions[0].description,
            "Trascrizione"
        );
        assert_eq!(stats.values["ability.con.modifier"].value, 3.0);
    }

    #[test]
    fn bardic_inspiration_capacity_uses_qualified_grant_and_charisma() {
        for (pack, feature, wave_11_revision) in [
            (
                "official.phb-2014",
                "feature.phb-2014.classfeature-bard-phb-1-bardic-inspiration",
                13,
            ),
            (
                "official.phb-2024",
                "feature.phb-2024.classfeature-bard-xphb-1-bardic-inspiration",
                15,
            ),
        ] {
            for (version, revision) in [
                ("1.3.0", 3),
                ("1.6.0-alpha.11.consolidated.1", wave_11_revision),
            ] {
                let mut entry = catalog_entry(pack, feature, serde_json::json!({}));
                entry.reference.pack_version = version.into();
                entry.reference.revision = revision;
                let grant = AppliedGrant {
                    source: entry.reference.clone(),
                    level: 1,
                    grant_path: None,
                    also_granted_by: Vec::new(),
                    benefit: Benefit::Entry {
                        entry: entry.reference.clone(),
                        quantity: 1,
                    },
                };
                let rows = [entry];
                let catalog = Catalog::new(&rows);
                let evaluate = |charisma, grants| {
                    let abilities = evaluate_abilities(&assignment(
                        AbilityMethod::PhysicalRolls,
                        [10, 10, 10, 10, 10, charisma],
                    ));
                    derive_statistics(
                        &catalog,
                        &BuilderInput::default(),
                        Some(&abilities),
                        ProgressionStatsInput {
                            classes: &[],
                            baseline: 0,
                            armor_training: None,
                        },
                        None,
                        grants,
                        &BTreeMap::new(),
                    )
                };
                for (charisma, expected) in [(7, 1), (18, 4)] {
                    let stats = evaluate(charisma, std::slice::from_ref(&grant));
                    assert_eq!(stats.resources.len(), 1);
                    let resource = &stats.resources[0];
                    assert_eq!(resource.key, feature);
                    assert_eq!(resource.entry.as_ref(), Some(&rows[0].reference));
                    assert_eq!(resource.maximum, expected);
                }
                assert!(evaluate(18, &[]).resources.is_empty());
            }
        }
    }

    #[test]
    fn proficiency_based_resource_keeps_distinct_multipliers() {
        let entries = [1, 2].map(|multiplier| {
            let mut data = serde_json::json!({"maximumByProficiency":true});
            if multiplier != 1 {
                data["proficiencyMultiplier"] = serde_json::json!(multiplier);
            }
            catalog_entry(
                "demo.core",
                &format!("resource.demo.pool-{multiplier}"),
                data,
            )
        });
        let grants = entries.each_ref().map(|entry| AppliedGrant {
            source: entry.reference.clone(),
            level: 3,
            grant_path: None,
            also_granted_by: Vec::new(),
            benefit: Benefit::Resource {
                entry: entry.reference.clone(),
                amount: 1,
            },
        });
        let catalog = Catalog::new(&entries);
        let mut resources = BTreeMap::new();
        add_resource_grants(&catalog, &mut resources, &grants, Some(4.0));
        assert_eq!(resources["resource.demo.pool-1"].maximum, 4);
        assert_eq!(resources["resource.demo.pool-2"].maximum, 8);
    }

    #[test]
    fn multiclass_progressions_combine_spell_slots_but_keep_pact_magic_separate() {
        let rows = caster_catalog();
        let catalog = Catalog::new(&rows);
        let classes = [
            ClassStatsInput {
                class: &rows[0],
                class_level: 3,
                subclass: None,
            },
            ClassStatsInput {
                class: &rows[1],
                class_level: 3,
                subclass: None,
            },
            ClassStatsInput {
                class: &rows[2],
                class_level: 3,
                subclass: None,
            },
        ];
        let mut diagnostics = Vec::new();
        let mut references = BTreeSet::new();
        let resources = class_resources(&catalog, &classes, &mut references, &mut diagnostics);
        assert_eq!(references.len(), 8);
        assert!(diagnostics.is_empty());
        assert_eq!(resources["spell-slots.1"].maximum, 4);
        assert_eq!(resources["spell-slots.2"].maximum, 3);
        assert_eq!(resources["spell-slots.3"].maximum, 2);
        assert_eq!(resources["pact-magic.slots"].maximum, 2);
        assert_eq!(resources["pact-magic.slots"].spell_level, Some(2));
        assert_eq!(
            resources["pact-magic.slots"].recovery.as_deref(),
            Some("short-rest")
        );
        assert!(!resources.contains_key("spell-slots.4"));
    }

    fn caster_catalog() -> Vec<CatalogEntry> {
        use serde_json::json;
        let id = "official.phb-2024";
        let mut rows = vec![
            catalog_entry(
                id,
                "class.phb-2024.sorcerer",
                json!({"levels": [{"level": 1, "resources": [{"target": "progression.phb-2024.sorcerer-slots"}]}]}),
            ),
            catalog_entry(
                id,
                "class.phb-2024.ranger",
                json!({"levels": [], "spellcasting": {"contribution": {"divisor": 2, "rounding": "up"}, "slots": [{"level": 1, "progression": {"target": "progression.phb-2024.ranger-slots"}}]}}),
            ),
            catalog_entry(
                id,
                "class.phb-2024.warlock",
                json!({"levels": [{"level": 1, "resources": [{"target": "progression.phb-2024.warlock-slots"}, {"target": "progression.phb-2024.warlock-rank"}]}]}),
            ),
        ];
        for (name, unit, maximum) in [
            ("sorcerer-slots", "1 Spell Slots", 4),
            ("ranger-slots", "slots", 3),
            ("warlock-slots", "Spell Slots", 2),
            ("warlock-rank", "Slot Level", 2),
        ] {
            let resource_id = format!("resource.phb-2024.{name}");
            rows.push(catalog_entry(id, &format!("progression.phb-2024.{name}"), json!({"resource": {"target": resource_id}, "levels": [{"level": 1, "maximum": 1}, {"level": 3, "maximum": maximum}]})));
            rows.push(catalog_entry(id, &resource_id, json!({"unit": unit})));
        }
        rows
    }
}
