//! A sourced lair grant can attest a completed spell and give concentration its existing clock.
use super::*;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(in crate::platform::combat) struct Grant {
    rule: grants::Target,
    spell: grants::Target,
    ability: Ability,
}

impl Grant {
    pub(in crate::platform::combat) fn valid(&self) -> bool {
        matches!(self.ability, Ability::Int)
            && self.rule.target.starts_with("rule.")
            && self.spell.target.starts_with("spell.")
    }
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
enum Ability {
    Str,
    Dex,
    Con,
    Int,
    Wis,
    Cha,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Witness {
    lair_rule: Reference,
    ability: Ability,
    casting_minutes: u32,
    sensor: Sensor,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Sensor {
    location: String,
    distance_feet: u32,
    familiarity: Familiarity,
    sense: Sense,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
enum Familiarity {
    Familiar,
    Obvious,
}

#[derive(Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::platform::combat) enum Sense {
    Seeing,
    Hearing,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(in crate::platform::combat) struct Attestation {
    #[serde(deserialize_with = "Deserialize::deserialize")]
    expected_concentration_id: Option<Uuid>,
    #[serde(default)]
    confirm_replacement: bool,
    casting_minutes: u32,
    uninterrupted: bool,
    sensor: Sensor,
}

pub(in crate::platform::combat) async fn attest(
    tx: &mut Tx<'_>,
    context: &Context<'_>,
    participants: &mut [Value],
    participant: Uuid,
    grant: &Grant,
    input: Attestation,
) -> Result<Value> {
    if !context.actor.is_dm {
        return Err(Problem::forbidden());
    }
    let index = creature_index(participants, participant)?;
    let member = &participants[index];
    if incapacitated(member)?
        || !suppression::present(member)
        || game::transformation::blocks_casting(member)?
    {
        return Err(Problem::conflict("La creatura non può lanciare in tana."));
    }
    let selected = grants::resolve(
        tx,
        context,
        member,
        grants::GrantKind::LairClairvoyance,
        None,
    )
    .await?;
    let data = &selected.data;
    let (minutes, range) = match (
        data["castingTime"]["unit"].as_str(),
        data["castingTime"]["amount"].as_u64(),
        data["range"]["kind"].as_str(),
        data["range"]["feet"].as_u64(),
    ) {
        (Some("minute"), Some(minutes), Some("distance"), Some(range))
            if minutes > 0 && range > 0 =>
        {
            (minutes, range)
        }
        _ => {
            return Err(Problem::conflict(
                "La fonte non definisce tempo e portata del lancio attestato.",
            ));
        }
    };
    if !input.uninterrupted || u64::from(input.casting_minutes) < minutes {
        return Err(Problem::bad(
            "Attesta il tempo di lancio trascorso in tana senza interruzioni.",
        ));
    }
    let mut sensor = input.sensor;
    sensor.location = sensor.location.trim().to_owned();
    if sensor.location.is_empty()
        || sensor.location.chars().count() > 240
        || u64::from(sensor.distance_feet) > range
    {
        return Err(Problem::bad(
            "Attesta un luogo valido entro la portata della fonte.",
        ));
    }
    let evidence = Witness {
        lair_rule: selected
            .intermediate
            .clone()
            .ok_or_else(Problem::internal)?,
        ability: grant.ability.clone(),
        casting_minutes: input.casting_minutes,
        sensor,
    };
    let identity = grants::begin(
        tx,
        context,
        participants,
        participant,
        selected,
        input.expected_concentration_id,
        input.confirm_replacement,
    )
    .await?;
    let mut state = active(&participants[index], identity.concentration_id)?;
    let Source::Spell {
        grant: Some(origin),
        ..
    } = &mut state.source
    else {
        return Err(Problem::internal());
    };
    origin.lair = Some(evidence.clone());
    participants[index]["creatureConcentration"] = json!(state);
    Ok(json!({"concentrationId":identity.concentration_id,"lairCast":evidence}))
}

pub(in crate::platform::combat) async fn set_sense(
    tx: &mut Tx<'_>,
    context: &Context<'_>,
    member: &mut Value,
    concentration: Uuid,
    sense: Sense,
) -> Result<Value> {
    if !context.actor.is_dm {
        return Err(Problem::forbidden());
    }
    let mut state = active(member, concentration)?;
    grants::active(member, concentration, grants::GrantKind::LairClairvoyance)?;
    let Source::Spell {
        grant: Some(origin),
        ..
    } = &mut state.source
    else {
        return Err(Problem::missing());
    };
    let witness = origin.lair.as_mut().ok_or_else(Problem::missing)?;
    if witness.sensor.sense == sense {
        return Err(Problem::conflict("Il sensore usa già questo senso."));
    }
    if !context.running || incapacitated(member)? || !suppression::present(member) {
        return Err(Problem::conflict(
            "Il cambio di senso richiede un’azione bonus nel turno della creatura.",
        ));
    }
    rules::payment(
        tx,
        context,
        member,
        "bonusAction",
        None,
        true,
        rules::PaymentPurpose::Ability,
    )
    .await?;
    witness.sensor.sense = sense;
    member["creatureConcentration"] = json!(state);
    rules::advance_action_revision(member)?;
    Ok(json!({"concentrationId":concentration,"sense":sense}))
}

pub(super) fn detail(witness: &Witness) -> Value {
    json!({"sensor":witness.sensor,"ability":witness.ability})
}
