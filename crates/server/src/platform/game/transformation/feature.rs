use super::*;

#[derive(Clone, Copy, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::platform::game) enum Learning {
    Seen,
    Known,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::platform::game) enum CostAction {
    Action,
    BonusAction,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(in crate::platform::game) struct Target {
    pub(super) target: String,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(in crate::platform::game) struct Level {
    at: u8,
    maximum_challenge: f64,
    #[serde(default)]
    prohibits: BTreeSet<String>,
    known_forms: Option<usize>,
}

impl Level {
    pub(in crate::platform::game) fn maximum_challenge(&self) -> f64 {
        self.maximum_challenge
    }

    pub(in crate::platform::game) fn known_forms(&self) -> Option<usize> {
        self.known_forms
    }

    pub(in crate::platform::game) fn prohibits(&self) -> &BTreeSet<String> {
        &self.prohibits
    }
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(in crate::platform::game) struct Activation {
    class: Target,
    resource: Target,
    action: CostAction,
    learning: Learning,
    levels: Vec<Level>,
    unlimited_at: Option<u8>,
}

impl Activation {
    pub(in crate::platform::game) fn class(&self) -> &str {
        &self.class.target
    }

    pub(in crate::platform::game) fn resource(&self) -> &str {
        &self.resource.target
    }

    pub(in crate::platform::game) fn action(&self) -> CostAction {
        self.action
    }

    pub(in crate::platform::game) fn learning(&self) -> Learning {
        self.learning
    }

    pub(in crate::platform::game) fn at_level(&self, level: u8) -> Option<&Level> {
        self.levels
            .iter()
            .filter(|row| row.at <= level)
            .max_by_key(|row| row.at)
    }

    pub(in crate::platform::game) fn unlimited(&self, level: u8) -> bool {
        self.unlimited_at.is_some_and(|minimum| level >= minimum)
    }
}

impl Definition {
    pub(in crate::platform::game) fn activation(&self) -> Result<&Activation> {
        self.activation.as_ref().ok_or_else(Problem::missing)
    }

    pub(in crate::platform::game) async fn validate_feat_form(
        &self,
        tx: &mut Tx<'_>,
        campaign: Uuid,
        reference: &EntryRef,
        level: &Level,
    ) -> Result<()> {
        let (_, profile, _) = load_form(tx, campaign, reference, self).await?;
        validate(&profile, level)
    }
}

fn validate(profile: &Profile, level: &Level) -> Result<()> {
    if profile.challenge > level.maximum_challenge
        || profile
            .movement
            .iter()
            .any(|speed| level.prohibits.contains(&speed.mode))
    {
        return Err(Problem::conflict(
            "Questa forma supera i limiti del livello della capacità.",
        ));
    }
    Ok(())
}

pub(in crate::platform::game) async fn start(
    tx: &mut Tx<'_>,
    state: &mut Value,
    start: Start<'_>,
    class_level: u8,
    limit: &Level,
) -> Result<()> {
    if !start.selected.dropped.is_empty() {
        return Err(Problem::bad(
            "Questa capacità conserva gli oggetti nell’inventario.",
        ));
    }
    let (release, profile, _) =
        load_form(tx, start.campaign, &start.selected.form, &start.definition).await?;
    validate(&profile, limit)?;
    let effect = Active {
        effect_id: start.effect,
        form: start.selected.form.clone(),
        release,
        definition: start.definition,
        profile,
        object: None,
        original: None,
        owns_temporary: false,
        until_dispelled: false,
        suspended: None,
        worn: BTreeSet::new(),
    };
    begin_form(
        state,
        start.selected,
        effect,
        limit.maximum_challenge,
        u32::from(class_level),
    )?;
    pin_reference(
        tx,
        start.campaign,
        start.owner,
        start.character,
        release,
        &start.selected.form,
    )
    .await
}

pub(in crate::platform::game) fn selected_reference(selected: &Selection) -> &EntryRef {
    &selected.form
}

pub(in crate::platform::game) fn worn(selected: &Selection) -> &BTreeSet<Uuid> {
    &selected.worn
}

pub(in crate::platform::game) fn leave(state: &mut Value, effect_id: Uuid) -> Result<()> {
    let active = Active::read(state.get("transformation"))?
        .filter(|form| form.belongs_to(effect_id))
        .ok_or_else(Problem::missing)?;
    remove_form_effect(&mut state["effects"], &active)?;
    reconcile_effects(state, false)?;
    Ok(())
}
