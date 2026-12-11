use super::{
    combat::{apply, command, send, snapshot},
    *,
};

const CLASS: &str = "class.fixture.keeper";
const FEATURE: &str = "feature.fixture.steady";
const SPELL_A: &str = "spell.fixture.copper-thread";
const SPELL_B: &str = "spell.fixture.silver-thread";
const CREATURE: &str = "creature.fixture.murmur";

async fn installed(db: &PgPool, campaign: Uuid) -> Uuid {
    let release = catalog_fixture(db, campaign).await;
    let entries = [
        (
            CLASS,
            "class",
            json!({"levels":[{"level":19},{"level":20,"features":[{"target":FEATURE}]}]}),
        ),
        (
            FEATURE,
            "feature",
            json!({"concentrationCheck":{"version":1,"on":"damage","benefit":"maintain","allSpells":true}}),
        ),
        (SPELL_A, "spell", spell("abjuration")),
        (SPELL_B, "spell", spell("illusion")),
        (
            CREATURE,
            "creature",
            json!({"statBlock":{
                "hitPoints":36,"armorClass":10,"abilities":{"con":14},
                "bonusActions":[{"name":"Onda di vetro","description":"Capacità della creatura."}],
                "legendaryActions":[{"name":"Eco di vetro","description":"Capacità della creatura."}],
                "actionEconomy":{"version":1,
                    "recharge":[{"id":"glass-wave","section":"bonusActions","index":0,"minimum":6}],
                    "legendary":{"maximum":3,"actions":[{"id":"glass-echo","index":0,"cost":2}]}}
            }}),
        ),
    ];
    for (id, kind, data) in entries {
        sqlx::query(
            "INSERT INTO grimoria.catalog_revisions (pack_key,entry_id,revision,fingerprint)
            SELECT pack_key,$2,1,'synthetic' FROM grimoria.catalog_releases WHERE id=$1",
        )
        .bind(release)
        .bind(id)
        .execute(db)
        .await
        .unwrap();
        sqlx::query("INSERT INTO grimoria.catalog_entries
            (release_id,pack_key,entry_id,source_id,kind,revision,fingerprint,visibility,entry)
            SELECT id,pack_key,$2,'codex',$3,1,'synthetic','public',$4 FROM grimoria.catalog_releases WHERE id=$1")
            .bind(release).bind(id).bind(kind).bind(json!({"data":data})).execute(db).await.unwrap();
        sqlx::query("INSERT INTO grimoria.catalog_translations(release_id,entry_id,language,name,description,aliases)
            VALUES($1,$2,'it',$2,'Descrizione sintetica','{}')")
            .bind(release).bind(id).execute(db).await.unwrap();
    }
    sqlx::query("INSERT INTO grimoria.catalog_relations(release_id,entry_id,kind,target_release_id,target_entry_id)
        VALUES($1,$2,'/levels/1/features/0/target',$1,$3)")
        .bind(release).bind(CLASS).bind(FEATURE).execute(db).await.unwrap();
    release
}

fn spell(school: &str) -> Value {
    json!({"level":1,"concentration":true,"school":school,"duration":{"kind":"timed","amount":1,"unit":"minute"},
        "rules":{"version":1,"trigger":"effectApplied","contributions":[{"stat":"armor.class","operation":"add","value":{"op":"constant","value":2}}]}})
}

fn reference(entry_id: &str) -> Value {
    json!({"packId":"synthetic-codex","packVersion":"1.0.0","revision":1,"entryId":entry_id})
}

fn participant<'a>(view: &'a Value, name: &str) -> &'a Value {
    view["active"]["participants"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["name"] == name)
        .unwrap()
}

fn player_command(view: &Value, name: &str, action: &str, payload: Value) -> Value {
    let mut request = command(view, action, payload);
    request["expectedRevision"] = participant(view, name)["economy"]["revision"].clone();
    request
}

fn declaration(participant: &Value, previous: Value, spell: &str) -> Value {
    json!({"participantId":participant,"expectedConcentrationId":previous,
        "confirmReplacement":true,"castLevel":1,"spell":reference(spell)})
}

async fn damage(f: &Fixture, participant: &Value, amount: i32) -> Value {
    command(
        &snapshot(f, &f.dm).await,
        "creatureHp",
        json!({"participantId":participant,
        "operation":{"kind":"damage","basis":"final","parts":[{"type":"force","amount":amount}]}}),
    )
}

async fn rolls(f: &Fixture, actor: &Member) -> Vec<Value> {
    let response = f.api(actor, Method::GET, "/rolls?pending=true", None).await;
    let status = response.status();
    let view = body(response).await;
    assert_eq!(status, StatusCode::OK, "{view}");
    view["items"].as_array().unwrap().clone()
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn creature_action_concentration_uses_independent_instances_and_physical_checks(db: PgPool) {
    let f = Fixture::new(&db).await;
    let release = installed(&db, f.campaign).await;
    assert_eq!(
        call(
            &f.app,
            &f.dm,
            Method::POST,
            &format!("{}/sessions", f.base),
            Some(json!({}))
        )
        .await
        .status(),
        StatusCode::OK
    );
    let seed = |name| {
        json!({"name":name,"kind":"ally","group":"Echi","quantity":1,
        "reference":{"releaseId":release,"entryId":CREATURE,"revision":1},"controller":f.players[0].character,
        "creatureProgression":{"source":{"releaseId":release,"entryId":CLASS,"revision":1},"level":20}})
    };
    apply(&f, &f.dm, "startEncounter", json!({"title":"Incontro sintetico", "mode":"hidden",
        "characters":[f.players[0].character,f.players[1].character],"creatures":[seed("Prima"),seed("Seconda")]})).await;
    let initial = snapshot(&f, &f.dm).await;
    let creature_row = &participant(&initial, "Prima")["rowId"];
    assert_eq!(&participant(&initial, "Seconda")["rowId"], creature_row);
    let first = &participant(&initial, "Prima")["id"];
    let second = &participant(&initial, "Seconda")["id"];
    for (name, total) in [("Prima", 20), ("Viandante 0", 15), ("Viandante 1", 10)] {
        let row = &participant(&initial, name)["rowId"];
        apply(&f, &f.dm, "initiative", json!({"rowId":row,"total":total})).await;
    }
    apply(&f, &f.dm, "startTurns", json!({})).await;
    for (name, caster, target) in [("Prima", first, second), ("Seconda", second, first)] {
        apply(
            &f,
            &f.dm,
            "startCreatureConcentration",
            declaration(caster, Value::Null, SPELL_A),
        )
        .await;
        let current = snapshot(&f, &f.dm).await;
        apply(&f, &f.dm, "applyCreatureConcentration", json!({"participantId":caster,
            "concentrationId":participant(&current, name)["concentration"]["id"],"targetParticipantIds":[target]})).await;
    }
    let ready = snapshot(&f, &f.dm).await;
    let row = participant(&ready, "Prima");
    let previous = &row["concentration"]["id"];
    let use_recharge = |expected: &Value, confirm: bool, rounds: u8| {
        json!({"operation":"useRecharge","participantId":first,"actionId":"glass-wave",
            "visit":row["creatureActions"]["visit"],"concentration":{"expectedConcentrationId":expected,
                "confirmReplacement":confirm,"rounds":rounds}})
    };
    for (expected, confirm, rounds, status) in [
        (&Value::Null, true, 3, StatusCode::CONFLICT),
        (previous, false, 3, StatusCode::CONFLICT),
        (previous, true, 0, StatusCode::BAD_REQUEST),
    ] {
        let attempt = command(
            &ready,
            "creatureAction",
            use_recharge(expected, confirm, rounds),
        );
        assert_eq!(send(&f, &f.dm, &attempt).await.status(), status);
        assert_eq!(snapshot(&f, &f.dm).await, ready);
    }
    let player = snapshot(&f, &f.players[0]).await;
    let not_dm = player_command(
        &player,
        "Prima",
        "creatureAction",
        use_recharge(previous, true, 3),
    );
    assert_eq!(
        send(&f, &f.players[0], &not_dm).await.status(),
        StatusCode::FORBIDDEN
    );
    let action = command(&ready, "creatureAction", use_recharge(previous, true, 3));
    let response = send(&f, &f.dm, &action).await;
    let status = response.status();
    let result = body(response).await;
    assert_eq!(status, StatusCode::OK, "{result}");
    let replay = send(&f, &f.dm, &action).await;
    assert_eq!(replay.status(), StatusCode::OK);
    assert_eq!(body(replay).await, result);
    let view = snapshot(&f, &f.dm).await;
    let a = participant(&view, "Prima");
    let b = participant(&view, "Seconda");
    let action_id = &a["concentration"]["id"];
    assert_ne!(action_id, previous);
    assert!(action_id.as_str().is_some());
    assert_eq!(
        a["concentration"],
        json!({"id":action_id,"name":"Onda di vetro",
        "roundsRemaining":3,"durationStatus":"counting","canApplyEffects":false})
    );
    assert_eq!(a["armorClass"], 12);
    assert_eq!(b["armorClass"], 10);
    assert_eq!(a["creatureActions"]["recharge"][0]["remaining"], 0);
    assert_eq!(b["creatureActions"]["recharge"][0]["remaining"], 1);
    let recorded: Value = sqlx::query_scalar(
        "SELECT member->'creatureConcentration'->'action' FROM grimoria.combat_encounters
         CROSS JOIN LATERAL jsonb_array_elements(state->'participants') AS member
         WHERE campaign_id=$1 AND member->>'id'=$2",
    )
    .bind(f.campaign)
    .bind(first.as_str().unwrap())
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(
        recorded,
        json!({"id":"glass-wave","commandId":action["commandId"],
        "profile":{"entryId":CREATURE,"revision":1,"releaseId":release}})
    );
    assert_eq!(
        participant(&snapshot(&f, &f.players[0]).await, "Prima")["concentration"],
        a["concentration"]
    );
    assert!(
        !snapshot(&f, &f.players[1])
            .await
            .to_string()
            .contains(action_id.as_str().unwrap())
    );
    let arbitrary_effect = command(
        &view,
        "applyCreatureConcentration",
        json!({"participantId":first,
        "concentrationId":action_id,"targetParticipantIds":[second]}),
    );
    assert_eq!(
        send(&f, &f.dm, &arbitrary_effect).await.status(),
        StatusCode::CONFLICT
    );

    for id in [first, second] {
        let hit = damage(&f, id, 1).await;
        assert_eq!(send(&f, &f.dm, &hit).await.status(), StatusCode::OK);
    }
    let requests = rolls(&f, &f.dm).await;
    assert_eq!(
        requests.len(),
        1,
        "the spell benefit applies to the twin's spell only"
    );
    let check = &requests[0];
    assert_eq!(check["dc"], 10);
    assert_eq!(check["mode"], "normal");
    assert_eq!(check["recipients"][0]["participantId"], *first);
    let personal = rolls(&f, &f.players[0]).await;
    assert_eq!(personal.len(), 1);
    assert!(personal[0].get("dc").is_none());
    assert!(rolls(&f, &f.players[1]).await.is_empty());
    let path = format!(
        "/rolls/{}/{}",
        check["id"].as_str().unwrap(),
        first.as_str().unwrap()
    );
    let response = f
        .api(
            &f.players[0],
            Method::PUT,
            &path,
            Some(json!({"protocolVersion":1,
        "commandId":Uuid::new_v4(),"expectedMembershipEpoch":player["membershipEpoch"],
        "expectedRevision":1,"action":"answer","total":3})),
        )
        .await;
    assert_eq!(
        response.status(),
        StatusCode::OK,
        "{}",
        body(response).await
    );
    let view = snapshot(&f, &f.dm).await;
    assert!(participant(&view, "Prima")["concentration"].is_null());
    assert_eq!(participant(&view, "Prima")["armorClass"], 12);
    let other = participant(&view, "Seconda")["concentration"]["id"].clone();
    assert!(!other.is_null());

    apply(
        &f,
        &f.dm,
        "openLegendaryWindow",
        json!({"participantId":first}),
    )
    .await;
    let view = snapshot(&f, &f.dm).await;
    apply(
        &f,
        &f.dm,
        "creatureAction",
        json!({"operation":"useLegendary","participantId":second,
        "actionId":"glass-echo","windowId":view["active"]["legendaryWindow"]["id"],
        "concentration":{"expectedConcentrationId":other,"confirmReplacement":true,"rounds":2}}),
    )
    .await;
    let view = snapshot(&f, &f.dm).await;
    let b = participant(&view, "Seconda");
    assert_ne!(b["concentration"]["id"], other);
    assert_eq!(b["concentration"]["name"], "Eco di vetro");
    assert_eq!(b["concentration"]["roundsRemaining"], 2);
    assert_eq!(b["creatureActions"]["legendary"]["remaining"], 1);
    assert_eq!(participant(&view, "Prima")["armorClass"], 10);
    apply(
        &f,
        &f.dm,
        "closeLegendaryWindow",
        json!({"windowId":view["active"]["legendaryWindow"]["id"]}),
    )
    .await;
    for remaining in [1, 0] {
        for _ in 0..3 {
            apply(&f, &f.dm, "nextTurn", json!({})).await;
        }
        let view = snapshot(&f, &f.dm).await;
        let focus = &participant(&view, "Seconda")["concentration"];
        if remaining == 0 {
            assert!(focus.is_null());
        } else {
            assert_eq!(focus["roundsRemaining"], remaining);
        }
    }
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn creature_action_concentration_resolves_edition_before_spending_the_use(db: PgPool) {
    let f = Fixture::new(&db).await;
    let release = installed(&db, f.campaign).await;
    sqlx::query(
        "UPDATE grimoria.catalog_sources SET edition='system',family='codex' WHERE release_id=$1",
    )
    .bind(release)
    .execute(&db)
    .await
    .unwrap();
    sqlx::query("UPDATE grimoria.catalog_entries SET entry=jsonb_set(entry,'{data,statBlock,hitPoints}','120')
        WHERE release_id=$1 AND entry_id=$2")
        .bind(release).bind(CREATURE).execute(&db).await.unwrap();
    let open = call(
        &f.app,
        &f.dm,
        Method::POST,
        &format!("{}/sessions", f.base),
        Some(json!({})),
    )
    .await;
    assert_eq!(open.status(), StatusCode::OK);
    let seed = |name| {
        json!({"name":name,"kind":"ally","group":"Echi","quantity":1,
        "reference":{"releaseId":release,"entryId":CREATURE,"revision":1},"controller":f.players[0].character})
    };
    apply(&f, &f.dm, "startEncounter", json!({"title":"Incontro sintetico", "mode":"hidden",
        "characters":[f.players[0].character],"creatures":[seed("Attestata"),seed("Classica"),seed("Vincolata")]})).await;
    let initial = snapshot(&f, &f.dm).await;
    for (name, total) in [("Attestata", 20), ("Viandante 0", 10)] {
        apply(
            &f,
            &f.dm,
            "initiative",
            json!({"rowId":participant(&initial,name)["rowId"],"total":total}),
        )
        .await;
    }
    apply(&f, &f.dm, "startTurns", json!({})).await;
    let ready = snapshot(&f, &f.dm).await;
    let operation = |view: &Value, name, edition: Option<&str>, rounds: u32| {
        let subject = participant(view, name);
        json!({"operation":"useRecharge","participantId":subject["id"],
            "actionId":"glass-wave","visit":subject["creatureActions"]["visit"],
            "concentration":{"expectedConcentrationId":null,"rounds":rounds,"edition":edition}})
    };
    let use_action = |view: &Value, name, edition, rounds| {
        command(
            view,
            "creatureAction",
            operation(view, name, edition, rounds),
        )
    };
    for (edition, rounds) in [(None, 3), (Some("2024"), 0)] {
        let response = send(&f, &f.dm, &use_action(&ready, "Attestata", edition, rounds)).await;
        assert_eq!(
            response.status(),
            StatusCode::BAD_REQUEST,
            "{}",
            body(response).await
        );
        assert_eq!(snapshot(&f, &f.dm).await, ready);
    }
    let player = snapshot(&f, &f.players[0]).await;
    let illicit = player_command(
        &player,
        "Attestata",
        "creatureAction",
        operation(&ready, "Attestata", Some("2024"), 3),
    );
    assert_eq!(
        send(&f, &f.players[0], &illicit).await.status(),
        StatusCode::FORBIDDEN
    );
    assert_eq!(snapshot(&f, &f.dm).await, ready);

    sqlx::query(
        "INSERT INTO grimoria.catalog_sources (release_id,source_id,name,edition,family) VALUES
        ($1,'classic-core','Regole della prova 2014','2014','phb'),
        ($1,'revised-core','Regole della prova 2024','2024','phb')",
    )
    .bind(release)
    .execute(&db)
    .await
    .unwrap();
    let ambiguous = send(&f, &f.dm, &use_action(&ready, "Attestata", None, 3)).await;
    assert_eq!(
        ambiguous.status(),
        StatusCode::BAD_REQUEST,
        "{}",
        body(ambiguous).await
    );
    assert_eq!(snapshot(&f, &f.dm).await, ready);
    let attested = use_action(&ready, "Attestata", Some("2024"), 3);
    let response = send(&f, &f.dm, &attested).await;
    assert_eq!(
        response.status(),
        StatusCode::OK,
        "{}",
        body(response).await
    );
    let first_result = body(response).await;

    sqlx::query(
        "DELETE FROM grimoria.catalog_sources WHERE release_id=$1 AND source_id='revised-core'",
    )
    .bind(release)
    .execute(&db)
    .await
    .unwrap();
    let current = snapshot(&f, &f.dm).await;
    let rejected = send(
        &f,
        &f.dm,
        &use_action(&current, "Classica", Some("2024"), 3),
    )
    .await;
    assert_eq!(
        rejected.status(),
        StatusCode::CONFLICT,
        "{}",
        body(rejected).await
    );
    assert_eq!(snapshot(&f, &f.dm).await, current);
    let classic = send(&f, &f.dm, &use_action(&current, "Classica", None, 3)).await;
    assert_eq!(classic.status(), StatusCode::OK, "{}", body(classic).await);

    sqlx::query("UPDATE grimoria.catalog_sources SET edition='2024' WHERE release_id=$1 AND source_id='classic-core'")
        .bind(release).execute(&db).await.unwrap();
    sqlx::query("UPDATE grimoria.catalog_sources SET edition='2014' WHERE release_id=$1 AND source_id='codex'")
        .bind(release).execute(&db).await.unwrap();
    let current = snapshot(&f, &f.dm).await;
    let rejected = send(
        &f,
        &f.dm,
        &use_action(&current, "Vincolata", Some("2024"), 3),
    )
    .await;
    assert_eq!(
        rejected.status(),
        StatusCode::CONFLICT,
        "{}",
        body(rejected).await
    );
    assert_eq!(snapshot(&f, &f.dm).await, current);
    let pinned = send(&f, &f.dm, &use_action(&current, "Vincolata", None, 3)).await;
    assert_eq!(pinned.status(), StatusCode::OK, "{}", body(pinned).await);
    let replay = send(&f, &f.dm, &attested).await;
    assert_eq!(replay.status(), StatusCode::OK);
    assert_eq!(body(replay).await, first_result);

    let focused = snapshot(&f, &f.dm).await;
    for (name, edition, dc) in [
        ("Attestata", "2024", 30),
        ("Classica", "2014", 34),
        ("Vincolata", "2014", 34),
    ] {
        let id = &participant(&focused, name)["id"];
        let stored_focus: Value = sqlx::query_scalar(
            "SELECT member->'creatureConcentration' FROM grimoria.combat_encounters
             CROSS JOIN LATERAL jsonb_array_elements(state->'participants') AS member
             WHERE campaign_id=$1 AND member->>'id'=$2",
        )
        .bind(f.campaign)
        .bind(id.as_str().unwrap())
        .fetch_one(&db)
        .await
        .unwrap();
        assert_eq!(stored_focus["edition"], edition);
        assert_eq!(
            stored_focus["action"]["profile"],
            json!({"entryId":CREATURE,"revision":1,"releaseId":release})
        );
        let impact = send(&f, &f.dm, &damage(&f, id, 68).await).await;
        assert_eq!(impact.status(), StatusCode::OK, "{}", body(impact).await);
        let items = rolls(&f, &f.dm).await;
        let request = items
            .iter()
            .find(|item| item["recipients"][0]["participantId"] == *id)
            .unwrap();
        assert_eq!(request["dc"], dc);
        assert_eq!(request["mode"], "normal");
    }
    assert!(
        rolls(&f, &f.players[0])
            .await
            .iter()
            .all(|item| item.get("dc").is_none())
    );
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn creature_focus_keeps_instance_rules_dependencies_and_physical_responses_private(
    db: PgPool,
) {
    let mut f = Fixture::new(&db).await;
    let release = installed(&db, f.campaign).await;
    let sheet_character = f.players[1].character.unwrap();
    sqlx::query("INSERT INTO grimoria.character_sheets(character_id,campaign_id,account_id,mode,build,state)
        VALUES($1,$2,$3,'transcription','{}','{\"effects\":[]}')")
        .bind(sheet_character).bind(f.campaign).bind(f.players[1].id).execute(&db).await.unwrap();
    let response = call(
        &f.app,
        &f.dm,
        Method::POST,
        &format!("{}/sessions", f.base),
        Some(json!({})),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let seed = |name, level, controller| {
        json!({"name":name,"kind":"ally","quantity":1,"maxHp":30,"armorClass":10,"group":"Compagni",
        "controller":controller,"creatureProgression":{"source":{"releaseId":release,"entryId":CLASS,"revision":1},"level":level}})
    };
    apply(&f,&f.dm,"startEncounter",json!({"title":"Incontro sintetico","mode":"hidden",
        "characters":[f.players[0].character,f.players[1].character],
        "creatures":[seed("Custode",20,f.players[0].character),seed("Allievo",19,f.players[0].character),
            seed("Archivista",20,None),seed("Guida",19,None)]})).await;
    let view = snapshot(&f, &f.dm).await;
    let (keeper, trainee, archivist, guide) = (
        participant(&view, "Custode")["id"].clone(),
        participant(&view, "Allievo")["id"].clone(),
        participant(&view, "Archivista")["id"].clone(),
        participant(&view, "Guida")["id"].clone(),
    );
    let sheet_participant = participant(&view, "Viandante 1")["id"].clone();
    assert_eq!(
        participant(&view, "Custode")["rowId"],
        participant(&view, "Allievo")["rowId"]
    );
    let player_view = snapshot(&f, &f.players[0]).await;
    let start_keeper = player_command(
        &player_view,
        "Custode",
        "startCreatureConcentration",
        declaration(&keeper, Value::Null, SPELL_A),
    );
    assert_eq!(
        send(&f, &f.players[0], &start_keeper).await.status(),
        StatusCode::OK
    );
    assert_eq!(
        send(&f, &f.players[0], &start_keeper).await.status(),
        StatusCode::OK
    );
    let focus = participant(&snapshot(&f, &f.dm).await, "Custode")["concentration"]["id"].clone();
    let start_trainee = player_command(
        &player_view,
        "Allievo",
        "startCreatureConcentration",
        declaration(&trainee, Value::Null, SPELL_B),
    );
    assert_eq!(
        send(&f, &f.players[0], &start_trainee).await.status(),
        StatusCode::OK
    );
    let start_guide = command(
        &snapshot(&f, &f.dm).await,
        "startCreatureConcentration",
        declaration(&guide, Value::Null, SPELL_B),
    );
    assert_eq!(send(&f, &f.dm, &start_guide).await.status(), StatusCode::OK);
    let guide_focus =
        participant(&snapshot(&f, &f.dm).await, "Guida")["concentration"]["id"].clone();
    apply(&f,&f.dm,"applyCreatureConcentration",json!({"participantId":keeper,"concentrationId":focus,"targetParticipantIds":[trainee,archivist,sheet_participant]})).await;
    apply(&f,&f.dm,"applyCreatureConcentration",json!({"participantId":guide,"concentrationId":guide_focus,"targetParticipantIds":[trainee]})).await;
    let view = snapshot(&f, &f.dm).await;
    assert_eq!(participant(&view, "Allievo")["armorClass"], 14);
    assert_eq!(participant(&view, "Archivista")["armorClass"], 12);
    let stored_effects: Value = sqlx::query_scalar(
        "SELECT state->'effects' FROM grimoria.character_sheets WHERE character_id=$1",
    )
    .bind(sheet_character)
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(stored_effects[0]["concentrationId"], focus);
    let peer = snapshot(&f, &f.players[1]).await;
    assert!(!peer.to_string().contains("concentration"));
    assert!(
        !snapshot(&f, &f.players[0])
            .await
            .to_string()
            .contains("creatureProgression")
    );

    for id in [&keeper, &trainee] {
        apply(&f,&f.dm,"creatureHp",json!({"participantId":id,"operation":{"kind":"grantTemporary","amount":8,"replace":true}})).await;
        let event = damage(&f, id, 4).await;
        for _ in 0..2 {
            let response = send(&f, &f.dm, &event).await;
            let status = response.status();
            assert_eq!(status, StatusCode::OK, "{}", body(response).await);
        }
    }
    let second = damage(&f, &trainee, 4).await;
    assert_eq!(send(&f, &f.dm, &second).await.status(), StatusCode::OK);
    let dm_rolls = rolls(&f, &f.dm).await;
    assert_eq!(dm_rolls.len(), 2);
    assert!(
        dm_rolls
            .iter()
            .all(|roll| roll["recipients"][0]["participantId"] == trainee && roll["dc"] == 10)
    );
    let player_rolls = rolls(&f, &f.players[0]).await;
    assert_eq!(player_rolls.len(), 2);
    assert!(player_rolls.iter().all(|roll| roll.get("dc").is_none()));
    assert!(rolls(&f, &f.players[1]).await.is_empty());
    assert!(rolls(&f, &f.players[2]).await.is_empty());
    // Rebuild the HTTP router with the same durable state after a process restart.
    f.app = router(
        StatusService::new(ReleaseInfo {
            version: "test-restart".into(),
            revision: "synthetic".into(),
        }),
        db.clone(),
        f._web.path(),
    );
    assert_eq!(rolls(&f, &f.players[0]).await.len(), 2);
    let answer_path = |roll: &Value| {
        format!(
            "/rolls/{}/{}",
            roll["id"].as_str().unwrap(),
            trainee.as_str().unwrap()
        )
    };
    let answer = |total| {
        json!({"protocolVersion":1,"commandId":Uuid::new_v4(),
        "expectedMembershipEpoch":player_view["membershipEpoch"],"expectedRevision":1,"action":"answer","total":total})
    };
    let low = answer(3);
    let path = answer_path(&dm_rolls[0]);
    for _ in 0..2 {
        let response = f
            .api(&f.players[0], Method::PUT, &path, Some(low.clone()))
            .await;
        let status = response.status();
        assert_eq!(status, StatusCode::OK, "{}", body(response).await);
    }
    assert_eq!(
        f.api(
            &f.players[0],
            Method::PUT,
            &answer_path(&dm_rolls[1]),
            Some(answer(20))
        )
        .await
        .status(),
        StatusCode::CONFLICT
    );
    let view = snapshot(&f, &f.dm).await;
    assert!(participant(&view, "Allievo")["concentration"].is_null());
    assert_eq!(participant(&view, "Custode")["concentration"]["id"], focus);
    assert_eq!(
        participant(&view, "Guida")["concentration"]["id"],
        guide_focus
    );

    let environment = command(
        &view,
        "requestCreatureConcentrationCheck",
        json!({"participantId":keeper,"concentrationId":focus,"dc":16}),
    );
    assert_eq!(send(&f, &f.dm, &environment).await.status(), StatusCode::OK);
    let env = rolls(&f, &f.players[0]).await;
    assert_eq!(env.len(), 1);
    assert_eq!(env[0]["recipients"][0]["participantId"], keeper);
    let replace = command(
        &snapshot(&f, &f.dm).await,
        "startCreatureConcentration",
        declaration(&keeper, focus.clone(), SPELL_B),
    );
    assert_eq!(send(&f, &f.dm, &replace).await.status(), StatusCode::OK);
    let view = snapshot(&f, &f.dm).await;
    assert_eq!(participant(&view, "Allievo")["armorClass"], 12);
    assert_eq!(participant(&view, "Archivista")["armorClass"], 10);
    let stored_effects: Value = sqlx::query_scalar(
        "SELECT state->'effects' FROM grimoria.character_sheets WHERE character_id=$1",
    )
    .bind(sheet_character)
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(stored_effects, json!([]));
    assert!(rolls(&f, &f.players[0]).await.is_empty());
    let hit = damage(&f, &keeper, 1).await;
    assert_eq!(send(&f, &f.dm, &hit).await.status(), StatusCode::OK);
    assert!(rolls(&f, &f.dm).await.is_empty());
    apply(
        &f,
        &f.dm,
        "creatureHp",
        json!({"participantId":keeper,"operation":{"kind":"setCurrent","current":0}}),
    )
    .await;
    assert!(participant(&snapshot(&f, &f.dm).await, "Custode")["concentration"].is_null());
    let hit = damage(&f, &guide, 5).await;
    assert_eq!(send(&f, &f.dm, &hit).await.status(), StatusCode::OK);
    assert!(rolls(&f, &f.players[0]).await.is_empty());
    let dm = rolls(&f, &f.dm).await;
    assert_eq!(dm.len(), 1);
    assert_eq!(dm[0]["recipients"][0]["participantId"], guide);
    let view = snapshot(&f, &f.dm).await;
    let source = view["active"]["id"].clone();
    let check = |roll: &Value| {
        format!(
            "/rolls/{}/{}",
            roll["id"].as_str().unwrap(),
            guide.as_str().unwrap()
        )
    };
    let correct = json!({"protocolVersion":1,"commandId":Uuid::new_v4(),"expectedMembershipEpoch":view["membershipEpoch"],
        "expectedRevision":1,"action":"correct","total":12,"concentrationOutcome":"retained"});
    let corrected = f
        .api(&f.dm, Method::PUT, &check(&dm[0]), Some(correct))
        .await;
    assert_eq!(corrected.status(), StatusCode::OK);
    apply(
        &f,
        &f.dm,
        "control",
        json!({"participantId":guide,"controller":f.players[0].character}),
    )
    .await;
    let hit = damage(&f, &guide, 1).await;
    assert_eq!(send(&f, &f.dm, &hit).await.status(), StatusCode::OK);
    let assigned_roll = rolls(&f, &f.players[0]).await.pop().unwrap();
    apply(
        &f,
        &f.dm,
        "control",
        json!({"participantId":guide,"controller":f.players[1].character}),
    )
    .await;
    assert!(rolls(&f, &f.players[0]).await.is_empty());
    assert!(rolls(&f, &f.players[1]).await.is_empty());
    assert_eq!(
        f.api(
            &f.players[0],
            Method::PUT,
            &check(&assigned_roll),
            Some(answer(20))
        )
        .await
        .status(),
        StatusCode::NOT_FOUND
    );
    let hit = damage(&f, &guide, 1).await;
    assert_eq!(send(&f, &f.dm, &hit).await.status(), StatusCode::OK);
    assert!(rolls(&f, &f.players[0]).await.is_empty());
    let current_roll = rolls(&f, &f.players[1]).await.pop().unwrap()["id"].clone();
    apply(&f, &f.dm, "remove", json!({"participantId":guide})).await;
    apply(&f, &f.dm, "conclude", json!({})).await;
    let closed = call(
        &f.app,
        &f.dm,
        Method::GET,
        &format!("{}/combat/{}", f.base, source.as_str().unwrap()),
        None,
    )
    .await;
    let closed = body(closed).await;
    assert!(
        closed["suspendedCreatures"]
            .as_array()
            .unwrap()
            .iter()
            .any(|row| row["id"] == guide)
    );
    let old = body(
        f.api(
            &f.dm,
            Method::GET,
            &format!("/rolls/{}", current_roll.as_str().unwrap()),
            None,
        )
        .await,
    )
    .await;
    assert_eq!(old["recipients"][0]["status"], "cancelled");
    apply(
        &f,
        &f.dm,
        "startEncounter",
        json!({"title":"Incontro successivo","characters":[f.players[0].character]}),
    )
    .await;
    for id in [&guide, &trainee] {
        apply(
            &f,
            &f.dm,
            "returnCreature",
            json!({"sourceEncounterId":source,"participantId":id,"controller":null}),
        )
        .await;
    }
    let restored = snapshot(&f, &f.dm).await;
    assert_eq!(
        participant(&restored, "Guida")["concentration"]["id"],
        guide_focus
    );
    assert_eq!(
        participant(&restored, "Guida")["concentration"]["durationStatus"],
        "suspended"
    );
    assert_eq!(participant(&restored, "Allievo")["armorClass"], 12);
    apply(
        &f,
        &f.dm,
        "resumeCreatureConcentration",
        json!({"participantId":guide,"concentrationId":guide_focus}),
    )
    .await;
    assert_eq!(
        participant(&snapshot(&f, &f.dm).await, "Guida")["concentration"]["durationStatus"],
        "counting"
    );
    apply(
        &f,
        &f.dm,
        "creatureLife",
        json!({"participantId":guide,"dead":true,"reason":"Cessazione sintetica"}),
    )
    .await;
    let ended = snapshot(&f, &f.dm).await;
    assert!(participant(&ended, "Guida")["concentration"].is_null());
    assert_eq!(participant(&ended, "Allievo")["armorClass"], 10);
}
