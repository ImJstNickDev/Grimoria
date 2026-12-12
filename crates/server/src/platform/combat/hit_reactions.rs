//! Immediate creature reactions to one confirmed attack roll.
use super::{
    Stored, Tx, creature_action_results as physical, creature_actions,
    model::{Encounter, decode, uid},
    rules,
};
use crate::platform::{
    Problem, Result,
    game::{self, effects::attacks::Circumstances},
};
use grimoria_compendium::rules::AttackMode;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::types::Json;
use std::collections::BTreeSet;
use uuid::Uuid;

#[derive(Clone, Copy, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
enum Trigger {
    AttackHit,
    MeleeHit,
}

#[derive(Clone, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Recipe {
    pub id: String,
    pub index: usize,
    trigger: Trigger,
    #[serde(default)]
    pub within_five_feet: bool,
    #[serde(default)]
    advantage: bool,
    attacks: Vec<Choice>,
}

#[derive(Clone, Copy, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Choice {
    definition: physical::Attack,
    reach_feet: u16,
}

impl Recipe {
    pub(super) fn valid(&self, block: &Value) -> bool {
        let mut positions = BTreeSet::new();
        self.index <= 255
            && self.name(block).is_some()
            && (1..=4).contains(&self.attacks.len())
            && self.attacks.iter().all(|choice| {
                positions.insert(choice.definition.action_index)
                    && choice.definition.mode == AttackMode::Melee
                    && choice.definition.valid(block)
                    && (5..=120).contains(&choice.reach_feet)
            })
    }

    fn name<'a>(&self, block: &'a Value) -> Option<&'a str> {
        block["reactions"][self.index]["name"]
            .as_str()
            .filter(|name| !name.trim().is_empty())
    }

    fn accepts(&self, mode: Option<AttackMode>, within: Option<bool>) -> bool {
        (self.trigger == Trigger::AttackHit || mode == Some(AttackMode::Melee))
            && (within != Some(false)
                || (!self.within_five_feet
                    && self.attacks.iter().any(|choice| choice.reach_feet > 5)))
    }

    fn view(&self, block: &Value) -> Value {
        let attacks: Vec<_> = self
            .attacks
            .iter()
            .enumerate()
            .map(|(index, choice)| {
                let mut action = choice.definition.view(block);
                action["index"] = json!(index);
                action["reachFeet"] = json!(choice.reach_feet);
                action
            })
            .collect();
        json!({"name":self.name(block), "advantage":self.advantage, "attacks":attacks})
    }
}

pub(super) enum Origin {
    Narrative {
        roll: Uuid,
        character: Uuid,
        revision: i32,
    },
    Creature(Uuid),
}

pub(super) struct Hit {
    pub attacker: Uuid,
    pub subject: Uuid,
    pub mode: Option<AttackMode>,
    pub within_five_feet: Option<bool>,
}

pub(super) async fn open(
    tx: &mut Tx<'_>,
    encounter: &Encounter,
    origin: Origin,
    hit: Hit,
) -> Result<bool> {
    if hit.attacker == hit.subject || !encounter.active_visit() || encounter.frontier <= 0 {
        return Ok(false);
    }
    let (Ok(attacker), Ok(subject)) = (
        encounter.participant(hit.attacker),
        encounter.participant(hit.subject),
    ) else {
        return Ok(false);
    };
    if !super::suppression::present(attacker) || !creature_actions::can_act(subject)? {
        return Ok(false);
    }
    let (origin_kind, origin_id, character, revision) = match origin {
        Origin::Narrative {
            roll,
            character,
            revision,
        } => ("narrative", roll, Some(character), Some(revision)),
        Origin::Creature(result) => ("creature", result, None, None),
    };
    let recipes = creature_actions::hit_reactions(subject)?;
    let mut changed = false;
    for recipe in recipes
        .iter()
        .filter(|recipe| recipe.accepts(hit.mode, hit.within_five_feet))
    {
        let written = sqlx::query("INSERT INTO grimoria.combat_creature_hit_reactions
            (id,encounter_id,source_participant_id,attacker_participant_id,visit,ability_id,profile,within_five_feet,
             origin_kind,origin_id,origin_character_id,origin_revision)
            VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12)
            ON CONFLICT (encounter_id,source_participant_id,ability_id,origin_kind,origin_id)
            DO UPDATE SET origin_revision=EXCLUDED.origin_revision
            WHERE combat_creature_hit_reactions.command_id IS NULL
              AND combat_creature_hit_reactions.visit=EXCLUDED.visit")
            .bind(Uuid::new_v4()).bind(encounter.id).bind(hit.subject).bind(hit.attacker).bind(encounter.frontier).bind(&recipe.id)
            .bind(Json(recipe)).bind(hit.within_five_feet).bind(origin_kind).bind(origin_id).bind(character).bind(revision)
            .execute(&mut **tx).await?;
        changed |= written.rows_affected() != 0;
    }
    Ok(changed)
}

#[derive(sqlx::FromRow)]
pub(in crate::platform) struct NarrativeAttack {
    state: Json<Encounter>,
    target_id: String,
    attack_context: Value,
}

impl NarrativeAttack {
    pub(in crate::platform) fn visit(&self) -> i32 {
        let encounter = &self.state.0;
        if encounter.active_visit() {
            encounter.frontier
        } else {
            0
        }
    }

    fn mode(&self) -> Option<AttackMode> {
        serde_json::from_value(self.attack_context["attackMode"].clone()).ok()
    }

    fn target(&self) -> Result<Option<&Value>> {
        let id = Uuid::parse_str(&self.target_id).map_err(|_| Problem::internal())?;
        Ok(self.state.0.participant(id).ok())
    }

    pub(in crate::platform) fn require_creature_target(&self) -> Result<()> {
        if self
            .target()?
            .is_some_and(game::transformation::object::is_effective)
        {
            return Err(Problem::conflict(
                "L’attacco richiede un bersaglio creatura.",
            ));
        }
        Ok(())
    }

    pub(in crate::platform) fn passive_witness(&self) -> Result<Option<Value>> {
        if self.visit() == 0 || self.mode() != Some(AttackMode::Melee) {
            return Ok(None);
        }
        let Some(target) = self.target()? else {
            return Ok(None);
        };
        Ok(super::retaliations::witness(self.visit(), target)?.map(|witness| json!(witness)))
    }

    pub(in crate::platform) async fn open(
        &self,
        tx: &mut Tx<'_>,
        roll: Uuid,
        character: Uuid,
        revision: i32,
        observed_visit: i32,
    ) -> Result<bool> {
        if observed_visit <= 0 || observed_visit != self.visit() {
            return Ok(false);
        }
        let Some(subject) = self.target()?.and_then(|target| uid(target, "id")) else {
            return Ok(false);
        };
        let encounter = &self.state.0;
        let Some(attacker) = encounter
            .participants
            .iter()
            .find(|member| uid(member, "characterId") == Some(character))
            .and_then(|member| uid(member, "id"))
        else {
            return Ok(false);
        };
        open(
            tx,
            encounter,
            Origin::Narrative {
                roll,
                character,
                revision,
            },
            Hit {
                attacker,
                subject,
                mode: self.mode(),
                within_five_feet: self.attack_context["withinFiveFeet"].as_bool(),
            },
        )
        .await
    }
}

pub(in crate::platform) async fn lock_narrative_attack(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    roll: Uuid,
    character: Uuid,
) -> Result<Option<NarrativeAttack>> {
    // Acquire the write lock before the narrative target. A pending roll may consume Help.
    Ok(sqlx::query_as(
        "SELECT e.state, r.attack_context#>>'{target,participantId}' AS target_id,r.attack_context
         FROM grimoria.narrative_rolls r JOIN grimoria.narrative_roll_targets t ON t.roll_id=r.id
         JOIN grimoria.combat_encounters e ON e.id::text=r.attack_context#>>'{target,encounterId}'
           AND e.campaign_id=r.campaign_id AND e.session_id=r.session_id
         WHERE r.campaign_id=$1 AND r.id=$2 AND t.character_id=$3 AND e.ended_at IS NULL
           AND r.kind='attack' AND r.attack_context#>>'{target,kind}'='creature'
         FOR UPDATE OF e",
    )
    .bind(campaign)
    .bind(roll)
    .bind(character)
    .fetch_optional(&mut **tx)
    .await?)
}

pub(in crate::platform) async fn notify_invalidated(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    roll: Uuid,
    character: Uuid,
    revision: i32,
) -> Result<()> {
    let offered: bool = sqlx::query_scalar(
        "SELECT EXISTS (
        SELECT FROM grimoria.combat_creature_hit_reactions
        WHERE origin_kind='narrative' AND origin_id=$1 AND origin_character_id=$2
          AND origin_revision=$3 AND command_id IS NULL)",
    )
    .bind(roll)
    .bind(character)
    .bind(revision)
    .fetch_one(&mut **tx)
    .await?;
    if offered {
        crate::platform::events::changed_for_dms(tx, campaign, "combat.changed").await?;
    }
    Ok(())
}

#[derive(sqlx::FromRow)]
struct Pending {
    id: Uuid,
    source_participant_id: Uuid,
    attacker_participant_id: Uuid,
    profile: Json<Recipe>,
    within_five_feet: Option<bool>,
    origin_kind: String,
    origin_id: Uuid,
    origin_revision: Option<i32>,
    origin_character_id: Option<Uuid>,
}

impl Pending {
    fn current(&self, encounter: &Encounter) -> Result<bool> {
        let (Ok(source), Ok(target)) = (
            encounter.participant(self.source_participant_id),
            encounter.participant(self.attacker_participant_id),
        ) else {
            return Ok(false);
        };
        Ok(super::suppression::present(target)
            && target["dead"] != true
            && !game::transformation::object::is_effective(target)
            && creature_actions::can_act(source)?
            && creature_actions::hit_reactions(source)?.contains(&self.profile.0))
    }

    async fn origin_is_current(
        &self,
        tx: &mut Tx<'_>,
        encounter: &Encounter,
        attacker: &Value,
    ) -> Result<bool> {
        match self.origin_kind.as_str() {
            "narrative" => {
                let Some(character)=self.origin_character_id.filter(|id| uid(attacker, "characterId")==Some(*id)) else { return Ok(false); };
                Ok(sqlx::query_scalar::<_, bool>("SELECT true FROM grimoria.narrative_roll_targets
                    WHERE roll_id=$1 AND character_id=$2 AND revision=$3 AND status='answered'
                      AND attack_outcome IN ('hit','critical') FOR SHARE")
                    .bind(self.origin_id).bind(character).bind(self.origin_revision).fetch_optional(&mut **tx).await?.unwrap_or(false))
            }
            "creature" => Ok(sqlx::query_scalar::<_,bool>("SELECT EXISTS(SELECT FROM grimoria.combat_creature_action_results
                WHERE id=$1 AND encounter_id=$2 AND source_participant_id=$3 AND target_participant_id=$4 AND attack_mode IS NOT NULL)")
                .bind(self.origin_id).bind(encounter.id).bind(self.attacker_participant_id).bind(self.source_participant_id)
                .fetch_one(&mut **tx).await?),
            _=>Err(Problem::internal()),
        }
    }
}

pub(super) async fn pending(
    tx: &mut Tx<'_>,
    stored: &Stored,
    context: &rules::Context<'_>,
    participants: &[Value],
) -> Result<Vec<Value>> {
    let encounter = &stored.enc;
    if !encounter.active_visit() || encounter.frontier <= 0 {
        return Ok(Vec::new());
    }
    let rows: Vec<Pending>=sqlx::query_as("SELECT o.id,o.source_participant_id,o.attacker_participant_id,o.profile,
        o.within_five_feet,o.origin_kind,o.origin_id,o.origin_revision,o.origin_character_id FROM grimoria.combat_creature_hit_reactions o
        WHERE o.encounter_id=$1 AND o.visit=$2 AND o.command_id IS NULL AND (o.origin_kind='creature' OR EXISTS (
            SELECT FROM grimoria.narrative_roll_targets t WHERE t.roll_id=o.origin_id AND t.character_id=o.origin_character_id AND t.revision=o.origin_revision
            AND t.status='answered' AND t.attack_outcome IN ('hit','critical'))) ORDER BY o.id")
        .bind(encounter.id).bind(encounter.frontier).fetch_all(&mut **tx).await?;
    let mut list = Vec::new();
    for offer in rows {
        if !offer.current(encounter)? {
            continue;
        }
        let source = encounter.participant(offer.source_participant_id)?;
        let actor_can_react = participants
            .iter()
            .find(|p| uid(p, "id") == Some(offer.source_participant_id))
            .and_then(|p| p["economy"]["pools"].as_array())
            .is_some_and(|pools| {
                pools
                    .iter()
                    .any(|pool| pool["id"] == "reaction" && pool["available"] == true)
            });
        let mut value = offer.profile.0.view(&source["statBlock"]);
        value["id"] = json!(offer.id);
        value["sourceId"] = json!(offer.source_participant_id);
        value["targetId"] = json!(offer.attacker_participant_id);
        value["withinFiveFeet"] = json!(offer.within_five_feet);
        value["canUse"] = json!(actor_can_react);
        value["visit"] = json!(encounter.frontier);
        value["triggerReachFeet"] = json!(offer.profile.0.within_five_feet.then_some(5));
        let target = encounter.participant(offer.attacker_participant_id)?;
        let attacks = value["attacks"]
            .as_array_mut()
            .ok_or_else(Problem::internal)?;
        let attacker_effects = rules::attack_effects(tx, context, source).await?;
        let attacker_rules = attacker_effects.attack_conditions();
        let (base_advantage, base_disadvantage) = attacker_effects.condition_modes("roll.attack");
        let target_rules = rules::attack_effects(tx, context, target)
            .await?
            .attack_conditions();
        for (choice, attack) in offer.profile.0.attacks.iter().zip(attacks) {
            let reach = if offer.profile.0.within_five_feet {
                5
            } else {
                choice.reach_feet
            };
            let observed = offer
                .within_five_feet
                .filter(|within| *within || reach == 5);
            let close = offer.within_five_feet.or((reach == 5).then_some(true));
            attack["requiresReachConfirmation"] = json!(observed.is_none());
            attack["withinReach"] = json!(observed != Some(false));
            attack["criticalOnHit"] = json!(target_rules.critical_on_hit(close));
            let (advantage, disadvantage) =
                attacker_rules.modes(&target_rules, &circumstances(close));
            attack["rollMode"] = json!(roll_mode(
                offer.profile.0.advantage || base_advantage || advantage,
                base_disadvantage || disadvantage
            ));
        }
        list.push(value);
    }
    Ok(list)
}

fn circumstances(within_five_feet: Option<bool>) -> Circumstances {
    Circumstances {
        within_five_feet,
        ..Default::default()
    }
}

fn roll_mode(advantage: bool, disadvantage: bool) -> &'static str {
    match (advantage, disadvantage) {
        (true, false) => "advantage",
        (false, true) => "disadvantage",
        _ => "normal",
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Resolution {
    participant_id: Uuid,
    reaction_id: Uuid,
    choice: usize,
    dice: Vec<u8>,
    hit: bool,
    #[serde(default)]
    critical: bool,
    #[serde(default)]
    damage: Vec<u32>,
    target_within_reach: Option<bool>,
}

pub(super) async fn resolve(
    tx: &mut Tx<'_>,
    context: &rules::Context<'_>,
    stored: &mut Stored,
    value: Value,
) -> Result<Value> {
    let input: Resolution = decode(value)?;
    let unavailable = || Problem::conflict("La reazione al colpo non è più disponibile.");
    if !context.running || context.frontier <= 0 {
        return Err(unavailable());
    }
    let row:Pending=sqlx::query_as("SELECT id,source_participant_id,attacker_participant_id,profile,within_five_feet,
        origin_kind,origin_id,origin_revision,origin_character_id FROM grimoria.combat_creature_hit_reactions
        WHERE id=$1 AND encounter_id=$2 AND source_participant_id=$3 AND visit=$4 AND command_id IS NULL FOR UPDATE")
        .bind(input.reaction_id).bind(context.encounter).bind(input.participant_id).bind(context.frontier)
        .fetch_optional(&mut **tx).await?.ok_or_else(unavailable)?;
    let source = stored.enc.participant(row.source_participant_id)?;
    let target = stored.enc.participant(row.attacker_participant_id)?;
    if !row.current(&stored.enc)? || !row.origin_is_current(tx, &stored.enc, target).await? {
        return Err(unavailable());
    }
    let rule = row.profile.0;
    let selected = rule
        .attacks
        .get(input.choice)
        .ok_or_else(|| Problem::bad("Scegli un attacco della reazione."))?;
    let reach = if rule.within_five_feet {
        5
    } else {
        selected.reach_feet
    };
    let observed_reach = row.within_five_feet.filter(|within| *within || reach == 5);
    if observed_reach == Some(false)
        || input.target_within_reach == Some(false)
        || observed_reach.or(input.target_within_reach) != Some(true)
    {
        return Err(Problem::conflict(
            "Chi ha colpito deve trovarsi nella portata dell’attacco scelto.",
        ));
    }
    let circumstances = circumstances(row.within_five_feet.or((reach == 5).then_some(true)));
    let target_rules = rules::attack_effects(tx, context, target)
        .await?
        .attack_conditions();
    let attacker_effects = rules::attack_effects(tx, context, source).await?;
    let (base_advantage, base_disadvantage) = attacker_effects.condition_modes("roll.attack");
    let (advantage, disadvantage) = attacker_effects
        .attack_conditions()
        .modes(&target_rules, &circumstances);
    let advantage = rule.advantage || base_advantage || advantage;
    let disadvantage = base_disadvantage || disadvantage;
    let natural = match (advantage, disadvantage, input.dice.as_slice()) {
        (true, false, [a, b]) => *a.max(b),
        (false, true, [a, b]) => *a.min(b),
        (adv, dis, [a]) if adv == dis => *a,
        _ => {
            return Err(Problem::bad(
                "Registra i risultati dei d20 richiesti dalla reazione.",
            ));
        }
    };
    if input.dice.iter().any(|face| !(1..=20).contains(face)) {
        return Err(Problem::bad("Controlla le facce dei d20 fisici."));
    }
    let choice = selected.definition;
    let index = stored
        .enc
        .participants
        .iter()
        .position(|row| uid(row, "id") == Some(input.participant_id))
        .ok_or_else(Problem::missing)?;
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
    let attack = physical::attack(
        tx,
        context,
        stored,
        input.participant_id,
        &rule.id,
        choice,
        physical::PhysicalAttack {
            target_participant_id: row.attacker_participant_id,
            natural,
            hit: input.hit,
            critical: input.critical
                || (input.hit && target_rules.critical_on_hit(circumstances.within_five_feet)),
            within_five_feet: circumstances.within_five_feet,
            damage: input.damage,
            mode_evidence: None,
            mode_validated_by_reaction: true,
            help_advantage: false,
        },
    )
    .await?;
    sqlx::query("UPDATE grimoria.combat_creature_hit_reactions SET command_id=$2,damage_result_id=$3,attack_name=$4 WHERE id=$1")
        .bind(row.id).bind(context.command_id.ok_or_else(Problem::internal)?).bind(uid(&attack,"resultId")).bind(attack["action"].as_str())
        .execute(&mut **tx).await?;
    Ok(
        json!({"reactionId":row.id,"targetId":row.attacker_participant_id,"dice":input.dice,"payment":payment,"attack":attack}),
    )
}
