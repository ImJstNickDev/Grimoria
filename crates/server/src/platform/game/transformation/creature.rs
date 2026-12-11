use super::*;

const ORIGINAL_BLOCK: &str = "formOriginalBlock";

fn form_state(participant: &Value) -> Value {
    let mut state = json!({
        "hitPoints": {"current":participant["hp"],"maximum":participant["maxHp"],
                      "temporary":participant["temporaryHp"].as_u64().unwrap_or_default()},
        "effects":participant["ruleEffects"].as_array().cloned().unwrap_or_default(),
    });
    if let Some(active) = participant.get("transformation") {
        state["transformation"] = active.clone();
    }
    state
}

fn write_points(participant: &mut Value, points: &Value) {
    participant["hp"] = points["current"].clone();
    participant["maxHp"] = points["maximum"].clone();
    participant["temporaryHp"] = points["temporary"].clone();
}

fn original_block(participant: &Value) -> &Value {
    let original = participant
        .pointer("/formOriginalBlock/statBlock")
        .unwrap_or(&participant["statBlock"]);
    original.get("statBlock").unwrap_or(original)
}

pub(in crate::platform) fn challenge(participant: &Value) -> Result<f64> {
    original_block(participant)["challenge"]
        .as_f64()
        .or_else(|| participant["castingProfile"]["classLevels"]["level"].as_f64())
        .ok_or_else(|| Problem::conflict("Manca il grado di sfida o il livello del bersaglio."))
}

pub(in crate::platform) async fn start(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    participant: &mut Value,
    effect_id: Uuid,
    definition: Definition,
    selected: &Selection,
) -> Result<()> {
    let (release, profile, mut form) =
        load_form(tx, campaign, &selected.form, &definition.creature_type).await?;
    let temporary_grant = profile.hit_points;
    let limit = challenge(participant)?;
    let original = original_block(participant);
    for (field, retained) in [
        ("alignment", Retained::Alignment),
        ("type", Retained::CreatureType),
        ("hitDice", Retained::HitDice),
    ] {
        if definition.retain.contains(&retained) {
            if let Some(value) = original.get(field) {
                form[field] = value.clone();
            } else {
                form.as_object_mut()
                    .ok_or_else(Problem::internal)?
                    .remove(field);
            }
        }
    }
    let mut state = form_state(participant);
    begin_form(
        &mut state,
        selected,
        Active {
            effect_id,
            form: selected.form.clone(),
            release,
            definition,
            profile,
            original: None,
            owns_temporary: false,
            worn: BTreeSet::new(),
        },
        limit,
        temporary_grant,
    )?;
    write_points(participant, &state["hitPoints"]);
    participant[ORIGINAL_BLOCK] = json!({
        "statBlock":participant["statBlock"],
        "armorClass":participant["armorClass"],
        "speedFeet":participant["speedFeet"],
    });
    participant["armorClass"] = form["armorClass"].clone();
    participant["speedFeet"] = json!(
        form["movement"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|rate| rate["mode"] == "walk")
            .and_then(|rate| rate["feet"].as_f64())
            .unwrap_or_default()
    );
    participant["statBlock"] = form;
    participant["transformation"] = state["transformation"].clone();
    Ok(())
}

pub(in crate::platform) fn after_health_change(
    participant: &Value,
    resolution: &mut Resolution,
    replaces_temporary: bool,
) -> Result<HealthChange> {
    let active = Active::read(participant.get("transformation"))?;
    after_health(
        active.as_ref(),
        None,
        resolution,
        replaces_temporary,
        Life::from_status(resolution.before, "alive", false, 0, 0),
        false,
    )
}

pub(in crate::platform) fn persist_health_change(
    participant: &mut Value,
    resolution: &Resolution,
    change: HealthChange,
) -> Result<()> {
    write_points(participant, &json!(resolution.after));
    if change.ended {
        let active =
            Active::read(participant.get("transformation"))?.ok_or_else(Problem::internal)?;
        remove_form_effect(&mut participant["ruleEffects"], &active)?;
        restore_block(participant)?;
    } else if let Some(active) = change.active {
        participant["transformation"] = active;
    }
    Ok(())
}

fn restore_block(participant: &mut Value) -> Result<()> {
    let row = participant.as_object_mut().ok_or_else(Problem::internal)?;
    let original = row.remove(ORIGINAL_BLOCK).ok_or_else(Problem::internal)?;
    for field in ["statBlock", "armorClass", "speedFeet"] {
        row.insert(field.into(), original[field].clone());
    }
    row.remove("transformation");
    Ok(())
}

pub(in crate::platform) fn reconcile(participant: &mut Value, dies: bool) -> Result<bool> {
    let Some(active) = Active::read(participant.get("transformation"))? else {
        return Ok(false);
    };
    let mut state = form_state(participant);
    if dies {
        remove_form_effect(&mut state["effects"], &active)?;
    }
    if reconcile_effects(&mut state, false)?.is_none() {
        return Ok(false);
    }
    write_points(participant, &state["hitPoints"]);
    participant["ruleEffects"] = state["effects"].clone();
    restore_block(participant)?;
    Ok(true)
}

pub(in crate::platform) fn project(participant: &mut Value) -> Result<()> {
    if let Some(active) = Active::read(participant.get("transformation"))? {
        let mut projection = active.view(&[]);
        projection["form"] = json!(active.form);
        participant["transformation"] = projection;
    }
    participant
        .as_object_mut()
        .ok_or_else(Problem::internal)?
        .remove(ORIGINAL_BLOCK);
    Ok(())
}
