//! Resource availability pinned to a creature's stat block and encounter instance.
use super::{model::*, *};
use game::effects::combat::Effects;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Section {
    Actions,
    BonusActions,
    Reactions,
    Traits,
}

impl Section {
    fn key(self) -> &'static str {
        match self {
            Self::Actions => "actions",
            Self::BonusActions => "bonusActions",
            Self::Reactions => "reactions",
            Self::Traits => "traits",
        }
    }

    fn pool(self) -> Option<&'static str> {
        match self {
            Self::Actions => Some("action"),
            Self::BonusActions => Some("bonusAction"),
            Self::Reactions => Some("reaction"),
            Self::Traits => None,
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Recharge {
    id: String,
    section: Section,
    index: usize,
    minimum: u8,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct LegendaryAction {
    id: String,
    index: usize,
    cost: u8,
    #[serde(default)]
    once_per_turn_cycle: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Legendary {
    maximum: u8,
    lair_maximum: Option<u8>,
    actions: Vec<LegendaryAction>,
}

impl Legendary {
    fn maximum(&self, in_lair: bool) -> u8 {
        if in_lair {
            self.lair_maximum.unwrap_or(self.maximum)
        } else {
            self.maximum
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Profile {
    version: u8,
    #[serde(default)]
    recharge: Vec<Recharge>,
    legendary: Option<Legendary>,
}

fn label<'a>(block: &'a Value, section: &str, index: usize) -> Option<&'a str> {
    block[section][index]["name"]
        .as_str()
        .filter(|name| !name.trim().is_empty())
}

fn valid_id(id: &str) -> bool {
    id.len() <= 80
        && id.as_bytes().first().is_some_and(u8::is_ascii_lowercase)
        && id
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
}

impl Profile {
    fn read(member: &Value) -> Result<Option<Self>> {
        let block = &member["statBlock"];
        let Some(value) = block.get("actionEconomy") else {
            return Ok(None);
        };
        let invalid = || {
            Problem::conflict("Le disponibilità della revisione della creatura non sono valide.")
        };
        let data: Self = serde_json::from_value(value.clone()).map_err(|_| invalid())?;
        let mut ids = BTreeSet::new();
        let mut indices = BTreeSet::new();
        let valid = data.version == 1
            && (!data.recharge.is_empty() || data.legendary.is_some())
            && data.recharge.iter().all(|action| {
                valid_id(&action.id)
                    && ids.insert(&action.id)
                    && (1..=6).contains(&action.minimum)
                    && action.index <= 255
                    && indices.insert((action.section, action.index))
                    && label(block, action.section.key(), action.index).is_some()
            })
            && data.legendary.as_ref().is_none_or(|legendary| {
                let mut indices = BTreeSet::new();
                (1..=20).contains(&legendary.maximum)
                    && legendary
                        .lair_maximum
                        .is_none_or(|max| (legendary.maximum..=20).contains(&max))
                    && !legendary.actions.is_empty()
                    && legendary.actions.iter().all(|action| {
                        valid_id(&action.id)
                            && ids.insert(&action.id)
                            && (1..=legendary.maximum).contains(&action.cost)
                            && action.index <= 255
                            && indices.insert(action.index)
                            && label(block, "legendaryActions", action.index).is_some()
                    })
            });
        if !valid {
            return Err(invalid());
        }
        Ok(Some(data))
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct LegendaryWindow {
    pub id: Uuid,
    pub participant: Uuid,
    pub spent: BTreeSet<Uuid>,
}

#[derive(Default, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
struct RechargeState {
    used: bool,
    used_visit: Option<i32>,
    rolled_visit: Option<i32>,
    last_roll: Option<u8>,
}

#[derive(Default, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
struct State {
    recharge: BTreeMap<String, RechargeState>,
    recharge_closed_visit: Option<i32>,
    legendary_spent: u8,
    legendary_repeated: BTreeSet<String>,
    in_lair: bool,
}

impl State {
    fn read(member: &Value) -> Result<Self> {
        member.get("creatureActionState").map_or_else(
            || Ok(Self::default()),
            |value| serde_json::from_value(value.clone()).map_err(|_| Problem::internal()),
        )
    }

    fn store(&self, member: &mut Value) {
        member["creatureActionState"] = json!(self);
    }
}

pub(super) fn validate(member: &Value) -> Result<()> {
    Profile::read(member).map(|_| ())
}

pub(super) fn on_start(member: &mut Value) -> Result<()> {
    if member.get("creatureActionState").is_some() {
        let mut state = State::read(member)?;
        state.legendary_spent = 0;
        state.legendary_repeated.clear();
        state.store(member);
    }
    Ok(())
}

pub(super) fn on_return(member: &mut Value) -> Result<()> {
    if member.get("creatureActionState").is_some() {
        let mut state = State::read(member)?;
        state.recharge_closed_visit = None;
        state.legendary_spent = 0;
        state.legendary_repeated.clear();
        state.in_lair = false;
        for action in state.recharge.values_mut() {
            action.used_visit = None;
            action.rolled_visit = None;
        }
        state.store(member);
    }
    Ok(())
}

pub(super) fn close_recharge(member: &mut Value, visit: i32) -> Result<()> {
    if Profile::read(member)?.is_some_and(|profile| !profile.recharge.is_empty()) {
        let mut state = State::read(member)?;
        state.recharge_closed_visit = Some(visit);
        state.store(member);
    }
    Ok(())
}

fn dead(member: &Value) -> bool {
    member["dead"] == true || member["life"] == "dead"
}

fn can_act(member: &Value) -> Result<bool> {
    let tags = Effects::read(member.get("ruleEffects"))?.tags();
    Ok(!dead(member)
        && suppression::present(member)
        && member["hp"].as_i64().is_some_and(|hp| hp > 0)
        && !tags.no_actions)
}

pub(super) fn eligible_ends(enc: &Encounter) -> Result<Vec<Uuid>> {
    if !enc.active_visit() || enc.legendary_window.is_some() {
        return Ok(Vec::new());
    }
    let mut owners = Vec::new();
    for member in &enc.participants {
        if let Some(id) = uid(member, "id")
            && let Some(profile) = Profile::read(member)?
            && let Some(legendary) = profile.legendary
            && !dead(member)
        {
            let state = State::read(member)?;
            // Conditions can end at this boundary. Re-evaluate the owner's ability to act when spending.
            if legendary
                .actions
                .iter()
                .any(|action| legendary_allowed(&legendary, action, &state))
            {
                owners.push(id);
                if owners.len() == 2 {
                    break;
                }
            }
        }
    }
    Ok(enc
        .turn_members
        .iter()
        .copied()
        .filter(|id| {
            enc.is_acting(*id)
                && enc.participant(*id).is_ok()
                && owners.iter().any(|owner| owner != id)
        })
        .collect())
}

fn legendary_allowed(legendary: &Legendary, action: &LegendaryAction, state: &State) -> bool {
    action.cost
        <= legendary
            .maximum(state.in_lair)
            .saturating_sub(state.legendary_spent)
        && (!action.once_per_turn_cycle || !state.legendary_repeated.contains(&action.id))
}

fn can_roll(enc: &Encounter, member: &Value, state: &State, action: &RechargeState) -> bool {
    enc.active_visit()
        && enc.legendary_window.is_none()
        && uid(member, "id").is_some_and(|id| enc.is_acting(id))
        && !dead(member)
        && suppression::present(member)
        && action.used
        && action.used_visit != Some(enc.frontier)
        && action.rolled_visit != Some(enc.frontier)
        && state.recharge_closed_visit != Some(enc.frontier)
}

fn legendary_window(enc: &Encounter, participant: Uuid) -> Option<&LegendaryWindow> {
    enc.legendary_window.as_ref().filter(|w| {
        enc.active_visit() && w.participant != participant && !w.spent.contains(&participant)
    })
}

pub(super) fn view(enc: &Encounter, member: &Value, economy: &Value) -> Result<Option<Value>> {
    let Some(profile) = Profile::read(member)? else {
        return Ok(None);
    };
    let state = State::read(member)?;
    let participant = required(member, "id")?;
    let ready = can_act(member)?;
    let block = &member["statBlock"];
    let unused = RechargeState::default();
    let active = enc.active_visit();
    let recharge: Vec<_> = profile.recharge.iter().map(|action| {
        let row = state.recharge.get(&action.id).unwrap_or(&unused);
        let has_payment = action.section.pool().is_none_or(|pool| {
            economy["pools"].as_array().is_some_and(|pools| pools.iter().any(|p| {
                p["id"] == pool && p["available"] == true
            }))
        });
        json!({"id":action.id,"name":label(block,action.section.key(),action.index),"minimum":action.minimum,
            "ready":!row.used,"lastRoll":row.last_roll,"canRoll":can_roll(enc,member,&state,row),
            "canUse":active && ready && !row.used && has_payment})
    }).collect();
    let legendary = profile.legendary.map(|legendary| {
        let maximum = legendary.maximum(state.in_lair);
        let window = legendary_window(enc, participant);
        let actions: Vec<_> = legendary.actions.iter().map(|action| {
            json!({"id":action.id,"name":label(block,"legendaryActions",action.index),"cost":action.cost,
                "usedThisCycle":state.legendary_repeated.contains(&action.id),
                "canUse":window.is_some() && ready && legendary_allowed(&legendary,action,&state)})
        }).collect();
        let spent_window = enc.legendary_window.as_ref().filter(|w| active && w.spent.contains(&participant));
        json!({"maximum":maximum,"remaining":maximum.saturating_sub(state.legendary_spent),
            "hasLair":legendary.lair_maximum.is_some(),"inLair":state.in_lair,
            "windowId":window.map(|w| w.id),"spentWindowId":spent_window.map(|w|w.id),"actions":actions})
    });
    Ok(Some(
        json!({"visit":active.then_some(enc.frontier),"recharge":recharge,"legendary":legendary}),
    ))
}

#[derive(Deserialize)]
#[serde(
    tag = "operation",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
enum Input {
    UseRecharge {
        action_id: String,
        visit: i32,
    },
    RollRecharge {
        action_id: String,
        visit: i32,
        face: u8,
    },
    UseLegendary {
        action_id: String,
        window_id: Uuid,
    },
    CorrectRecharge {
        action_id: String,
        ready: bool,
        reason: String,
    },
    CorrectLegendary {
        remaining: u8,
        reason: String,
        unlock_action_id: Option<String>,
        reopen_window_id: Option<Uuid>,
    },
    SetLair {
        in_lair: bool,
        reason: String,
    },
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CommandPayload {
    participant_id: Uuid,
    #[serde(flatten)]
    input: Input,
}

fn unavailable() -> Problem {
    Problem::conflict("L’uso non è disponibile in questa finestra del turno.")
}

pub(super) async fn apply(
    tx: &mut Tx<'_>,
    scope: &Scope<'_>,
    stored: &mut Stored,
    payload: Value,
) -> Result<Value> {
    let CommandPayload {
        participant_id,
        input,
    } = decode(payload)?;
    let index = stored
        .enc
        .participants
        .iter()
        .position(|p| uid(p, "id") == Some(participant_id))
        .ok_or_else(Problem::missing)?;
    let member = &stored.enc.participants[index];
    let profile = Profile::read(member)?.ok_or_else(Problem::missing)?;
    let mut state = State::read(member)?;
    let context = stored.context(scope);
    let detail = match input {
        Input::UseRecharge { action_id, visit } => {
            let action = profile
                .recharge
                .iter()
                .find(|action| action.id == action_id)
                .ok_or_else(Problem::missing)?;
            let entry = state.recharge.entry(action_id.clone()).or_default();
            if !stored.enc.active_visit()
                || stored.enc.frontier != visit
                || entry.used
                || !can_act(member)?
            {
                return Err(unavailable());
            }
            let name =
                label(&member["statBlock"], action.section.key(), action.index).map(str::to_owned);
            let own_turn = stored.enc.is_acting(participant_id);
            if let Some(pool) = action.section.pool() {
                rules::spell_payment(
                    tx,
                    &context,
                    &mut stored.enc.participants[index],
                    pool,
                    None,
                    true,
                )
                .await?;
            }
            entry.used = true;
            entry.used_visit = Some(visit);
            if own_turn {
                state.recharge_closed_visit = Some(visit);
            }
            json!({"operation":"useRecharge","actionId":action_id,"actionName":name,"visit":visit,"before":true,"after":false})
        }
        Input::RollRecharge {
            action_id,
            visit,
            face,
        } => {
            let action = profile
                .recharge
                .iter()
                .find(|action| action.id == action_id)
                .ok_or_else(Problem::missing)?;
            if !(1..=6).contains(&face) {
                return Err(Problem::bad(
                    "Inserisci il risultato fisico del d6, da 1 a 6.",
                ));
            }
            if stored.enc.frontier != visit
                || !state
                    .recharge
                    .get(&action_id)
                    .is_some_and(|entry| can_roll(&stored.enc, member, &state, entry))
            {
                return Err(unavailable());
            }
            let entry = state.recharge.entry(action_id.clone()).or_default();
            entry.used = face < action.minimum;
            entry.rolled_visit = Some(visit);
            entry.last_roll = Some(face);
            json!({"operation":"rollRecharge","actionId":action_id,"actionName":label(&member["statBlock"],action.section.key(),action.index),
                "visit":visit,"face":face,"minimum":action.minimum,"before":false,"after":!entry.used})
        }
        Input::UseLegendary {
            action_id,
            window_id,
        } => {
            let legendary = profile.legendary.as_ref().ok_or_else(Problem::missing)?;
            let action = legendary
                .actions
                .iter()
                .find(|action| action.id == action_id)
                .ok_or_else(Problem::missing)?;
            let window = legendary_window(&stored.enc, participant_id)
                .filter(|window| window.id == window_id)
                .ok_or_else(unavailable)?;
            if !can_act(member)? || !legendary_allowed(legendary, action, &state) {
                return Err(unavailable());
            }
            let maximum = legendary.maximum(state.in_lair);
            let before = maximum.saturating_sub(state.legendary_spent);
            state.legendary_spent += action.cost;
            if action.once_per_turn_cycle {
                state.legendary_repeated.insert(action_id.clone());
            }
            let detail = json!({"operation":"useLegendary","actionId":action_id,
                "actionName":label(&member["statBlock"],"legendaryActions",action.index),
                "windowId":window_id,"afterParticipantId":window.participant,"visit":stored.enc.frontier,
                "amount":action.cost,"before":before,"after":maximum-state.legendary_spent});
            stored
                .enc
                .legendary_window
                .as_mut()
                .ok_or_else(Problem::internal)?
                .spent
                .insert(participant_id);
            detail
        }
        Input::CorrectRecharge {
            action_id,
            ready,
            reason,
        } => {
            let action = profile
                .recharge
                .iter()
                .find(|action| action.id == action_id)
                .ok_or_else(Problem::missing)?;
            let reason = correction_reason(&reason)?;
            let entry = state.recharge.entry(action_id.clone()).or_default();
            let before = !entry.used;
            entry.used = !ready;
            if !ready && stored.enc.active_visit() {
                entry.used_visit = Some(stored.enc.frontier);
            }
            json!({"operation":"correctRecharge","actionId":action_id,
                "actionName":label(&member["statBlock"],action.section.key(),action.index),"reason":reason,"before":before,"after":ready})
        }
        Input::CorrectLegendary {
            remaining,
            reason,
            unlock_action_id,
            reopen_window_id,
        } => {
            let legendary = profile.legendary.as_ref().ok_or_else(Problem::missing)?;
            let reason = correction_reason(&reason)?;
            let maximum = legendary.maximum(state.in_lair);
            if remaining > maximum {
                return Err(Problem::bad("Il saldo supera il massimo della creatura."));
            }
            if let Some(action) = &unlock_action_id
                && !state.legendary_repeated.remove(action)
            {
                return Err(unavailable());
            }
            if let Some(id) = reopen_window_id {
                if !stored.enc.active_visit() {
                    return Err(unavailable());
                }
                let window = stored
                    .enc
                    .legendary_window
                    .as_mut()
                    .filter(|w| w.id == id)
                    .ok_or_else(unavailable)?;
                if !window.spent.remove(&participant_id) {
                    return Err(unavailable());
                }
            }
            let before = maximum.saturating_sub(state.legendary_spent);
            state.legendary_spent = maximum - remaining;
            json!({"operation":"correctLegendary","reason":reason,"before":before,"after":remaining,
                "unlockActionId":unlock_action_id,"reopenWindowId":reopen_window_id})
        }
        Input::SetLair { in_lair, reason } => {
            profile
                .legendary
                .as_ref()
                .and_then(|rule| rule.lair_maximum)
                .ok_or_else(Problem::missing)?;
            let reason = correction_reason(&reason)?;
            let before = state.in_lair;
            state.in_lair = in_lair;
            json!({"operation":"setLair","reason":reason,"before":before,"after":in_lair})
        }
    };
    state.store(&mut stored.enc.participants[index]);
    Ok(detail)
}

fn correction_reason(reason: &str) -> Result<&str> {
    let reason = reason.trim();
    if reason.is_empty() || reason.chars().count() > 500 {
        return Err(Problem::bad("Indica un motivo valido per la correzione."));
    }
    Ok(reason)
}
