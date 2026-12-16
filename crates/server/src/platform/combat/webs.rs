//! Destructible restraints attached to their affected Combat participant.
use super::{Scope, Stored, Tx, model::*, rules};
use crate::platform::{Problem, Result};
use grimoria_compendium::hit_points::DamageType;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use uuid::Uuid;

pub(super) const WEBS: &str = "creatureWebs";

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Recipe {
    modifier: i16,
    armor_class: u8,
    hit_points: u32,
    escape_dc: u8,
    #[serde(default)]
    immunities: BTreeSet<DamageType>,
    #[serde(default)]
    vulnerabilities: BTreeSet<DamageType>,
}

impl Recipe {
    pub(super) fn valid(&self) -> bool {
        (-40..=40).contains(&self.modifier)
            && (1..=40).contains(&self.armor_class)
            && (1..=1_000_000).contains(&self.hit_points)
            && (1..=40).contains(&self.escape_dc)
            && self.immunities.is_disjoint(&self.vulnerabilities)
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct WebAttack {
    target_participant_id: Uuid,
    natural: u8,
    hit: bool,
    mode_evidence: Option<super::typed_hit_feats::attack_mode::Evidence>,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct Web {
    id: Uuid,
    effect_id: Uuid,
    hit_points: u32,
    rule: Recipe,
}

fn read(member: &Value) -> Result<Vec<Web>> {
    member.get(WEBS).map_or_else(
        || Ok(Vec::new()),
        |value| serde_json::from_value(value.clone()).map_err(|_| Problem::internal()),
    )
}

fn store(member: &mut Value, remaining: Vec<Web>) {
    if remaining.is_empty() {
        member.as_object_mut().expect("participant").remove(WEBS);
    } else {
        member[WEBS] = json!(remaining);
    }
}

pub(super) fn view(member: &Value, dm: bool, effects: Option<&Value>) -> Vec<Value> {
    read(member)
        .unwrap_or_default()
        .into_iter()
        .filter(|web| {
            effects.is_none_or(|effects| {
                effects.as_array().is_some_and(|rows| {
                    rows.iter()
                        .any(|effect| uid(effect, "id") == Some(web.effect_id))
                })
            })
        })
        .map(|web| {
            let mut item = json!({"id":web.id,"escapeDc":web.rule.escape_dc});
            if dm {
                item["hitPoints"] = json!(web.hit_points);
                item["maximum"] = json!(web.rule.hit_points);
                item["armorClass"] = json!(web.rule.armor_class);
                item["immunities"] = json!(web.rule.immunities);
                item["vulnerabilities"] = json!(web.rule.vulnerabilities);
            }
            item
        })
        .collect()
}

pub(super) fn clear_effect(member: &mut Value, effect_id: Uuid) -> Result<()> {
    if member.get(WEBS).is_some() {
        let mut list = read(member)?;
        list.retain(|row| row.effect_id != effect_id);
        store(member, list);
    }
    Ok(())
}

pub(super) async fn attack(
    tx: &mut Tx<'_>,
    context: &rules::Context<'_>,
    stored: &mut Stored,
    source: Uuid,
    recipe: Recipe,
    roll: WebAttack,
) -> Result<Value> {
    if !(1..=20).contains(&roll.natural)
        || (roll.natural == 1 && roll.hit)
        || (roll.natural == 20 && !roll.hit)
    {
        return Err(Problem::bad(
            "Controlla la faccia fisica del d20 e l’esito dell’attacco.",
        ));
    }
    if source == roll.target_participant_id {
        return Err(Problem::bad(
            "Seleziona un altro partecipante come bersaglio.",
        ));
    }
    let mode_evidence = super::typed_hit_feats::attack_mode::validate(
        tx,
        context,
        stored,
        source,
        roll.target_participant_id,
        roll.natural,
        None,
        false,
        roll.mode_evidence.as_ref(),
    )
    .await?;
    let member = stored
        .enc
        .participants
        .iter_mut()
        .find(|p| uid(p, "id") == Some(roll.target_participant_id))
        .ok_or_else(Problem::missing)?;
    if !super::suppression::present(member) || member["dead"] == true {
        return Err(Problem::conflict(
            "Il bersaglio non è presente nell’incontro.",
        ));
    }
    let total = i32::from(roll.natural) + i32::from(recipe.modifier);
    let mut common =
        json!({"targetId":roll.target_participant_id,"natural":roll.natural,"total":total});
    if let Some(evidence) = mode_evidence {
        common["physicalMode"] = evidence;
    }
    let status = |outcome: &str| {
        let mut detail = common.clone();
        detail["outcome"] = json!(outcome);
        detail
    };
    if !roll.hit {
        return Ok(status("miss"));
    }
    if rules::immune_to_condition(tx, member, "restrained").await? {
        return Ok(status("immune"));
    }
    let effect_id = rules::apply_web_restraint(tx, context, member).await?;
    let mut list = read(member)?;
    let id = Uuid::new_v4();
    list.push(Web {
        id,
        effect_id,
        hit_points: recipe.hit_points,
        rule: recipe,
    });
    store(member, list);
    let mut detail = status("hit");
    detail["webId"] = json!(id);
    Ok(detail)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Escape {
    participant_id: Uuid,
    web_id: Uuid,
    total: i32,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Damage {
    participant_id: Uuid,
    web_id: Uuid,
    natural: u8,
    total: i32,
    #[serde(default)]
    parts: Vec<Part>,
}

#[derive(Deserialize, Serialize)]
struct Part {
    #[serde(rename = "type")]
    kind: DamageType,
    amount: u32,
}

pub(super) async fn command(
    tx: &mut Tx<'_>,
    scope: &Scope<'_>,
    stored: &mut Stored,
    kind: &str,
    value: Value,
) -> Result<Value> {
    let context = stored.context(scope);
    if !stored.enc.active_visit() {
        return Err(Problem::conflict(
            "La ragnatela si risolve durante l’incontro.",
        ));
    }
    if kind == "escapeCreatureWeb" {
        let input: Escape = decode(value)?;
        if !stored.is_acting(input.participant_id) || stored.enc.legendary_window.is_some() {
            return Err(Problem::conflict(
                "Il bersaglio può tentare di liberarsi nel proprio turno.",
            ));
        }
        let member = stored
            .enc
            .participants
            .iter_mut()
            .find(|p| uid(p, "id") == Some(input.participant_id))
            .ok_or_else(Problem::missing)?;
        let mut list = read(member)?;
        let index = list
            .iter()
            .position(|row| row.id == input.web_id)
            .ok_or_else(Problem::missing)?;
        if !rules::web_restraint_active(tx, &context, member, list[index].effect_id).await? {
            return Err(Problem::missing());
        }
        rules::payment(
            tx,
            &context,
            member,
            "action",
            None,
            true,
            rules::PaymentPurpose::Ability,
        )
        .await?;
        super::creature_actions::close_recharge(member, context.frontier)?;
        let web = &list[index];
        let success = input.total >= i32::from(web.rule.escape_dc);
        let detail = json!({"action":"escape","webId":input.web_id,"total":input.total,"dc":web.rule.escape_dc,"success":success});
        if success {
            rules::end_web_restraint(tx, &context, member, web.effect_id).await?;
            list.remove(index);
            store(member, list);
        }
        return Ok(detail);
    }
    if !scope.actor.is_dm {
        return Err(Problem::forbidden());
    }
    let input: Damage = decode(value)?;
    if !(1..=20).contains(&input.natural) || input.parts.len() > 32 {
        return Err(Problem::bad("Controlla l’attacco fisico alla ragnatela."));
    }
    let member = stored
        .enc
        .participants
        .iter_mut()
        .find(|p| uid(p, "id") == Some(input.participant_id))
        .ok_or_else(Problem::missing)?;
    let mut list = read(member)?;
    let index = list
        .iter()
        .position(|row| row.id == input.web_id)
        .ok_or_else(Problem::missing)?;
    if !rules::web_restraint_active(tx, &context, member, list[index].effect_id).await? {
        return Err(Problem::missing());
    }
    let web = &mut list[index];
    let hit = input.natural == 20
        || (input.natural != 1 && input.total >= i32::from(web.rule.armor_class));
    if hit == input.parts.is_empty() {
        return Err(Problem::bad(
            "Registra i danni soltanto se l’attacco colpisce.",
        ));
    }
    let before = web.hit_points;
    let mut damage = 0;
    if hit {
        let defenses =
            web.rule
                .immunities
                .iter()
                .map(|kind| json!({"type":kind,"kind":"immunity","applicability":"always"}))
                .chain(web.rule.vulnerabilities.iter().map(
                    |kind| json!({"type":kind,"kind":"vulnerability","applicability":"always"}),
                ))
                .collect::<Vec<_>>();
        let mut object = json!({"hp":before,"maxHp":web.rule.hit_points,"temporaryHp":0,
            "hpRules":{"mode":"automatic","defenses":defenses}});
        let outcome = rules::object_health(
            &mut object,
            json!({"kind":"damage","basis":"original","parts":input.parts}),
        )?;
        damage = outcome["after"]["totalDamage"]
            .as_u64()
            .ok_or_else(Problem::internal)?;
        web.hit_points = object["hp"].as_u64().ok_or_else(Problem::internal)? as u32;
    }
    let remaining = web.hit_points;
    if remaining == 0 {
        rules::end_web_restraint(tx, &context, member, web.effect_id).await?;
        list.remove(index);
    }
    store(member, list);
    Ok(
        json!({"action":"damageWeb","webId":input.web_id,"natural":input.natural,"total":input.total,
        "hit":hit,"damage":damage,"before":before,"after":remaining,"destroyed":remaining==0}),
    )
}
