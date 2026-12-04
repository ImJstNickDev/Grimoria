mod actions;
mod projection;
mod trace;

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

use super::expression::{Condition, ValueType};
use super::graph::{
    Assignment, AssignmentOperation, Choice, CompiledGraph, Operation, Prompt, PromptKind,
    PromptMode, Publish, Reveal, RevealMode, Roll, RollResolution, Scope, TimeoutPolicy,
    VoteVisibility, WaitFor,
};

const MAX_PARTICIPANTS: usize = 100;
const STEPS_PER_TICK: usize = 160;
const MAX_STEPS: u64 = 4096;
const MAX_EFFECTS: u64 = 512;
const MAX_RUN_MS: i64 = 30 * 24 * 60 * 60 * 1000;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MachineError {
    pub code: &'static str,
    pub message: &'static str,
}

impl std::fmt::Display for MachineError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.message)
    }
}

impl std::error::Error for MachineError {}

const FORBIDDEN: MachineError = MachineError {
    code: "forbidden",
    message: "Questa azione non è autorizzata per il partecipante.",
};
const STALE: MachineError = MachineError {
    code: "stale_activation",
    message: "Il blocco è cambiato. Aggiorna la vista.",
};
const INVALID: MachineError = MachineError {
    code: "invalid_action",
    message: "Il valore o l’azione non sono ammessi per questo blocco.",
};
const NOT_RUNNING: MachineError = MachineError {
    code: "run_not_active",
    message: "L’esecuzione non è attiva.",
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Actor {
    Staff,
    Player(Uuid),
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(
    tag = "action",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum Action {
    Respond {
        activation_id: String,
        value: Value,
    },
    Abstain {
        activation_id: String,
    },
    Decline {
        activation_id: String,
    },
    Correct {
        activation_id: String,
        participant_id: Uuid,
        value: Value,
    },
    Reveal {
        activation_id: String,
        participant_id: Option<Uuid>,
    },
    Continue {
        activation_id: String,
    },
    CancelInteraction {
        activation_id: String,
    },
    Close {
        activation_id: String,
        value: Option<Value>,
    },
    RollResult {
        activation_id: String,
        participant_id: Uuid,
        value: i32,
    },
    RollCancelled {
        activation_id: String,
        participant_id: Uuid,
    },
    SequenceResult {
        activation_id: String,
        participant_id: Option<Uuid>,
        value: SequenceResult,
    },
    Signal {
        value: String,
    },
    UpdateVariable {
        activation_id: String,
        value: VariableUpdate,
    },
    Pause,
    Resume,
    Cancel,
    Retry {
        activation_id: String,
    },
    Revoke {
        participant_id: Uuid,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VariableUpdate {
    variable: String,
    value: Value,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SequenceResult {
    Finished,
    Interrupted,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Effect {
    pub id: String,
    pub node_id: String,
    pub activation_id: String,
    pub recipients: Vec<Uuid>,
    pub kind: EffectKind,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum EffectKind {
    Publish {
        document: Option<Value>,
        document_id: Option<Uuid>,
        version_id: Option<Uuid>,
        forced: bool,
        persist: bool,
        reveal: Option<RevealPresentation>,
        wait_for_completion: bool,
    },
    Roll {
        roll_kind: String,
        title: String,
        description: String,
        stat: Option<String>,
        modifier: i32,
        advantage: String,
        dc: i32,
        dc_visibility: String,
        timeout_ms: Option<i64>,
    },
    EndProgram,
    GameAction {
        operation: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reward: Option<Box<crate::platform::game::inventory::InventoryReward>>,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RevealPresentation {
    pub kind: String,
    pub surface: String,
    pub animation: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub duration_ms: Option<i64>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Event {
    pub sequence: u64,
    pub kind: String,
    pub at_ms: i64,
    pub node_id: Option<String>,
    pub activation_id: Option<String>,
    pub participant_id: Option<Uuid>,
    pub value: Value,
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Status {
    Running,
    Paused,
    Completed,
    Cancelled,
    Failed,
}

impl Status {
    fn as_str(self) -> &'static str {
        match self {
            Self::Running => "running",
            Self::Paused => "paused",
            Self::Completed => "completed",
            Self::Cancelled => "cancelled",
            Self::Failed => "failed",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum PauseReason {
    Manual,
    AuthorizationRevoked,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Participant {
    variables: BTreeMap<String, Value>,
    reveals: Vec<RevealReceipt>,
    responses: Vec<ResponseReceipt>,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RevealReceipt {
    activation_id: String,
    title: String,
    revealed_at_ms: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    secret: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    publication_id: Option<Uuid>,
    #[serde(flatten)]
    presentation: RevealPresentation,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ResponseReceipt {
    activation_id: String,
    node_id: String,
    title: String,
    source: ReceiptSource,
    response: Option<Value>,
    corrected_response: Option<Value>,
    status: ResponseStatus,
    options: Vec<Choice>,
    aggregate: Option<BTreeMap<String, u64>>,
    responses: Option<BTreeMap<Uuid, Value>>,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
enum ReceiptSource {
    Prompt { kind: PromptKind },
    Roll { roll_id: Option<Uuid> },
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
enum ResponseStatus {
    Answered,
    Abstained,
    Declined,
    Unanswered,
    Cancelled,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Response {
    value: Option<Value>,
    status: ResponseStatus,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Path {
    participants: BTreeSet<Uuid>,
    node_id: String,
    activation_id: Option<String>,
    waiting: Waiting,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
enum Waiting {
    Ready,
    Prompt {
        prompt: Prompt,
        deadline_at_ms: Option<i64>,
        responses: BTreeMap<Uuid, Response>,
        resolution: Option<PromptDecision>,
    },
    Reveal {
        reveal: Reveal,
    },
    Roll {
        roll: Roll,
        roll_id: Option<Uuid>,
        deadline_at_ms: Option<i64>,
        total: Option<i32>,
    },
    Sequence {
        publication_id: Option<Uuid>,
        outcomes: BTreeMap<Uuid, SequenceResult>,
    },
    Effect {
        effect: Box<Effect>,
        after: EffectAfter,
        error: Option<EffectError>,
    },
    Duration {
        deadline_at_ms: i64,
    },
    Event {
        event: String,
    },
    Condition {
        condition: Condition,
        editable: Vec<EditableVariable>,
    },
    Dm,
    Sync,
    Ended,
}

#[derive(Clone, Serialize, Deserialize)]
struct EditableVariable {
    id: String,
    kind: ValueType,
    scope: Scope,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct EffectError {
    code: String,
    message: String,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
enum PromptDecision {
    Tie,
    InsufficientVotes,
    InsufficientParticipants,
    Timeout,
}

enum PromptClose {
    Manual(Option<Value>),
    Ready,
    Deadline,
    Cancelled,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
enum EffectAfter {
    Advance,
    Sequence,
    Reveal { reveal: Reveal },
    Roll { roll: Roll },
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct State {
    status: Status,
    clock_ms: i64,
    expires_at_ms: i64,
    paused_at_ms: Option<i64>,
    pause_reason: Option<PauseReason>,
    steps: u64,
    effect_count: u64,
    #[serde(default)]
    exhausted_slice: bool,
    next_id: u64,
    event_sequence: u64,
    paths: BTreeMap<u64, Path>,
    participants: BTreeMap<Uuid, Participant>,
    variables: BTreeMap<String, Value>,
    applied_effects: BTreeSet<String>,
    error: Option<Value>,
    #[serde(default)]
    trace: trace::Trace,
    #[serde(skip)]
    events: Vec<Event>,
}

impl State {
    pub fn start(
        graph: &CompiledGraph,
        recipients: Vec<Uuid>,
        now_ms: i64,
    ) -> Result<Self, MachineError> {
        let audience = BTreeSet::from_iter(recipients.iter().copied());
        if audience.is_empty()
            || audience.len() > MAX_PARTICIPANTS
            || audience.len() != recipients.len()
            || audience.iter().any(Uuid::is_nil)
        {
            return Err(MachineError {
                code: "invalid_audience",
                message: "Scegli da 1 a 100 partecipanti distinti.",
            });
        }
        let initials = |scope| {
            BTreeMap::from_iter(
                graph
                    .variables
                    .values()
                    .filter(|variable| variable.scope == scope)
                    .map(|variable| (variable.id.clone(), variable.initial.clone())),
            )
        };
        let player_variables = initials(Scope::Player);
        let mut state = Self {
            status: Status::Running,
            clock_ms: now_ms,
            expires_at_ms: now_ms.saturating_add(MAX_RUN_MS),
            paused_at_ms: None,
            pause_reason: None,
            steps: 0,
            effect_count: 0,
            exhausted_slice: false,
            next_id: 1,
            event_sequence: 0,
            paths: BTreeMap::from([(
                0,
                Path {
                    participants: audience.clone(),
                    node_id: graph.entry.clone(),
                    activation_id: None,
                    waiting: Waiting::Ready,
                },
            )]),
            participants: audience
                .into_iter()
                .map(|participant| {
                    (
                        participant,
                        Participant {
                            variables: player_variables.clone(),
                            reveals: Vec::new(),
                            responses: Vec::new(),
                        },
                    )
                })
                .collect(),
            variables: initials(Scope::Group),
            applied_effects: BTreeSet::new(),
            error: None,
            trace: trace::Trace::new(),
            events: Vec::new(),
        };
        state.record("started", None, None, json!({"participants":recipients}));
        state.tick(graph, now_ms);
        Ok(state)
    }

    pub fn status(&self) -> &'static str {
        self.status.as_str()
    }

    pub fn authority_suspended(&self) -> bool {
        self.status == Status::Paused
            && self.pause_reason == Some(PauseReason::AuthorizationRevoked)
    }

    pub fn suspend_authority(&mut self, now_ms: i64) {
        if !matches!(self.status, Status::Running | Status::Paused) || self.authority_suspended() {
            return;
        }
        self.clock_ms = self.clock_ms.max(now_ms);
        self.pause(PauseReason::AuthorizationRevoked);
    }

    fn pause(&mut self, reason: PauseReason) {
        if self.status == Status::Running {
            self.paused_at_ms = Some(self.clock_ms);
        }
        self.status = Status::Paused;
        self.pause_reason = Some(reason);
        self.record("paused", None, None, json!({"reason":reason}));
    }

    pub fn participants(&self) -> Vec<Uuid> {
        self.participants.keys().copied().collect()
    }

    pub fn tick(&mut self, graph: &CompiledGraph, now_ms: i64) {
        self.clock_ms = self.clock_ms.max(now_ms);
        if self.clock_ms >= self.expires_at_ms
            && matches!(self.status, Status::Running | Status::Paused)
        {
            self.terminal_error(
                "run_expired",
                "L’esecuzione ha raggiunto il limite di 30 giorni.",
                None,
            );
            return;
        }
        if self.status != Status::Running {
            return;
        }
        self.exhausted_slice = false;
        let mut allowance = STEPS_PER_TICK;
        while allowance != 0 {
            let active: Vec<u64> = self
                .paths
                .iter()
                .filter_map(|(&id, path)| (!matches!(path.waiting, Waiting::Ended)).then_some(id))
                .collect();
            if active.is_empty() {
                self.status = Status::Completed;
                self.record("completed", None, None, Value::Null);
                return;
            }
            let barrier = active.first().and_then(|id| {
                let node_id = &self.paths[id].node_id;
                active
                    .iter()
                    .all(|id| {
                        let path = &self.paths[id];
                        matches!(path.waiting, Waiting::Sync) && path.node_id == *node_id
                    })
                    .then_some(*id)
            });
            if let Some(first) = barrier {
                for other in active.iter().copied().filter(|&id| id != first) {
                    let path = self.paths.remove(&other).unwrap();
                    self.paths
                        .get_mut(&first)
                        .unwrap()
                        .participants
                        .extend(path.participants);
                }
                self.advance(graph, first, "next");
                allowance -= 1;
                continue;
            }
            let mut progressed = false;
            for id in active {
                if allowance == 0 {
                    break;
                }
                if self.step(graph, id) {
                    progressed = true;
                    allowance -= 1;
                }
                if self.status != Status::Running {
                    return;
                }
            }
            if !progressed {
                let blocked_sync = self
                    .paths
                    .values()
                    .filter(|path| !matches!(path.waiting, Waiting::Ended))
                    .all(|path| matches!(path.waiting, Waiting::Sync));
                if blocked_sync {
                    self.terminal_error(
                        "incompatible_sync",
                        "I percorsi attendono a punti di sincronizzazione diversi.",
                        None,
                    );
                }
                return;
            }
        }
        self.exhausted_slice = true;
    }

    fn step(&mut self, graph: &CompiledGraph, id: u64) -> bool {
        let now = self.clock_ms;
        let path = &self.paths[&id];
        let transition = match &path.waiting {
            Waiting::Ready => {
                self.enter(graph, id);
                return true;
            }
            Waiting::Duration { deadline_at_ms } if *deadline_at_ms <= now => "next",
            Waiting::Prompt {
                prompt,
                deadline_at_ms,
                responses,
                resolution: None,
            } => {
                if deadline_at_ms.is_some_and(|deadline| deadline <= now) {
                    self.finish_prompt(graph, id, PromptClose::Deadline);
                    return true;
                }
                if prompt.mode != PromptMode::Group {
                    return false;
                }
                let requested = prompt.quorum.unwrap_or(if prompt.condition.is_some() {
                    0
                } else {
                    path.participants.len()
                });
                if requested > path.participants.len() {
                    self.prompt_decision(id, PromptDecision::InsufficientParticipants);
                    return true;
                }
                if responses.len() < requested {
                    return false;
                }
                match prompt
                    .condition
                    .as_ref()
                    .map(|cond| self.condition_matches(graph, id, cond))
                {
                    Some(Ok(false)) => return false,
                    Some(Err(variable)) => {
                        self.missing_value(id, &variable);
                        return true;
                    }
                    _ => self.finish_prompt(graph, id, PromptClose::Ready),
                }
                return true;
            }
            Waiting::Sequence { outcomes, .. } if outcomes.len() == path.participants.len() => {
                self.finish_sequence(graph, id);
                return true;
            }
            Waiting::Roll {
                deadline_at_ms: Some(deadline),
                total: None,
                ..
            } if *deadline <= now => "timeout",
            Waiting::Condition { condition, .. } => {
                match self.condition_matches(graph, id, condition) {
                    Ok(true) => "next",
                    Ok(false) => return false,
                    Err(variable) => {
                        self.missing_value(id, &variable);
                        return true;
                    }
                }
            }
            _ => return false,
        };
        self.advance(graph, id, transition);
        true
    }

    fn enter(&mut self, graph: &CompiledGraph, id: u64) {
        if self.steps >= MAX_STEPS {
            self.terminal_error(
                "step_budget",
                "L’esecuzione ha raggiunto il limite di passaggi.",
                Some(id),
            );
            return;
        }
        let node_id = self.paths[&id].node_id.clone();
        let Some(node) = graph.nodes.get(&node_id) else {
            self.terminal_error(
                "missing_node",
                "Il nodo corrente non è presente nella versione in esecuzione.",
                Some(id),
            );
            return;
        };
        let individual = match &node.operation {
            Operation::Roll(_) => true,
            Operation::Prompt(prompt) => prompt.mode == PromptMode::Individual,
            Operation::Reveal(reveal) => reveal.mode == RevealMode::Player,
            Operation::Branch(condition) | Operation::Wait(WaitFor::Condition(condition)) => {
                condition.uses_player(&graph.variables)
            }
            _ => false,
        };
        // Split before counting the activation. Each resulting path consumes its own budget.
        if individual {
            self.split(id);
        }
        self.steps += 1;
        let activation = format!("a{}", self.allocate_id());
        self.paths.get_mut(&id).unwrap().activation_id = Some(activation);
        self.record("entered", Some(id), None, Value::Null);
        let waiting = match &node.operation {
            Operation::Publish(publish) => {
                let after = if publish.wait_for_completion {
                    EffectAfter::Sequence
                } else {
                    EffectAfter::Advance
                };
                self.publish(id, publish.clone(), None, after);
                return;
            }
            Operation::Reveal(reveal) if reveal.mode == RevealMode::Immediate => {
                self.publish_reveal(id, reveal.clone());
                return;
            }
            Operation::Reveal(reveal) => Waiting::Reveal {
                reveal: reveal.clone(),
            },
            Operation::Prompt(prompt) => Waiting::Prompt {
                prompt: prompt.clone(),
                deadline_at_ms: prompt
                    .timeout_ms
                    .map(|duration| self.clock_ms.saturating_add(duration)),
                responses: BTreeMap::new(),
                resolution: None,
            },
            Operation::Roll(roll) => {
                self.effect(
                    id,
                    "roll",
                    EffectKind::Roll {
                        roll_kind: roll.roll_kind.clone(),
                        title: roll.title.clone(),
                        description: roll.description.clone(),
                        stat: roll.stat.clone(),
                        modifier: roll.modifier,
                        advantage: roll.advantage.clone(),
                        dc: roll.dc,
                        dc_visibility: roll.dc_visibility.clone(),
                        timeout_ms: roll.timeout_ms,
                    },
                    EffectAfter::Roll { roll: roll.clone() },
                );
                return;
            }
            Operation::Set(set) => {
                if self.apply_assignment(graph, id, set) {
                    self.advance(graph, id, "next");
                }
                return;
            }
            Operation::Audience(members) => {
                let (chosen, others): (BTreeSet<_>, BTreeSet<_>) = self.paths[&id]
                    .participants
                    .iter()
                    .copied()
                    .partition(|p| members.contains(p));
                if chosen.is_empty() || others.is_empty() {
                    self.advance(graph, id, if chosen.is_empty() { "no" } else { "yes" });
                } else {
                    let other = self.allocate_id();
                    let mut path = self.paths[&id].clone();
                    path.participants = others;
                    path.activation_id = Some(format!("a{other}"));
                    self.paths.insert(other, path);
                    self.paths.get_mut(&id).unwrap().participants = chosen;
                    self.advance(graph, id, "yes");
                    self.advance(graph, other, "no");
                }
                return;
            }
            Operation::Branch(condition) => {
                match self.condition_matches(graph, id, condition) {
                    Ok(result) => self.advance(graph, id, if result { "yes" } else { "no" }),
                    Err(variable) => self.missing_value(id, &variable),
                }
                return;
            }
            Operation::Wait(WaitFor::Duration(duration)) => Waiting::Duration {
                deadline_at_ms: self.clock_ms.saturating_add(*duration),
            },
            Operation::Wait(WaitFor::Event(event)) => Waiting::Event {
                event: event.clone(),
            },
            Operation::Wait(WaitFor::Condition(condition)) => Waiting::Condition {
                condition: condition.clone(),
                editable: graph
                    .variables
                    .values()
                    .filter(|variable| {
                        variable.kind.can_edit_wait() && condition.uses_variable(&variable.id)
                    })
                    .map(|variable| EditableVariable {
                        id: variable.id.clone(),
                        kind: variable.kind,
                        scope: variable.scope,
                    })
                    .collect(),
            },
            Operation::Wait(WaitFor::Dm) => Waiting::Dm,
            Operation::Sync => Waiting::Sync,
            Operation::EndProgram => {
                self.effect(
                    id,
                    "endProgram",
                    EffectKind::EndProgram,
                    EffectAfter::Advance,
                );
                return;
            }
            Operation::GameAction(action) => {
                self.effect(
                    id,
                    "gameAction",
                    EffectKind::GameAction {
                        operation: action.operation.clone(),
                        reward: action.reward.clone(),
                    },
                    EffectAfter::Advance,
                );
                return;
            }
            Operation::End => {
                self.trace.record(&self.paths[&id], None);
                Waiting::Ended
            }
        };
        self.paths.get_mut(&id).unwrap().waiting = waiting;
    }

    fn split(&mut self, id: u64) {
        let path = self.paths.get_mut(&id).unwrap();
        if path.participants.len() <= 1 {
            return;
        }
        let first = *path.participants.first().expect("there is a participant");
        let others = path.participants.split_off(&first);
        path.participants.insert(first);
        let node_id = path.node_id.clone();
        for participant in others
            .into_iter()
            .filter(|participant| *participant != first)
        {
            let new = self.allocate_id();
            self.paths.insert(
                new,
                Path {
                    participants: BTreeSet::from([participant]),
                    node_id: node_id.clone(),
                    activation_id: None,
                    waiting: Waiting::Ready,
                },
            );
        }
    }

    fn allocate_id(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    fn advance(&mut self, graph: &CompiledGraph, id: u64, port: &str) {
        let path = &self.paths[&id];
        let Some(node) = graph.nodes.get(&path.node_id) else {
            self.terminal_error(
                "missing_node",
                "Il nodo corrente non è presente nella versione in esecuzione.",
                Some(id),
            );
            return;
        };
        let target = node.ports.get_key_value(port).or_else(|| {
            if matches!(port, "timeout" | "cancelled")
                && matches!(node.operation, Operation::Roll(_))
            {
                node.ports
                    .get_key_value("timeout")
                    .or_else(|| node.ports.get_key_value("failure"))
            } else if matches!(port, "timeout" | "abstained" | "declined" | "cancelled")
                || port.starts_with("option:")
            {
                node.ports.get_key_value("next")
            } else {
                None
            }
        });
        let Some((actual_port, target)) = target else {
            self.terminal_error(
                "missing_port",
                "L’uscita del blocco non è collegata.",
                Some(id),
            );
            return;
        };
        self.trace.record(path, Some((actual_port, target)));
        self.record(
            "advanced",
            Some(id),
            None,
            json!({"port":port, "target":target}),
        );
        let path = self.paths.get_mut(&id).unwrap();
        path.node_id = target.clone();
        path.activation_id = None;
        path.waiting = Waiting::Ready;
    }

    fn assign(&mut self, graph: &CompiledGraph, id: u64, variable: &str, value: &Value) {
        match graph.variables[variable].scope {
            Scope::Group => {
                self.variables.insert(variable.into(), value.clone());
            }
            Scope::Player => {
                for participant in &self.paths[&id].participants {
                    self.participants
                        .get_mut(participant)
                        .unwrap()
                        .variables
                        .insert(variable.into(), value.clone());
                }
            }
        }
    }

    fn apply_assignment(&mut self, graph: &CompiledGraph, id: u64, set: &Assignment) -> bool {
        if set.operation == AssignmentOperation::Assign {
            self.assign(graph, id, &set.variable, &set.value);
            return true;
        }
        let kind = graph.variables[&set.variable].kind;
        let variable = &set.variable;
        // Evaluate all targets before updating any so a failed group operation is atomic.
        let targets = match graph.variables[variable].scope {
            Scope::Group => vec![(None, self.variables.get(variable))],
            Scope::Player => self.paths[&id]
                .participants
                .iter()
                .map(|participant| {
                    (
                        Some(*participant),
                        self.participants[participant].variables.get(variable),
                    )
                })
                .collect(),
        };
        let mut updates = Vec::new();
        for (recipient, current) in targets {
            let Some(current) = current.filter(|value| !value.is_null()) else {
                self.missing_value(id, variable);
                return false;
            };
            let value = match kind {
                ValueType::Integer => {
                    let left = current.as_i64().expect("typed integer state");
                    let right = set.value.as_i64().expect("typed integer parameter");
                    json!(if set.operation == AssignmentOperation::Increment {
                        left + right
                    } else {
                        left - right
                    })
                }
                _ => {
                    let left = current.as_f64().expect("typed numeric state");
                    let right = set.value.as_f64().expect("typed numeric parameter");
                    json!(if set.operation == AssignmentOperation::Increment {
                        left + right
                    } else {
                        left - right
                    })
                }
            };
            if !kind.accepts(&value) {
                self.terminal_error(
                    "numeric_limit",
                    "L’operazione supera il limite della variabile numerica.",
                    Some(id),
                );
                return false;
            }
            updates.push((recipient, value));
        }
        for (recipient, value) in updates {
            if let Some(recipient) = recipient {
                self.participants
                    .get_mut(&recipient)
                    .unwrap()
                    .variables
                    .insert(variable.clone(), value);
            } else {
                self.variables.insert(variable.clone(), value);
            }
        }
        true
    }

    fn condition_matches(
        &self,
        graph: &CompiledGraph,
        id: u64,
        condition: &Condition,
    ) -> Result<bool, String> {
        condition.evaluate(&|variable| match graph.variables[variable].scope {
            Scope::Group => self.variables.get(variable),
            Scope::Player => self.paths[&id]
                .participants
                .first()
                .and_then(|participant| self.participants[participant].variables.get(variable)),
        })
    }

    fn missing_value(&mut self, id: u64, variable: &str) {
        self.terminal_error(
            "missing_value",
            &format!("La variabile {variable} non ha ancora un valore."),
            Some(id),
        );
    }

    fn publish(
        &mut self,
        id: u64,
        p: Publish,
        reveal: Option<RevealPresentation>,
        after: EffectAfter,
    ) {
        self.effect(
            id,
            "publish",
            EffectKind::Publish {
                document: p.document,
                document_id: p.document_id,
                version_id: p.version_id,
                forced: p.forced,
                persist: p.persist,
                reveal,
                wait_for_completion: p.wait_for_completion,
            },
            after,
        );
    }

    fn publish_reveal(&mut self, id: u64, reveal: Reveal) {
        let document = reveal
            .secret
            .as_ref()
            .map(|secret| json!({"title":reveal.title,"kind":"text","markdown":secret}));
        let presentation = RevealPresentation {
            kind: reveal.kind.clone(),
            surface: reveal.surface.clone(),
            animation: reveal.animation.clone(),
            duration_ms: reveal.duration_ms,
        };
        let publish = Publish {
            document,
            document_id: reveal.document_id,
            version_id: reveal.version_id,
            forced: false,
            persist: reveal.persist,
            wait_for_completion: false,
        };
        self.publish(
            id,
            publish,
            Some(presentation),
            EffectAfter::Reveal { reveal },
        );
    }

    fn effect(&mut self, id: u64, name: &str, kind: EffectKind, after: EffectAfter) {
        if self.effect_count >= MAX_EFFECTS {
            self.terminal_error(
                "effect_budget",
                "L’esecuzione ha raggiunto il limite di richieste e conseguenze.",
                Some(id),
            );
            return;
        }
        self.effect_count += 1;
        let path = self.paths.get_mut(&id).unwrap();
        let activation_id = path
            .activation_id
            .clone()
            .expect("effect activation was allocated");
        let effect = Effect {
            id: format!("{activation_id}:{name}"),
            node_id: path.node_id.clone(),
            activation_id,
            recipients: path.participants.iter().copied().collect(),
            kind,
        };
        path.waiting = Waiting::Effect {
            effect: Box::new(effect),
            after,
            error: None,
        };
    }

    pub fn conflicted_recipients(&self, activation: Option<&str>) -> Vec<Uuid> {
        self.paths
            .values()
            .filter_map(|path| match &path.waiting {
                Waiting::Effect {
                    effect,
                    error: Some(error),
                    ..
                } if error.code == "program_conflict"
                    && activation.is_none_or(|id| id == effect.activation_id) =>
                {
                    Some(path.participants.iter().copied())
                }
                _ => None,
            })
            .flatten()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect()
    }

    pub fn pending_effects(&self) -> Vec<Effect> {
        if self.status != Status::Running {
            return Vec::new();
        }
        self.paths
            .values()
            .filter_map(|path| match &path.waiting {
                Waiting::Effect {
                    effect,
                    error: None,
                    ..
                } => Some(effect.as_ref().clone()),
                _ => None,
            })
            .collect()
    }

    pub fn acknowledge_with_result(
        &mut self,
        graph: &CompiledGraph,
        effect_id: &str,
        now_ms: i64,
        domain_id: Option<Uuid>,
    ) -> Result<(), MachineError> {
        if self.applied_effects.contains(effect_id) {
            return Ok(());
        }
        if self.status != Status::Running {
            return Err(NOT_RUNNING);
        }
        let id = self.effect_path(effect_id)?;
        let Waiting::Effect {
            after, error: None, ..
        } = &self.paths[&id].waiting
        else {
            return Err(STALE);
        };
        let after = after.clone();
        self.clock_ms = self.clock_ms.max(now_ms);
        self.applied_effects.insert(effect_id.to_owned());
        self.record(
            "effectApplied",
            Some(id),
            None,
            json!({"effectId":effect_id,"domainId":domain_id}),
        );
        match after {
            EffectAfter::Advance => self.advance(graph, id, "next"),
            EffectAfter::Sequence => {
                self.paths.get_mut(&id).unwrap().waiting = Waiting::Sequence {
                    publication_id: domain_id,
                    outcomes: BTreeMap::new(),
                }
            }
            EffectAfter::Roll { roll } => {
                let deadline_at_ms = roll
                    .timeout_ms
                    .map(|duration| self.clock_ms.saturating_add(duration));
                self.paths.get_mut(&id).unwrap().waiting = Waiting::Roll {
                    roll,
                    roll_id: domain_id,
                    deadline_at_ms,
                    total: None,
                };
            }
            EffectAfter::Reveal { reveal } => {
                let path = &self.paths[&id];
                let receipt = RevealReceipt {
                    activation_id: path
                        .activation_id
                        .clone()
                        .expect("active reveal had an activation"),
                    title: reveal.title,
                    revealed_at_ms: self.clock_ms,
                    secret: reveal.secret,
                    publication_id: domain_id,
                    presentation: RevealPresentation {
                        kind: reveal.kind,
                        surface: reveal.surface,
                        animation: reveal.animation,
                        duration_ms: reveal.duration_ms,
                    },
                };
                for recipient in &path.participants {
                    self.participants
                        .get_mut(recipient)
                        .unwrap()
                        .reveals
                        .push(receipt.clone());
                }
                self.record(
                    "revealed",
                    Some(id),
                    None,
                    json!({"recipients":path.participants}),
                );
                self.advance(graph, id, "next");
            }
        }
        self.tick(graph, now_ms);
        Ok(())
    }

    pub fn fail_effect_with_code(
        &mut self,
        effect_id: &str,
        code: &str,
        message: &str,
    ) -> Result<(), MachineError> {
        let id = self.effect_path(effect_id)?;
        let failure = EffectError {
            code: code.chars().take(64).collect(),
            message: message.chars().take(500).collect(),
        };
        self.record(
            "effectFailed",
            Some(id),
            None,
            json!({"effectId":effect_id,"error":failure}),
        );
        let Waiting::Effect { error, .. } = &mut self.paths.get_mut(&id).unwrap().waiting else {
            return Err(STALE);
        };
        *error = Some(failure);
        Ok(())
    }

    fn effect_path(&self, effect_id: &str) -> Result<u64, MachineError> {
        self.paths
            .iter()
            .find_map(|(&id, path)| match &path.waiting {
                Waiting::Effect { effect, .. } if effect.id == effect_id => Some(id),
                _ => None,
            })
            .ok_or(STALE)
    }

    pub fn next_wake_ms(&self) -> Option<i64> {
        if self.status == Status::Paused {
            return Some(self.expires_at_ms);
        }
        if self.status != Status::Running {
            return None;
        }
        if self.exhausted_slice {
            return Some(self.clock_ms);
        }
        self.paths
            .values()
            .filter_map(|path| match &path.waiting {
                Waiting::Ready => Some(self.clock_ms),
                Waiting::Duration { deadline_at_ms } => Some(*deadline_at_ms),
                Waiting::Prompt { deadline_at_ms, .. } | Waiting::Roll { deadline_at_ms, .. } => {
                    *deadline_at_ms
                }
                _ => None,
            })
            .chain([self.expires_at_ms])
            .min()
    }

    pub fn take_events(&mut self) -> Vec<Event> {
        std::mem::take(&mut self.events)
    }

    fn record(&mut self, kind: &str, path: Option<u64>, participant: Option<Uuid>, value: Value) {
        self.event_sequence += 1;
        let path = path.and_then(|id| self.paths.get(&id));
        self.events.push(Event {
            sequence: self.event_sequence,
            kind: kind.to_owned(),
            at_ms: self.clock_ms,
            node_id: path.map(|path| path.node_id.clone()),
            activation_id: path.and_then(|path| path.activation_id.clone()),
            participant_id: participant,
            value,
        });
    }

    fn terminal_error(&mut self, code: &str, message: &str, path: Option<u64>) {
        self.status = Status::Failed;
        self.paused_at_ms = None;
        self.pause_reason = None;
        let error = json!({"code":code,"message":message});
        self.error = Some(error.clone());
        self.record("failed", path, None, error);
    }
}
