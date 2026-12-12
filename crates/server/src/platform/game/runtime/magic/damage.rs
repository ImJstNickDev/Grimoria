//! Physical damage pools that share one roll and one event per recipient.
use super::*;
use grimoria_compendium::{
    hit_points::{DamageBasis, DamagePart, DamageType},
    magic::{DamageRoll, PhysicalDie},
};

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ComponentResult {
    #[serde(rename = "type")]
    damage_type: DamageType,
    total: i32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    dice: Vec<PhysicalDie>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct RecordedComponent {
    #[serde(rename = "type")]
    damage_type: DamageType,
    original_type: DamageType,
    total: i32,
    dice_count: usize,
}

pub(super) fn record(
    pattern: &[DamageRoll],
    reports: &[ComponentResult],
    reported_total: i32,
    effect: &Value,
) -> Result<(Vec<RecordedComponent>, Vec<PhysicalDie>)> {
    if reports.len() != pattern.len() {
        return Err(Problem::bad(
            "Indica il tiro fisico di ogni componente del danno.",
        ));
    }
    let from = serde_json::from_value::<DamageType>(effect["fromDamage"].clone()).ok();
    let to = serde_json::from_value::<DamageType>(effect["toDamage"].clone()).ok();
    let mut recorded = Vec::with_capacity(pattern.len());
    let mut dice = Vec::new();
    for (roll, report) in pattern.iter().zip(reports) {
        let count = i32::from(roll.count);
        let bonus = i32::from(roll.bonus);
        if !roll.types.contains(&report.damage_type)
            || !(count + bonus..=count * i32::from(roll.sides) + bonus).contains(&report.total)
            || !report.dice.is_empty()
                && (report.dice.len() != usize::from(roll.count)
                    || report
                        .dice
                        .iter()
                        .any(|d| d.sides != roll.sides || !d.valid())
                    || report.dice.iter().map(|d| i32::from(d.value)).sum::<i32>() + bonus
                        != report.total)
        {
            return Err(Problem::bad(
                "Tipo, dadi o totale non corrispondono alla componente.",
            ));
        }
        let damage_type = if from == Some(report.damage_type) {
            to.unwrap_or(report.damage_type)
        } else {
            report.damage_type
        };
        recorded.push(RecordedComponent {
            damage_type,
            original_type: report.damage_type,
            total: report.total,
            dice_count: report.dice.len(),
        });
        dice.extend_from_slice(&report.dice);
    }
    if recorded.iter().map(|part| part.total).sum::<i32>() != reported_total {
        return Err(Problem::bad(
            "Il totale deve corrispondere alla somma delle componenti.",
        ));
    }
    Ok((recorded, dice))
}

pub(super) fn reroll(
    entry: &mut Value,
    original: &[PhysicalDie],
    dice: &[PhysicalDie],
) -> Result<()> {
    let Some(components) = entry.get_mut("damageComponents") else {
        return Ok(());
    };
    let mut parts: Vec<RecordedComponent> =
        serde_json::from_value(components.clone()).map_err(|_| Problem::internal())?;
    let mut offset = 0;
    for part in &mut parts {
        let end = offset + part.dice_count;
        let before = original.get(offset..end).ok_or_else(Problem::internal)?;
        let after = dice.get(offset..end).ok_or_else(Problem::internal)?;
        part.total += before
            .iter()
            .zip(after)
            .map(|(before, after)| i32::from(after.value) - i32::from(before.value))
            .sum::<i32>();
        offset = end;
    }
    if offset != dice.len() {
        return Err(Problem::internal());
    }
    *components = json!(parts);
    Ok(())
}

pub(super) fn monotype(components: &Value, rolled: u32) -> Result<Option<DamageType>> {
    let parts: Vec<RecordedComponent> =
        serde_json::from_value(components.clone()).map_err(|_| Problem::internal())?;
    let Some(first) = parts.first() else {
        return Ok(None);
    };
    let kind = first.damage_type;
    if parts
        .iter()
        .any(|part| part.damage_type != kind || part.total < 0)
    {
        return Ok(None);
    }
    let total = parts.iter().map(|part| i64::from(part.total)).sum::<i64>();
    Ok((total == i64::from(rolled)).then_some(kind))
}

pub(super) fn require_amounts(
    components: &Value,
    basis: DamageBasis,
    parts: &[DamagePart],
) -> Result<()> {
    let reported: Vec<RecordedComponent> =
        serde_json::from_value(components.clone()).map_err(|_| Problem::internal())?;
    let mut budget = BTreeMap::<DamageType, u32>::new();
    for part in reported {
        *budget.entry(part.damage_type).or_default() +=
            u32::try_from(part.total).map_err(|_| Problem::internal())?;
    }
    for part in parts {
        let kind = part
            .damage_type
            .ok_or_else(|| Problem::bad("Indica il tipo di ogni parte del danno."))?;
        let Some(remaining) = budget.get_mut(&kind) else {
            return Err(Problem::bad(
                "Il tipo non compare nel risultato fisico del lancio.",
            ));
        };
        if basis == DamageBasis::Original {
            *remaining = remaining.checked_sub(part.amount).ok_or_else(|| {
                Problem::bad("Il danno originale supera il totale fisico di questo tipo.")
            })?;
        }
    }
    Ok(())
}
