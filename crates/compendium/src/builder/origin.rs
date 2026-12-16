use std::{
    borrow::Cow,
    collections::{BTreeMap, BTreeSet},
};

use serde_json::{Value, json};

use super::mechanics::values;
use super::{
    Catalog, CatalogEntry, Diagnostic, Modifier, OriginAbilityCombination, OriginAbilityPlan,
};

pub(super) const ORIGIN_FEAT_CHOICE: &str = "origin-feat";

pub(super) const ABILITIES: [&str; 6] = ["str", "dex", "con", "int", "wis", "cha"];
const ABILITY_LABELS: [&str; 6] = ["FOR", "DES", "COS", "INT", "SAG", "CAR"];

type Allocation = [u8; 6];

#[derive(Clone, Debug)]
struct DeclaredAllocation {
    increases: Allocation,
    choices: BTreeMap<String, Vec<String>>,
}

fn increase(stat: &str, operation: &str, value: f64, unconditional: bool) -> Option<(usize, f64)> {
    if operation != "add" || !unconditional || value <= 0.0 {
        return None;
    }
    let ability = stat.strip_prefix("ability.")?;
    ABILITIES
        .iter()
        .position(|key| *key == ability)
        .map(|index| (index, value))
}

pub(super) fn modifier_increase(modifier: &Modifier) -> Option<(usize, f64)> {
    use super::ModifierOperation;
    if modifier.operation != ModifierOperation::Add {
        return None;
    }
    increase(
        &modifier.stat,
        "add",
        modifier.value,
        modifier.condition.is_none(),
    )
}

pub(super) fn raw_increase(modifier: &Value) -> Option<(usize, f64)> {
    increase(
        modifier["stat"].as_str()?,
        modifier["operation"].as_str()?,
        modifier["value"].as_f64()?,
        modifier["condition"].is_null(),
    )
}

pub(super) fn grant_increase(grant: &Value) -> Option<(usize, f64)> {
    (grant["kind"] == "modifier")
        .then(|| raw_increase(&grant["modifier"]))
        .flatten()
}

fn option_increases_ability(option: &Value) -> bool {
    values(option, "grants")
        .iter()
        .any(|grant| grant_increase(grant).is_some())
        || values(option, "choices").iter().any(grants_ability)
}

fn grants_ability(group: &Value) -> bool {
    values(group, "options")
        .iter()
        .any(option_increases_ability)
}

fn selected_origin_group(
    source: &str,
    scope: &str,
    group: &Value,
    selected: &BTreeMap<String, Vec<String>>,
    affected: &mut BTreeSet<String>,
) {
    let Some(id) = group["id"].as_str() else {
        return;
    };
    let key = format!("{source}/{scope}/{id}");
    for option in values(group, "options")
        .iter()
        .filter(|option| option_increases_ability(option))
    {
        let Some(id) = option["id"].as_str() else {
            continue;
        };
        if selected
            .get(&key)
            .is_some_and(|ids| ids.iter().any(|value| value == id))
        {
            affected.insert(key.clone());
        }
        let nested_scope = format!("{key}/{id}");
        for child in values(option, "choices") {
            selected_origin_group(source, &nested_scope, child, selected, affected);
        }
    }
}

pub(super) fn note_superseded_selections(
    row: &CatalogEntry,
    scope: &str,
    selected: &BTreeMap<String, Vec<String>>,
    affected: &mut BTreeSet<String>,
) {
    if !matches!(
        (row.kind.as_str(), row.edition.as_str()),
        ("species" | "lineage", "2014")
    ) || selected.is_empty()
    {
        return;
    }
    let source = row.reference.key();
    for index in 1..=values(&row.data, "abilityOptions").len() {
        let key = format!("{source}/{scope}/ability-increase-{index}");
        if selected.get(&key).is_some_and(|ids| !ids.is_empty()) {
            affected.insert(key);
        }
    }
    for group in values(&row.data, "choices")
        .iter()
        .filter(|group| grants_ability(group))
    {
        selected_origin_group(&source, scope, group, selected, affected);
    }
}

fn strip_choice(group: &mut Value) -> bool {
    let Some(options) = group["options"].as_array_mut() else {
        return true;
    };
    let mut retain = false;
    for option in options {
        let had_increase = option_increases_ability(option);
        if let Some(grants) = option.get_mut("grants").and_then(Value::as_array_mut) {
            grants.retain(|grant| grant_increase(grant).is_none());
        }
        if let Some(choices) = option.get_mut("choices").and_then(Value::as_array_mut) {
            choices.retain_mut(strip_choice);
        }
        retain |= !had_increase
            || !option["entry"].is_null()
            || !values(option, "grants").is_empty()
            || !values(option, "choices").is_empty();
    }
    retain
}

fn strip_increases(data: &mut Value) {
    if let Some(object) = data.as_object_mut() {
        object.remove("abilityOptions");
    }
    if let Some(modifiers) = data.get_mut("modifiers").and_then(Value::as_array_mut) {
        modifiers.retain(|modifier| raw_increase(modifier).is_none());
    }
    if let Some(grants) = data.get_mut("grants").and_then(Value::as_array_mut) {
        grants.retain(|grant| grant_increase(grant).is_none());
    }
    if let Some(groups) = data.get_mut("choices").and_then(Value::as_array_mut) {
        groups.retain_mut(strip_choice);
    }
}

fn declares_increases(data: &Value) -> bool {
    !values(data, "abilityOptions").is_empty()
        || values(data, "modifiers")
            .iter()
            .any(|modifier| raw_increase(modifier).is_some())
        || values(data, "grants")
            .iter()
            .any(|grant| grant_increase(grant).is_some())
        || values(data, "choices").iter().any(grants_ability)
}

/// Validate a new background selection for the guided 2024 ruleset.
/// The caller checks visibility and continuity of an already stored revision.
pub fn guided_background_issue(
    edition: &str,
    homebrew: bool,
    data: &Value,
) -> Option<&'static str> {
    let has_increases = declares_increases(data);
    let declares_none = data["originAbilityIncreases"] == "none";
    if declares_none && has_increases {
        return Some("La revisione dichiara aumenti di caratteristica e indica che sono assenti.");
    }
    if homebrew {
        match data["guidedCompatibility"].as_str() {
            Some("historical") => {
                return Some("Questo background homebrew è dichiarato per le regole precedenti.");
            }
            Some("2024") if edition != "2024" || has_increases || declares_none => return None,
            _ => {}
        }
    }
    match (edition, has_increases, declares_none) {
        ("2014", false, _) => Some(
            "Questo background attende un adattamento alle regole 2024. Il Dungeon Master può verificare i manuali attivi.",
        ),
        ("2024", false, false) => Some(
            "La revisione di questo background 2024 deve ancora dichiarare gli aumenti previsti, anche se sono assenti.",
        ),
        ("2014" | "2024", true, _) if with_modern_allocation(data).is_none() => Some(
            "Questa revisione del background deve dichiarare le distribuzioni previste su tre caratteristiche.",
        ),
        _ => None,
    }
}

fn allocations(eligible: &[usize]) -> BTreeSet<Allocation> {
    let mut allocations = BTreeSet::new();
    for (offset, &first) in eligible.iter().enumerate() {
        for &second in eligible {
            if first != second {
                let mut split = [0; 6];
                split[first] = 2;
                split[second] = 1;
                allocations.insert(split);
            }
        }
        for (next, &second) in eligible.iter().enumerate().skip(offset + 1) {
            for &third in &eligible[next + 1..] {
                let mut spread = [0; 6];
                spread[first] = 1;
                spread[second] = 1;
                spread[third] = 1;
                allocations.insert(spread);
            }
        }
    }
    allocations
}

fn allocation(grants: &[Value]) -> Option<Allocation> {
    let mut result = [0; 6];
    for grant in grants {
        let (index, amount) = grant_increase(grant)?;
        if result[index] != 0 || !matches!(amount, 1.0 | 2.0) {
            return None;
        }
        result[index] = amount as u8;
    }
    Some(result)
}

fn allocation_label(allocation: &Allocation) -> String {
    allocation
        .iter()
        .enumerate()
        .filter(|&(_, amount)| *amount > 0)
        .map(|(index, amount)| format!("{} +{amount}", ABILITY_LABELS[index]))
        .collect::<Vec<_>>()
        .join(", ")
}

fn set_default_label(value: &mut Value, label: impl Into<String>) {
    if value["label"].is_null() {
        value["label"] = Value::String(label.into());
    }
}

// Existing packs supply a single exclusive choice, possibly with exclusive
// subgroups. Keep those IDs so their saved selections can still replay.
fn declared_allocations(
    group: &mut Value,
    path: Option<(&str, &str)>,
) -> Option<Vec<DeclaredAllocation>> {
    if group["min"] != 1
        || group["max"] != 1
        || !group["selectionTrack"].is_null()
        || group["dynamic"] == true
        || group["equipment"] == true
    {
        return None;
    }
    let group_id = group["id"].as_str()?;
    let key = path.map(|(source, scope)| format!("{source}/{scope}/{group_id}"));
    group["step"] = "abilities".into();
    set_default_label(group, "Aumenti di caratteristica");
    let mut result = Vec::new();
    let mut ids = BTreeSet::new();
    for option in group.get_mut("options")?.as_array_mut()? {
        let id = option["id"].as_str()?.to_owned();
        if !ids.insert(id.clone())
            || !option["entry"].is_null()
            || !option["resolvedEntry"].is_null()
            || !option["excludeTrack"].is_null()
            || !option["requiresTrack"].is_null()
            || !values(option, "prerequisites").is_empty()
        {
            return None;
        }
        let grants = values(option, "grants");
        if !grants.is_empty() && values(option, "choices").is_empty() {
            let allocation = allocation(grants)?;
            set_default_label(option, allocation_label(&allocation));
            let choices = key
                .iter()
                .map(|key| (key.clone(), vec![id.clone()]))
                .collect();
            result.push(DeclaredAllocation {
                increases: allocation,
                choices,
            });
        } else if grants.is_empty() && values(option, "choices").len() == 1 {
            let nested_scope = key.as_ref().map(|key| format!("{key}/{id}"));
            let mut nested = declared_allocations(
                option.get_mut("choices")?.get_mut(0)?,
                path.zip(nested_scope.as_deref())
                    .map(|((source, _), scope)| (source, scope)),
            )?;
            let label = if nested.iter().all(|plan| plan.increases.contains(&2)) {
                "Distribuisci +2 e +1"
            } else {
                "Distribuisci +1 a tre caratteristiche"
            };
            set_default_label(option, label);
            if let Some(key) = &key {
                for plan in &mut nested {
                    plan.choices.insert(key.clone(), vec![id.clone()]);
                }
            }
            result.extend(nested);
        } else {
            return None;
        }
    }
    Some(result)
}

fn valid_modern_plan(data: &mut Value) -> bool {
    if !values(data, "abilityOptions").is_empty()
        || values(data, "modifiers")
            .iter()
            .any(|modifier| raw_increase(modifier).is_some())
        || values(data, "grants")
            .iter()
            .any(|grant| grant_increase(grant).is_some())
    {
        return false;
    }
    let Some(groups) = data.get_mut("choices").and_then(Value::as_array_mut) else {
        return false;
    };
    let mut groups = groups.iter_mut().filter(|group| grants_ability(group));
    let Some(group) = groups.next() else {
        return false;
    };
    if groups.next().is_some() {
        return false;
    }
    let Some(plans) = declared_allocations(group, None) else {
        return false;
    };
    let eligible: Vec<_> = (0..ABILITIES.len())
        .filter(|&index| plans.iter().any(|plan| plan.increases[index] > 0))
        .collect();
    eligible.len() == 3
        && plans.len() == 7
        && plans
            .into_iter()
            .map(|plan| plan.increases)
            .collect::<BTreeSet<_>>()
            == allocations(&eligible)
}

fn with_modern_allocation(data: &Value) -> Option<Value> {
    let mut definition = data.clone();
    valid_modern_plan(&mut definition).then_some(definition)
}

pub(super) fn ability_plan(catalog: &Catalog<'_>, row: &CatalogEntry) -> Option<OriginAbilityPlan> {
    let data = prepare(catalog, row, &mut Vec::new());
    let mut groups = values(&data, "choices")
        .iter()
        .filter(|group| grants_ability(group));
    let mut group = groups.next()?.clone();
    if groups.next().is_some()
        || (!group["step"].is_null() && group["step"] != "abilities")
        || group["equipment"] == true
        || !values(&data, "abilityOptions").is_empty()
        || values(&data, "modifiers")
            .iter()
            .any(|modifier| raw_increase(modifier).is_some())
        || values(&data, "grants")
            .iter()
            .any(|grant| grant_increase(grant).is_some())
    {
        return None;
    }
    let plans = declared_allocations(&mut group, Some((&row.reference.key(), "background")))?;
    let eligible: Vec<_> = (0..ABILITIES.len())
        .filter(|&index| plans.iter().any(|plan| plan.increases[index] > 0))
        .collect();
    let expected = allocations(&eligible);
    if !matches!(eligible.len(), 3 | 6)
        || plans.len() != expected.len()
        || plans
            .iter()
            .map(|plan| plan.increases)
            .collect::<BTreeSet<_>>()
            != expected
    {
        return None;
    }
    Some(OriginAbilityPlan {
        source: row.reference.clone(),
        eligible: eligible.into_iter().map(|index| ABILITIES[index]).collect(),
        combinations: plans
            .into_iter()
            .map(|plan| OriginAbilityCombination {
                increases: ABILITIES
                    .into_iter()
                    .zip(plan.increases)
                    .filter(|(_, amount)| *amount > 0)
                    .map(|(key, amount)| (key.to_owned(), i32::from(amount)))
                    .collect(),
                choices: plan.choices,
            })
            .collect(),
    })
}

fn add_choice(data: &mut Value, choice: Value) {
    let choices = &mut data["choices"];
    if let Some(choices) = choices.as_array_mut() {
        choices.push(choice);
    } else {
        *choices = json!([choice]);
    }
}

fn fallback_abilities() -> Value {
    let options: Vec<_> = allocations(&[0, 1, 2, 3, 4, 5])
        .into_iter()
        .map(|plan| {
            let changes: Vec<_> = ABILITIES
                .into_iter()
                .zip(plan)
                .filter(|(_, amount)| *amount > 0)
                .collect();
            let id = changes
                .iter()
                .map(|(ability, amount)| format!("{ability}-{amount}"))
                .collect::<Vec<_>>()
                .join("-");
            let grants: Vec<_> = changes.iter().map(|(ability, amount)| json!({
            "kind": "modifier",
            "modifier": {"stat": format!("ability.{ability}"), "operation": "add", "value": amount}
        })).collect();
            json!({"id": id, "label": allocation_label(&plan), "grants": grants})
        })
        .collect();
    json!({
        "id": "origin-ability-increases", "label": "Aumenti di caratteristica",
        "step": "abilities", "min": 1, "max": 1, "options": options
    })
}

fn feat_target(target: &Value) -> bool {
    target["target"]
        .as_str()
        .is_some_and(|id| id.starts_with("feat."))
}

fn feat_grants(row: &Value) -> bool {
    values(row, "grants")
        .iter()
        .any(|grant| grant["kind"] == "entry" && feat_target(&grant["entry"]))
}

fn choice_provides_feat(group: &Value) -> bool {
    let minimum = group["min"].as_u64().unwrap_or_default();
    let options = values(group, "options");
    minimum > 0
        && options.len() as u64 >= minimum
        && (options
            .iter()
            .filter(|option| {
                !feat_target(&option["entry"])
                    && !feat_grants(option)
                    && !values(option, "choices").iter().any(choice_provides_feat)
            })
            .count() as u64)
            < minimum
}

fn provides_feat(row: &CatalogEntry) -> bool {
    values(&row.data, "feats").iter().any(feat_target)
        || feat_grants(&row.data)
        || row
            .relations
            .iter()
            .any(|edge| edge.kind == "grants" && edge.target.starts_with("feat."))
        || values(&row.data, "choices")
            .iter()
            .any(choice_provides_feat)
}

fn fallback_feat(catalog: &Catalog<'_>) -> Value {
    // Authorized pins participate in replay. The standard choice evaluator
    // hides unselected pins and rejects them as new choices.
    let options: Vec<_> = catalog
        .entries()
        .filter(|entry| {
            entry.kind == "feat" && matches!(entry.data["category"].as_str(), Some("O" | "origin"))
        })
        .map(|entry| json!({"id": entry.reference.key(), "resolvedEntry": entry.reference}))
        .collect();
    json!({
        "id": ORIGIN_FEAT_CHOICE, "label": "Talento di origine", "step": "features",
        "min": 1, "max": 1, "dynamic": true, "options": options
    })
}

pub(super) fn background_matches(row: &CatalogEntry) -> bool {
    row.kind == "background" && matches!(row.edition.as_str(), "2014" | "2024")
}

pub(super) fn prepare<'a>(
    catalog: &Catalog<'_>,
    row: &'a CatalogEntry,
    issues: &mut Vec<Diagnostic>,
) -> Cow<'a, Value> {
    match (row.kind.as_str(), row.edition.as_str()) {
        ("species" | "lineage", "2014") if declares_increases(&row.data) => {
            let mut data = row.data.clone();
            strip_increases(&mut data);
            Cow::Owned(data)
        }
        ("background", "2014") => {
            let has_increases = declares_increases(&row.data);
            let mut data = if has_increases {
                with_modern_allocation(&row.data).unwrap_or_else(|| row.data.clone())
            } else {
                row.data.clone()
            };
            if !has_increases && data["originAbilityIncreases"] != "none" {
                add_choice(&mut data, fallback_abilities());
            }
            if !provides_feat(row) {
                add_choice(&mut data, fallback_feat(catalog));
            }
            Cow::Owned(data)
        }
        ("background", "2024") if declares_increases(&row.data) => {
            if let Some(definition) = with_modern_allocation(&row.data) {
                return Cow::Owned(definition);
            }
            if row.homebrew && row.data["guidedCompatibility"] == "2024" {
                return Cow::Borrowed(&row.data);
            }
            let mut data = row.data.clone();
            issues.push(Diagnostic::new(
                "/background",
                "invalid_origin_ability_allocation",
                "Il background deve dichiarare le distribuzioni previste su tre caratteristiche.",
            ));
            strip_increases(&mut data);
            Cow::Owned(data)
        }
        _ => Cow::Borrowed(&row.data),
    }
}

pub(super) fn exceeds_cap(index: usize, increase: f64, scores: &BTreeMap<String, i32>) -> bool {
    increase > 0.0
        && scores
            .get(ABILITIES[index])
            .is_some_and(|score| f64::from(*score) + increase > 20.0)
}
