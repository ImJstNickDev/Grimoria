use std::collections::BTreeMap;

use grimoria_compendium::{
    builder::{
        AppliedGrant, Benefit, DerivedValue, EntryRef, Proficiency, RuntimeSources,
        RuntimeStatistics, derive_runtime_statistics, qualified_defenses,
    },
    hit_points::Defense,
};
use serde::de::DeserializeOwned;
use serde_json::Value;

use super::{storage::SheetReference, transcription::transcribed_scores};

fn decode<T: DeserializeOwned>(value: Option<&Value>) -> Option<T> {
    serde_json::from_value(value?.clone()).ok()
}

fn grants(values: Option<&Value>) -> Vec<AppliedGrant> {
    values
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|value| decode(Some(value)))
        .collect()
}

pub(in crate::platform) fn damage_defenses(
    species: Option<Value>,
    persisted_grants: Option<Value>,
) -> Vec<Defense> {
    let species = decode(species.as_ref());
    let sources = RuntimeSources {
        species: species.as_ref(),
        ..Default::default()
    };
    qualified_defenses(&grants(persisted_grants.as_ref()), &sources)
        .into_iter()
        .map(|qualified| qualified.defense)
        .collect()
}

pub(in crate::platform) fn project(
    mode: &str,
    build: &Value,
    state: &Value,
    evaluation: Option<&Value>,
    references: &[SheetReference],
) -> RuntimeStatistics {
    let report = evaluation.unwrap_or(&Value::Null);
    let grants = grants(report.get("grants"));
    let proficiencies: Vec<Proficiency> = report
        .pointer("/stats/proficiencies")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|value| decode(Some(value)))
        .collect();
    let mut snapshot: BTreeMap<String, DerivedValue> = report
        .pointer("/stats/values")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
        .filter(|(key, _)| {
            matches!(
                key.as_str(),
                "armor.class"
                    | "initiative"
                    | "size"
                    | "hp.maximum"
                    | "proficiency.bonus"
                    | "perception.passive"
            ) || ["ability.", "movement.", "skill.", "saving-throw."]
                .iter()
                .any(|prefix| key.starts_with(prefix))
        })
        .filter_map(|(key, value)| Some((key.clone(), decode(Some(value))?)))
        .collect();
    let lookup = |source: &EntryRef| {
        references.iter().find(|reference| {
            reference.entry_id == source.entry_id
                && reference.pack_id == source.pack_id
                && reference.pack_version == source.pack_version
                && reference.revision == source.revision
        })
    };

    let species =
        decode::<EntryRef>(build.get("species")).filter(|reference| lookup(reference).is_some());
    let lineage = grants.iter().find_map(|grant| {
        let Benefit::Entry { entry, .. } = &grant.benefit else {
            return None;
        };
        lookup(entry)
            .filter(|row| row.kind == "lineage")
            .map(|_| entry)
    });
    let origins = [lineage, species.as_ref()];
    let qualified = origins
        .into_iter()
        .flatten()
        .filter_map(|source| lookup(source).map(|row| (source, row)));
    let size = qualified.clone().find_map(|(source, row)| {
        row.species_sizes
            .as_deref()
            .filter(|sizes| !sizes.is_empty())
            .map(|sizes| (source, sizes))
    });
    let alternatives: Vec<String> = decode(report.get("speciesSizes")).unwrap_or_default();
    let walk = qualified.clone().find_map(|(source, row)| {
        let feet = row
            .species_movement
            .as_ref()?
            .as_array()?
            .iter()
            .find(|rate| rate["mode"] == "walk")?["feet"]
            .as_f64()?;
        Some((feet, source))
    });
    let level = state["level"]
        .as_u64()
        .and_then(|level| u8::try_from(level).ok());
    let class = decode::<EntryRef>(build.pointer("/classes/0")).filter(|_| {
        mode != "transcription"
            || build["classes"]
                .as_array()
                .zip(level)
                .is_some_and(|(classes, level)| classes.len() == usize::from(level))
    });
    let first_class_saves = class.as_ref().and_then(|source| {
        let saves = lookup(source)?.class_saves.as_deref()?;
        Some((source, saves))
    });
    let equipped: Vec<EntryRef> = decode(build.get("equipped")).unwrap_or_default();
    let selected_options = decode(report.get("retainedChoices"));
    let transcribed_ranks = (mode == "transcription")
        .then(|| decode(state.get("proficiencyRanks")))
        .flatten();
    let ranks_level = state["proficiencyRanksLevel"]
        .as_u64()
        .and_then(|value| u8::try_from(value).ok());
    let sources = RuntimeSources {
        species: species.as_ref(),
        lineage,
        alternatives: size.map_or(alternatives.as_slice(), |(_, sizes)| sizes),
        size_source: size.map(|(source, _)| source),
        walk,
        first_class_saves,
        equipped: &equipped,
        selected_options: selected_options.as_ref(),
        proficiency_records_incomplete: mode == "transcription" || evaluation.is_none(),
        transcribed_proficiencies: transcribed_ranks.as_ref().zip(ranks_level),
    };
    let scores = transcribed_scores(state);
    crate::platform::game::effects::rest_reduction::adjust_abilities(
        state,
        &mut snapshot,
        &scores,
        references,
    );
    derive_runtime_statistics(&snapshot, &proficiencies, &grants, &scores, level, &sources)
}
