use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    sync::LazyLock,
};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use uuid::Uuid;

use super::super::super::content::{Content, Kind, Reference as ContentReference};
use super::expression::{Condition, ValueType};
use crate::platform::narrative::valid_id;

const REGISTRY_JSON: &str =
    include_str!("../../../../../../../contracts/narrative/registry.v1.json");
const MAX_NODES: usize = 180;
const MAX_EDGES: usize = 720;
const MAX_VARIABLES: usize = 64;
const MAX_BYTES: usize = 256 * 1024;

static REGISTRY: LazyLock<Registry> = LazyLock::new(|| {
    serde_json::from_str(REGISTRY_JSON).expect("valid built-in narrative registry")
});

pub fn registry() -> Value {
    serde_json::from_str(REGISTRY_JSON).expect("valid built-in narrative registry")
}

#[derive(Deserialize)]
struct Registry {
    version: u16,
    primitives: Vec<Primitive>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Primitive {
    id: String,
    version: u16,
    parameters: Vec<Parameter>,
    ports: Vec<Named>,
    dynamic_ports: Option<DynamicPorts>,
    #[serde(default)]
    conditional_ports: Vec<ConditionalPort>,
    #[serde(default)]
    optional_ports: Vec<String>,
}

#[derive(Deserialize)]
struct Named {
    id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Parameter {
    id: String,
    #[serde(rename = "type")]
    kind: ParameterKind,
    #[serde(default)]
    required: bool,
    #[serde(default)]
    values: Vec<Named>,
    default: Option<Value>,
    minimum: Option<i64>,
    maximum: Option<i64>,
    max_length: Option<usize>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct DynamicPorts {
    parameter: String,
    prefix: String,
    when: BTreeMap<String, Vec<Value>>,
}

#[derive(Deserialize)]
struct ConditionalPort {
    id: String,
    parameter: String,
    equals: Option<Value>,
    required: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
enum ParameterKind {
    Text,
    Markdown,
    Enum,
    Variable,
    Integer,
    Boolean,
    Options,
    Condition,
    Value,
    Uuid,
    Document,
    Characters,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Diagnostic {
    pub code: &'static str,
    pub severity: &'static str,
    pub node_id: Option<String>,
    pub field: Option<String>,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Reference {
    pub node_id: String,
    pub kind: ReferenceKind,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum ReferenceKind {
    Document {
        document_id: Uuid,
        version_id: Uuid,
    },
    Asset {
        asset_id: Uuid,
    },
    Compendium {
        entry_id: String,
        release_id: Uuid,
        revision: i32,
    },
    Publication {
        publication_id: Uuid,
    },
}

impl ReferenceKind {
    pub(super) fn parse(value: &Value) -> Option<Self> {
        let reference: Self = serde_json::from_value(value.clone()).ok()?;
        let valid = match &reference {
            Self::Document {
                document_id,
                version_id,
            } => !document_id.is_nil() && !version_id.is_nil(),
            Self::Asset { asset_id } => !asset_id.is_nil(),
            Self::Compendium {
                entry_id,
                release_id,
                revision,
            } => {
                !entry_id.is_empty()
                    && entry_id.len() <= 220
                    && !entry_id.contains('\0')
                    && !release_id.is_nil()
                    && *revision > 0
            }
            Self::Publication { publication_id } => !publication_id.is_nil(),
        };
        valid.then_some(reference)
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Graph {
    version: u16,
    registry_version: u16,
    entry: String,
    nodes: Vec<Node>,
    edges: Vec<Edge>,
    variables: Vec<Variable>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Node {
    id: String,
    op: String,
    version: u16,
    params: Map<String, Value>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Edge {
    from: String,
    port: String,
    to: String,
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Variable {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: ValueType,
    pub scope: Scope,
    #[serde(default)]
    pub initial: Value,
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum Scope {
    #[serde(alias = "instance")]
    Group,
    Player,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Publish {
    pub document: Option<Value>,
    pub document_id: Option<Uuid>,
    pub version_id: Option<Uuid>,
    pub forced: bool,
    pub persist: bool,
    pub wait_for_completion: bool,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Reveal {
    pub title: String,
    #[serde(default)]
    pub description: String,
    pub mode: RevealMode,
    pub kind: String,
    pub secret: Option<String>,
    pub document_id: Option<Uuid>,
    pub version_id: Option<Uuid>,
    pub surface: String,
    pub animation: String,
    pub duration_ms: Option<i64>,
    pub persist: bool,
}

#[derive(Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum RevealMode {
    Player,
    Dm,
    Immediate,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Prompt {
    pub title: String,
    #[serde(default)]
    pub description: String,
    pub kind: PromptKind,
    #[serde(default)]
    pub options: Vec<Choice>,
    pub mode: PromptMode,
    pub editable: bool,
    pub allow_abstain: bool,
    pub allow_decline: bool,
    pub visibility: VoteVisibility,
    pub timeout_ms: Option<i64>,
    pub timeout_policy: TimeoutPolicy,
    pub default_option: Option<String>,
    pub quorum: Option<usize>,
    pub min_votes: Option<usize>,
    pub min_selections: Option<usize>,
    pub max_selections: Option<usize>,
    pub condition: Option<Condition>,
    pub variable: Option<String>,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Choice {
    pub id: String,
    pub label: String,
}

#[derive(Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum PromptKind {
    Text,
    Number,
    Confirm,
    Choice,
    Multiple,
    Vote,
}

impl PromptKind {
    fn value_type(self) -> ValueType {
        match self {
            Self::Text => ValueType::Text,
            Self::Choice | Self::Vote => ValueType::Choice,
            Self::Number => ValueType::Number,
            Self::Confirm => ValueType::Boolean,
            Self::Multiple => ValueType::ChoiceSet,
        }
    }

    fn accepts_options(self) -> bool {
        matches!(self, Self::Choice | Self::Multiple | Self::Vote)
    }

    pub fn chooses_single(self) -> bool {
        matches!(self, Self::Choice | Self::Vote)
    }
}

impl Prompt {
    pub fn accepts(&self, value: &Value) -> bool {
        if !self.kind.value_type().accepts(value) {
            return false;
        }
        let option = |id: &Value| {
            id.as_str()
                .is_some_and(|id| self.options.iter().any(|option| option.id == id))
        };
        match self.kind {
            PromptKind::Choice | PromptKind::Vote => option(value),
            PromptKind::Multiple => value.as_array().is_some_and(|ids| {
                ids.len() >= self.min_selections.unwrap_or(1)
                    && ids.len() <= self.max_selections.unwrap_or(self.options.len())
                    && ids.iter().all(option)
            }),
            PromptKind::Confirm => value.as_bool() == Some(true),
            PromptKind::Text => value.as_str().is_some_and(|value| !value.trim().is_empty()),
            PromptKind::Number => true,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum PromptMode {
    Individual,
    Group,
    Dm,
    Timed,
}

#[derive(Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum TimeoutPolicy {
    Dm,
    Received,
    Default,
    Cancel,
}

#[derive(Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum VoteVisibility {
    Private,
    Aggregate,
    Individual,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Roll {
    pub title: String,
    #[serde(default)]
    pub description: String,
    pub roll_kind: String,
    pub stat: Option<String>,
    pub modifier: i32,
    pub advantage: String,
    pub dc: i32,
    pub dc_visibility: String,
    pub resolution: RollResolution,
    pub timeout_ms: Option<i64>,
    pub variable: Option<String>,
}

#[derive(Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum RollResolution {
    Automatic,
    Dm,
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Assignment {
    pub variable: String,
    pub value: Value,
    pub operation: AssignmentOperation,
}

#[derive(Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum AssignmentOperation {
    Assign,
    Increment,
    Decrement,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Branch {
    condition: Condition,
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct WaitInput {
    kind: String,
    duration_ms: Option<i64>,
    event: Option<String>,
    condition: Option<Condition>,
}

#[derive(Clone)]
pub(super) enum WaitFor {
    Duration(i64),
    Event(String),
    Condition(Condition),
    Dm,
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct GameAction {
    pub operation: String,
    pub reward: Option<Box<crate::platform::game::inventory::InventoryReward>>,
}

#[derive(Clone)]
pub(super) enum Operation {
    Publish(Publish),
    Reveal(Reveal),
    Prompt(Prompt),
    Roll(Roll),
    Set(Assignment),
    Branch(Condition),
    Audience(BTreeSet<Uuid>),
    Wait(WaitFor),
    Sync,
    EndProgram,
    GameAction(GameAction),
    End,
}

pub(super) struct CompiledNode {
    pub operation: Operation,
    pub ports: BTreeMap<String, String>,
}

pub struct CompiledGraph {
    pub(super) entry: String,
    pub(super) nodes: BTreeMap<String, CompiledNode>,
    pub(super) variables: BTreeMap<String, Variable>,
    references: Vec<Reference>,
    warnings: Vec<Diagnostic>,
}

impl CompiledGraph {
    /// A draft may have authoring diagnostics. Only a compiled graph can start a run.
    pub fn compile(raw: Value) -> Result<Self, Vec<Diagnostic>> {
        if raw.to_string().len() > MAX_BYTES {
            return Err(vec![issue(
                "graph_limit",
                None,
                None,
                "Il grafo supera la dimensione consentita.",
            )]);
        }
        let mut graph: Graph = serde_json::from_value(raw).map_err(|error| {
            vec![issue(
                "invalid_graph",
                None,
                None,
                format!("Formato del grafo non valido. {error}"),
            )]
        })?;
        if graph.version != 1 || graph.registry_version != REGISTRY.version {
            return Err(vec![issue(
                "unsupported_version",
                None,
                None,
                "Versione del grafo o del registro non supportata.",
            )]);
        }
        if graph.nodes.len() > MAX_NODES
            || graph.edges.len() > MAX_EDGES
            || graph.variables.len() > MAX_VARIABLES
        {
            return Err(vec![issue(
                "graph_limit",
                None,
                None,
                "Il grafo supera il limite di nodi, collegamenti o variabili.",
            )]);
        }
        let mut issues = Vec::new();
        let mut variables = BTreeMap::new();
        for variable in graph.variables {
            if !valid_id(&variable.id)
                || (!variable.initial.is_null() && !variable.kind.accepts(&variable.initial))
                || variables.contains_key(&variable.id)
            {
                issues.push(issue(
                    "invalid_variable",
                    None,
                    Some(&variable.id),
                    "Identificativo o valore iniziale della variabile non valido o duplicato.",
                ));
            } else {
                variables.insert(variable.id.clone(), variable);
            }
        }

        let mut nodes = BTreeMap::new();
        let mut ports = BTreeMap::new();
        let mut references: Vec<_> = variables
            .values()
            .filter(|variable| variable.kind == ValueType::Reference)
            .filter_map(|variable| ReferenceKind::parse(&variable.initial))
            .map(|kind| Reference {
                node_id: graph.entry.clone(),
                kind,
            })
            .collect();
        let mut node_ids = BTreeSet::new();
        for node in &mut graph.nodes {
            if !valid_id(&node.id) || !node_ids.insert(node.id.clone()) {
                issues.push(issue(
                    "invalid_node",
                    Some(&node.id),
                    None,
                    "Identificativo del nodo non valido o duplicato.",
                ));
                continue;
            }
            let Some(primitive) = REGISTRY
                .primitives
                .iter()
                .find(|p| p.id == node.op && p.version == node.version)
            else {
                issues.push(issue(
                    "unknown_primitive",
                    Some(&node.id),
                    None,
                    "Blocco o versione del blocco non supportati.",
                ));
                continue;
            };
            for parameter in &primitive.parameters {
                if let Some(default) = &parameter.default {
                    node.params
                        .entry(parameter.id.clone())
                        .or_insert_with(|| default.clone());
                }
            }
            ports.insert(node.id.clone(), primitive.ports(&node.params));
            if let Some(operation) =
                compile_node(node, primitive, &variables, &mut references, &mut issues)
            {
                nodes.insert(
                    node.id.clone(),
                    CompiledNode {
                        operation,
                        ports: BTreeMap::new(),
                    },
                );
            }
        }
        if !node_ids.contains(&graph.entry) {
            issues.push(issue(
                "missing_entry",
                None,
                Some("entry"),
                "Scegli un nodo iniziale esistente.",
            ));
        }

        let mut used_ports = BTreeSet::new();
        for edge in graph.edges {
            let valid_port = ports
                .get(&edge.from)
                .is_some_and(|ports| ports.allowed.contains(&edge.port));
            if !valid_port
                || !node_ids.contains(&edge.to)
                || !used_ports.insert((edge.from.clone(), edge.port.clone()))
            {
                issues.push(issue(
                    "invalid_port",
                    Some(&edge.from),
                    Some(&edge.port),
                    "Collegamento non valido, duplicato o con destinazione assente.",
                ));
                continue;
            }
            if let Some(node) = nodes.get_mut(&edge.from) {
                node.ports.insert(edge.port, edge.to);
            }
        }
        for (id, info) in &ports {
            for port in &info.required {
                if !used_ports.contains(&(id.clone(), port.clone())) {
                    issues.push(issue(
                        "missing_port",
                        Some(id),
                        Some(port),
                        "Collega questa uscita prima di avviare.",
                    ));
                }
            }
        }
        if issues.is_empty() {
            validate_flow(&graph.entry, &nodes, &variables, &mut issues);
        }
        if issues.is_empty() {
            references.sort();
            references.dedup();
            let warnings = timeout_warnings(&nodes);
            Ok(Self {
                entry: graph.entry,
                nodes,
                variables,
                references,
                warnings,
            })
        } else {
            Err(issues)
        }
    }

    pub fn material_rewards(
        &self,
    ) -> impl Iterator<Item = (&str, &crate::platform::game::inventory::InventoryReward)> {
        self.nodes.iter().filter_map(|(id, node)| {
            if let Operation::GameAction(action) = &node.operation {
                action.reward.as_deref().map(|reward| (id.as_str(), reward))
            } else {
                None
            }
        })
    }

    pub fn references(&self) -> Vec<Reference> {
        self.references.clone()
    }

    pub fn audience_filters(&self) -> impl Iterator<Item = (&str, &BTreeSet<Uuid>)> {
        self.nodes
            .iter()
            .filter_map(|(id, node)| match &node.operation {
                Operation::Audience(members) => Some((id.as_str(), members)),
                _ => None,
            })
    }

    pub fn simulation_participants(&self, count: usize) -> Vec<Uuid> {
        // Stand-ins for configured characters use their identifier only inside the private simulation.
        // Leave a virtual participant outside all selections so the alternative route can be tried.
        let mut sample: BTreeSet<_> = self
            .audience_filters()
            .filter_map(|(_, members)| members.first().copied())
            .take(if count > 1 { count - 1 } else { 1 })
            .collect();
        while sample.len() < count {
            sample.insert(Uuid::new_v4());
        }
        sample.into_iter().collect()
    }

    pub fn warnings(&self) -> &[Diagnostic] {
        &self.warnings
    }

    pub fn inline_publications(&self) -> impl Iterator<Item = (&str, &Value)> {
        self.nodes
            .iter()
            .filter_map(|(id, node)| match &node.operation {
                Operation::Publish(Publish {
                    document: Some(document),
                    ..
                }) => Some((id.as_str(), document)),
                _ => None,
            })
    }
}

fn issue(
    code: &'static str,
    node: Option<&str>,
    field: Option<&str>,
    message: impl Into<String>,
) -> Diagnostic {
    Diagnostic {
        code,
        severity: "error",
        node_id: node.map(str::to_owned),
        field: field.map(str::to_owned),
        message: message.into(),
    }
}

fn text(value: &Value, max: usize, allow_empty: bool) -> bool {
    value.as_str().is_some_and(|value| {
        value.len() <= max && !value.contains('\0') && (allow_empty || !value.trim().is_empty())
    })
}

struct Ports {
    allowed: BTreeSet<String>,
    required: BTreeSet<String>,
}

impl Primitive {
    fn ports(&self, params: &Map<String, Value>) -> Ports {
        let mut required: BTreeSet<_> = self.ports.iter().map(|port| port.id.clone()).collect();
        let mut allowed = required.clone();
        for optional in &self.optional_ports {
            required.remove(optional);
        }
        for conditional in &self.conditional_ports {
            let active = params.get(&conditional.parameter).is_some_and(|value| {
                conditional
                    .equals
                    .as_ref()
                    .is_none_or(|expected| expected == value)
            });
            if !active {
                allowed.remove(&conditional.id);
            }
            if !active || !conditional.required {
                required.remove(&conditional.id);
            }
        }
        if let Some(dynamic) = &self.dynamic_ports
            && dynamic.when.iter().all(|(param, values)| {
                params
                    .get(param)
                    .is_some_and(|value| values.contains(value))
            })
            && let Some(options) = params.get(&dynamic.parameter).and_then(Value::as_array)
        {
            for option in options {
                if let Some(id) = option
                    .get("id")
                    .and_then(Value::as_str)
                    .filter(|id| valid_id(id))
                {
                    allowed.insert(format!("{}{id}", dynamic.prefix));
                }
            }
        }
        Ports { allowed, required }
    }
}

impl Parameter {
    fn accepts(&self, value: &Value) -> bool {
        match self.kind {
            ParameterKind::Text | ParameterKind::Markdown => {
                text(value, self.max_length.unwrap_or(160), !self.required)
            }
            ParameterKind::Enum => value
                .as_str()
                .is_some_and(|value| self.values.iter().any(|choice| choice.id == value)),
            ParameterKind::Variable => value.as_str().is_some_and(valid_id),
            ParameterKind::Integer => value.as_i64().is_some_and(|value| {
                self.minimum.is_none_or(|min| value >= min)
                    && self.maximum.is_none_or(|max| value <= max)
            }),
            ParameterKind::Boolean => value.is_boolean(),
            ParameterKind::Options => serde_json::from_value::<Vec<Choice>>(value.clone())
                .is_ok_and(|choices| {
                    (2..=16).contains(&choices.len())
                        && choices.iter().all(|choice| {
                            valid_id(&choice.id)
                                && !choice.label.trim().is_empty()
                                && choice.label.len() <= 160
                                && !choice.label.contains('\0')
                        })
                        && choices
                            .iter()
                            .map(|choice| &choice.id)
                            .collect::<BTreeSet<_>>()
                            .len()
                            == choices.len()
                }),
            ParameterKind::Condition => serde_json::from_value::<Condition>(value.clone()).is_ok(),
            ParameterKind::Value => !value.is_null(),
            ParameterKind::Uuid => {
                serde_json::from_value::<Uuid>(value.clone()).is_ok_and(|id| !id.is_nil())
            }
            ParameterKind::Characters => serde_json::from_value::<Vec<Uuid>>(value.clone())
                .is_ok_and(|ids| {
                    (1..=100).contains(&ids.len())
                        && ids.iter().all(|id| !id.is_nil())
                        && ids.iter().collect::<BTreeSet<_>>().len() == ids.len()
                }),
            ParameterKind::Document => value.is_object(),
        }
    }
}

fn compile_inline(
    document: &mut Value,
    id: &str,
    references: &mut Vec<Reference>,
) -> Result<(), String> {
    let mut content: Content = serde_json::from_value(document.clone())
        .map_err(|_| "Il contenuto incorporato non è un documento Live valido.".to_owned())?;
    if content.kind == Kind::Experience {
        return Err("Scegli un contenuto Live da incorporare.".into());
    }
    content.clean().map_err(|problem| problem.message)?;
    if content
        .sequence
        .as_ref()
        .is_some_and(|sequence| sequence.duration_ms() == 0)
    {
        return Err("Aggiungi almeno un segmento alla sequenza.".into());
    }
    if matches!(content.kind, Kind::Image | Kind::Gallery) && content.asset_ids.is_empty() {
        return Err("Allega le immagini da pubblicare.".into());
    }
    for &asset_id in &content.asset_ids {
        if asset_id.is_nil() {
            return Err("Un allegato ha un identificativo non valido.".into());
        }
        references.push(Reference {
            node_id: id.into(),
            kind: ReferenceKind::Asset { asset_id },
        });
    }
    for reference in &content.references {
        let kind = match reference {
            ContentReference::Compendium {
                entry_id,
                release_id,
                revision,
            } if !entry_id.is_empty()
                && entry_id.len() <= 220
                && !entry_id.contains('\0')
                && !release_id.is_nil()
                && *revision > 0 =>
            {
                ReferenceKind::Compendium {
                    entry_id: entry_id.clone(),
                    release_id: *release_id,
                    revision: *revision,
                }
            }
            ContentReference::Publication { publication_id } if !publication_id.is_nil() => {
                ReferenceKind::Publication {
                    publication_id: *publication_id,
                }
            }
            _ => return Err("Il documento contiene un riferimento non valido.".into()),
        };
        references.push(Reference {
            node_id: id.into(),
            kind,
        });
    }
    *document = serde_json::to_value(content).expect("Live content can be serialized");
    Ok(())
}

fn compile_node(
    node: &Node,
    primitive: &Primitive,
    variables: &BTreeMap<String, Variable>,
    references: &mut Vec<Reference>,
    issues: &mut Vec<Diagnostic>,
) -> Option<Operation> {
    let before = issues.len();
    for key in node.params.keys() {
        if !primitive
            .parameters
            .iter()
            .any(|parameter| parameter.id == *key)
        {
            issues.push(issue(
                "unknown_parameter",
                Some(&node.id),
                Some(key),
                "Parametro non previsto per questo blocco.",
            ));
        }
    }
    for parameter in &primitive.parameters {
        if !node
            .params
            .get(&parameter.id)
            .map_or(!parameter.required, |value| parameter.accepts(value))
        {
            issues.push(issue(
                "invalid_parameter",
                Some(&node.id),
                Some(&parameter.id),
                "Compila il parametro con un valore ammesso.",
            ));
        }
    }
    if issues.len() != before {
        return None;
    }
    let params = Value::Object(node.params.clone());
    let operation = match node.op.as_str() {
        "publish" => serde_json::from_value(params).map(Operation::Publish),
        "reveal" => serde_json::from_value(params).map(Operation::Reveal),
        "prompt" => serde_json::from_value(params).map(Operation::Prompt),
        "roll" => serde_json::from_value(params).map(Operation::Roll),
        "set" => serde_json::from_value(params).map(Operation::Set),
        "audience" => serde_json::from_value(params["characters"].clone()).map(Operation::Audience),
        "branch" => {
            serde_json::from_value::<Branch>(params).map(|p| Operation::Branch(p.condition))
        }
        "wait" => {
            let input: WaitInput = serde_json::from_value(params).expect("validated wait fields");
            let mut duration = input.duration_ms;
            let mut event = input.event.filter(|event| !event.trim().is_empty());
            let mut condition = input.condition;
            let wait = match input.kind.as_str() {
                "duration" => duration.take().map(WaitFor::Duration),
                "event" => event.take().map(WaitFor::Event),
                "condition" => condition.take().map(WaitFor::Condition),
                "dm" => Some(WaitFor::Dm),
                _ => None,
            };
            let Some(wait) =
                wait.filter(|_| duration.is_none() && event.is_none() && condition.is_none())
            else {
                issues.push(issue(
                    "invalid_parameter",
                    Some(&node.id),
                    Some("kind"),
                    "Compila il parametro corrispondente al tipo di attesa scelto.",
                ));
                return None;
            };
            Ok(Operation::Wait(wait))
        }
        "sync" => Ok(Operation::Sync),
        "endProgram" => Ok(Operation::EndProgram),
        "gameAction" => serde_json::from_value(params).map(Operation::GameAction),
        "end" => Ok(Operation::End),
        _ => unreachable!("registry primitive without interpreter"),
    };
    let Ok(mut operation) = operation else {
        issues.push(issue(
            "invalid_parameter",
            Some(&node.id),
            None,
            "I parametri non corrispondono al tipo del blocco.",
        ));
        return None;
    };
    let mut invalid = |field, message: &str| {
        issues.push(issue(
            "invalid_parameter",
            Some(&node.id),
            Some(field),
            message,
        ))
    };
    let pin =
        |document_id: Option<Uuid>, version_id: Option<Uuid>, references: &mut Vec<Reference>| {
            document_id
                .zip(version_id)
                .map(|(document_id, version_id)| {
                    references.push(Reference {
                        node_id: node.id.clone(),
                        kind: ReferenceKind::Document {
                            document_id,
                            version_id,
                        },
                    });
                })
                .is_some()
        };
    let condition_valid = |condition: &Condition| condition.validate(variables);
    let variable_valid = |name: &str, kind| {
        variables.get(name).is_some_and(|variable| {
            variable.kind == kind
                || (kind == ValueType::Choice && variable.kind == ValueType::Text)
                || (kind == ValueType::Number && variable.kind == ValueType::Integer)
        })
    };
    match &mut operation {
        Operation::GameAction(action) => {
            if action.operation == "grantHeroicInspiration" {
                if action.reward.is_some() {
                    invalid(
                        "reward",
                        "L’Ispirazione Eroica non richiede una ricompensa materiale.",
                    );
                }
            } else if let Some(reward) = action.reward.as_ref() {
                if node.params["reward"]["kind"] != action.operation {
                    invalid("reward", "Scegli una ricompensa coerente con l’azione.");
                } else if let Err(problem) = reward.validate() {
                    invalid("reward", &problem.message);
                }
            } else {
                invalid(
                    "reward",
                    "Configura la ricompensa e i destinatari del percorso.",
                );
            }
        }
        Operation::Publish(publish) => {
            if let Some(document) = &mut publish.document {
                if publish.document_id.is_some() || publish.version_id.is_some() {
                    invalid(
                        "document",
                        "Scegli un contenuto incorporato o una versione della Libreria.",
                    );
                } else if let Err(message) = compile_inline(document, &node.id, references) {
                    invalid("document", &message);
                }
                if publish.wait_for_completion
                    && document.get("kind").and_then(Value::as_str) != Some("sequence")
                {
                    invalid(
                        "waitForCompletion",
                        "L’attesa del termine è disponibile per una sequenza sincronizzata.",
                    );
                }
            } else if !pin(publish.document_id, publish.version_id, references) {
                invalid(
                    "versionId",
                    "Indica il documento e la sua versione della Libreria.",
                );
            }
        }
        Operation::Reveal(reveal) => {
            if matches!(reveal.kind.as_str(), "image" | "document") {
                if reveal.secret.is_some()
                    || !pin(reveal.document_id, reveal.version_id, references)
                {
                    invalid(
                        "versionId",
                        "Indica un documento della Libreria e la sua versione.",
                    );
                }
            } else if reveal.document_id.is_some()
                || reveal.version_id.is_some()
                || !reveal
                    .secret
                    .as_ref()
                    .is_some_and(|value| !value.trim().is_empty())
            {
                invalid("secret", "Inserisci il segreto da rivelare.");
            }
        }
        Operation::Prompt(prompt) => {
            if (prompt.min_selections.is_some() || prompt.max_selections.is_some())
                && (prompt.kind != PromptKind::Multiple
                    || prompt.min_selections.unwrap_or(1)
                        > prompt.max_selections.unwrap_or(prompt.options.len())
                    || prompt.max_selections.unwrap_or(1) > prompt.options.len())
            {
                invalid(
                    "minSelections",
                    "Indica un minimo e un massimo compatibili con le opzioni della scelta multipla.",
                );
            }
            if prompt.kind.accepts_options() == prompt.options.is_empty() {
                invalid("options", "Per scelte e voti indica opzioni distinte.");
            }
            if prompt.kind == PromptKind::Vote && prompt.mode == PromptMode::Individual {
                invalid("mode", "Per una votazione scegli una modalità collettiva.");
            }
            if prompt.min_votes.is_some() && prompt.kind != PromptKind::Vote {
                invalid("minVotes", "La soglia dei voti vale per una votazione.");
            }
            if (prompt.quorum.is_some() || prompt.condition.is_some())
                && prompt.mode != PromptMode::Group
            {
                invalid(
                    "mode",
                    "Quorum e condizione di chiusura richiedono l’avanzamento sincronizzato.",
                );
            }
            if let Some(condition) = &prompt.condition
                && (!condition.validate(variables) || condition.uses_player(variables))
            {
                invalid(
                    "condition",
                    "Una condizione collettiva richiede variabili condivise e confronti compatibili.",
                );
            }
            if (prompt.timeout_policy != TimeoutPolicy::Received || prompt.default_option.is_some())
                && prompt.timeout_ms.is_none()
            {
                invalid(
                    "timeoutMs",
                    "Indica una scadenza prima di configurarne il comportamento.",
                );
            }
            if prompt.timeout_policy == TimeoutPolicy::Default {
                if !prompt.kind.chooses_single()
                    || !prompt
                        .default_option
                        .as_ref()
                        .is_some_and(|id| prompt.options.iter().any(|option| option.id == *id))
                {
                    invalid(
                        "defaultOption",
                        "Scegli un’opzione esistente da adottare alla scadenza.",
                    );
                }
            } else if prompt.default_option.is_some() {
                invalid(
                    "defaultOption",
                    "L’opzione predefinita richiede il relativo comportamento alla scadenza.",
                );
            }
            if prompt.mode == PromptMode::Timed && prompt.timeout_ms.is_none() {
                invalid(
                    "timeoutMs",
                    "Indica la scadenza per un’interazione temporizzata.",
                );
            }
            if prompt.editable && prompt.mode == PromptMode::Individual {
                invalid(
                    "editable",
                    "Le risposte individuali avanzano subito. Scegli una chiusura condivisa per consentire modifiche.",
                );
            }
            if prompt.visibility != VoteVisibility::Private && prompt.kind != PromptKind::Vote {
                invalid(
                    "visibility",
                    "Solo una votazione può divulgare le risposte degli altri partecipanti.",
                );
            }
            if let Some(variable) = &prompt.variable
                && (!variable_valid(variable, prompt.kind.value_type())
                    || (variables[variable].scope == Scope::Group
                        && (prompt.mode == PromptMode::Individual
                            || !prompt.kind.chooses_single())))
            {
                invalid(
                    "variable",
                    "Scegli una variabile compatibile con il tipo di risposta e l’avanzamento. Una variabile di gruppo richiede una scelta singola condivisa.",
                );
            }
        }
        Operation::Roll(roll) => {
            if crate::platform::narrative_rolls::stat_key(&roll.roll_kind, roll.stat.as_deref())
                .is_err()
            {
                invalid("stat", "Scegli una statistica adatta al tiro fisico.");
            }
            if let Some(variable) = &roll.variable
                && !variables.get(variable).is_some_and(|var| {
                    matches!(
                        var.kind,
                        ValueType::Integer | ValueType::Number | ValueType::RollResult
                    ) && var.scope == Scope::Player
                })
            {
                invalid(
                    "variable",
                    "Un tiro fisico può aggiornare una variabile numerica individuale.",
                );
            }
        }
        Operation::Set(set)
            if !variables.get(&set.variable).is_some_and(|var| {
                var.kind.accepts(&set.value)
                    && (set.operation == AssignmentOperation::Assign || var.kind.is_numeric())
            }) =>
        {
            invalid(
                "value",
                "Scegli una variabile esistente e un valore del tipo dichiarato.",
            );
        }
        Operation::Branch(condition) | Operation::Wait(WaitFor::Condition(condition))
            if !condition_valid(condition) =>
        {
            invalid(
                "condition",
                "Scegli una variabile esistente e un confronto compatibile con il suo tipo.",
            );
        }
        _ => {}
    }
    if issues.len() != before {
        return None;
    }
    let mut typed = Vec::new();
    match &operation {
        Operation::Set(set) if variables[&set.variable].kind == ValueType::Reference => {
            typed.extend(ReferenceKind::parse(&set.value))
        }
        Operation::Branch(condition) | Operation::Wait(WaitFor::Condition(condition)) => {
            condition.references(variables, &mut typed)
        }
        Operation::Prompt(prompt) => {
            if let Some(condition) = &prompt.condition {
                condition.references(variables, &mut typed);
            }
        }
        _ => {}
    }
    references.extend(typed.into_iter().map(|kind| Reference {
        node_id: node.id.clone(),
        kind,
    }));
    Some(operation)
}

fn validate_flow(
    entry: &str,
    nodes: &BTreeMap<String, CompiledNode>,
    variables: &BTreeMap<String, Variable>,
    issues: &mut Vec<Diagnostic>,
) {
    let mut indegree: BTreeMap<_, usize> = nodes.keys().map(|id| (id.as_str(), 0)).collect();
    for node in nodes.values() {
        for target in node.ports.values() {
            *indegree.get_mut(target.as_str()).expect("validated link") += 1;
        }
    }
    let mut queue: VecDeque<_> = indegree
        .iter()
        .filter_map(|(&id, &incoming)| (incoming == 0).then_some(id))
        .collect();
    while let Some(id) = queue.pop_front() {
        for target in nodes[id].ports.values() {
            let count = indegree.get_mut(target.as_str()).unwrap();
            *count -= 1;
            if *count == 0 {
                queue.push_back(target);
            }
        }
    }
    if indegree.values().any(|count| *count != 0) {
        let (&id, _) = indegree.iter().find(|(_, count)| **count != 0).unwrap();
        issues.push(issue(
            "cyclic_graph",
            Some(id),
            None,
            "I percorsi con cicli non sono supportati. Indica un percorso di uscita senza ritorni.",
        ));
        return;
    }
    let mut seen = BTreeSet::new();
    let mut reachable = BTreeSet::new();
    let mut queue = VecDeque::from([(entry, false)]);
    while let Some((id, split)) = queue.pop_front() {
        if !seen.insert((id, split)) {
            continue;
        }
        reachable.insert(id);
        let node = &nodes[id];
        let group_write = match &node.operation {
            Operation::Set(assign) => variables[&assign.variable].scope == Scope::Group,
            Operation::Prompt(prompt) => prompt
                .variable
                .as_ref()
                .is_some_and(|var| variables[var].scope == Scope::Group),
            _ => false,
        };
        if split && group_write {
            issues.push(issue(
                "ambiguous_group_scope",
                Some(id),
                Some("variable"),
                "Riunisci il pubblico prima di modificare una variabile di gruppo.",
            ));
        }
        if split
            && let Operation::GameAction(action) = &node.operation
            && action
                .reward
                .as_deref()
                .is_some_and(|reward| reward.is_group_total())
        {
            issues.push(issue("ambiguous_group_reward", Some(id), Some("reward"),
                "Riunisci i percorsi con un punto di sincronizzazione prima di distribuire un unico totale."));
        }
        let diverges = diverges(&node.operation, variables);
        if !split && diverges && first_barriers(id, nodes).len() > 1 {
            issues.push(issue(
                "incompatible_sync",
                Some(id),
                None,
                "I percorsi individuali devono ritrovarsi allo stesso punto di sincronizzazione.",
            ));
        }
        let split = (split || diverges) && !matches!(node.operation, Operation::Sync);
        queue.extend(node.ports.values().map(|target| (target.as_str(), split)));
    }
    for node in nodes.keys().filter(|id| !reachable.contains(id.as_str())) {
        issues.push(issue(
            "unreachable_node",
            Some(node),
            None,
            "Collega il blocco a un percorso che parte dal nodo iniziale.",
        ));
    }
}

fn diverges(operation: &Operation, variables: &BTreeMap<String, Variable>) -> bool {
    match operation {
        Operation::Roll(_) | Operation::Audience(_) => true,
        Operation::Publish(publish) => publish.wait_for_completion,
        Operation::Prompt(prompt) => prompt.mode == PromptMode::Individual,
        Operation::Reveal(reveal) => reveal.mode != RevealMode::Immediate,
        Operation::Branch(condition) | Operation::Wait(WaitFor::Condition(condition)) => {
            condition.uses_player(variables)
        }
        _ => false,
    }
}

fn first_barriers<'a>(
    start: &'a str,
    nodes: &'a BTreeMap<String, CompiledNode>,
) -> BTreeSet<&'a str> {
    let mut barriers = BTreeSet::new();
    let mut visited = BTreeSet::new();
    let mut queue = VecDeque::from([start]);
    while let Some(id) = queue.pop_front() {
        if !visited.insert(id) {
            continue;
        }
        let node = &nodes[id];
        if matches!(node.operation, Operation::Sync) {
            barriers.insert(id);
        } else {
            queue.extend(node.ports.values().map(String::as_str));
        }
    }
    barriers
}

fn timeout_warnings(nodes: &BTreeMap<String, CompiledNode>) -> Vec<Diagnostic> {
    nodes.iter().filter_map(|(id, node)| {
        let fallback = match &node.operation {
            Operation::Roll(roll) if roll.timeout_ms.is_some() => "Quando scade il tiro senza esito, l’esperienza segue l’uscita Fallimento.",
            Operation::Prompt(prompt) if prompt.timeout_ms.is_some() && prompt.timeout_policy == TimeoutPolicy::Received => "Quando scade la richiesta senza risposte utilizzabili, l’esperienza usa l’uscita Prosegui, salvo i casi che richiedono una decisione del Dungeon Master.",
            _ => return None,
        };
        if node.ports.contains_key("timeout") { return None; }
        let mut diagnostic = issue("timeout_fallback", Some(id), Some("timeout"), fallback);
        diagnostic.severity = "warning";
        Some(diagnostic)
    }).collect()
}
