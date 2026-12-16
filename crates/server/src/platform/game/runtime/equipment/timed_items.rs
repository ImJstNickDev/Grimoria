use grimoria_compendium::rules::{
    Truth,
    timed_items::{AttackReplacement, ConditionCleansing, Definition, Presence, Timing},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

use super::{attunement, attunement_required, save_runtime};
use crate::platform::{
    Problem, Result,
    combat::{AbilityCombat, AbilityTurn},
    game::{
        GameActor, Tx,
        effects::{self, timing::Duration},
        inventory::{Item, Sheet},
    },
};

#[derive(Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct UseState {
    pending_dawn: bool,
    dawn_occurrence: u32,
}

impl UseState {
    fn read(item: &Item) -> Result<Self> {
        item.runtime.get("timedItemUse").map_or_else(
            || Ok(Self::default()),
            |raw| serde_json::from_value(raw.clone()).map_err(|_| Problem::internal()),
        )
    }
}

pub(super) fn definition(item: &Item) -> Option<Definition> {
    let data = &item.definition["mechanics"]["data"];
    if item.definition.pointer("/mechanics/kind") != Some(&json!("magic-item"))
        || data.get("charges").is_some()
    {
        return None;
    }
    let definition: Definition =
        serde_json::from_value(data.get("timedItemEffect")?.clone()).ok()?;
    definition.valid().then_some(definition)
}

pub(in crate::platform) fn attack_replacement(
    item: &Item,
    state: &Value,
) -> Result<Option<(Uuid, Presence, AttackReplacement)>> {
    Ok(active_profile(item, state)?
        .and_then(|(id, profile)| Some((id, profile.presence, profile.attack_replacement?))))
}

pub(in crate::platform) fn condition_cleansing(
    item: &Item,
    state: &Value,
) -> Result<Option<(Uuid, Presence, ConditionCleansing)>> {
    Ok(active_profile(item, state)?
        .and_then(|(id, profile)| Some((id, profile.presence, profile.condition_cleansing?))))
}

fn active_profile(item: &Item, state: &Value) -> Result<Option<(Uuid, Definition)>> {
    let rule = definition(item).filter(|profile| {
        (profile.attack_replacement.is_some() || profile.condition_cleansing.is_some())
            && item.quantity == 1
            && item.runtime["equipped"] == true
            && (!attunement_required(&item.definition) || item.runtime["attuned"] == true)
    });
    Ok(match rule {
        Some(profile) => {
            effects::timed_items::usable(state, item.id)?.map(|effect| (effect, profile))
        }
        None => None,
    })
}

pub(super) fn view(
    sheet: &Sheet,
    item: &Item,
    turn: Option<AbilityTurn>,
    source_available: bool,
) -> Result<Option<Value>> {
    let Some(definition) = definition(item) else {
        return Ok(None);
    };
    let used = UseState::read(item)?;
    let active = effects::timed_items::active(&sheet.state, item.id)?;
    Ok(Some(json!({
        "timing":definition.timing,"presence":definition.presence,"durationRounds":definition.duration_rounds,
        "available":source_available && item.quantity == 1 && !used.pending_dawn && active.is_none()
            && (definition.presence == Presence::Touch || item.runtime["equipped"] == true),
        "canDismiss":definition.dismissible && active.is_some(), "activeEffectId":active,
        "pendingDawn":used.pending_dawn,"dawnOccurrence":used.dawn_occurrence,"expectedTurn":turn,
    })))
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(in crate::platform::game) struct Selection {
    presence: Presence,
    expected_turn: Option<AbilityTurn>,
    #[serde(default)]
    confirm_action: bool,
}

pub(super) async fn invoke(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &GameActor,
    sheet: &mut Sheet,
    item: &Item,
    selection: Selection,
    combat: Option<&mut AbilityCombat>,
) -> Result<(Value, Value)> {
    let profile = definition(item)
        .filter(|_| item.quantity == 1)
        .ok_or_else(Problem::missing)?;
    if !selection.confirm_action {
        return Err(Problem::bad(
            "Conferma l’impiego dell’azione prevista al tavolo.",
        ));
    }
    let requires_attunement = attunement_required(&item.definition);
    if selection.presence != profile.presence
        || (profile.presence != Presence::Touch && item.runtime["equipped"] != true)
        || (requires_attunement && item.runtime["attuned"] != true)
        || !attunement::meets_requirement(tx, campaign, actor, sheet, item).await?
        || !attunement::meets_stored_requirement(tx, campaign, actor, item).await?
        || effects::suppression::item_suppressed(&sheet.state, item.id, &item.definition)?
        || super::super::activation::incapacitated(&sheet.state)? == Truth::True
    {
        return Err(Problem::conflict(
            "Le condizioni di attivazione dell’esemplare non sono soddisfatte.",
        ));
    }
    let mut use_state = UseState::read(item)?;
    if use_state.pending_dawn {
        return Err(Problem::conflict(
            "L’esemplare deve recuperare il suo uso all’alba.",
        ));
    }
    if combat.as_deref().map(AbilityCombat::turn) != selection.expected_turn {
        return Err(Problem::conflict(
            "Il turno è cambiato. Controlla l’incontro prima di riprovare.",
        ));
    }
    let source = super::super::resources::read_reference(&item.definition["reference"])
        .ok_or_else(Problem::missing)?;
    let release = item
        .definition
        .pointer("/mechanics/releaseId")
        .and_then(Value::as_str)
        .and_then(|id| id.parse().ok())
        .ok_or_else(Problem::missing)?;
    let rounds = u32::from(profile.duration_rounds);
    let duration = if let Some(window) = combat {
        match profile.timing {
            Timing::Action => window.spend_form_action(tx, campaign, actor).await?,
            Timing::BonusAction => {
                window.spend_bonus(tx, campaign, actor).await?;
            }
        }
        window.duration(sheet.id, rounds)
    } else {
        Duration::unanchored(sheet.id, rounds)
    };
    let effect = effects::timed_items::attach(
        &mut sheet.state,
        item.id,
        source,
        release,
        &profile,
        duration,
        requires_attunement,
    )?;
    use_state.pending_dawn = true;
    let mut runtime = item.runtime.clone();
    runtime["timedItemUse"] = json!(use_state);
    save_runtime(tx, campaign, item.id, &runtime).await?;
    Ok((
        json!({"itemId":item.id,"pendingDawn":false}),
        json!({"itemId":item.id,"effectId":effect,"pendingDawn":true}),
    ))
}

pub(super) async fn recover(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &GameActor,
    item: &Item,
    occurrence: u32,
) -> Result<(Value, Value)> {
    if !actor.is_dm {
        return Err(Problem::forbidden());
    }
    if definition(item).is_none() {
        return Err(Problem::missing());
    }
    let mut use_state = UseState::read(item)?;
    if !use_state.pending_dawn || occurrence <= use_state.dawn_occurrence {
        return Err(Problem::conflict(
            "Indica il progressivo di un’alba successiva all’ultima registrata.",
        ));
    }
    let before =
        json!({"itemId":item.id,"pendingDawn":true,"dawnOccurrence":use_state.dawn_occurrence});
    use_state.pending_dawn = false;
    use_state.dawn_occurrence = occurrence;
    let mut runtime = item.runtime.clone();
    runtime["timedItemUse"] = json!(use_state);
    save_runtime(tx, campaign, item.id, &runtime).await?;
    Ok((
        before,
        json!({"itemId":item.id,"pendingDawn":false,"dawnOccurrence":occurrence}),
    ))
}
