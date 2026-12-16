use super::*;
use grimoria_compendium::builder::{
    Contribution, DerivedValue, ModifierOperation, RuntimeStatistics,
};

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

pub(in crate::platform) fn skill_ability(skill: &str) -> Option<&'static str> {
    SKILLS
        .into_iter()
        .find_map(|(name, ability)| (name == skill).then_some(ability))
}

fn statistic(
    statistics: &mut RuntimeStatistics,
    reference: &EntryRef,
    key: &str,
    base: f64,
    unit: Option<&str>,
) {
    statistics.unverified_checks.remove(key);
    statistics.values.insert(
        key.into(),
        DerivedValue {
            base,
            value: base,
            unit: unit.map(str::to_owned),
            contributions: vec![Contribution {
                source: Some(reference.clone()),
                level: None,
                operation: ModifierOperation::Set,
                amount: base,
                description: "Profilo della forma".to_owned(),
                applied: true,
            }],
            override_value: None,
        },
    );
}

pub(in crate::platform) fn apply_statistics(
    statistics: &mut RuntimeStatistics,
    state: &Value,
) -> Result<()> {
    use grimoria_compendium::builder::{ProficiencyRank, QualifiedDefense};
    let Some(active) = Active::effective(state.get("transformation"))? else {
        return Ok(());
    };
    let profile = &active.profile;
    let retain = &active.definition.retain;
    let reference = &active.form;
    if active.object.is_some() {
        let size = ["tiny", "small", "medium", "large", "huge", "gargantuan"]
            .iter()
            .position(|size| *size == profile.size)
            .ok_or_else(Problem::internal)?;
        *statistics = RuntimeStatistics::default();
        for (key, value, unit) in [
            ("size", size as f64, Some("size-category")),
            ("armor.class", f64::from(profile.armor_class), None),
            ("hp.maximum", f64::from(profile.hit_points), None),
            ("movement.walk", 0.0, Some("feet")),
        ] {
            statistic(statistics, reference, key, value, unit);
        }
        statistics.defenses = active
            .projected_defenses()
            .into_iter()
            .map(|defense| QualifiedDefense {
                source: reference.clone(),
                defense,
            })
            .collect();
        return Ok(());
    }
    if statistics.values.get("size").is_some_and(|stat| {
        stat.contributions
            .iter()
            .any(|entry| entry.source.as_ref() == Some(reference))
    }) {
        return Ok(());
    }
    let previous = std::mem::take(&mut statistics.proficiency_ranks);
    let character_proficiency = statistics
        .values
        .get("proficiency.bonus")
        .map(|stat| stat.value);
    let form_proficiency = (2.0 + ((profile.challenge - 1.0).max(0.0) / 4.0).floor()).min(9.0);
    statistic(
        statistics,
        reference,
        "proficiency.bonus",
        form_proficiency,
        None,
    );
    let mut modifiers = BTreeMap::new();
    for ability in ["str", "dex", "con", "int", "wis", "cha"] {
        let key = format!("ability.{ability}");
        let modifier_key = format!("{key}.modifier");
        let retained =
            retain.contains(&Retained::MentalAbilities) && matches!(ability, "int" | "wis" | "cha");
        let modifier = if retained {
            statistics.values.get(&modifier_key).map(|stat| stat.value)
        } else {
            let score = f64::from(
                *profile
                    .abilities
                    .get(ability)
                    .ok_or_else(Problem::internal)?,
            );
            let modifier = ((score - 10.0) / 2.0).floor();
            statistic(statistics, reference, &key, score, None);
            statistic(statistics, reference, &modifier_key, modifier, None);
            Some(modifier)
        };
        if let Some(modifier) = modifier {
            modifiers.insert(ability, modifier);
        }
    }
    let keep_proficiency = retain.contains(&Retained::SkillAndSaveProficiencies);
    for (key, ability, form_bonus) in modifiers
        .keys()
        .map(|ability| {
            (
                format!("saving-throw.{ability}"),
                *ability,
                profile
                    .saves
                    .iter()
                    .find(|save| save.name == *ability)
                    .map(|save| save.bonus),
            )
        })
        .chain(SKILLS.into_iter().map(|(skill, ability)| {
            (
                format!("skill.{skill}"),
                ability,
                profile
                    .skills
                    .iter()
                    .find(|row| row.name.to_ascii_lowercase().replace(' ', "-") == skill)
                    .map(|row| row.bonus),
            )
        }))
    {
        let Some(modifier) = modifiers.get(ability) else {
            continue;
        };
        let rank = if keep_proficiency {
            previous.get(&key).copied().unwrap_or(ProficiencyRank::None)
        } else {
            ProficiencyRank::None
        };
        let bonus = character_proficiency.unwrap_or_default();
        let base = modifier
            + match rank {
                ProficiencyRank::None => 0.0,
                ProficiencyRank::Half => (bonus / 2.0).floor(),
                ProficiencyRank::Proficient => bonus,
                ProficiencyRank::Expertise => 2.0 * bonus,
            };
        let value = form_bonus.map_or(base, |bonus| {
            if keep_proficiency {
                base.max(f64::from(bonus))
            } else {
                f64::from(bonus)
            }
        });
        statistic(statistics, reference, &key, value, None);
        statistics.proficiency_ranks.insert(
            key,
            if form_bonus.is_some() {
                rank.max(ProficiencyRank::Proficient)
            } else {
                rank
            },
        );
    }
    if let Some(dexterity) = modifiers.get("dex") {
        statistic(statistics, reference, "initiative", *dexterity, None);
    }
    if let Some(perception) = profile.passive_perception {
        statistic(
            statistics,
            reference,
            "perception.passive",
            f64::from(perception),
            None,
        );
    }
    let size = ["tiny", "small", "medium", "large", "huge", "gargantuan"]
        .iter()
        .position(|size| *size == profile.size)
        .ok_or_else(Problem::internal)?;
    statistic(
        statistics,
        reference,
        "size",
        size as f64,
        Some("size-category"),
    );
    statistic(
        statistics,
        reference,
        "armor.class",
        f64::from(profile.armor_class),
        None,
    );
    if active.original.is_some() {
        let points = effects::exhaustion::hit_points(state)?;
        statistic(
            statistics,
            reference,
            "hp.maximum",
            f64::from(points.maximum),
            None,
        );
    }
    statistics
        .values
        .retain(|key, _| !key.starts_with("movement."));
    for speed in &profile.movement {
        let feet = speed.feet.or_else(|| {
            profile
                .movement
                .iter()
                .find(|rate| Some(&rate.mode) == speed.equals.as_ref())?
                .feet
        });
        if let Some(feet) = feet {
            statistic(
                statistics,
                reference,
                &format!("movement.{}", speed.mode),
                feet,
                Some("feet"),
            );
        }
    }
    statistics.defenses = active
        .projected_defenses()
        .into_iter()
        .map(|defense| QualifiedDefense {
            source: reference.clone(),
            defense,
        })
        .collect();
    Ok(())
}
