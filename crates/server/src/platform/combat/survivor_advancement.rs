//! Advancement owned by the returning creature, rather than its encounter presentation.
use super::{model::Reference, *};

pub(super) const LEVEL: &str = "survivorLevel";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Advance {
    participant_id: Uuid,
    reference: Reference,
    expected_level: u8,
    hit_die_result: u64,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Profile {
    count: u64,
    sides: u64,
    constitution: i64,
}

impl Profile {
    fn from_block(block: &Value) -> Result<Option<Self>> {
        let Some(declaration) = block.get("survivorAdvancement") else {
            return Ok(None);
        };
        if declaration != &json!({"version":1}) {
            return Err(Problem::internal());
        }
        let integer = |path: &str| {
            block
                .pointer(path)
                .and_then(Value::as_i64)
                .ok_or_else(Problem::internal)
        };
        let positive = |path: &str| {
            block
                .pointer(path)
                .and_then(Value::as_u64)
                .ok_or_else(Problem::internal)
        };
        let count = positive("/hitDice/count")?;
        let sides = positive("/hitDice/sides")?;
        let constitution = integer("/abilities/con")?;
        if count == 0
            || count.checked_add(2).is_none()
            || sides < 2
            || !(1..=30).contains(&constitution)
            || !(1..=1_000_000).contains(&integer("/hitPoints")?)
        {
            return Err(Problem::internal());
        }
        Ok(Some(Self {
            count,
            sides,
            constitution,
        }))
    }

    fn state(self, level: u8) -> Value {
        json!({"level":level,"hitDice":{"count":self.count+u64::from(level-1),"sides":self.sides}})
    }

    fn advance(self, level: u8, maximum: i64, face: u64) -> Result<(u8, i64)> {
        if !(1..=2).contains(&level) {
            return Err(Problem::conflict(
                "Il sopravvissuto ha raggiunto il livello massimo.",
            ));
        }
        if !(1..=self.sides).contains(&face) {
            return Err(Problem::bad(
                "Indica il risultato di un Dado Vita del profilo.",
            ));
        }
        let modifier = (self.constitution - 10).div_euclid(2);
        let updated = i64::try_from(face)
            .ok()
            .and_then(|face| face.checked_add(modifier))
            .and_then(|increase| maximum.checked_add(increase.max(1)))
            .filter(|value| (1..=1_000_000).contains(value))
            .ok_or_else(|| Problem::conflict("Limite dei PF massimi raggiunto."))?;
        Ok((level + 1, updated))
    }
}

pub(super) fn level(participant: &Value) -> Result<u8> {
    match participant.get(LEVEL) {
        None => Ok(1),
        Some(value) => value
            .as_u64()
            .filter(|number| (1..=3).contains(number))
            .map(|number| number as u8)
            .ok_or_else(Problem::internal),
    }
}

fn is_transformed(participant: &Value) -> bool {
    participant["transformation"].is_object()
        && participant["transformation"]["suspended"].is_null()
}

pub(super) fn view(participant: &Value) -> Result<Option<Value>> {
    if is_transformed(participant) {
        return Ok(None);
    }
    Profile::from_block(&participant["statBlock"])?
        .map(|profile| Ok(profile.state(level(participant)?)))
        .transpose()
}

pub(super) async fn command(
    tx: &mut Tx<'_>,
    scope: &Scope<'_>,
    stored: &mut Stored,
    payload: Value,
) -> Result<Value> {
    if !scope.actor.is_dm {
        return Err(Problem::forbidden());
    }
    let input: Advance = model::decode(payload)?;
    let participant = stored.enc.participant(input.participant_id)?;
    if model::uid(participant, "characterId").is_some()
        || model::uid(participant, "summonId").is_some()
        || stored.is_object(input.participant_id)
        || is_transformed(participant)
        || participant["dead"] == true
        || participant["life"] == "dead"
        || !suppression::present(participant)
    {
        return Err(Problem::conflict("Questa creatura non può avanzare."));
    }
    if participant["reference"] != json!(input.reference)
        || level(participant)? != input.expected_level
    {
        return Err(Problem::conflict(
            "Il profilo o il livello del sopravvissuto è cambiato.",
        ));
    }
    let profile = Profile::from_block(&participant["statBlock"])?.ok_or_else(|| {
        Problem::conflict("Il profilo non dichiara l’avanzamento dei sopravvissuti.")
    })?;
    let block = library::stat_block(tx, scope.campaign, scope.actor, &input.reference).await?;
    if Profile::from_block(&block)? != Some(profile) {
        return Err(Problem::conflict(
            "La stampa del profilo di avanzamento è cambiata.",
        ));
    }
    let maximum = participant["maxHp"]
        .as_i64()
        .filter(|maximum| (1..=1_000_000).contains(maximum))
        .ok_or_else(Problem::internal)?;
    let (new_level, new_maximum) =
        profile.advance(input.expected_level, maximum, input.hit_die_result)?;
    let mut before = profile.state(input.expected_level);
    before["maxHp"] = json!(maximum);
    let mut after = profile.state(new_level);
    after["maxHp"] = json!(new_maximum);

    let participant = stored.enc.participant_mut(input.participant_id)?;
    participant[LEVEL] = json!(new_level);
    participant["maxHp"] = json!(new_maximum);
    rules::advance_action_revision(participant)?;
    Ok(
        json!({"reference":input.reference,"hitDieResult":input.hit_die_result,"before":before,"after":after}),
    )
}
