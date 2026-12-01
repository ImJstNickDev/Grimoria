use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use super::{
    BuilderInput, BuilderResult, Catalog, Diagnostic, EntryRef, OriginRules, choices, origin,
};

type Increases = BTreeMap<String, i32>;
type Selections = BTreeMap<String, Vec<String>>;

pub const INVALID_ALLOCATION: &str = "invalid_draft_origin_ability_allocation";

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OriginAbilityAllocation {
    pub source: EntryRef,
    pub increases: Increases,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OriginAbilityCombination {
    pub increases: Increases,
    pub choices: Selections,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OriginAbilityPlan {
    pub source: EntryRef,
    pub eligible: Vec<&'static str>,
    pub combinations: Vec<OriginAbilityCombination>,
}

impl OriginAbilityPlan {
    fn has_complete_choices(&self, input: &BuilderInput) -> bool {
        self.combinations.iter().any(|combination| {
            fits_base(&combination.increases, input)
                && combination
                    .choices
                    .iter()
                    .all(|(id, selection)| input.choices.get(id) == Some(selection))
        })
    }

    fn group_ids(&self) -> BTreeSet<&str> {
        self.combinations
            .iter()
            .flat_map(|plan| plan.choices.keys().map(String::as_str))
            .collect()
    }
}

fn fits_base(increases: &Increases, input: &BuilderInput) -> bool {
    let Some(abilities) = &input.abilities else {
        return true;
    };
    increases.iter().all(|(key, amount)| {
        abilities
            .scores
            .get(key)
            .is_none_or(|score| *amount <= 20i32.saturating_sub(*score))
    })
}

fn keep_dependent_choices(
    catalog: &Catalog<'_>,
    input: &mut BuilderInput,
    result: &mut BuilderResult,
    groups: &BTreeSet<&str>,
    available: impl Iterator<Item = Selections>,
) {
    // Reuse the regular evaluator so selectors and replacement requests only
    // survive if they would be accepted by an authorized, legal distribution.
    if (input.choices == result.retained_choices
        && input.replacements == result.retained_replacements)
        || !result
            .issues
            .iter()
            .any(|issue| issue.code == "prerequisite")
    {
        return;
    }
    let mut retained = BTreeMap::<String, BTreeSet<String>>::new();
    for selection in available {
        input.choices.extend(selection);
        let alternative = choices::evaluate(catalog, input, 0, false);
        for (id, selections) in alternative.retained_choices {
            if !groups.contains(id.as_str()) {
                retained.entry(id).or_default().extend(selections);
            }
        }
        result
            .retained_replacements
            .extend(alternative.retained_replacements);
        if input
            .choices
            .iter()
            .filter(|(id, _)| !groups.contains(id.as_str()))
            .all(|(id, selections)| {
                retained.get(id).is_some_and(|approved| {
                    selections
                        .iter()
                        .all(|selection| approved.contains(selection))
                })
            })
            && input.replacements == result.retained_replacements
        {
            break;
        }
        input.choices.retain(|id, _| !groups.contains(id.as_str()));
    }
    for (id, selections) in retained {
        let current = result.retained_choices.entry(id.clone()).or_default();
        let mut allowed: BTreeSet<_> = current.iter().cloned().chain(selections).collect();
        *current = input.choices[&id]
            .iter()
            .filter(|selection| allowed.remove(*selection))
            .cloned()
            .collect();
    }
}

fn report_remaining(
    catalog: &Catalog<'_>,
    input: &BuilderInput,
    result: &mut BuilderResult,
    plan: &OriginAbilityPlan,
    remaining: i32,
) {
    let groups = plan.group_ids();
    result.complete = false;
    result
        .issues
        .retain(|issue| !groups.contains(issue.path.as_str()) || issue.code != "required_choices");
    let message = if remaining == 1 {
        "Assegna ancora un punto di origine.".into()
    } else {
        format!("Assegna ancora {remaining} punti di origine.")
    };
    result.issues.push(Diagnostic::new(
        "/abilities",
        "incomplete_origin_ability_allocation",
        message,
    ));
    if input.choices != result.retained_choices
        || input.replacements != result.retained_replacements
    {
        let mut prepared = input.clone();
        prepared
            .choices
            .retain(|id, _| !groups.contains(id.as_str()));
        keep_dependent_choices(
            catalog,
            &mut prepared,
            result,
            &groups,
            plan.combinations
                .iter()
                .filter(|combination| fits_base(&combination.increases, input))
                .map(|combination| combination.choices.clone()),
        );
    }
}

fn evaluate_vector(
    catalog: &Catalog<'_>,
    input: &BuilderInput,
    allocation: &OriginAbilityAllocation,
    plan: &OriginAbilityPlan,
) -> BuilderResult {
    let mut prepared = input.clone();
    let groups = plan.group_ids();
    prepared
        .choices
        .retain(|id, _| !groups.contains(id.as_str()));
    let increases: Increases = allocation
        .increases
        .iter()
        .filter(|(_, amount)| **amount != 0)
        .map(|(key, amount)| (key.clone(), *amount))
        .collect();
    let completion = plan.combinations.iter().find(|combination| {
        fits_base(&combination.increases, input)
            && increases.iter().all(|(key, amount)| {
                *amount > 0
                    && combination
                        .increases
                        .get(key)
                        .is_some_and(|max| amount <= max)
            })
    });
    if let Some(complete) = completion.filter(|combination| combination.increases == increases) {
        prepared.choices.extend(complete.choices.clone());
        return choices::evaluate(catalog, &prepared, 0, false);
    }
    let mut result = choices::evaluate(catalog, &prepared, 0, false);
    if completion.is_none() && !increases.is_empty() {
        result.complete = false;
        result.issues.push(invalid());
        return result;
    }
    let remaining = 3 - increases.values().sum::<i32>();
    if !increases.is_empty() {
        result.draft_origin_ability_allocation = Some(OriginAbilityAllocation {
            source: allocation.source.clone(),
            increases,
        });
    }
    report_remaining(catalog, &prepared, &mut result, plan, remaining);
    result
}

pub(super) fn evaluate(
    catalog: &Catalog<'_>,
    input: &BuilderInput,
    saved_allocation: Option<&OriginAbilityAllocation>,
) -> BuilderResult {
    let background = input
        .background
        .as_ref()
        .and_then(|reference| catalog.get(reference))
        .filter(|row| {
            row.selectable
                && row.kind == "background"
                && input.origin_rules == OriginRules::Compatibility2024
        });
    let requested = input.origin_ability_allocation.as_ref();
    let Some(plan) = background.and_then(|row| origin::ability_plan(catalog, row)) else {
        let mut result = choices::evaluate(catalog, input, 0, false);
        if background.is_some()
            && requested
                .is_some_and(|allocation| input.background.as_ref() == Some(&allocation.source))
        {
            result.complete = false;
            result.issues.push(invalid());
        }
        return result;
    };
    let complete = plan.has_complete_choices(input);
    let requested = requested.or(saved_allocation.filter(|_| !complete));
    let mut result =
        if let Some(allocation) = requested.filter(|allocation| allocation.source == plan.source) {
            evaluate_vector(catalog, input, allocation, &plan)
        } else {
            let mut result = choices::evaluate(catalog, input, 0, false);
            if !complete {
                report_remaining(catalog, input, &mut result, &plan, 3);
            }
            result
        };
    result.origin_ability_plan = Some(plan);
    result
}

fn invalid() -> Diagnostic {
    Diagnostic::new(
        "/abilities",
        INVALID_ALLOCATION,
        "Distribuisci tre punti tra le caratteristiche indicate, rispettando il limite di 20.",
    )
}
