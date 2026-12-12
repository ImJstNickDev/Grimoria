//! Cross-field invariants for typed inventory, creature and scene profiles.
use crate::encounter_scene::{MAX_CREATURES, QuantityDice};
use serde_json::Value;
use std::collections::HashSet;

pub(super) fn scene_quantities(data: &Value, root: &str, report: &mut impl FnMut(String, &str)) {
    let Some(scenes) = data["encounterScenes"].as_object() else {
        return;
    };
    for (scene_id, scene) in scenes {
        let Some(branches) = scene["branches"].as_object() else {
            continue;
        };
        for (branch_id, branch) in branches {
            let path = format!("{root}/encounterScenes/{scene_id}/branches/{branch_id}");
            if let Some(slots) = branch["slots"].as_object() {
                let mut maximum = Some(0_i32);
                for (id, slot) in slots {
                    if let Some(quantity) = scene_quantity_maximum(slot) {
                        maximum = maximum.and_then(|total| total.checked_add(quantity));
                    } else {
                        report(
                            format!("{path}/slots/{id}/quantityDice"),
                            "Tutti i risultati del tiro devono introdurre da 1 a 100 creature.",
                        );
                    }
                }
                if maximum.is_none_or(|total| total > MAX_CREATURES) {
                    report(
                        format!("{path}/slots"),
                        "Un ramo può introdurre al massimo 100 creature complessive.",
                    );
                }
            } else if branch["kind"] == "introduceCreature"
                && scene_quantity_maximum(branch).is_none()
            {
                report(
                    format!("{path}/quantityDice"),
                    "Tutti i risultati del tiro devono introdurre da 1 a 100 creature.",
                );
            }
        }
    }
}

fn scene_quantity_maximum(declaration: &Value) -> Option<i32> {
    if let Some(dice) = declaration.get("quantityDice") {
        let limits = serde_json::from_value::<QuantityDice>(dice.clone())
            .ok()?
            .bounds()?;
        Some(*limits.end())
    } else {
        Some(declaration["quantity"].as_i64().unwrap_or(1) as i32)
    }
}

pub(super) fn resource_conversions(
    data: &Value,
    root: &str,
    report: &mut impl FnMut(String, &str),
) {
    let Some(options) = data["resourceConversions"]["options"].as_array() else {
        return;
    };
    let mut ids = HashSet::new();
    for (index, option) in options.iter().enumerate() {
        let path = format!("{root}/resourceConversions/options/{index}");
        if !ids.insert(option["id"].as_str()) {
            report(
                format!("{path}/id"),
                "Identificatore di conversione duplicato.",
            );
        }
        let spend = &option["spend"]["pool"];
        let grant = &option["grant"];
        let gain = &grant["pool"];
        if spend == gain {
            report(
                format!("{path}/grant/pool"),
                "Il costo e la destinazione richiedono riserve diverse.",
            );
        }
        if grant["capacity"] == "extraSlot"
            && (gain["kind"] != "spellSlot"
                || gain["kindFilter"] != "standard"
                || gain.get("level").is_none()
                || grant["expires"] != "whenSpent")
            || grant["capacity"] == "recover" && grant.get("expires").is_some()
        {
            report(
                format!("{path}/grant"),
                "Uno slot aggiuntivo richiede una cerchia ordinaria e termina quando viene speso.",
            );
        }
        let previous = &data["resourceRecovery"];
        if previous["trigger"] == "spendSpellSlot"
            && spend["kind"] == "spellSlot"
            && gain["kind"] == "acquiredResource"
            && gain["target"] == previous["resource"]["target"]
        {
            report(
                format!("{path}/grant/pool"),
                "La stessa conversione è già dichiarata in resourceRecovery.",
            );
        }
        if options[..index].iter().any(|other| {
            ["spend", "grant", "requires", "frequency", "rest"]
                .iter()
                .all(|&key| other[key] == option[key])
        }) {
            report(path, "Opzione equivalente già presente nella stessa fonte.");
        }
    }
}

pub(super) fn charges(charges: &Value, root: &str, report: &mut impl FnMut(String, &str)) {
    for path in [
        "/recoveryRoll",
        "/lastUse/recoveryRoll",
        "/lastUse/alternateRecovery/roll",
    ] {
        if let Some(roll) = charges.pointer(path)
            && roll["count"]
                .as_i64()
                .zip(roll["bonus"].as_i64())
                .is_some_and(|(count, bonus)| count.saturating_add(bonus) < 0)
        {
            report(
                format!("{root}/charges{path}/bonus"),
                "Il risultato minimo del recupero deve essere almeno zero.",
            );
        }
    }
    if let Some(roll) = charges.pointer("/lastUse/roll")
        && roll["equals"].as_u64() > roll["sides"].as_u64()
    {
        report(
            format!("{root}/charges/lastUse/roll/equals"),
            "La faccia richiesta deve esistere sul dado.",
        );
    }
    let rule = &charges["lastUse"];
    if let Some(face) = rule["alternateRecovery"]["equals"].as_u64()
        && (rule["roll"]["equals"].as_u64() == Some(face)
            || rule["roll"]["sides"]
                .as_u64()
                .is_some_and(|sides| face > sides))
    {
        report(
            format!("{root}/charges/lastUse/alternateRecovery/equals"),
            "L’esito alternativo richiede una faccia diversa e valida del dado.",
        );
    }
}

pub(super) fn action_economy(block: &Value, root: &str, report: &mut impl FnMut(String, &str)) {
    let Some(economy) = block.get("actionEconomy") else {
        return;
    };
    let base = format!("{root}/statBlock/actionEconomy");
    if economy.get("lairClairvoyance").is_some()
        && economy["legendary"].get("lairMaximum").is_none()
    {
        report(
            format!("{base}/lairClairvoyance"),
            "Il lancio dichiarato richiede un contesto di tana.",
        );
    }

    if let Some(grapple) = economy.get("grapple") {
        let source = grapple["actionIndex"].as_u64().unwrap_or_default() as usize;
        if !physical_damage(&block["actions"][source]) {
            report(
                format!("{base}/grapple/actionIndex"),
                "La presa deve indicare un attacco con dadi di danno tipizzati.",
            );
        }
    }
    let mut states = HashSet::new();
    for (index, state) in economy["states"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
    {
        if !states.insert(state["id"].as_str()) {
            report(
                format!("{base}/states/{index}/id"),
                "Stato duplicato nel profilo.",
            );
        }
    }
    let recharge_ids: HashSet<_> = economy["recharge"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|action| action["id"].as_str())
        .collect();
    let legendary_ids: HashSet<_> = economy["legendary"]["actions"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|action| action["id"].as_str())
        .collect();
    if let Some(phase) = economy.get("phase") {
        let index = phase["traitIndex"].as_u64().unwrap_or_default() as usize;
        if block["traits"].get(index).is_none() {
            report(
                format!("{base}/phase/traitIndex"),
                "La fase deve indicare un tratto presente nella creatura.",
            );
        }
        if phase["recharge"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|id| !id.as_str().is_some_and(|id| recharge_ids.contains(id)))
        {
            report(
                format!("{base}/phase/recharge"),
                "Il recupero della fase deve riferirsi alle disponibilità dichiarate.",
            );
        }
    }
    let mut ids = HashSet::new();
    let mut positions = HashSet::new();
    for (i, action) in economy["physicalAttacks"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
    {
        let path = format!("{base}/physicalAttacks/{i}");
        if !ids.insert(action["id"].as_str()) {
            report(
                format!("{path}/id"),
                "Identificatore di capacità duplicato nel profilo.",
            );
        }
        let attack = &action["attack"];
        let index = attack["actionIndex"].as_u64().unwrap_or_default() as usize;
        if !positions.insert(("actions", index))
            || economy.pointer("/grapple/actionIndex") == Some(&attack["actionIndex"])
        {
            report(
                format!("{path}/attack/actionIndex"),
                "L’azione ha già un altro comando operativo.",
            );
        }
        physical_attack(block, attack, &format!("{path}/attack"), report);
    }
    for (group, actions) in [
        ("recharge", &economy["recharge"]),
        ("legendary/actions", &economy["legendary"]["actions"]),
    ] {
        for (i, action) in actions.as_array().into_iter().flatten().enumerate() {
            let path = format!("{base}/{group}/{i}");
            if !ids.insert(action["id"].as_str()) {
                report(
                    format!("{path}/id"),
                    "Identificatore di capacità duplicato nel profilo.",
                );
            }
            let section = action["section"].as_str().unwrap_or("legendaryActions");
            if section == "mythicActions" && economy.get("phase").is_none() {
                report(
                    format!("{path}/section"),
                    "Le azioni mitiche richiedono una fase dichiarata.",
                );
            }
            for field in ["requiresState", "enterState", "leaveState"] {
                if action
                    .get(field)
                    .is_some_and(|state| !states.contains(&state.as_str()))
                {
                    report(
                        format!("{path}/{field}"),
                        "Lo stato deve essere dichiarato nel profilo.",
                    );
                }
            }
            if action["nextChoices"]
                .as_array()
                .into_iter()
                .flatten()
                .any(|choice| {
                    !choice.as_str().is_some_and(|choice| {
                        legendary_ids.contains(choice) && Some(choice) != action["id"].as_str()
                    })
                })
            {
                report(
                    format!("{path}/nextChoices"),
                    "Le scelte successive devono riferirsi ad altre azioni dichiarate.",
                );
            }
            let index = action["index"].as_u64().unwrap_or_default() as usize;
            if block[section].get(index).is_none() || !positions.insert((section, index)) {
                report(
                    format!("{path}/index"),
                    "Il riferimento deve identificare una sola capacità nella sezione indicata.",
                );
            }
            if action["disruptGrappledConcentration"] == true
                && (economy.get("grapple").is_none()
                    || action.get("physicalAttack").is_some()
                    || !physical_damage(&block[section][index]))
            {
                report(
                    format!("{path}/disruptGrappledConcentration"),
                    "La capacità richiede la presa e dadi di danno tipizzati propri.",
                );
            }
            if let Some(attack) = action.get("physicalAttack") {
                physical_attack(block, attack, &format!("{path}/physicalAttack"), report);
            }
            if let Some(save) = action.get("physicalSave") {
                let effect = &block[section][index];
                if !physical_damage(effect) {
                    report(
                        format!("{path}/physicalSave"),
                        "Il tiro salvezza richiede i dadi di danno tipizzati dell’azione.",
                    );
                } else if save["success"] == "half" {
                    let kinds: HashSet<_> = effect["damage"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(|part| {
                            part["type"]["target"]
                                .as_str()
                                .and_then(|kind| kind.rsplit('.').next())
                        })
                        .collect();
                    if kinds.len() != 1 {
                        report(
                            format!("{path}/physicalSave/success"),
                            "Il dimezzamento richiede un solo tipo di danno dichiarato.",
                        );
                    }
                }
            }
            if let Some(sphere) = action.get("movingSphere") {
                let effect = &block[section][index];
                if group != "recharge"
                    || section != "actions"
                    || action["attestation"] != "cast"
                    || action["recovery"] != "longRest"
                    || action.get("physicalSave").is_some()
                    || action.get("physicalWeb").is_some()
                    || !sphere["physicalSave"].is_object()
                    || !physical_damage(effect)
                {
                    report(
                        format!("{path}/movingSphere"),
                        "La sfera richiede un lancio con azione, recupero al riposo lungo e dadi di danno tipizzati.",
                    );
                }
            }
            if let Some(web) = action.get("physicalWeb") {
                let overlaps = web["immunities"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .any(|kind| {
                        web["vulnerabilities"]
                            .as_array()
                            .is_some_and(|group| group.contains(kind))
                    });
                if overlaps || action.get("physicalSave").is_some() {
                    report(
                        format!("{path}/physicalWeb"),
                        "La ragnatela richiede difese distinte e un attacco fisico.",
                    );
                }
            }
            if group == "legendary/actions"
                && action["cost"].as_u64() > economy["legendary"]["maximum"].as_u64()
            {
                report(
                    format!("{path}/cost"),
                    "Il costo supera la capienza del partecipante.",
                );
            }
        }
    }
    for (i, rule) in economy["retaliations"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
    {
        let path = format!("{base}/retaliations/{i}");
        if !ids.insert(rule["id"].as_str()) {
            report(
                format!("{path}/id"),
                "Identificatore di capacità duplicato nel profilo.",
            );
        }
        let section = rule["section"].as_str().unwrap_or("traits");
        let index = rule["index"].as_u64().unwrap_or_default() as usize;
        let damage_index = rule["damageIndex"].as_u64().unwrap_or_default() as usize;
        let source = &block[section][index];
        if !physical_damage(source) || source["damage"].get(damage_index).is_none() {
            report(
                format!("{path}/damageIndex"),
                "La rappresaglia deve indicare un dado di danno nella capacità.",
            );
        }
        if rule
            .get("requiresState")
            .is_some_and(|state| !states.contains(&state.as_str()))
        {
            report(
                format!("{path}/requiresState"),
                "Lo stato deve essere dichiarato nel profilo.",
            );
        }
        if let Some(action) = rule.get("temporaryAction")
            && !economy["legendary"]["actions"]
                .as_array()
                .into_iter()
                .flatten()
                .any(|entry| {
                    entry["id"] == *action
                        && entry.get("temporaryHitPoints").is_some()
                        && entry["section"] == section
                        && entry["index"] == rule["index"]
                })
        {
            report(
                format!("{path}/temporaryAction"),
                "I PF temporanei devono provenire dalla stessa capacità.",
            );
        }
    }
    for (i, rule) in economy["hitReactions"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
    {
        let path = format!("{base}/hitReactions/{i}");
        if !ids.insert(rule["id"].as_str()) {
            report(
                format!("{path}/id"),
                "Identificatore di capacità duplicato nel profilo.",
            );
        }
        let index = rule["index"].as_u64().unwrap_or_default() as usize;
        if !block["reactions"][index]["name"]
            .as_str()
            .is_some_and(|name| !name.trim().is_empty())
            || !positions.insert(("reactions", index))
        {
            report(
                format!("{path}/index"),
                "Il riferimento deve identificare una sola reazione della creatura.",
            );
        }
        let mut attacks = HashSet::new();
        for (j, choice) in rule["attacks"].as_array().into_iter().flatten().enumerate() {
            let action = choice["definition"]["actionIndex"]
                .as_u64()
                .unwrap_or_default() as usize;
            if !attacks.insert(action) || !physical_damage(&block["actions"][action]) {
                report(
                    format!("{path}/attacks/{j}/definition/actionIndex"),
                    "La scelta deve indicare un attacco distinto con dadi di danno tipizzati.",
                );
            }
        }
    }
    if let Some(rule) = economy.get("damageReaction") {
        let path = format!("{base}/damageReaction");
        if !ids.insert(rule["id"].as_str()) {
            report(
                format!("{path}/id"),
                "Identificatore di capacità duplicato nel profilo.",
            );
        }
        let index = rule["index"].as_u64().unwrap_or_default() as usize;
        let action = &block["reactions"][index];
        if !action["name"]
            .as_str()
            .is_some_and(|name| !name.trim().is_empty())
            || !positions.insert(("reactions", index))
        {
            report(
                format!("{path}/index"),
                "Il riferimento deve identificare una sola reazione della creatura.",
            );
        }
        if !physical_damage(action) {
            report(
                format!("{path}/physicalSave"),
                "Il tiro salvezza richiede i dadi di danno tipizzati della reazione.",
            );
        } else if rule["physicalSave"]["success"] == "half" {
            let damage = action["damage"].as_array().unwrap();
            let kind = damage[0]["type"]["target"]
                .as_str()
                .and_then(|kind| kind.rsplit('.').next());
            if damage.iter().any(|part| {
                part["type"]["target"]
                    .as_str()
                    .and_then(|kind| kind.rsplit('.').next())
                    != kind
            }) {
                report(
                    format!("{path}/physicalSave/success"),
                    "Il dimezzamento richiede un solo tipo di danno dichiarato.",
                );
            }
        }
    }
    let legendary = &economy["legendary"];
    if let Some(lair) = legendary.get("lairMaximum")
        && lair.as_u64() < legendary["maximum"].as_u64()
    {
        report(
            format!("{base}/legendary/lairMaximum"),
            "Il massimo nella tana deve essere almeno pari a quello ordinario.",
        );
    }
}

fn physical_attack(
    block: &Value,
    attack: &Value,
    path: &str,
    report: &mut impl FnMut(String, &str),
) {
    let source = attack["actionIndex"].as_u64().unwrap_or_default() as usize;
    if !physical_damage(&block["actions"][source]) {
        report(
            format!("{path}/actionIndex"),
            "L’attacco deve riferirsi a un’azione con dadi di danno tipizzati.",
        );
    }
    if matches!(
        (attack["mode"].as_str(), attack["source"].as_str()),
        (Some("ranged"), Some("meleeWeapon")) | (Some("melee"), Some("rangedWeapon"))
    ) {
        report(
            format!("{path}/source"),
            "La fonte dell’arma deve corrispondere alla portata dell’attacco.",
        );
    }
}

fn physical_damage(action: &Value) -> bool {
    action["damage"].as_array().is_some_and(|parts| {
        (1..=16).contains(&parts.len())
            && parts.iter().all(|part| {
                let dice = &part["dice"];
                part["type"]["target"]
                    .as_str()
                    .is_some_and(|target| target.starts_with("damage-type."))
                    && dice["count"]
                        .as_u64()
                        .is_some_and(|value| (1..=100).contains(&value))
                    && dice["sides"]
                        .as_u64()
                        .is_some_and(|value| (2..=100).contains(&value))
                    && dice.get("bonus").is_none_or(|value| {
                        value
                            .as_i64()
                            .is_some_and(|bonus| i16::try_from(bonus).is_ok())
                    })
            })
    })
}
