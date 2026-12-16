use grimoria_compendium::rules::timed_items::{DefenseKind, Definition};
use serde::{Deserialize, Serialize};

use super::{
    Effect, EntryRef, Modifier, Problem, Result, Tx, Uuid, Value, decode_effects, json,
    suppression, timing::Duration,
};

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Origin {
    item: Uuid,
    requires_attunement: bool,
    while_equipped: bool,
    ends_on_incapacitated: bool,
    dismissible: bool,
}

pub(in crate::platform::game) fn attach(
    state: &mut Value,
    item: Uuid,
    source: EntryRef,
    release: Uuid,
    definition: &Definition,
    duration: Duration,
    requires_attunement: bool,
) -> Result<Uuid> {
    let mut effects = decode_effects(state.get("effects"))?;
    if effects
        .iter()
        .any(|effect| effect.timed_item.is_some_and(|origin| origin.item == item))
    {
        return Err(Problem::conflict(
            "L’effetto dell’esemplare è già in corso.",
        ));
    }
    let declared_modifiers = definition
        .defenses
        .iter()
        .map(|defense| {
            let damage_type = Some(defense.damage_type);
            match defense.kind {
                DefenseKind::Resistance => Modifier::Resistance { damage_type },
                DefenseKind::Immunity => Modifier::Immunity { damage_type },
            }
        })
        .chain(definition.fly_speed.map(|feet| Modifier::Fly {
            amount: i32::from(feet),
        }))
        .collect();
    let id = Uuid::new_v4();
    effects.push(Effect {
        id,
        name: String::new(),
        description: String::new(),
        reference: Some(source),
        source_release_id: Some(release),
        operational: true,
        concentration: false,
        concentration_id: None,
        declared_modifiers,
        summon_resistance: None,
        condition: None,
        duration: Some(duration),
        item_control: None,
        timed_item: Some(Origin {
            item,
            requires_attunement,
            while_equipped: definition.while_equipped,
            ends_on_incapacitated: definition.ends_on_incapacitated,
            dismissible: definition.dismissible,
        }),
        definition: None,
        exhaustion: None,
        lifecycle: None,
        physical_bonus_nonce: None,
        item_curse: None,
        restrict_movement_and_actions: false,
        forced_incapacitation: false,
        whole_target_inside: false,
        suppressed_by: Default::default(),
        suppression_source: false,
        antimagic_area_immune: false,
        cast_origin: None,
    });
    state["effects"] = json!(effects);
    Ok(id)
}

pub(in crate::platform::game) fn active(state: &Value, item: Uuid) -> Result<Option<Uuid>> {
    Ok(decode_effects(state.get("effects"))?
        .into_iter()
        .find(|row| row.timed_item.is_some_and(|source| source.item == item))
        .map(|row| row.id))
}

pub(in crate::platform::game) fn usable(state: &Value, item: Uuid) -> Result<Option<Uuid>> {
    Ok(for_projection(state)?
        .into_iter()
        .find(|row| !row.suppressed() && row.timed_item.is_some_and(|source| source.item == item))
        .map(|row| row.id))
}

pub(in crate::platform::game) fn dismiss(state: &mut Value, item: Uuid) -> Result<Uuid> {
    let mut effects = decode_effects(state.get("effects"))?;
    let index = effects
        .iter()
        .position(|row| {
            row.timed_item
                .is_some_and(|source| source.item == item && source.dismissible)
        })
        .ok_or_else(Problem::missing)?;
    let id = effects.remove(index).id;
    state["effects"] = json!(effects);
    Ok(id)
}

pub(super) fn ends_on_incapacitated(effect: &Effect) -> bool {
    effect
        .timed_item
        .is_some_and(|source| source.ends_on_incapacitated)
}

pub(in crate::platform::game) fn end_incapacitated(state: &mut Value) -> Result<usize> {
    let mut effects = decode_effects(state.get("effects"))?;
    let old_len = effects.len();
    effects.retain(|effect| !ends_on_incapacitated(effect));
    let ended = old_len - effects.len();
    if ended > 0 {
        state["effects"] = json!(effects);
    }
    Ok(ended)
}

pub(super) fn for_projection(state: &Value) -> Result<Vec<Effect>> {
    let mut effects = decode_effects(state.get("effects"))?;
    if !effects.iter().any(|row| row.timed_item.is_some()) {
        return Ok(effects);
    }
    let presence = suppression::Presence::read(state)?;
    for row in &mut effects {
        if let Some(origin) = row.timed_item.filter(|origin| origin.while_equipped) {
            row.suppressed_by.extend(presence.character.keys().copied());
            row.suppressed_by.extend(
                presence
                    .items
                    .get(&origin.item)
                    .into_iter()
                    .flatten()
                    .copied(),
            );
            if !super::super::transformation::equipment_available(state, Some(origin.item))? {
                row.suppressed_by.insert(origin.item);
            }
        }
    }
    Ok(effects)
}

pub(in crate::platform::game) async fn prune_equipment(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    character: Uuid,
    state: &mut Value,
) -> Result<usize> {
    let mut effects = decode_effects(state.get("effects"))?;
    let items = effects
        .iter()
        .filter_map(|row| {
            row.timed_item
                .filter(|origin| origin.while_equipped)
                .map(|origin| origin.item)
        })
        .collect::<Vec<_>>();
    if items.is_empty() {
        return Ok(0);
    }
    let kept: std::collections::BTreeMap<Uuid, bool> = sqlx::query_as::<_, (Uuid, bool)>(
        "SELECT id, COALESCE(runtime->'attuned'='true'::jsonb,false)
         FROM grimoria.inventory_items WHERE campaign_id=$1 AND character_id=$2
           AND id=ANY($3) AND quantity=1 AND runtime->'equipped'='true'::jsonb",
    )
    .bind(campaign)
    .bind(character)
    .bind(items)
    .fetch_all(&mut **tx)
    .await?
    .into_iter()
    .collect();
    let old_len = effects.len();
    effects.retain(|row| {
        row.timed_item
            .filter(|origin| origin.while_equipped)
            .is_none_or(|origin| {
                kept.get(&origin.item)
                    .is_some_and(|attuned| !origin.requires_attunement || *attuned)
            })
    });
    let ended = old_len - effects.len();
    if ended > 0 {
        state["effects"] = json!(effects);
    }
    Ok(ended)
}
