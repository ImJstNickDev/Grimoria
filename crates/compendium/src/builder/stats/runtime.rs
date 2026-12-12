use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use super::{
    ABILITIES, AppliedGrant, Benefit, Contribution, DerivedValue, EntryRef, ModifierOperation,
    Proficiency, ability_modifier, apply_stat_modifiers, sourced_modifiers, valid_ability,
};
use crate::hit_points::{Applicability, DamageType, Defense, DefenseKind};

const SKILLS: [(&str, &str); 18] = [
    ("acrobatics", "dex"),
    ("animal-handling", "wis"),
    ("arcana", "int"),
    ("athletics", "str"),
    ("deception", "cha"),
    ("history", "int"),
    ("insight", "wis"),
    ("intimidation", "cha"),
    ("investigation", "int"),
    ("medicine", "wis"),
    ("nature", "int"),
    ("perception", "wis"),
    ("performance", "cha"),
    ("persuasion", "cha"),
    ("religion", "int"),
    ("sleight-of-hand", "dex"),
    ("stealth", "dex"),
    ("survival", "wis"),
];

#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ProficiencyRank {
    None,
    Half,
    Proficient,
    Expertise,
}

impl ProficiencyRank {
    pub fn bonus(self, proficiency: f64) -> f64 {
        match self {
            Self::None => 0.0,
            Self::Half => (proficiency / 2.0).floor(),
            Self::Proficient => proficiency,
            Self::Expertise => 2.0 * proficiency,
        }
    }

    fn transcription_description(self) -> &'static str {
        match self {
            Self::None => "Trascrizione · Nessuna competenza",
            Self::Half => "Trascrizione · Mezza competenza",
            Self::Proficient => "Trascrizione · Competenza",
            Self::Expertise => "Trascrizione · Maestria",
        }
    }

    pub fn valid_for(self, key: &str) -> bool {
        if let Some(ability) = key.strip_prefix("saving-throw.") {
            ABILITIES.contains(&ability) && matches!(self, Self::None | Self::Proficient)
        } else {
            key.strip_prefix("skill.")
                .is_some_and(|key| SKILLS.iter().any(|(slug, _)| *slug == key))
        }
    }
}

#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeStatistics {
    pub values: BTreeMap<String, DerivedValue>,
    pub proficiency_ranks: BTreeMap<String, ProficiencyRank>,
    pub unverified_checks: BTreeSet<String>,
    pub defenses: Vec<QualifiedDefense>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QualifiedDefense {
    pub source: EntryRef,
    #[serde(flatten)]
    pub defense: Defense,
}

#[derive(Default)]
pub struct RuntimeSources<'a> {
    pub species: Option<&'a EntryRef>,
    pub lineage: Option<&'a EntryRef>,
    pub alternatives: &'a [String],
    pub size_source: Option<&'a EntryRef>,
    pub walk: Option<(f64, &'a EntryRef)>,
    pub first_class_saves: Option<(&'a EntryRef, &'a [String])>,
    pub equipped: &'a [EntryRef],
    pub selected_options: Option<&'a BTreeMap<String, Vec<String>>>,
    pub proficiency_records_incomplete: bool,
    pub transcribed_proficiencies: Option<(&'a BTreeMap<String, ProficiencyRank>, u8)>,
}

fn core_pack(source: &EntryRef) -> Option<&'static str> {
    if source.legacy_revision().is_none() {
        return None;
    }
    match source.pack_id.as_str() {
        "official.phb-2024" => Some("phb-2024"),
        "official.phb-2014" => Some("phb-2014"),
        "official.fizban" => Some("fizban"),
        "official.monsters-of-the-multiverse" => Some("monsters-of-the-multiverse"),
        _ => None,
    }
}

fn jack_of_all_trades(source: &EntryRef) -> bool {
    matches!(
        (
            core_pack(source),
            source.legacy_revision().unwrap_or_default(),
            source.entry_id.as_str()
        ),
        (
            Some("phb-2024"),
            3,
            "feature.phb-2024.classfeature-bard-xphb-2-jack-of-all-trades"
        ) | (
            Some("phb-2014"),
            3,
            "feature.phb-2014.classfeature-bard-phb-2-jack-of-all-trades"
        )
    )
}

fn alert_bonus(source: &EntryRef, proficiency: Option<f64>) -> Option<f64> {
    match (
        core_pack(source),
        source.legacy_revision().unwrap_or_default(),
        source.entry_id.as_str(),
    ) {
        (Some("phb-2024"), 1, "feat.phb-2024.alert") => proficiency,
        (Some("phb-2014"), 1, "feat.phb-2014.alert") => Some(5.0),
        _ => None,
    }
}

fn character_origins<'a>(
    grants: &'a [AppliedGrant],
    sources: &'a RuntimeSources<'a>,
) -> BTreeSet<&'a EntryRef> {
    grants
        .iter()
        .flat_map(|grant| {
            let entry = match &grant.benefit {
                Benefit::Entry { entry, .. }
                    if entry.entry_id.starts_with("feature.")
                        || entry.entry_id.starts_with("feat.")
                        || entry.entry_id.starts_with("trait.")
                        || entry.entry_id.starts_with("lineage.")
                        || entry.entry_id.starts_with("species.") =>
                {
                    Some(entry)
                }
                _ => None,
            };
            super::grant_sources(grant).chain(entry)
        })
        .chain(sources.species)
        .chain(sources.lineage)
        .chain(sources.equipped)
        .collect()
}

fn typed_resistances(source: &EntryRef) -> &'static [DamageType] {
    use DamageType::*;

    match (
        core_pack(source),
        source.legacy_revision().unwrap_or_default(),
        source.entry_id.as_str(),
    ) {
        (Some("phb-2024"), 1, "trait.phb-2024.aasimar-xphb-celestial-resistance")
        | (
            Some("monsters-of-the-multiverse"),
            1,
            "trait.monsters-of-the-multiverse.aasimar-mpmm-celestial-resistance",
        ) => return &[Necrotic, Radiant],
        (Some("phb-2024"), 1, "trait.phb-2024.dwarf-xphb-dwarven-resilience")
        | (Some("phb-2014"), 1, "trait.phb-2014.dwarf-phb-dwarven-resilience")
        | (Some("phb-2024"), 3, "lineage.phb-2024.tiefling-xphb-tiefling-abyssal-legacy") => {
            return &[Poison];
        }
        (Some("phb-2024"), 3, "lineage.phb-2024.tiefling-xphb-tiefling-chthonic-legacy") => {
            return &[Necrotic];
        }
        (Some("phb-2024"), 3, "lineage.phb-2024.tiefling-xphb-tiefling-infernal-legacy")
        | (Some("phb-2014"), 1, "trait.phb-2014.tiefling-phb-hellish-resistance") => {
            return &[Fire];
        }
        _ => {}
    }
    if source.legacy_revision() != Some(3) {
        return &[];
    }

    let id = source.entry_id.as_str();
    let ancestry = match core_pack(source) {
        Some("phb-2024") => id.strip_prefix("lineage.phb-2024.dragonborn-xphb-dragonborn-"),
        Some("phb-2014") => id.strip_prefix("lineage.phb-2014.dragonborn-phb-dragonborn-"),
        Some("fizban") => {
            if let Some(gem) = id.strip_prefix("lineage.fizban.dragonborn-gem-ftd-dragonborn-gem-")
            {
                return match gem {
                    "amethyst" => &[Force],
                    "crystal" => &[Radiant],
                    "emerald" => &[Psychic],
                    "sapphire" => &[Thunder],
                    "topaz" => &[Necrotic],
                    _ => &[],
                };
            }
            if let Some(chromatic) =
                id.strip_prefix("lineage.fizban.dragonborn-chromatic-ftd-dragonborn-chromatic-")
            {
                return match chromatic {
                    "black" => &[Acid],
                    "blue" => &[Lightning],
                    "green" => &[Poison],
                    "red" => &[Fire],
                    "white" => &[Cold],
                    _ => &[],
                };
            }
            return match id
                .strip_prefix("lineage.fizban.dragonborn-metallic-ftd-dragonborn-metallic-")
            {
                Some("brass" | "gold") => &[Fire],
                Some("bronze") => &[Lightning],
                Some("copper") => &[Acid],
                Some("silver") => &[Cold],
                _ => &[],
            };
        }
        _ => None,
    };
    match ancestry {
        Some("black" | "copper") => &[Acid],
        Some("blue" | "bronze") => &[Lightning],
        Some("brass" | "gold" | "red") => &[Fire],
        Some("green") => &[Poison],
        Some("silver" | "white") => &[Cold],
        _ => &[],
    }
}

fn declared_defense(grant: &AppliedGrant) -> Option<QualifiedDefense> {
    let Benefit::Modifier { modifier } = &grant.benefit else {
        return None;
    };
    if modifier.operation != ModifierOperation::Set
        || modifier.value != 1.0
        || modifier.unit.is_some()
        || modifier.condition.is_some()
    {
        return None;
    }
    let (kind, damage_type) = modifier.stat.strip_prefix("defense.")?.split_once('.')?;
    let kind = match kind {
        "resistance" => DefenseKind::Resistance,
        "immunity" => DefenseKind::Immunity,
        "vulnerability" => DefenseKind::Vulnerability,
        _ => return None,
    };
    let damage_type = if damage_type == "all" {
        None
    } else {
        Some(serde_json::from_value(serde_json::Value::String(damage_type.to_owned())).ok()?)
    };
    Some(QualifiedDefense {
        source: grant.source.clone(),
        defense: Defense {
            kind,
            damage_type,
            applicability: Applicability::Applies,
        },
    })
}

pub fn qualified_defenses(
    grants: &[AppliedGrant],
    sources: &RuntimeSources<'_>,
) -> Vec<QualifiedDefense> {
    let mut result: Vec<_> = grants.iter().filter_map(declared_defense).collect();
    for source in character_origins(grants, sources) {
        for &damage_type in typed_resistances(source) {
            let qualified = QualifiedDefense {
                source: source.clone(),
                defense: Defense {
                    kind: DefenseKind::Resistance,
                    damage_type: Some(damage_type),
                    applicability: Applicability::Applies,
                },
            };
            if !result.contains(&qualified) {
                result.push(qualified);
            }
        }
    }
    result
}

fn additional_save<'a>(
    ability: &str,
    origins: &BTreeSet<&'a EntryRef>,
    options: Option<&BTreeMap<String, Vec<String>>>,
) -> Option<&'a EntryRef> {
    let choice = ABILITIES.iter().position(|key| *key == ability)? + 1;
    let selected = format!("proficiency-{choice}");
    origins.iter().copied().find(|source| {
        if !matches!(
            (
                core_pack(source),
                source.legacy_revision().unwrap_or_default(),
                source.entry_id.as_str()
            ),
            (Some("phb-2024"), 2, "feat.phb-2024.resilient")
                | (Some("phb-2014"), 2, "feat.phb-2014.resilient")
        ) {
            return false;
        }
        let source_key = source.key();
        options.is_some_and(|options| {
            options.iter().any(|(key, values)| {
                key.split('/').next() == Some(source_key.as_str())
                    && key.ends_with("/savingthrowproficiencies-1")
                    && values.as_slice() == [selected.as_str()]
            })
        })
    })
}

pub(in crate::builder) fn skill_key(reference: &str) -> Option<&str> {
    let identity = reference.strip_prefix("skill.")?;
    let slug = identity.rsplit('.').next()?;
    Some(slug.strip_prefix("skill-").unwrap_or(slug))
}

fn transcribed_rank(sources: &RuntimeSources<'_>, key: &str) -> Option<(ProficiencyRank, u8)> {
    let (ranks, level) = sources.transcribed_proficiencies?;
    let rank = *ranks.get(key)?;
    rank.valid_for(key).then_some((rank, level))
}

fn apply_transcribed_rank(
    stat: &mut DerivedValue,
    rank: ProficiencyRank,
    level: u8,
    bonus: f64,
    later: Option<(ProficiencyRank, &EntryRef, &str)>,
) -> ProficiencyRank {
    let recorded = rank.bonus(bonus);
    stat.add(
        None,
        Some(level),
        recorded,
        rank.transcription_description(),
    );
    if let Some((gained, source, description)) = later.filter(|(gained, _, _)| *gained > rank) {
        stat.add(
            Some(source),
            None,
            gained.bonus(bonus) - recorded,
            description,
        );
        gained
    } else {
        rank
    }
}

fn later_skill_rank<'a>(
    grants: &'a [AppliedGrant],
    skill: &str,
    baseline: u8,
) -> Option<(ProficiencyRank, &'a EntryRef, &'static str)> {
    grants
        .iter()
        .filter(|grant| grant.level > baseline)
        .filter_map(|grant| {
            let (entry, rank, description) = match &grant.benefit {
                Benefit::Proficiency { entry } => {
                    (entry, ProficiencyRank::Proficient, "Competenza")
                }
                Benefit::Expertise { entry } => (entry, ProficiencyRank::Expertise, "Maestria"),
                _ => return None,
            };
            (skill_key(&entry.entry_id) == Some(skill)).then_some((
                rank,
                &grant.source,
                description,
            ))
        })
        .max_by_key(|(rank, _, _)| *rank)
}

fn insert_declared_value(
    runtime: &mut RuntimeStatistics,
    key: &str,
    base: DerivedValue,
    snapshot: &BTreeMap<String, DerivedValue>,
    modifiers: &[super::SourcedModifier<'_>],
) {
    let mut stat = base;
    let override_value = snapshot
        .get(key)
        .and_then(|value| value.override_value)
        .or_else(|| {
            let skill = skill_key(key)?;
            snapshot.iter().find_map(|(legacy, value)| {
                (skill_key(legacy) == Some(skill))
                    .then_some(value.override_value)
                    .flatten()
            })
        });
    apply_stat_modifiers(
        key,
        &mut stat,
        modifiers,
        None,
        override_value,
        &mut Vec::new(),
    );
    runtime.values.insert(key.to_owned(), stat);
}

fn passive_bonus(contributions: &[Contribution]) -> f64 {
    let has = |operation| {
        contributions
            .iter()
            .any(|change| change.applied && change.operation == operation)
    };
    match (
        has(ModifierOperation::Advantage),
        has(ModifierOperation::Disadvantage),
    ) {
        (true, false) => 5.0,
        (false, true) => -5.0,
        _ => 0.0,
    }
}

pub fn derive_runtime_statistics(
    snapshot: &BTreeMap<String, DerivedValue>,
    proficiencies: &[Proficiency],
    grants: &[AppliedGrant],
    transcribed_scores: &BTreeMap<String, i32>,
    level: Option<u8>,
    sources: &RuntimeSources<'_>,
) -> RuntimeStatistics {
    let mut runtime = RuntimeStatistics {
        values: snapshot.clone(),
        defenses: qualified_defenses(grants, sources),
        ..Default::default()
    };
    let origins = character_origins(grants, sources);
    let modifiers = sourced_modifiers(grants);
    let for_key = |key: &str| modifiers.get(key).map(Vec::as_slice).unwrap_or_default();

    for ability in ABILITIES {
        let ability_key = format!("ability.{ability}");
        let modifier_key = format!("{ability_key}.modifier");
        if let Some(&score) = transcribed_scores.get(ability) {
            runtime
                .values
                .entry(ability_key.clone())
                .or_insert_with(|| {
                    let mut value = DerivedValue::new(f64::from(score), None);
                    value.origin(None, None, f64::from(score), "Trascrizione");
                    value
                });
        }
        if let Some(score) = runtime
            .values
            .get(&ability_key)
            .and_then(|value| valid_ability(value.value))
        {
            runtime.values.entry(modifier_key).or_insert_with(|| {
                let base = f64::from(ability_modifier(score));
                let mut modifier = DerivedValue::new(base, None);
                modifier.origin(None, None, base, &ability_key);
                modifier
            });
        }
    }

    if let Some(level @ 1..=20) = level {
        runtime
            .values
            .entry("proficiency.bonus".to_owned())
            .or_insert_with(|| {
                let base = f64::from((level - 1) / 4 + 2);
                let mut value = DerivedValue::new(base, None);
                value.origin(None, Some(level), base, "Livello del personaggio");
                value
            });
    }
    let proficiency = runtime
        .values
        .get("proficiency.bonus")
        .map(|value| value.value);
    let jack = origins
        .iter()
        .copied()
        .find(|source| jack_of_all_trades(source));
    let ability_base = |ability: &str| format!("ability.{ability}.modifier");

    if let Some(dexterity) = runtime.values.get(&ability_base("dex")) {
        let mut initiative = DerivedValue::new(dexterity.value, None);
        initiative.origin(None, None, dexterity.value, "Modificatore di Destrezza");
        let alert = origins
            .iter()
            .find_map(|source| alert_bonus(source, proficiency).map(|bonus| (*source, bonus)));
        if let Some((source, bonus)) = alert {
            initiative.add(Some(source), None, bonus, "Allerta");
        }
        if let Some(source) = jack.filter(|source| {
            core_pack(source) == Some("phb-2014")
                && alert.is_none_or(|(source, _)| core_pack(source) != Some("phb-2024"))
        }) && let Some(bonus) = proficiency
        {
            initiative.add(
                Some(source),
                None,
                (bonus / 2.0).floor(),
                "Mezza competenza",
            );
        }
        if let Some(shield) = sources.equipped.iter().find(|source| {
            source.pack_id == "official.dmg"
                && source.legacy_revision() == Some(3)
                && source.entry_id == "magic-item.dmg.sentinel-shield"
        }) {
            initiative.contributions.push(Contribution {
                source: Some(shield.clone()),
                level: None,
                operation: ModifierOperation::Advantage,
                amount: 0.0,
                description: "Vantaggio all’iniziativa".to_owned(),
                applied: true,
            });
        }
        insert_declared_value(
            &mut runtime,
            "initiative",
            initiative,
            snapshot,
            for_key("initiative"),
        );
    }

    for (skill, ability) in SKILLS {
        let Some(modifier) = runtime.values.get(&ability_base(ability)) else {
            continue;
        };
        let matching = proficiencies
            .iter()
            .find(|row| skill_key(&row.key) == Some(skill));
        let mut stat = DerivedValue::new(modifier.value, None);
        stat.origin(None, None, modifier.value, &ability_base(ability));
        let key = format!("skill.{skill}");
        let transcribed = transcribed_rank(sources, &key);
        let mut rank = ProficiencyRank::None;
        if let Some(bonus) = proficiency {
            if let Some((recorded, level)) = transcribed {
                let later = later_skill_rank(grants, skill, level).or_else(|| {
                    let source = jack?;
                    grants
                        .iter()
                        .any(|grant| {
                            grant.level > level
                                && (grant.source == *source
                                    || matches!(&grant.benefit,
                            Benefit::Entry { entry, .. } if entry == source))
                        })
                        .then_some((ProficiencyRank::Half, source, "Mezza competenza"))
                });
                rank = apply_transcribed_rank(&mut stat, recorded, level, bonus, later);
            } else if let Some(known) = matching {
                stat.add(known.sources.first(), None, bonus, "Competenza");
                rank = ProficiencyRank::Proficient;
                if let Some(source) = known.expertise_sources.first() {
                    stat.add(Some(source), None, bonus, "Maestria");
                    rank = ProficiencyRank::Expertise;
                }
            } else if let Some(source) = jack {
                stat.add(
                    Some(source),
                    None,
                    (bonus / 2.0).floor(),
                    "Mezza competenza",
                );
                rank = ProficiencyRank::Half;
            }
        }
        let mut changes = for_key(&key).to_vec();
        // Content may target an edition-qualified skill reference.
        for (target, qualified) in &modifiers {
            if *target != key && skill_key(target) == Some(skill) {
                changes.extend(qualified.iter().cloned());
            }
        }
        insert_declared_value(&mut runtime, &key, stat, snapshot, &changes);
        if sources.proficiency_records_incomplete && transcribed.is_none() && matching.is_none() {
            runtime.unverified_checks.insert(key);
        } else {
            runtime.proficiency_ranks.insert(key, rank);
        }
    }
    for ability in ABILITIES {
        let Some(modifier) = runtime.values.get(&ability_base(ability)) else {
            continue;
        };
        let key = format!("saving-throw.{ability}");
        let mut save = DerivedValue::new(modifier.value, None);
        save.origin(None, None, modifier.value, &ability_base(ability));
        let gained = additional_save(ability, &origins, sources.selected_options);
        let source = proficiencies
            .iter()
            .find(|row| row.key == key)
            .and_then(|known| known.sources.first())
            .or_else(|| {
                sources
                    .first_class_saves
                    .filter(|(_, abilities)| abilities.iter().any(|save| save == ability))
                    .map(|(class, _)| class)
            })
            .or(gained);
        let transcribed = transcribed_rank(sources, &key);
        let mut rank = ProficiencyRank::None;
        if let Some(bonus) = proficiency {
            if let Some((recorded, level)) = transcribed {
                let later = gained
                    .filter(|source| {
                        grants
                            .iter()
                            .any(|grant| grant.level > level && grant.source == **source)
                    })
                    .map(|source| (ProficiencyRank::Proficient, source, "Competenza"));
                rank = apply_transcribed_rank(&mut save, recorded, level, bonus, later);
            } else if let Some(source) = source {
                save.add(Some(source), None, bonus, "Competenza");
                rank = ProficiencyRank::Proficient;
            }
        }
        insert_declared_value(&mut runtime, &key, save, snapshot, for_key(&key));
        if sources.proficiency_records_incomplete && transcribed.is_none() && source.is_none() {
            runtime.unverified_checks.insert(key);
        } else {
            runtime.proficiency_ranks.insert(key, rank);
        }
    }

    if let Some(perception) = runtime.values.get("skill.perception") {
        let unknown_perception = runtime.unverified_checks.contains("skill.perception")
            && perception.override_value.is_none();
        let mut passive = DerivedValue::new(10.0, None);
        passive.add(None, None, perception.value, "Bonus di Percezione");
        let bonus = passive_bonus(&perception.contributions);
        if bonus != 0.0 {
            passive.add(
                None,
                None,
                bonus,
                if bonus > 0.0 {
                    "Vantaggio"
                } else {
                    "Svantaggio"
                },
            );
        }
        insert_declared_value(
            &mut runtime,
            "perception.passive",
            passive,
            snapshot,
            for_key("perception.passive"),
        );
        if unknown_perception
            && runtime.values["perception.passive"]
                .override_value
                .is_none()
        {
            runtime
                .unverified_checks
                .insert("perception.passive".to_owned());
        }
    }
    if snapshot.get("movement.walk").is_none_or(|speed| {
        !speed
            .contributions
            .iter()
            .any(|change| change.source.is_some() && change.operation == ModifierOperation::Set)
    }) && let Some((feet, source)) = sources.walk
    {
        let mut walk = DerivedValue::new(feet, Some("feet"));
        walk.origin(Some(source), None, feet, "Velocità base");
        insert_declared_value(
            &mut runtime,
            "movement.walk",
            walk,
            snapshot,
            for_key("movement.walk"),
        );
    }
    if let [size] = sources.alternatives
        && let Some(index) = ["tiny", "small", "medium", "large", "huge", "gargantuan"]
            .iter()
            .position(|key| key == size)
    {
        let mut stat = DerivedValue::new(index as f64, Some("size-category"));
        stat.origin(
            sources.size_source,
            None,
            index as f64,
            "Taglia della specie o del lignaggio",
        );
        insert_declared_value(&mut runtime, "size", stat, snapshot, for_key("size"));
    }
    runtime
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::{
        builder::{Modifier, Prerequisite},
        hit_points::{Action, DamageBasis, DamagePart, HitPoints, Mode, resolve},
    };

    fn source(pack_id: &str, entry: &str, revision: i32) -> EntryRef {
        EntryRef {
            pack_id: pack_id.into(),
            pack_version: "1.3.0".into(),
            entry_id: entry.into(),
            revision,
        }
    }

    fn scores() -> BTreeMap<String, i32> {
        ABILITIES
            .into_iter()
            .zip([10, 14, 14, 12, 18, 8])
            .map(|(key, score)| (key.to_owned(), score))
            .collect()
    }

    fn rule(source: EntryRef) -> AppliedGrant {
        AppliedGrant {
            source,
            level: 2,
            grant_path: None,
            benefit: Benefit::Rule {
                description: "Test sintetico".into(),
            },
            also_granted_by: Vec::new(),
        }
    }

    #[test]
    fn consolidated_dwarven_resilience_retains_the_exact_source() {
        for (pack, entry) in [
            (
                "official.phb-2014",
                "trait.phb-2014.dwarf-phb-dwarven-resilience",
            ),
            (
                "official.phb-2024",
                "trait.phb-2024.dwarf-xphb-dwarven-resilience",
            ),
        ] {
            let exact = EntryRef {
                pack_version: "1.6.0-alpha.10.consolidated.1".into(),
                ..source(pack, entry, 1)
            };
            let unqualified = EntryRef {
                pack_version: "1.6.0-alpha.10.consolidated.2".into(),
                ..exact.clone()
            };
            let grants = [rule(exact.clone()), rule(unqualified)];
            let defenses = qualified_defenses(&grants, &RuntimeSources::default());
            assert_eq!(defenses.len(), 1);
            assert_eq!(defenses[0].source, exact);
            assert_eq!(defenses[0].defense.kind, DefenseKind::Resistance);
            assert_eq!(defenses[0].defense.damage_type, Some(DamageType::Poison));
        }
    }

    fn change(
        source: EntryRef,
        stat: &str,
        operation: ModifierOperation,
        value: f64,
    ) -> AppliedGrant {
        AppliedGrant {
            benefit: Benefit::Modifier {
                modifier: Modifier {
                    stat: stat.into(),
                    operation,
                    value,
                    unit: None,
                    condition: None,
                },
            },
            ..rule(source)
        }
    }

    #[test]
    fn runtime_build_derives_all_checks_from_guided_or_transcribed_scores() {
        let class = source("test", "class.test.skirmisher", 1);
        let mastery = source("test", "feature.test.perceptive", 1);
        let proficiencies = [
            Proficiency {
                key: "skill.phb-2024.skill-perception".into(),
                entry: None,
                sources: vec![class.clone()],
                expertise_sources: vec![mastery.clone()],
            },
            Proficiency {
                key: "skill.phb-2014.skill-nature".into(),
                entry: None,
                sources: vec![class.clone()],
                expertise_sources: Vec::new(),
            },
        ];
        let class_saves = ["int".to_owned(), "wis".to_owned()];
        let sources = RuntimeSources {
            first_class_saves: Some((&class, &class_saves)),
            ..Default::default()
        };
        let guided_values: BTreeMap<_, _> = scores()
            .into_iter()
            .map(|(key, value)| {
                (
                    format!("ability.{key}"),
                    DerivedValue::new(f64::from(value), None),
                )
            })
            .collect();
        for (snapshot, transcription) in [
            (&BTreeMap::new(), &scores()),
            (&guided_values, &BTreeMap::new()),
        ] {
            let stats = derive_runtime_statistics(
                snapshot,
                &proficiencies,
                &[],
                transcription,
                Some(5),
                &sources,
            );
            assert_eq!(stats.proficiency_ranks.len(), 24);
            assert_eq!(stats.values["initiative"].value, 2.0);
            assert_eq!(stats.values["proficiency.bonus"].value, 3.0);
            assert_eq!(stats.values["skill.acrobatics"].value, 2.0);
            assert_eq!(stats.values["skill.nature"].value, 4.0);
            assert_eq!(stats.values["skill.perception"].value, 10.0);
            assert_eq!(stats.values["perception.passive"].value, 20.0);
            assert_eq!(stats.values["saving-throw.int"].value, 4.0);
            assert_eq!(stats.values["saving-throw.wis"].value, 7.0);
            assert_eq!(stats.values["saving-throw.cha"].value, -1.0);
            assert_eq!(
                stats.values["skill.perception"].contributions[2].source,
                Some(mastery.clone())
            );
            assert_eq!(
                json!(stats.proficiency_ranks["skill.perception"]),
                "expertise"
            );
            assert_eq!(json!(stats.proficiency_ranks["skill.acrobatics"]), "none");
        }
    }

    #[test]
    fn runtime_bard_rules_resilient_and_perception_keep_sources_and_overrides() {
        let alert = source("official.phb-2024", "feat.phb-2024.alert", 1);
        let jack = source(
            "official.phb-2024",
            "feature.phb-2024.classfeature-bard-xphb-2-jack-of-all-trades",
            3,
        );
        let resilient = source("official.phb-2024", "feat.phb-2024.resilient", 2);
        let item = source("test", "magic-item.test.lens", 1);
        let mut initiative = DerivedValue::new(0.0, None);
        initiative.override_value = Some(8.0);
        let snapshot = BTreeMap::from([("initiative".to_owned(), initiative)]);
        let options = BTreeMap::from([(
            format!("{}/levels/test/savingthrowproficiencies-1", resilient.key()),
            vec!["proficiency-3".into()],
        )]);
        let sources = RuntimeSources {
            selected_options: Some(&options),
            ..Default::default()
        };
        let mut grants = vec![
            rule(alert.clone()),
            rule(jack),
            rule(resilient.clone()),
            change(
                item.clone(),
                "skill.phb-2024.skill-perception",
                ModifierOperation::Advantage,
                0.0,
            ),
        ];
        let stats =
            derive_runtime_statistics(&snapshot, &[], &grants, &scores(), Some(5), &sources);
        assert_eq!(stats.values["initiative"].base, 2.0);
        assert_eq!(stats.values["initiative"].value, 8.0);
        assert_eq!(
            stats.values["initiative"].contributions[1].source,
            Some(alert)
        );
        assert_eq!(stats.values["skill.acrobatics"].value, 3.0);
        assert_eq!(json!(stats.proficiency_ranks["skill.acrobatics"]), "half");
        assert_eq!(stats.values["perception.passive"].value, 20.0);
        assert_eq!(stats.values["saving-throw.con"].value, 5.0);
        assert_eq!(
            stats.values["saving-throw.con"].contributions[1].source,
            Some(resilient)
        );
        assert_eq!(stats.values["saving-throw.cha"].value, -1.0);

        grants.push(change(
            item,
            "skill.perception",
            ModifierOperation::Disadvantage,
            0.0,
        ));
        let stats =
            derive_runtime_statistics(&snapshot, &[], &grants, &scores(), Some(5), &sources);
        assert_eq!(stats.values["perception.passive"].value, 15.0);
    }

    #[test]
    fn legacy_snapshot_overrides_survive_and_unrecorded_proficiencies_stay_unverified() {
        let mut observed = DerivedValue::new(4.0, None);
        observed.override_value = Some(8.0);
        let mut save = DerivedValue::new(2.0, None);
        save.override_value = Some(4.0);
        let snapshot = BTreeMap::from([
            ("skill.phb-2024.skill-perception".into(), observed),
            ("saving-throw.dex".into(), save),
        ]);
        let stats = derive_runtime_statistics(
            &snapshot,
            &[],
            &[],
            &scores(),
            Some(5),
            &RuntimeSources {
                proficiency_records_incomplete: true,
                ..Default::default()
            },
        );
        assert_eq!(stats.values["skill.perception"].value, 8.0);
        assert_eq!(stats.values["saving-throw.dex"].value, 4.0);
        assert_eq!(stats.values["perception.passive"].value, 18.0);
        assert_eq!(stats.values["skill.acrobatics"].value, 2.0);
        assert!(stats.unverified_checks.contains("skill.acrobatics"));
        assert!(!stats.proficiency_ranks.contains_key("skill.acrobatics"));
    }

    #[test]
    fn transcribed_skill_rank_combines_with_later_training_without_counting_twice() {
        let training = source("test", "feature.test.new-training", 1);
        let perception = source("test", "skill.test.perception", 1);
        let acrobatics = source("test", "skill.test.acrobatics", 1);
        let ranks = BTreeMap::from([
            ("skill.perception".to_owned(), ProficiencyRank::Proficient),
            ("skill.acrobatics".to_owned(), ProficiencyRank::None),
        ]);
        let grants = [
            AppliedGrant {
                level: 8,
                benefit: Benefit::Expertise { entry: perception },
                ..rule(training.clone())
            },
            AppliedGrant {
                level: 6,
                benefit: Benefit::Proficiency { entry: acrobatics },
                ..rule(training.clone())
            },
            change(
                training.clone(),
                "skill.perception",
                ModifierOperation::Add,
                1.0,
            ),
        ];
        let stats = derive_runtime_statistics(
            &BTreeMap::new(),
            &[],
            &grants,
            &scores(),
            Some(9),
            &RuntimeSources {
                proficiency_records_incomplete: true,
                transcribed_proficiencies: Some((&ranks, 7)),
                ..Default::default()
            },
        );
        assert_eq!(stats.values["skill.perception"].value, 13.0);
        assert_eq!(stats.values["perception.passive"].value, 23.0);
        assert_eq!(
            stats.proficiency_ranks["skill.perception"],
            ProficiencyRank::Expertise
        );
        assert_eq!(stats.values["skill.acrobatics"].value, 2.0);
        assert_eq!(
            stats.proficiency_ranks["skill.acrobatics"],
            ProficiencyRank::None
        );
        assert!(stats.unverified_checks.contains("skill.stealth"));
    }

    #[test]
    fn runtime_size_projects_known_lineage_and_preserves_unresolved_choices() {
        let lineage = source("test", "lineage.test.example", 1);
        let size = ["medium".to_owned()];
        let effect = source("test", "feature.test.growth", 1);
        let grants = [change(effect.clone(), "size", ModifierOperation::Add, 1.0)];
        let sources = RuntimeSources {
            alternatives: &size,
            size_source: Some(&lineage),
            walk: Some((30.0, &lineage)),
            ..Default::default()
        };
        let stats =
            derive_runtime_statistics(&BTreeMap::new(), &[], &grants, &scores(), Some(1), &sources);
        assert_eq!(stats.values["size"].base, 2.0);
        assert_eq!(stats.values["size"].value, 3.0);
        assert_eq!(stats.values["size"].contributions[0].source, Some(lineage));
        assert_eq!(stats.values["size"].contributions[1].source, Some(effect));
        assert_eq!(stats.values["movement.walk"].value, 30.0);
        let ambiguous = ["small".to_owned(), "medium".to_owned()];
        let stats = derive_runtime_statistics(
            &BTreeMap::new(),
            &[],
            &[],
            &scores(),
            Some(1),
            &RuntimeSources {
                alternatives: &ambiguous,
                ..Default::default()
            },
        );
        assert!(!stats.values.contains_key("size"));
    }

    #[test]
    fn runtime_defenses_require_qualified_revisions_and_apply_through_hit_points() {
        let red = source(
            "official.phb-2024",
            "lineage.phb-2024.dragonborn-xphb-dragonborn-red",
            3,
        );
        let unqualified_revision = EntryRef {
            revision: 99,
            ..red.clone()
        };
        let ice = source("test", "feature.test.ice", 1);
        let mut conditional = change(
            ice.clone(),
            "defense.immunity.fire",
            ModifierOperation::Set,
            1.0,
        );
        if let Benefit::Modifier { modifier } = &mut conditional.benefit {
            modifier.condition = Some(Prerequisite::Rule {
                description: "Decisione del tavolo".into(),
            });
        }
        let grants = [
            rule(red.clone()),
            rule(unqualified_revision),
            conditional,
            change(
                ice.clone(),
                "defense.immunity.cold",
                ModifierOperation::Set,
                1.0,
            ),
            change(
                ice,
                "defense.vulnerability.lightning",
                ModifierOperation::Set,
                1.0,
            ),
        ];
        let qualified = qualified_defenses(&grants, &RuntimeSources::default());
        assert_eq!(qualified.len(), 3);
        assert!(qualified.iter().any(|entry| entry.source == red));
        let hp = HitPoints {
            current: 30,
            maximum: 30,
            temporary: 0,
        };
        let result = resolve(
            hp,
            &Action::Damage {
                basis: DamageBasis::Original,
                parts: vec![
                    DamagePart {
                        amount: 5,
                        damage_type: Some(DamageType::Fire),
                    },
                    DamagePart {
                        amount: 5,
                        damage_type: Some(DamageType::Cold),
                    },
                    DamagePart {
                        amount: 5,
                        damage_type: Some(DamageType::Lightning),
                    },
                    DamagePart {
                        amount: 5,
                        damage_type: None,
                    },
                ],
            },
            Mode::Automatic,
            &qualified
                .iter()
                .map(|value| value.defense)
                .collect::<Vec<_>>(),
        )
        .unwrap();
        assert_eq!(result.total_damage, 17);
    }
}
