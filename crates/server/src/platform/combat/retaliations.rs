//! Consequences of a particular physical hit or attested contact.
use super::{
    Stored, Tx,
    creature_action_results::{self, Formula},
    creature_actions,
    model::*,
    rules,
};
use crate::platform::{Problem, Result, game::hp::Operation};
use grimoria_compendium::{
    hit_points::{AttackSource, DamageType},
    rules::AttackMode,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use uuid::Uuid;

#[derive(Clone, Copy, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum Section {
    Traits,
    MythicActions,
}

impl Section {
    pub(super) fn key(self) -> &'static str {
        match self {
            Self::Traits => "traits",
            Self::MythicActions => "mythicActions",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
enum Trigger {
    MeleeHit,
    TouchOrMeleeHit,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Recipe {
    pub id: String,
    pub section: Section,
    pub index: usize,
    pub temporary_action: Option<String>,
    pub requires_state: Option<String>,
    trigger: Trigger,
    #[serde(default)]
    within_five_feet: bool,
    #[serde(default)]
    incoming_damage_types: BTreeSet<DamageType>,
    damage_index: usize,
}

impl Recipe {
    pub(super) fn formula(&self, block: &Value) -> Option<Formula> {
        Formula::parse(&block[self.section.key()][self.index])?
            .into_iter()
            .nth(self.damage_index)
    }

    pub(super) fn valid(&self, block: &Value) -> bool {
        self.index <= 255
            && self.formula(block).is_some()
            && ((self.section == Section::MythicActions) == self.temporary_action.is_some())
            && (self.trigger == Trigger::MeleeHit || self.incoming_damage_types.is_empty())
    }

    pub(super) fn needs_distance(&self) -> bool {
        self.within_five_feet
    }

    pub(super) fn takes_contact(&self) -> bool {
        self.trigger == Trigger::TouchOrMeleeHit
    }

    fn accepts(&self, origin: &Origin, damage: &Value) -> bool {
        let eligible_trigger = match origin.kind {
            OriginKind::Contact => self.takes_contact(),
            OriginKind::CreatureHit | OriginKind::NarrativeHit => {
                origin.mode == Some(AttackMode::Melee)
            }
        };
        eligible_trigger
            && (!self.within_five_feet || origin.within_five_feet == Some(true))
            && (self.incoming_damage_types.is_empty()
                || damage.as_array().is_some_and(|parts| {
                    parts.iter().any(|part| {
                        part["finalAmount"].as_u64().unwrap_or_default() > 0
                            && serde_json::from_value::<DamageType>(part["damageType"].clone())
                                .ok()
                                .is_some_and(|kind| self.incoming_damage_types.contains(&kind))
                    })
                }))
    }
}

#[derive(Clone, Copy)]
enum OriginKind {
    CreatureHit,
    NarrativeHit,
    Contact,
}

impl OriginKind {
    fn key(self) -> &'static str {
        match self {
            Self::CreatureHit => "creatureHit",
            Self::NarrativeHit => "narrativeHit",
            Self::Contact => "contact",
        }
    }
}

pub(super) struct Origin {
    kind: OriginKind,
    id: Uuid,
    pub attacker: Uuid,
    mode: Option<AttackMode>,
    within_five_feet: Option<bool>,
    witness: Option<Witness>,
}

impl Origin {
    pub(super) fn creature(
        id: Uuid,
        result: creature_action_results::AppliedAttack,
        within: Option<bool>,
    ) -> Result<Self> {
        if result
            .within_five_feet
            .zip(within)
            .is_some_and(|(a, b)| a != b)
        {
            return Err(Problem::bad(
                "La distanza deve corrispondere al tiro registrato.",
            ));
        }
        Ok(Self {
            kind: OriginKind::CreatureHit,
            id,
            attacker: result.attacker,
            mode: result.mode,
            within_five_feet: result.within_five_feet.or(within),
            witness: result.witness,
        })
    }

    pub(super) fn is_attack(&self) -> bool {
        self.mode.is_some() || matches!(self.kind, OriginKind::NarrativeHit)
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct NarrativeAttack {
    roll_id: Uuid,
    revision: i32,
}

#[derive(sqlx::FromRow)]
struct PrintedHit {
    character_id: Uuid,
    attack_context: Value,
    attack_outcome: String,
    retaliation_witness: Option<sqlx::types::Json<Witness>>,
}

pub(super) async fn narrative_hit(
    tx: &mut Tx<'_>,
    context: &rules::Context<'_>,
    participants: &[Value],
    target: Uuid,
    link: NarrativeAttack,
    within: Option<bool>,
    operation: &mut Operation,
) -> Result<Origin> {
    let Operation::Damage { critical, .. } = operation else {
        return Err(Problem::bad("Collega il tiro alla risoluzione dei danni."));
    };
    let hit: PrintedHit = sqlx::query_as(
        "SELECT t.character_id,r.attack_context,t.attack_outcome,t.retaliation_witness
         FROM grimoria.narrative_rolls r JOIN grimoria.narrative_roll_targets t ON t.roll_id=r.id
         WHERE r.id=$1 AND r.campaign_id=$2 AND r.session_id=$3 AND r.kind='attack'
           AND r.attack_context#>>'{target,kind}'='creature'
           AND r.attack_context#>>'{target,encounterId}'=$4::uuid::text
           AND r.attack_context#>>'{target,participantId}'=$5::uuid::text
           AND t.status='answered' AND t.total IS NOT NULL AND t.revision=$6 AND t.attack_outcome IN ('hit','critical')
         FOR SHARE OF t",
    )
    .bind(link.roll_id)
    .bind(context.campaign)
    .bind(context.session)
    .bind(context.encounter)
    .bind(target)
    .bind(link.revision)
    .fetch_optional(&mut **tx)
    .await?
    .ok_or_else(Problem::missing)?;
    if *critical != (hit.attack_outcome == "critical")
        || operation.attack_source() == Some(AttackSource::NotAttack)
    {
        return Err(Problem::bad(
            "L’esito del danno deve corrispondere al tiro fisico.",
        ));
    }
    if let Some(source) =
        serde_json::from_value::<AttackSource>(hit.attack_context["attackSource"].clone()).ok()
    {
        if operation
            .attack_source()
            .is_some_and(|declared| declared != source)
        {
            return Err(Problem::bad(
                "La fonte deve corrispondere al tiro registrato.",
            ));
        }
        operation.record_attack_source(source);
    }
    let attacker = participants
        .iter()
        .find(|row| uid(row, "characterId") == Some(hit.character_id))
        .and_then(|row| uid(row, "id"))
        .ok_or_else(Problem::missing)?;
    let mode = serde_json::from_value(hit.attack_context["attackMode"].clone()).ok();
    let recorded = hit.attack_context["withinFiveFeet"].as_bool();
    if recorded.zip(within).is_some_and(|(a, b)| a != b) {
        return Err(Problem::bad(
            "La distanza deve corrispondere al tiro registrato.",
        ));
    }
    let done = sqlx::query(
        "INSERT INTO grimoria.combat_narrative_attack_damage (roll_id,encounter_id,command_id)
        VALUES($1,$2,$3) ON CONFLICT DO NOTHING",
    )
    .bind(link.roll_id)
    .bind(context.encounter)
    .bind(context.command_id.ok_or_else(Problem::internal)?)
    .execute(&mut **tx)
    .await?;
    if done.rows_affected() != 1 {
        return Err(Problem::conflict(
            "Il danno del tiro è già stato applicato.",
        ));
    }
    Ok(Origin {
        kind: OriginKind::NarrativeHit,
        id: link.roll_id,
        attacker,
        mode,
        within_five_feet: recorded.or(within),
        witness: hit.retaliation_witness.map(|witness| witness.0),
    })
}

pub(super) async fn open(
    tx: &mut Tx<'_>,
    context: &rules::Context<'_>,
    target: Uuid,
    origin: Origin,
    damage: &Value,
) -> Result<Vec<Uuid>> {
    let Some(witness) = &origin.witness else {
        return Ok(Vec::new());
    };
    if target == origin.attacker {
        return Ok(Vec::new());
    }
    let mut ids = Vec::new();
    for rule in witness
        .active
        .iter()
        .filter(|rule| rule.recipe.accepts(&origin, damage))
    {
        let pending:Option<Uuid>=sqlx::query_scalar(
            "INSERT INTO grimoria.combat_creature_retaliations
               (id,encounter_id,source_participant_id,target_participant_id,origin_kind,origin_id,visit,capability_id,title,damage)
               VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10) ON CONFLICT DO NOTHING RETURNING id")
            .bind(Uuid::new_v4()).bind(context.encounter).bind(target).bind(origin.attacker).bind(origin.kind.key())
            .bind(origin.id).bind(witness.visit).bind(&rule.recipe.id).bind(&rule.title).bind(json!(rule.damage))
            .fetch_optional(&mut **tx).await?;
        ids.extend(pending);
    }
    Ok(ids)
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Witness {
    visit: i32,
    active: Vec<Active>,
}

pub(super) fn witness(visit: i32, participant: &Value) -> Result<Option<Witness>> {
    if visit <= 0 {
        return Ok(None);
    }
    let active = creature_actions::active_retaliations(participant)?;
    Ok((!active.is_empty()).then_some(Witness { visit, active }))
}

pub(in crate::platform) async fn confirmed_narrative_hit(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    roll: Uuid,
    character: Uuid,
) -> Result<Option<Value>> {
    // As with applying damage, acquire the encounter before the roll target.
    let source: Option<(sqlx::types::Json<Encounter>, String)> = sqlx::query_as(
        "SELECT e.state,r.attack_context#>>'{target,participantId}'
         FROM grimoria.narrative_rolls r JOIN grimoria.narrative_roll_targets t ON t.roll_id=r.id
         JOIN grimoria.combat_encounters e ON e.id::text=r.attack_context#>>'{target,encounterId}'
             AND e.campaign_id=r.campaign_id AND e.session_id=r.session_id
         WHERE r.campaign_id=$1 AND r.id=$2 AND t.character_id=$3 AND e.ended_at IS NULL
           AND r.kind='attack' AND r.attack_context#>>'{target,kind}'='creature'
           AND r.attack_context->>'attackMode'='melee'
         FOR SHARE OF e",
    )
    .bind(campaign)
    .bind(roll)
    .bind(character)
    .fetch_optional(&mut **tx)
    .await?;
    let Some((encounter, participant)) = source else {
        return Ok(None);
    };
    if !encounter.active_visit() {
        return Ok(None);
    }
    let Ok(target) =
        encounter.participant(Uuid::parse_str(&participant).map_err(|_| Problem::internal())?)
    else {
        return Ok(None);
    };
    Ok(witness(encounter.frontier, target)?.map(|witness| json!(witness)))
}

#[derive(Serialize, Deserialize)]
pub(super) struct Active {
    pub recipe: Recipe,
    pub title: String,
    pub damage: Formula,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Contact {
    participant_id: Uuid,
    other_participant_id: Uuid,
    within_five_feet: Option<bool>,
}

pub(super) async fn contact(
    tx: &mut Tx<'_>,
    context: &rules::Context<'_>,
    stored: &Stored,
    value: Value,
) -> Result<Value> {
    let input: Contact = decode(value)?;
    if input.participant_id == input.other_participant_id || !stored.enc.active_visit() {
        return Err(Problem::bad(
            "Registra un contatto fra due partecipanti nell’incontro.",
        ));
    }
    let defender = stored.enc.participant(input.participant_id)?;
    let attacker = stored.enc.participant(input.other_participant_id)?;
    if !super::suppression::present(defender)
        || !super::suppression::present(attacker)
        || attacker["dead"] == true
    {
        return Err(Problem::missing());
    }
    let origin = Origin {
        kind: OriginKind::Contact,
        id: context.command_id.ok_or_else(Problem::internal)?,
        attacker: input.other_participant_id,
        mode: None,
        within_five_feet: input.within_five_feet,
        witness: witness(context.frontier, defender)?,
    };
    let queued = open(tx, context, input.participant_id, origin, &Value::Null).await?;
    if queued.is_empty() {
        return Err(Problem::conflict(
            "Il contatto non innesca una rappresaglia disponibile.",
        ));
    }
    Ok(json!({"retaliations":queued}))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Resolution {
    participant_id: Uuid,
    retaliation_id: Uuid,
    total: u32,
}

#[derive(sqlx::FromRow)]
struct Pending {
    target_participant_id: Uuid,
    capability_id: String,
    damage: sqlx::types::Json<Formula>,
}

pub(super) async fn resolve(
    tx: &mut Tx<'_>,
    context: &rules::Context<'_>,
    stored: &Stored,
    value: Value,
) -> Result<Value> {
    let input: Resolution = decode(value)?;
    let selected:Pending=sqlx::query_as(
        "SELECT target_participant_id,capability_id,damage FROM grimoria.combat_creature_retaliations
         WHERE id=$1 AND encounter_id=$2 AND source_participant_id=$3 AND damage_result_id IS NULL FOR UPDATE")
        .bind(input.retaliation_id).bind(context.encounter).bind(input.participant_id)
        .fetch_optional(&mut **tx).await?.ok_or_else(|| Problem::conflict("La rappresaglia non è disponibile."))?;
    let target = stored.enc.participant(selected.target_participant_id)?;
    if !super::suppression::present(target) {
        return Err(Problem::missing());
    }
    let formula = selected.damage.0;
    if !formula.accepts(input.total, false) {
        return Err(Problem::bad(
            "Il totale fisico è fuori dall’intervallo dei dadi della fonte.",
        ));
    }
    let result = creature_action_results::consequence(
        tx,
        context.encounter,
        input.participant_id,
        target,
        &selected.capability_id,
        formula.kind,
        input.total,
    )
    .await?;
    sqlx::query("UPDATE grimoria.combat_creature_retaliations SET damage_result_id=$2 WHERE id=$1")
        .bind(input.retaliation_id)
        .bind(result)
        .execute(&mut **tx)
        .await?;
    Ok(
        json!({"retaliationId":input.retaliation_id,"damageResultId":result,"targetId":selected.target_participant_id,
        "type":formula.kind,"total":input.total}),
    )
}

pub(super) async fn pending(tx: &mut Tx<'_>, encounter: Uuid) -> Result<Vec<Value>> {
    Ok(sqlx::query_scalar(
        "SELECT jsonb_build_object('id',r.id,'sourceId',r.source_participant_id,'targetId',r.target_participant_id,
                   'title',r.title,'damage',r.damage,'visit',r.visit,'originKind',r.origin_kind)
         FROM grimoria.combat_creature_retaliations r JOIN grimoria.combat_encounters e ON e.id=r.encounter_id
         WHERE r.encounter_id=$1 AND e.ended_at IS NULL AND r.damage_result_id IS NULL
           AND EXISTS (SELECT FROM jsonb_array_elements(e.state->'participants') p WHERE p->>'id'=r.target_participant_id::text)
         ORDER BY r.visit,r.id")
        .bind(encounter).fetch_all(&mut **tx).await?)
}

pub(super) async fn unapplied_hits(
    tx: &mut Tx<'_>,
    context: &rules::Context<'_>,
    targets: &[Uuid],
) -> Result<Vec<Value>> {
    if !context.running || targets.is_empty() {
        return Ok(Vec::new());
    }
    let targets: Vec<_> = targets.iter().map(Uuid::to_string).collect();
    Ok(sqlx::query_scalar(
        "SELECT jsonb_build_object('rollId',r.id,'revision',t.revision,'label',r.label,
            'targetId',r.attack_context#>>'{target,participantId}', 'attackerId',p->>'id',
            'critical',t.attack_outcome='critical','attackSource',r.attack_context->'attackSource',
            'withinFiveFeet',r.attack_context->'withinFiveFeet')
         FROM grimoria.narrative_rolls r JOIN grimoria.narrative_roll_targets t ON t.roll_id=r.id
         JOIN grimoria.combat_encounters e ON e.id=$3
         CROSS JOIN LATERAL jsonb_array_elements(e.state->'participants') p
         WHERE r.campaign_id=$1 AND r.session_id=$2 AND r.kind='attack'
           AND r.attack_context#>>'{target,kind}'='creature' AND r.attack_context->>'attackMode'='melee'
           AND r.attack_context#>>'{target,encounterId}'=$3::uuid::text
           AND r.attack_context#>>'{target,participantId}'=ANY($4)
           AND p->>'characterId'=t.character_id::text AND t.status='answered' AND t.attack_outcome IN ('hit','critical')
           AND NOT EXISTS (SELECT FROM grimoria.combat_narrative_attack_damage done WHERE done.roll_id=r.id)
         ORDER BY r.created_at DESC,r.id")
        .bind(context.campaign).bind(context.session).bind(context.encounter).bind(targets)
        .fetch_all(&mut **tx).await?)
}
