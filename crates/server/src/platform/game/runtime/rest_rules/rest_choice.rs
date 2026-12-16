use std::collections::{BTreeMap, BTreeSet};

use axum::http::StatusCode;
use grimoria_compendium::builder::{EntryRef, ProficiencyRank};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

use super::{Choice, LockedSheet, Outcome, Resolution, RestKind};
use crate::platform::{
    Problem, Result,
    builder::storage::{SheetReference, pin_reference},
    game::{
        Tx,
        runtime::resources::{acquired, entry_reference, read_reference, rows, same_reference},
    },
};

const STATE_FIELD: &str = "restChoices";
pub(in crate::platform::game) mod proficiency;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Definition {
    version: u8,
    #[serde(rename = "trigger")]
    _trigger: Trigger,
    feature: Target,
    initial_choice: String,
    minimum_level: Option<u8>,
    options: Vec<DeclaredOption>,
    temporary_proficiencies: Option<Training>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
enum Trigger {
    TranceCompleted,
}

#[derive(Deserialize)]
struct Target {
    target: String,
}

#[derive(Deserialize)]
struct DeclaredOption {
    id: String,
    entry: Target,
    icon: Option<String>,
}

#[derive(Deserialize)]
struct Training {
    count: usize,
    candidates: Vec<Target>,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::platform::game) struct OptionView {
    pub key: String,
    pub reference: EntryRef,
    pub name: String,
    pub description: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::platform::game) struct ProficiencyView {
    pub reference: EntryRef,
    pub name: String,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::platform::game) struct Plan {
    pub source: EntryRef,
    pub feature: EntryRef,
    pub name: String,
    pub current: Option<String>,
    pub minimum_level: u8,
    pub options: Vec<OptionView>,
    pub proficiency_count: usize,
    pub candidates: Vec<ProficiencyView>,
}

impl Plan {
    fn option_at_level(&self, level: u64) -> Option<&OptionView> {
        let current = self
            .current
            .as_deref()
            .filter(|_| level >= u64::from(self.minimum_level))?;
        self.options.iter().find(|row| row.key == current)
    }
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct Saved {
    source: EntryRef,
    feature: EntryRef,
    option: Option<EntryRef>,
    proficiencies: Vec<EntryRef>,
}

#[derive(sqlx::FromRow)]
struct Related {
    release_id: Uuid,
    entry_id: String,
    pack_id: String,
    pack_version: String,
    revision: i32,
    name: String,
    description: String,
    weapon_category: Option<String>,
    active: bool,
}

impl Related {
    fn reference(&self) -> EntryRef {
        EntryRef {
            entry_id: self.entry_id.clone(),
            pack_id: self.pack_id.clone(),
            pack_version: self.pack_version.clone(),
            revision: self.revision,
        }
    }
}

struct Qualified {
    plan: Plan,
    releases: BTreeMap<EntryRef, Uuid>,
}

fn saved(state: &Value) -> impl Iterator<Item = Saved> + '_ {
    rows(&state[STATE_FIELD]).filter_map(|row| serde_json::from_value(row.clone()).ok())
}

fn active_pins<'a>(
    refs: &'a [SheetReference],
    report: &Value,
) -> impl Iterator<Item = &'a SheetReference> {
    refs.iter().filter(|pin| {
        matches!(pin.kind.as_str(), "trait" | "feature") && acquired(pin, report).is_some()
    })
}

fn initial_for(sheet: &LockedSheet, feature: &EntryRef, group: &str) -> Option<String> {
    let report = &sheet.report;
    let key = format!("{}/", feature.key());
    let suffix = format!("/{group}");
    report["retainedChoices"]
        .as_object()?
        .iter()
        .find(|(path, _)| path.starts_with(&key) && path.ends_with(&suffix))?
        .1
        .get(0)?
        .as_str()
        .map(str::to_owned)
}

pub(in crate::platform::game) fn permanent_training(
    state: &Value,
    report: &Value,
    references: &[SheetReference],
) -> impl Iterator<Item = EntryRef> {
    proficiency::effective_training(state, report, references)
        .into_iter()
        .filter_map(|item| item.entry)
}

fn training_key(reference: &EntryRef) -> (&str, &str) {
    if matches!(
        reference.pack_id.as_str(),
        "official.phb-2014" | "official.phb-2024"
    ) && let Some((kind, _, slug)) = split_id(&reference.entry_id)
    {
        (kind, slug)
    } else {
        (reference.pack_id.as_str(), reference.entry_id.as_str())
    }
}

fn split_id(id: &str) -> Option<(&str, &str, &str)> {
    let mut parts = id.splitn(3, '.');
    Some((parts.next()?, parts.next()?, parts.next()?))
}

pub(in crate::platform::game) fn temporary_training(
    state: &Value,
    report: &Value,
    refs: &[SheetReference],
) -> Vec<EntryRef> {
    saved(state)
        .filter(|choice| active_pins(refs, report).any(|pin| same_reference(pin, &choice.source)))
        .flat_map(|choice| choice.proficiencies)
        .filter(|entry| refs.iter().any(|pin| same_reference(pin, entry)))
        .collect()
}

pub(in crate::platform) fn tool_training_rank(
    state: &Value,
    report: &Value,
    refs: &[SheetReference],
    selected: &EntryRef,
) -> ProficiencyRank {
    if !refs.iter().any(|pin| {
        pin.proficiency_category.as_deref() == Some("tool") && same_reference(pin, selected)
    }) {
        return ProficiencyRank::None;
    }
    let trained = proficiency::effective_training(state, report, refs)
        .into_iter()
        .find(|training| training.entry.as_ref() == Some(selected));
    match trained {
        Some(training) if !training.expertise_sources.is_empty() => ProficiencyRank::Expertise,
        Some(_) => ProficiencyRank::Proficient,
        None if temporary_training(state, report, refs).contains(selected) => {
            ProficiencyRank::Proficient
        }
        None => ProficiencyRank::None,
    }
}

pub(in super::super) fn expire(state: &mut Value) {
    if let Some(values) = state.get_mut(STATE_FIELD).and_then(Value::as_array_mut) {
        for record in values.iter_mut().filter_map(Value::as_object_mut) {
            record.insert("proficiencies".into(), json!([]));
        }
    }
}

#[derive(PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(in super::super) struct Summary {
    source: EntryRef,
    option: Option<EntryRef>,
    proficiency_count: usize,
}

pub(in super::super) fn summarize(state: &Value) -> Vec<Summary> {
    saved(state)
        .map(|choice| Summary {
            source: choice.source,
            option: choice.option,
            proficiency_count: choice.proficiencies.len(),
        })
        .chain(proficiency::summaries(state))
        .collect()
}

async fn known_weapon_categories(
    tx: &mut Tx<'_>,
    refs: &[SheetReference],
    permanent: &[EntryRef],
) -> Result<BTreeSet<String>> {
    let pins: Vec<_> = refs
        .iter()
        .filter(|pin| {
            pin.kind == "proficiency" && permanent.iter().any(|entry| same_reference(pin, entry))
        })
        .collect();
    let releases: Vec<_> = pins.iter().map(|pin| pin.release_id).collect();
    let entries: Vec<_> = pins.iter().map(|pin| &pin.entry_id).collect();
    Ok(sqlx::query_scalar(
        "SELECT DISTINCT jsonb_array_elements_text(e.entry#>'{data,weaponCategories}')
         FROM unnest($1::uuid[], $2::text[]) AS p(release_id, entry_id)
         JOIN grimoria.catalog_entries e USING(release_id,entry_id)
         WHERE jsonb_typeof(e.entry#>'{data,weaponCategories}')='array'",
    )
    .bind(releases)
    .bind(entries)
    .fetch_all(&mut **tx)
    .await?
    .into_iter()
    .collect())
}

async fn qualified(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    sheet: &LockedSheet,
    refs: &[SheetReference],
    training: bool,
) -> Result<Vec<Qualified>> {
    let pins: Vec<_> = active_pins(refs, &sheet.report).collect();
    if pins.is_empty() {
        return Ok(Vec::new());
    }
    let releases: Vec<_> = pins.iter().map(|pin| pin.release_id).collect();
    let entries: Vec<_> = pins.iter().map(|pin| &pin.entry_id).collect();
    let definitions: Vec<(Uuid, String, Value)> = sqlx::query_as(
        "SELECT e.release_id,e.entry_id,e.entry#>'{data,restChoice}'
         FROM unnest($1::uuid[], $2::text[]) AS p(release_id,entry_id)
         JOIN grimoria.catalog_entries e USING(release_id,entry_id)
         WHERE e.kind='trait' AND e.entry#>'{data,restChoice}' IS NOT NULL",
    )
    .bind(releases)
    .bind(entries)
    .fetch_all(&mut **tx)
    .await?;
    if definitions.is_empty() {
        return Ok(Vec::new());
    }
    let permanent: Vec<_> = permanent_training(&sheet.state, &sheet.report, refs).collect();
    let temporary = temporary_training(&sheet.state, &sheet.report, refs);
    let known_categories = if training {
        known_weapon_categories(tx, refs, &permanent).await?
    } else {
        BTreeSet::new()
    };
    let mut result = Vec::new();
    for (release, id, declaration) in definitions {
        let Some(pin) = pins
            .iter()
            .find(|pin| pin.release_id == release && pin.entry_id == id)
        else {
            continue;
        };
        let Ok(definition) = serde_json::from_value::<Definition>(declaration) else {
            continue;
        };
        if definition.version != 1 {
            continue;
        }
        let targets = related(tx, campaign, sheet.account_id, release, &id, training).await?;
        let Some(feature) = targets
            .get(&definition.feature.target)
            .map(Related::reference)
            .filter(|reference| {
                active_pins(refs, &sheet.report).any(|pin| same_reference(pin, reference))
            })
        else {
            continue;
        };
        let options: Vec<_> = definition
            .options
            .into_iter()
            .filter_map(|option| {
                let entry = targets.get(&option.entry.target)?;
                Some(OptionView {
                    key: option.id,
                    reference: entry.reference(),
                    name: entry.name.clone(),
                    description: entry.description.clone(),
                    icon: option.icon,
                })
            })
            .collect();
        if options.is_empty() {
            continue;
        }
        let source = entry_reference(pin);
        let persisted = saved(&sheet.state)
            .find(|choice| choice.source == source && choice.feature == feature)
            .and_then(|row| row.option);
        let starting = initial_for(sheet, &feature, &definition.initial_choice);
        let current = options
            .iter()
            .find(|option| {
                persisted.as_ref().map_or_else(
                    || starting.as_deref() == Some(option.key.as_str()),
                    |reference| reference == &option.reference,
                )
            })
            .map(|option| option.key.clone());

        let mut candidates = Vec::new();
        let proficiency_count = definition.temporary_proficiencies.map_or(0, |rules| {
            for target in rules.candidates {
                if let Some(entry) = targets.get(&target.target).filter(|entry| entry.active) {
                    let reference = entry.reference();
                    let key = training_key(&reference);
                    if !permanent
                        .iter()
                        .chain(&temporary)
                        .any(|trained| training_key(trained) == key)
                        && !entry
                            .weapon_category
                            .as_ref()
                            .is_some_and(|group| known_categories.contains(group))
                    {
                        candidates.push(ProficiencyView {
                            reference,
                            name: entry.name.clone(),
                        });
                    }
                }
            }
            candidates.sort_by(|left, right| {
                left.name
                    .cmp(&right.name)
                    .then_with(|| left.reference.cmp(&right.reference))
            });
            rules.count
        });
        let releases = targets
            .into_values()
            .map(|row| (row.reference(), row.release_id))
            .collect();
        result.push(Qualified {
            plan: Plan {
                source,
                feature,
                name: pin.name.clone(),
                current,
                minimum_level: definition.minimum_level.unwrap_or(1),
                options,
                proficiency_count,
                candidates,
            },
            releases,
        });
    }
    Ok(result)
}

async fn related(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    account: Uuid,
    source_release: Uuid,
    source: &str,
    training: bool,
) -> Result<BTreeMap<String, Related>> {
    Ok(sqlx::query_as::<_, Related>(
        "WITH visible AS MATERIALIZED (
            SELECT release_id,entry_id FROM grimoria.catalog_visible_entries($1,$2,false)
         )
         SELECT DISTINCT e.release_id,e.entry_id,e.pack_id,e.version AS pack_version,e.revision,
                t.summary->>'name' AS name, t.description,
                CASE WHEN e.kind='weapon' THEN e.entry#>>'{data,category}' END AS weapon_category,
                v.release_id IS NOT NULL AS active
         FROM grimoria.catalog_relations link
         JOIN grimoria.catalog_entry_details e
           ON (e.release_id,e.entry_id)=(link.target_release_id,link.target_entry_id)
         JOIN grimoria.catalog_releases r ON r.id=e.release_id
         LEFT JOIN visible v ON (v.release_id,v.entry_id)=(e.release_id,e.entry_id)
         CROSS JOIN LATERAL grimoria.catalog_localized_entry(e.release_id,e.entry_id,
            COALESCE((SELECT language FROM grimoria.catalog_language_preferences WHERE account_id=$2),'it')) t
         WHERE link.release_id=$3 AND link.entry_id=$4
           AND (link.kind='/restChoice/feature/target' OR link.kind LIKE '/restChoice/options/%'
                OR ($5 AND link.kind LIKE '/restChoice/temporaryProficiencies/candidates/%' AND v.release_id IS NOT NULL))
           AND (r.campaign_id IS NULL OR r.campaign_id=$1)
           AND grimoria.catalog_entry_visible($1,$2,false,e.release_id,e.entry_id,e.visibility)
           AND NOT EXISTS (
               SELECT FROM grimoria.campaign_catalog_entries current
               WHERE current.campaign_id=$1 AND current.entry_id=e.entry_id
                 AND NOT EXISTS (SELECT FROM visible visible_current
                     WHERE (visible_current.release_id,visible_current.entry_id)=(current.release_id,current.entry_id))
           )",
    )
    .bind(campaign)
    .bind(account)
    .bind(source_release)
    .bind(source)
    .bind(training)
    .fetch_all(&mut **tx)
    .await?
    .into_iter()
    .map(|row| (row.entry_id.clone(),row))
    .collect())
}

pub(in crate::platform::game) async fn current_for_feature(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    sheet: &LockedSheet,
    refs: &[SheetReference],
    feature: &EntryRef,
) -> Result<Option<OptionView>> {
    let level = sheet.state["level"].as_u64().unwrap_or_default();
    Ok(qualified(tx, campaign, sheet, refs, false)
        .await?
        .into_iter()
        .filter(|qualified| qualified.plan.feature == *feature)
        .find_map(|qualified| qualified.plan.option_at_level(level).cloned()))
}

pub(in super::super) async fn prepare(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    kind: RestKind,
    sheet: &LockedSheet,
    refs: &[SheetReference],
    outcome: &mut Outcome,
) -> Result<()> {
    if kind == RestKind::Long {
        for qualified in qualified(tx, campaign, sheet, refs, true).await? {
            outcome.pending.push(Choice::RestChoice {
                plan: qualified.plan,
            });
        }
        proficiency::prepare(tx, campaign, sheet, refs, outcome).await?;
    }
    Ok(())
}

pub(in super::super) async fn refresh(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    kind: RestKind,
    sheet: &LockedSheet,
    refs: &[SheetReference],
    choice: &mut Choice,
) -> Result<bool> {
    if let Choice::ReplaceRestProficiency { plan } = choice {
        if kind != RestKind::Long {
            return Ok(false);
        }
        let Some(current) = proficiency::refreshed(tx, campaign, sheet, refs, plan).await? else {
            return Ok(false);
        };
        *plan = current;
        return Ok(true);
    }
    let Choice::RestChoice { plan } = choice else {
        return Ok(true);
    };
    if kind != RestKind::Long {
        return Ok(false);
    }
    let Some(qualified) = qualified(tx, campaign, sheet, refs, true)
        .await?
        .into_iter()
        .find(|row| row.plan.source == plan.source && row.plan.feature == plan.feature)
    else {
        return Ok(false);
    };
    *plan = qualified.plan;
    Ok(true)
}

fn validate(
    plan: &Plan,
    confirmed: bool,
    selected: Option<&str>,
    proficiencies: &[EntryRef],
) -> Option<Option<EntryRef>> {
    if !confirmed || (!proficiencies.is_empty() && proficiencies.len() != plan.proficiency_count) {
        return None;
    }
    let mut seen = BTreeSet::new();
    for entry in proficiencies {
        if !seen.insert(training_key(entry))
            || !plan.candidates.iter().any(|row| row.reference == *entry)
        {
            return None;
        }
    }
    let key = selected.or(plan.current.as_deref());
    key.map(|key| {
        plan.options
            .iter()
            .find(|option| option.key == key)
            .map(|row| Some(row.reference.clone()))
    })
    .unwrap_or(Some(None))
}

pub(in super::super) async fn apply(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    kind: RestKind,
    sheet: &mut LockedSheet,
    refs: &[SheetReference],
    choice: &Choice,
    resolution: &Resolution,
) -> Result<bool> {
    if let (
        Choice::ReplaceRestProficiency { plan },
        Resolution::ReplaceRestProficiency { selected },
    ) = (choice, resolution)
    {
        if kind != RestKind::Long {
            return Err(Problem::forbidden());
        }
        proficiency::apply(tx, campaign, sheet, refs, plan, selected).await?;
        return Ok(true);
    }
    let (
        Choice::RestChoice { plan },
        Resolution::RestChoice {
            confirmed,
            option,
            proficiencies,
        },
    ) = (choice, resolution)
    else {
        return Ok(false);
    };
    let Some(qualified) = qualified(tx, campaign, sheet, refs, true)
        .await?
        .into_iter()
        .find(|row| {
            row.plan.source == plan.source
                && row.plan.feature == plan.feature
                && kind == RestKind::Long
        })
    else {
        return Err(Problem::forbidden());
    };
    let selected = validate(&qualified.plan, *confirmed, option.as_deref(), proficiencies)
        .ok_or_else(|| Problem::new(StatusCode::UNPROCESSABLE_ENTITY, "invalid_rest_choice",
            "Conferma di aver completato la Trance e rivedi le opzioni e le competenze disponibili."))?;
    for reference in selected.iter().chain(proficiencies) {
        let release_id = *qualified
            .releases
            .get(reference)
            .ok_or_else(Problem::internal)?;
        pin_reference(
            tx,
            campaign,
            sheet.account_id,
            sheet.character_id,
            release_id,
            reference,
        )
        .await?;
    }
    record_selection(&mut sheet.state, plan, selected, proficiencies);
    Ok(true)
}

fn record_selection(
    state: &mut Value,
    plan: &Plan,
    selected: Option<EntryRef>,
    proficiencies: &[EntryRef],
) {
    let mut previous = saved(state).collect::<Vec<_>>();
    let option = selected.or_else(|| {
        previous
            .iter()
            .find(|saved| saved.source == plan.source && saved.feature == plan.feature)?
            .option
            .clone()
    });
    previous.retain(|saved| saved.source != plan.source);
    previous.push(Saved {
        source: plan.source.clone(),
        feature: plan.feature.clone(),
        option,
        proficiencies: proficiencies.to_vec(),
    });
    state[STATE_FIELD] = json!(previous);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reference(entry_id: &str, pack_id: &str) -> EntryRef {
        EntryRef {
            entry_id: entry_id.into(),
            pack_id: pack_id.into(),
            pack_version: "1.0.0".into(),
            revision: 1,
        }
    }

    fn sample_plan() -> Plan {
        let options: Vec<_> = ["north", "south"]
            .into_iter()
            .map(|key| OptionView {
                key: key.into(),
                reference: reference(&format!("option.demo.{key}"), "demo.core"),
                name: key.into(),
                description: "Synthetic option".into(),
                icon: None,
            })
            .collect();
        Plan {
            source: reference("trait.demo.practice", "demo.core"),
            feature: reference("feature.demo.practice", "demo.core"),
            name: "Synthetic".into(),
            current: Some("north".into()),
            minimum_level: 3,
            options,
            proficiency_count: 2,
            candidates: Vec::new(),
        }
    }

    #[test]
    fn only_a_declared_trance_trigger_is_understood() {
        let mut data = json!({
            "version":1,"trigger":"tranceCompleted","feature":{"target":"feature.demo.practice"},
            "initialChoice":"direction","options":[]
        });
        assert!(serde_json::from_value::<Definition>(data.clone()).is_ok());
        data["trigger"] = json!("restStarted");
        assert!(serde_json::from_value::<Definition>(data).is_err());
    }

    #[test]
    fn a_saved_option_applies_to_the_feature_only_after_its_minimum_level() {
        let plan = sample_plan();
        assert!(plan.option_at_level(2).is_none());
        assert_eq!(plan.option_at_level(3).unwrap().key, "north");
    }

    #[test]
    fn changing_the_option_replaces_only_that_sources_temporary_training() {
        let plan = sample_plan();
        let mut unrelated = plan.clone();
        unrelated.source.revision += 1;
        let old_tool = reference("equipment.demo.first-tool", "demo.core");
        let new_tool = reference("equipment.demo.second-tool", "demo.core");
        let north = plan.options[0].reference.clone();
        let south = plan.options[1].reference.clone();
        let mut state = json!({"proficiencies":[{"entry":old_tool}]});

        record_selection(
            &mut state,
            &unrelated,
            Some(north.clone()),
            std::slice::from_ref(&old_tool),
        );
        record_selection(
            &mut state,
            &plan,
            Some(north.clone()),
            std::slice::from_ref(&old_tool),
        );
        record_selection(
            &mut state,
            &plan,
            Some(south.clone()),
            std::slice::from_ref(&new_tool),
        );

        let our_choice = saved(&state).find(|row| row.source == plan.source).unwrap();
        assert_eq!(our_choice.option, Some(south.clone()));
        assert_eq!(our_choice.proficiencies, vec![new_tool]);
        let other_choice = saved(&state)
            .find(|row| row.source == unrelated.source)
            .unwrap();
        assert_eq!(other_choice.option, Some(north));
        assert_eq!(other_choice.proficiencies, vec![old_tool.clone()]);
        assert_eq!(state["proficiencies"][0]["entry"], json!(old_tool));

        record_selection(&mut state, &plan, None, &[]);
        let kept = saved(&state).find(|row| row.source == plan.source).unwrap();
        assert_eq!(kept.option, Some(south));
        assert!(kept.proficiencies.is_empty());
    }

    #[test]
    fn temporary_competencies_expire_without_reverting_the_saved_option() {
        let source = reference("trait.demo.practice", "demo.core");
        let feature = reference("feature.demo.practice", "demo.core");
        let option = reference("option.demo.first", "demo.core");
        let proficiency = reference("equipment.demo.first", "demo.core");
        let mut state = json!({
            "level":3, "restChoices":[{
                "source":source, "feature":feature, "option":option, "proficiencies":[proficiency]
            }]
        });

        expire(&mut state);
        let saved = saved(&state).next().unwrap();
        assert_eq!(saved.option, Some(option));
        assert!(saved.proficiencies.is_empty());
        assert_eq!(state["level"], 3);
    }

    #[test]
    fn a_rest_choice_cannot_grant_two_editions_of_the_same_proficiency() {
        let source = reference("trait.demo.practice", "demo.core");
        let feature = reference("feature.demo.practice", "demo.core");
        let option = reference("option.demo.spring", "demo.core");
        let older = reference("weapon.phb-2014.club", "official.phb-2014");
        let modern = reference("weapon.phb-2024.club", "official.phb-2024");
        let other = reference("equipment.demo.practice-tool", "demo.core");
        let plan = Plan {
            source,
            feature,
            name: "Synthetic".into(),
            current: Some("spring".into()),
            minimum_level: 3,
            options: vec![OptionView {
                key: "spring".into(),
                reference: option.clone(),
                name: "Spring".into(),
                description: "Synthetic option".into(),
                icon: None,
            }],
            proficiency_count: 2,
            candidates: [&older, &modern, &other]
                .into_iter()
                .map(|reference| ProficiencyView {
                    reference: reference.clone(),
                    name: reference.entry_id.clone(),
                })
                .collect(),
        };

        assert_eq!(validate(&plan, false, None, &[]), None);
        assert_eq!(validate(&plan, true, Some("forged"), &[]), None);
        assert_eq!(validate(&plan, true, None, &[older.clone(), modern]), None);
        let mut wrong_revision = other.clone();
        wrong_revision.revision += 1;
        assert_eq!(
            validate(&plan, true, None, &[older.clone(), wrong_revision]),
            None
        );
        assert_eq!(
            validate(&plan, true, None, &[older, other]),
            Some(Some(option))
        );
    }
}
