use super::{BTreeMap, BTreeSet, Deserialize, Path, Serialize, Uuid, Value, json};

// Audience selection and sequence interruption can produce two transitions from one activation.
const MAX_TRACE_STEPS: usize = super::MAX_STEPS as usize * 2;

#[derive(Clone, Serialize, Deserialize)]
struct Destination {
    port: String,
    to: String,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Step {
    node_id: String,
    participants: BTreeSet<Uuid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    destination: Option<Destination>,
}

#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Trace {
    partial: bool,
    steps: Vec<Step>,
}

impl Default for Trace {
    fn default() -> Self {
        // Runs authored before tracing can continue from their persisted paths.
        Self {
            partial: true,
            steps: Vec::new(),
        }
    }
}

#[derive(Serialize)]
struct Edge<'a> {
    from: &'a str,
    port: &'a str,
    to: &'a str,
}

#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
struct ParticipantTrace<'a> {
    completed_nodes: Vec<&'a str>,
    traversed_edges: Vec<Edge<'a>>,
}

impl Trace {
    pub(super) fn new() -> Self {
        Self {
            partial: false,
            steps: Vec::new(),
        }
    }

    pub(super) fn record(&mut self, path: &Path, destination: Option<(&str, &str)>) {
        if self.steps.len() >= MAX_TRACE_STEPS {
            self.partial = true;
            return;
        }
        self.steps.push(Step {
            node_id: path.node_id.clone(),
            participants: path.participants.clone(),
            destination: destination.map(|(port, to)| Destination {
                port: port.into(),
                to: to.into(),
            }),
        });
    }

    pub(super) fn view(&self, current_participants: impl Iterator<Item = Uuid>) -> Value {
        let mut participants: BTreeMap<Uuid, ParticipantTrace<'_>> = current_participants
            .map(|id| (id, ParticipantTrace::default()))
            .collect();
        for step in &self.steps {
            for id in &step.participants {
                let participant = participants.entry(*id).or_default();
                participant.completed_nodes.push(&step.node_id);
                if let Some(destination) = &step.destination {
                    participant.traversed_edges.push(Edge {
                        from: &step.node_id,
                        port: &destination.port,
                        to: &destination.to,
                    });
                }
            }
        }
        json!({"partial":self.partial,"participants":participants})
    }
}
