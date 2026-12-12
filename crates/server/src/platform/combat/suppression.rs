//! Suppressed creature records keep their identity, placement and turn clocks.

use std::collections::{BTreeMap, BTreeSet};

use super::{model::uid, *};
use crate::platform::game::effects::{combat::Effects, suppression as magic};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Edit {
    participant_id: Uuid,
    source_id: Uuid,
    target: Target,
    enabled: bool,
}

#[derive(Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
enum Target {
    Creature,
    Effect {
        effect_id: Uuid,
        origin: Option<magic::Origin>,
        #[serde(default)]
        intersection: magic::Intersection,
    },
    Summon,
}

pub(super) fn present(participant: &Value) -> bool {
    participant["magicSuppressedSummon"]
        .as_array()
        .is_none_or(Vec::is_empty)
}

pub(super) async fn apply(
    tx: &mut Tx<'_>,
    context: &rules::Context<'_>,
    participants: &mut [Value],
    payload: Value,
) -> Result<Value> {
    let edit: Edit = serde_json::from_value(payload)
        .map_err(|_| Problem::bad("Comando di soppressione non valido."))?;
    let source = magic::source(tx, context.campaign, context.actor, edit.source_id).await?;
    if source.participant == Some(edit.participant_id) && edit.enabled {
        return Err(Problem::bad(
            "La creatura all’origine del cono è fuori dalla propria area.",
        ));
    }
    let participant = participants
        .iter_mut()
        .find(|row| uid(row, "id") == Some(edit.participant_id) && row["kind"] != "character")
        .ok_or_else(Problem::missing)?;
    let target_id = match edit.target {
        Target::Creature => {
            let mut profiles = positions(participant)?;
            let mut effects = Effects::read(participant.get("ruleEffects"))?;
            if let Some(origin) = object_form_origin(participant)? {
                let mut links = summon_links(participant)?;
                if !edit.enabled || source.profile.suppresses_ongoing_spell(origin) {
                    magic::update_links(&mut links, source.id, edit.enabled);
                    store_summon_links(participant, links);
                }
            }
            let changed = if edit.enabled {
                effects.suppress_recorded_spells(source.id, source.profile.0);
                profiles.insert(source.id, source.profile.0).is_none()
            } else {
                let exited = profiles.remove(&source.id).is_some();
                effects.release_suppression(source.id) || exited
            };
            if !changed {
                return Err(already());
            }
            store_positions(participant, profiles);
            participant["ruleEffects"] = effects.value();
            game::transformation::creature::reconcile(participant, false)?;
            None
        }
        Target::Effect {
            effect_id,
            origin,
            intersection,
        } => {
            let mut effects = Effects::read(participant.get("ruleEffects"))?;
            if !effects.set_suppression(effect_id, &source, origin, intersection, edit.enabled)? {
                return Err(already());
            }
            participant["ruleEffects"] = effects.value();
            game::transformation::creature::reconcile(participant, false)?;
            Some(effect_id)
        }
        Target::Summon => {
            if uid(participant, "transformedObject").is_some() {
                return Err(Problem::bad(
                    "Per un oggetto trasformato attesta la posizione in antimagia.",
                ));
            }
            if participant["summonId"].is_null() {
                return Err(Problem::bad(
                    "Il partecipante non è un’evocazione registrata.",
                ));
            }
            if edit.enabled && !source.profile.suppresses_summons {
                return Err(Problem::conflict(
                    "Questa fonte non sospende la presenza dell’evocazione.",
                ));
            }
            let mut links = summon_links(participant)?;
            if !magic::update_links(&mut links, source.id, edit.enabled) {
                return Err(already());
            }
            store_summon_links(participant, links);
            None
        }
    };
    rules::advance_action_revision(participant)?;
    Ok(
        json!({"participantId":edit.participant_id,"effectId":target_id,"sourceId":source.id,
        "enabled":edit.enabled,"_dmDetails":true}),
    )
}

fn object_form_origin(participant: &Value) -> Result<Option<magic::Origin>> {
    participant
        .get("objectFormOrigin")
        .map(|origin| serde_json::from_value(origin.clone()).map_err(|_| Problem::internal()))
        .transpose()
}

fn already() -> Problem {
    Problem::conflict("La posizione attestata coincide con quella già registrata.")
}

const POSITIONS: &str = "magicSuppressionPresence";

pub(super) fn positions(participant: &Value) -> Result<BTreeMap<Uuid, magic::Profile>> {
    participant.get(POSITIONS).map_or_else(
        || Ok(BTreeMap::new()),
        |raw| serde_json::from_value(raw.clone()).map_err(|_| Problem::internal()),
    )
}

pub(super) fn suppresses_ongoing_spell(participant: &Value, origin: magic::Origin) -> Result<bool> {
    Ok(positions(participant)?
        .values()
        .any(|profile| profile.suppresses_ongoing_spell(origin)))
}

pub(super) fn reset_position(participant: &mut Value) -> Result<()> {
    let profiles = positions(participant)?;
    if !profiles.is_empty() {
        let mut effects = Effects::read(participant.get("ruleEffects"))?;
        for id in profiles.into_keys() {
            effects.release_suppression(id);
        }
        participant["ruleEffects"] = effects.value();
        store_positions(participant, BTreeMap::new());
        game::transformation::creature::reconcile(participant, false)?;
    }
    Ok(())
}

fn store_positions(participant: &mut Value, profiles: BTreeMap<Uuid, magic::Profile>) {
    if profiles.is_empty() {
        if let Some(fields) = participant.as_object_mut() {
            fields.remove(POSITIONS);
        }
    } else {
        participant[POSITIONS] = json!(profiles);
    }
}

pub(super) fn hide_positions(participant: &mut Value) -> Result<()> {
    let ids: Vec<_> = positions(participant)?.into_keys().collect();
    if !ids.is_empty() {
        participant["antimagicZones"] = json!(ids);
    }
    if let Some(fields) = participant.as_object_mut() {
        fields.remove(POSITIONS);
    }
    Ok(())
}

fn summon_links(participant: &Value) -> Result<BTreeSet<Uuid>> {
    participant.get("magicSuppressedSummon").map_or_else(
        || Ok(BTreeSet::new()),
        |raw| serde_json::from_value(raw.clone()).map_err(|_| Problem::internal()),
    )
}

fn store_summon_links(participant: &mut Value, links: BTreeSet<Uuid>) {
    if links.is_empty() {
        if let Some(fields) = participant.as_object_mut() {
            fields.remove("magicSuppressedSummon");
        }
    } else {
        participant["magicSuppressedSummon"] = json!(links);
    }
}

pub(super) async fn reconcile(tx: &mut Tx<'_>, campaign: Uuid, stored: &mut Stored) -> Result<()> {
    reconcile_sources(tx, campaign, stored, None).await
}

async fn reconcile_sources(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    stored: &mut Stored,
    retiring: Option<Uuid>,
) -> Result<()> {
    let mut ids = BTreeSet::new();
    for object in &stored.enc.created_objects {
        ids.extend(object.suppressor_ids());
    }
    for participant in &stored.enc.participants {
        ids.extend(summon_links(participant)?);
        ids.extend(positions(participant)?.into_keys());
        if let Some(raw) = participant.get("ruleEffects") {
            ids.extend(Effects::read(Some(raw))?.suppressors());
        }
    }
    if ids.is_empty() {
        return Ok(());
    }
    let mut active: BTreeSet<Uuid> = sqlx::query_scalar(
        "SELECT id FROM grimoria.active_suppression_sources
         WHERE campaign_id=$1 AND id=ANY($2)",
    )
    .bind(campaign)
    .bind(ids.iter().copied().collect::<Vec<_>>())
    .fetch_all(&mut **tx)
    .await?
    .into_iter()
    .collect();
    active.extend(retiring);
    for id in ids.difference(&active) {
        release(stored, *id)?;
    }
    Ok(())
}

pub(super) fn release(stored: &mut Stored, id: Uuid) -> Result<bool> {
    let mut any = false;
    for object in &mut stored.enc.created_objects {
        any |= object.release(id);
    }
    for participant in &mut stored.enc.participants {
        let mut profiles = positions(participant)?;
        let exited = profiles.remove(&id).is_some();
        if exited {
            store_positions(participant, profiles);
        }
        let mut summon = summon_links(participant)?;
        let mut changed = summon.remove(&id);
        if changed {
            store_summon_links(participant, summon);
        }
        changed |= exited;
        if let Some(raw) = participant.get("ruleEffects") {
            let mut effects = Effects::read(Some(raw))?;
            if effects.release_suppression(id) {
                participant["ruleEffects"] = effects.value();
                game::transformation::creature::reconcile(participant, false)?;
                changed = true;
            }
        }
        if changed {
            rules::advance_action_revision(participant)?;
            any = true;
        }
    }
    if any {
        stored.revision = stored
            .revision
            .checked_add(1)
            .ok_or_else(Problem::internal)?;
    }
    Ok(any)
}

pub(in crate::platform) async fn retire(
    tx: &mut Tx<'_>,
    actor: &game::GameActor,
    end: &game::concentration::End,
) -> Result<()> {
    retire_source(tx, actor, end.campaign, end.id, end.command).await
}

pub(in crate::platform) async fn retire_source(
    tx: &mut Tx<'_>,
    actor: &game::GameActor,
    campaign: Uuid,
    source_id: Uuid,
    command: Uuid,
) -> Result<()> {
    // Apply causal terminations without writing the encounter. The PG markers
    // are authoritative until Combat next reconciles the encounter JSON.
    if let Some(mut before) = super::load_inner(tx, campaign, None, false, false).await? {
        reconcile_sources(tx, campaign, &mut before, Some(source_id)).await?;
        let mut after = before.clone();
        if release(&mut after, source_id)? {
            let scope = Scope {
                campaign,
                actor,
                cmd: Some(command),
            };
            let context = after.context(&scope);
            Box::pin(creature_focus::end_incapacitated(
                tx,
                &context,
                &mut after.enc.participants,
            ))
            .await?;
            return projection::notify(tx, campaign, Some(&before), Some(&after)).await;
        }
        return events::changed_for_dms(tx, campaign, "combat.changed").await;
    }
    Ok(())
}
