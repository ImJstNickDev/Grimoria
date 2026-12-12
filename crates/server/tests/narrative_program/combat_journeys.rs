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

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn creature_action_economy_resolves_physical_recharge_and_individual_legendary_windows(
    db: PgPool,
) {
    let f = Fixture::new(&db).await;
    let release = catalog_fixture(&db, f.campaign).await;
    let pack: Uuid =
        sqlx::query_scalar("SELECT pack_key FROM grimoria.catalog_releases WHERE id=$1")
            .bind(release)
            .fetch_one(&db)
            .await
            .unwrap();
    let entry_id = "creature.codex.silt-warden";
    let stat_block = json!({
        "hitPoints":32,
        "actions":[{"name":"Raffica di limo","description":"Il tavolo risolve l’attacco."}],
        "legendaryActions":[
            {"name":"Scivola","description":"Il tavolo risolve il movimento."},
            {"name":"Arco di limo","description":"Il tavolo risolve l’attacco."}
        ],
        "actionEconomy": {
            "version":1,
            "recharge":[{"id":"silt-burst","section":"actions","index":0,"minimum":5}],
            "legendary":{"maximum":3,"lairMaximum":4,"actions":[
                {"id":"slide","index":0,"cost":1,"oncePerTurnCycle":true},
                {"id":"silt-arc","index":1,"cost":2}
            ]}
        }
    });
    sqlx::query(
        "INSERT INTO grimoria.catalog_revisions (pack_key,entry_id,revision,fingerprint)
        VALUES ($1,$2,1,'synthetic')",
    )
    .bind(pack)
    .bind(entry_id)
    .execute(&db)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO grimoria.catalog_entries
        (release_id,pack_key,entry_id,source_id,kind,revision,fingerprint,visibility,entry)
        VALUES ($1,$2,$3,'codex','creature',1,'synthetic','dm',$4)",
    )
    .bind(release)
    .bind(pack)
    .bind(entry_id)
    .bind(json!({"data":{"statBlock":stat_block}}))
    .execute(&db)
    .await
    .unwrap();
    opened(&f).await;
    let seed = json!({"name":"Custode del limo","kind":"enemy","quantity":1,"group":"Custodi",
        "reference":{"entryId":entry_id,"releaseId":release,"revision":1}});
    apply(
        &f,
        &f.dm,
        "startEncounter",
        json!({"title":"Le cisterne","mode":"hidden",
        "creatures":[seed,seed],"characters":[f.players[0].character,f.players[1].character]}),
    )
    .await;
    let view = snapshot(&f, &f.dm).await;
    let creatures: Vec<_> = view["active"]["participants"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|p| p["name"] == "Custode del limo")
        .map(|p| p["id"].clone())
        .collect();
    assert_eq!(creatures.len(), 2);
    let a = &creatures[0];
    let b = &creatures[1];
    let grouped = row_for(&view, a)["id"].clone();
    assert_eq!(row_for(&view, b)["id"], grouped);
    for (row, total) in [
        (&grouped, 20),
        (&participant(&view, "Viandante 0")["rowId"], 15),
        (&participant(&view, "Viandante 1")["rowId"], 10),
    ] {
        apply(&f, &f.dm, "initiative", json!({"rowId":row,"total":total})).await;
    }
    apply(&f, &f.dm, "startTurns", json!({})).await;
    let begin = snapshot(&f, &f.dm).await;
    let visit = creature_action_view(&begin, a)["visit"].clone();
    for id in [a, b] {
        apply(&f,&f.dm,"creatureAction",json!({"operation":"useRecharge","participantId":id,"actionId":"silt-burst","visit":visit})).await;
    }
    let spent = snapshot(&f, &f.dm).await;
    for id in [a, b] {
        assert_eq!(
            creature_action_view(&spent, id)["recharge"][0]["ready"],
            false
        );
        assert_eq!(
            creature_action_view(&spent, id)["recharge"][0]["canRoll"],
            false
        );
    }
    apply(&f, &f.dm, "openLegendaryWindow", json!({"participantId":a})).await;
    let opened = snapshot(&f, &f.dm).await;
    let window = &opened["active"]["legendaryWindow"]["id"];
    let use_legendary = |id: &Value, action: &str, window: &Value| json!({"operation":"useLegendary","participantId":id,"actionId":action,"windowId":window});
    let own_turn = command(&opened, "creatureAction", use_legendary(a, "slide", window));
    assert_eq!(
        send(&f, &f.dm, &own_turn).await.status(),
        StatusCode::CONFLICT
    );
    let use_b = command(&opened, "creatureAction", use_legendary(b, "slide", window));
    let first = send(&f, &f.dm, &use_b).await;
    assert_eq!(first.status(), StatusCode::OK);
    let stored = body(first).await;
    let replay = send(&f, &f.dm, &use_b).await;
    assert_eq!(replay.status(), StatusCode::OK);
    assert_eq!(body(replay).await, stored);
    let result = snapshot(&f, &f.codm).await;
    assert_eq!(
        creature_action_view(&result, a)["legendary"]["remaining"],
        3
    );
    assert_eq!(
        creature_action_view(&result, b)["legendary"]["remaining"],
        2
    );
    let second_same_window = command(
        &result,
        "creatureAction",
        use_legendary(b, "silt-arc", window),
    );
    assert_eq!(
        send(&f, &f.codm, &second_same_window).await.status(),
        StatusCode::CONFLICT
    );
    apply(
        &f,
        &f.dm,
        "closeLegendaryWindow",
        json!({"windowId":window}),
    )
    .await;
    let reopen = command(
        &snapshot(&f, &f.dm).await,
        "openLegendaryWindow",
        json!({"participantId":a}),
    );
    assert_eq!(
        send(&f, &f.dm, &reopen).await.status(),
        StatusCode::CONFLICT
    );
    apply(&f, &f.dm, "openLegendaryWindow", json!({"participantId":b})).await;
    let after_b = snapshot(&f, &f.dm).await;
    let b_end = &after_b["active"]["legendaryWindow"]["id"];
    apply(
        &f,
        &f.dm,
        "creatureAction",
        use_legendary(a, "silt-arc", b_end),
    )
    .await;
    let view = snapshot(&f, &f.dm).await;
    assert_eq!(creature_action_view(&view, a)["legendary"]["remaining"], 1);
    assert_eq!(creature_action_view(&view, b)["legendary"]["remaining"], 2);
    apply(&f, &f.dm, "nextTurn", json!({})).await;
    let player = &f.players[0];
    let public = snapshot(&f, player).await;
    assert!(public["active"].get("legendaryWindow").is_none());
    assert!(!public.to_string().contains("Raffica di limo"));
    let pc = &participant(&view, "Viandante 0")["id"];
    let forbidden = command(&public, "openLegendaryWindow", json!({"participantId":pc}));
    assert_eq!(
        send(&f, player, &forbidden).await.status(),
        StatusCode::FORBIDDEN
    );
    apply(
        &f,
        &f.dm,
        "openLegendaryWindow",
        json!({"participantId":pc}),
    )
    .await;
    let after_pc = snapshot(&f, &f.dm).await;
    let pc_end = &after_pc["active"]["legendaryWindow"]["id"];
    let repeated = command(
        &after_pc,
        "creatureAction",
        use_legendary(b, "slide", pc_end),
    );
    assert_eq!(
        send(&f, &f.dm, &repeated).await.status(),
        StatusCode::CONFLICT
    );
    apply(
        &f,
        &f.dm,
        "creatureAction",
        use_legendary(b, "silt-arc", pc_end),
    )
    .await;
    apply(&f, &f.dm, "nextTurn", json!({})).await;
    apply(&f, &f.dm, "nextTurn", json!({})).await;
    let grouped_again = snapshot(&f, &f.dm).await;
    let roll_visit = &creature_action_view(&grouped_again, a)["visit"];
    assert_ne!(*roll_visit, visit);
    for id in [a, b] {
        assert_eq!(
            creature_action_view(&grouped_again, id)["legendary"]["remaining"],
            3
        );
        assert_eq!(
            creature_action_view(&grouped_again, id)["recharge"][0]["canRoll"],
            true
        );
    }
    let roll = |id: &Value, face| {
        json!({"operation":"rollRecharge","participantId":id,
        "actionId":"silt-burst","visit":roll_visit,"face":face})
    };
    let out_of_range = command(&grouped_again, "creatureAction", roll(a, 7));
    assert_eq!(
        send(&f, &f.dm, &out_of_range).await.status(),
        StatusCode::BAD_REQUEST
    );
    apply(&f, &f.dm, "creatureAction", roll(a, 2)).await;
    let failed = snapshot(&f, &f.codm).await;
    assert_eq!(
        creature_action_view(&failed, a)["recharge"][0]["lastRoll"],
        2
    );
    assert_eq!(
        creature_action_view(&failed, a)["recharge"][0]["ready"],
        false
    );
    assert_eq!(
        creature_action_view(&failed, a)["recharge"][0]["canRoll"],
        false
    );
    assert_eq!(
        creature_action_view(&failed, b)["recharge"][0]["canRoll"],
        true
    );
    let reroll = command(&failed, "creatureAction", roll(a, 6));
    assert_eq!(
        send(&f, &f.codm, &reroll).await.status(),
        StatusCode::CONFLICT
    );
    apply(&f, &f.dm, "creatureAction", roll(b, 6)).await;
    let succeeded = snapshot(&f, &f.dm).await;
    assert_eq!(
        creature_action_view(&succeeded, b)["recharge"][0]["ready"],
        true
    );
    assert_eq!(
        creature_action_view(&succeeded, b)["recharge"][0]["canUse"],
        true
    );
    apply(&f, &f.dm, "previousTurn", json!({})).await;
    let past = snapshot(&f, &f.dm).await;
    assert_eq!(
        creature_action_view(&past, b)["recharge"][0]["canUse"],
        false
    );
    apply(&f, &f.dm, "nextTurn", json!({})).await;
    let resumed = snapshot(&f, &f.codm).await;
    assert_eq!(
        creature_action_view(&resumed, b),
        creature_action_view(&succeeded, b)
    );
    let correction = json!({"operation":"setLair","participantId":a,"inLair":true,"reason":"La scena si è spostata nella tana."});
    apply(&f, &f.dm, "creatureAction", correction).await;
    let corrected = snapshot(&f, &f.codm).await;
    assert_eq!(
        creature_action_view(&corrected, a)["legendary"]["remaining"],
        4
    );
    assert_eq!(
        creature_action_view(&corrected, b)["legendary"]["remaining"],
        3
    );
    assert_eq!(
        corrected["active"]["log"][0]["detail"]["reason"],
        "La scena si è spostata nella tana."
    );
    apply(&f, &f.dm, "openLegendaryWindow", json!({"participantId":a})).await;
    let window = snapshot(&f, &f.dm).await["active"]["legendaryWindow"]["id"].clone();
    apply(
        &f,
        &f.dm,
        "creatureAction",
        use_legendary(b, "slide", &window),
    )
    .await;
    apply(&f,&f.dm,"creatureAction",json!({"operation":"correctLegendary","participantId":b,
        "remaining":3,"unlockActionId":"slide","reopenWindowId":window,"reason":"Uso registrato per errore."})).await;
    let repaired = snapshot(&f, &f.dm).await;
    assert_eq!(
        creature_action_view(&repaired, b)["legendary"]["actions"][0]["canUse"],
        true
    );
    assert_eq!(
        repaired["active"]["log"][0]["detail"]["reopenWindowId"],
        window
    );
    apply(
        &f,
        &f.dm,
        "creatureAction",
        use_legendary(b, "slide", &window),
    )
    .await;
}

fn creature_action_view<'a>(view: &'a Value, participant: &Value) -> &'a Value {
    &view["active"]["participants"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == *participant)
        .unwrap()["creatureActions"]
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn help_is_private_and_consumed_by_the_first_compatible_physical_roll(db: PgPool) {
    let f = Fixture::new(&db).await;
    let release = catalog_fixture(&db, f.campaign).await;
    let pack: Uuid =
        sqlx::query_scalar("SELECT pack_key FROM grimoria.catalog_releases WHERE id=$1")
            .bind(release)
            .fetch_one(&db)
            .await
            .unwrap();
    let entry = "action.codex.assist";
    let legacy = "action.codex.legacy-assist";
    // Keep an independently selected classic profile visible alongside PHB 2024.
    sqlx::query(
        "INSERT INTO grimoria.catalog_sources (release_id,source_id,name,edition,family)
         VALUES ($1,'classic','Codice classico','2014','demo')",
    )
    .bind(release)
    .execute(&db)
    .await
    .unwrap();
    for (id, source_id, check, attack) in [
        (entry, "codex", "proficientSkillOrTool", "firstAlly"),
        (legacy, "classic", "task", "selectedAlly"),
    ] {
        sqlx::query(
            "INSERT INTO grimoria.catalog_revisions (pack_key,entry_id,revision,fingerprint)
            VALUES ($1,$2,1,'synthetic')",
        )
        .bind(pack)
        .bind(id)
        .execute(&db)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO grimoria.catalog_entries
            (release_id,pack_key,entry_id,source_id,kind,revision,fingerprint,visibility,entry)
            VALUES ($1,$2,$3,$4,'action',1,'synthetic','dm',$5)",
        )
        .bind(release)
        .bind(pack)
        .bind(id)
        .bind(source_id)
        .bind(json!({"data":{"economy":"action","help":{
            "version":1,"check":check,"attack":attack,"expires":"startOfHelperNextTurn"
        }}}))
        .execute(&db)
        .await
        .unwrap();
    }
    opened(&f).await;
    let [helper, ally, outsider] = &f.players;
    let ally_character = ally.character.unwrap();
    for member in [helper, ally, outsider] {
        sqlx::query("INSERT INTO grimoria.character_sheets(character_id,campaign_id,account_id,mode,build,state)
            VALUES($1,$2,$3,'transcription','{}','{}')")
            .bind(member.character).bind(f.campaign).bind(member.id).execute(&db).await.unwrap();
    }
    sqlx::query("UPDATE grimoria.character_sheets SET state=$2 WHERE character_id=$1")
        .bind(helper.character)
        .bind(json!({
            "level": 5,
            "abilityScores":{"strength":10,"dexterity":10,"constitution":10,"intelligence":10,"wisdom":10,"charisma":10},
            "proficiencyRanksLevel": 5,
            "proficiencyRanks": {
                "skill.athletics":"expertise", "skill.acrobatics":"none",
                "skill.stealth":"half", "skill.history":"proficient"
            }
        }))
        .execute(&db)
        .await
        .unwrap();

    apply(
        &f,
        &f.dm,
        "startEncounter",
        json!({"title":"L’argano","mode":"hidden",
        "characters":[helper.character,ally.character,outsider.character]}),
    )
    .await;
    let prepared = snapshot(&f, &f.dm).await;
    let helper_id = &participant(&prepared, "Viandante 0")["id"];
    let ally_id = &participant(&prepared, "Viandante 1")["id"];
    for (name, total) in [
        ("Viandante 0", 18),
        ("Viandante 1", 14),
        ("Viandante 2", 10),
    ] {
        let row = &participant(&prepared, name)["rowId"];
        apply(&f, &f.dm, "initiative", json!({"rowId":row,"total":total})).await;
    }
    apply(&f, &f.dm, "startTurns", json!({})).await;
    let active = snapshot(&f, &f.dm).await;
    assert_eq!(active["active"]["helpSources"][0]["entryId"], entry);
    let source = json!({"entryId":entry,"releaseId":release,"revision":1});
    let grant = |scope: Value| {
        json!({"participantId":helper_id,"allies":[ally_id],"scope":scope,
        "source":source,"secret":true,"confirm":true})
    };
    for stat in ["skill.acrobatics", "skill.stealth"] {
        let refused = send(
            &f,
            &f.dm,
            &command(
                &active,
                "grantHelp",
                grant(json!({"kind":"skill","stat":stat})),
            ),
        )
        .await;
        assert_eq!(
            refused.status(),
            StatusCode::CONFLICT,
            "{}",
            body(refused).await
        );
        let unchanged = snapshot(&f, &f.dm).await;
        assert!(unchanged["active"]["help"].as_array().unwrap().is_empty());
        assert_eq!(
            participant(&unchanged, "Viandante 0")["economy"],
            participant(&active, "Viandante 0")["economy"]
        );
    }
    for stat in ["skill.history", "skill.arcana"] {
        apply(
            &f,
            &f.dm,
            "grantHelp",
            grant(json!({"kind":"skill","stat":stat})),
        )
        .await;
        let helped = snapshot(&f, &f.dm).await;
        assert_eq!(helped["active"]["help"][0]["scope"]["stat"], stat);
        for _ in 0..3 {
            apply(&f, &f.dm, "nextTurn", json!({})).await;
        }
    }
    let active = snapshot(&f, &f.dm).await;
    let grant_skill = grant(json!({"kind":"skill","stat":"skill.athletics"}));
    let cmd = command(&active, "grantHelp", grant_skill.clone());
    let first = send(&f, &f.dm, &cmd).await;
    assert_eq!(first.status(), StatusCode::OK, "{}", body(first).await);
    assert_eq!(send(&f, &f.dm, &cmd).await.status(), StatusCode::OK);
    let active = snapshot(&f, &f.dm).await;
    let help_id = &active["active"]["help"][0]["id"];
    assert_eq!(active["active"]["help"].as_array().unwrap().len(), 1);
    assert_eq!(
        participant(&active, "Viandante 0")["economy"]["pools"][0]["remaining"],
        0
    );
    let beneficiary = snapshot(&f, ally).await;
    let projected_ally = beneficiary["active"]["participants"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["own"] == true)
        .unwrap();
    assert_eq!(projected_ally["help"][0]["id"], *help_id);
    assert!(projected_ally["help"][0]["helperName"].is_null());
    assert!(!beneficiary.to_string().contains(entry));
    let third = snapshot(&f, outsider).await;
    assert!(!third.to_string().contains(help_id.as_str().unwrap()));

    let failed = command(&active, "grantHelp", grant_skill.clone());
    assert_eq!(
        send(&f, &f.dm, &failed).await.status(),
        StatusCode::CONFLICT
    );
    let unrelated = new_help_roll(
        &f,
        "skill",
        "skill.acrobatics",
        "normal",
        ally_character,
        None,
    )
    .await;
    let unrelated_view = help_roll_detail(&f, ally, &unrelated).await;
    assert!(unrelated_view["recipients"][0].get("helpId").is_none());
    let request = help_roll_change(&f, ally, &unrelated_view, None, "answer").await;
    assert_eq!(
        f.api(
            ally,
            Method::PUT,
            &format!("/rolls/{unrelated}/{ally_character}"),
            Some(request)
        )
        .await
        .status(),
        StatusCode::OK
    );
    let compatible = new_help_roll(
        &f,
        "skill",
        "skill.athletics",
        "disadvantage",
        ally_character,
        None,
    )
    .await;
    let read = help_roll_detail(&f, ally, &compatible).await;
    assert_eq!(read["recipients"][0]["helpId"], *help_id);
    assert_eq!(read["recipients"][0]["mode"], "normal");
    assert!(!read.to_string().contains("_help"));
    let path = format!("/rolls/{compatible}/{ally_character}");
    let stale = help_roll_change(&f, ally, &read, None, "answer").await;
    assert_eq!(
        f.api(ally, Method::PUT, &path, Some(stale)).await.status(),
        StatusCode::CONFLICT
    );
    let ready = help_roll_change(&f, ally, &read, Some(help_id), "answer").await;
    for _ in 0..2 {
        let use_help = f.api(ally, Method::PUT, &path, Some(ready.clone())).await;
        assert_eq!(
            use_help.status(),
            StatusCode::OK,
            "{}",
            body(use_help).await
        );
    }
    let settled = help_roll_detail(&f, ally, &compatible).await;
    assert_eq!(settled["recipients"][0]["helpApplied"], true);
    assert_eq!(settled["recipients"][0]["mode"], "normal");
    let later = new_help_roll(
        &f,
        "skill",
        "skill.athletics",
        "normal",
        ally_character,
        None,
    )
    .await;
    assert!(
        help_roll_detail(&f, ally, &later).await["recipients"][0]
            .get("helpId")
            .is_none()
    );
    assert!(
        snapshot(&f, &f.codm).await["active"]["help"]
            .as_array()
            .unwrap()
            .is_empty()
    );

    for _ in 0..3 {
        apply(&f, &f.dm, "nextTurn", json!({})).await;
    }
    let grant_tool = grant(json!({"kind":"tool","tool":"Attrezzi del fogliame"}));
    apply(&f, &f.dm, "grantHelp", grant_tool.clone()).await;
    let tool = new_help_roll(
        &f,
        "custom",
        "",
        "normal",
        ally_character,
        Some(json!({"kind":"tool","tool":"Attrezzi del fogliame"})),
    )
    .await;
    let before = help_roll_detail(&f, ally, &tool).await;
    assert_eq!(before["recipients"][0]["mode"], "advantage");
    for _ in 0..3 {
        apply(&f, &f.dm, "nextTurn", json!({})).await;
    }
    let expired = help_roll_detail(&f, ally, &tool).await;
    assert!(expired["recipients"][0].get("helpId").is_none());
    let obsolete = help_roll_change(
        &f,
        ally,
        &before,
        Some(&before["recipients"][0]["helpId"]),
        "answer",
    )
    .await;
    assert_eq!(
        f.api(
            ally,
            Method::PUT,
            &format!("/rolls/{tool}/{ally_character}"),
            Some(obsolete)
        )
        .await
        .status(),
        StatusCode::CONFLICT
    );

    let mut shared_help = grant_tool.clone();
    shared_help["secret"] = json!(false);
    apply(&f, &f.dm, "grantHelp", shared_help).await;
    for (initiative, identity) in [(true, false), (false, true), (true, true)] {
        apply(
            &f,
            &f.dm,
            "visibility",
            json!({"participantId":helper_id,"visibility":{"initiative":initiative,"identity":identity}}),
        )
        .await;
        let view = snapshot(&f, ally).await;
        let help = &participant(&view, "Viandante 1")["help"][0];
        assert!(help["id"].is_string());
        if initiative && identity {
            let helper_row = &participant(&prepared, "Viandante 0")["rowId"];
            let visible = view["active"]["participants"]
                .as_array()
                .unwrap()
                .iter()
                .find(|p| p["rowId"] == *helper_row)
                .unwrap();
            assert!(visible["name"].is_string());
            assert_eq!(help["helperName"], visible["name"]);
        } else {
            assert!(help["helperName"].is_null());
        }
    }
    let granted_again = snapshot(&f, ally).await;
    let pc = granted_again["active"]["participants"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["own"] == true)
        .unwrap();
    let mut withdraw = command(
        &granted_again,
        "withdrawHelp",
        json!({"participantId":pc["id"],"helpId":pc["help"][0]["id"]}),
    );
    withdraw["expectedRevision"] = pc["economy"]["revision"].clone();
    assert_eq!(send(&f, ally, &withdraw).await.status(), StatusCode::OK);
    assert_eq!(send(&f, ally, &withdraw).await.status(), StatusCode::OK);
    assert!(
        help_roll_detail(&f, ally, &tool).await["recipients"][0]
            .get("helpId")
            .is_none()
    );

    for _ in 0..3 {
        apply(&f, &f.dm, "nextTurn", json!({})).await;
    }
    let typed_check = json!({
        "abilityScores":{"strength":10,"dexterity":16,"constitution":10,"intelligence":10,"wisdom":10,"charisma":10},
        "effects":[
            {"id":Uuid::new_v4(),"operational":true,
                "lifecycle":{"version":1,"condition":{"kind":"poisoned","edition":"2024"}}},
            {"id":Uuid::new_v4(),"operational":true,"reference":{
                "packId":"test.help","packVersion":"1.0.0","entryId":"effect.test.tool-die","revision":1
            },"lifecycle":{"version":1,"physicalRollBonus":{"scopes":["abilityCheck"],"count":1,"sides":4}}}
        ]
    });
    sqlx::query("UPDATE grimoria.character_sheets SET state=state || $2 WHERE character_id=$1")
        .bind(ally_character)
        .bind(typed_check)
        .execute(&db)
        .await
        .unwrap();
    apply(&f, &f.dm, "grantHelp", grant_tool.clone()).await;
    for _ in 0..2 {
        apply(&f, &f.dm, "nextTurn", json!({})).await;
    }
    let overlap = snapshot(&f, &f.dm).await;
    let mut second_helper = grant_tool;
    second_helper["participantId"] = participant(&overlap, "Viandante 2")["id"].clone();
    apply(&f, &f.dm, "grantHelp", second_helper).await;
    let overlap = snapshot(&f, &f.dm).await;
    assert_eq!(overlap["active"]["help"].as_array().unwrap().len(), 2);

    let unrelated_tool = new_help_roll(
        &f,
        "skill",
        "skill.sleight-of-hand",
        "normal",
        ally_character,
        Some(json!({"kind":"tool","tool":"Attrezzi della fucina"})),
    )
    .await;
    let unrelated = help_roll_detail(&f, ally, &unrelated_tool).await;
    assert!(unrelated["recipients"][0].get("helpId").is_none());
    assert_eq!(unrelated["recipients"][0]["mode"], "disadvantage");
    let ordinary = help_roll_change(&f, ally, &unrelated, None, "answer").await;
    assert_eq!(
        f.api(
            ally,
            Method::PUT,
            &format!("/rolls/{unrelated_tool}/{ally_character}"),
            Some(ordinary)
        )
        .await
        .status(),
        StatusCode::OK
    );
    assert_eq!(
        snapshot(&f, &f.dm).await["active"]["help"]
            .as_array()
            .unwrap()
            .len(),
        2
    );

    let structured_tool = new_help_roll(
        &f,
        "ability",
        "dex",
        "normal",
        ally_character,
        Some(json!({"kind":"tool","tool":"Attrezzi del fogliame"})),
    )
    .await;
    let pending = help_roll_detail(&f, ally, &structured_tool).await;
    let facts = &pending["recipients"][0];
    assert_eq!(facts["helpId"], overlap["active"]["help"][0]["id"]);
    assert_eq!(facts["modifier"], 3.0);
    assert_eq!(facts["mode"], "normal");
    assert_eq!(
        facts["bonusDice"],
        json!([{"count":1,"sides":4,"sign":"add"}])
    );
    let answer = help_roll_change(&f, ally, &pending, Some(&facts["helpId"]), "answer").await;
    let path = format!("/rolls/{structured_tool}/{ally_character}");
    let response = f.api(ally, Method::PUT, &path, Some(answer.clone())).await;
    assert_eq!(response.status(), StatusCode::OK);
    let receipt = body(response).await;
    let retry = f.api(ally, Method::PUT, &path, Some(answer)).await;
    assert_eq!(retry.status(), StatusCode::OK);
    assert_eq!(body(retry).await, receipt);
    let settled = help_roll_detail(&f, ally, &structured_tool).await;
    assert_eq!(settled["recipients"][0]["helpApplied"], true);
    assert_eq!(settled["recipients"][0]["total"], 12);
    assert_eq!(settled["recipients"][0]["bonusDice"], facts["bonusDice"]);
    assert!(
        snapshot(&f, &f.dm).await["active"]["help"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    sqlx::query("UPDATE grimoria.character_sheets SET state=state-'effects' WHERE character_id=$1")
        .bind(ally_character)
        .execute(&db)
        .await
        .unwrap();
    apply(&f, &f.dm, "nextTurn", json!({})).await;

    let task = "Scavalcare il parapetto con una capriola";
    let mut grant_task = grant(json!({"kind":"task","task":task}));
    let active = snapshot(&f, &f.dm).await;
    let wrong_edition = send(
        &f,
        &f.dm,
        &command(&active, "grantHelp", grant_task.clone()),
    )
    .await;
    assert_eq!(wrong_edition.status(), StatusCode::BAD_REQUEST);
    grant_task["source"]["entryId"] = json!(legacy);
    apply(&f, &f.dm, "grantHelp", grant_task).await;
    let wrong_task = new_help_roll(
        &f,
        "ability",
        "dex",
        "normal",
        ally_character,
        Some(json!({"kind":"task","task":"Raddrizzare il paletto"})),
    )
    .await;
    assert!(
        help_roll_detail(&f, ally, &wrong_task).await["recipients"][0]
            .get("helpId")
            .is_none()
    );
    let matched_task = new_help_roll(
        &f,
        "ability",
        "dex",
        "normal",
        ally_character,
        Some(json!({"kind":"task","task":task})),
    )
    .await;
    let task_read = help_roll_detail(&f, ally, &matched_task).await;
    let confirmation = help_roll_change(
        &f,
        ally,
        &task_read,
        Some(&task_read["recipients"][0]["helpId"]),
        "answer",
    )
    .await;
    let task_result = f
        .api(
            ally,
            Method::PUT,
            &format!("/rolls/{matched_task}/{ally_character}"),
            Some(confirmation),
        )
        .await;
    assert_eq!(
        task_result.status(),
        StatusCode::OK,
        "{}",
        body(task_result).await
    );

    for _ in 0..3 {
        apply(&f, &f.dm, "nextTurn", json!({})).await;
    }
    apply(
        &f,
        &f.dm,
        "reinforce",
        json!({"creatures":[
            {"name":"Primo automa","kind":"enemy","maxHp":12,"quantity":1},
            {"name":"Secondo automa","kind":"enemy","maxHp":12,"quantity":1}
        ]}),
    )
    .await;
    let with_targets = snapshot(&f, &f.dm).await;
    let enemy = &participant(&with_targets, "Primo automa")["id"];
    let other_enemy = &participant(&with_targets, "Secondo automa")["id"];
    let other_ally = &participant(&with_targets, "Viandante 2")["id"];
    let other_character = outsider.character.unwrap();
    let mut distract = grant(json!({"kind":"attack","target":enemy}));
    distract["allies"] = json!([ally_id, other_ally]);
    apply(&f, &f.dm, "grantHelp", distract).await;
    let encounter_id = &with_targets["active"]["id"];
    let wrong_target = help_attack_roll(&f, ally_character, encounter_id, other_enemy).await;
    assert!(
        help_roll_detail(&f, ally, &wrong_target).await["recipients"][0]
            .get("helpId")
            .is_none()
    );
    let attack_a = help_attack_roll(&f, ally_character, encounter_id, enemy).await;
    let attack_b = help_attack_roll(&f, other_character, encounter_id, enemy).await;
    let read_a = help_roll_detail(&f, ally, &attack_a).await;
    let read_b = help_roll_detail(&f, outsider, &attack_b).await;
    assert_eq!(read_a["mode"], "advantage");
    assert_eq!(read_b["mode"], "advantage");
    assert!(read_a.get("attackTargetName").is_none());
    let answer_a = help_roll_change(
        &f,
        ally,
        &read_a,
        Some(&read_a["recipients"][0]["helpId"]),
        "answer",
    )
    .await;
    let answer_b = help_roll_change(
        &f,
        outsider,
        &read_b,
        Some(&read_b["recipients"][0]["helpId"]),
        "answer",
    )
    .await;
    let path_a = format!("/rolls/{attack_a}/{ally_character}");
    let path_b = format!("/rolls/{attack_b}/{other_character}");
    let (a, b) = tokio::join!(
        f.api(ally, Method::PUT, &path_a, Some(answer_a)),
        f.api(outsider, Method::PUT, &path_b, Some(answer_b)),
    );
    let (a_status, b_status) = (a.status(), b.status());
    assert!(
        matches!(
            (a_status, b_status),
            (StatusCode::OK, StatusCode::CONFLICT) | (StatusCode::CONFLICT, StatusCode::OK)
        ),
        "{} {}",
        body(a).await,
        body(b).await
    );
    let settled_a = help_roll_detail(&f, ally, &attack_a).await;
    let settled_b = help_roll_detail(&f, outsider, &attack_b).await;
    assert_eq!(
        usize::from(settled_a["recipients"][0]["helpApplied"] == true)
            + usize::from(settled_b["recipients"][0]["helpApplied"] == true),
        1
    );
    assert!(settled_a["recipients"][0].get("helpId").is_none());
    assert!(settled_b["recipients"][0].get("helpId").is_none());
}

async fn help_attack_roll(
    f: &Fixture,
    recipient: Uuid,
    encounter: &Value,
    target: &Value,
) -> String {
    let dm = &f.dm;
    let payload = json!({"protocolVersion":1,"commandId":Uuid::new_v4(),
        "expectedMembershipEpoch":f.program(dm).await["membershipEpoch"],"kind":"attack",
        "label":"Tiro fisico per colpire","mode":"normal","recipients":[recipient],
        "attackContext":{"target":{"kind":"creature","encounterId":encounter,"participantId":target}}});
    let response = f.api(dm, Method::POST, "/rolls", Some(payload)).await;
    let status = response.status();
    let saved = body(response).await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    saved["id"].as_str().unwrap().into()
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn creature_help_uses_its_own_turn_printed_skill_and_attack_attestations(db: PgPool) {
    let f = Fixture::new(&db).await;
    let release = catalog_fixture(&db, f.campaign).await;
    let classic = "action.codex.creature-help-classic";
    let revised = "action.codex.creature-help-revised";
    let owl = "creature.codex.perceptive-owl";
    let horse = "creature.codex.riding-horse";
    sqlx::query(
        "INSERT INTO grimoria.catalog_sources (release_id,source_id,name,edition,family)
                 VALUES ($1,'classic','Codice classico','2014','demo')",
    )
    .bind(release)
    .execute(&db)
    .await
    .unwrap();
    for (entry, kind, source, data) in [
        (
            classic,
            "action",
            "classic",
            json!({"economy":"action","help":{
            "version":1,"check":"task","attack":"selectedAlly","expires":"startOfHelperNextTurn"}}),
        ),
        (
            revised,
            "action",
            "codex",
            json!({"economy":"action","help":{
            "version":1,"check":"proficientSkillOrTool","attack":"firstAlly","expires":"startOfHelperNextTurn"}}),
        ),
        (
            owl,
            "creature",
            "codex",
            json!({"statBlock":{"hitPoints":5,"armorClass":11,
            "skills":[{"name":"Perception","bonus":3}]}}),
        ),
        (
            horse,
            "creature",
            "codex",
            json!({"statBlock":{"type":"beast","size":"large","hitPoints":13,"armorClass":10,
                "actions":[{"name":"Zoccoli","damage":[{"type":{"target":"damage-type.codex.damagetype-bludgeoning"},
                    "dice":{"count":1,"sides":6}}]}],
                "actionEconomy":{"version":1,"physicalAttacks":[{"id":"hooves","rangeFeet":5,
                    "attack":{"actionIndex":0,"modifier":4,"mode":"melee","source":"meleeWeapon"}}]}}}),
        ),
    ] {
        sqlx::query(
            "INSERT INTO grimoria.catalog_revisions (pack_key,entry_id,revision,fingerprint)
                     SELECT pack_key,$2,1,'synthetic' FROM grimoria.catalog_releases WHERE id=$1",
        )
        .bind(release)
        .bind(entry)
        .execute(&db)
        .await
        .unwrap();
        sqlx::query("INSERT INTO grimoria.catalog_entries
                     (release_id,pack_key,entry_id,source_id,kind,revision,fingerprint,visibility,entry)
                     SELECT id,pack_key,$2,$3,$4,1,'synthetic','dm',$5
                     FROM grimoria.catalog_releases WHERE id=$1")
            .bind(release).bind(entry).bind(source).bind(kind).bind(json!({"data":data}))
            .execute(&db).await.unwrap();
    }

    opened(&f).await;
    let ally = &f.players[0];
    let ally_character = ally.character.unwrap();
    let familiar = "Famiglio attento";
    let mount = "Cavallo da sella";
    let enemy = "Custode";
    let reference = |entry| json!({"entryId":entry,"releaseId":release,"revision":1});
    apply(&f, &f.dm, "startEncounter", json!({
        "title":"Il varco","mode":"hidden","characters":[ally_character],
        "creatures":[
            {"name":familiar,"kind":"familiar","quantity":1,"controller":ally_character,"reference":reference(owl)},
            {"name":mount,"kind":"ally","quantity":1,"reference":reference(horse)},
            {"name":enemy,"kind":"enemy","quantity":1,"maxHp":8,"armorClass":11}
        ]
    })).await;
    let prep = snapshot(&f, &f.dm).await;
    let helper = participant(&prep, familiar)["id"].clone();
    let mount_id = participant(&prep, mount)["id"].clone();
    let target = participant(&prep, enemy)["id"].clone();
    let ally_id = participant(&prep, "Viandante 0")["id"].clone();
    for (name, total) in [(familiar, 20), (mount, 17), ("Viandante 0", 14), (enemy, 6)] {
        apply(
            &f,
            &f.dm,
            "initiative",
            json!({"rowId":participant(&prep,name)["rowId"],"total":total}),
        )
        .await;
    }
    let grant = |entry, scope| {
        json!({"participantId":helper,"allies":[ally_id],
        "source":reference(entry),"scope":scope,"secret":true,"confirm":true})
    };
    let skill = |stat| grant(revised, json!({"kind":"skill","stat":stat}));
    let attack = |enemy, within_five_feet, can_distract| {
        let mut action = grant(revised, json!({"kind":"attack","target":target}));
        action["attackAttestation"] =
            json!({"enemy":enemy,"withinFiveFeet":within_five_feet,"canDistract":can_distract});
        action
    };
    let deny = async |actor: &Member, payload: Value, status: StatusCode| {
        let active = snapshot(&f, actor).await;
        let response = send(&f, actor, &command(&active, "grantHelp", payload)).await;
        assert_eq!(response.status(), status, "{}", body(response).await);
    };
    deny(&f.dm, skill("skill.perception"), StatusCode::CONFLICT).await;
    apply(&f, &f.dm, "startTurns", json!({})).await;
    let initial = snapshot(&f, &f.dm).await;
    assert_eq!(
        participant(&initial, familiar)["economy"]["helpSkills"],
        json!(["perception"])
    );
    assert_eq!(
        participant(&initial, familiar)["economy"]["pools"][0]["canHelp"],
        true
    );
    deny(ally, skill("skill.perception"), StatusCode::FORBIDDEN).await;
    deny(&f.dm, skill("skill.stealth"), StatusCode::CONFLICT).await;
    deny(
        &f.dm,
        grant(revised, json!({"kind":"tool","tool":"Strumenti"})),
        StatusCode::CONFLICT,
    )
    .await;
    for attested in [
        (false, true, true),
        (true, false, true),
        (true, true, false),
    ] {
        deny(
            &f.dm,
            attack(attested.0, attested.1, attested.2),
            StatusCode::CONFLICT,
        )
        .await;
    }
    deny(
        &f.dm,
        grant(revised, json!({"kind":"attack","target":target})),
        StatusCode::CONFLICT,
    )
    .await;
    let mut creature_recipient = skill("skill.perception");
    creature_recipient["allies"] = json!([target]);
    deny(&f.dm, creature_recipient, StatusCode::BAD_REQUEST).await;

    // The effect is applied by the real Combat condition command. Manual tracking
    // keeps the ordinary pool visible but the condition prevents granting Help.
    apply(
        &f,
        &f.dm,
        "configureEconomy",
        json!({"participantId":helper,"mode":"manual","reason":"Contatore al tavolo"}),
    )
    .await;
    apply(&f,&f.dm,"condition",json!({"participantId":helper,"operation":"apply",
        "effect":{"name":"Incapacitato","description":"","concentration":false,"modifiers":[],"condition":"incapacitated"}})).await;
    let incapacitated = snapshot(&f, &f.dm).await;
    let effect = participant(&incapacitated, familiar)["effects"][0]["id"].clone();
    assert_eq!(
        participant(&incapacitated, familiar)["economy"]["pools"][0]["canHelp"],
        false
    );
    deny(&f.dm, attack(true, true, true), StatusCode::CONFLICT).await;
    apply(
        &f,
        &f.dm,
        "endEffect",
        json!({"participantId":helper,"effectId":effect}),
    )
    .await;

    let before = snapshot(&f, &f.dm).await;
    assert_eq!(
        participant(&before, familiar)["economy"]["pools"][0]["remaining"],
        1
    );
    assert!(before["active"]["help"].as_array().unwrap().is_empty());
    let request = command(&before, "grantHelp", skill("skill.perception"));
    let granted = send(&f, &f.dm, &request).await;
    assert_eq!(granted.status(), StatusCode::OK, "{}", body(granted).await);
    assert_eq!(send(&f, &f.dm, &request).await.status(), StatusCode::OK);
    let skill_granted = snapshot(&f, &f.dm).await;
    assert_eq!(
        participant(&skill_granted, familiar)["economy"]["pools"][0]["remaining"],
        0
    );
    assert_eq!(skill_granted["active"]["help"].as_array().unwrap().len(), 1);
    let help_id = &skill_granted["active"]["help"][0]["id"];
    let roll = new_help_roll(
        &f,
        "skill",
        "skill.perception",
        "normal",
        ally_character,
        None,
    )
    .await;
    let pending = help_roll_detail(&f, ally, &roll).await;
    assert_eq!(pending["recipients"][0]["helpId"], *help_id);
    let response = help_roll_change(&f, ally, &pending, Some(help_id), "answer").await;
    assert_eq!(
        f.api(
            ally,
            Method::PUT,
            &format!("/rolls/{roll}/{ally_character}"),
            Some(response)
        )
        .await
        .status(),
        StatusCode::OK
    );
    assert!(
        snapshot(&f, &f.dm).await["active"]["help"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    apply(&f, &f.dm, "nextTurn", json!({})).await;
    apply(
        &f,
        &f.dm,
        "attestMountedPosition",
        json!({"riderId":ally_id,"mountId":mount_id}),
    )
    .await;
    let mut mounted_help = attack(true, true, true);
    mounted_help["participantId"] = mount_id.clone();
    deny(&f.dm, mounted_help.clone(), StatusCode::CONFLICT).await;
    mounted_help["mountControl"] = json!("controlled");
    deny(&f.dm, mounted_help.clone(), StatusCode::CONFLICT).await;
    mounted_help["mountControl"] = json!("independent");
    apply(&f, &f.dm, "grantHelp", mounted_help).await;
    let independent = snapshot(&f, &f.dm).await;
    apply(
        &f,
        &f.dm,
        "withdrawHelp",
        json!({"participantId":mount_id,"helpId":independent["active"]["help"][0]["id"]}),
    )
    .await;
    apply(
        &f,
        &f.dm,
        "attestMountedPosition",
        json!({"riderId":ally_id,"mountId":null}),
    )
    .await;
    for _ in 0..3 {
        apply(&f, &f.dm, "nextTurn", json!({})).await;
    }

    // Seed only the object marker across the grant boundary; form application has
    // separate tests. Restore the exact encounter before running the live rolls.
    let fresh = snapshot(&f, &f.dm).await;
    let encounter = Uuid::parse_str(fresh["active"]["id"].as_str().unwrap()).unwrap();
    let state: Value =
        sqlx::query_scalar("SELECT state FROM grimoria.combat_encounters WHERE id=$1")
            .bind(encounter)
            .fetch_one(&db)
            .await
            .unwrap();
    for (transformed, status) in [
        (&target, StatusCode::BAD_REQUEST),
        (&ally_id, StatusCode::BAD_REQUEST),
        (&helper, StatusCode::CONFLICT),
    ] {
        let mut object = state.clone();
        let row = object["participants"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|row| row["id"] == *transformed)
            .unwrap();
        row["transformation"] = json!({"object":{}});
        sqlx::query("UPDATE grimoria.combat_encounters SET state=$2 WHERE id=$1")
            .bind(encounter)
            .bind(&object)
            .execute(&db)
            .await
            .unwrap();
        assert_eq!(
            send(
                &f,
                &f.dm,
                &command(&fresh, "grantHelp", attack(true, true, true))
            )
            .await
            .status(),
            status
        );
    }
    sqlx::query("UPDATE grimoria.combat_encounters SET state=$2 WHERE id=$1")
        .bind(encounter)
        .bind(&state)
        .execute(&db)
        .await
        .unwrap();

    apply(&f, &f.dm, "grantHelp", attack(true, true, true)).await;
    let attack_help = snapshot(&f, &f.dm).await["active"]["help"][0]["id"].clone();
    let strike = help_attack_roll(&f, ally_character, &fresh["active"]["id"], &target).await;
    let pending = help_roll_detail(&f, ally, &strike).await;
    assert_eq!(pending["recipients"][0]["helpId"], attack_help);
    let response = help_roll_change(&f, ally, &pending, Some(&attack_help), "answer").await;
    let result = f
        .api(
            ally,
            Method::PUT,
            &format!("/rolls/{strike}/{ally_character}"),
            Some(response),
        )
        .await;
    assert_eq!(result.status(), StatusCode::OK, "{}", body(result).await);
    for _ in 0..4 {
        apply(&f, &f.dm, "nextTurn", json!({})).await;
    }
    assert!(
        snapshot(&f, &f.dm).await["active"]["help"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    apply(
        &f,
        &f.dm,
        "grantHelp",
        grant(classic, json!({"kind":"task","task":"Cercare il varco"})),
    )
    .await;
    let task_help = snapshot(&f, &f.dm).await["active"]["help"][0]["id"].clone();
    let task = new_help_roll(
        &f,
        "skill",
        "skill.perception",
        "normal",
        ally_character,
        Some(json!({"kind":"task","task":"Cercare il varco"})),
    )
    .await;
    let pending = help_roll_detail(&f, ally, &task).await;
    assert_eq!(pending["recipients"][0]["helpId"], task_help);
    for _ in 0..4 {
        apply(&f, &f.dm, "nextTurn", json!({})).await;
    }
    let expired = help_roll_detail(&f, ally, &task).await;
    assert!(expired["recipients"][0].get("helpId").is_none());

    let mut group = attack(true, true, true);
    group["allies"] = json!([mount_id, ally_id]);
    apply(&f, &f.dm, "grantHelp", group).await;
    let awarded = snapshot(&f, &f.dm).await;
    let help_id = &awarded["active"]["help"][0]["id"];
    assert!(help_id.is_string());
    let pg_attack = help_attack_roll(&f, ally_character, &fresh["active"]["id"], &target).await;
    assert_eq!(
        help_roll_detail(&f, ally, &pg_attack).await["recipients"][0]["helpId"],
        *help_id
    );
    let strike = |view: &Value, opponent: &Value, help: Value, mode: Value| {
        json!({"participantId":mount_id,"operation":"usePhysicalAttack","actionId":"hooves",
            "visit":participant(view,mount)["creatureActions"]["visit"],"distanceFeet":5,
            "expectedHelpId":help,"physicalAttack":{"targetParticipantId":opponent,"natural":9,
                "hit":false,"modeEvidence":mode}})
    };
    let before_turn = snapshot(&f, &f.dm).await;
    let mut early = strike(&before_turn, &target, help_id.clone(), Value::Null);
    early["visit"] = json!(0);
    let rejected = send(&f, &f.dm, &command(&before_turn, "creatureAction", early)).await;
    assert_eq!(
        rejected.status(),
        StatusCode::CONFLICT,
        "{}",
        body(rejected).await
    );
    apply(&f, &f.dm, "nextTurn", json!({})).await;
    let visit = snapshot(&f, &f.dm).await;
    let preview =
        async |actor: &Member, opponent: &Value, disadvantage: bool, independent: bool| {
            let c = command(
                &visit,
                "creatureAttackMode",
                json!({
                    "participantId":mount_id,"targetId":opponent,"independentAttack":independent,
                    "circumstances":{"withinFiveFeet":true,"disadvantage":disadvantage}
                }),
            );
            let mut c = c;
            c.as_object_mut().unwrap().remove("commandId");
            call(
                &f.app,
                actor,
                Method::POST,
                &format!("{}/combat/preview", f.base),
                Some(c),
            )
            .await
        };
    for (opponent, disadvantage, independent, mode, help_visible) in [
        (&target, false, true, "advantage", true),
        (&target, true, true, "normal", true),
        (&target, false, false, "normal", false),
        (&ally_id, false, true, "normal", false),
    ] {
        let response = preview(&f.dm, opponent, disadvantage, independent).await;
        let status = response.status();
        let facts = body(response).await;
        assert_eq!(status, StatusCode::OK, "{facts}");
        assert_eq!(facts["mode"], mode, "{facts}");
        assert_eq!(
            facts["helpId"],
            if help_visible {
                help_id.clone()
            } else {
                Value::Null
            }
        );
    }
    assert_eq!(
        preview(ally, &target, false, true).await.status(),
        StatusCode::NOT_FOUND
    );
    let dice = json!({"expectedMode":"normal","dice":[9],
        "circumstances":{"withinFiveFeet":true,"disadvantage":true}});
    for (opponent, help, evidence, status) in [
        (
            &ally_id,
            help_id.clone(),
            dice.clone(),
            StatusCode::CONFLICT,
        ),
        (&target, Value::Null, dice.clone(), StatusCode::CONFLICT),
        (
            &target,
            help_id.clone(),
            Value::Null,
            StatusCode::BAD_REQUEST,
        ),
        (
            &target,
            help_id.clone(),
            json!({"expectedMode":"advantage","dice":[9,11],"circumstances":{"withinFiveFeet":true}}),
            StatusCode::BAD_REQUEST,
        ),
    ] {
        let rejected = send(
            &f,
            &f.dm,
            &command(
                &visit,
                "creatureAction",
                strike(&visit, opponent, help, evidence),
            ),
        )
        .await;
        assert_eq!(rejected.status(), status, "{}", body(rejected).await);
    }
    let player = snapshot(&f, ally).await;
    let mut unauthorized = command(
        &visit,
        "creatureAction",
        strike(&visit, &target, help_id.clone(), dice.clone()),
    );
    unauthorized["expectedMembershipEpoch"] = player["membershipEpoch"].clone();
    assert_eq!(
        send(&f, ally, &unauthorized).await.status(),
        StatusCode::FORBIDDEN
    );
    let unchanged = snapshot(&f, &f.dm).await;
    assert_eq!(unchanged["active"]["help"], visit["active"]["help"]);
    assert_eq!(unchanged["active"]["revision"], visit["active"]["revision"]);
    let accepted = command(
        &visit,
        "creatureAction",
        strike(&visit, &target, help_id.clone(), dice.clone()),
    );
    let response = send(&f, &f.dm, &accepted).await;
    let status = response.status();
    let receipt = body(response).await;
    assert_eq!(status, StatusCode::OK, "{receipt}");
    let retry = send(&f, &f.dm, &accepted).await;
    assert_eq!(retry.status(), StatusCode::OK);
    assert_eq!(body(retry).await, receipt);
    let history = call(
        &f.app,
        &f.dm,
        Method::GET,
        &format!("{}/combat/{encounter}/history", f.base),
        None,
    )
    .await;
    assert_eq!(history.status(), StatusCode::OK);
    let history = body(history).await;
    let items = history["items"].as_array().unwrap();
    let attack = items
        .iter()
        .find(|row| {
            row["detail"]["operation"] == "creatureAction"
                && row["detail"]["action"] == "usePhysicalAttack"
        })
        .unwrap();
    assert_eq!(attack["detail"]["physicalAttack"]["outcome"], "miss");
    assert_eq!(
        attack["detail"]["physicalAttack"]["physicalMode"]["mode"],
        "normal"
    );
    assert_eq!(attack["detail"]["helpId"], *help_id);
    assert_eq!(
        items
            .iter()
            .filter(|row| row["kind"] == "combat.help.used"
                && row["detail"]["helps"]
                    .as_array()
                    .is_some_and(|ids| ids.contains(help_id)))
            .count(),
        1,
    );
    let after = snapshot(&f, &f.dm).await;
    assert!(after["active"]["help"].as_array().unwrap().is_empty());
    assert_eq!(
        participant(&after, mount)["economy"]["pools"][0]["remaining"],
        0
    );
    assert_eq!(
        participant(&after, enemy)["hp"],
        participant(&visit, enemy)["hp"]
    );
    let duplicate = send(
        &f,
        &f.dm,
        &command(
            &after,
            "creatureAction",
            strike(&after, &target, help_id.clone(), dice),
        ),
    )
    .await;
    assert_eq!(duplicate.status(), StatusCode::CONFLICT);
    assert!(
        help_roll_detail(&f, ally, &pg_attack).await["recipients"][0]
            .get("helpId")
            .is_none()
    );
}

async fn new_help_roll(
    f: &Fixture,
    kind: &str,
    stat: &str,
    mode: &str,
    recipient: Uuid,
    context: Option<Value>,
) -> String {
    let dm = &f.dm;
    let body_data = json!({"protocolVersion":1,"commandId":Uuid::new_v4(),
        "expectedMembershipEpoch":f.program(dm).await["membershipEpoch"],"kind":kind,"stat":stat,
        "label":"Prova fisica","mode":mode,"recipients":[recipient],"helpContext":context});
    let response = f.api(dm, Method::POST, "/rolls", Some(body_data)).await;
    let status = response.status();
    let saved = body(response).await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    saved["id"].as_str().unwrap().into()
}

async fn help_roll_detail(f: &Fixture, actor: &Member, id: &str) -> Value {
    let response = f
        .api(actor, Method::GET, &format!("/rolls/{id}"), None)
        .await;
    let status = response.status();
    let result = body(response).await;
    assert_eq!(status, StatusCode::OK, "{result}");
    result
}

async fn help_roll_change(
    f: &Fixture,
    actor: &Member,
    roll: &Value,
    help: Option<&Value>,
    action: &str,
) -> Value {
    json!({"protocolVersion":1,"commandId":Uuid::new_v4(),"expectedMembershipEpoch":f.program(actor).await["membershipEpoch"],
        "expectedRevision":roll["recipients"][0]["revision"],"action":action,"total":12,"expectedHelpId":help})
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn exact_tools_use_rest_training_for_help_and_edition_bound_physical_checks(db: PgPool) {
    let f = Fixture::new(&db).await;
    let release = catalog_fixture(&db, f.campaign).await;
    let source = "action.codex.typed-assist";
    let acquired = "trait.codex.skill-versatility";
    let skill = "skill.codex.skill-perception";
    let kit = "equipment.codex.receipt-kit";
    let other_tool = "equipment.codex.other-kit";
    let hidden = "equipment.codex.hidden-kit";
    let reference = |entry: &str| json!({"entryId":entry,"packId":"synthetic-codex","packVersion":"1.0.0","revision":1});
    for (id, kind, visible, data) in [
        (
            source,
            "action",
            "dm",
            json!({"economy":"action","help":{
                "version":1,"check":"proficientSkillOrTool","attack":"firstAlly","expires":"startOfHelperNextTurn"
            }}),
        ),
        (acquired, "trait", "public", json!({})),
        (skill, "skill", "public", json!({"ability":"wis"})),
        (kit, "equipment", "public", json!({"category":"tool"})),
        (
            other_tool,
            "equipment",
            "public",
            json!({"category":"tool"}),
        ),
        (hidden, "equipment", "dm", json!({"category":"tool"})),
    ] {
        sqlx::query(
            "INSERT INTO grimoria.catalog_revisions (pack_key,entry_id,revision,fingerprint)
            SELECT pack_key,$2,1,'synthetic' FROM grimoria.catalog_releases WHERE id=$1",
        )
        .bind(release)
        .bind(id)
        .execute(&db)
        .await
        .unwrap();
        sqlx::query("INSERT INTO grimoria.catalog_entries
            (release_id,pack_key,entry_id,source_id,kind,revision,fingerprint,visibility,entry)
            SELECT id,pack_key,$2,'codex',$3,1,'synthetic',$4,$5 FROM grimoria.catalog_releases WHERE id=$1")
            .bind(release).bind(id).bind(kind).bind(visible).bind(json!({"data":data}))
            .execute(&db).await.unwrap();
        sqlx::query("INSERT INTO grimoria.catalog_translations(release_id,entry_id,language,name,description,aliases)
            VALUES ($1,$2,'en',$2,'Synthetic catalog entry','{}')")
            .bind(release).bind(id).execute(&db).await.unwrap();
    }

    let revised_pack = Uuid::new_v4();
    let revised_release = Uuid::new_v4();
    let revised_rule = "rule.phb-2024.booksection-section-63c-65c-65d";
    sqlx::query("INSERT INTO grimoria.catalog_packs (id,pack_id) VALUES ($1,'official.phb-2024')")
        .bind(revised_pack)
        .execute(&db)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO grimoria.catalog_releases (id,pack_key,pack_id,version,name,manifest,digest)
        VALUES ($1,$2,'official.phb-2024','1.0.0','Synthetic revised rules','{}',repeat('1',64))",
    )
    .bind(revised_release)
    .bind(revised_pack)
    .execute(&db)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO grimoria.catalog_sources (release_id,source_id,name,edition,family)
        VALUES ($1,'phb-2024','Synthetic revised source','2024','phb')",
    )
    .bind(revised_release)
    .execute(&db)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO grimoria.catalog_revisions (pack_key,entry_id,revision,fingerprint)
        VALUES ($1,$2,1,'synthetic')",
    )
    .bind(revised_pack)
    .bind(revised_rule)
    .execute(&db)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO grimoria.catalog_entries
        (release_id,pack_key,entry_id,source_id,kind,revision,fingerprint,visibility,entry)
        VALUES ($1,$2,$3,'phb-2024','rule',1,'synthetic','public','{}')",
    )
    .bind(revised_release)
    .bind(revised_pack)
    .bind(revised_rule)
    .execute(&db)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO grimoria.campaign_catalog_packs (campaign_id,pack_id,release_id)
        VALUES ($1,'official.phb-2024',$2)",
    )
    .bind(f.campaign)
    .bind(revised_release)
    .execute(&db)
    .await
    .unwrap();
    let [helper, revised, classic] = &f.players;
    let mut helper_swap = Value::Null;
    for (member, era) in [(helper, "2024"), (revised, "2024"), (classic, "historical")] {
        let character = member.character.unwrap();
        let initial = reference(skill);
        let proficiency = |entry: &str| json!({"key":entry,"entry":reference(entry),"sources":[reference(acquired)],"expertiseSources":[]});
        let group = format!("{acquired}@synthetic-codex@1.0.0@1/species/replacement");
        let mut grants = vec![json!({"source":reference(acquired),"level":1,"benefit":{
            "kind":"entry","entry":reference(acquired),"quantity":1
        }})];
        let mut proficiencies = vec![proficiency(skill)];
        if member.id != helper.id {
            proficiencies.push(proficiency(kit));
        } else {
            grants.push(json!({"source":reference(acquired),"level":1,"benefit":{
                "kind":"proficiency","entry":initial
            }}));
            helper_swap = json!([{"source":reference(acquired),"group":"replacement",
                "initial":initial,"selected":reference(kit)}]);
        }
        let report = json!({
            "originRules":era,"grants":grants,"stats":{"proficiencies":proficiencies},
            "choices":[{"id":group,"source":reference(acquired),"min":1,"max":1,"level":1,
                "options":[{"id":"perception","entry":initial,"benefits":[{"kind":"proficiency","entry":initial}]}]}],
            "retainedChoices":{(group):["perception"]}
        });
        let state = json!({"level":3,
            "abilityScores":{"strength":10,"dexterity":16,"constitution":10,"intelligence":10,"wisdom":14,"charisma":10}
        });
        sqlx::query("INSERT INTO grimoria.character_sheets(character_id,campaign_id,account_id,mode,build,state,evaluation)
            VALUES($1,$2,$3,'guided','{}',$4,$5)")
            .bind(character).bind(f.campaign).bind(member.id).bind(state).bind(report).execute(&db).await.unwrap();
        for entry in [acquired, skill, kit] {
            sqlx::query(
                "INSERT INTO grimoria.catalog_references
                (id,campaign_id,account_id,character_id,consumer,release_id,entry_id,revision)
                VALUES($1,$2,$3,$4,'typed-tool-test',$5,$6,1)",
            )
            .bind(Uuid::new_v4())
            .bind(f.campaign)
            .bind(member.id)
            .bind(character)
            .bind(release)
            .bind(entry)
            .execute(&db)
            .await
            .unwrap();
        }
    }

    opened(&f).await;
    let options = f.api(&f.dm, Method::GET, "/rolls/tool-options", None).await;
    assert_eq!(options.status(), StatusCode::OK);
    let options = body(options).await;
    assert_eq!(options["tools"].as_array().unwrap().len(), 2);
    assert!(!options.to_string().contains(hidden));
    assert_eq!(
        f.api(revised, Method::GET, "/rolls/tool-options", None)
            .await
            .status(),
        StatusCode::FORBIDDEN
    );
    apply(
        &f,
        &f.dm,
        "startEncounter",
        json!({"title":"Prova con strumenti","mode":"hidden",
        "characters":[helper.character,revised.character,classic.character]}),
    )
    .await;
    let prepared = snapshot(&f, &f.dm).await;
    for (name, total) in [
        ("Viandante 0", 18),
        ("Viandante 1", 14),
        ("Viandante 2", 10),
    ] {
        let row = &participant(&prepared, name)["rowId"];
        apply(&f, &f.dm, "initiative", json!({"rowId":row,"total":total})).await;
    }
    apply(&f, &f.dm, "startTurns", json!({})).await;
    let active = snapshot(&f, &f.dm).await;
    let grant = |selected: &str| {
        json!({
            "participantId":participant(&active,"Viandante 0")["id"],
            "allies":[participant(&active,"Viandante 1")["id"]],
            "scope":{"kind":"tool","tool":"Nome dichiarato","toolReference":reference(selected)},
            "source":{"entryId":source,"releaseId":release,"revision":1},"secret":true,"confirm":true
        })
    };
    let missing_training = send(&f, &f.dm, &command(&active, "grantHelp", grant(kit))).await;
    assert_eq!(
        missing_training.status(),
        StatusCode::CONFLICT,
        "{}",
        body(missing_training).await
    );
    sqlx::query("UPDATE grimoria.character_sheets SET state=jsonb_set(state,'{restProficiencyChoices}',$2) WHERE character_id=$1")
        .bind(helper.character).bind(helper_swap).execute(&db).await.unwrap();
    apply(&f, &f.dm, "grantHelp", grant(kit)).await;

    let context = |selected: &str| json!({"kind":"tool","tool":"Nome dichiarato","toolReference":reference(selected)});
    let recipient = revised.character.unwrap();
    for tool in [
        context(other_tool),
        json!({"kind":"tool","tool":"Nome dichiarato"}),
    ] {
        let roll = new_help_roll(
            &f,
            "skill",
            "skill.perception",
            "normal",
            recipient,
            Some(tool),
        )
        .await;
        let view = help_roll_detail(&f, revised, &roll).await;
        let facts = &view["recipients"][0];
        assert_eq!(facts["characterId"], json!(recipient), "{view}");
        assert!(facts.get("helpId").is_none(), "{view}");
        assert!(facts.get("mode").is_none(), "{view}");
        assert_eq!(view["mode"], "normal", "{view}");
        assert_eq!(facts["modifier"], 4.0, "{view}");
    }
    let ability = new_help_roll(
        &f,
        "ability",
        "dex",
        "normal",
        recipient,
        Some(context(kit)),
    )
    .await;
    let detail = help_roll_detail(&f, revised, &ability).await;
    assert_eq!(detail["recipients"][0]["modifier"], 5.0);
    assert_eq!(detail["recipients"][0]["mode"], "advantage");
    assert!(detail["recipients"][0]["helpId"].is_string());

    let classic_roll = new_help_roll(
        &f,
        "skill",
        "skill.perception",
        "normal",
        classic.character.unwrap(),
        Some(context(kit)),
    )
    .await;
    let detail = help_roll_detail(&f, classic, &classic_roll).await;
    let facts = &detail["recipients"][0];
    assert_eq!(facts["characterId"], json!(classic.character), "{detail}");
    assert!(facts.get("helpId").is_none(), "{detail}");
    assert!(facts.get("mode").is_none(), "{detail}");
    assert_eq!(detail["mode"], "normal", "{detail}");
    assert_eq!(facts["modifier"], 4.0, "{detail}");

    let mut named = context(kit);
    named["tool"] = json!("Altro nome per lo stesso riferimento");
    let revised_roll = new_help_roll(
        &f,
        "skill",
        "skill.perception",
        "disadvantage",
        recipient,
        Some(named),
    )
    .await;
    let detail = help_roll_detail(&f, revised, &revised_roll).await;
    let facts = &detail["recipients"][0];
    assert_eq!(facts["modifier"], 4.0);
    assert_eq!(detail["mode"], "disadvantage");
    assert_eq!(facts["mode"], "normal");
    assert!(facts["helpId"].is_string(), "{detail}");
    assert!(detail.get("_helpContext").is_none(), "{detail}");
    assert!(
        !detail.to_string().contains(source),
        "The player must not receive the private catalog source: {detail}"
    );
    assert_eq!(
        f.api(
            classic,
            Method::GET,
            &format!("/rolls/{revised_roll}"),
            None
        )
        .await
        .status(),
        StatusCode::NOT_FOUND
    );
    let answer = help_roll_change(&f, revised, &detail, Some(&facts["helpId"]), "answer").await;
    let path = format!("/rolls/{revised_roll}/{recipient}");
    let response = f
        .api(revised, Method::PUT, &path, Some(answer.clone()))
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    let receipt = body(response).await;
    let retry = f.api(revised, Method::PUT, &path, Some(answer)).await;
    assert_eq!(retry.status(), StatusCode::OK);
    assert_eq!(body(retry).await, receipt);
    let detail = help_roll_detail(&f, revised, &revised_roll).await;
    assert_eq!(detail["recipients"][0]["helpApplied"], true);
    assert_eq!(detail["recipients"][0]["total"], 12);
    assert!(
        help_roll_detail(&f, revised, &ability).await["recipients"][0]
            .get("helpId")
            .is_none()
    );
    let plain = new_help_roll(
        &f,
        "skill",
        "skill.perception",
        "normal",
        recipient,
        Some(context(kit)),
    )
    .await;
    let detail = help_roll_detail(&f, revised, &plain).await;
    assert!(detail["recipients"][0].get("helpId").is_none(), "{detail}");
    assert_eq!(detail["recipients"][0]["mode"], "advantage");
    assert_eq!(detail["recipients"][0]["modifier"], 4.0);
    sqlx::query(
        "UPDATE grimoria.character_sheets
        SET evaluation=jsonb_set(evaluation,'{stats,proficiencies,1,expertiseSources}',$2)
        WHERE character_id=$1",
    )
    .bind(recipient)
    .bind(json!([reference(acquired)]))
    .execute(&db)
    .await
    .unwrap();
    let expertise = new_help_roll(
        &f,
        "skill",
        "skill.perception",
        "normal",
        recipient,
        Some(context(kit)),
    )
    .await;
    let detail = help_roll_detail(&f, revised, &expertise).await;
    assert_eq!(detail["recipients"][0]["mode"], "advantage");
    assert_eq!(detail["recipients"][0]["modifier"], 6.0);
}
