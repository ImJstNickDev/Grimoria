//! Directional grapples established by a recorded hit from a declared creature action.
use super::{
    creature_action_results as physical,
    model::{decode, required, uid},
    rules::{Context, PaymentPurpose},
    *,
};
use game::effects::combat::Edit;

pub(super) mod classic;

pub(super) const LINKS: &str = "grappleHolders";

#[derive(Clone, Copy, Deserialize, Serialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "camelCase")]
enum Size {
    Tiny,
    Small,
    Medium,
    Large,
    Huge,
    Gargantuan,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Rule {
    action_index: usize,
    modifier: i16,
    escape_dc: u8,
    range_feet: u16,
    maximum_targets: u8,
    maximum_size: Size,
}

impl Rule {
    pub(super) fn attack(self) -> physical::Attack {
        physical::Attack::melee_weapon(self.action_index, self.modifier)
    }

    pub(super) fn valid(self, block: &Value) -> bool {
        self.attack().valid(block)
            && (1..=40).contains(&self.escape_dc)
            && (1..=52800).contains(&self.range_feet)
            && (1..=20).contains(&self.maximum_targets)
    }

    pub(super) fn view(self, block: &Value) -> Value {
        json!({"rule":self.attack().view(block),"rangeFeet":self.range_feet,"maximumSize":self.maximum_size})
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Placement {
    distance_feet: u16,
    target_size: Option<Size>,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct Link {
    encounter_id: Uuid,
    effect_id: Uuid,
    holder_id: Uuid,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    attack_result_id: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    escape_dc: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    classic_source: Option<classic::ClassicLink>,
}

impl Link {
    fn matches(&self, effects: &game::effects::combat::Effects) -> bool {
        if let Some(source) = &self.classic_source {
            source.matches(effects, self.effect_id)
        } else {
            effects.condition_code(self.effect_id).as_deref() == Some("grappled")
        }
    }
}

fn links(member: &Value) -> Result<Vec<Link>> {
    member
        .get(LINKS)
        .map_or_else(|| Ok(Vec::new()), |value| decode(value.clone()))
}

fn store(target: &mut Value, links: Vec<Link>) -> Result<()> {
    if links.is_empty() {
        target
            .as_object_mut()
            .ok_or_else(Problem::internal)?
            .remove(LINKS);
    } else {
        target[LINKS] = json!(links);
    }
    Ok(())
}

pub(super) async fn held_by(
    tx: &mut Tx<'_>,
    context: &Context<'_>,
    target: &Value,
    holder: &Value,
) -> Result<bool> {
    let holder_id = required(holder, "id")?;
    if !suppression::present(target)
        || target["dead"] == true
        || !can_hold(tx, context, holder).await?
    {
        return Ok(false);
    }
    let active = rules::creature_effects(tx, context, target).await?;
    Ok(links(target)?.iter().any(|link| {
        link.encounter_id == context.encounter
            && link.holder_id == holder_id
            && link.matches(&active)
    }))
}

async fn can_hold(tx: &mut Tx<'_>, context: &Context<'_>, member: &Value) -> Result<bool> {
    Ok(suppression::present(member)
        && !member["rowId"].is_null()
        && member["dead"] != true
        && member["hp"] != 0
        && !rules::creature_effects(tx, context, member)
            .await?
            .breaks_concentration())
}

pub(super) async fn attack(
    tx: &mut Tx<'_>,
    context: &Context<'_>,
    stored: &mut Stored,
    holder_id: Uuid,
    action_id: &str,
    rule: Rule,
    mut roll: physical::PhysicalAttack,
    placement: Placement,
) -> Result<Value> {
    if placement.distance_feet > rule.range_feet {
        return Err(Problem::conflict(
            "Il bersaglio è oltre la portata della presa.",
        ));
    }
    let target_id = roll.target_participant_id;
    let target = stored.enc.participant(target_id)?;
    let size = target["statBlock"]["size"]
        .as_str()
        .and_then(|_| serde_json::from_value::<Size>(target["statBlock"]["size"].clone()).ok())
        .or(placement.target_size);
    if roll.mode_evidence.is_some() {
        roll.within_five_feet = Some(placement.distance_feet <= 5);
    }
    let mut result = physical::attack(
        tx,
        context,
        stored,
        holder_id,
        action_id,
        rule.attack(),
        roll,
    )
    .await?;
    result["distanceFeet"] = json!(placement.distance_feet);
    let Some(attack_result_id) = uid(&result, "resultId") else {
        return Ok(result);
    };
    let size = size.ok_or_else(|| Problem::bad("Attesta la dimensione del bersaglio colpito."))?;
    result["targetSize"] = json!(size);
    let target = stored.enc.participant(target_id)?;
    let holder = stored.enc.participant(holder_id)?;
    let outcome = if size > rule.maximum_size {
        "size"
    } else if rules::immune_to_condition(tx, target, "grappled").await? {
        "immune"
    } else if held_by(tx, context, target, holder).await? {
        "alreadyHeld"
    } else {
        let mut count = 0;
        for candidate in &stored.enc.participants {
            if links(candidate)?
                .iter()
                .any(|link| link.holder_id == holder_id)
                && held_by(tx, context, candidate, holder).await?
            {
                count += 1;
            }
        }
        if count >= rule.maximum_targets {
            "capacity"
        } else {
            let target = stored
                .enc
                .participants
                .iter_mut()
                .find(|row| uid(row, "id") == Some(target_id))
                .ok_or_else(Problem::missing)?;
            let origin = Edit::Apply(
                json!({"name":"Afferrato","condition":"grappled","concentration":false,
                "description":"","modifiers":[]}),
            );
            let effect = rules::edit_effect(tx, context, target, origin, None).await?;
            let effect_id = uid(&effect["after"], "id").ok_or_else(Problem::internal)?;
            let mut list = links(target)?;
            list.push(Link {
                encounter_id: context.encounter,
                effect_id,
                holder_id,
                attack_result_id: Some(attack_result_id),
                escape_dc: Some(rule.escape_dc),
                classic_source: None,
            });
            store(target, list)?;
            result["grappleEffectId"] = json!(effect_id);
            "grappled"
        }
    };
    result["grappleOutcome"] = json!(outcome);
    Ok(result)
}

pub(super) async fn view(
    tx: &mut Tx<'_>,
    context: &Context<'_>,
    encounter: &Encounter,
    member: &Value,
) -> Result<Vec<Value>> {
    let links = links(member)?;
    if links.is_empty() {
        return Ok(Vec::new());
    }
    let active = rules::creature_effects(tx, context, member).await?;
    let mut rows = Vec::new();
    for link in links {
        let Ok(holder) = encounter.participant(link.holder_id) else {
            continue;
        };
        if link.encounter_id == context.encounter
            && can_hold(tx, context, holder).await?
            && link.matches(&active)
        {
            let can_escape = encounter.active_visit()
                && encounter.legendary_window.is_none()
                && uid(member, "id").is_some_and(|id| encounter.is_acting(id));
            let mut row = json!({"id":link.effect_id,"holderId":link.holder_id,"holderName":holder["name"],
                "canEscape":can_escape});
            match (&link.classic_source, link.escape_dc) {
                (Some(origin), None) => {
                    row["contest"] = json!(true);
                    row["escapeSource"] = json!(origin.escape);
                }
                (None, Some(dc)) => row["escapeDc"] = json!(dc),
                _ => return Err(Problem::internal()),
            }
            rows.push(row);
        }
    }
    Ok(rows)
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
enum EscapeCheck {
    Athletics,
    Acrobatics,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Escape {
    participant_id: Uuid,
    effect_id: Uuid,
    check: EscapeCheck,
    total: i32,
}

pub(super) async fn escape(
    tx: &mut Tx<'_>,
    scope: &Scope<'_>,
    stored: &mut Stored,
    value: Value,
) -> Result<Value> {
    let input: Escape = decode(value)?;
    let context = stored.context(scope);
    if !scope.actor.is_dm {
        return Err(Problem::forbidden());
    }
    if !stored.enc.active_visit()
        || !stored.is_acting(input.participant_id)
        || stored.enc.legendary_window.is_some()
    {
        return Err(Problem::conflict(
            "Il bersaglio può tentare di liberarsi nel proprio turno.",
        ));
    }
    let target = stored.enc.participant(input.participant_id)?;
    let link = links(target)?
        .into_iter()
        .find(|link| link.effect_id == input.effect_id && link.encounter_id == context.encounter)
        .ok_or_else(Problem::missing)?;
    let dc = link
        .escape_dc
        .filter(|_| link.classic_source.is_none())
        .ok_or_else(Problem::missing)?;
    let holder = stored.enc.participant(link.holder_id)?;
    if !can_hold(tx, &context, holder).await?
        || rules::creature_effects(tx, &context, target)
            .await?
            .condition_code(link.effect_id)
            .as_deref()
            != Some("grappled")
    {
        return Err(Problem::missing());
    }
    let target = stored
        .enc
        .participants
        .iter_mut()
        .find(|row| uid(row, "id") == Some(input.participant_id))
        .ok_or_else(Problem::missing)?;
    rules::payment(
        tx,
        &context,
        target,
        "action",
        None,
        true,
        PaymentPurpose::Ability,
    )
    .await?;
    creature_actions::close_recharge(target, context.frontier)?;
    let success = input.total >= i32::from(dc);
    if success {
        end(tx, &context, target, link.effect_id).await?;
    }
    Ok(
        json!({"effectId":link.effect_id,"holderId":link.holder_id,"check":input.check,
        "total":input.total,"dc":dc,"success":success,"_dmDetails":true}),
    )
}

async fn end(
    tx: &mut Tx<'_>,
    context: &Context<'_>,
    target: &mut Value,
    effect_id: Uuid,
) -> Result<bool> {
    let mut list = links(target)?;
    let ended = if let Some(link) = list.iter().find(|link| link.effect_id == effect_id) {
        rules::end_effect_when(tx, context, target, effect_id, |effects| {
            link.matches(effects)
        })
        .await?
    } else {
        false
    };
    list.retain(|link| link.effect_id != effect_id);
    store(target, list)?;
    Ok(ended)
}

pub(super) async fn remove_target(
    tx: &mut Tx<'_>,
    context: &Context<'_>,
    target: &mut Value,
) -> Result<()> {
    classic::retire_member(tx, context, target).await?;
    for link in links(target)? {
        end(tx, context, target, link.effect_id).await?;
    }
    Ok(())
}

pub(super) async fn reconcile(
    tx: &mut Tx<'_>,
    scope: &Scope<'_>,
    stored: &mut Stored,
) -> Result<()> {
    let context = stored.context(scope);
    for index in 0..stored.enc.participants.len() {
        let target = &stored.enc.participants[index];
        let mut expired = Vec::new();
        for link in links(target)? {
            let holder_valid = match stored.enc.participant(link.holder_id) {
                Ok(holder) => can_hold(tx, &context, holder).await?,
                Err(_) => false,
            };
            if stored.enc.phase == Phase::Concluded
                || !holder_valid
                || target["dead"] == true
                || link.encounter_id != context.encounter
                || !suppression::present(target)
                || !link.matches(&rules::creature_effects(tx, &context, target).await?)
            {
                expired.push(link.effect_id);
            }
        }
        for effect in expired {
            end(tx, &context, &mut stored.enc.participants[index], effect).await?;
        }
    }
    classic::reconcile(tx, &context, stored).await?;
    Ok(())
}
