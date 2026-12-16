//! Recorded physical results that the normal HP command can apply once.
use super::{Stored, Tx, hit_reactions, model::uid, physical_save_dice, retaliations, rules};
use crate::platform::{
    Problem, Result,
    game::{
        GameActor,
        hp::{Operation, PartInput},
    },
};
use grimoria_compendium::{
    builder::Ability,
    hit_points::{AttackSource, DamageBasis, DamageType},
    rules::{
        AttackMode,
        timed_items::{AttackReplacement, SuccessDamage},
    },
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use uuid::Uuid;

#[derive(Clone, Copy, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Attack {
    pub(super) action_index: usize,
    modifier: i16,
    pub(super) mode: AttackMode,
    source: AttackSource,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Save {
    pub ability: Ability,
    dc: u8,
    success: Success,
    #[serde(default)]
    pub(super) can_target_source: bool,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
enum Success {
    Half,
    None,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct PhysicalAttack {
    pub(super) target_participant_id: Uuid,
    pub(super) natural: u8,
    pub(super) hit: bool,
    pub(super) within_five_feet: Option<bool>,
    #[serde(default)]
    pub(super) critical: bool,
    #[serde(default)]
    pub(super) damage: Vec<u32>,
    pub(super) mode_evidence: Option<super::typed_hit_feats::attack_mode::Evidence>,
    #[serde(skip)]
    pub(super) mode_validated_by_reaction: bool,
    #[serde(skip)]
    pub(super) help_advantage: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct PhysicalSave {
    pub(super) targets: Vec<SavingThrow>,
    damage: Vec<u32>,
}

impl PhysicalSave {
    pub(super) fn single(target: SavingThrow, damage: Vec<u32>) -> Self {
        Self {
            targets: vec![target],
            damage,
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct SavingThrow {
    pub(super) target_participant_id: Uuid,
    pub(super) total: Option<i32>,
    pub(super) expected_physical_dice: Option<String>,
    pub(super) expected_mode: Option<physical_save_dice::Mode>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct Dice {
    count: u16,
    sides: u16,
    #[serde(default)]
    bonus: i16,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Formula {
    #[serde(rename = "type")]
    pub(super) kind: DamageType,
    dice: Dice,
}

impl Formula {
    pub(super) fn accepts(&self, amount: u32, critical: bool) -> bool {
        let dice = i32::from(self.dice.count) * if critical { 2 } else { 1 };
        let bonus = i32::from(self.dice.bonus);
        let minimum = (dice + bonus).max(0) as u32;
        let maximum = (dice * i32::from(self.dice.sides) + bonus).max(0) as u32;
        (minimum..=maximum).contains(&amount)
    }

    pub(super) fn parse(action: &Value) -> Option<Vec<Self>> {
        let parts = action["damage"].as_array()?;
        if parts.is_empty() || parts.len() > 16 {
            return None;
        }
        parts
            .iter()
            .map(|part| {
                let target = part["type"]["target"].as_str()?;
                let key = target
                    .strip_prefix("damage-type.")?
                    .split_once('.')?
                    .1
                    .strip_prefix("damagetype-")?;
                let kind = serde_json::from_value(json!(key)).ok()?;
                let dice: Dice = serde_json::from_value(part["dice"].clone()).ok()?;
                if !(1..=100).contains(&dice.count) || !(2..=100).contains(&dice.sides) {
                    return None;
                }
                Some(Self { kind, dice })
            })
            .collect()
    }
}

pub(super) fn has_effective_type(parts: &Value, types: &BTreeSet<DamageType>) -> bool {
    parts.as_array().is_some_and(|parts| {
        parts.iter().any(|part| {
            part["finalAmount"].as_u64().unwrap_or_default() > 0
                && serde_json::from_value::<DamageType>(part["damageType"].clone())
                    .ok()
                    .is_some_and(|kind| types.contains(&kind))
        })
    })
}

fn original_amounts(formula: Vec<Formula>, totals: &[u32], critical: bool) -> Result<Vec<Damage>> {
    if formula.len() != totals.len() {
        return Err(Problem::bad(
            "Registra un totale fisico per ogni parte del danno.",
        ));
    }
    let mut totals_by_type = BTreeMap::<DamageType, u32>::new();
    for (part, amount) in formula.into_iter().zip(totals.iter().copied()) {
        if !part.accepts(amount, critical) {
            return Err(Problem::bad(
                "Il totale fisico è fuori dall’intervallo dei dadi della fonte.",
            ));
        }
        *totals_by_type.entry(part.kind).or_default() += amount;
    }
    Ok(totals_by_type
        .into_iter()
        .map(|(kind, amount)| Damage { kind, amount })
        .collect())
}

#[derive(Clone, Deserialize, Serialize, PartialEq, Eq)]
struct Damage {
    #[serde(rename = "type")]
    kind: DamageType,
    amount: u32,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct PhysicalDamage {
    pub target_participant_id: Uuid,
    damage: Vec<u32>,
}

pub(super) fn fixed_damage_view(action: &Value) -> Option<Value> {
    Formula::parse(action).map(|damage| json!(damage))
}

pub(super) async fn fixed_damage(
    tx: &mut Tx<'_>,
    context: &rules::Context<'_>,
    source: Uuid,
    target: &Value,
    action_id: &str,
    action: &Value,
    roll: PhysicalDamage,
) -> Result<Value> {
    let formula = Formula::parse(action).ok_or_else(Problem::internal)?;
    let damage = original_amounts(formula, &roll.damage, false)?;
    let id = insert(
        tx,
        context.encounter,
        source,
        target,
        action_id,
        false,
        None,
        AttackSource::NotAttack,
        None,
        None,
        &damage,
    )
    .await?;
    Ok(json!({"targetId":roll.target_participant_id,"damage":damage,"resultId":id}))
}

impl Attack {
    pub(super) fn melee_weapon(action_index: usize, modifier: i16) -> Self {
        Self {
            action_index,
            modifier,
            mode: AttackMode::Melee,
            source: AttackSource::MeleeWeapon,
        }
    }

    fn action(self, block: &Value) -> &Value {
        &block["actions"][self.action_index]
    }

    pub(super) fn valid(self, block: &Value) -> bool {
        self.action_index <= 255
            && (-40..=40).contains(&self.modifier)
            && self.action(block)["name"].is_string()
            && Formula::parse(self.action(block)).is_some()
            && matches!(
                (self.mode, self.source),
                (AttackMode::Melee, AttackSource::MeleeWeapon)
                    | (AttackMode::Ranged, AttackSource::RangedWeapon)
                    | (_, AttackSource::SpellAttack | AttackSource::OtherAttack)
            )
    }

    pub(super) fn view(self, block: &Value) -> Value {
        let action = self.action(block);
        json!({"name":action["name"],"modifier":self.modifier,"mode":self.mode,"source":self.source,
            "damage":Formula::parse(action)})
    }
}

impl Save {
    pub(super) fn valid(self, action: &Value) -> bool {
        (1..=40).contains(&self.dc)
            && Formula::parse(action).is_some_and(|parts| {
                matches!(self.success, Success::None)
                    || parts.iter().all(|part| part.kind == parts[0].kind)
            })
    }

    pub(super) fn view(self, action: &Value) -> Value {
        json!({"ability":self.ability,"dc":self.dc,"success":self.success,"canTargetSource":self.can_target_source,
            "damage":Formula::parse(action)})
    }
}

fn target(stored: &Stored, participant: Uuid) -> Result<&Value> {
    let member = stored.enc.participant(participant)?;
    if !super::suppression::present(member) || member["dead"] == true {
        return Err(Problem::conflict(
            "Il bersaglio non è presente nell’incontro.",
        ));
    }
    Ok(member)
}

async fn insert(
    tx: &mut Tx<'_>,
    encounter: Uuid,
    source: Uuid,
    target: &Value,
    action: &str,
    critical: bool,
    mode: Option<AttackMode>,
    attack_source: AttackSource,
    within_five_feet: Option<bool>,
    witness: Option<retaliations::Witness>,
    damage: &[Damage],
) -> Result<Uuid> {
    let id = Uuid::new_v4();
    sqlx::query("INSERT INTO grimoria.combat_creature_action_results
        (id,encounter_id,source_participant_id,target_participant_id,target_character_id,action_id,damage,critical,attack_mode,attack_source,within_five_feet,retaliation_witness)
        VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12)")
        .bind(id).bind(encounter).bind(source)
        .bind(uid(target,"id").ok_or_else(Problem::internal)?)
        .bind(uid(target,"characterId")).bind(action).bind(json!(damage)).bind(critical)
        .bind(mode.map(|mode| match mode { AttackMode::Melee => "melee", AttackMode::Ranged => "ranged" }))
        .bind(sqlx::types::Json(attack_source)).bind(within_five_feet).bind(witness.map(sqlx::types::Json))
        .execute(&mut **tx).await?;
    Ok(id)
}

pub(super) async fn replacement_damage(
    tx: &mut Tx<'_>,
    context: &rules::Context<'_>,
    source: Uuid,
    target: &Value,
    profile: &AttackReplacement,
    totals: &[u32],
    save_succeeded: bool,
) -> Result<(Option<Uuid>, Value)> {
    if save_succeeded && matches!(profile.success_damage, SuccessDamage::None) {
        if !totals.is_empty() {
            return Err(Problem::bad(
                "Questo tiro salvezza riuscito annulla il danno.",
            ));
        }
        return Ok((None, json!([])));
    }
    let formula = profile
        .damage
        .iter()
        .map(|part| Formula {
            kind: part.kind,
            dice: Dice {
                count: part.dice.count,
                sides: part.dice.sides,
                bonus: part.dice.bonus,
            },
        })
        .collect();
    let mut damage = original_amounts(formula, totals, false)?;
    if save_succeeded {
        for part in &mut damage {
            part.amount /= 2;
        }
    }
    let id = insert(
        tx,
        context.encounter,
        source,
        target,
        "itemAttackReplacement",
        false,
        None,
        AttackSource::NotAttack,
        None,
        None,
        &damage,
    )
    .await?;
    Ok((Some(id), json!(damage)))
}

pub(super) async fn attack(
    tx: &mut Tx<'_>,
    context: &rules::Context<'_>,
    stored: &Stored,
    source: Uuid,
    action_id: &str,
    definition: Attack,
    roll: PhysicalAttack,
) -> Result<Value> {
    if !(1..=20).contains(&roll.natural)
        || (roll.natural == 1 && roll.hit)
        || (roll.natural == 20 && !roll.hit)
        || (!roll.hit && (roll.critical || !roll.damage.is_empty()))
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
    let target = target(stored, roll.target_participant_id)?;
    let attacker = stored.enc.participant(source)?;
    let mode_evidence = if roll.mode_validated_by_reaction {
        None
    } else {
        super::typed_hit_feats::attack_mode::validate(
            tx,
            context,
            stored,
            source,
            roll.target_participant_id,
            roll.natural,
            roll.within_five_feet,
            roll.help_advantage,
            roll.mode_evidence.as_ref(),
        )
        .await?
    };
    let rule = definition.action(&attacker["statBlock"]);
    let total = i32::from(roll.natural) + i32::from(definition.modifier);
    let critical = roll.hit && (roll.natural == 20 || roll.critical);
    let (result, damage) = if roll.hit {
        let formula = Formula::parse(rule).ok_or_else(Problem::internal)?;
        let damage = original_amounts(formula, &roll.damage, critical)?;
        let witness = if context.running && definition.mode == AttackMode::Melee {
            retaliations::witness(context.frontier, target)?
        } else {
            None
        };
        let id = insert(
            tx,
            context.encounter,
            source,
            target,
            action_id,
            critical,
            Some(definition.mode),
            definition.source,
            roll.within_five_feet,
            witness,
            &damage,
        )
        .await?;
        hit_reactions::open(
            tx,
            &stored.enc,
            hit_reactions::Origin::Creature(id),
            hit_reactions::Hit {
                attacker: source,
                subject: roll.target_participant_id,
                mode: Some(definition.mode),
                within_five_feet: roll.within_five_feet,
            },
        )
        .await?;
        (Some(id), damage)
    } else {
        (None, Vec::new())
    };
    let mut result = json!({"action":rule["name"],"targetId":roll.target_participant_id,"natural":roll.natural,
        "modifier":definition.modifier,"total":total,"mode":definition.mode,
        "outcome":if critical {"critical"} else if roll.hit {"hit"} else {"miss"},
        "damage":damage,"resultId":result});
    if let Some(evidence) = mode_evidence {
        result["physicalMode"] = evidence;
    }
    Ok(result)
}

pub(super) struct SaveSource<'a> {
    pub participant: Uuid,
    pub action_id: &'a str,
    pub action: &'a Value,
    pub definition: Save,
    pub origin: physical_save_dice::Origin<'a>,
}

pub(super) async fn saving_throws(
    tx: &mut Tx<'_>,
    context: &rules::Context<'_>,
    stored: &mut Stored,
    source: SaveSource<'_>,
    roll: PhysicalSave,
) -> Result<Value> {
    let SaveSource {
        participant,
        action_id,
        action,
        definition,
        origin,
    } = source;

    if roll.targets.is_empty() || roll.targets.len() > stored.enc.participants.len() {
        return Err(Problem::bad("Seleziona i bersagli presenti nell’area."));
    }
    let raw = original_amounts(
        Formula::parse(action).ok_or_else(Problem::internal)?,
        &roll.damage,
        false,
    )?;
    let mut recipients = BTreeSet::new();
    let mut results = Vec::new();
    for entry in roll.targets {
        if !recipients.insert(entry.target_participant_id) {
            return Err(Problem::bad(
                "Ogni bersaglio può effettuare un solo tiro salvezza.",
            ));
        }
        if entry.target_participant_id == participant && !definition.can_target_source {
            return Err(Problem::bad(
                "La capacità non include la creatura che la usa.",
            ));
        }
        target(stored, entry.target_participant_id)?;
        let subject = physical_save_dice::Subject {
            context,
            participant: entry.target_participant_id,
            ability: definition.ability,
            origin,
        };
        let confirmation = physical_save_dice::Attestation {
            total: entry.total,
            expected_token: entry.expected_physical_dice.as_deref(),
            expected_mode: entry.expected_mode,
        };
        let receipt =
            physical_save_dice::confirm(tx, &mut stored.enc.participants, subject, confirmation)
                .await?;
        let target = target(stored, entry.target_participant_id)?;
        let total = receipt.as_ref().map(|rolled| rolled.total);
        let success = total.is_some_and(|total| total >= i32::from(definition.dc));
        let mut damage = raw.clone();
        let id = match (success, definition.success) {
            (true, Success::None) => {
                damage.clear();
                None
            }
            (success, _) => {
                if success {
                    for part in &mut damage {
                        part.amount /= 2;
                    }
                }
                Some(
                    insert(
                        tx,
                        context.encounter,
                        participant,
                        target,
                        action_id,
                        false,
                        None,
                        AttackSource::NotAttack,
                        None,
                        None,
                        &damage,
                    )
                    .await?,
                )
            }
        };
        let mut result = json!({"targetId":entry.target_participant_id,"total":total,
            "success":success,"damage":damage,"resultId":id});
        if let Some(receipt) = receipt {
            result["savingThrow"] = json!(receipt);
        } else {
            result["automaticFailure"] = json!(true);
        }
        results.push(result);
    }
    Ok(json!({"ability":definition.ability,"dc":definition.dc,"results":results}))
}

pub(super) async fn consequence(
    tx: &mut Tx<'_>,
    encounter: Uuid,
    source: Uuid,
    target: &Value,
    action: &str,
    kind: DamageType,
    amount: u32,
) -> Result<Uuid> {
    insert(
        tx,
        encounter,
        source,
        target,
        action,
        false,
        None,
        AttackSource::NotAttack,
        None,
        None,
        &[Damage { kind, amount }],
    )
    .await
}

pub(in crate::platform) struct AppliedAttack {
    pub(super) attacker: Uuid,
    pub(super) mode: Option<AttackMode>,
    pub(super) within_five_feet: Option<bool>,
    pub(super) witness: Option<retaliations::Witness>,
}

#[derive(sqlx::FromRow)]
struct StoredResult {
    source_participant_id: Uuid,
    attack_mode: Option<String>,
    within_five_feet: Option<bool>,
    retaliation_witness: Option<sqlx::types::Json<retaliations::Witness>>,
    damage: Value,
    critical: bool,
    attack_source: sqlx::types::Json<AttackSource>,
    applied_command_id: Option<Uuid>,
}

pub(in crate::platform) enum Recipient {
    Character(Uuid),
    Creature { encounter: Uuid, participant: Uuid },
}

pub(in crate::platform) async fn register(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    session: Option<Uuid>,
    actor: &GameActor,
    result_id: Uuid,
    recipient: Recipient,
    operation: &mut Operation,
    command: Uuid,
) -> Result<AppliedAttack> {
    if !actor.is_dm {
        return Err(Problem::forbidden());
    }
    let session = session.ok_or_else(Problem::missing)?;
    let (character, encounter, participant) = match recipient {
        Recipient::Character(character) => (Some(character), None, None),
        Recipient::Creature {
            encounter,
            participant,
        } => (None, Some(encounter), Some(participant)),
    };
    let result: StoredResult = sqlx::query_as(
        "SELECT r.damage,r.critical,r.attack_source,r.applied_command_id,r.source_participant_id,r.attack_mode,r.within_five_feet,r.retaliation_witness
         FROM grimoria.combat_creature_action_results r
         JOIN grimoria.combat_encounters e ON e.id=r.encounter_id
         WHERE r.id=$1 AND e.campaign_id=$2 AND e.session_id=$3 AND e.ended_at IS NULL
           AND (($4::uuid IS NOT NULL AND r.target_character_id=$4)
             OR ($5::uuid IS NOT NULL AND e.id=$5 AND r.target_participant_id=$6
                 AND r.target_character_id IS NULL))
           AND EXISTS (SELECT FROM jsonb_array_elements(e.state->'participants') p
               WHERE p->>'id'=r.target_participant_id::text)
         FOR UPDATE OF r",
    )
    .bind(result_id)
    .bind(campaign)
    .bind(session)
    .bind(character)
    .bind(encounter)
    .bind(participant)
    .fetch_optional(&mut **tx)
    .await?
    .ok_or_else(Problem::missing)?;
    if result.applied_command_id.is_some() {
        return Err(Problem::conflict("Il risultato è già stato applicato."));
    }
    let Operation::Damage {
        basis: DamageBasis::Original,
        parts,
        critical,
        ..
    } = operation
    else {
        return Err(Problem::bad(
            "Applica il danno originale del risultato fisico.",
        ));
    };
    let expected: Vec<Damage> =
        serde_json::from_value(result.damage).map_err(|_| Problem::internal())?;
    let required_source = result.attack_source.0;
    if *critical != result.critical
        || !same_damage(parts, &expected)
        || operation
            .attack_source()
            .is_some_and(|source| source != required_source)
    {
        return Err(Problem::bad(
            "I danni devono corrispondere al risultato fisico registrato.",
        ));
    }
    operation.record_attack_source(required_source);
    sqlx::query(
        "UPDATE grimoria.combat_creature_action_results SET applied_command_id=$2 WHERE id=$1",
    )
    .bind(result_id)
    .bind(command)
    .execute(&mut **tx)
    .await?;
    if character.is_some() {
        crate::platform::events::changed_for_dms(tx, campaign, "combat.changed").await?;
    }
    Ok(AppliedAttack {
        attacker: result.source_participant_id,
        mode: match result.attack_mode.as_deref() {
            Some("melee") => Some(AttackMode::Melee),
            Some("ranged") => Some(AttackMode::Ranged),
            _ => None,
        },
        within_five_feet: result.within_five_feet,
        witness: result.retaliation_witness.map(|witness| witness.0),
    })
}

fn same_damage(parts: &[PartInput], expected: &[Damage]) -> bool {
    let mut actual = BTreeMap::<DamageType, u64>::new();
    for part in parts {
        let Some((kind, amount)) = part.typed_amount() else {
            return false;
        };
        *actual.entry(kind).or_default() += u64::from(amount);
    }
    actual.len() == expected.len()
        && expected
            .iter()
            .all(|part| actual.get(&part.kind) == Some(&u64::from(part.amount)))
}

pub(super) async fn pending(tx: &mut Tx<'_>, encounter: Uuid) -> Result<Vec<Value>> {
    Ok(sqlx::query_scalar(
        "SELECT jsonb_build_object('id',r.id,'actionId',r.action_id,'targetId',r.target_participant_id,
                'sourceId',r.source_participant_id,'critical',r.critical,'damage',r.damage,'attackMode',r.attack_mode,
                'attackSource',r.attack_source,'withinFiveFeet',r.within_five_feet,'title',COALESCE(retaliation.title,reaction.attack_name))
         FROM grimoria.combat_creature_action_results r JOIN grimoria.combat_encounters e ON e.id=r.encounter_id
         LEFT JOIN grimoria.combat_creature_retaliations retaliation ON retaliation.damage_result_id=r.id
         LEFT JOIN grimoria.combat_creature_hit_reactions reaction ON reaction.damage_result_id=r.id
         WHERE r.encounter_id=$1 AND e.ended_at IS NULL AND r.applied_command_id IS NULL
           AND EXISTS (SELECT FROM jsonb_array_elements(e.state->'participants') p
               WHERE p->>'id'=r.target_participant_id::text)
         ORDER BY r.id")
        .bind(encounter).fetch_all(&mut **tx).await?)
}
