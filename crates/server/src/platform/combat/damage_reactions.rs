//! Reactions that occur after the encounter records effective typed damage.
use super::{Stored, Tx, creature_action_results as physical, creature_actions, model, rules};
use crate::platform::{
    Problem, Result,
    game::effects::{
        combat::Edit,
        timing::{Anchor, Duration},
    },
};
use grimoria_compendium::hit_points::DamageType;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use uuid::Uuid;

pub(super) const STATE: &str = "observedDamageReaction";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Recipe {
    pub id: String,
    pub index: usize,
    incoming_damage_types: Option<BTreeSet<DamageType>>,
    radius_feet: u16,
    physical_save: physical::Save,
    condition_on_failure: Option<FailureCondition>,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct FailureCondition {
    condition: Condition,
    rounds: u32,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
enum Condition {
    Deafened,
}

impl Condition {
    fn code(self) -> &'static str {
        match self {
            Self::Deafened => "deafened",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Deafened => "Assordato",
        }
    }
}

impl Recipe {
    fn ability<'a>(&self, block: &'a Value) -> &'a Value {
        &block["reactions"][self.index]
    }

    pub(super) fn valid(&self, block: &Value) -> bool {
        self.index <= 255
            && (1..=120).contains(&self.radius_feet)
            && self
                .incoming_damage_types
                .as_ref()
                .is_none_or(|types| !types.is_empty())
            && self
                .condition_on_failure
                .is_none_or(|effect| (1..=99_999).contains(&effect.rounds))
            && self.ability(block)["name"]
                .as_str()
                .is_some_and(|name| !name.trim().is_empty())
            && self.physical_save.valid(self.ability(block))
    }
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct Opportunity {
    id: Uuid,
    encounter: Uuid,
    visit: i32,
    ability: String,
    eligible_targets: BTreeSet<Uuid>,
}

impl Opportunity {
    fn read(member: &Value, rule: &Recipe, enc: Uuid, visit: i32) -> Result<Option<Self>> {
        let Some(value) = member.get(STATE) else {
            return Ok(None);
        };
        let observed: Self =
            serde_json::from_value(value.clone()).map_err(|_| Problem::internal())?;
        Ok(
            (observed.encounter == enc && observed.visit == visit && observed.ability == rule.id)
                .then_some(observed),
        )
    }
}

pub(super) fn observe(
    context: &rules::Context<'_>,
    participants: &mut [Value],
    source_index: usize,
    parts: &Value,
) -> Result<()> {
    let source = &participants[source_index];
    let Some(rule) = creature_actions::damage_reaction(source)? else {
        return Ok(());
    };
    let observed = if context.running
        && context.frontier > 0
        && creature_actions::can_act(source)?
        && rule
            .incoming_damage_types
            .as_ref()
            .is_none_or(|types| physical::has_effective_type(parts, types))
    {
        let source_id = model::required(source, "id")?;
        let eligible_targets = participants
            .iter()
            .filter(|target| super::suppression::present(target) && target["dead"] != true)
            .filter_map(|target| model::uid(target, "id"))
            .filter(|id| rule.physical_save.can_target_source || *id != source_id)
            .collect();
        Some(Opportunity {
            id: context.command_id.ok_or_else(Problem::internal)?,
            encounter: context.encounter,
            visit: context.frontier,
            ability: rule.id,
            eligible_targets,
        })
    } else {
        None
    };
    let member = participants[source_index]
        .as_object_mut()
        .ok_or_else(Problem::internal)?;
    match observed {
        Some(observed) => {
            member.insert(STATE.into(), json!(observed));
        }
        None => {
            member.remove(STATE);
        }
    }
    Ok(())
}

pub(super) fn view(
    encounter: &model::Encounter,
    member: &Value,
    rule: &Recipe,
    economy: &Value,
) -> Result<Value> {
    let ability = rule.ability(&member["statBlock"]);
    let mut value = json!({"id":rule.id,"name":ability["name"]});
    if encounter.active_visit()
        && let Some(observed) = Opportunity::read(member, rule, encounter.id, encounter.frontier)?
    {
        let can_use = !observed.eligible_targets.is_empty()
            && creature_actions::can_act(member)?
            && economy["pools"].as_array().is_some_and(|pools| {
                pools
                    .iter()
                    .any(|pool| pool["id"] == "reaction" && pool["available"] == true)
            });
        value["opportunity"] = json!({
            "id":observed.id,
            "canUse":can_use,
            "radiusFeet":rule.radius_feet,
            "eligibleTargets":observed.eligible_targets,
            "physicalSave":rule.physical_save.view(ability),
            "conditionOnFailure":rule.condition_on_failure.map(|effect| {
                json!({"name":effect.condition.label(),"rounds":effect.rounds})
            }),
        });
    }
    Ok(value)
}

pub(super) fn saving_throw(
    encounter: &model::Encounter,
    member: &Value,
    opportunity: Uuid,
    targets: &BTreeSet<Uuid>,
) -> Result<physical::Save> {
    let unavailable = || Problem::conflict("La reazione al danno non è più disponibile.");
    let rule = creature_actions::damage_reaction(member)?.ok_or_else(unavailable)?;
    let observed = Opportunity::read(member, &rule, encounter.id, encounter.frontier)?
        .filter(|details| details.id == opportunity)
        .ok_or_else(unavailable)?;
    if !creature_actions::can_act(member)? || !targets.is_subset(&observed.eligible_targets) {
        return Err(unavailable());
    }
    Ok(rule.physical_save)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Resolution {
    participant_id: Uuid,
    opportunity_id: Uuid,
    area_confirmed: bool,
    physical_save: physical::PhysicalSave,
}

pub(super) async fn resolve(
    tx: &mut Tx<'_>,
    context: &rules::Context<'_>,
    stored: &mut Stored,
    payload: Value,
) -> Result<Value> {
    let input: Resolution = model::decode(payload)?;
    let unavailable = || Problem::conflict("La reazione al danno non è più disponibile.");
    if !context.running || context.frontier <= 0 {
        return Err(unavailable());
    }
    let index = stored
        .enc
        .participants
        .iter()
        .position(|member| model::uid(member, "id") == Some(input.participant_id))
        .ok_or_else(unavailable)?;
    let member = &stored.enc.participants[index];
    let rule = creature_actions::damage_reaction(member)?.ok_or_else(unavailable)?;
    let observed = Opportunity::read(member, &rule, context.encounter, context.frontier)?
        .filter(|observed| observed.id == input.opportunity_id)
        .ok_or_else(unavailable)?;
    if !creature_actions::can_act(member)? {
        return Err(unavailable());
    }
    if !input.area_confirmed
        || !input.physical_save.targets.iter().all(|target| {
            observed
                .eligible_targets
                .contains(&target.target_participant_id)
        })
    {
        return Err(Problem::bad(
            "Conferma gli occupanti dell’area al momento del danno.",
        ));
    }
    let payment = rules::payment(
        tx,
        context,
        &mut stored.enc.participants[index],
        "reaction",
        None,
        true,
        rules::PaymentPurpose::Ability,
    )
    .await?;
    let action = rule
        .ability(&stored.enc.participants[index]["statBlock"])
        .clone();
    let mut result = physical::saving_throws(
        tx,
        context,
        stored,
        physical::SaveSource {
            participant: input.participant_id,
            action_id: &rule.id,
            action: &action,
            definition: rule.physical_save,
            origin: Some(super::physical_save_dice::Origin::DamageReaction {
                source: input.participant_id,
                opportunity: observed.id,
            }),
        },
        input.physical_save,
    )
    .await?;
    if let Some(effect) = rule.condition_on_failure {
        let anchor = stored
            .enc
            .turn_members
            .iter()
            .copied()
            .find_map(|id| {
                stored
                    .enc
                    .participant(id)
                    .ok()
                    .filter(|member| super::suppression::present(member))
            })
            .unwrap_or(&stored.enc.participants[index]);
        let duration = Duration::new(
            context.encounter,
            model::required(anchor, "id")?,
            model::uid(anchor, "characterId"),
            Anchor::TurnStart,
            effect.rounds,
        );
        let failures = result["results"]
            .as_array_mut()
            .ok_or_else(Problem::internal)?;
        for failure in failures
            .iter_mut()
            .filter(|attempt| attempt["success"] == false)
        {
            let target = model::required(failure, "targetId")?;
            let recipient = stored
                .enc
                .participants
                .iter_mut()
                .find(|member| model::uid(member, "id") == Some(target))
                .ok_or_else(Problem::missing)?;
            if rules::immune_to_condition(tx, recipient, effect.condition.code()).await? {
                continue;
            }
            let change = rules::edit_effect(tx, context, recipient, Edit::ApplyTimed(
                json!({"name":effect.condition.label(),"description":"","condition":effect.condition,
                    "modifiers":[],"concentration":false}),
                duration.clone(),
            ), None).await?;
            failure["conditionEffectId"] = change["after"]["id"].clone();
        }
    }
    stored.enc.participants[index]
        .as_object_mut()
        .ok_or_else(Problem::internal)?
        .remove(STATE);
    Ok(json!({"opportunityId":observed.id,"payment":payment,"physicalSave":result}))
}
