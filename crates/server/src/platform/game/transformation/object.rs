use super::*;
use super::defenses::DamageReference;
use grimoria_compendium::hit_points::{DamageType, DefenseKind};

#[derive(Clone, Copy, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
enum TargetOutcome {
    WillingOrFailedSave,
}

#[derive(Clone, Copy, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
enum HitPointRule {
    ObjectNoOverflow,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(in crate::platform) struct Definition {
    version: u8,
    excludes_zero_hp: bool,
    excludes_shapechangers: bool,
    target_save: TargetOutcome,
    hit_points: HitPointRule,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
enum Size {
    Tiny,
    Small,
    Medium,
    Large,
    Huge,
    Gargantuan,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Profile {
    name: String,
    size: Size,
    armor_class: u32,
    hit_points: u32,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(in crate::platform) struct Selection {
    object: Profile,
    target_size: Size,
    target_is_shapechanger: Option<bool>,
    visible_target: bool,
    nonmagical_whole_object: bool,
    pub(in crate::platform) distance_feet: u32,
}

pub(in crate::platform) struct Form<'a> {
    pub definition: Definition,
    pub selection: &'a Selection,
    pub source: &'a EntryRef,
    pub release: Uuid,
}

const IMMUNITIES: [(DamageType, &str); 2] = [
    (DamageType::Poison, "poison"),
    (DamageType::Psychic, "psychic"),
];

fn damage_immunities() -> Vec<DamageReference> {
    IMMUNITIES
        .into_iter()
        .map(|(_, slug)| DamageReference {
            target: format!("damage-type.core.damagetype-{slug}"),
            qualifier: None,
        })
        .collect()
}

pub(in crate::platform) fn damage_rules(
    mode: grimoria_compendium::hit_points::Mode,
) -> super::super::hp::Rules {
    use super::super::hp::{DefenseInput, Rules};
    Rules {
        mode,
        defenses: IMMUNITIES
            .into_iter()
            .map(|(kind, _)| DefenseInput::typed(DefenseKind::Immunity, kind, false))
            .collect(),
    }
}

fn begin(
    state: &mut Value,
    current_size: Option<&Value>,
    instance: Uuid,
    form: &Form<'_>,
) -> Result<Value> {
    let source = form.definition;
    let selected = form.selection;
    if source.version != 1
        || source.target_save != TargetOutcome::WillingOrFailedSave
        || source.hit_points != HitPointRule::ObjectNoOverflow
    {
        return Err(Problem::missing());
    }
    let mut object = selected.object.clone();
    object.name = object.name.trim().to_owned();
    if object.name.is_empty()
        || object.name.chars().count() > 160
        || object.name.chars().any(char::is_control)
        || !(1..=99_999).contains(&object.hit_points)
        || !(1..=99).contains(&object.armor_class)
        || !selected.visible_target
        || !selected.nonmagical_whole_object
    {
        return Err(Problem::bad(
            "Attesta un bersaglio visibile e il profilo completo di un oggetto non magico.",
        ));
    }
    if current_size
        .cloned()
        .and_then(|size| serde_json::from_value::<Size>(size).ok())
        .is_some_and(|size| size != selected.target_size)
        || object.size > selected.target_size
    {
        return Err(Problem::conflict(
            "L’oggetto deve avere una taglia pari o inferiore a quella del bersaglio.",
        ));
    }
    if source.excludes_shapechangers && selected.target_is_shapechanger != Some(false) {
        return Err(Problem::conflict(
            "Conferma che il bersaglio non è un mutaforma.",
        ));
    }
    if state.get("transformation").is_some() {
        return Err(Problem::conflict(
            "Termina la trasformazione attiva prima di applicare un altro profilo.",
        ));
    }
    let raw: HitPoints = serde_json::from_value(state["hitPoints"].clone())
        .map_err(|_| Problem::conflict("Completa i punti ferita del bersaglio."))?;
    let before = effects::exhaustion::hit_points(state)?;
    if source.excludes_zero_hp && before.current == 0 {
        return Err(Problem::conflict(
            "Il bersaglio a zero punti ferita non può assumere la forma.",
        ));
    }
    let immunities = damage_immunities();
    let block = json!({
        "type":"object","size":object.size,"armorClass":object.armor_class,
        "hitPoints":object.hit_points,"defenses":{"immunities":immunities},
    });
    let profile = super::Profile {
        creature_type: "object".into(),
        size: block["size"]
            .as_str()
            .ok_or_else(Problem::internal)?
            .to_owned(),
        abilities: BTreeMap::new(),
        movement: Vec::new(),
        armor_class: object.armor_class,
        hit_points: object.hit_points,
        challenge: 0.0,
        passive_perception: None,
        saves: Vec::new(),
        skills: Vec::new(),
        defenses: Defenses::with_immunities(immunities),
    };
    state["hitPoints"] = json!(HitPoints {
        current: object.hit_points,
        maximum: object.hit_points,
        temporary: 0,
    });
    state["transformation"] = json!(Active {
        effect_id: instance,
        form: form.source.clone(),
        release: form.release,
        definition: super::Definition {
            version: 1,
            hit_points: Health::ObjectNoOverflow,
            retain: BTreeSet::new(),
            creature_type: None,
            equipment: Gear::Melded,
            blocks_casting: true,
            blocks_speech: true,
            excludes_zero_hp: source.excludes_zero_hp,
            excludes_shapechangers: source.excludes_shapechangers,
            ends_on_incapacitated: false,
            ends_on_unconscious: false,
            target_save: Some(TargetSave::WillingOrFailedSave),
            recipient_end: None,
            concentration_completion: Some(ConcentrationCompletion::UntilDispelled),
            ends_on_death: true,
            activation: None,
            criteria: None,
            reselection: None,
        },
        profile,
        object: Some(object),
        original: Some(Reserve {
            current: before.current,
            maximum: raw.maximum,
            temporary: Some(before.temporary),
        }),
        owns_temporary: false,
        until_dispelled: false,
        suspended: None,
        worn: BTreeSet::new(),
    });
    Ok(block)
}

pub(in crate::platform) fn start_creature(
    participant: &mut Value,
    effect: Uuid,
    form: &Form<'_>,
) -> Result<()> {
    let mut state = creature::form_state(participant);
    let block = begin(
        &mut state,
        participant.pointer("/statBlock/size"),
        effect,
        form,
    )?;
    let mut original = creature::body_snapshot(participant);
    for key in [
        crate::platform::combat::TEMPORARY_DURATION,
        crate::platform::combat::TEMPORARY_ORIGIN,
    ] {
        original[key] = participant[key].clone();
    }
    participant["formOriginalBlock"] = original;
    creature::project_body(participant, block)?;
    crate::platform::combat::clear_temporary_duration(participant);
    creature::write_points(participant, &state["hitPoints"]);
    participant["transformation"] = state["transformation"].clone();
    Ok(())
}

pub(in crate::platform) fn start_character(
    state: &mut Value,
    current_size: Option<f64>,
    effect: Uuid,
    form: &Form<'_>,
) -> Result<()> {
    let names = ["tiny", "small", "medium", "large", "huge", "gargantuan"];
    let size = current_size
        .filter(|value| *value >= 0.0 && value.fract() == 0.0)
        .and_then(|value| names.get(value as usize))
        .map(|size| json!(size));
    begin(state, size.as_ref(), effect, form)?;
    Ok(())
}

pub(in crate::platform) fn is_effective(state: &Value) -> bool {
    state.pointer("/transformation/object").is_some()
        && state.pointer("/transformation/suspended").is_none()
}

pub(in crate::platform) async fn character_effective(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    character: Uuid,
) -> Result<bool> {
    Ok(sqlx::query_scalar(
        "SELECT state#>'{transformation,object}' IS NOT NULL AND state#>'{transformation,suspended}' IS NULL
         FROM grimoria.character_sheets WHERE (campaign_id,character_id)=($1,$2) FOR SHARE",
    )
    .bind(campaign)
    .bind(character)
    .fetch_optional(&mut **tx)
    .await?
    .unwrap_or(false))
}

pub(in crate::platform) async fn participant_effective(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    participant: &Value,
) -> Result<bool> {
    if let Some(character) = participant["characterId"]
        .as_str()
        .and_then(|id| id.parse().ok())
    {
        character_effective(tx, campaign, character).await
    } else {
        Ok(is_effective(participant))
    }
}

pub(in crate::platform) fn expire_sheltered_temporary(participant: &mut Value) -> Result<()> {
    let key = crate::platform::combat::TEMPORARY_DURATION;
    if !is_effective(participant) || participant["formOriginalBlock"][key] != true {
        return Ok(());
    }
    let mut active =
        Active::read(participant.get("transformation"))?.ok_or_else(Problem::internal)?;
    let reserve = active.original.as_mut().ok_or_else(Problem::internal)?;
    reserve.temporary = Some(0);
    participant["transformation"] = json!(active);
    participant["formOriginalBlock"][key] = Value::Null;
    participant["formOriginalBlock"][crate::platform::combat::TEMPORARY_ORIGIN] = Value::Null;
    Ok(())
}
