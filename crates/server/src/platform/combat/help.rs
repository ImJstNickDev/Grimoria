//! The encounter grants a benefit and lets the physical roll transaction consume it.
use super::{model::*, *};
use crate::platform::builder;
use grimoria_compendium::builder::{EntryRef, ProficiencyRank};

#[derive(Clone, Copy, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
enum Check {
    Task,
    ProficientSkillOrTool,
}

#[derive(Clone, Copy, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
enum Attack {
    SelectedAlly,
    FirstAlly,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
enum Expiration {
    StartOfHelperNextTurn,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Rule {
    version: u8,
    check: Check,
    attack: Attack,
    expires: Expiration,
}

#[derive(Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
enum Match {
    Task {
        task: String,
    },
    Skill {
        stat: String,
    },
    Tool {
        tool: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tool_reference: Option<EntryRef>,
    },
    Attack {
        target: Uuid,
    },
}

#[derive(Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(super) struct Help {
    id: Uuid,
    helper: Uuid,
    allies: Vec<Uuid>,
    scope: Match,
    source: Reference,
    secret: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Grant {
    participant_id: Uuid,
    allies: Vec<Uuid>,
    scope: Match,
    source: Reference,
    secret: bool,
    confirm: bool,
    #[serde(default)]
    mount_control: Option<MountControl>,
    #[serde(default)]
    attack_attestation: Option<AttackAttestation>,
}

#[derive(Clone, Copy, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
enum MountControl {
    Controlled,
    Independent,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct AttackAttestation {
    enemy: bool,
    within_five_feet: bool,
    can_distract: bool,
}

impl AttackAttestation {
    fn valid(&self) -> bool {
        self.enemy && self.within_five_feet && self.can_distract
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Withdraw {
    participant_id: Uuid,
    help_id: Uuid,
}

#[derive(Deserialize, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub(in crate::platform) enum CheckRoll {
    Task {
        task: String,
    },
    Tool {
        tool: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tool_reference: Option<EntryRef>,
    },
}

impl CheckRoll {
    pub(in crate::platform) fn validate(&self, roll_kind: &str) -> Result<()> {
        let allowed = match self {
            Self::Task { task } => matches!(roll_kind, "skill" | "ability") && valid_task(task),
            Self::Tool {
                tool,
                tool_reference,
            } => {
                valid_tool(tool)
                    && match tool_reference {
                        Some(reference) => {
                            matches!(roll_kind, "skill" | "ability")
                                && valid_tool_reference(reference)
                        }
                        None => tool_check(roll_kind),
                    }
            }
        };
        if !allowed {
            return Err(Problem::bad(
                "Controlla il compito o lo strumento del tiro fisico.",
            ));
        }
        Ok(())
    }

    pub(in crate::platform) fn tool_reference(&self) -> Option<&EntryRef> {
        match self {
            Self::Tool { tool_reference, .. } => tool_reference.as_ref(),
            _ => None,
        }
    }
}

fn valid_tool_reference(reference: &EntryRef) -> bool {
    reference.revision > 0
        && [
            &reference.entry_id,
            &reference.pack_id,
            &reference.pack_version,
        ]
        .into_iter()
        .all(|field| !field.trim().is_empty())
}

fn tool_check(kind: &str) -> bool {
    matches!(kind, "skill" | "ability" | "custom")
}

fn valid_task(task: &str) -> bool {
    !task.trim().is_empty() && task == task.trim() && task.chars().count() <= 140
}

fn valid_tool(tool: &str) -> bool {
    valid_task(tool) && tool.chars().count() <= 125
}

pub(super) async fn sources(tx: &mut Tx<'_>, scope: &Scope<'_>) -> Result<Vec<Value>> {
    Ok(sqlx::query_scalar(
        "SELECT jsonb_build_object('entryId',e.entry_id,'releaseId',e.release_id,'revision',e.revision,
                    'rule',e.entry->'data'->'help','name',COALESCE(t.name,e.entry_id),'edition',v.edition)
         FROM grimoria.catalog_visible_entries($1,$2,true) v
         JOIN grimoria.catalog_entries e USING(release_id,entry_id)
         LEFT JOIN LATERAL (SELECT name FROM grimoria.catalog_translations
             WHERE release_id=e.release_id AND entry_id=e.entry_id
             ORDER BY (language='it') DESC,language LIMIT 1) t ON true
         WHERE e.kind='action' AND e.entry->'data'->'help'->>'version'='1'
         ORDER BY e.entry_id,e.release_id",
    ).bind(scope.campaign).bind(scope.actor.account_id).fetch_all(&mut **tx).await?)
}

pub(super) fn creature_helper(participant: &Value) -> bool {
    uid(participant, "characterId").is_none()
        && matches!(
            participant["kind"].as_str(),
            Some("enemy" | "ally" | "neutral" | "familiar" | "summon")
        )
}

pub(super) fn creature_skills(participant: &Value) -> Vec<String> {
    participant["statBlock"]["skills"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|row| row["bonus"].is_i64())
        .filter_map(|row| row["name"].as_str())
        .map(|name| name.to_ascii_lowercase().replace(' ', "-"))
        .filter(|name| game::transformation::skill_ability(name).is_some())
        .collect()
}

fn present_creature(stored: &Stored, participant: Uuid) -> bool {
    stored.enc.participant(participant).is_ok_and(|member| {
        !stored.is_object(participant)
            && suppression::present(member)
            && member["dead"] != true
            && member["life"] != "dead"
    })
}

pub(super) async fn grant(
    tx: &mut Tx<'_>,
    scope: &Scope<'_>,
    stored: &mut Stored,
    payload: Value,
) -> Result<Value> {
    if !scope.actor.is_dm {
        return Err(Problem::forbidden());
    }
    let input: Grant = decode(payload)?;
    if !input.confirm
        || !stored.enc.active_visit()
        || !stored.is_acting(input.participant_id)
        || stored.enc.legendary_window.is_some()
        || stored.enc.help.len() >= 150
    {
        return Err(Problem::conflict(
            "Conferma la possibilità di aiutare nel turno del partecipante.",
        ));
    }
    let index = stored
        .enc
        .participants
        .iter()
        .position(|p| {
            uid(p, "id") == Some(input.participant_id)
                && (uid(p, "characterId").is_some() || creature_helper(p))
        })
        .ok_or_else(Problem::missing)?;
    let helper = &stored.enc.participants[index];
    let creature = creature_helper(helper);
    let mounted = stored
        .enc
        .mounted
        .keys()
        .any(|rider| mounted::mount_of(stored, *rider) == Some(input.participant_id));
    if input.mount_control == Some(MountControl::Controlled)
        || mounted && input.mount_control != Some(MountControl::Independent)
    {
        return Err(Problem::conflict(
            "Conferma che la cavalcatura agisce in modo indipendente per usare Aiutare.",
        ));
    }
    options::require_module_tx(tx, scope.campaign, "compendium").await?;
    let definition: Value = sqlx::query_scalar(
        "SELECT e.entry->'data'->'help' FROM grimoria.catalog_visible_entries($1,$2,true) v
         JOIN grimoria.catalog_entries e USING(release_id,entry_id)
         WHERE e.release_id=$3 AND e.entry_id=$4 AND e.revision=$5 AND e.kind='action'
           AND e.entry->'data'->>'economy'='action' AND e.entry->'data' ? 'help'",
    )
    .bind(scope.campaign)
    .bind(scope.actor.account_id)
    .bind(input.source.release_id)
    .bind(&input.source.entry_id)
    .bind(input.source.revision)
    .fetch_optional(&mut **tx)
    .await?
    .ok_or_else(Problem::missing)?;
    let rule: Rule = decode(definition)?;
    let valid = match &input.scope {
        Match::Task { task } => {
            rule.check == Check::Task && valid_task(task) && input.allies.len() == 1
        }
        Match::Skill { stat } => {
            rule.check == Check::ProficientSkillOrTool
                && input.allies.len() == 1
                && narrative_rolls::stat_key("skill", Some(stat))
                    .is_ok_and(|key| key.as_deref() == Some(stat))
        }
        Match::Tool {
            tool,
            tool_reference,
        } => {
            rule.check == Check::ProficientSkillOrTool
                && input.allies.len() == 1
                && valid_tool(tool)
                && tool_reference.as_ref().is_none_or(valid_tool_reference)
        }
        Match::Attack { target } => {
            *target != input.participant_id
                && !input.allies.contains(target)
                && (rule.attack == Attack::FirstAlly || input.allies.len() == 1)
                && present_creature(stored, *target)
        }
    };
    if rule.version != 1
        || !valid
        || input.attack_attestation.is_some() && !matches!(&input.scope, Match::Attack { .. })
        || input.allies.is_empty()
        || input.allies.len() > 100
        || input
            .allies
            .iter()
            .collect::<std::collections::BTreeSet<_>>()
            .len()
            != input.allies.len()
        || input.allies.iter().any(|id| {
            *id == input.participant_id
                || !stored.enc.participants.iter().any(|p| {
                    uid(p, "id") == Some(*id)
                        && (uid(p, "characterId").is_some()
                            || matches!(&input.scope, Match::Attack { .. })
                                && creature_helper(p)
                                && creature_actions::has_independent_attack(p))
                })
                || !present_creature(stored, *id)
        })
    {
        return Err(Problem::bad(
            "Verifica la fonte, i partecipanti e il tiro da aiutare.",
        ));
    }
    match &input.scope {
        Match::Attack { .. }
            if !input
                .attack_attestation
                .as_ref()
                .map_or(!creature, AttackAttestation::valid) =>
        {
            return Err(Problem::conflict(
                "Conferma che l’avversario è entro 5 piedi e che chi aiuta può distrarlo.",
            ));
        }
        Match::Skill { stat } if creature => {
            let skill = stat.strip_prefix("skill.").ok_or_else(Problem::internal)?;
            if !creature_skills(helper).iter().any(|name| name == skill) {
                return Err(Problem::conflict(
                    "Il profilo della creatura deve riportare la competenza nell’abilità selezionata.",
                ));
            }
        }
        Match::Tool { .. } if creature => {
            return Err(Problem::conflict(
                "Il profilo della creatura deve riportare la competenza nello strumento.",
            ));
        }
        Match::Skill { stat } => confirm_skill_training(tx, scope.campaign, helper, stat).await?,
        Match::Tool {
            tool_reference: Some(tool),
            ..
        } => {
            confirm_tool_training(
                tx,
                scope.campaign,
                helper,
                stored.enc.participant(input.allies[0])?,
                tool,
            )
            .await?;
        }
        _ => {}
    }
    let context = stored.context(scope);
    rules::payment(
        tx,
        &context,
        &mut stored.enc.participants[index],
        "action",
        None,
        true,
        rules::PaymentPurpose::Help,
    )
    .await?;
    let help = Help {
        id: Uuid::new_v4(),
        helper: input.participant_id,
        allies: input.allies,
        scope: input.scope,
        source: input.source,
        secret: input.secret,
    };
    let mut result = json!({"helpId":help.id,"allies":help.allies,"scope":help.scope,"source":help.source,"secret":help.secret});
    if mounted {
        result["mountControl"] = json!(input.mount_control);
    }
    if let Some(attestation) = input.attack_attestation {
        result["attackAttestation"] = json!(attestation);
    }
    stored.enc.help.push(help);
    Ok(result)
}

async fn current_character_owner(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    participant: &Value,
) -> Result<(Uuid, Uuid)> {
    let character = uid(participant, "characterId").ok_or_else(Problem::missing)?;
    let (account, joined): (Uuid, time::OffsetDateTime) = sqlx::query_as(
        "SELECT c.account_id,m.joined_at FROM grimoria.characters c
         JOIN grimoria.memberships m USING(campaign_id,account_id)
         JOIN grimoria.accounts a ON a.id=c.account_id
         WHERE c.campaign_id=$1 AND c.id=$2 AND c.status='active'
         AND m.role='player' AND m.revoked_at IS NULL AND NOT a.suspended",
    )
    .bind(campaign)
    .bind(character)
    .fetch_optional(&mut **tx)
    .await?
    .ok_or_else(Problem::missing)?;
    if uid(participant, "account") != Some(account)
        || uid(participant, "epoch") != Some(game::membership_epoch(campaign, account, joined))
    {
        return Err(Problem::missing());
    }
    Ok((character, account))
}

async fn confirm_skill_training(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    helper: &Value,
    stat: &str,
) -> Result<()> {
    let (character, owner) = current_character_owner(tx, campaign, helper).await?;
    if !options::module_available_tx(tx, campaign, "character-builder").await? {
        return Ok(());
    }
    let sheet: Option<(String, Value, Value, Option<Value>)> = sqlx::query_as(
        "SELECT mode,build,state,evaluation FROM grimoria.character_sheets
         WHERE campaign_id=$1 AND character_id=$2 AND account_id=$3 FOR SHARE",
    )
    .bind(campaign)
    .bind(character)
    .bind(owner)
    .fetch_optional(&mut **tx)
    .await?;
    let Some((mode, build, state, report)) = sheet else {
        return Ok(());
    };
    let refs = builder::storage::sheet_references(tx, campaign, owner, false, character).await?;
    let stats = builder::runtime_statistics::project(&mode, &build, &state, report.as_ref(), &refs);
    if stats
        .proficiency_ranks
        .get(stat)
        .is_some_and(|rank| *rank < ProficiencyRank::Proficient)
    {
        return Err(Problem::conflict(
            "Chi aiuta deve avere la competenza nell’abilità selezionata.",
        ));
    }
    Ok(())
}

async fn confirm_tool_training(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    helper: &Value,
    ally: &Value,
    tool: &EntryRef,
) -> Result<()> {
    options::require_module_tx(tx, campaign, "character-builder").await?;
    let (character, owner) = current_character_owner(tx, campaign, helper).await?;
    let ally = current_character_owner(tx, campaign, ally).await?;
    for (character, account) in [(character, owner), ally] {
        if !builder::visible_tool(tx, campaign, account, character, tool).await? {
            return Err(Problem::missing());
        }
    }
    let (state, report): (Value, Option<Value>) = sqlx::query_as(
        "SELECT state,evaluation FROM grimoria.character_sheets WHERE campaign_id=$1 AND character_id=$2 AND account_id=$3",
    ).bind(campaign).bind(character).bind(owner).fetch_optional(&mut **tx).await?
        .ok_or_else(|| Problem::conflict("Manca la scheda di chi aiuta."))?;
    let refs = builder::storage::sheet_references(tx, campaign, owner, false, character).await?;
    if game::tool_training_rank(&state, report.as_ref().unwrap_or(&Value::Null), &refs, tool)
        < ProficiencyRank::Proficient
    {
        return Err(Problem::conflict(
            "Chi aiuta deve avere la competenza nello strumento selezionato.",
        ));
    }
    Ok(())
}

pub(super) fn withdraw(stored: &mut Stored, payload: Value, dm: bool) -> Result<Value> {
    let input: Withdraw = decode(payload)?;
    let index = stored
        .enc
        .help
        .iter()
        .position(|help| {
            help.id == input.help_id
                && (dm
                    || help.helper == input.participant_id
                    || help.allies.contains(&input.participant_id))
        })
        .ok_or_else(Problem::missing)?;
    let help = &mut stored.enc.help[index];
    if dm || help.helper == input.participant_id || help.allies.len() == 1 {
        stored.enc.help.remove(index);
    } else {
        help.allies.retain(|ally| *ally != input.participant_id);
    }
    Ok(json!({"helpId":input.help_id}))
}

pub(super) fn remove(enc: &mut Encounter, participant: Uuid) {
    enc.help.retain_mut(|help| {
        help.allies.retain(|ally| *ally != participant);
        help.helper != participant
            && !help.allies.is_empty()
            && !matches!(help.scope, Match::Attack {target} if target == participant)
    });
}

pub(super) async fn expire(
    tx: &mut Tx<'_>,
    scope: &Scope<'_>,
    stored: &mut Stored,
    participants: &[Uuid],
) -> Result<()> {
    let expired: Vec<Uuid> = stored
        .enc
        .help
        .iter()
        .filter(|help| participants.contains(&help.helper))
        .map(|help| help.id)
        .collect();
    stored.enc.help.retain(|help| !expired.contains(&help.id));
    for id in expired {
        scope
            .log(tx, stored, "combat.help.expired", json!({"helpId":id}))
            .await?;
    }
    Ok(())
}

pub(super) fn for_participant(
    enc: &Encounter,
    owner: Uuid,
    disclosed_names: &BTreeMap<Uuid, String>,
) -> Vec<Value> {
    enc.help
        .iter()
        .filter(|help| help.helper == owner || help.allies.contains(&owner))
        .map(|help| {
            let role = if help.helper == owner {
                "helper"
            } else {
                "beneficiary"
            };
            let name = if help.secret {
                None
            } else {
                disclosed_names.get(&help.helper)
            };
            json!({"id":help.id,"role":role,"helperName":name})
        })
        .collect()
}

pub(super) fn for_creature_attack(stored: &Stored, ally: Uuid, target: Uuid) -> Vec<Uuid> {
    if !present_creature(stored, ally) || !present_creature(stored, target) {
        return Vec::new();
    }
    stored
        .enc
        .help
        .iter()
        .filter(|help| help.allies.contains(&ally) && help.scope == Match::Attack { target })
        .map(|help| help.id)
        .collect()
}

pub(super) async fn consume_creature_roll(
    tx: &mut Tx<'_>,
    scope: &Scope<'_>,
    stored: &mut Stored,
    received: &[Uuid],
    mut detail: Value,
) -> Result<()> {
    if received.is_empty() {
        return Ok(());
    }
    stored.enc.help.retain(|help| !received.contains(&help.id));
    detail["helps"] = json!(received);
    scope.log(tx, stored, "combat.help.used", detail).await
}

/// The private roll metadata is shared by the read and locked-write pathways.
pub(in crate::platform) struct HelpRoll<'a> {
    pub session: Option<Uuid>,
    pub character: Uuid,
    pub epoch: Uuid,
    pub kind: &'a str,
    pub stat: Option<&'a str>,
    pub check: Option<&'a Value>,
    pub attack: Option<&'a Value>,
}

fn matching(s: &Stored, roll: HelpRoll<'_>) -> Vec<Uuid> {
    if roll.session != Some(s.session) {
        return Vec::new();
    }
    let Some(ally) = s
        .enc
        .participants
        .iter()
        .find(|p| {
            uid(p, "characterId") == Some(roll.character) && uid(p, "epoch") == Some(roll.epoch)
        })
        .and_then(|p| uid(p, "id"))
    else {
        return Vec::new();
    };
    s.enc
        .help
        .iter()
        .filter(|help| help.allies.contains(&ally))
        .filter(|help| match &help.scope {
            Match::Task { task } => {
                matches!(roll.kind, "ability" | "skill")
                    && roll
                        .check
                        .is_some_and(|c| c["kind"] == "task" && c["task"] == *task)
            }
            Match::Skill { stat } => roll.kind == "skill" && roll.stat == Some(stat.as_str()),
            Match::Tool {
                tool,
                tool_reference,
            } => {
                tool_check(roll.kind)
                    && roll.check.is_some_and(|check| {
                        if check["kind"] != "tool" {
                            return false;
                        }
                        match (tool_reference, check.get("toolReference")) {
                            (Some(expected), Some(reference)) => {
                                matches!(roll.kind, "ability" | "skill")
                                    && serde_json::from_value::<EntryRef>(reference.clone())
                                        .is_ok_and(|entry| entry == *expected)
                            }
                            (None, None) => check["tool"] == *tool,
                            _ => false,
                        }
                    })
            }
            Match::Attack { target } if roll.kind == "attack" => {
                let Some(context) = roll.attack.map(|c| &c["target"]) else {
                    return false;
                };
                match context["kind"].as_str() {
                    Some("creature") => {
                        uid(context, "encounterId") == Some(s.enc.id)
                            && uid(context, "participantId") == Some(*target)
                    }
                    Some("character") => {
                        s.enc
                            .participant(*target)
                            .ok()
                            .and_then(|p| uid(p, "characterId"))
                            == uid(context, "characterId")
                    }
                    _ => false,
                }
            }
            _ => false,
        })
        .map(|help| help.id)
        .collect()
}

pub(in crate::platform) struct HelpEncounter(Stored);
impl HelpEncounter {
    pub(in crate::platform) async fn load(
        tx: &mut Tx<'_>,
        campaign: Uuid,
        lock: bool,
    ) -> Result<Option<Self>> {
        let Some(id) = sqlx::query_scalar(
            "SELECT id FROM grimoria.combat_encounters
            WHERE campaign_id=$1 AND ended_at IS NULL AND state->>'phase'='running'
              AND ($2 OR state ? 'help')",
        )
        .bind(campaign)
        .bind(lock)
        .fetch_optional(&mut **tx)
        .await?
        else {
            return Ok(None);
        };
        Ok(super::load(tx, campaign, Some(id), lock)
            .await?
            .filter(|s| s.enc.phase == Phase::Running)
            .map(Self))
    }

    pub(in crate::platform) fn current(&self, roll: HelpRoll<'_>) -> Option<Uuid> {
        matching(&self.0, roll).first().copied()
    }

    pub(in crate::platform) async fn consume(
        &mut self,
        tx: &mut Tx<'_>,
        campaign: Uuid,
        actor: &game::GameActor,
        command: Uuid,
        roll_id: Uuid,
        roll: HelpRoll<'_>,
        expected: Option<Uuid>,
    ) -> Result<Option<Uuid>> {
        let found = matching(&self.0, roll);
        let selected = found.first().copied();
        if expected != selected {
            return Err(stale());
        }
        if found.is_empty() {
            return Ok(None);
        }
        super::super::catalog::provenance::ensure_safe(tx, campaign).await?;
        let before = self.0.clone();
        self.0.enc.help.retain(|help| !found.contains(&help.id));
        self.0.persist(tx).await?;
        let scope = Scope {
            campaign,
            actor,
            cmd: Some(command),
        };
        scope
            .log(
                tx,
                &self.0,
                "combat.help.used",
                json!({"helps":found,"rollId":roll_id}),
            )
            .await?;
        projection::notify(tx, campaign, Some(&before), Some(&self.0)).await?;
        Ok(selected)
    }
}

pub(in crate::platform) fn stale() -> Problem {
    Problem::conflict(
        "La disponibilità di Aiutare è cambiata. Rileggi la modalità del tiro prima di confermare.",
    )
}
