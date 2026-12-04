use super::*;
use serde_json::{Value, json};
use uuid::Uuid;

fn player(id: u128) -> Uuid {
    Uuid::from_u128(id)
}

fn graph(nodes: Value, edges: Value, variables: Value) -> CompiledGraph {
    CompiledGraph::compile(json!({
        "version": 1, "registryVersion": 1, "entry": "start", "nodes": nodes,
        "edges": edges, "variables": variables
    }))
    .unwrap()
}

fn activation(state: &State, recipient: Uuid) -> String {
    state.player_view(recipient).unwrap()["interaction"]["activationId"]
        .as_str()
        .unwrap()
        .to_owned()
}

#[test]
fn individual_choices_sync_and_keep_future_secrets_off_player_payloads() {
    let graph = graph(
        json!([
            {"id":"start","op":"prompt","version":1,"params":{"title":"A destra o a sinistra?","kind":"choice","options":[{"id":"right","label":"Destra"},{"id":"left","label":"Sinistra"}]}},
            {"id":"secret","op":"reveal","version":1,"params":{"title":"Porta","secret":"LANTERNA BLU"}},
            {"id":"join","op":"sync","version":1,"params":{}},
            {"id":"end","op":"end","version":1,"params":{}}
        ]),
        json!([
            {"from":"start","port":"next","to":"join"},
            {"from":"start","port":"option:right","to":"secret"},
            {"from":"secret","port":"next","to":"join"},
            {"from":"join","port":"next","to":"end"}
        ]),
        json!([]),
    );
    let a = player(1);
    let b = player(2);
    let mut state = State::start(&graph, vec![a, b], 100).unwrap();
    let b_pick = activation(&state, b);
    state
        .apply(
            &graph,
            Actor::Player(b),
            Action::Respond {
                activation_id: b_pick,
                value: json!("left"),
            },
            110,
        )
        .unwrap();
    assert_eq!(state.player_view(b).unwrap()["status"], "running");
    let a_pick = activation(&state, a);
    state
        .apply(
            &graph,
            Actor::Player(a),
            Action::Respond {
                activation_id: a_pick,
                value: json!("right"),
            },
            120,
        )
        .unwrap();
    let a_reveal = activation(&state, a);
    assert!(
        !state
            .player_view(a)
            .unwrap()
            .to_string()
            .contains("LANTERNA BLU")
    );
    assert!(state.player_view(player(3)).is_none());
    assert!(
        state
            .apply(
                &graph,
                Actor::Player(b),
                Action::Reveal {
                    activation_id: a_reveal.clone(),
                    participant_id: None
                },
                130
            )
            .is_err()
    );
    state
        .apply(
            &graph,
            Actor::Player(a),
            Action::Reveal {
                activation_id: a_reveal,
                participant_id: None,
            },
            140,
        )
        .unwrap();
    let effect = state.pending_effects().into_iter().next().unwrap();
    assert_eq!(effect.recipients, vec![a]);
    let traced = state.staff_trace();
    let a_key = a.to_string();
    let b_key = b.to_string();
    assert_eq!(
        traced["participants"][&a_key]["completedNodes"],
        json!(["start"])
    );
    assert_eq!(
        traced["participants"][&b_key]["completedNodes"],
        json!(["start"])
    );
    let saved = serde_json::to_value(&state).unwrap();
    let mut state: State = serde_json::from_value(saved.clone()).unwrap();
    assert_eq!(state.staff_trace(), traced);
    assert_eq!(state.pending_effects()[0].id, effect.id);
    state
        .acknowledge_with_result(&graph, &effect.id, 150, None)
        .unwrap();
    assert_eq!(state.player_view(a).unwrap()["status"], "completed");
    let traced = state.staff_trace();
    assert_eq!(traced["partial"], false);
    assert_eq!(
        traced["participants"][&a_key],
        json!({
            "completedNodes":["start","secret","join","end"],
            "traversedEdges":[
                {"from":"start","port":"option:right","to":"secret"},
                {"from":"secret","port":"next","to":"join"},
                {"from":"join","port":"next","to":"end"}
            ]
        })
    );
    assert_eq!(
        traced["participants"][&b_key],
        json!({
            "completedNodes":["start","join","end"],
            "traversedEdges":[
                {"from":"start","port":"next","to":"join"},
                {"from":"join","port":"next","to":"end"}
            ]
        })
    );
    assert!(state.player_view(a).unwrap().get("trace").is_none());

    let mut legacy = saved;
    legacy.as_object_mut().unwrap().remove("trace");
    let mut legacy: State = serde_json::from_value(legacy).unwrap();
    legacy
        .acknowledge_with_result(&graph, &effect.id, 150, None)
        .unwrap();
    assert_eq!(legacy.staff_trace()["partial"], true);
    assert_eq!(
        legacy.staff_trace()["participants"][&a_key]["completedNodes"],
        json!(["secret", "join", "end"])
    );
    assert_eq!(
        legacy.staff_trace()["participants"][&b_key]["completedNodes"],
        json!(["join", "end"])
    );
    assert_eq!(legacy.player_view(a), state.player_view(a));
    assert_eq!(legacy.player_view(b), state.player_view(b));
    assert_eq!(
        state.player_view(a).unwrap()["reveals"][0]["secret"],
        "LANTERNA BLU"
    );
    assert!(
        !state
            .player_view(b)
            .unwrap()
            .to_string()
            .contains("LANTERNA BLU")
    );
}

#[test]
fn timed_private_vote_reopens_with_same_activation_and_picks_latest_answer() {
    let graph = graph(
        json!([
            {"id":"start","op":"prompt","version":1,"params":{"title":"Percorso","kind":"vote","options":[{"id":"a","label":"Via A"},{"id":"b","label":"Via B"}],"mode":"timed","timeoutMs":1000,"editable":true,"variable":"chosen"}},
            {"id":"end","op":"end","version":1,"params":{}}
        ]),
        json!([{"from":"start","port":"next","to":"end"},{"from":"start","port":"timeout","to":"end"}]),
        json!([{"id":"chosen","type":"text","scope":"group","initial":""}]),
    );
    let a = player(1);
    let b = player(2);
    let mut state = State::start(&graph, vec![a, b], 100).unwrap();
    let token = activation(&state, a);
    assert_eq!(token, activation(&state, b));
    for (time, value) in [(200, "a"), (300, "b")] {
        state
            .apply(
                &graph,
                Actor::Player(a),
                Action::Respond {
                    activation_id: token.clone(),
                    value: json!(value),
                },
                time,
            )
            .unwrap();
    }
    let b_view = state.player_view(b).unwrap();
    assert!(b_view["interaction"]["response"].is_null());
    assert!(b_view["interaction"].get("responses").is_none());
    state
        .apply(&graph, Actor::Staff, Action::Pause, 400)
        .unwrap();
    assert_eq!(state.next_wake_ms(), Some(2_592_000_100));
    state
        .apply(&graph, Actor::Staff, Action::Resume, 2400)
        .unwrap();
    assert_eq!(activation(&state, a), token);
    assert_eq!(state.next_wake_ms(), Some(3100));
    state.tick(&graph, 3100);
    assert_eq!(state.player_view(a).unwrap()["status"], "completed");
    assert_eq!(state.staff_view()["variables"]["group"]["chosen"], "b");
    assert!(
        state
            .apply(
                &graph,
                Actor::Player(a),
                Action::Respond {
                    activation_id: token,
                    value: json!("a")
                },
                3101
            )
            .is_err()
    );
}

#[test]
fn effect_error_is_retryable_and_sequence_waits_for_domain_completion() {
    let graph = graph(
        json!([
            {"id":"start","op":"publish","version":1,"params":{"documentId":player(11),"versionId":player(12),"waitForCompletion":true}},
            {"id":"end","op":"end","version":1,"params":{}}
        ]),
        json!([{"from":"start","port":"next","to":"end"},{"from":"start","port":"interrupted","to":"end"}]),
        json!([]),
    );
    let a = player(1);
    let mut state = State::start(&graph, vec![a], 100).unwrap();
    let effect = state.pending_effects()[0].clone();
    state
        .fail_effect_with_code(
            &effect.id,
            "authorization_revoked",
            "Autorizzazione scaduta",
        )
        .unwrap();
    assert!(state.pending_effects().is_empty());
    assert!(state.conflicted_recipients(None).is_empty());
    state
        .fail_effect_with_code(&effect.id, "program_conflict", "Program sostituito")
        .unwrap();
    assert_eq!(
        state.conflicted_recipients(Some(&effect.activation_id)),
        vec![a]
    );
    assert!(state.conflicted_recipients(Some("altro")).is_empty());
    state
        .apply(
            &graph,
            Actor::Staff,
            Action::Retry {
                activation_id: effect.activation_id.clone(),
            },
            200,
        )
        .unwrap();
    assert_eq!(state.pending_effects()[0].id, effect.id);
    state
        .acknowledge_with_result(&graph, &effect.id, 210, None)
        .unwrap();
    state
        .acknowledge_with_result(&graph, &effect.id, 215, None)
        .unwrap();
    assert_eq!(
        state
            .take_events()
            .iter()
            .filter(|event| event.kind == "effectApplied")
            .count(),
        1
    );
    assert!(state.pending_effects().is_empty());
    assert_eq!(state.player_view(a).unwrap()["status"], "running");
    assert!(
        state
            .apply(
                &graph,
                Actor::Player(a),
                Action::SequenceResult {
                    activation_id: effect.activation_id.clone(),
                    participant_id: None,
                    value: SequenceResult::Finished
                },
                220
            )
            .is_err()
    );
    state
        .apply(
            &graph,
            Actor::Staff,
            Action::SequenceResult {
                activation_id: effect.activation_id,
                participant_id: None,
                value: SequenceResult::Interrupted,
            },
            230,
        )
        .unwrap();
    assert_eq!(state.player_view(a).unwrap()["status"], "completed");
}

#[test]
fn rejects_automatic_cycles_before_starting() {
    let issues = CompiledGraph::compile(json!({
        "version":1,"registryVersion":1,"entry":"start",
        "nodes":[{"id":"start","op":"set","version":1,"params":{"variable":"found","value":true}}],
        "edges":[{"from":"start","port":"next","to":"start"}],
        "variables":[{"id":"found","type":"boolean","scope":"group","initial":false}]
    }))
    .err()
    .unwrap();
    assert!(issues.iter().any(|issue| issue.code == "cyclic_graph"));
}

#[test]
fn budget_stops_a_valid_graph_when_individual_fanout_exceeds_runtime_limit() {
    let mut nodes = vec![
        json!({"id":"start","op":"branch","version":1,"params":{"condition":{"variable":"found","operator":"eq","value":true}}}),
    ];
    let mut edges = vec![
        json!({"from":"start","port":"yes","to":"n0"}),
        json!({"from":"start","port":"no","to":"n0"}),
    ];
    for index in 0..50 {
        nodes.push(json!({"id":format!("n{index}"),"op":"set","version":1,"params":{"variable":"found","value":true}}));
        edges.push(json!({"from":format!("n{index}"),"port":"next","to":format!("n{}",index+1)}));
    }
    nodes.push(json!({"id":"n50","op":"end","version":1,"params":{}}));
    let graph = graph(
        json!(nodes),
        json!(edges),
        json!([{"id":"found","type":"boolean","scope":"player","initial":false}]),
    );
    let mut state = State::start(&graph, (1..=90).map(player).collect(), 100).unwrap();
    for _ in 0..100 {
        state.tick(&graph, 100);
    }
    assert_eq!(state.staff_view()["status"], "failed");
    assert_eq!(state.staff_view()["error"]["code"], "step_budget");
}

#[test]
fn rejects_wrong_variable_type_and_branch_port() {
    let issue = CompiledGraph::compile(json!({
        "version":1,"registryVersion":1,"entry":"start",
        "nodes":[{"id":"start","op":"set","version":1,"params":{"variable":"count","value":"one"}}],
        "edges":[{"from":"start","port":"unrelated","to":"start"}],
        "variables":[{"id":"count","type":"number","scope":"group","initial":0}]
    }))
    .err()
    .unwrap();
    assert!(
        issue
            .iter()
            .all(|issue| issue.node_id.as_deref() == Some("start"))
    );
    assert!(issue.iter().any(|issue| issue.code == "invalid_parameter"));
    assert!(issue.iter().any(|issue| issue.code == "invalid_port"));
}

#[test]
fn sequence_wait_uses_each_recipients_authoritative_result() {
    let graph = graph(
        json!([
            {"id":"start","op":"publish","version":1,"params":{"documentId":player(11),"versionId":player(12),"waitForCompletion":true}},
            {"id":"normal","op":"prompt","version":1,"params":{"title":"Finale naturale","kind":"confirm"}},
            {"id":"interrupted","op":"prompt","version":1,"params":{"title":"Alternativa","kind":"confirm"}},
            {"id":"end","op":"end","version":1,"params":{}}
        ]),
        json!([
            {"from":"start","port":"next","to":"normal"},{"from":"start","port":"interrupted","to":"interrupted"},
            {"from":"normal","port":"next","to":"end"},{"from":"interrupted","port":"next","to":"end"}
        ]),
        json!([]),
    );
    let a = player(1);
    let b = player(2);
    let mut state = State::start(&graph, vec![a, b], 100).unwrap();
    let effect = state.pending_effects()[0].clone();
    state
        .acknowledge_with_result(&graph, &effect.id, 100, Some(player(20)))
        .unwrap();
    state
        .apply(
            &graph,
            Actor::Staff,
            Action::SequenceResult {
                activation_id: effect.activation_id.clone(),
                participant_id: Some(a),
                value: SequenceResult::Interrupted,
            },
            110,
        )
        .unwrap();
    let saved = serde_json::to_value(&state).unwrap();
    let mut state: State = serde_json::from_value(saved).unwrap();
    state
        .apply(
            &graph,
            Actor::Staff,
            Action::SequenceResult {
                activation_id: effect.activation_id,
                participant_id: Some(b),
                value: SequenceResult::Finished,
            },
            120,
        )
        .unwrap();
    assert_eq!(
        state.player_view(a).unwrap()["interaction"]["title"],
        "Alternativa"
    );
    assert_eq!(
        state.player_view(b).unwrap()["interaction"]["title"],
        "Finale naturale"
    );
}

#[test]
fn dungeon_master_correction_and_player_abstention_keep_private_choice_until_close() {
    let graph = graph(
        json!([
            {"id":"start","op":"prompt","version":1,"params":{"title":"Attraversamento","kind":"vote","options":[{"id":"a","label":"Ponte"},{"id":"b","label":"Guado"}],"mode":"dm","allowAbstain":true,"variable":"chosen"}},
            {"id":"end","op":"end","version":1,"params":{}}
        ]),
        json!([{"from":"start","port":"next","to":"end"}]),
        json!([{"id":"chosen","type":"text","scope":"group","initial":""}]),
    );
    let a = player(1);
    let b = player(2);
    let mut state = State::start(&graph, vec![a, b], 100).unwrap();
    let token = activation(&state, a);
    state
        .apply(
            &graph,
            Actor::Player(a),
            Action::Respond {
                activation_id: token.clone(),
                value: json!("a"),
            },
            110,
        )
        .unwrap();
    state
        .apply(
            &graph,
            Actor::Player(b),
            Action::Abstain {
                activation_id: token.clone(),
            },
            120,
        )
        .unwrap();
    state
        .apply(
            &graph,
            Actor::Staff,
            Action::Correct {
                activation_id: token.clone(),
                participant_id: a,
                value: json!("b"),
            },
            130,
        )
        .unwrap();
    assert!(
        state.player_view(b).unwrap()["interaction"]
            .get("responses")
            .is_none()
    );
    assert_eq!(
        state.player_view(b).unwrap()["interaction"]["responseStatus"],
        "abstained"
    );
    state
        .apply(
            &graph,
            Actor::Staff,
            Action::Close {
                activation_id: token,
                value: None,
            },
            140,
        )
        .unwrap();
    assert_eq!(state.staff_view()["variables"]["group"]["chosen"], "b");
    assert_eq!(
        state.player_view(a).unwrap()["responses"][0]["response"],
        "b"
    );
    assert_eq!(
        state.player_view(b).unwrap()["responses"][0]["status"],
        "abstained"
    );
    state
        .apply(
            &graph,
            Actor::Staff,
            Action::Revoke { participant_id: a },
            150,
        )
        .unwrap();
    assert!(state.player_view(a).is_none());
}

#[test]
fn typed_expression_groups_and_arithmetic_route_by_values_without_coercion() {
    let graph = graph(
        json!([
            {"id":"start","op":"set","version":1,"params":{"variable":"score","value":2,"operation":"increment"}},
            {"id":"gate","op":"branch","version":1,"params":{"condition":{"operator":"and","conditions":[{"variable":"score","operator":"gte","value":3},{"operator":"or","conditions":[{"variable":"code","operator":"exists"},{"variable":"keys","operator":"contains","value":"north"}]}]}}},
            {"id":"correct","op":"prompt","version":1,"params":{"title":"Percorso corretto","kind":"confirm"}},
            {"id":"end","op":"end","version":1,"params":{}}
        ]),
        json!([
            {"from":"start","port":"next","to":"gate"},{"from":"gate","port":"yes","to":"correct"},
            {"from":"gate","port":"no","to":"end"},{"from":"correct","port":"next","to":"end"}
        ]),
        json!([
            {"id":"score","type":"integer","scope":"instance","initial":1},
            {"id":"code","type":"text","scope":"group"},
            {"id":"keys","type":"choiceSet","scope":"group","initial":["north"]}
        ]),
    );
    let state = State::start(&graph, vec![player(1)], 100).unwrap();
    assert_eq!(
        state.player_view(player(1)).unwrap()["interaction"]["title"],
        "Percorso corretto"
    );
    assert_eq!(state.staff_view()["variables"]["group"]["score"], 3);
}

#[test]
fn unset_comparison_reports_a_configuration_failure_without_picking_a_branch() {
    let graph = graph(
        json!([
            {"id":"start","op":"branch","version":1,"params":{"condition":{"variable":"code","operator":"eq","value":""}}},
            {"id":"end","op":"end","version":1,"params":{}}
        ]),
        json!([{"from":"start","port":"yes","to":"end"},{"from":"start","port":"no","to":"end"}]),
        json!([{"id":"code","type":"text","scope":"group"}]),
    );
    let state = State::start(&graph, vec![player(1)], 100).unwrap();
    assert_eq!(state.staff_view()["status"], "failed");
    assert_eq!(state.staff_view()["error"]["code"], "missing_value");
}

#[test]
fn a_tied_vote_freezes_at_deadline_until_the_dungeon_master_selects_an_outcome() {
    let graph = graph(
        json!([
            {"id":"start","op":"prompt","version":1,"params":{"title":"Percorso","kind":"vote","options":[{"id":"a","label":"Ponte"},{"id":"b","label":"Guado"}],"mode":"timed","timeoutMs":1000,"timeoutPolicy":"received","editable":true,"variable":"chosen"}},
            {"id":"end","op":"end","version":1,"params":{}}
        ]),
        json!([{"from":"start","port":"next","to":"end"}]),
        json!([{"id":"chosen","type":"choice","scope":"group"}]),
    );
    let a = player(1);
    let b = player(2);
    let mut state = State::start(&graph, vec![a, b], 100).unwrap();
    let token = activation(&state, a);
    for (participant, choice) in [(a, "a"), (b, "b")] {
        state
            .apply(
                &graph,
                Actor::Player(participant),
                Action::Respond {
                    activation_id: token.clone(),
                    value: json!(choice),
                },
                200,
            )
            .unwrap();
    }
    state.tick(&graph, 1100);
    let key = a.to_string();
    assert_eq!(
        state.staff_trace()["participants"][&key]["traversedEdges"],
        json!([])
    );
    assert_eq!(state.staff_view()["paths"][0]["resolutionReason"], "tie");
    assert_eq!(
        state.staff_view()["variables"]["group"]["chosen"],
        Value::Null
    );
    assert!(
        state
            .apply(
                &graph,
                Actor::Player(a),
                Action::Respond {
                    activation_id: token.clone(),
                    value: json!("b")
                },
                1101
            )
            .is_err()
    );
    state
        .apply(
            &graph,
            Actor::Staff,
            Action::Close {
                activation_id: token.clone(),
                value: Some(json!("b")),
            },
            1110,
        )
        .unwrap();
    assert_eq!(
        state.staff_trace()["participants"][&key]["traversedEdges"],
        json!([{"from":"start","port":"next","to":"end"}])
    );
    assert_eq!(
        state.staff_trace()["participants"][b.to_string()]["completedNodes"],
        json!(["start", "end"])
    );
    assert_eq!(state.staff_view()["variables"]["group"]["chosen"], "b");
    state
        .apply(
            &graph,
            Actor::Staff,
            Action::Correct {
                activation_id: token,
                participant_id: a,
                value: json!("b"),
            },
            1120,
        )
        .unwrap();
    assert_eq!(
        state.player_view(a).unwrap()["responses"][0]["response"],
        "a"
    );
    assert_eq!(
        state.player_view(a).unwrap()["responses"][0]["correctedResponse"],
        "b"
    );
    assert!(
        state
            .take_events()
            .iter()
            .any(|event| event.kind == "responseCorrected")
    );
}

#[test]
fn physical_roll_uses_authoritative_total_and_manual_confirmation_without_disclosing_dc() {
    let graph = graph(
        json!([
            {"id":"start","op":"roll","version":1,"params":{"title":"Il sigillo del corvo","rollKind":"skill","stat":"arcana","modifier":4,"dc":15,"resolution":"dm","variable":"check"}},
            {"id":"success","op":"reveal","version":1,"params":{"title":"Sigillo","secret":"Il corvo riconosce il suo custode","mode":"immediate"}},
            {"id":"failure","op":"prompt","version":1,"params":{"title":"Il sigillo resta immobile","kind":"confirm"}},
            {"id":"end","op":"end","version":1,"params":{}}
        ]),
        json!([
            {"from":"start","port":"success","to":"success"},{"from":"start","port":"failure","to":"failure"},
            {"from":"success","port":"next","to":"end"},{"from":"failure","port":"next","to":"end"}
        ]),
        json!([{"id":"check","type":"rollResult","scope":"player"}]),
    );
    let a = player(1);
    let b = player(2);
    let mut state = State::start(&graph, vec![a, b], 100).unwrap();
    let first = state
        .pending_effects()
        .into_iter()
        .find(|effect| effect.recipients == [a])
        .unwrap();
    let second = state
        .pending_effects()
        .into_iter()
        .find(|effect| effect.recipients == [b])
        .unwrap();
    state
        .acknowledge_with_result(&graph, &first.id, 100, Some(player(10)))
        .unwrap();
    state
        .acknowledge_with_result(&graph, &second.id, 100, Some(player(20)))
        .unwrap();
    assert!(
        state.player_view(a).unwrap()["interaction"]
            .get("dc")
            .is_none()
    );
    assert!(
        !state
            .player_view(b)
            .unwrap()
            .to_string()
            .contains("Il corvo riconosce")
    );
    for (effect, participant_id, value) in [(&first, a, 17), (&second, b, 13)] {
        state
            .apply(
                &graph,
                Actor::Staff,
                Action::RollResult {
                    activation_id: effect.activation_id.clone(),
                    participant_id,
                    value,
                },
                110,
            )
            .unwrap();
        assert_eq!(
            state.player_view(participant_id).unwrap()["interaction"]["awaitingConfirmation"],
            true
        );
        state
            .apply(
                &graph,
                Actor::Staff,
                Action::Close {
                    activation_id: effect.activation_id.clone(),
                    value: None,
                },
                120,
            )
            .unwrap();
    }
    let reveal = state.pending_effects()[0].clone();
    state
        .acknowledge_with_result(&graph, &reveal.id, 130, None)
        .unwrap();
    assert_eq!(reveal.recipients, vec![a]);
    assert_eq!(
        state.player_view(b).unwrap()["interaction"]["title"],
        "Il sigillo resta immobile"
    );
    let after = state.staff_view();
    assert_eq!(
        after["participants"][1]["variables"]["check"],
        json!({"total":13,"outcome":"failure"})
    );
    state
        .apply(
            &graph,
            Actor::Staff,
            Action::RollResult {
                activation_id: second.activation_id,
                participant_id: b,
                value: 20,
            },
            140,
        )
        .unwrap();
    assert_eq!(
        state.player_view(b).unwrap()["responses"][0]["correctedResponse"],
        20
    );
    assert_eq!(
        state.staff_view()["participants"][1]["variables"]["check"],
        json!({"total":13,"outcome":"failure"})
    );
    assert!(state.pending_effects().is_empty());
}

#[test]
fn dungeon_master_reveals_to_one_recipient_without_granting_the_rest_access() {
    let graph = graph(
        json!([
            {"id":"start","op":"reveal","version":1,"params":{"mode":"dm","kind":"document","title":"Il cartografo","documentId":player(11),"versionId":player(12),"surface":"overlay","animation":"unfold","durationMs":800}},
            {"id":"end","op":"end","version":1,"params":{}}
        ]),
        json!([{"from":"start","port":"next","to":"end"}]),
        json!([]),
    );
    let a = player(1);
    let b = player(2);
    let mut state = State::start(&graph, vec![a, b], 100).unwrap();
    let token = activation(&state, a);
    state
        .apply(
            &graph,
            Actor::Staff,
            Action::Reveal {
                activation_id: token.clone(),
                participant_id: Some(a),
            },
            110,
        )
        .unwrap();
    let effect = state.pending_effects()[0].clone();
    assert_eq!(effect.recipients, vec![a]);
    assert!(
        state.player_view(a).unwrap()["reveals"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    state
        .acknowledge_with_result(&graph, &effect.id, 120, Some(player(20)))
        .unwrap();
    let a_view = state.player_view(a).unwrap();
    assert_eq!(a_view["reveals"][0]["publicationId"], json!(player(20)));
    assert_eq!(a_view["reveals"][0]["revealedAtMs"], 120);
    assert_eq!(a_view["reveals"][0]["durationMs"], 800);
    assert_eq!(activation(&state, b), token);
    assert!(
        !state
            .player_view(b)
            .unwrap()
            .to_string()
            .contains(&player(20).to_string())
    );
}

#[test]
fn a_condition_wait_can_only_be_resolved_through_its_declared_typed_variables() {
    let graph = graph(
        json!([
            {"id":"start","op":"wait","version":1,"params":{"kind":"condition","condition":{"variable":"gate","operator":"eq","value":true}}},
            {"id":"end","op":"end","version":1,"params":{}}
        ]),
        json!([{"from":"start","port":"next","to":"end"}]),
        json!([
            {"id":"gate","type":"boolean","scope":"group","initial":false},
            {"id":"other","type":"boolean","scope":"group","initial":false}
        ]),
    );
    let mut state = State::start(&graph, vec![player(1)], 100).unwrap();
    let view = state.staff_view();
    let token = view["paths"][0]["activationId"].as_str().unwrap();
    assert_eq!(
        view["paths"][0]["editableVariables"],
        json!([{"id":"gate","type":"boolean","value":false}])
    );
    let update = |variable, value| {
        serde_json::from_value(json!({
            "action":"updateVariable","activationId":token,"value":{"variable":variable,"value":value}
        }))
    };
    assert!(update("gate", json!(true)).is_ok());
    assert!(
        state
            .apply(
                &graph,
                Actor::Staff,
                update("other", json!(true)).unwrap(),
                110
            )
            .is_err()
    );
    assert!(
        state
            .apply(&graph, Actor::Staff, update("gate", json!(1)).unwrap(), 120)
            .is_err()
    );
    assert!(
        state
            .apply(
                &graph,
                Actor::Player(player(1)),
                update("gate", json!(true)).unwrap(),
                130
            )
            .is_err()
    );
    state
        .apply(
            &graph,
            Actor::Staff,
            update("gate", json!(true)).unwrap(),
            140,
        )
        .unwrap();
    assert_eq!(state.status(), "completed");
}

#[test]
fn revoking_the_authority_freezes_due_progress_until_an_explicit_resume() {
    let graph = graph(
        json!([
            {"id":"start","op":"wait","version":1,"params":{"kind":"duration","durationMs":100}},
            {"id":"end","op":"end","version":1,"params":{}}
        ]),
        json!([{"from":"start","port":"next","to":"end"}]),
        json!([]),
    );
    let mut state = State::start(&graph, vec![player(1)], 100).unwrap();
    state.suspend_authority(250);
    assert_eq!(state.staff_view()["pauseReason"], "authorization_revoked");
    assert_eq!(state.staff_view()["paths"][0]["waiting"], "duration");
    assert!(
        !state
            .player_view(player(1))
            .unwrap()
            .to_string()
            .contains("authorization_revoked")
    );
    state.tick(&graph, 1000);
    assert_eq!(state.status(), "paused");
    state
        .apply(&graph, Actor::Staff, Action::Resume, 1000)
        .unwrap();
    assert_eq!(state.status(), "completed");
    assert_eq!(state.staff_view()["pauseReason"], Value::Null);
}

#[test]
fn incompatible_group_barriers_are_rejected_before_publication() {
    let issues = CompiledGraph::compile(json!({
        "version":1,"registryVersion":1,"entry":"start",
        "nodes":[
            {"id":"start","op":"prompt","version":1,"params":{"title":"Dove andare?","kind":"choice","options":[{"id":"a","label":"Prima porta"},{"id":"b","label":"Seconda porta"}]}},
            {"id":"one","op":"sync","version":1,"params":{}},
            {"id":"two","op":"sync","version":1,"params":{}},
            {"id":"end","op":"end","version":1,"params":{}}
        ],
        "edges":[
            {"from":"start","port":"next","to":"one"},{"from":"start","port":"option:b","to":"two"},
            {"from":"one","port":"next","to":"end"},{"from":"two","port":"next","to":"end"}
        ],"variables":[]
    })).err().unwrap();
    assert!(issues.iter().any(
        |issue| issue.code == "incompatible_sync" && issue.node_id.as_deref() == Some("start")
    ));
}

#[test]
fn an_aggregate_vote_is_projected_after_closing_and_without_individual_ballots() {
    let graph = graph(
        json!([
            {"id":"start","op":"prompt","version":1,"params":{"title":"Percorso","kind":"vote","options":[{"id":"a","label":"Ponte"},{"id":"b","label":"Guado"}],"mode":"group","visibility":"aggregate"}},
            {"id":"end","op":"end","version":1,"params":{}}
        ]),
        json!([{"from":"start","port":"next","to":"end"}]),
        json!([]),
    );
    let a = player(1);
    let b = player(2);
    let c = player(3);
    let mut state = State::start(&graph, vec![a, b, c], 100).unwrap();
    let token = activation(&state, a);
    for (participant, value) in [(a, "a"), (b, "a"), (c, "b")] {
        state
            .apply(
                &graph,
                Actor::Player(participant),
                Action::Respond {
                    activation_id: token.clone(),
                    value: json!(value),
                },
                200,
            )
            .unwrap();
        assert!(
            state.player_view(a).unwrap()["interaction"]
                .get("aggregate")
                .is_none()
        );
    }
    let view = state.player_view(a).unwrap();
    assert_eq!(view["responses"][0]["aggregate"], json!({"a":2,"b":1}));
    assert!(view["responses"][0].get("responses").is_none());
    assert_eq!(view["responses"][0]["response"], "a");
    assert!(!view.to_string().contains(&b.to_string()));
}
