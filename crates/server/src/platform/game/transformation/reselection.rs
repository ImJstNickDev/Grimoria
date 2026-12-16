use super::*;
use sqlx::types::Json as DbJson;

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::platform) enum Action {
    Action,
    MagicAction,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::platform) enum Targets {
    Caster,
    Affected,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
enum Points {
    CapCurrent,
    NewForm,
    Unchanged,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(in crate::platform) struct Rules {
    pub action: Action,
    pub targets: Targets,
    hit_points: Points,
    #[serde(default)]
    pub subsequent_turn: bool,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::platform) enum Size {
    Tiny,
    Small,
    Medium,
    Large,
    Huge,
    Gargantuan,
}

impl Size {
    pub(in crate::platform) fn allows(self, block: &Value) -> bool {
        serde_json::from_value::<Size>(block["size"].clone())
            .is_ok_and(|size| size as u8 <= self as u8)
    }
}

#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Criteria {
    maximum_challenge: Option<f64>,
    maximum_size: Option<Size>,
    #[serde(default)]
    forbidden_types: Vec<String>,
    #[serde(default)]
    pub(super) seen: bool,
    #[serde(default)]
    omit_spellcasting_trait: bool,
    #[serde(default)]
    omit_legendary_and_lair_actions: bool,
}

impl Definition {
    pub(in crate::platform) async fn object_forms(
        &self,
        tx: &mut Tx<'_>,
        campaign: Uuid,
        size: Size,
        maximum_challenge: f64,
        search: &str,
    ) -> Result<Value> {
        let mut definition = self.clone();
        definition.creature_type = None;
        definition.criteria = Some(Criteria {
            maximum_size: Some(size),
            ..Criteria::default()
        });
        definition
            .forms(tx, campaign, maximum_challenge, search, &[])
            .await
    }

    pub(super) fn challenge_limit(&self, original: f64) -> f64 {
        self.fixed_challenge_limit().unwrap_or(original)
    }

    pub(in crate::platform) fn fixed_challenge_limit(&self) -> Option<f64> {
        self.criteria
            .as_ref()
            .and_then(|criteria| criteria.maximum_challenge)
    }

    pub(super) fn validate_seen(&self, seen: bool) -> Result<()> {
        if self.requires_seen() && !seen {
            return Err(Problem::conflict(
                "Il Dungeon Master deve attestare che la forma è stata osservata.",
            ));
        }
        Ok(())
    }

    pub(super) fn project_ordinary_form(&self, block: &mut Value) -> Result<()> {
        let Some(criteria) = &self.criteria else {
            return Ok(());
        };
        let fields = block.as_object_mut().ok_or_else(Problem::internal)?;
        if criteria.omit_spellcasting_trait {
            for section in ["traits", "spellcasting"] {
                if let Some(traits) = fields.get_mut(section).and_then(Value::as_array_mut) {
                    traits.retain(|entry| {
                        entry["name"].as_str().is_none_or(|name| {
                            !matches!(name.to_lowercase().as_str(), "spellcasting" | "incantesimi")
                        })
                    });
                }
            }
        }
        if criteria.omit_legendary_and_lair_actions {
            for section in [
                "legendaryActions",
                "mythicActions",
                "lairActions",
                "regionalEffects",
            ] {
                fields.remove(section);
            }
            if let Some(economy) = fields
                .get_mut("actionEconomy")
                .and_then(Value::as_object_mut)
            {
                economy.remove("legendary");
                economy.remove("lair");
            }
        }
        Ok(())
    }
}

#[derive(sqlx::FromRow)]
pub(super) struct Candidate {
    pub(super) release_id: Uuid,
    pack_id: String,
    version: String,
    entry_id: String,
    revision: i32,
    name: Option<String>,
    pub(super) block: DbJson<Value>,
}

impl Candidate {
    pub(super) fn view(self) -> Value {
        json!({"name":self.name,"challenge":self.block["challenge"],
            "form":{"packId":self.pack_id,"packVersion":self.version,
                "entryId":self.entry_id,"revision":self.revision}})
    }
}

pub(super) async fn eligible(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    definition: &Definition,
    challenge: Option<f64>,
    search: &str,
    movement_excluded: &[String],
    reference: Option<&EntryRef>,
) -> Result<Vec<Candidate>> {
    const SIZES: [&str; 6] = ["tiny", "small", "medium", "large", "huge", "gargantuan"];
    let criteria = definition.criteria.clone().unwrap_or_default();
    let permitted = criteria.maximum_size.map(|size| &SIZES[..=size as usize]);
    Ok(sqlx::query_as(include_str!("eligible_forms.sql"))
        .bind(campaign)
        .bind(challenge.map(|challenge| definition.challenge_limit(challenge)))
        .bind(&definition.creature_type)
        .bind(search)
        .bind(movement_excluded)
        .bind(&criteria.forbidden_types)
        .bind(permitted)
        .bind(reference.map(|reference| DbJson(json!(reference))))
        .fetch_all(&mut **tx)
        .await?)
}

pub(in crate::platform) struct Choice<'a> {
    pub effect: Uuid,
    pub expected_form: &'a EntryRef,
    pub selection: &'a Selection,
}

pub(super) async fn replace(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    state: &mut Value,
    challenge_limit: f64,
    choice: &Choice<'_>,
) -> Result<(Uuid, Value)> {
    let mut active = Active::effective(state.get("transformation"))?
        .filter(|active| active.belongs_to(choice.effect))
        .ok_or_else(|| Problem::conflict("La trasformazione selezionata non è operativa."))?;
    if &active.form != choice.expected_form || active.form == choice.selection.form {
        return Err(Problem::conflict(
            "La forma corrente è cambiata o coincide con la scelta.",
        ));
    }
    let rule = active
        .definition
        .reselection()
        .ok_or_else(Problem::missing)?;
    active.definition.validate_seen(choice.selection.seen)?;
    if choice.selection.temporary_choice.is_some()
        || choice.selection.target_is_shapechanger.is_some()
    {
        return Err(Problem::bad(
            "La nuova scelta conserva le decisioni già attestate per l’effetto.",
        ));
    }
    active.definition.validate_gear_choices(choice.selection)?;
    let (release, profile, block) =
        load_form(tx, campaign, &choice.selection.form, &active.definition).await?;
    if profile.challenge > active.definition.challenge_limit(challenge_limit) {
        return Err(Problem::conflict(
            "Il grado di sfida della forma supera il limite.",
        ));
    }
    match rule.hit_points {
        Points::CapCurrent | Points::NewForm if active.original.is_some() => {
            let current = if matches!(rule.hit_points, Points::CapCurrent) {
                effects::exhaustion::hit_points(state)?
                    .current
                    .min(profile.hit_points)
            } else {
                profile.hit_points
            };
            state["hitPoints"]["maximum"] = json!(profile.hit_points);
            state["hitPoints"]["current"] = json!(current);
        }
        Points::Unchanged if active.original.is_none() => {}
        _ => {
            return Err(Problem::conflict(
                "Il profilo della fonte non prevede questo cambio di punti ferita.",
            ));
        }
    }
    active.form = choice.selection.form.clone();
    active.release = release;
    active.profile = profile;
    active.worn.clone_from(&choice.selection.worn);
    state["transformation"] = json!(active);
    let current = effects::exhaustion::hit_points(state)?.current;
    state["hitPoints"]["current"] = json!(current);
    Ok((release, block))
}

pub(in crate::platform::game) async fn character(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    character: Uuid,
    owner: Uuid,
    state: &mut Value,
    choice: &Choice<'_>,
) -> Result<()> {
    let level = state["level"]
        .as_u64()
        .filter(|level| *level > 0)
        .ok_or_else(Problem::missing)?;
    let (release, _) = replace(tx, campaign, state, level as f64, choice).await?;
    pin_reference(
        tx,
        campaign,
        owner,
        character,
        release,
        &choice.selection.form,
    )
    .await
}
