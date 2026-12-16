use super::*;

const ORIGINAL_BLOCK: &str = "formOriginalBlock";
const ACTION_STATE: &str = "creatureActionState";

pub(super) fn form_state(participant: &Value) -> Value {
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

pub(super) fn write_points(participant: &mut Value, points: &Value) {
    participant["hp"] = points["current"].clone();
    participant["maxHp"] = points["maximum"].clone();
    participant["temporaryHp"] = points["temporary"].clone();
}

fn original_block(participant: &Value) -> &Value {
    let original = if participant.pointer("/transformation/suspended").is_some() {
        &participant["statBlock"]
    } else {
        participant
            .pointer("/formOriginalBlock/statBlock")
            .unwrap_or(&participant["statBlock"])
    };
    original.get("statBlock").unwrap_or(original)
}

pub(in crate::platform) fn challenge(participant: &Value) -> Result<f64> {
    original_block(participant)["challenge"]
        .as_f64()
        .or_else(|| participant["creatureProgression"]["level"].as_f64())
        .ok_or_else(|| Problem::conflict("Manca il grado di sfida o il livello del bersaglio."))
}

fn challenge_limit(participant: &Value, definition: &Definition) -> Result<f64> {
    definition
        .fixed_challenge_limit()
        .map_or_else(|| challenge(participant), Ok)
}

fn retain_profile(original: &Value, form: &mut Value, definition: &Definition) -> Result<()> {
    for (field, retained) in [
        ("alignment", Retained::Alignment),
        ("type", Retained::CreatureType),
        ("hitDice", Retained::HitDice),
        ("languages", Retained::Speech),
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
    if definition.retain.contains(&Retained::MentalAbilities) {
        for ability in ["int", "wis", "cha"] {
            if let Some(value) = original["abilities"].get(ability) {
                form["abilities"][ability] = value.clone();
            }
        }
    }
    Ok(())
}

pub(super) fn project_body(participant: &mut Value, form: Value) -> Result<()> {
    participant
        .as_object_mut()
        .ok_or_else(Problem::internal)?
        .remove(ACTION_STATE);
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
    Ok(())
}

pub(in crate::platform) async fn start(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    participant: &mut Value,
    effect_id: Uuid,
    definition: Definition,
    selected: &Selection,
) -> Result<()> {
    if selected.selects_gear() {
        return Err(Problem::conflict(
            "Questa creatura non ha un inventario a istanze da trasformare.",
        ));
    }
    let (release, profile, mut form) = load_form(tx, campaign, &selected.form, &definition).await?;
    let temporary_grant = profile.hit_points;
    let limit = challenge_limit(participant, &definition)?;
    retain_profile(original_block(participant), &mut form, &definition)?;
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
            object: None,
            original: None,
            owns_temporary: false,
            until_dispelled: false,
            suspended: None,
            worn: BTreeSet::new(),
        },
        limit,
        temporary_grant,
    )?;
    if state["transformation"]["ownsTemporary"] == true {
        crate::platform::combat::clear_temporary_duration(participant);
    }
    write_points(participant, &state["hitPoints"]);
    participant[ORIGINAL_BLOCK] = body_snapshot(participant);
    project_body(participant, form)?;
    participant["transformation"] = state["transformation"].clone();
    Ok(())
}

pub(in crate::platform) async fn replace(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    participant: &mut Value,
    choice: &reselection::Choice<'_>,
) -> Result<()> {
    if choice.selection.selects_gear() {
        return Err(Problem::conflict(
            "Questa creatura non ha un inventario a istanze da trasformare.",
        ));
    }
    let active =
        Active::effective(participant.get("transformation"))?.ok_or_else(Problem::missing)?;
    let mut state = form_state(participant);
    let limit = challenge_limit(participant, &active.definition)?;
    let (_, mut form) = reselection::replace(tx, campaign, &mut state, limit, choice).await?;
    retain_profile(original_block(participant), &mut form, &active.definition)?;
    project_body(participant, form)?;
    write_points(participant, &state["hitPoints"]);
    participant["transformation"] = state["transformation"].clone();
    Ok(())
}

pub(in crate::platform) fn temporary_exhausts_form(
    participant: &Value,
    resolution: &Resolution,
) -> Result<bool> {
    Ok(Active::read(participant.get("transformation"))?
        .is_some_and(|active| active.temporary_exhausted(resolution.after)))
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
        restore_block(participant, active.suspended())?;
    } else if let Some(active) = change.active {
        participant["transformation"] = active;
    }
    Ok(())
}

pub(super) fn body_snapshot(participant: &Value) -> Value {
    json!({
        "statBlock":participant["statBlock"],
        "armorClass":participant["armorClass"],
        "speedFeet":participant["speedFeet"],
        "creatureActionState":participant[ACTION_STATE],
    })
}

fn take_body(participant: &mut Value) -> Result<Value> {
    participant
        .as_object_mut()
        .ok_or_else(Problem::internal)?
        .remove(ORIGINAL_BLOCK)
        .ok_or_else(Problem::internal)
}

fn apply_body(participant: &mut Value, body: &Value) -> Result<()> {
    let row = participant.as_object_mut().ok_or_else(Problem::internal)?;
    for field in ["statBlock", "armorClass", "speedFeet"] {
        row.insert(field.into(), body[field].clone());
    }
    for key in [
        crate::platform::combat::TEMPORARY_DURATION,
        crate::platform::combat::TEMPORARY_ORIGIN,
    ] {
        if let Some(value) = body.get(key) {
            if value.is_null() {
                row.remove(key);
            } else {
                row.insert(key.into(), value.clone());
            }
        }
    }
    // Older in-progress forms lack a saved action state. Keep their live balances.
    if let Some(state) = body.get(ACTION_STATE) {
        if state.is_null() {
            row.remove(ACTION_STATE);
        } else {
            row.insert(ACTION_STATE.into(), state.clone());
        }
    }
    Ok(())
}

fn swap_body(participant: &mut Value) -> Result<()> {
    let other = take_body(participant)?;
    let mut current = body_snapshot(participant);
    for key in [
        crate::platform::combat::TEMPORARY_DURATION,
        crate::platform::combat::TEMPORARY_ORIGIN,
    ] {
        if other.get(key).is_some() {
            current[key] = participant[key].clone();
        }
    }
    if other.get(ACTION_STATE).is_none() {
        current
            .as_object_mut()
            .ok_or_else(Problem::internal)?
            .remove(ACTION_STATE);
    }
    apply_body(participant, &other)?;
    participant[ORIGINAL_BLOCK] = current;
    Ok(())
}

fn restore_block(participant: &mut Value, original_is_current: bool) -> Result<()> {
    let other = take_body(participant)?;
    if !original_is_current {
        apply_body(participant, &other)?;
    }
    participant
        .as_object_mut()
        .ok_or_else(Problem::internal)?
        .remove("transformation");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_transformation_snapshots_keep_unattributed_action_balances() {
        let state = json!({"phaseUsed":true,"recharge":{"spark":{"spent":1}}});
        let mut participant = json!({
            "formOriginalBlock":{"statBlock":{},"armorClass":11,"speedFeet":25},
            "transformation":{},"creatureActionState":state,
        });
        restore_block(&mut participant, false).unwrap();
        assert_eq!(participant[ACTION_STATE], state);
        assert!(participant.get("transformation").is_none());
    }
}

pub(in crate::platform) fn reconcile(participant: &mut Value, dies: bool) -> Result<bool> {
    let Some(active) = Active::read(participant.get("transformation"))? else {
        return Ok(false);
    };
    let mut state = form_state(participant);
    if dies {
        remove_form_effect(&mut state["effects"], &active)?;
    }
    let ended = reconcile_effects(&mut state, false)?.is_some();
    let changed = Active::read(state.get("transformation"))?
        .is_some_and(|next| next.suspended() != active.suspended());
    if !ended && !changed {
        return Ok(false);
    }
    write_points(participant, &state["hitPoints"]);
    participant["ruleEffects"] = state["effects"].clone();
    if ended {
        restore_block(participant, active.suspended())?;
    } else {
        swap_body(participant)?;
        participant["transformation"] = state["transformation"].clone();
    }
    Ok(ended)
}

pub(in crate::platform) fn project(participant: &mut Value) -> Result<()> {
    if let Some(active) = Active::read(participant.get("transformation"))? {
        let mut projection = active.view(&[]);
        if active.object.is_none() {
            projection["form"] = json!(active.form);
        }
        participant["transformation"] = projection;
    }
    participant
        .as_object_mut()
        .ok_or_else(Problem::internal)?
        .remove(ORIGINAL_BLOCK);
    Ok(())
}
