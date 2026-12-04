use super::*;

impl State {
    pub fn apply(
        &mut self,
        graph: &CompiledGraph,
        actor: Actor,
        action: Action,
        now_ms: i64,
    ) -> Result<(), MachineError> {
        if matches!(actor, Actor::Player(id) if !self.participants.contains_key(&id)) {
            return Err(FORBIDDEN);
        }
        if actor != Actor::Staff
            && !matches!(
                action,
                Action::Respond { .. }
                    | Action::Reveal { .. }
                    | Action::Abstain { .. }
                    | Action::Decline { .. }
            )
        {
            return Err(FORBIDDEN);
        }
        if self.authority_suspended()
            && !matches!(
                action,
                Action::Resume | Action::Cancel | Action::Revoke { .. }
            )
        {
            return Err(MachineError {
                code: "authorization_revoked",
                message: "Un Dungeon Master deve assumere e riprendere esplicitamente l’esecuzione.",
            });
        }
        self.tick(graph, now_ms);
        match action {
            Action::Pause if self.status == Status::Running => {
                self.pause(PauseReason::Manual);
            }
            Action::Resume if self.status == Status::Paused => {
                self.resume();
            }
            Action::Cancel if matches!(self.status, Status::Running | Status::Paused) => {
                self.status = Status::Cancelled;
                self.paused_at_ms = None;
                self.pause_reason = None;
                self.record("cancelled", None, None, Value::Null);
            }
            Action::Revoke { participant_id } => self.revoke(participant_id)?,
            Action::RollResult {
                activation_id,
                participant_id,
                value,
            } => {
                self.roll_result(graph, &activation_id, participant_id, value)?;
            }
            Action::RollCancelled {
                activation_id,
                participant_id,
            } if matches!(self.status, Status::Running | Status::Paused) => {
                let id = self.activation_path(&activation_id)?;
                if !matches!(self.paths[&id].waiting, Waiting::Roll { .. }) {
                    return Err(STALE);
                }
                if !self.paths[&id].participants.contains(&participant_id) {
                    return Err(FORBIDDEN);
                }
                self.record("rollCancelled", Some(id), Some(participant_id), Value::Null);
                self.advance(graph, id, "cancelled");
            }
            Action::SequenceResult {
                activation_id,
                participant_id,
                value,
            } if matches!(self.status, Status::Running | Status::Paused) => {
                self.sequence_result(&activation_id, participant_id, value)?;
            }
            Action::Correct {
                activation_id,
                participant_id,
                value,
            } => {
                self.correct(graph, &activation_id, participant_id, value)?;
            }
            _ if !matches!(self.status, Status::Running | Status::Paused)
                || (self.status == Status::Paused && actor != Actor::Staff) =>
            {
                return Err(NOT_RUNNING);
            }
            Action::Respond {
                activation_id,
                value,
            } => {
                let Actor::Player(participant) = actor else {
                    return Err(FORBIDDEN);
                };
                let id = self.activation_path(&activation_id)?;
                self.respond(
                    graph,
                    id,
                    participant,
                    Response {
                        value: Some(value),
                        status: ResponseStatus::Answered,
                    },
                    false,
                )?;
            }
            Action::Abstain { activation_id } => {
                self.disposition(graph, actor, &activation_id, ResponseStatus::Abstained)?
            }
            Action::Decline { activation_id } => {
                self.disposition(graph, actor, &activation_id, ResponseStatus::Declined)?
            }
            Action::Reveal {
                activation_id,
                participant_id,
            } => self.reveal(actor, &activation_id, participant_id)?,
            Action::Close {
                activation_id,
                value,
            } => self.close(graph, &activation_id, value)?,
            Action::Continue { activation_id } => {
                let id = self.activation_path(&activation_id)?;
                if !matches!(self.paths[&id].waiting, Waiting::Dm) {
                    return Err(STALE);
                }
                self.record("dmContinued", Some(id), None, Value::Null);
                self.advance(graph, id, "next");
            }
            Action::CancelInteraction { activation_id } => {
                let id = self.activation_path(&activation_id)?;
                match self.paths[&id].waiting {
                    Waiting::Prompt { .. } => self.finish_prompt(graph, id, PromptClose::Cancelled),
                    // A real roll must first be cancelled in the physical-roll service.
                    _ => return Err(STALE),
                }
            }
            Action::Signal { value } => self.signal(graph, &value)?,
            Action::UpdateVariable {
                activation_id,
                value,
            } => self.update_wait_variable(graph, &activation_id, value)?,
            Action::Retry { activation_id } => {
                let id = self.activation_path(&activation_id)?;
                let Waiting::Effect { effect, error, .. } =
                    &mut self.paths.get_mut(&id).unwrap().waiting
                else {
                    return Err(STALE);
                };
                if error.take().is_none() {
                    return Err(STALE);
                }
                let effect_id = effect.id.clone();
                self.record(
                    "effectRetried",
                    Some(id),
                    None,
                    json!({"effectId":effect_id}),
                );
            }
            _ => return Err(INVALID),
        }
        self.tick(graph, now_ms);
        Ok(())
    }

    fn activation_path(&self, activation: &str) -> Result<u64, MachineError> {
        self.paths
            .iter()
            .find_map(|(&id, path)| {
                (path.activation_id.as_deref() == Some(activation)).then_some(id)
            })
            .ok_or(STALE)
    }

    fn disposition(
        &mut self,
        graph: &CompiledGraph,
        actor: Actor,
        activation_id: &str,
        status: ResponseStatus,
    ) -> Result<(), MachineError> {
        let Actor::Player(participant) = actor else {
            return Err(FORBIDDEN);
        };
        let id = self.activation_path(activation_id)?;
        self.respond(
            graph,
            id,
            participant,
            Response {
                value: None,
                status,
            },
            false,
        )
    }

    fn respond(
        &mut self,
        graph: &CompiledGraph,
        id: u64,
        participant: Uuid,
        response: Response,
        correcting: bool,
    ) -> Result<(), MachineError> {
        let path = self.paths.get_mut(&id).unwrap();
        if !path.participants.contains(&participant) {
            return Err(FORBIDDEN);
        }
        let Waiting::Prompt {
            prompt,
            responses,
            resolution,
            ..
        } = &mut path.waiting
        else {
            return Err(STALE);
        };
        if resolution.is_some() && !correcting {
            return Err(STALE);
        }
        let allowed = match response.status {
            ResponseStatus::Answered => response
                .value
                .as_ref()
                .is_some_and(|value| prompt.accepts(value)),
            ResponseStatus::Abstained => prompt.allow_abstain,
            ResponseStatus::Declined => prompt.allow_decline,
            ResponseStatus::Unanswered | ResponseStatus::Cancelled => false,
        };
        let typed = prompt
            .variable
            .as_ref()
            .zip(response.value.as_ref())
            .is_none_or(|(variable, value)| graph.variables[variable].kind.accepts(value));
        if !allowed || !typed {
            return Err(INVALID);
        }
        let previous = responses.get(&participant);
        if previous == Some(&response) {
            return Ok(());
        }
        if correcting && previous.is_none() {
            return Err(STALE);
        }
        if previous.is_some() && !prompt.editable && !correcting {
            return Err(STALE);
        }
        let kind = if correcting {
            "responseCorrected"
        } else if previous.is_some() {
            "responseChanged"
        } else if response.status == ResponseStatus::Abstained {
            "abstained"
        } else if response.status == ResponseStatus::Declined {
            "declined"
        } else {
            "responded"
        };
        responses.insert(participant, response.clone());
        let individual = prompt.mode == PromptMode::Individual;
        self.record(kind, Some(id), Some(participant), json!(response));
        if individual {
            self.finish_prompt(graph, id, PromptClose::Ready);
        }
        Ok(())
    }

    fn reveal(
        &mut self,
        actor: Actor,
        activation_id: &str,
        requested: Option<Uuid>,
    ) -> Result<(), MachineError> {
        let id = self.activation_path(activation_id)?;
        let path = &self.paths[&id];
        let Waiting::Reveal { reveal } = &path.waiting else {
            return Err(STALE);
        };
        let requested = match actor {
            Actor::Staff => requested,
            Actor::Player(participant) => {
                if reveal.mode != RevealMode::Player
                    || requested.is_some_and(|target| target != participant)
                {
                    return Err(FORBIDDEN);
                }
                Some(participant)
            }
        };
        if requested.is_some_and(|recipient| !path.participants.contains(&recipient)) {
            return Err(FORBIDDEN);
        }
        let reveal = reveal.clone();
        let activation =
            if let Some(participant) = requested.filter(|_| path.participants.len() > 1) {
                let new = self.allocate_id();
                let mut selected = self.paths[&id].clone();
                selected.activation_id = Some(format!("a{new}"));
                selected.participants = BTreeSet::from([participant]);
                self.paths
                    .get_mut(&id)
                    .unwrap()
                    .participants
                    .remove(&participant);
                self.paths.insert(new, selected);
                new
            } else {
                id
            };
        self.publish_reveal(activation, reveal);
        Ok(())
    }

    fn close(
        &mut self,
        graph: &CompiledGraph,
        activation_id: &str,
        value: Option<Value>,
    ) -> Result<(), MachineError> {
        let id = self.activation_path(activation_id)?;
        match &self.paths[&id].waiting {
            Waiting::Prompt { prompt, .. } => {
                if let Some(value) = &value
                    && (!prompt.kind.chooses_single() || !prompt.accepts(value))
                {
                    return Err(INVALID);
                }
                self.finish_prompt(graph, id, PromptClose::Manual(value));
            }
            Waiting::Roll {
                roll,
                total: Some(total),
                ..
            } if roll.resolution == RollResolution::Dm => {
                let port = match value.as_ref().and_then(Value::as_str) {
                    Some("success") => "success",
                    Some("failure") => "failure",
                    None if value.is_none() => {
                        if *total >= roll.dc {
                            "success"
                        } else {
                            "failure"
                        }
                    }
                    _ => return Err(INVALID),
                };
                self.finish_roll(graph, id, *total, port);
            }
            _ => return Err(STALE),
        }
        Ok(())
    }

    fn correct(
        &mut self,
        graph: &CompiledGraph,
        activation_id: &str,
        participant_id: Uuid,
        value: Value,
    ) -> Result<(), MachineError> {
        if let Ok(id) = self.activation_path(activation_id)
            && matches!(self.paths[&id].waiting, Waiting::Prompt { .. })
        {
            if !matches!(self.status, Status::Running | Status::Paused) {
                return Err(NOT_RUNNING);
            }
            return self.respond(
                graph,
                id,
                participant_id,
                Response {
                    value: Some(value),
                    status: ResponseStatus::Answered,
                },
                true,
            );
        }
        self.correct_previous(graph, activation_id, participant_id, value, false)
    }

    fn correct_previous(
        &mut self,
        graph: &CompiledGraph,
        activation_id: &str,
        participant_id: Uuid,
        value: Value,
        roll: bool,
    ) -> Result<(), MachineError> {
        let participant = self
            .participants
            .get_mut(&participant_id)
            .ok_or(FORBIDDEN)?;
        let receipt = participant
            .responses
            .iter_mut()
            .find(|receipt| {
                receipt.activation_id == activation_id
                    && receipt.response.is_some()
                    && receipt.status == ResponseStatus::Answered
            })
            .ok_or(STALE)?;
        match &graph.nodes[&receipt.node_id].operation {
            Operation::Prompt(prompt)
                if !roll
                    && prompt.accepts(&value)
                    && prompt
                        .variable
                        .as_ref()
                        .is_none_or(|variable| graph.variables[variable].kind.accepts(&value)) => {}
            Operation::Roll(_) if roll && ValueType::Integer.accepts(&value) => {}
            _ => return Err(INVALID),
        }
        let previous = receipt
            .corrected_response
            .as_ref()
            .or(receipt.response.as_ref());
        if previous == Some(&value) {
            return Ok(());
        }
        let correction = json!({"before":previous,"after":value,"consolidated":true});
        receipt.corrected_response = Some(value);
        let node_id = receipt.node_id.clone();
        self.record(
            if roll {
                "rollCorrected"
            } else {
                "responseCorrected"
            },
            None,
            Some(participant_id),
            correction,
        );
        let event = self.events.last_mut().expect("correction was recorded");
        event.node_id = Some(node_id);
        event.activation_id = Some(activation_id.to_owned());
        Ok(())
    }

    pub(super) fn prompt_decision(&mut self, id: u64, reason: PromptDecision) {
        let Waiting::Prompt {
            resolution,
            deadline_at_ms,
            ..
        } = &mut self.paths.get_mut(&id).unwrap().waiting
        else {
            return;
        };
        if resolution.is_some() {
            return;
        }
        *deadline_at_ms = None;
        *resolution = Some(reason);
        self.record(
            "promptDecisionRequired",
            Some(id),
            None,
            json!({"reason":reason}),
        );
    }

    pub(super) fn finish_prompt(&mut self, graph: &CompiledGraph, id: u64, close: PromptClose) {
        let path = &self.paths[&id];
        let Waiting::Prompt {
            prompt, responses, ..
        } = &path.waiting
        else {
            return;
        };
        let timed_out = matches!(close, PromptClose::Deadline);
        if timed_out && prompt.timeout_policy == TimeoutPolicy::Dm {
            self.prompt_decision(id, PromptDecision::Timeout);
            return;
        }
        let cancelled = matches!(close, PromptClose::Cancelled)
            || (timed_out && prompt.timeout_policy == TimeoutPolicy::Cancel);
        let scores = tally(responses);
        let ballots: usize = scores.values().map(|&count| count as usize).sum();
        let selection = match close {
            PromptClose::Manual(Some(value)) => Some(value),
            PromptClose::Deadline if prompt.timeout_policy == TimeoutPolicy::Default => {
                prompt.default_option.clone().map(Value::String)
            }
            _ if cancelled || !prompt.kind.chooses_single() => None,
            _ => {
                if prompt.kind == PromptKind::Vote && ballots < prompt.min_votes.unwrap_or(1) {
                    self.prompt_decision(id, PromptDecision::InsufficientVotes);
                    return;
                }
                let best = scores.values().copied().max();
                let mut winners = scores
                    .iter()
                    .filter(|(_, score)| Some(**score) == best)
                    .map(|(choice, _)| choice);
                let first = winners.next();
                if winners.next().is_some() {
                    self.prompt_decision(id, PromptDecision::Tie);
                    return;
                }
                first.cloned().map(Value::String)
            }
        };
        let group_variable = prompt
            .variable
            .as_ref()
            .is_some_and(|variable| graph.variables[variable].scope == Scope::Group);
        let participant_ids = path.participants.clone();
        let activation_id = path
            .activation_id
            .clone()
            .expect("prompt has an activation");
        let node_id = path.node_id.clone();
        let private_options = prompt.options.clone();
        let aggregate =
            (prompt.visibility == VoteVisibility::Aggregate && ballots >= 3).then_some(scores);
        let public_responses =
            (prompt.visibility == VoteVisibility::Individual).then(|| visible_responses(responses));
        for participant_id in participant_ids {
            let response = responses.get(&participant_id);
            let participant = self.participants.get_mut(&participant_id).unwrap();
            let value = response.and_then(|response| response.value.as_ref());
            let status = if cancelled {
                ResponseStatus::Cancelled
            } else {
                response.map_or(ResponseStatus::Unanswered, |response| response.status)
            };
            participant.responses.push(ResponseReceipt {
                activation_id: activation_id.clone(),
                node_id: node_id.clone(),
                title: prompt.title.clone(),
                source: ReceiptSource::Prompt { kind: prompt.kind },
                response: value.cloned(),
                corrected_response: None,
                status,
                options: private_options.clone(),
                aggregate: aggregate.clone(),
                responses: public_responses.clone(),
            });
            if !cancelled
                && !group_variable
                && let Some((variable, value)) = prompt.variable.as_ref().zip(value)
            {
                participant
                    .variables
                    .insert(variable.clone(), value.clone());
            }
        }
        let group_assignment = if group_variable {
            prompt.variable.clone().zip(selection.clone())
        } else {
            None
        };
        let selected_port = selection
            .as_ref()
            .and_then(Value::as_str)
            .map(|id| format!("option:{id}"));
        let disposition = if prompt.mode == PromptMode::Individual {
            match responses.values().next().map(|response| response.status) {
                Some(ResponseStatus::Abstained) => Some("abstained"),
                Some(ResponseStatus::Declined) => Some("declined"),
                _ => None,
            }
        } else {
            None
        };
        let fallback = if timed_out
            && responses
                .values()
                .all(|response| response.status != ResponseStatus::Answered)
        {
            "timeout"
        } else {
            "next"
        };
        let port = if cancelled {
            "cancelled"
        } else {
            selected_port.as_deref().or(disposition).unwrap_or(fallback)
        };
        if let Some((variable, value)) = group_assignment {
            self.assign(graph, id, &variable, &value);
        }
        self.record(
            if cancelled {
                "promptCancelled"
            } else {
                "promptClosed"
            },
            Some(id),
            None,
            json!({"selection":selection,"timedOut":timed_out}),
        );
        self.advance(graph, id, port);
    }

    fn roll_result(
        &mut self,
        graph: &CompiledGraph,
        activation_id: &str,
        participant_id: Uuid,
        total: i32,
    ) -> Result<(), MachineError> {
        if !ValueType::Integer.accepts(&json!(total)) {
            return Err(INVALID);
        }
        let Ok(id) = self.activation_path(activation_id) else {
            return self.correct_previous(graph, activation_id, participant_id, json!(total), true);
        };
        if !matches!(self.status, Status::Running | Status::Paused) {
            return Err(NOT_RUNNING);
        }
        let path = self.paths.get_mut(&id).unwrap();
        if !path.participants.contains(&participant_id) {
            return Err(FORBIDDEN);
        }
        let Waiting::Roll {
            roll,
            total: observed,
            deadline_at_ms,
            ..
        } = &mut path.waiting
        else {
            return Err(STALE);
        };
        let port = if total >= roll.dc {
            "success"
        } else {
            "failure"
        };
        if roll.resolution == RollResolution::Dm {
            if *observed == Some(total) {
                return Ok(());
            }
            let prior = observed.replace(total);
            *deadline_at_ms = None;
            self.record(
                if prior.is_some() {
                    "rollCorrected"
                } else {
                    "rollAwaitingConfirmation"
                },
                Some(id),
                Some(participant_id),
                json!({"total":total,"suggestedOutcome":port}),
            );
        } else {
            self.finish_roll(graph, id, total, port);
        }
        Ok(())
    }

    fn finish_roll(&mut self, graph: &CompiledGraph, id: u64, total: i32, port: &str) {
        let path = &self.paths[&id];
        let Waiting::Roll { roll, roll_id, .. } = &path.waiting else {
            return;
        };
        let participant = *path
            .participants
            .first()
            .expect("physical roll is individual");
        let variable = roll.variable.clone();
        self.participants
            .get_mut(&participant)
            .unwrap()
            .responses
            .push(ResponseReceipt {
                activation_id: path.activation_id.clone().expect("roll has an activation"),
                node_id: path.node_id.clone(),
                title: roll.title.clone(),
                source: ReceiptSource::Roll { roll_id: *roll_id },
                response: Some(json!(total)),
                corrected_response: None,
                status: ResponseStatus::Answered,
                options: Vec::new(),
                aggregate: None,
                responses: None,
            });
        if let Some(variable) = variable {
            let value = if graph.variables[&variable].kind == ValueType::RollResult {
                json!({"total":total,"outcome":port})
            } else {
                json!(total)
            };
            self.assign(graph, id, &variable, &value);
        }
        self.record(
            "rollResolved",
            Some(id),
            Some(participant),
            json!({"total":total,"outcome":port}),
        );
        self.advance(graph, id, port);
    }

    fn sequence_result(
        &mut self,
        activation_id: &str,
        participant_id: Option<Uuid>,
        value: SequenceResult,
    ) -> Result<(), MachineError> {
        let id = self.activation_path(activation_id)?;
        let path = self.paths.get_mut(&id).unwrap();
        let Waiting::Sequence { outcomes, .. } = &mut path.waiting else {
            return Err(STALE);
        };
        if let Some(participant) = participant_id {
            if !path.participants.contains(&participant) {
                return Err(FORBIDDEN);
            }
            if let Some(actual) = outcomes.get(&participant) {
                return if *actual == value { Ok(()) } else { Err(STALE) };
            }
            outcomes.insert(participant, value);
        } else {
            for participant in &path.participants {
                outcomes.entry(*participant).or_insert(value);
            }
        }
        self.record("sequenceResolved", Some(id), participant_id, json!(value));
        Ok(())
    }

    pub(super) fn finish_sequence(&mut self, graph: &CompiledGraph, id: u64) {
        let Waiting::Sequence { outcomes, .. } = &self.paths[&id].waiting else {
            return;
        };
        let interrupted: BTreeSet<_> = outcomes
            .iter()
            .filter_map(|(&participant, &value)| {
                (value == SequenceResult::Interrupted).then_some(participant)
            })
            .collect();
        if interrupted.is_empty() {
            self.advance(graph, id, "next");
            return;
        }
        if interrupted == self.paths[&id].participants {
            self.advance(graph, id, "interrupted");
            return;
        }
        let mut interrupted_path = self.paths[&id].clone();
        self.paths
            .get_mut(&id)
            .unwrap()
            .participants
            .retain(|id| !interrupted.contains(id));
        interrupted_path.participants = interrupted;
        let interrupted_id = self.allocate_id();
        self.paths.insert(interrupted_id, interrupted_path);
        self.advance(graph, id, "next");
        self.advance(graph, interrupted_id, "interrupted");
    }

    fn update_wait_variable(
        &mut self,
        graph: &CompiledGraph,
        activation_id: &str,
        update: VariableUpdate,
    ) -> Result<(), MachineError> {
        let id = self.activation_path(activation_id)?;
        let path = &self.paths[&id];
        let Waiting::Condition { editable, .. } = &path.waiting else {
            return Err(STALE);
        };
        let item = editable
            .iter()
            .find(|variable| variable.id == update.variable)
            .ok_or(INVALID)?;
        if !item.kind.accepts(&update.value) {
            return Err(INVALID);
        }
        let old = match item.scope {
            Scope::Group => self.variables.get(&item.id),
            Scope::Player => path
                .participants
                .first()
                .and_then(|participant| self.participants[participant].variables.get(&item.id)),
        };
        if old == Some(&update.value) {
            return Ok(());
        }
        let event_data = json!({"variable":update.variable,"before":old,"after":update.value});
        self.assign(graph, id, &update.variable, &update.value);
        self.record("variableUpdated", Some(id), None, event_data);
        Ok(())
    }

    fn signal(&mut self, graph: &CompiledGraph, name: &str) -> Result<(), MachineError> {
        let waiting: Vec<_> = self
            .paths
            .iter()
            .filter_map(|(&id, path)| match &path.waiting {
                Waiting::Event { event } if event == name => Some(id),
                _ => None,
            })
            .collect();
        if waiting.is_empty() {
            return Err(STALE);
        }
        for id in waiting {
            self.record("signal", Some(id), None, json!(name));
            self.advance(graph, id, "next");
        }
        Ok(())
    }

    fn resume(&mut self) {
        let delta = self.clock_ms.saturating_sub(
            self.paused_at_ms
                .take()
                .expect("paused state has a timestamp"),
        );
        for path in self.paths.values_mut() {
            match &mut path.waiting {
                Waiting::Prompt {
                    deadline_at_ms: Some(deadline),
                    ..
                }
                | Waiting::Roll {
                    deadline_at_ms: Some(deadline),
                    ..
                }
                | Waiting::Duration {
                    deadline_at_ms: deadline,
                } => *deadline = deadline.saturating_add(delta),
                _ => {}
            }
        }
        self.status = Status::Running;
        let reason = self.pause_reason.take();
        self.record("resumed", None, None, json!({"previousReason":reason}));
    }

    fn revoke(&mut self, participant: Uuid) -> Result<(), MachineError> {
        if self.participants.remove(&participant).is_none() {
            return Err(STALE);
        }
        for path in self.paths.values_mut() {
            path.participants.remove(&participant);
            match &mut path.waiting {
                Waiting::Prompt { responses, .. } => {
                    responses.remove(&participant);
                }
                Waiting::Effect { effect, .. } => effect.recipients.retain(|id| *id != participant),
                Waiting::Sequence { outcomes, .. } => {
                    outcomes.remove(&participant);
                }
                _ => {}
            }
        }
        self.paths.retain(|_, path| !path.participants.is_empty());
        for remaining in self.participants.values_mut() {
            for receipt in &mut remaining.responses {
                if let Some(responses) = &mut receipt.responses {
                    responses.remove(&participant);
                }
            }
        }
        self.record("participantRevoked", None, Some(participant), Value::Null);
        // A synchronized prompt may be resolved by revoking its last unanswered recipient.
        if self.participants.is_empty() && matches!(self.status, Status::Running | Status::Paused) {
            self.status = Status::Cancelled;
            self.paused_at_ms = None;
            self.pause_reason = None;
            self.record("cancelled", None, None, json!({"reason":"noParticipants"}));
        }
        Ok(())
    }
}

pub(super) fn tally(responses: &BTreeMap<Uuid, Response>) -> BTreeMap<String, u64> {
    let mut scores = BTreeMap::new();
    for choice in responses
        .values()
        .filter_map(|response| response.value.as_ref().and_then(Value::as_str))
    {
        *scores.entry(choice.to_owned()).or_default() += 1;
    }
    scores
}

pub(super) fn visible_responses(responses: &BTreeMap<Uuid, Response>) -> BTreeMap<Uuid, Value> {
    responses
        .iter()
        .filter_map(|(&id, response)| response.value.clone().map(|value| (id, value)))
        .collect()
}
