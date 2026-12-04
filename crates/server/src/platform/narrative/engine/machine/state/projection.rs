use super::{
    actions::{tally, visible_responses},
    *,
};

// Keep the player payload assembled field by field. Durable state includes unrevealed data.

impl State {
    pub fn player_view(&self, participant_id: Uuid) -> Option<Value> {
        let participant = self.participants.get(&participant_id)?;
        let path = self
            .paths
            .values()
            .find(|path| path.participants.contains(&participant_id));
        let status = if matches!(self.status, Status::Running | Status::Paused)
            && path.is_some_and(|path| matches!(path.waiting, Waiting::Ended))
        {
            Status::Completed
        } else {
            self.status
        };
        let interaction = if matches!(status, Status::Running | Status::Paused) {
            path.and_then(|path| self.interaction(path, participant_id))
        } else {
            None
        };
        Some(json!({
            "status": status,
            "interaction": interaction,
            "reveals": participant.reveals,
            "responses": participant.responses.iter().map(public_response).collect::<Vec<_>>(),
        }))
    }

    fn interaction(&self, path: &Path, participant_id: Uuid) -> Option<Value> {
        let activation_id = path.activation_id.as_ref()?;
        let running = self.status == Status::Running;
        match &path.waiting {
            Waiting::Prompt {
                prompt,
                deadline_at_ms,
                responses,
                resolution,
            } => {
                let mut value = json!({
                    "activationId":activation_id,
                    "type":"prompt",
                    "title":prompt.title,
                    "description":prompt.description,
                    "kind":prompt.kind,
                    "options":prompt.options,
                    "response":responses.get(&participant_id).and_then(|response| response.value.as_ref()),
                    "responseStatus":responses.get(&participant_id).map(|response| response.status),
                    "allowAbstain":prompt.allow_abstain,
                    "allowDecline":prompt.allow_decline,
                    "editable":prompt.editable,
                    "minSelections":prompt.min_selections,"maxSelections":prompt.max_selections,
                    "canRespond":running && resolution.is_none() && (!responses.contains_key(&participant_id) || prompt.editable),
                    "resolutionReason":resolution,
                    "mode":prompt.mode,
                    "visibility":prompt.visibility,
                    "deadlineAtMs":deadline_at_ms,
                });
                match prompt.visibility {
                    VoteVisibility::Private => {}
                    VoteVisibility::Aggregate => {
                        let aggregate = tally(responses);
                        if resolution.is_some() && aggregate.values().sum::<u64>() >= 3 {
                            value["aggregate"] = json!(aggregate);
                        }
                    }
                    VoteVisibility::Individual => {
                        value["responses"] = json!(visible_responses(responses))
                    }
                }
                Some(value)
            }
            Waiting::Reveal { reveal } => Some(json!({
                "activationId":activation_id,
                "type":"reveal",
                "title":reveal.title,
                "description":reveal.description,
                "kind":reveal.kind,
                "mode":reveal.mode,
                "surface":reveal.surface,
                "animation":reveal.animation,
                "durationMs":reveal.duration_ms,
                "canRespond":running && reveal.mode == RevealMode::Player,
            })),
            Waiting::Roll {
                roll,
                roll_id,
                deadline_at_ms,
                total,
            } => {
                let mut value = json!({
                    "activationId":activation_id,
                    "type":"roll",
                    "title":roll.title,
                    "description":roll.description,
                    "kind":roll.roll_kind,
                    "rollId":roll_id,
                    "modifier":roll.modifier,
                    "advantage":roll.advantage,
                    "deadlineAtMs":deadline_at_ms,
                    "canRespond":running && total.is_none(),
                    "response":total,
                    "awaitingConfirmation":total.is_some(),
                });
                if roll.dc_visibility == "public" {
                    value["dc"] = json!(roll.dc);
                }
                Some(value)
            }
            _ => None,
        }
    }

    pub fn staff_view(&self) -> Value {
        let paths: Vec<_> = self.paths.iter().map(|(id, path)| {
            let mut view = json!({"id":id,"nodeId":path.node_id,"participants":path.participants,"activationId":path.activation_id});
            let phase = match &path.waiting {
                Waiting::Ready => "ready",
                Waiting::Prompt { prompt, deadline_at_ms, responses, resolution } => {
                    view["title"] = json!(prompt.title);
                    view["kind"] = json!(prompt.kind);
                    view["mode"] = json!(prompt.mode);
                    view["options"] = json!(prompt.options);
                    view["responses"] = json!(visible_responses(responses));
                    view["responseStatuses"] = json!(responses.iter().map(|(id, response)| (id, response.status)).collect::<BTreeMap<_,_>>());
                    view["quorum"] = json!(prompt.quorum);
                    view["minimumVotes"] = json!(prompt.min_votes);
                    view["resolutionReason"] = json!(resolution);
                    view["deadlineAtMs"] = json!(deadline_at_ms);
                    "prompt"
                }
                Waiting::Reveal { reveal } => {
                    view["title"] = json!(reveal.title);
                    view["mode"] = json!(reveal.mode);
                    "reveal"
                }
                Waiting::Roll { roll, roll_id, deadline_at_ms, total } => {
                    view["title"] = json!(roll.title);
                    view["rollId"] = json!(roll_id);
                    view["dc"] = json!(roll.dc);
                    view["total"] = json!(total);
                    view["awaitingConfirmation"] = json!(total.is_some());
                    view["suggestedOutcome"] = json!(total.map(|total| if total >= roll.dc { "success" } else { "failure" }));
                    view["deadlineAtMs"] = json!(deadline_at_ms);
                    "roll"
                }
                Waiting::Sequence { publication_id, outcomes } => {
                    view["publicationId"] = json!(publication_id);
                    view["outcomes"] = json!(outcomes);
                    "sequence"
                }
                Waiting::Effect { effect, error, .. } => {
                    view["effectId"] = json!(effect.id);
                    view["error"] = json!(error.as_ref().map(|error| &error.message));
                    view["errorCode"] = json!(error.as_ref().map(|error| &error.code));
                    "effect"
                }
                Waiting::Duration { deadline_at_ms } => {
                    view["deadlineAtMs"] = json!(deadline_at_ms);
                    "duration"
                }
                Waiting::Event { event } => {
                    view["event"] = json!(event);
                    "event"
                }
                Waiting::Condition { condition, editable } => {
                    view["condition"] = json!(condition);
                    view["editableVariables"] = json!(editable.iter().map(|variable| {
                        let value = match variable.scope {
                            Scope::Group => self.variables.get(&variable.id),
                            Scope::Player => path.participants.first().and_then(|participant| self.participants[participant].variables.get(&variable.id)),
                        };
                        json!({"id":variable.id,"type":variable.kind,"value":value})
                    }).collect::<Vec<_>>());
                    "condition"
                }
                Waiting::Dm => "dm",
                Waiting::Sync => "sync",
                Waiting::Ended => "ended",
            };
            view["waiting"] = json!(phase);
            view
        }).collect();
        let participants: Vec<_> = self.participants.iter().map(|(id, participant)| json!({
            "participantId":id,"view":self.player_view(*id),"variables":participant.variables,
                    "correctableResponses":participant.responses.iter().filter(|receipt| receipt.status == ResponseStatus::Answered && receipt.response.is_some()).map(|receipt| {
                        let mut view = public_response(receipt);
                        match receipt.source {
                            ReceiptSource::Prompt { kind } => {
                                view["correctionKind"] = json!("prompt");
                                view["kind"] = json!(kind);
                            }
                            ReceiptSource::Roll { roll_id } => {
                                view["correctionKind"] = json!("roll");
                                view["rollId"] = json!(roll_id);
                            }
                        }
                        view
                    }).collect::<Vec<_>>(),
        })).collect();
        json!({
            "status":self.status,
            "pauseReason":self.pause_reason,
            "paths":paths,
            "participants":participants,
            "variables":{"group":self.variables},
            "nextWakeAtMs":self.next_wake_ms(),
            "expiresAtMs":self.expires_at_ms,
            "error":self.error,
        })
    }

    pub fn staff_trace(&self) -> Value {
        self.trace.view(self.participants.keys().copied())
    }
}

fn public_response(receipt: &ResponseReceipt) -> Value {
    let mut value = json!({
        "activationId":receipt.activation_id,"title":receipt.title,"response":receipt.response,
        "status":receipt.status,"options":receipt.options,
    });
    if let Some(corrected) = &receipt.corrected_response {
        value["correctedResponse"] = corrected.clone();
    }
    if let Some(aggregate) = &receipt.aggregate {
        value["aggregate"] = json!(aggregate);
    }
    if let Some(responses) = &receipt.responses {
        value["responses"] = json!(responses);
    }
    value
}
