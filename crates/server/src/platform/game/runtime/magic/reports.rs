use super::*;
use grimoria_compendium::magic::{Alteration, PhysicalDie, Roll};

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Replacement {
    index: usize,
    value: u8,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct PhysicalResult {
    pub total: i32,
    pub target_index: Option<usize>,
    pub result_kind: Option<String>,
    #[serde(default)]
    pub dice: Vec<PhysicalDie>,
    #[serde(default)]
    pub missed: bool,
}

pub(super) fn record(
    snapshot: &Value,
    targets: usize,
    previous: Option<&Value>,
    report: &PhysicalResult,
) -> Result<Value> {
    let total = report.total;
    if report.target_index.is_some_and(|i| i >= targets) || !(-100_000..=100_000).contains(&total) {
        return Err(Problem::bad("Bersaglio o totale del risultato non valido."));
    }
    let formula: Option<Roll> = serde_json::from_value(snapshot["option"]["formula"].clone())
        .map_err(|_| Problem::internal())?;
    let kind = report
        .result_kind
        .clone()
        .or_else(|| {
            formula.map(|f| {
                match f.kind {
                    grimoria_compendium::magic::RollKind::Healing => "healing",
                    grimoria_compendium::magic::RollKind::Damage => "damage",
                }
                .to_owned()
            })
        })
        .unwrap_or_else(|| "quantity".to_owned());
    if !matches!(
        kind.as_str(),
        "damage" | "healing" | "attackTotal" | "saveTotal" | "quantity"
    ) || report.missed && kind != "attackTotal"
    {
        return Err(Problem::bad("Il tipo del risultato fisico non è valido."));
    }
    if report.dice.len() > 1000 || report.dice.iter().any(|d| !d.valid()) {
        return Err(Problem::bad(
            "Controlla i valori naturali e le facce dei dadi fisici.",
        ));
    }
    if let Some(f) =
        formula.filter(|f| serde_json::to_value(f.kind).ok().is_some_and(|v| v == kind))
    {
        let low = i32::from(f.count) + f.bonus;
        let high = i32::from(f.count) * i32::from(f.sides) + f.bonus;
        if !(low..=high).contains(&total)
            || !report.dice.is_empty()
                && (report.dice.len() != usize::from(f.count)
                    || report.dice.iter().any(|d| d.sides != f.sides)
                    || report.dice.iter().map(|d| i32::from(d.value)).sum::<i32>() + f.bonus
                        != total)
        {
            return Err(Problem::bad(
                "Il risultato fisico non corrisponde alla formula del lancio.",
            ));
        }
    }
    if kind == "attackTotal"
        && !report.dice.is_empty()
        && (report.dice.len() != 1 || report.dice[0].sides != 20)
    {
        return Err(Problem::bad(
            "Indica il d20 fisico usato per il totale dell’attacco.",
        ));
    }
    let mut entries = previous
        .and_then(|r| r["entries"].as_array())
        .cloned()
        .unwrap_or_default();
    if entries.len() >= 256 {
        return Err(Problem::conflict(
            "Questa risoluzione ha raggiunto il limite dei risultati dichiarati.",
        ));
    }
    let mut entry = json!({"kind":kind,"total":total,"targetIndex":report.target_index,"dice":report.dice,"missed":report.missed});
    let effect = &snapshot["metamagicEffect"];
    if kind == "saveTotal"
        && let Some(index) = report.target_index
        && effect["targets"]
            .as_array()
            .is_some_and(|ts| ts.iter().any(|t| t.as_u64() == Some(index as u64)))
    {
        let repeated = entries
            .iter()
            .any(|r| r["targetIndex"] == index && r["kind"] == "saveTotal");
        match effect["save"].as_str() {
            Some("automaticSuccess") => {
                entry["success"] = json!(true);
                entry["noSaveDamage"] = effect["zeroOnSuccess"].clone();
            }
            Some("disadvantage") => entry["rollMode"] = json!("disadvantage"),
            Some("disadvantageFirst") if !repeated => entry["rollMode"] = json!("disadvantage"),
            _ => {}
        }
    }
    if kind == "damage"
        && let Some(to) = effect.get("toDamage")
    {
        entry["damageSubstitution"] = json!({"from":effect["fromDamage"],"to":to});
    }
    entries.push(entry);
    Ok(json!({"total":total,"kind":kind,"entries":entries}))
}

pub(super) async fn reroll(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &GameActor,
    sheet: &mut LockedSheet,
    snapshot: &Value,
    previous: Option<&Value>,
    index: usize,
    source: &EntryRef,
    replacements: &[Replacement],
) -> Result<Value> {
    let offered = snapshot["postRollOptions"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|m| resources::read_reference(&m["reference"]).as_ref() == Some(source))
        .ok_or_else(Problem::missing)?;
    let pins = sheet_references(
        tx,
        campaign,
        actor.account_id,
        actor.is_dm,
        sheet.character_id,
    )
    .await?;
    let pools = resources::visible_pools(&sheet.state, &sheet.report, &pins);
    let meta = alternatives::metamagic(tx, sheet, &pins, &pools)
        .await?
        .into_iter()
        .find(|m| &m.reference == source && m.kind.after_roll())
        .ok_or_else(Problem::missing)?;
    let mut entries = previous
        .and_then(|r| r["entries"].as_array())
        .cloned()
        .ok_or_else(stale)?;
    if entries
        .iter()
        .any(|e| e["reroll"]["kind"] == offered["kind"])
    {
        return Err(Problem::conflict(
            "Questa metamagia è già stata utilizzata per il lancio.",
        ));
    }
    let entry = entries.get_mut(index).ok_or_else(stale)?;
    let original: Vec<PhysicalDie> = serde_json::from_value(entry["dice"].clone())
        .map_err(|_| Problem::bad("Occorrono i dadi fisici originali."))?;
    let limit = match meta.kind {
        Alteration::Seeking
            if entry["kind"] == "attackTotal"
                && entry["missed"] == true
                && original.len() == 1
                && original[0].sides == 20 =>
        {
            1
        }
        Alteration::Empowered if entry["kind"] == "damage" => offered["charismaLimit"]
            .as_u64()
            .ok_or_else(|| Problem::conflict("Modificatore di Carisma non disponibile."))?,
        _ => {
            return Err(Problem::bad(
                "Questo risultato non ammette il ritiro selezionato.",
            ));
        }
    };
    if replacements.is_empty()
        || replacements.len() as u64 > limit
        || replacements
            .iter()
            .map(|r| r.index)
            .collect::<BTreeSet<_>>()
            .len()
            != replacements.len()
    {
        return Err(Problem::bad(
            "Seleziona dadi distinti entro il limite della capacità.",
        ));
    }
    let mut total = entry["total"].as_i64().ok_or_else(stale)?;
    let mut dice = original.clone();
    for change in replacements {
        let die = dice
            .get_mut(change.index)
            .ok_or_else(|| Problem::bad("Dado originale non trovato."))?;
        if !(1..=die.sides).contains(&change.value) {
            return Err(Problem::bad("Il valore supera le facce del dado."));
        }
        total += i64::from(change.value) - i64::from(die.value);
        die.value = change.value;
    }
    let costs = metamagic::allocate(&meta, None)?.into_iter().collect();
    let access = sheet.playable(tx).await?;
    let rights = policy::effective(tx, campaign, actor, &access).await?;
    payment::spend(tx, campaign, actor, sheet, &rights, &costs).await?;
    entry["reroll"] =
        json!({"kind":meta.kind,"originalTotal":entry["total"],"originalDice":original});
    entry["total"] = json!(total);
    entry["dice"] = json!(dice);
    let kind = entry["kind"].clone();
    Ok(json!({"kind":kind,"total":total,"entries":entries}))
}
