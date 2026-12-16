use super::{
    item_attack_replacement::{item_available, target_present},
    model::uid,
    *,
};
use crate::platform::{
    builder::storage::combat_runtime,
    game::{effects::combat::Edit, equipment::timed_items::condition_cleansing, inventory},
};
use grimoria_compendium::rules::timed_items::{Presence, Timing};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Cleansing {
    participant_id: Uuid,
    item_id: Uuid,
    item_revision: i32,
    target_id: Uuid,
    effect_id: Uuid,
    expected_sheet_revision: Option<i32>,
    presence: Presence,
    distance_feet: u16,
    visible_target: bool,
}

fn action_pool(timing: Timing) -> &'static str {
    match timing {
        Timing::Action => "action",
        Timing::BonusAction => "bonusAction",
    }
}

pub(super) async fn apply(
    tx: &mut Tx<'_>,
    scope: &Scope<'_>,
    stored: &mut Stored,
    payload: Value,
) -> Result<Value> {
    if !scope.actor.is_dm {
        return Err(Problem::forbidden());
    }
    let input: Cleansing = serde_json::from_value(payload)
        .map_err(|_| Problem::bad("Seleziona un esemplare e la condizione da rimuovere."))?;
    let context = stored.context(scope);
    if !context.running || !context.turn_members.contains(&input.participant_id) {
        return Err(Problem::conflict(
            "La proprietà richiede il turno effettivo del portatore.",
        ));
    }
    let character = uid(target_present(stored, input.participant_id)?, "characterId")
        .ok_or_else(Problem::missing)?;
    target_present(stored, input.target_id)?;
    let runtime = combat_runtime(tx, scope.campaign, scope.actor, character, true)
        .await?
        .filter(|runtime| runtime.playable)
        .ok_or_else(Problem::missing)?;
    let items = inventory::items(tx, scope.campaign, character).await?;
    let item = items
        .iter()
        .find(|item| item.id == input.item_id && item.revision == input.item_revision)
        .ok_or_else(Problem::missing)?;
    let (active, presence, rule) = condition_cleansing(item, &runtime.state)?
        .ok_or_else(|| Problem::conflict("La proprietà dell’esemplare non è attiva."))?;
    if !item_available(tx, scope, item).await? {
        return Err(Problem::missing());
    }
    if input.presence != presence
        || !input.visible_target
        || input.distance_feet > rule.range_feet
        || input.participant_id == input.target_id && !rule.allow_self
    {
        return Err(Problem::bad(
            "Controlla la presenza dell’oggetto, la visibilità e la portata del bersaglio.",
        ));
    }
    let source = stored
        .enc
        .participants
        .iter_mut()
        .find(|row| uid(row, "id") == Some(input.participant_id))
        .ok_or_else(Problem::missing)?;
    rules::payment(
        tx,
        &context,
        source,
        action_pool(rule.timing),
        None,
        true,
        rules::PaymentPurpose::Ability,
    )
    .await?;
    let target = stored
        .enc
        .participants
        .iter_mut()
        .find(|row| uid(row, "id") == Some(input.target_id))
        .ok_or_else(Problem::missing)?;
    rules::edit_effect(
        tx,
        &context,
        target,
        Edit::Cleanse(input.effect_id, rule.conditions),
        input.expected_sheet_revision,
    )
    .await?;
    Ok(
        json!({"itemId":item.id,"itemRevision":item.revision,"itemReference":item.definition["reference"],
        "activeEffectId":active,"targetId":input.target_id,"removedEffectId":input.effect_id,
        "distanceFeet":input.distance_feet,"_dmDetails":true}),
    )
}

pub(super) async fn projection(
    tx: &mut Tx<'_>,
    scope: &Scope<'_>,
    context: &rules::Context<'_>,
    participants: &[Value],
) -> Result<Vec<Value>> {
    let mut available = Vec::new();
    for participant in participants
        .iter()
        .filter(|row| uid(row, "id").is_some_and(|id| context.turn_members.contains(&id)))
    {
        let Some(character) = uid(participant, "characterId") else {
            continue;
        };
        let items = inventory::items(tx, scope.campaign, character).await?;
        let items: Vec<_> = items
            .iter()
            .filter(|item| {
                item.definition
                    .pointer("/mechanics/data/timedItemEffect/conditionCleansing")
                    .is_some()
            })
            .collect();
        if items.is_empty() {
            continue;
        }
        let Some(runtime) = combat_runtime(tx, scope.campaign, scope.actor, character, false)
            .await?
            .filter(|runtime| runtime.playable)
        else {
            continue;
        };
        for item in items {
            if let Some((_, presence, rule)) = condition_cleansing(item, &runtime.state)?
                && participant["economy"]["pools"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .any(|pool| pool["id"] == action_pool(rule.timing) && pool["available"] == true)
                && item_available(tx, scope, item).await?
            {
                let projected = inventory::view_item(tx, scope.campaign, scope.actor, item).await?;
                available.push(json!({"participantId":participant["id"],"itemId":item.id,"itemRevision":item.revision,
                    "name":projected["name"],"presence":presence,"profile":rule}));
            }
        }
    }
    Ok(available)
}
