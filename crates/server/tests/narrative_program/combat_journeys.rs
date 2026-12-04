use super::combat::{apply, command, send, snapshot};
use super::*;

async fn opened(f: &Fixture) {
    let r = call(
        &f.app,
        &f.dm,
        Method::POST,
        &format!("{}/sessions", f.base),
        Some(json!({})),
    )
    .await;
    assert_eq!(r.status(), StatusCode::OK);
}
fn participant<'a>(view: &'a Value, name: &str) -> &'a Value {
    view["active"]["participants"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["name"] == name)
        .unwrap()
}
fn row_for<'a>(view: &'a Value, id: &Value) -> &'a Value {
    view["active"]["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["members"].as_array().unwrap().contains(id))
        .unwrap()
}
#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn discovery_follows_real_turns_and_damage_stays_individual(db: PgPool) {
    let f = Fixture::new(&db).await;
    opened(&f).await;
    let seed = json!({"name":"Guardiano","kind":"enemy","quantity":2,"maxHp":36,"group":"Guardiani","visibility":{"identity":true,"initiative":true,"health":true}});
    let pc = f.players[0].character.unwrap();
    let data = json!({"title":"La torre","notes":"Solo per chi conduce","mode":"discover","creatures":[seed]});
    let def = apply(&f, &f.dm, "saveDefinition", data.clone()).await;
    let view = snapshot(&f, &f.dm).await;
    let mut dup = command(&view, "duplicateDefinition", json!({"id":def["id"]}));
    dup["expectedRevision"] = def["revision"].clone();
    assert_eq!(send(&f, &f.dm, &dup).await.status(), StatusCode::OK);
    apply(
        &f,
        &f.dm,
        "startEncounter",
        json!({"definitionId":def["id"],"definitionRevision":def["revision"],"characters":[pc]}),
    )
    .await;
    let view = snapshot(&f, &f.dm).await;
    let mut edit = data;
    edit["id"] = def["id"].clone();
    edit["title"] = json!("Altra torre");
    let mut cmd = command(&view, "saveDefinition", edit);
    cmd["expectedRevision"] = def["revision"].clone();
    assert_eq!(send(&f, &f.dm, &cmd).await.status(), StatusCode::OK);
    let enemy = participant(&view, "Guardiano 1");
    let enemy_id = enemy["id"].clone();
    let group = row_for(&view, &enemy_id)["id"].clone();
    let player_row = row_for(&view, &participant(&view, "Viandante 0")["id"])["id"].clone();
    apply(&f, &f.dm, "requestInitiative", json!({})).await;
    let dm_view = snapshot(&f, &f.dm).await;
    let roll = &dm_view["active"]["rollId"];
    assert!(roll.is_string());
    let path = format!("/rolls/{}/{}", roll.as_str().unwrap(), pc);
    let player = &f.players[0];
    let player_view = snapshot(&f, player).await;
    let answer = json!({"protocolVersion":1,"commandId":Uuid::new_v4(),"expectedMembershipEpoch":player_view["membershipEpoch"],"expectedRevision":1,"action":"answer","total":16});
    for _ in 0..2 {
        let r = f
            .api(player, Method::PUT, &path, Some(answer.clone()))
            .await;
        let st = r.status();
        assert_eq!(st, StatusCode::OK, "{}", body(r).await);
    }
    let dm_view = snapshot(&f, &f.dm).await;
    assert_eq!(dm_view["active"]["title"], "La torre");
    assert_eq!(
        row_for(&dm_view, &participant(&view, "Viandante 0")["id"])["total"],
        16
    );
    apply(&f, &f.dm, "initiative", json!({"rowId":group,"total":12})).await;
    apply(&f, &f.dm, "startTurns", json!({})).await;
    let before = snapshot(&f, player).await;
    assert_eq!(before["active"]["currentRow"], player_row);
    assert!(!before.to_string().contains("Guardiano"));
    apply(&f, &f.dm, "nextTurn", json!({})).await;
    assert_eq!(snapshot(&f, player).await["active"]["currentRow"], group);
    apply(&f, &f.dm, "previousTurn", json!({})).await;
    assert_eq!(
        participant(&snapshot(&f, player).await, "Guardiano 1")["health"],
        "In salute"
    );
    for (n, expected) in [
        (25, Some("In salute")),
        (24, Some("Ferito")),
        (13, Some("Ferito")),
        (12, Some("Morente")),
        (0, Some("Morente")),
    ] {
        apply(
            &f,
            &f.dm,
            "creatureHp",
            json!({"participantId":enemy_id,"operation":{"kind":"setCurrent","current":n}}),
        )
        .await;
        let snapshot = snapshot(&f, player).await;
        let p = participant(&snapshot, "Guardiano 1");
        assert_eq!(p["health"].as_str(), expected);
        assert!(p.get("hp").is_none());
        assert!(p.get("maxHp").is_none());
        assert_eq!(participant(&snapshot, "Guardiano 2")["health"], "In salute");
    }
    apply(&f, &f.dm, "setMode", json!({"mode":"hidden"})).await;
    assert!(!snapshot(&f, player).await.to_string().contains("Guardiano"));
    apply(&f, &f.dm, "setMode", json!({"mode":"public"})).await;
    assert!(
        snapshot(&f, player)
            .await
            .to_string()
            .contains("Guardiano 2")
    );
    apply(
        &f,
        &f.dm,
        "visibility",
        json!({"participantId":enemy_id,"visibility":{}}),
    )
    .await;
    assert!(
        !snapshot(&f, player)
            .await
            .to_string()
            .contains("Guardiano 1")
    );
    let session = snapshot(&f, &f.dm).await["sessionId"].clone();
    let r = call(
        &f.app,
        &f.dm,
        Method::POST,
        &format!("{}/sessions/{}/end", f.base, session.as_str().unwrap()),
        Some(json!({})),
    )
    .await;
    assert!(r.status().is_success(), "close {}", r.status());
    assert!(snapshot(&f, &f.dm).await["active"].is_null());
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn returning_creature_keeps_only_its_latest_state_and_resumes_explicitly(db: PgPool) {
    let f = Fixture::new(&db).await;
    opened(&f).await;
    let seed =
        json!({"kind":"ally","name":"La civetta del porto","quantity":1,"maxHp":24,"speedFeet":30});
    let setup = json!({"title":"Prima notte","mode":"public","creatures":[seed],"characters":[f.players[0].character]});
    let first = apply(&f, &f.dm, "startEncounter", setup.clone()).await;
    let view = snapshot(&f, &f.dm).await;
    let owl = participant(&view, "La civetta del porto").clone();
    for row in view["active"]["rows"].as_array().unwrap() {
        apply(
            &f,
            &f.dm,
            "initiative",
            json!({"rowId":row["id"],"total":if row["id"]==owl["rowId"]{19}else{12}}),
        )
        .await;
    }
    apply(&f, &f.dm, "startTurns", json!({})).await;
    apply(
        &f,
        &f.dm,
        "creatureHp",
        json!({"participantId":owl["id"],"operation":{"kind":"setCurrent","current":9}}),
    )
    .await;
    apply(&f,&f.dm,"condition",json!({"participantId":owl["id"],"operation":"apply","effect":{"name":"Luce del santuario","description":"","concentration":false,"modifiers":[]}})).await;
    let effect =
        participant(&snapshot(&f, &f.dm).await, "La civetta del porto")["effects"][0]["id"].clone();
    apply(&f,&f.dm,"anchorEffect",json!({"participantId":owl["id"],"effectId":effect,"rounds":3,"anchor":"activatorReturn","anchorParticipantId":owl["id"]})).await;
    apply(&f, &f.dm, "conclude", json!({})).await;
    apply(
        &f,
        &f.dm,
        "startEncounter",
        json!({"title":"Seconda notte","characters":[f.players[0].character]}),
    )
    .await;
    let recall = json!({"sourceEncounterId":first["id"],"participantId":owl["id"]});
    apply(&f, &f.dm, "returnCreature", recall.clone()).await;
    let view = snapshot(&f, &f.dm).await;
    let restored = participant(&view, "La civetta del porto");
    assert_eq!(restored["id"], owl["id"]);
    assert_eq!(restored["hp"], 9);
    assert_eq!(restored["effects"][0]["duration"]["status"], "suspended");
    assert_eq!(restored["effects"][0]["duration"]["roundsRemaining"], 3);
    assert!(
        !snapshot(&f, &f.players[0])
            .await
            .to_string()
            .contains("civetta")
    );
    let duplicate = command(&view, "returnCreature", recall.clone());
    assert_eq!(
        send(&f, &f.dm, &duplicate).await.status(),
        StatusCode::CONFLICT
    );
    for row in view["active"]["rows"].as_array().unwrap() {
        apply(
            &f,
            &f.dm,
            "initiative",
            json!({"rowId":row["id"],"total":if row["id"]==restored["rowId"]{19}else{12}}),
        )
        .await;
    }
    apply(&f, &f.dm, "startTurns", json!({})).await;
    apply(
        &f,
        &f.dm,
        "resumeEffect",
        json!({"participantId":owl["id"],"effectId":effect}),
    )
    .await;
    for _ in 0..2 {
        apply(&f, &f.dm, "nextTurn", json!({})).await;
    }
    assert_eq!(
        participant(&snapshot(&f, &f.dm).await, "La civetta del porto")["effects"][0]["duration"]["roundsRemaining"],
        2
    );
    apply(&f, &f.dm, "conclude", json!({})).await;
    apply(&f, &f.dm, "startEncounter", setup).await;
    let view = snapshot(&f, &f.dm).await;
    assert_ne!(participant(&view, "La civetta del porto")["id"], owl["id"]);
    assert_eq!(participant(&view, "La civetta del porto")["hp"], 24);
    assert_eq!(
        send(&f, &f.dm, &command(&view, "returnCreature", recall))
            .await
            .status(),
        StatusCode::CONFLICT
    );
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn regroup_cannot_move_a_boundary_and_reinforcement_waits_for_its_slot(db: PgPool) {
    let f = Fixture::new(&db).await;
    opened(&f).await;
    let seed = |name: &str, count: u8, group: &str| json!({"name":name,"kind":"enemy","maxHp":10,"quantity":count,"group":group});
    apply(&f,&f.dm,"startEncounter",json!({"title":"Le tre campane","creatures":[seed("Guardia",2,"Guardie"),seed("Araldo",1,"")],"characters":[f.players[0].character]})).await;
    let view = snapshot(&f, &f.dm).await;
    let guard = participant(&view, "Guardia 1").clone();
    let herald = participant(&view, "Araldo").clone();
    for row in view["active"]["rows"].as_array().unwrap() {
        let n = if row["id"] == guard["rowId"] {
            25
        } else if row["id"] == herald["rowId"] {
            20
        } else {
            12
        };
        apply(
            &f,
            &f.dm,
            "initiative",
            json!({"rowId":row["id"],"total":n}),
        )
        .await;
    }
    apply(&f, &f.dm, "startTurns", json!({})).await;
    apply(&f,&f.dm,"condition",json!({"participantId":guard["id"],"operation":"apply","effect":{"name":"Eco della campana","description":"","concentration":false,"modifiers":[]}})).await;
    let effect = participant(&snapshot(&f, &f.dm).await, "Guardia 1")["effects"][0]["id"].clone();
    apply(&f,&f.dm,"anchorEffect",json!({"participantId":guard["id"],"effectId":effect,"rounds":1,"anchor":"turnEnd","anchorParticipantId":guard["id"]})).await;
    apply(
        &f,
        &f.dm,
        "regroup",
        json!({"participantId":guard["id"],"rowId":herald["rowId"]}),
    )
    .await;
    apply(
        &f,
        &f.dm,
        "reinforce",
        json!({"creatures":[seed("Scorta",1,"")]}),
    )
    .await;
    let rein = participant(&snapshot(&f, &f.dm).await, "Scorta").clone();
    apply(
        &f,
        &f.dm,
        "initiative",
        json!({"rowId":rein["rowId"],"total":28}),
    )
    .await;
    apply(&f, &f.dm, "skipTurn", json!({})).await;
    let view = snapshot(&f, &f.dm).await;
    assert_eq!(
        view["active"]["currentRow"],
        participant(&view, "Viandante 0")["rowId"]
    );
    assert_eq!(view["active"]["round"], 1);
    assert!(
        participant(&view, "Guardia 1")["effects"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    apply(&f, &f.dm, "previousTurn", json!({})).await;
    apply(&f, &f.dm, "nextTurn", json!({})).await;
    apply(&f, &f.dm, "nextTurn", json!({})).await;
    let view = snapshot(&f, &f.dm).await;
    assert_eq!(view["active"]["currentRow"], rein["rowId"]);
    assert_eq!(view["active"]["round"], 2);
    assert!(
        participant(&view, "Guardia 1")["effects"]
            .as_array()
            .unwrap()
            .is_empty()
    );
}
