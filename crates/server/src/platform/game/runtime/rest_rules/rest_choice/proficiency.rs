use super::*;
use grimoria_compendium::builder::{
    AppliedGrant, Benefit, CatalogEntry, Proficiency, RestProficiencyOption,
    RestProficiencyOptions, is_skill_or_tool_proficiency, proficiency_equivalences,
    rest_proficiency_profile,
};

const FIELD: &str = "restProficiencyChoices";

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
enum Category {
    Skill,
    Tool,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct Candidate {
    reference: EntryRef,
    name: String,
    category: Category,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::platform::game) struct Plan {
    pub source: EntryRef,
    pub group: String,
    name: String,
    current: Candidate,
    candidates: Vec<Candidate>,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::platform) struct RestProficiencySwap {
    pub source: EntryRef,
    pub group: String,
    #[serde(skip)]
    pub choice_id: String,
    pub initial: EntryRef,
    pub selected: EntryRef,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub initial_aliases: Vec<EntryRef>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub selected_aliases: Vec<EntryRef>,
}

impl RestProficiencySwap {
    fn was_initial(&self, entry: &EntryRef) -> bool {
        *entry == self.initial || self.initial_aliases.contains(entry)
    }

    fn is_selected(&self, entry: &EntryRef) -> bool {
        *entry == self.selected || self.selected_aliases.contains(entry)
    }
}

fn saved(state: &Value) -> impl Iterator<Item = RestProficiencySwap> + '_ {
    rows(&state[FIELD]).filter_map(|row| serde_json::from_value(row.clone()).ok())
}

fn builder_group<'a>(report: &'a Value, source: &EntryRef, group: &str) -> Option<&'a Value> {
    let prefix = format!("{}/", source.key());
    let suffix = format!("/{group}");
    let mut groups = rows(&report["choices"]).filter(|row| {
        read_reference(&row["source"]).as_ref() == Some(source)
            && row["id"]
                .as_str()
                .is_some_and(|id| id.starts_with(&prefix) && id.ends_with(&suffix))
    });
    let row = groups.next()?;
    (groups.next().is_none() && row["min"] == 1 && row["max"] == 1).then_some(row)
}

fn initial<'a>(report: &'a Value, group: &'a Value) -> Option<&'a str> {
    let [id] = report["retainedChoices"][group["id"].as_str()?]
        .as_array()?
        .as_slice()
    else {
        return None;
    };
    id.as_str()
}

fn projected_candidate(report_group: &Value, option_id: &str, reference: &EntryRef) -> bool {
    rows(&report_group["options"]).any(|row| {
        row["id"] == option_id
            && read_reference(&row["entry"]).as_ref() == Some(reference)
            && matches!(row["benefits"].as_array().map(Vec::as_slice), Some([benefit])
                if benefit["kind"] == "proficiency" && read_reference(&benefit["entry"]).as_ref() == Some(reference))
    })
}

fn competing_slot(
    report: &Value,
    source: &EntryRef,
    own_group: &Value,
    applies: impl Fn(&EntryRef) -> bool,
) -> bool {
    rows(&report["choices"]).any(|group| {
        let Some(id) = group["id"].as_str() else {
            return false;
        };
        group["id"] != own_group["id"]
            && read_reference(&group["source"]).as_ref() == Some(source)
            && rows(&group["options"]).any(|option| {
                rows(&report["retainedChoices"][id]).any(|selected| *selected == option["id"])
                    && rows(&option["benefits"]).any(|benefit| {
                        benefit["kind"] == "proficiency"
                            && read_reference(&benefit["entry"])
                                .is_some_and(|entry| applies(&entry))
                    })
            })
    })
}

struct Qualified {
    plan: Plan,
    initial: EntryRef,
    initial_aliases: Vec<EntryRef>,
    releases: BTreeMap<EntryRef, Uuid>,
    aliases: BTreeMap<EntryRef, Vec<EntryRef>>,
}

struct ResolvedCandidate {
    view: Candidate,
    release: Uuid,
    active: bool,
}

fn dynamic_candidates(catalogue: &[(Uuid, CatalogEntry)]) -> BTreeMap<String, ResolvedCandidate> {
    catalogue
        .iter()
        .filter(|(_, row)| is_skill_or_tool_proficiency(&row.kind, &row.data))
        .map(|(release, row)| {
            (
                row.reference.key(),
                ResolvedCandidate {
                    release: *release,
                    active: row.selectable,
                    view: Candidate {
                        reference: row.reference.clone(),
                        name: row.name.clone(),
                        category: if row.kind == "skill" {
                            Category::Skill
                        } else {
                            Category::Tool
                        },
                    },
                },
            )
        })
        .collect()
}

fn static_candidates<'a>(
    qualified: &'a BTreeMap<String, ResolvedCandidate>,
    group: &Value,
    authored: &[RestProficiencyOption<'_>],
) -> BTreeMap<String, &'a ResolvedCandidate> {
    authored
        .iter()
        .filter_map(|option| {
            let projected = rows(&group["options"]).find(|row| row["id"] == option.id)?;
            let reference = read_reference(&projected["entry"])?;
            if reference.entry_id != option.target
                || !projected_candidate(group, option.id, &reference)
            {
                return None;
            }
            Some((option.id.to_owned(), qualified.get(&reference.key())?))
        })
        .collect()
}

async fn qualified(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    sheet: &LockedSheet,
    refs: &[SheetReference],
) -> Result<Vec<Qualified>> {
    let pins: Vec<_> = active_pins(refs, &sheet.report).collect();
    if pins.is_empty() {
        return Ok(Vec::new());
    }
    let releases: Vec<_> = pins.iter().map(|pin| pin.release_id).collect();
    let entries: Vec<_> = pins.iter().map(|pin| &pin.entry_id).collect();
    let definitions: Vec<(Uuid, String, Value)> = sqlx::query_as(
        "SELECT e.release_id,e.entry_id,e.entry->'data'
         FROM unnest($1::uuid[], $2::text[]) AS p(release_id,entry_id)
         JOIN grimoria.catalog_entries e USING(release_id,entry_id)
         WHERE e.kind IN ('trait','feature') AND e.entry#>'{data,restProficiencyChoice}' IS NOT NULL",
    ).bind(releases).bind(entries).fetch_all(&mut **tx).await?;
    if definitions.is_empty() {
        return Ok(Vec::new());
    }
    let catalogue = crate::platform::builder::proficiency_catalog(
        tx,
        campaign,
        sheet.account_id,
        sheet.character_id,
    )
    .await?;
    let equivalences = proficiency_equivalences(
        &catalogue
            .iter()
            .map(|(_, row)| row.clone())
            .collect::<Vec<_>>(),
    );
    let canonical = |entry: &EntryRef| {
        equivalences
            .get(entry)
            .cloned()
            .unwrap_or_else(|| entry.clone())
    };
    let mut equivalent_groups: BTreeMap<_, Vec<_>> = BTreeMap::new();
    for (_, item) in &catalogue {
        equivalent_groups
            .entry(canonical(&item.reference))
            .or_default()
            .push(item.reference.clone());
    }
    let aliases = |reference: &EntryRef| {
        equivalent_groups
            .get(&canonical(reference))
            .into_iter()
            .flatten()
            .filter(|entry| *entry != reference)
            .cloned()
            .collect::<Vec<_>>()
    };
    let all_candidates = dynamic_candidates(&catalogue);
    let proficiencies = effective_training(&sheet.state, &sheet.report, refs);
    let temporary = temporary_training(&sheet.state, &sheet.report, refs);
    let mut output = Vec::new();
    for (release, id, declaration) in definitions {
        let Some(pin) = pins
            .iter()
            .find(|pin| pin.release_id == release && pin.entry_id == id)
        else {
            continue;
        };
        let Ok(Some(profile)) = rest_proficiency_profile(&declaration) else {
            continue;
        };
        let choice_group = profile.group;
        let source = entry_reference(pin);
        let Some(group) = builder_group(&sheet.report, &source, choice_group) else {
            continue;
        };
        let Some(initial_id) = initial(&sheet.report, group) else {
            continue;
        };
        let candidates = match profile.options {
            RestProficiencyOptions::Declared(authored) => {
                static_candidates(&all_candidates, group, &authored)
            }
            RestProficiencyOptions::Catalog => all_candidates
                .iter()
                .map(|(key, row)| (key.clone(), row))
                .collect(),
        };
        let Some(starting) = candidates.get(initial_id) else {
            continue;
        };
        let initial_reference = starting.view.reference.clone();
        let initial_aliases = aliases(&initial_reference);
        let is_initial =
            |entry: &EntryRef| *entry == initial_reference || initial_aliases.contains(entry);
        if !projected_candidate(group, initial_id, &initial_reference)
            || competing_slot(&sheet.report, &source, group, is_initial)
            || rows(&declaration["grants"]).any(|grant| {
                grant["kind"] == "proficiency"
                    && grant
                        .pointer("/entry/target")
                        .and_then(Value::as_str)
                        .is_some_and(|target| {
                            target == initial_reference.entry_id
                                || initial_aliases.iter().any(|entry| entry.entry_id == target)
                        })
            })
            || !rows(&sheet.report["grants"]).any(|grant| {
                grant["benefit"]["kind"] == "proficiency"
                    && read_reference(&grant["benefit"]["entry"])
                        .is_some_and(|entry| canonical(&entry) == canonical(&initial_reference))
                    && (read_reference(&grant["source"]).as_ref() == Some(&source)
                        || rows(&grant["alsoGrantedBy"])
                            .any(|row| read_reference(&row["source"]).as_ref() == Some(&source)))
            })
        {
            continue;
        }
        let persisted = saved(&sheet.state).find(|row| {
            row.source == source && row.group == choice_group && row.initial == initial_reference
        });
        let current = persisted
            .as_ref()
            .and_then(|row| {
                candidates
                    .values()
                    .find(|item| item.view.reference == row.selected)
            })
            .unwrap_or(starting);
        let mut available = Vec::new();
        let mut release_ids = BTreeMap::new();
        let mut candidate_aliases = BTreeMap::new();
        let mut excluded: BTreeSet<_> = proficiencies
            .iter()
            .filter_map(|row| row.entry.as_ref())
            .chain(&temporary)
            .map(canonical)
            .collect();
        excluded.insert(canonical(&current.view.reference));
        for row in candidates.values().filter(|item| item.active) {
            if excluded.insert(canonical(&row.view.reference)) {
                available.push(row.view.clone());
                release_ids.insert(row.view.reference.clone(), row.release);
                candidate_aliases.insert(row.view.reference.clone(), aliases(&row.view.reference));
            }
        }
        available.sort_by(|left, right| {
            left.name
                .cmp(&right.name)
                .then_with(|| left.reference.cmp(&right.reference))
        });
        output.push(Qualified {
            plan: Plan {
                source,
                group: choice_group.to_owned(),
                name: pin.name.clone(),
                current: current.view.clone(),
                candidates: available,
            },
            initial: initial_reference,
            initial_aliases,
            releases: release_ids,
            aliases: candidate_aliases,
        });
    }
    Ok(output)
}

pub(super) async fn prepare(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    sheet: &LockedSheet,
    refs: &[SheetReference],
    outcome: &mut Outcome,
) -> Result<()> {
    for row in qualified(tx, campaign, sheet, refs).await? {
        if !row.plan.candidates.is_empty() {
            outcome
                .pending
                .push(Choice::ReplaceRestProficiency { plan: row.plan });
        }
    }
    Ok(())
}

pub(super) async fn refreshed(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    sheet: &LockedSheet,
    refs: &[SheetReference],
    plan: &Plan,
) -> Result<Option<Plan>> {
    Ok(qualified(tx, campaign, sheet, refs)
        .await?
        .into_iter()
        .find(|row| row.plan.source == plan.source && row.plan.group == plan.group)
        .map(|row| row.plan))
}

pub(super) async fn apply(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    sheet: &mut LockedSheet,
    refs: &[SheetReference],
    plan: &Plan,
    selected: &EntryRef,
) -> Result<()> {
    let row = qualified(tx, campaign, sheet, refs)
        .await?
        .into_iter()
        .find(|row| {
            row.plan.source == plan.source
                && row.plan.group == plan.group
                && row.plan.current.reference == plan.current.reference
        })
        .ok_or_else(|| Problem::conflict("La competenza da sostituire è cambiata."))?;
    let release = row
        .releases
        .get(selected)
        .ok_or_else(|| Problem::conflict("La competenza selezionata non è più disponibile."))?;
    pin_reference(
        tx,
        campaign,
        sheet.account_id,
        sheet.character_id,
        *release,
        selected,
    )
    .await?;
    let mut previous: Vec<_> = saved(&sheet.state)
        .filter(|item| item.source != plan.source || item.group != plan.group)
        .collect();
    if *selected != row.initial {
        previous.push(RestProficiencySwap {
            source: plan.source.clone(),
            group: plan.group.clone(),
            choice_id: String::new(),
            initial: row.initial,
            selected: selected.clone(),
            initial_aliases: row.initial_aliases,
            selected_aliases: row.aliases.get(selected).cloned().unwrap_or_default(),
        });
    }
    sheet.state[FIELD] = json!(previous);
    Ok(())
}

fn active_swaps<'a>(
    state: &'a Value,
    report: &'a Value,
    refs: &'a [SheetReference],
) -> impl Iterator<Item = (RestProficiencySwap, u8)> + 'a {
    saved(state).filter_map(|mut choice| {
        if !active_pins(refs, report).any(|pin| same_reference(pin, &choice.source))
            || !refs.iter().any(|pin| same_reference(pin, &choice.selected))
        {
            return None;
        }
        let group = builder_group(report, &choice.source, &choice.group)?;
        let initial_id = initial(report, group)?;
        let option = rows(&group["options"]).find(|row| row["id"] == initial_id);
        if option
            .and_then(|row| read_reference(&row["entry"]))
            .as_ref()
            != Some(&choice.initial)
            || competing_slot(report, &choice.source, group, |entry| {
                choice.was_initial(entry)
            })
        {
            return None;
        }
        let level = group["level"]
            .as_u64()
            .and_then(|value| u8::try_from(value).ok())?;
        choice.choice_id = group["id"].as_str()?.to_owned();
        Some((choice, level))
    })
}

pub(in crate::platform) fn active_rest_proficiencies(
    state: &Value,
    report: &Value,
    refs: &[SheetReference],
) -> Vec<RestProficiencySwap> {
    active_swaps(state, report, refs)
        .map(|(choice, _)| choice)
        .collect()
}

pub(in crate::platform) fn effective_training(
    state: &Value,
    report: &Value,
    refs: &[SheetReference],
) -> Vec<Proficiency> {
    let mut result: Vec<Proficiency> = rows(&report["stats"]["proficiencies"])
        .filter_map(|row| serde_json::from_value(row.clone()).ok())
        .collect();
    for (choice, _) in active_swaps(state, report, refs) {
        if !result.iter().any(|row| {
            row.entry
                .as_ref()
                .is_some_and(|entry| choice.was_initial(entry))
                && row.sources.contains(&choice.source)
        }) {
            continue;
        }
        result.retain_mut(|row| {
            if row
                .entry
                .as_ref()
                .is_some_and(|entry| choice.was_initial(entry))
            {
                row.sources.retain(|source| source != &choice.source);
                return !row.sources.is_empty() || !row.expertise_sources.is_empty();
            }
            true
        });
        let expertise: BTreeSet<_> = rows(&report["grants"])
            .filter(|grant| {
                grant["benefit"]["kind"] == "expertise"
                    && read_reference(&grant["benefit"]["entry"])
                        .is_some_and(|entry| choice.is_selected(&entry))
            })
            .flat_map(|grant| std::iter::once(grant).chain(rows(&grant["alsoGrantedBy"])))
            .filter_map(|origin| read_reference(&origin["source"]))
            .filter(|source| refs.iter().any(|pin| same_reference(pin, source)))
            .collect();
        if let Some(row) = result.iter_mut().find(|row| {
            row.entry
                .as_ref()
                .is_some_and(|entry| choice.is_selected(entry))
        }) {
            if !row.sources.contains(&choice.source) {
                row.sources.push(choice.source);
            }
            for source in expertise {
                if !row.expertise_sources.contains(&source) {
                    row.expertise_sources.push(source);
                }
            }
        } else {
            result.push(Proficiency {
                key: choice.selected.entry_id.clone(),
                entry: Some(choice.selected),
                sources: vec![choice.source],
                expertise_sources: expertise.into_iter().collect(),
            });
        }
    }
    result
}

pub(in crate::platform) fn apply_training_grants(
    state: &Value,
    report: &Value,
    refs: &[SheetReference],
    grants: &mut Vec<AppliedGrant>,
) {
    for (choice, level) in active_swaps(state, report, refs) {
        grants.retain_mut(|grant| {
            if !matches!(&grant.benefit, Benefit::Proficiency { entry } if choice.was_initial(entry)) {
                return true;
            }
            grant.also_granted_by.retain(|origin| origin.source != choice.source);
            if grant.source != choice.source {
                return true;
            }
            if grant.also_granted_by.is_empty() {
                return false;
            }
            let origin = grant.also_granted_by.remove(0);
            grant.source = origin.source;
            grant.level = origin.level;
            true
        });
        grants.push(AppliedGrant {
            source: choice.source,
            level,
            grant_path: None,
            benefit: Benefit::Proficiency {
                entry: choice.selected,
            },
            also_granted_by: Vec::new(),
        });
    }
}

pub(super) fn summaries(state: &Value) -> impl Iterator<Item = Summary> + '_ {
    saved(state).map(|choice| Summary {
        source: choice.source,
        option: Some(choice.selected),
        proficiency_count: 1,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reference(id: &str) -> EntryRef {
        EntryRef {
            entry_id: id.into(),
            pack_id: "demo.core".into(),
            pack_version: "1.0.0".into(),
            revision: 1,
        }
    }

    fn pin(reference: &EntryRef, kind: &str) -> SheetReference {
        SheetReference {
            pack_id: reference.pack_id.clone(),
            pack_version: reference.pack_version.clone(),
            entry_id: reference.entry_id.clone(),
            release_id: Uuid::nil(),
            revision: reference.revision,
            name: reference.entry_id.clone(),
            source_name: String::new(),
            kind: kind.into(),
            proficiency_category: None,
            equipment_data: None,
            spell_level: None,
            casting_ability: None,
            casting_pact: false,
            species_movement: None,
            species_sizes: None,
            class_saves: None,
            unattuned_item_charges: None,
            resource_full_recovery: None,
        }
    }

    #[test]
    fn a_swap_preserves_permanent_origins_and_expertise_after_advancement() {
        let source = reference("trait.demo.practice");
        let permanent = reference("feature.demo.permanent");
        let expert = reference("feature.demo.expert");
        let skill = reference("skill.demo.perception");
        let tool = reference("equipment.demo.smith-tools");
        let group = format!("{}/origin/training", source.key());
        let build_grant = json!({"source":source,"level":1,"benefit":{"kind":"proficiency","entry":skill},
            "alsoGrantedBy":[{"source":permanent,"level":5}]});
        let report = json!({
            "choices":[{"id":group,"source":source,"min":1,"max":1,"level":1,
                "options":[{"id":"perception","entry":skill,
                            "benefits":[{"kind":"proficiency","entry":skill}]}]}],
            "retainedChoices":{(group):["perception"]},
            "grants":[{"source":source,"level":1,"benefit":{"kind":"entry","entry":source,"quantity":1}},build_grant],
            "stats":{"proficiencies":[{"key":skill.entry_id,"entry":skill,
                "sources":[source,permanent],"expertiseSources":[expert]}]}
        });
        let state =
            json!({(FIELD):[{"source":source,"group":"training","initial":skill,"selected":tool}]});
        let references = [
            pin(&source, "trait"),
            pin(&skill, "skill"),
            pin(&tool, "equipment"),
        ];
        let effective = effective_training(&state, &report, &references);
        assert_eq!(effective.len(), 2);
        assert_eq!(effective[0].sources, vec![permanent.clone()]);
        assert_eq!(effective[0].expertise_sources, vec![expert]);
        assert_eq!(effective[1].entry.as_ref(), Some(&tool));
        assert_eq!(effective[1].sources, vec![source.clone()]);
        let mut grants = vec![serde_json::from_value(build_grant).unwrap()];
        apply_training_grants(&state, &report, &references, &mut grants);
        assert_eq!(grants[0].source, permanent);
        assert_eq!(grants[0].level, 5);
        assert_eq!(grants[1].source, source);
        assert_eq!(grants[1].benefit, Benefit::Proficiency { entry: tool });

        let unverified_replacement = effective_training(&state, &report, &references[..2]);
        assert_eq!(unverified_replacement.len(), 1);
        assert_eq!(unverified_replacement[0].sources.len(), 2);
    }
}
