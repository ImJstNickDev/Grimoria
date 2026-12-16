//! Physical d20 observations for creature attacks affected by a typed hit.
use crate::platform::{
    Problem, Result,
    game::effects::attacks::{Circumstances, Conditions},
    physical_d20::Mode,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

use super::super::{Stored, Tx, rules};

#[derive(Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct TableCircumstances {
    within_five_feet: Option<bool>,
    #[serde(default)]
    advantage: bool,
    #[serde(default)]
    disadvantage: bool,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(in crate::platform::combat) struct Evidence {
    expected_mode: Mode,
    dice: Vec<u8>,
    circumstances: TableCircumstances,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Preview {
    participant_id: Uuid,
    target_id: Uuid,
    #[serde(default)]
    independent_attack: bool,
    circumstances: TableCircumstances,
}

fn participants(stored: &Stored, source: Uuid, target: Uuid) -> Result<(&Value, &Value)> {
    if source == target || !stored.enc.active_visit() {
        return Err(Problem::missing());
    }
    let source = stored.enc.participant(source)?;
    let target = stored.enc.participant(target)?;
    if source["kind"] == "character"
        || !super::super::suppression::present(source)
        || !super::super::suppression::present(target)
    {
        return Err(Problem::missing());
    }
    Ok((source, target))
}

async fn mode(
    tx: &mut Tx<'_>,
    context: &rules::Context<'_>,
    attacker: &Value,
    target: &Value,
    target_is_object: bool,
    table: &TableCircumstances,
    recorded_within: Option<bool>,
    help_advantage: bool,
) -> Result<Mode> {
    if recorded_within
        .zip(table.within_five_feet)
        .is_some_and(|(recorded, attested)| recorded != attested)
    {
        return Err(Problem::bad(
            "La distanza deve coincidere con quella dell’attacco.",
        ));
    }
    let circumstance = Circumstances {
        within_five_feet: recorded_within.or(table.within_five_feet),
        ..Circumstances::default()
    };
    let effects = rules::attack_effects(tx, context, attacker).await?;
    let target_conditions = if target_is_object {
        Conditions::default()
    } else {
        rules::attack_effects(tx, context, target)
            .await?
            .attack_conditions()
    };
    let (own_advantage, own_disadvantage) = effects.condition_modes("roll.attack");
    let (advantage, disadvantage) = effects
        .attack_conditions()
        .modes(&target_conditions, &circumstance);
    Ok(Mode::from_facts(
        advantage || own_advantage || table.advantage || help_advantage,
        disadvantage || own_disadvantage || table.disadvantage,
    ))
}

pub(in crate::platform::combat) async fn preview(
    tx: &mut Tx<'_>,
    context: &rules::Context<'_>,
    stored: &Stored,
    payload: Value,
) -> Result<Value> {
    let value: Preview = serde_json::from_value(payload)
        .map_err(|_| Problem::bad("Attestazioni del tiro non valide."))?;
    let (attacker, target) = participants(stored, value.participant_id, value.target_id)?;
    let help_id = value
        .independent_attack
        .then(|| {
            super::super::help::for_creature_attack(stored, value.participant_id, value.target_id)
        })
        .and_then(|received| received.first().copied());
    let mode = mode(
        tx,
        context,
        attacker,
        target,
        stored.is_object(value.target_id),
        &value.circumstances,
        None,
        help_id.is_some(),
    )
    .await?;
    Ok(
        json!({"mode":mode,"dice":mode.dice(),"revision":stored.revision,
        "helpId":help_id}),
    )
}

pub(in crate::platform::combat) async fn validate(
    tx: &mut Tx<'_>,
    context: &rules::Context<'_>,
    stored: &Stored,
    attacker_id: Uuid,
    target_id: Uuid,
    natural: u8,
    recorded_within: Option<bool>,
    help_advantage: bool,
    evidence: Option<&Evidence>,
) -> Result<Option<Value>> {
    let attacker = stored.enc.participant(attacker_id)?;
    let target = stored.enc.participant(target_id)?;
    let target_is_object = stored.is_object(target_id);
    let attacker_conditions = Conditions::read(attacker.get("ruleEffects"))?;
    let target_requires_evidence = !target_is_object
        && Conditions::read(target.get("ruleEffects"))?.typed_attacks_against_advantage();
    let required = help_advantage
        || attacker_conditions.typed_attack_disadvantage()
        || target_requires_evidence;
    let Some(evidence) = evidence else {
        return if required {
            Err(Problem::bad(
                "Verifica la modalità e attesta tutti i d20 fisici richiesti.",
            ))
        } else {
            Ok(None)
        };
    };
    let (attacker, target) = participants(stored, attacker_id, target_id)?;
    let mode = mode(
        tx,
        context,
        attacker,
        target,
        target_is_object,
        &evidence.circumstances,
        recorded_within,
        help_advantage,
    )
    .await?;
    if mode != evidence.expected_mode {
        return Err(Problem::conflict(
            "La modalità del tiro è cambiata. Verifica le attestazioni.",
        ));
    }
    if mode.choose(&evidence.dice) != Some(natural) {
        return Err(Problem::bad(
            "Attesta i d20 fisici e il risultato selezionato con la modalità calcolata.",
        ));
    }
    Ok(Some(
        json!({"mode":mode,"dice":evidence.dice,"circumstances":evidence.circumstances}),
    ))
}
