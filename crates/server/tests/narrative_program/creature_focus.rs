use super::{
    combat::{apply, command, send, snapshot},
    *,
};

const CLASS: &str = "class.fixture.keeper";
const FEATURE: &str = "feature.fixture.steady";
const SPELL_A: &str = "spell.fixture.copper-thread";
const SPELL_B: &str = "spell.fixture.silver-thread";
const CONSENT_SPELL: &str = "spell.fixture.consenting-ward";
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
            CONSENT_SPELL,
            "spell",
            json!({"level":1,"concentration":true,"school":"abjuration",
                "duration":{"kind":"timed","amount":1,"unit":"minute"},
                "castEffectWindow":{"version":1,"on":"willing"},
                "effectLifecycle":{"version":1,"damageResistances":["psychic"],
                    "savingThrowAdvantages":["int"]}}),
        ),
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
async fn creature_focus_cannot_apply_cast_defenses_without_recipient_consent(db: PgPool) {
    let f = Fixture::new(&db).await;
    installed(&db, f.campaign).await;
    let character = f.players[1].character.unwrap();
    sqlx::query("INSERT INTO grimoria.character_sheets(character_id,campaign_id,account_id,mode,build,state)
        VALUES($1,$2,$3,'transcription','{}','{\"effects\":[]}')")
        .bind(character).bind(f.campaign).bind(f.players[1].id).execute(&db).await.unwrap();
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
    apply(&f,&f.dm,"startEncounter",json!({"title":"Consenso sintetico","mode":"hidden",
        "characters":[f.players[0].character,character],"creatures":[
            {"name":"Custode","kind":"ally","quantity":1,"maxHp":24,"armorClass":10,"controller":f.players[0].character},
            {"name":"Bersaglio","kind":"ally","quantity":1,"maxHp":24,"armorClass":10}
        ]})).await;
    let view = snapshot(&f, &f.dm).await;
    let caster = &participant(&view, "Custode")["id"];
    let creature = &participant(&view, "Bersaglio")["id"];
    let sheet = &participant(&view, "Viandante 1")["id"];
    apply(
        &f,
        &f.dm,
        "startCreatureConcentration",
        declaration(caster, Value::Null, CONSENT_SPELL),
    )
    .await;
    let before = snapshot(&f, &f.dm).await;
    let focus = &participant(&before, "Custode")["concentration"];
    assert_eq!(focus["canApplyEffects"], false);
    let peer = snapshot(&f, &f.players[1]).await;
    assert!(!peer.to_string().contains(focus["id"].as_str().unwrap()));
    let stored_sheet = async || {
        sqlx::query_as::<_, (i32, Value)>(
            "SELECT revision,state FROM grimoria.character_sheets WHERE character_id=$1",
        )
        .bind(character)
        .fetch_one(&db)
        .await
        .unwrap()
    };
    let prior_sheet = stored_sheet().await;
    for targets in [json!([creature]), json!([sheet]), json!([sheet, creature])] {
        let intent = command(
            &before,
            "applyCreatureConcentration",
            json!({
                "participantId":caster,"concentrationId":focus["id"],"targetParticipantIds":targets
            }),
        );
        let response = send(&f, &f.dm, &intent).await;
        assert_eq!(response.status(), StatusCode::CONFLICT);
        assert_eq!(
            body(response).await["error"]["message"],
            "Applica l’effetto dal lancio e attesta il consenso del destinatario."
        );
        assert_eq!(snapshot(&f, &f.dm).await, before);
        assert_eq!(stored_sheet().await, prior_sheet);
        let receipt: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT FROM grimoria.game_command_receipts
            WHERE campaign_id=$1 AND command_id=$2)",
        )
        .bind(f.campaign)
        .bind(Uuid::parse_str(intent["commandId"].as_str().unwrap()).unwrap())
        .fetch_one(&db)
        .await
        .unwrap();
        assert!(!receipt);
    }
    let links: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM grimoria.creature_concentration_targets
        WHERE concentration_id=$1",
    )
    .bind(Uuid::parse_str(focus["id"].as_str().unwrap()).unwrap())
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(links, 0);
    apply(
        &f,
        &f.dm,
        "endCreatureConcentration",
        json!({
            "participantId":caster,"concentrationId":focus["id"]
        }),
    )
    .await;
    apply(
        &f,
        &f.dm,
        "startCreatureConcentration",
        declaration(caster, Value::Null, SPELL_A),
    )
    .await;
    let ready = snapshot(&f, &f.dm).await;
    apply(&f,&f.dm,"applyCreatureConcentration",json!({
        "participantId":caster,"concentrationId":participant(&ready,"Custode")["concentration"]["id"],
        "targetParticipantIds":[sheet,creature]
    })).await;
    assert_eq!(
        participant(&snapshot(&f, &f.dm).await, "Bersaglio")["armorClass"],
        12
    );
    assert_eq!(stored_sheet().await.0, prior_sheet.0 + 1);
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

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn creature_grapple_results_require_the_same_holder_and_end_only_the_held_focus(db: PgPool) {
    let f = Fixture::new(&db).await;
    let release = installed(&db, f.campaign).await;
    let dice = |count, sides, bonus| {
        json!({"dice":{"count":count,"sides":sides,"bonus":bonus},
        "type":{"target":"damage-type.phb-2014.damagetype-psychic"}})
    };
    let block = json!({"hitPoints":120,"armorClass":10,"abilities":{"con":14},"size":"huge",
        "actions":[{"name":"Tentacolo","damage":[dice(1,8,8)]}],
        "legendaryActions":[{"name":"Tentacolo"},{"name":"Spezzare concentrazione","damage":[dice(3,12,0)]}],
        "actionEconomy":{"version":1,"grapple":{"actionIndex":0,"modifier":15,"escapeDc":18,
            "rangeFeet":15,"maximumTargets":4,"maximumSize":"huge"},
            "legendary":{"maximum":3,"actions":[
                {"id":"tentacle","index":0,"cost":1,"physicalAttack":{"actionIndex":0,"modifier":15,"mode":"melee","source":"meleeWeapon"}},
                {"id":"shatter","index":1,"cost":2,"disruptGrappledConcentration":true}]}}});
    sqlx::query(
        "UPDATE grimoria.catalog_entries SET entry=jsonb_set(entry,'{data,statBlock}',$3)
        WHERE release_id=$1 AND entry_id=$2",
    )
    .bind(release)
    .bind(CREATURE)
    .bind(block)
    .execute(&db)
    .await
    .unwrap();
    let open = call(
        &f.app,
        &f.dm,
        Method::POST,
        &format!("{}/sessions", f.base),
        Some(json!({})),
    )
    .await;
    assert_eq!(open.status(), StatusCode::OK);
    for player in &f.players[..2] {
        sqlx::query("INSERT INTO grimoria.character_sheets(character_id,campaign_id,account_id,mode,revision,build,state,evaluation)
            VALUES($1,$2,$3,'transcription',1,'{}',$4,'{}')")
            .bind(player.character).bind(f.campaign).bind(player.id)
            .bind(json!({"effects":[],"hitPoints":{"current":80,"maximum":80,"temporary":0}}))
            .execute(&db).await.unwrap();
    }
    let pinned = |name| {
        json!({"name":name,"kind":"ally","group":"Draghi","quantity":1,
        "reference":{"releaseId":release,"entryId":CREATURE,"revision":1}})
    };
    let ad_hoc = |name| json!({"name":name,"kind":"ally","group":"Creature","quantity":1,"maxHp":60,"armorClass":12});
    apply(&f,&f.dm,"startEncounter", json!({"title":"Incontro sintetico", "mode":"hidden",
        "characters":[f.players[0].character,f.players[1].character],
        "creatures":[pinned("Drago A"),pinned("Drago B"),pinned("Drago C"),ad_hoc("Bersaglio 1"),ad_hoc("Bersaglio 2"),ad_hoc("Bersaglio 3"),ad_hoc("Bersaglio 4")]})).await;
    let initial = snapshot(&f, &f.dm).await;
    for (name, total) in [
        ("Drago A", 20),
        ("Viandante 0", 15),
        ("Viandante 1", 12),
        ("Bersaglio 1", 10),
    ] {
        apply(
            &f,
            &f.dm,
            "initiative",
            json!({"rowId":participant(&initial,name)["rowId"],"total":total}),
        )
        .await;
    }
    for name in ["Viandante 0", "Viandante 1"] {
        let owner = usize::from(name == "Viandante 1");
        sqlx::query(
            "INSERT INTO grimoria.character_concentrations
            (campaign_id,character_id,id,release_id,entry_id,source_revision,edition)
            VALUES($1,$2,$3,$4,$5,1,'2014')",
        )
        .bind(f.campaign)
        .bind(f.players[owner].character)
        .bind(Uuid::new_v4())
        .bind(release)
        .bind(SPELL_A)
        .execute(&db)
        .await
        .unwrap();
    }
    apply(&f, &f.dm, "startTurns", json!({})).await;
    let ready = snapshot(&f, &f.dm).await;
    let dragon = participant(&ready, "Drago A")["id"].clone();
    let other = participant(&ready, "Drago B")["id"].clone();
    let victim = participant(&ready, "Viandante 0")["id"].clone();
    let strike = |state: &Value, target: &Value, distance: u32| {
        json!({"operation":"useGrappleAttack",
        "participantId":dragon,"visit":participant(state,"Drago A")["creatureActions"]["visit"],
        "physicalAttack":{"targetParticipantId":target,"natural":12,"hit":true,"damage":[12]},
        "grapplePlacement":{"distanceFeet":distance,"targetSize":"medium"}})
    };
    let out_of_reach = command(&ready, "creatureAction", strike(&ready, &victim, 16));
    assert_eq!(
        send(&f, &f.dm, &out_of_reach).await.status(),
        StatusCode::CONFLICT
    );
    assert_eq!(snapshot(&f, &f.dm).await, ready);
    let attack = command(&ready, "creatureAction", strike(&ready, &victim, 15));
    let response = send(&f, &f.dm, &attack).await;
    assert_eq!(
        response.status(),
        StatusCode::OK,
        "{}",
        body(response).await
    );
    let after_attack = snapshot(&f, &f.dm).await;
    let grapple = &participant(&after_attack, "Viandante 0")["grapples"][0];
    assert_eq!(grapple["holderId"], dragon);
    assert_eq!(grapple["escapeDc"], 18);
    assert!(
        !snapshot(&f, &f.players[1])
            .await
            .to_string()
            .contains(grapple["id"].as_str().unwrap())
    );
    let player = snapshot(&f, &f.players[0]).await;
    let illicit = player_command(
        &player,
        "Viandante 0",
        "escapeCreatureGrapple",
        json!({"participantId":victim,
        "effectId":grapple["id"],"check":"athletics","total":18}),
    );
    assert_eq!(
        send(&f, &f.players[0], &illicit).await.status(),
        StatusCode::FORBIDDEN
    );

    apply(
        &f,
        &f.dm,
        "openLegendaryWindow",
        json!({"participantId":participant(&ready,"Drago C")["id"]}),
    )
    .await;
    let window = snapshot(&f, &f.dm).await;
    let shatter = |holder: &Value, damage| {
        command(
            &window,
            "creatureAction",
            json!({"operation":"useLegendary",
        "participantId":holder,"actionId":"shatter","windowId":window["active"]["legendaryWindow"]["id"],
        "concentrationDisruption":{"targetParticipantId":victim,"damage":[damage]}}),
        )
    };
    for (holder, amount, code) in [
        (&other, 19, StatusCode::CONFLICT),
        (&dragon, 37, StatusCode::BAD_REQUEST),
    ] {
        let rejected = send(&f, &f.dm, &shatter(holder, amount)).await;
        assert_eq!(rejected.status(), code, "{}", body(rejected).await);
        assert_eq!(snapshot(&f, &f.dm).await, window);
    }
    let exact = shatter(&dragon, 19);
    let result = send(&f, &f.dm, &exact).await;
    assert_eq!(result.status(), StatusCode::OK, "{}", body(result).await);
    let receipt = body(result).await;
    let retry = send(&f, &f.dm, &exact).await;
    assert_eq!(retry.status(), StatusCode::OK);
    assert_eq!(body(retry).await, receipt);
    let current = snapshot(&f, &f.dm).await;
    let damage = current["active"]["creatureActionDamage"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["actionId"] == "shatter")
        .unwrap();
    assert_eq!(damage["attackSource"], "notAttack");
    assert_eq!(damage["damage"], json!([{"type":"psychic","amount":19}]));
    assert_eq!(damage["targetId"], victim);
    async fn successful(response: Response) -> Value {
        let status = response.status();
        let result = body(response).await;
        assert_eq!(status, StatusCode::OK, "{result}");
        result
    }
    let hp = format!(
        "{}/characters/{}/hp",
        f.base,
        f.players[0].character.unwrap()
    );
    let before_damage = successful(call(&f.app, &f.dm, Method::GET, &hp, None).await).await;
    let apply_damage = json!({"protocolVersion":1,"commandId":Uuid::new_v4(),
        "expectedRevision":before_damage["revision"],"expectedSessionId":before_damage["sessionId"],
        "expectedMembershipEpoch":before_damage["membershipEpoch"],"creatureActionResultId":damage["id"],
        "operation":{"kind":"damage","basis":"original","parts":[{"type":"psychic","amount":19}]}});
    let applied =
        successful(call(&f.app, &f.dm, Method::POST, &hp, Some(apply_damage.clone())).await).await;
    assert_eq!(applied["resolution"]["after"]["current"], 61);
    let repeated =
        successful(call(&f.app, &f.dm, Method::POST, &hp, Some(apply_damage)).await).await;
    assert_eq!(repeated, applied);
    let active: Vec<Uuid> = sqlx::query_scalar(
        "SELECT character_id FROM grimoria.character_concentrations
        WHERE campaign_id=$1 AND ended_at IS NULL",
    )
    .bind(f.campaign)
    .fetch_all(&db)
    .await
    .unwrap();
    assert_eq!(active, vec![f.players[1].character.unwrap()]);
    assert_eq!(
        participant(&current, "Viandante 0")["grapples"][0]["id"],
        grapple["id"]
    );

    apply(
        &f,
        &f.dm,
        "closeLegendaryWindow",
        json!({"windowId":window["active"]["legendaryWindow"]["id"]}),
    )
    .await;
    apply(&f, &f.dm, "nextTurn", json!({})).await;
    let before_escape = snapshot(&f, &f.dm).await;
    let escape = command(
        &before_escape,
        "escapeCreatureGrapple",
        json!({"participantId":victim,"effectId":grapple["id"],
        "check":"acrobatics","total":17}),
    );
    let attempts = send(&f, &f.dm, &escape).await;
    assert_eq!(
        attempts.status(),
        StatusCode::OK,
        "{}",
        body(attempts).await
    );
    let missed = snapshot(&f, &f.dm).await;
    assert_eq!(
        participant(&missed, "Viandante 0")["grapples"][0]["id"],
        grapple["id"]
    );
    assert!(
        !participant(&missed, "Viandante 0")["economy"]["pools"]
            .as_array()
            .unwrap()
            .iter()
            .find(|pool| pool["id"] == "action")
            .unwrap()["available"]
            .as_bool()
            .unwrap()
    );

    for _ in 0..4 {
        apply(&f, &f.dm, "nextTurn", json!({})).await;
    }
    let before_escape = snapshot(&f, &f.dm).await;
    let escape = command(
        &before_escape,
        "escapeCreatureGrapple",
        json!({"participantId":victim,"effectId":grapple["id"],
        "check":"athletics","total":18}),
    );
    let response = send(&f, &f.dm, &escape).await;
    assert_eq!(
        response.status(),
        StatusCode::OK,
        "{}",
        body(response).await
    );
    assert!(
        participant(&snapshot(&f, &f.dm).await, "Viandante 0")
            .get("grapples")
            .is_none()
    );

    let dragon_row = participant(&ready, "Drago A")["rowId"].clone();
    for (name, remains_held) in [
        ("Bersaglio 1", true),
        ("Bersaglio 2", true),
        ("Bersaglio 3", true),
        ("Bersaglio 4", true),
        ("Viandante 0", false),
    ] {
        let mut now = snapshot(&f, &f.dm).await;
        for _ in 0..4 {
            if now["active"]["currentRow"] == dragon_row {
                break;
            }
            apply(&f, &f.dm, "nextTurn", json!({})).await;
            now = snapshot(&f, &f.dm).await;
        }
        assert_eq!(now["active"]["currentRow"], dragon_row);
        let target = &participant(&now, name)["id"];
        let hit = strike(&now, target, 12);
        apply(&f, &f.dm, "creatureAction", hit).await;
        let after = snapshot(&f, &f.dm).await;
        assert_eq!(
            participant(&after, name)["grapples"][0]["holderId"] == dragon,
            remains_held
        );
        apply(&f, &f.dm, "nextTurn", json!({})).await;
    }
    let current = snapshot(&f, &f.dm).await;
    apply(
        &f,
        &f.dm,
        "creatureHp",
        json!({"participantId":dragon,
        "operation":{"kind":"damage","basis":"final","parts":[{"type":"force","amount":120}]}}),
    )
    .await;
    let after_loss = snapshot(&f, &f.dm).await;
    assert!(
        participant(&current, "Bersaglio 1")
            .get("grapples")
            .is_some()
    );
    assert!(
        ["Bersaglio 1", "Bersaglio 2", "Bersaglio 3", "Bersaglio 4"]
            .into_iter()
            .all(|name| participant(&after_loss, name).get("grapples").is_none())
    );
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn creature_lair_clairvoyance_needs_exact_selected_sources_and_maintains_its_own_sensor(
    db: PgPool,
) {
    const PROVIDER: &str = "creature.test-witness.sand-oracle";
    const LAIR: &str = "rule.test-witness.saffron-hall";
    const SENSOR: &str = "spell.test-witness.listen-to-stone";
    const DISTRACTION: &str = "spell.test-witness.follow-the-wind";
    let spell = json!({"level":3,"school":"divination","concentration":true,
        "castingTime":{"amount":10,"unit":"minute"},"range":{"kind":"distance","feet":5280},
        "duration":{"kind":"timed","amount":10,"unit":"minute"}});
    let f = Fixture::new(&db).await;
    let release = installed(&db, f.campaign).await;
    for (id, kind, visibility, data) in [
        (PROVIDER, "creature", "public", json!({"statBlock":{}})),
        (LAIR, "rule", "dm", json!({"tags":["lair"]})),
        (SENSOR, "spell", "dm", spell.clone()),
        (DISTRACTION, "spell", "dm", spell),
    ] {
        sqlx::query(
            "INSERT INTO grimoria.catalog_revisions(pack_key,entry_id,revision,fingerprint)
            SELECT pack_key,$2,1,'synthetic' FROM grimoria.catalog_releases WHERE id=$1",
        )
        .bind(release)
        .bind(id)
        .execute(&db)
        .await
        .unwrap();
        sqlx::query("INSERT INTO grimoria.catalog_entries(release_id,pack_key,entry_id,source_id,kind,revision,fingerprint,visibility,entry)
            SELECT id,pack_key,$2,'codex',$3,1,'synthetic',$4,$5 FROM grimoria.catalog_releases WHERE id=$1")
            .bind(release).bind(id).bind(kind).bind(visibility).bind(json!({"data":data})).execute(&db).await.unwrap();
        sqlx::query("INSERT INTO grimoria.catalog_translations(release_id,entry_id,language,name,description,aliases)
            VALUES($1,$2,'it',$2,'Prova sintetica','{}')")
            .bind(release).bind(id).execute(&db).await.unwrap();
    }
    let block = json!({"hitPoints":120,"armorClass":10,"abilities":{"con":14,"int":21},
        "legendaryActions":[{"name":"Eco","description":"Capacità della creatura."}],
        "actionEconomy":{"version":1,"legendary":{"maximum":3,"lairMaximum":4,"actions":[{"id":"echo","index":0,"cost":1}]},
        "lairClairvoyance":{"rule":{"target":LAIR},"spell":{"target":SENSOR},"ability":"int"}}});
    let data = json!({"statBlock":block});
    sqlx::query(
        "UPDATE grimoria.catalog_entries SET entry=jsonb_set(entry,'{data}',$3)
        WHERE release_id=$1 AND entry_id=$2",
    )
    .bind(release)
    .bind(PROVIDER)
    .bind(&data)
    .execute(&db)
    .await
    .unwrap();
    let add_relation = |from: &str, kind: &str, to: &str| {
        sqlx::query("INSERT INTO grimoria.catalog_relations(release_id,entry_id,kind,target_release_id,target_entry_id)
            VALUES ($1,$2,$3,$1,$4)")
            .bind(release).bind(from.to_owned()).bind(kind.to_owned()).bind(to.to_owned())
    };
    add_relation(PROVIDER, "references", LAIR)
        .execute(&db)
        .await
        .unwrap();
    add_relation(PROVIDER, "references", SENSOR)
        .execute(&db)
        .await
        .unwrap();
    add_relation(LAIR, "references", DISTRACTION)
        .execute(&db)
        .await
        .unwrap();
    let opened = call(
        &f.app,
        &f.dm,
        Method::POST,
        &format!("{}/sessions", f.base),
        Some(json!({})),
    )
    .await;
    assert_eq!(opened.status(), StatusCode::OK);
    let seed = |name| {
        json!({"name":name,"kind":"ally","group":"Echi","quantity":1,
        "controller":f.players[0].character,"reference":{"releaseId":release,"entryId":PROVIDER,"revision":1}})
    };
    apply(&f,&f.dm,"startEncounter",json!({"title":"Colloquio nella tana","mode":"hidden",
        "characters":[f.players[0].character,f.players[1].character],"creatures":[seed("Primo mago"),seed("Secondo mago")]})).await;
    let prep = snapshot(&f, &f.dm).await;
    for (name, total) in [("Primo mago", 20), ("Viandante 0", 14), ("Viandante 1", 12)] {
        apply(
            &f,
            &f.dm,
            "initiative",
            json!({"rowId":participant(&prep,name)["rowId"],"total":total}),
        )
        .await;
    }
    apply(&f, &f.dm, "startTurns", json!({})).await;
    let current = snapshot(&f, &f.dm).await;
    let first = &participant(&current, "Primo mago")["id"];
    let second = &participant(&current, "Secondo mago")["id"];
    let payload = |id: &Value, cast_minutes: u32, distance: u32, uninterrupted: bool| {
        json!({"operation":"attestLairConcentration","participantId":id,"attestation":{
            "expectedConcentrationId":null,"castingMinutes":cast_minutes,"uninterrupted":uninterrupted,
            "sensor":{"location":"Dietro la porta","distanceFeet":distance,"familiarity":"obvious","sense":"hearing"}}})
    };
    assert_eq!(
        participant(&current, "Primo mago")["creatureActions"]["lairClairvoyance"],
        false
    );
    let outside = command(&current, "creatureAction", payload(first, 10, 5280, true));
    assert_eq!(
        send(&f, &f.dm, &outside).await.status(),
        StatusCode::CONFLICT
    );
    apply(&f,&f.dm,"creatureAction",json!({"operation":"setLair","participantId":first,"inLair":true,"reason":"Tana attestata"})).await;
    let ready = snapshot(&f, &f.dm).await;
    assert_eq!(
        participant(&ready, "Primo mago")["creatureActions"]["lairClairvoyance"],
        true
    );
    assert_eq!(
        participant(&ready, "Secondo mago")["creatureActions"]["lairClairvoyance"],
        false
    );
    let missing_declaration_edges =
        command(&ready, "creatureAction", payload(first, 10, 5280, true));
    assert_eq!(
        send(&f, &f.dm, &missing_declaration_edges).await.status(),
        StatusCode::NOT_FOUND
    );
    for (kind, target) in grimoria_compendium::domain_schema::references(&data) {
        add_relation(PROVIDER, &kind, &target)
            .execute(&db)
            .await
            .unwrap();
    }
    let missing_lair_edge = command(&ready, "creatureAction", payload(first, 10, 5280, true));
    assert_eq!(
        send(&f, &f.dm, &missing_lair_edge).await.status(),
        StatusCode::NOT_FOUND
    );
    add_relation(LAIR, "references", SENSOR)
        .execute(&db)
        .await
        .unwrap();
    for (minutes, distance, uninterrupted) in [(9, 5280, true), (10, 5281, true), (10, 5280, false)]
    {
        let rejected = command(
            &ready,
            "creatureAction",
            payload(first, minutes, distance, uninterrupted),
        );
        assert_eq!(
            send(&f, &f.dm, &rejected).await.status(),
            StatusCode::BAD_REQUEST
        );
        assert_eq!(snapshot(&f, &f.dm).await, ready);
    }
    let out = command(&ready, "creatureAction", payload(second, 10, 5280, true));
    assert_eq!(send(&f, &f.dm, &out).await.status(), StatusCode::CONFLICT);
    let player = snapshot(&f, &f.players[0]).await;
    let ordinary_cast = player_command(
        &player,
        "Primo mago",
        "startCreatureConcentration",
        declaration(first, Value::Null, SENSOR),
    );
    assert_eq!(
        send(&f, &f.players[0], &ordinary_cast).await.status(),
        StatusCode::NOT_FOUND
    );
    let unauthorized = player_command(
        &player,
        "Primo mago",
        "creatureAction",
        payload(first, 10, 5280, true),
    );
    assert_eq!(
        send(&f, &f.players[0], &unauthorized).await.status(),
        StatusCode::FORBIDDEN
    );
    let completed = command(&ready, "creatureAction", payload(first, 10, 5280, true));
    let response = send(&f, &f.dm, &completed).await;
    assert_eq!(
        response.status(),
        StatusCode::OK,
        "{}",
        body(response).await
    );
    let result = body(response).await;
    let retry = send(&f, &f.dm, &completed).await;
    assert_eq!(retry.status(), StatusCode::OK);
    assert_eq!(body(retry).await, result);
    let after_cast = snapshot(&f, &f.dm).await;
    let focus = &participant(&after_cast, "Primo mago")["concentration"];
    let origin: Value = sqlx::query_scalar(
        "SELECT member->'creatureConcentration' FROM grimoria.combat_encounters c
        CROSS JOIN LATERAL jsonb_array_elements(c.state->'participants') AS p(member)
        WHERE c.campaign_id=$1 AND member->>'id'=$2",
    )
    .bind(f.campaign)
    .bind(first.as_str().unwrap())
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(origin["spell"]["entryId"], SENSOR);
    assert_eq!(origin["release"], json!(release));
    assert_eq!(origin["edition"], "2024");
    assert_eq!(focus["roundsRemaining"], 100);
    assert_eq!(
        focus["lair"],
        json!({"ability":"int","sensor":{"location":"Dietro la porta","distanceFeet":5280,"familiarity":"obvious","sense":"hearing"}})
    );
    assert_eq!(focus["canApplyEffects"], false);
    assert!(participant(&after_cast, "Secondo mago")["concentration"].is_null());
    assert!(
        !snapshot(&f, &f.players[1])
            .await
            .to_string()
            .contains("Dietro la porta")
    );
    let controller = snapshot(&f, &f.players[0]).await;
    let private_focus = &participant(&controller, "Primo mago")["concentration"];
    assert_eq!(private_focus["id"], focus["id"]);
    assert_eq!(private_focus["name"], "Concentrazione");
    assert!(private_focus.get("lair").is_none());
    assert!(!controller.to_string().contains(SENSOR));
    assert!(!controller.to_string().contains(LAIR));
    let forbidden_effect = command(
        &after_cast,
        "applyCreatureConcentration",
        json!({
            "participantId":first,"concentrationId":focus["id"],"targetParticipantIds":[second]
        }),
    );
    assert_eq!(
        send(&f, &f.dm, &forbidden_effect).await.status(),
        StatusCode::CONFLICT
    );
    let switch = |view: &Value, sense| {
        command(
            view,
            "creatureAction",
            json!({"operation":"setLairConcentrationSense",
        "participantId":first,"concentrationId":focus["id"],"sense":sense}),
        )
    };
    let changed = send(&f, &f.dm, &switch(&after_cast, "seeing")).await;
    assert_eq!(changed.status(), StatusCode::OK, "{}", body(changed).await);
    let active = snapshot(&f, &f.dm).await;
    assert_eq!(
        participant(&active, "Primo mago")["concentration"]["lair"]["sensor"]["sense"],
        "seeing"
    );
    let duplicate_bonus = send(&f, &f.dm, &switch(&active, "hearing")).await;
    assert_eq!(duplicate_bonus.status(), StatusCode::CONFLICT);
    let hit = damage(&f, first, 68).await;
    let result = send(&f, &f.dm, &hit).await;
    assert_eq!(result.status(), StatusCode::OK, "{}", body(result).await);
    let checks = rolls(&f, &f.dm).await;
    assert_eq!(checks.len(), 1);
    assert_eq!(checks[0]["dc"], 30);
    assert_eq!(checks[0]["recipients"][0]["participantId"], *first);
    apply(
        &f,
        &f.dm,
        "endCreatureConcentration",
        json!({"participantId":first,"concentrationId":focus["id"]}),
    )
    .await;
    assert!(participant(&snapshot(&f, &f.dm).await, "Primo mago")["concentration"].is_null());
    assert!(rolls(&f, &f.dm).await.is_empty());
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn creature_flaming_sphere_requires_homebrew_action_and_exact_classic_grant(db: PgPool) {
    const PROVIDER: &str = "creature.test-glass.kiln-tender";
    const SPHERE: &str = "spell.test-glass.roaming-ember";
    const OTHER: &str = "spell.test-glass.rolling-lantern";
    const RECHARGE: &str = "guide-the-ember";
    const GRANT_PATH: &str = "/statBlock/actionEconomy/flamingSphere/spell/target";
    let f = Fixture::new(&db).await;
    let codex = installed(&db, f.campaign).await;
    let character = f.players[0].character.unwrap();
    for player in &f.players[..2] {
        sqlx::query("INSERT INTO grimoria.character_sheets(character_id,campaign_id,account_id,mode,build,state)
            VALUES($1,$2,$3,'transcription','{}','{\"hitPoints\":{\"current\":18,\"maximum\":18}}') ON CONFLICT DO NOTHING")
            .bind(player.character.unwrap()).bind(f.campaign).bind(player.id).execute(&db).await.unwrap();
    }
    sqlx::query("UPDATE grimoria.catalog_entries SET entry=jsonb_set(entry,'{data,effectLifecycle}',$3) WHERE release_id=$1 AND entry_id=$2")
        .bind(codex).bind(SPELL_A).bind(json!({"version":1,"savingThrowAdvantages":["dex"],
            "physicalRollBonus":{"scopes":["save"],"sign":"subtract","count":1,"sides":4,"consume":"nextEligibleRoll"}}))
        .execute(&db).await.unwrap();
    let pack_key = Uuid::new_v4();
    let homebrew = Uuid::new_v4();
    sqlx::query("INSERT INTO grimoria.catalog_packs(id,pack_id,campaign_id) VALUES($1,'homebrew.test-glass',$2)")
        .bind(pack_key).bind(f.campaign).execute(&db).await.unwrap();
    sqlx::query("INSERT INTO grimoria.catalog_releases(id,pack_key,pack_id,version,name,campaign_id,homebrew,manifest,digest)
        VALUES($1,$2,'homebrew.test-glass','1.0.0','Forgia di vetro',$3,true,'{}',repeat('1',64))")
        .bind(homebrew).bind(pack_key).bind(f.campaign).execute(&db).await.unwrap();
    sqlx::query("INSERT INTO grimoria.catalog_dependencies VALUES($1,$2)")
        .bind(homebrew)
        .bind(codex)
        .execute(&db)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO grimoria.campaign_catalog_packs(campaign_id,pack_id,release_id)
        VALUES($1,'homebrew.test-glass',$2)",
    )
    .bind(f.campaign)
    .bind(homebrew)
    .execute(&db)
    .await
    .unwrap();
    sqlx::query("INSERT INTO grimoria.catalog_sources(release_id,source_id,name,edition,family)
        VALUES($1,'glass','Forgia di vetro','2024','homebrew'),($2,'classic','Codice classico','2014','phb')")
        .bind(homebrew).bind(codex).execute(&db).await.unwrap();
    let block = json!({"hitPoints":43,"armorClass":10,"abilities":{"con":14},
    "actions":[{"name":"Brace errante","description":"Capacità della creatura.",
        "damage":[{"type":{"target":"damage-type.test-glass.damagetype-fire"},"dice":{"count":2,"sides":6}}]}],
    "actionEconomy":{"version":1,"flamingSphere":{"spell":{"target":SPHERE}},"recharge":[{
        "id":RECHARGE,"section":"actions","index":0,"attestation":"cast","recovery":"longRest",
        "movingSphere":{"placementRangeFeet":60,"movementFeet":30,"radiusFeet":5,
            "physicalSave":{"ability":"dex","dc":14,"success":"half","canTargetSource":true}}
    }]}});
    let classic = json!({"level":2,"school":"conjuration","concentration":true,
        "castingTime":{"amount":1,"unit":"action"},"range":{"kind":"distance","feet":60},
        "duration":{"kind":"timed","amount":1,"unit":"minute"}});
    for (release, id, kind, source, data) in [
        (
            homebrew,
            PROVIDER,
            "creature",
            "glass",
            json!({"statBlock":block}),
        ),
        (codex, SPHERE, "spell", "classic", classic.clone()),
        (codex, OTHER, "spell", "classic", classic),
    ] {
        sqlx::query(
            "INSERT INTO grimoria.catalog_revisions(pack_key,entry_id,revision,fingerprint)
            SELECT pack_key,$2,1,'synthetic' FROM grimoria.catalog_releases WHERE id=$1",
        )
        .bind(release)
        .bind(id)
        .execute(&db)
        .await
        .unwrap();
        sqlx::query("INSERT INTO grimoria.catalog_entries(release_id,pack_key,entry_id,source_id,kind,revision,fingerprint,visibility,entry)
            SELECT id,pack_key,$2,$3,$4,1,'synthetic','public',$5 FROM grimoria.catalog_releases WHERE id=$1")
            .bind(release).bind(id).bind(source).bind(kind).bind(json!({"data":data})).execute(&db).await.unwrap();
        sqlx::query("INSERT INTO grimoria.catalog_translations(release_id,entry_id,language,name,description,aliases)
            VALUES($1,$2,'it',$2,'Prova sintetica','{}')")
            .bind(release).bind(id).execute(&db).await.unwrap();
    }
    let relation = |kind: &str, target: &str| {
        sqlx::query("INSERT INTO grimoria.catalog_relations(release_id,entry_id,kind,target_release_id,target_entry_id)
            VALUES($1,$2,$3,$4,$5)")
            .bind(homebrew).bind(PROVIDER).bind(kind.to_owned()).bind(codex).bind(target.to_owned())
    };
    relation("references", SPHERE).execute(&db).await.unwrap();
    relation(GRANT_PATH, OTHER).execute(&db).await.unwrap();
    let session = call(
        &f.app,
        &f.dm,
        Method::POST,
        &format!("{}/sessions", f.base),
        Some(json!({})),
    )
    .await;
    assert_eq!(session.status(), StatusCode::OK);
    apply(&f, &f.dm, "startEncounter", json!({"title":"Prova della brace","mode":"hidden",
        "characters":[f.players[0].character,f.players[1].character],"creatures":[{
            "name":"Custode","kind":"ally","group":"Forgia","quantity":1,"controller":f.players[0].character,
            "reference":{"releaseId":homebrew,"entryId":PROVIDER,"revision":1}
        }]})).await;
    let prep = snapshot(&f, &f.dm).await;
    for (name, total) in [("Custode", 20), ("Viandante 0", 14), ("Viandante 1", 12)] {
        apply(
            &f,
            &f.dm,
            "initiative",
            json!({"rowId":participant(&prep,name)["rowId"],"total":total}),
        )
        .await;
    }
    apply(&f, &f.dm, "startTurns", json!({})).await;
    let ready = snapshot(&f, &f.dm).await;
    let caster = participant(&ready, "Custode");
    let source = &caster["id"];
    let visit = &caster["creatureActions"]["visit"];
    let placement = |distance| {
        json!({"operation":"useRecharge","participantId":source,
        "actionId":RECHARGE,"visit":visit,"confirmed":true,"spherePlacement":{
            "position":"Porta blu","distanceFeet":distance,"unoccupied":true,"verbal":true,
            "expectedConcentrationId":null
        }})
    };
    let mut ordinary = declaration(source, Value::Null, SPHERE);
    ordinary["castLevel"] = json!(2);
    let outside_catalog = command(&ready, "startCreatureConcentration", ordinary);
    assert_eq!(
        send(&f, &f.dm, &outside_catalog).await.status(),
        StatusCode::NOT_FOUND
    );
    let player = snapshot(&f, &f.players[0]).await;
    let unauthorized = player_command(&player, "Custode", "creatureAction", placement(30));
    assert_eq!(
        send(&f, &f.players[0], &unauthorized).await.status(),
        StatusCode::FORBIDDEN
    );
    let wrong_relation = command(&ready, "creatureAction", placement(30));
    assert_eq!(
        send(&f, &f.dm, &wrong_relation).await.status(),
        StatusCode::NOT_FOUND
    );
    assert_eq!(snapshot(&f, &f.dm).await, ready);
    relation(GRANT_PATH, SPHERE).execute(&db).await.unwrap();
    let invalid_placement = command(&ready, "creatureAction", placement(61));
    assert_eq!(
        send(&f, &f.dm, &invalid_placement).await.status(),
        StatusCode::BAD_REQUEST
    );
    let mut untrusted_spell = placement(30);
    untrusted_spell["spherePlacement"]["spell"] = json!(OTHER);
    let wrong_spell = command(&ready, "creatureAction", untrusted_spell);
    assert_eq!(
        send(&f, &f.dm, &wrong_spell).await.status(),
        StatusCode::BAD_REQUEST
    );
    let placed = command(&ready, "creatureAction", placement(30));
    let result = send(&f, &f.dm, &placed).await;
    assert_eq!(result.status(), StatusCode::OK, "{}", body(result).await);
    let receipt = body(result).await;
    assert_eq!(body(send(&f, &f.dm, &placed).await).await, receipt);
    let after_cast = snapshot(&f, &f.dm).await;
    let target = &participant(&after_cast, "Viandante 0")["id"];
    let penalize = async |target: &Value| {
        apply(&f, &f.dm, "condition", json!({"participantId":target,"operation":"apply","effect":{
            "name":"","description":"","reference":reference(SPELL_A),"concentration":false,"modifiers":[]
        }})).await;
    };
    penalize(target).await;
    penalize(source).await;
    let after_cast = snapshot(&f, &f.dm).await;
    let caster = participant(&after_cast, "Custode");
    assert_eq!(caster["creatureActions"]["recharge"][0]["remaining"], 0);
    assert_eq!(caster["concentration"]["name"], SPHERE);
    assert_eq!(caster["concentration"]["roundsRemaining"], 10);
    assert_eq!(caster["creatureSphere"]["position"], "Porta blu");
    let concentration_id = &caster["concentration"]["id"];
    let path = format!("{}/combat/saving-throws/preview", f.base);
    let ram_query = |recipient: &Value| {
        json!({"encounterId":after_cast["active"]["id"],
        "expectedRevision":after_cast["active"]["revision"],"participantId":source,
        "sphereConcentrationId":concentration_id,"targetIds":[recipient]})
    };
    let preview = async |query: Value| {
        let response = call(&f.app, &f.dm, Method::POST, &path, Some(query)).await;
        assert_eq!(response.status(), StatusCode::OK);
        body(response).await["targets"][0]["offer"].clone()
    };
    let restricted = call(
        &f.app,
        &f.players[0],
        Method::POST,
        &path,
        Some(ram_query(target)),
    )
    .await;
    assert_eq!(restricted.status(), StatusCode::NOT_FOUND);
    let ram = preview(ram_query(target)).await;
    let source_ram = preview(ram_query(source)).await;
    assert_eq!(ram, preview(ram_query(target)).await);
    assert_eq!(ram["mode"], "advantage");
    let die = json!([{"sign":"subtract","count":1,"sides":4}]);
    assert_eq!(ram["physicalDice"]["dice"], die);
    let ram_token = &ram["physicalDice"]["token"];
    let source_token = &source_ram["physicalDice"]["token"];
    assert!(ram_token.is_string() && source_token.is_string() && ram_token != source_token);
    let move_payload = |feet, token: &Value| {
        json!({"participantId":source,"concentrationId":concentration_id,"visit":visit,
        "position":"Porta verde","distanceFeet":feet,"ram":{"targetId":target,"total":15,"damage":[7],
            "expectedMode":"advantage","expectedPhysicalDice":token}})
    };
    let controller = snapshot(&f, &f.players[0]).await;
    assert!(
        participant(&controller, "Custode")
            .get("creatureSphere")
            .is_none()
    );
    assert!(!controller.to_string().contains(SPHERE));
    let player_move = player_command(
        &controller,
        "Custode",
        "moveCreatureSphere",
        move_payload(5, ram_token),
    );
    assert_eq!(
        send(&f, &f.players[0], &player_move).await.status(),
        StatusCode::FORBIDDEN
    );
    let too_far = command(
        &after_cast,
        "moveCreatureSphere",
        move_payload(31, ram_token),
    );
    assert_eq!(
        send(&f, &f.dm, &too_far).await.status(),
        StatusCode::BAD_REQUEST
    );
    let rejected = command(
        &after_cast,
        "moveCreatureSphere",
        move_payload(5, source_token),
    );
    assert_eq!(
        send(&f, &f.dm, &rejected).await.status(),
        StatusCode::CONFLICT
    );
    assert_eq!(snapshot(&f, &f.dm).await, after_cast);
    assert_eq!(ram, preview(ram_query(target)).await);
    let movement = command(
        &after_cast,
        "moveCreatureSphere",
        move_payload(5, ram_token),
    );
    let moved_result = send(&f, &f.dm, &movement).await;
    assert_eq!(moved_result.status(), StatusCode::OK);
    let moved_result = body(moved_result).await;
    assert_eq!(body(send(&f, &f.dm, &movement).await).await, moved_result);
    let ram_receipt: Value = sqlx::query_scalar(
        "SELECT after_state#>'{ram,results,0,savingThrow}' FROM grimoria.game_events
         WHERE campaign_id=$1 AND command_id=$2::uuid AND after_state ? 'ram'",
    )
    .bind(f.campaign)
    .bind(movement["commandId"].as_str().unwrap())
    .fetch_one(&db)
    .await
    .unwrap();
    assert!(ram_receipt["id"].is_string());
    assert_eq!(ram_receipt["total"], 15);
    assert_eq!(ram_receipt["mode"], "advantage");
    assert_eq!(ram_receipt["bonusDice"], die);
    let moved = snapshot(&f, &f.dm).await;
    let caster = participant(&moved, "Custode");
    assert_eq!(caster["creatureSphere"]["position"], "Porta verde");
    assert_eq!(caster["creatureSphere"]["canMove"], false);
    let damage = moved["active"]["creatureActionDamage"]
        .as_array()
        .unwrap()
        .last()
        .unwrap();
    assert_eq!(damage["attackSource"], "notAttack");
    assert_eq!(damage["damage"], json!([{"type":"fire","amount":3}]));
    assert_eq!(damage["targetId"], *target);
    let twice = command(&moved, "moveCreatureSphere", move_payload(5, ram_token));
    assert_eq!(send(&f, &f.dm, &twice).await.status(), StatusCode::CONFLICT);
    apply(&f, &f.dm, "nextTurn", json!({})).await;
    let ended = snapshot(&f, &f.dm).await;
    let opportunity = &ended["active"]["creatureSphereEnds"][0];
    assert_eq!(opportunity["targetId"], *source);
    let end_query = |view: &Value, id: &Value, target: &Value| {
        json!({
        "encounterId":view["active"]["id"],"expectedRevision":view["active"]["revision"],
        "participantId":target,"sphereOpportunityId":id,"targetIds":[target]})
    };
    let wrong = call(
        &f.app,
        &f.dm,
        Method::POST,
        &path,
        Some(end_query(&ended, &opportunity["id"], target)),
    )
    .await;
    assert_eq!(wrong.status(), StatusCode::NOT_FOUND);
    let end = preview(end_query(&ended, &opportunity["id"], source)).await;
    let end_token = &end["physicalDice"]["token"];
    assert!(end_token.is_string() && end_token != source_token);
    assert_eq!(end["physicalDice"]["dice"], die);
    let in_range = |token: &Value| {
        command(
            &ended,
            "resolveCreatureSphereEnd",
            json!({
                "opportunityId":opportunity["id"],"distanceFeet":5,
                "result":{"total":13,"damage":[9],"expectedMode":"advantage","expectedPhysicalDice":token}
            }),
        )
    };
    assert_eq!(
        send(&f, &f.dm, &in_range(source_token)).await.status(),
        StatusCode::CONFLICT
    );
    assert_eq!(
        end,
        preview(end_query(&ended, &opportunity["id"], source)).await
    );
    let resolution = in_range(end_token);
    let end_result = send(&f, &f.dm, &resolution).await;
    assert_eq!(end_result.status(), StatusCode::OK);
    let end_result = body(end_result).await;
    assert_eq!(body(send(&f, &f.dm, &resolution).await).await, end_result);
    let end_row: Value = sqlx::query_scalar(
        "SELECT after_state#>'{result,results,0}' FROM grimoria.game_events
         WHERE campaign_id=$1 AND command_id=$2::uuid AND after_state ? 'opportunityId'",
    )
    .bind(f.campaign)
    .bind(resolution["commandId"].as_str().unwrap())
    .fetch_one(&db)
    .await
    .unwrap();
    assert!(end_row["savingThrow"]["id"].is_string());
    assert_ne!(ram_receipt["id"], end_row["savingThrow"]["id"]);
    assert_eq!(end_row["savingThrow"]["total"], 13);
    assert_eq!(end_row["savingThrow"]["bonusDice"], die);
    assert_eq!(end_row["success"], false);
    assert_eq!(end_row["damage"], json!([{"type":"fire","amount":9}]));
    apply(&f, &f.dm, "nextTurn", json!({})).await;
    let second = snapshot(&f, &f.dm).await;
    let pc_end = &second["active"]["creatureSphereEnds"][0];
    assert_eq!(pc_end["targetId"], *target);
    assert!(preview(end_query(&second, &pc_end["id"], target)).await["physicalDice"].is_null());
    penalize(target).await;
    let current = snapshot(&f, &f.dm).await;
    assert!(
        preview(end_query(&current, &pc_end["id"], target)).await["physicalDice"]["token"]
            .is_string()
    );
    let outside = json!({"opportunityId":pc_end["id"],"distanceFeet":6});
    apply(&f, &f.dm, "resolveCreatureSphereEnd", outside.clone()).await;
    let consumed = snapshot(&f, &f.dm).await;
    let repeat = command(&consumed, "resolveCreatureSphereEnd", outside);
    assert_eq!(
        send(&f, &f.dm, &repeat).await.status(),
        StatusCode::NOT_FOUND
    );
    let preserved: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT FROM grimoria.character_sheets s
         CROSS JOIN LATERAL jsonb_array_elements(s.state->'effects') effect
         WHERE s.character_id=$1 AND effect ? 'physicalBonusNonce')",
    )
    .bind(character)
    .fetch_one(&db)
    .await
    .unwrap();
    assert!(preserved);
    let automatic_target = &participant(&consumed, "Viandante 1")["id"];
    penalize(automatic_target).await;
    apply(&f, &f.dm, "condition", json!({
        "participantId":automatic_target,"operation":"apply","effect":{
            "name":"","description":"","condition":"paralyzed","concentration":false,"modifiers":[]
        }
    })).await;
    apply(&f, &f.dm, "nextTurn", json!({})).await;
    let final_turn = snapshot(&f, &f.dm).await;
    let auto_opportunity = &final_turn["active"]["creatureSphereEnds"][0];
    assert_eq!(auto_opportunity["targetId"], *automatic_target);
    let automatic = preview(end_query(
        &final_turn,
        &auto_opportunity["id"],
        automatic_target,
    ))
    .await;
    assert_eq!(automatic["automaticFailure"], true);
    assert!(automatic["physicalDice"].is_null());
    let resolved = command(
        &final_turn,
        "resolveCreatureSphereEnd",
        json!({
            "opportunityId":auto_opportunity["id"],"distanceFeet":5,
            "result":{"damage":[7],"expectedMode":automatic["mode"]}
        }),
    );
    assert_eq!(send(&f, &f.dm, &resolved).await.status(), StatusCode::OK);
    let automatic_result: Value = sqlx::query_scalar(
        "SELECT after_state#>'{result,results,0}' FROM grimoria.game_events
         WHERE campaign_id=$1 AND command_id=$2::uuid AND after_state ? 'opportunityId'",
    )
    .bind(f.campaign)
    .bind(resolved["commandId"].as_str().unwrap())
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(automatic_result["automaticFailure"], true);
    assert!(automatic_result["savingThrow"].is_null());
    assert!(automatic_result["total"].is_null());
    assert_eq!(
        automatic_result["damage"],
        json!([{"type":"fire","amount":7}])
    );
    let still_unspent: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT FROM grimoria.character_sheets s
         CROSS JOIN LATERAL jsonb_array_elements(s.state->'effects') effect
         WHERE s.character_id=$1 AND effect ? 'physicalBonusNonce')",
    )
    .bind(f.players[1].character.unwrap())
    .fetch_one(&db)
    .await
    .unwrap();
    assert!(still_unspent);
    apply(
        &f,
        &f.dm,
        "endCreatureConcentration",
        json!({"participantId":source,"concentrationId":concentration_id}),
    )
    .await;
    let ended = snapshot(&f, &f.dm).await;
    assert!(
        participant(&ended, "Custode")
            .get("creatureSphere")
            .is_none()
    );
    let early = command(
        &ended,
        "creatureAction",
        json!({"operation":"recover","participantId":source,"rest":"short"}),
    );
    assert_eq!(send(&f, &f.dm, &early).await.status(), StatusCode::CONFLICT);
    apply(
        &f,
        &f.dm,
        "creatureAction",
        json!({"operation":"recover","participantId":source,"rest":"long"}),
    )
    .await;
    let recovered = snapshot(&f, &f.dm).await;
    assert_eq!(
        participant(&recovered, "Custode")["creatureActions"]["recharge"][0]["remaining"],
        1
    );
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn creature_concentration_spends_physical_dice_only_for_the_exact_subject_and_final_damage(
    db: PgPool,
) {
    let f = Fixture::new(&db).await;
    let release = installed(&db, f.campaign).await;
    sqlx::query("UPDATE grimoria.catalog_entries SET entry=jsonb_set(entry,'{data,effectLifecycle}',$3) WHERE release_id=$1 AND entry_id=$2")
        .bind(release).bind(SPELL_A).bind(json!({"version":1,"damageResistances":["psychic"],
            "physicalRollBonus":{"scopes":["concentration"],"sign":"subtract","count":1,"sides":4,
            "consume":"nextEligibleRoll"}}))
        .execute(&db).await.unwrap();
    let opened = call(
        &f.app,
        &f.dm,
        Method::POST,
        &format!("{}/sessions", f.base),
        Some(json!({})),
    )
    .await;
    assert_eq!(opened.status(), StatusCode::OK);
    let creature = |name| {
        json!({"name":name,"kind":"ally","group":"Compagni","quantity":1,
        "maxHp":36,"armorClass":10,"controller":f.players[0].character})
    };
    apply(
        &f,
        &f.dm,
        "startEncounter",
        json!({
            "title":"Tre soggetti sintetici","mode":"hidden",
            "characters":[f.players[0].character,f.players[1].character],
            "creatures":[creature("Fonte"),creature("Primo"),creature("Secondo")]
        }),
    )
    .await;
    let started = snapshot(&f, &f.dm).await;
    for (name, total) in [("Fonte", 20), ("Viandante 0", 11), ("Viandante 1", 10)] {
        apply(
            &f,
            &f.dm,
            "initiative",
            json!({
                "rowId":participant(&started, name)["rowId"],"total":total
            }),
        )
        .await;
    }
    apply(&f, &f.dm, "startTurns", json!({})).await;
    let initial = snapshot(&f, &f.dm).await;
    let caster = &participant(&initial, "Fonte")["id"];
    let first = &participant(&initial, "Primo")["id"];
    let second = &participant(&initial, "Secondo")["id"];
    for (subject, spell) in [(caster, SPELL_A), (first, SPELL_B), (second, SPELL_B)] {
        apply(
            &f,
            &f.dm,
            "startCreatureConcentration",
            declaration(subject, Value::Null, spell),
        )
        .await;
    }
    let before = snapshot(&f, &f.dm).await;
    let caster_focus = &participant(&before, "Fonte")["concentration"]["id"];
    let second_focus = &participant(&before, "Secondo")["concentration"]["id"];
    apply(&f, &f.dm, "applyCreatureConcentration", json!({
        "participantId":caster,"concentrationId":caster_focus,"targetParticipantIds":[first,second]
    })).await;

    apply(&f, &f.dm, "creatureHp", json!({
        "participantId":first,"operation":{"kind":"damage","basis":"original","parts":[{"type":"psychic","amount":48}]}
    })).await;
    let requests = rolls(&f, &f.dm).await;
    assert_eq!(requests.len(), 1);
    let request = &requests[0];
    assert_eq!(request["dc"], 12);
    assert_eq!(request["recipients"][0]["participantId"], *first);
    assert_eq!(
        request["recipients"][0]["physicalDice"]["dice"],
        json!([{"count":1,"sides":4,"sign":"subtract"}])
    );
    let token = &request["recipients"][0]["physicalDice"]["token"];
    assert!(token.is_string());
    let owner = rolls(&f, &f.players[0]).await;
    assert!(owner[0]["dc"].is_null());
    assert_eq!(owner[0]["recipients"][0]["physicalDice"]["token"], *token);
    assert!(rolls(&f, &f.players[1]).await.is_empty());

    let request_path = format!("/rolls/{}", request["id"].as_str().unwrap());
    let subject_path = format!("{request_path}/{}", first.as_str().unwrap());
    let wrong_path = format!("{request_path}/{}", second.as_str().unwrap());
    let player = snapshot(&f, &f.players[0]).await;
    let input = |expected_token: &Value| {
        json!({
            "protocolVersion":1,"commandId":Uuid::new_v4(),"expectedMembershipEpoch":player["membershipEpoch"],
            "expectedRevision":1,"action":"answer","total":11,"expectedPhysicalDice":expected_token
        })
    };
    let missing = f
        .api(&f.players[0], Method::PUT, &wrong_path, Some(input(token)))
        .await;
    assert_eq!(missing.status(), StatusCode::NOT_FOUND);
    let stale = f
        .api(
            &f.players[0],
            Method::PUT,
            &subject_path,
            Some(input(&json!("stale"))),
        )
        .await;
    assert_eq!(stale.status(), StatusCode::CONFLICT);
    assert_eq!(
        rolls(&f, &f.dm).await[0]["recipients"][0]["physicalDice"]["token"],
        *token
    );

    let answered = input(token);
    let response = f
        .api(
            &f.players[0],
            Method::PUT,
            &subject_path,
            Some(answered.clone()),
        )
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    let receipt = body(response).await;
    let retried = f
        .api(&f.players[0], Method::PUT, &subject_path, Some(answered))
        .await;
    assert_eq!(retried.status(), StatusCode::OK);
    assert_eq!(body(retried).await, receipt);
    let answered = f.api(&f.players[0], Method::GET, &request_path, None).await;
    assert_eq!(answered.status(), StatusCode::OK);
    let answered = body(answered).await;
    assert_eq!(answered["recipients"][0]["total"], 11);
    assert_eq!(answered["recipients"][0]["concentrationOutcome"], "lost");
    assert_eq!(
        answered["recipients"][0]["bonusDice"],
        json!([{"count":1,"sides":4,"sign":"subtract"}])
    );
    let after = snapshot(&f, &f.dm).await;
    assert!(participant(&after, "Primo")["concentration"].is_null());
    assert_eq!(
        participant(&after, "Secondo")["concentration"]["id"],
        *second_focus
    );

    apply(&f, &f.dm, "creatureHp", json!({
        "participantId":second,"operation":{"kind":"configureRules","mode":"assisted","defenses":[]}
    })).await;
    apply(
        &f,
        &f.dm,
        "requestCreatureConcentrationCheck",
        json!({
            "participantId":second,"concentrationId":second_focus,"dc":10
        }),
    )
    .await;
    let remaining = rolls(&f, &f.dm).await;
    assert_eq!(remaining.len(), 1);
    assert_eq!(remaining[0]["recipients"][0]["participantId"], *second);
    assert!(remaining[0]["recipients"][0]["physicalDice"]["token"].is_string());
    assert_ne!(
        remaining[0]["recipients"][0]["physicalDice"]["token"],
        *token
    );
    let second_token = &remaining[0]["recipients"][0]["physicalDice"]["token"];
    let second_path = format!(
        "/rolls/{}/{}",
        remaining[0]["id"].as_str().unwrap(),
        second.as_str().unwrap()
    );
    let response = f
        .api(
            &f.players[0],
            Method::PUT,
            &second_path,
            Some(input(second_token)),
        )
        .await;
    assert_eq!(
        response.status(),
        StatusCode::OK,
        "{}",
        body(response).await
    );
    let projected = snapshot(&f, &f.dm).await;
    assert_eq!(
        participant(&projected, "Secondo")["concentration"]["id"],
        *second_focus
    );
    let second_detail = format!("/rolls/{}", remaining[0]["id"].as_str().unwrap());
    let before_decision = f.api(&f.dm, Method::GET, &second_detail, None).await;
    assert_eq!(before_decision.status(), StatusCode::OK);
    assert!(body(before_decision).await["recipients"][0]["concentrationOutcome"].is_null());
    let decision = json!({"protocolVersion":1,"commandId":Uuid::new_v4(),
        "expectedMembershipEpoch":projected["membershipEpoch"],"expectedRevision":2,
        "action":"correct","total":11,"concentrationOutcome":"retained"});
    let recorded = f
        .api(&f.dm, Method::PUT, &second_path, Some(decision.clone()))
        .await;
    assert_eq!(recorded.status(), StatusCode::OK);
    let decision_receipt = body(recorded).await;
    let retry = f
        .api(&f.dm, Method::PUT, &second_path, Some(decision))
        .await;
    assert_eq!(retry.status(), StatusCode::OK);
    assert_eq!(body(retry).await, decision_receipt);
    apply(
        &f,
        &f.dm,
        "requestCreatureConcentrationCheck",
        json!({
            "participantId":second,"concentrationId":second_focus,"dc":10
        }),
    )
    .await;
    assert!(rolls(&f, &f.dm).await[0]["recipients"][0]["physicalDice"].is_null());
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn creature_action_saves_consume_each_subject_once_and_keep_the_attested_totals(db: PgPool) {
    let f = Fixture::new(&db).await;
    let release = installed(&db, f.campaign).await;
    let character = f.players[0].character.unwrap();
    sqlx::query("INSERT INTO grimoria.character_sheets(character_id,campaign_id,account_id,mode,build,state)
        VALUES($1,$2,$3,'transcription','{}','{\"hitPoints\":{\"current\":18,\"maximum\":18}}') ON CONFLICT DO NOTHING")
        .bind(character).bind(f.campaign).bind(f.players[0].id).execute(&db).await.unwrap();
    sqlx::query("UPDATE grimoria.catalog_entries SET entry=jsonb_set(entry,'{data,statBlock}',$3) WHERE release_id=$1 AND entry_id=$2")
        .bind(release).bind(CREATURE).bind(json!({
            "hitPoints":36,"armorClass":10,"actions":[{
                "name":"Onda sintetica","description":"Soffio di prova.",
                "damage":[{"type":{"target":"damage-type.fixture.damagetype-force"},"dice":{"count":2,"sides":6}}]
            }],
            "actionEconomy":{"version":1,"recharge":[{"id":"glass-wave","section":"actions","index":0,"minimum":6,
                "physicalSave":{"ability":"dex","dc":14,"success":"none"}}]}
        })).execute(&db).await.unwrap();
    sqlx::query("UPDATE grimoria.catalog_entries SET entry=jsonb_set(entry,'{data,effectLifecycle}',$3) WHERE release_id=$1 AND entry_id=$2")
        .bind(release).bind(SPELL_A).bind(json!({"version":1,"savingThrowAdvantages":["dex"],
            "physicalRollBonus":{"scopes":["save"],"sign":"subtract","count":1,"sides":4,"consume":"nextEligibleRoll"}}))
        .execute(&db).await.unwrap();
    let opened = call(
        &f.app,
        &f.dm,
        Method::POST,
        &format!("{}/sessions", f.base),
        Some(json!({})),
    )
    .await;
    assert_eq!(opened.status(), StatusCode::OK);
    apply(&f, &f.dm, "startEncounter", json!({
        "title":"Soffio sintetico","mode":"hidden","characters":[character,f.players[1].character],
        "creatures":[
            {"name":"Origine","kind":"enemy","quantity":1,"reference":{"releaseId":release,"entryId":CREATURE,"revision":1}},
            {"name":"Creatura bersaglio","kind":"enemy","quantity":1,"maxHp":24,"armorClass":10},
            {"name":"Creatura automatica","kind":"enemy","quantity":1,"maxHp":24,"armorClass":10}
        ]
    })).await;
    let view = snapshot(&f, &f.dm).await;
    let source = &participant(&view, "Origine")["id"];
    let npc = &participant(&view, "Creatura bersaglio")["id"];
    let pc = &participant(&view, "Viandante 0")["id"];
    let automatic = &participant(&view, "Creatura automatica")["id"];
    for (name, total) in [
        ("Origine", 20),
        ("Viandante 0", 15),
        ("Viandante 1", 10),
        ("Creatura bersaglio", 5),
        ("Creatura automatica", 3),
    ] {
        apply(
            &f,
            &f.dm,
            "initiative",
            json!({
                "rowId":participant(&view, name)["rowId"],"total":total
            }),
        )
        .await;
    }
    apply(&f, &f.dm, "startTurns", json!({})).await;
    for target in [pc, npc, automatic] {
        apply(&f, &f.dm, "condition", json!({"participantId":target,"operation":"apply","effect":{
            "name":"","description":"","reference":reference(SPELL_A),"concentration":false,"modifiers":[]
        }})).await;
    }
    apply(
        &f,
        &f.dm,
        "condition",
        json!({"participantId":npc,"operation":"apply","effect":{
            "name":"","description":"","condition":"restrained","concentration":false,"modifiers":[]
        }}),
    )
    .await;
    apply(
        &f,
        &f.dm,
        "condition",
        json!({"participantId":automatic,"operation":"apply","effect":{
            "name":"","description":"","condition":"paralyzed","concentration":false,"modifiers":[]
        }}),
    )
    .await;
    let current = snapshot(&f, &f.dm).await;
    let preview_path = format!("{}/combat/saving-throws/preview", f.base);
    let query = json!({"encounterId":current["active"]["id"],"expectedRevision":current["active"]["revision"],
        "participantId":source,"actionId":"glass-wave","targetIds":[pc,npc,automatic]});
    let private = call(
        &f.app,
        &f.players[0],
        Method::POST,
        &preview_path,
        Some(query.clone()),
    )
    .await;
    assert_eq!(private.status(), StatusCode::NOT_FOUND);
    let preview = async || {
        let response = call(
            &f.app,
            &f.dm,
            Method::POST,
            &preview_path,
            Some(query.clone()),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        body(response).await
    };
    let offers = preview().await;
    assert_eq!(offers, preview().await);
    let get_offer = |id: &Value| {
        offers["targets"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["participantId"] == *id)
            .unwrap()["offer"]
            .clone()
    };
    let creature = get_offer(npc);
    let person = get_offer(pc);
    assert_eq!(creature["mode"], "normal");
    assert_eq!(person["mode"], "advantage");
    assert_eq!(get_offer(automatic)["automaticFailure"], true);
    assert!(get_offer(automatic)["physicalDice"].is_null());
    assert_eq!(
        creature["physicalDice"]["dice"],
        json!([{"count":1,"sides":4,"sign":"subtract"}])
    );
    let creature_token = &creature["physicalDice"]["token"];
    let person_token = &person["physicalDice"]["token"];
    assert!(
        creature_token.is_string() && person_token.is_string() && creature_token != person_token
    );
    assert!(!offers.to_string().contains(SPELL_A));
    let use_action = |npc_token: &Value, mode: &str| {
        command(
            &current,
            "creatureAction",
            json!({
                "operation":"useRecharge","actionId":"glass-wave","participantId":source,
                "visit":participant(&current,"Origine")["creatureActions"]["visit"],
                "physicalSave":{"targets":[
                    {"targetParticipantId":pc,"total":13,"expectedPhysicalDice":person_token,"expectedMode":"advantage"},
                    {"targetParticipantId":npc,"total":14,"expectedPhysicalDice":npc_token,"expectedMode":mode},
            {"targetParticipantId":automatic,"total":99}
                ],"damage":[7]}
            }),
        )
    };
    for (token, mode) in [(person_token, "normal"), (creature_token, "disadvantage")] {
        assert_eq!(
            send(&f, &f.dm, &use_action(token, mode)).await.status(),
            StatusCode::CONFLICT
        );
        assert_eq!(preview().await, offers);
    }
    let fresh = use_action(creature_token, "normal");
    let recorded = send(&f, &f.dm, &fresh).await;
    assert_eq!(recorded.status(), StatusCode::OK);
    let receipt = body(recorded).await;
    let retry = send(&f, &f.dm, &fresh).await;
    assert_eq!(retry.status(), StatusCode::OK);
    assert_eq!(body(retry).await, receipt);

    let result: Value = sqlx::query_scalar(
        "SELECT after_state#>'{physicalSave,results}' FROM grimoria.game_events
        WHERE campaign_id=$1 AND command_id=$2::uuid AND after_state ? 'physicalSave'",
    )
    .bind(f.campaign)
    .bind(fresh["commandId"].as_str().unwrap())
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(result[0]["savingThrow"]["total"], 13);
    assert_eq!(result[1]["savingThrow"]["total"], 14);
    assert_ne!(
        result[0]["savingThrow"]["id"],
        result[1]["savingThrow"]["id"]
    );
    assert_eq!(result[0]["damage"], json!([{"type":"force","amount":7}]));
    assert_eq!(result[1]["damage"], json!([]));
    assert!(result[1]["resultId"].is_null());
    assert_eq!(result[2]["automaticFailure"], true);
    assert_eq!(result[2]["success"], false);
    assert!(result[2]["total"].is_null());
    assert!(result[2]["savingThrow"].is_null());
    assert_eq!(result[2]["damage"], json!([{"type":"force","amount":7}]));
    let preserved: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT FROM grimoria.combat_encounters e
          CROSS JOIN LATERAL jsonb_array_elements(e.state->'participants') participant
          CROSS JOIN LATERAL jsonb_array_elements(participant->'ruleEffects') effect
          WHERE e.campaign_id=$1 AND participant->>'id'=$2 AND effect ? 'physicalBonusNonce')",
    )
    .bind(f.campaign)
    .bind(automatic.as_str().unwrap())
    .fetch_one(&db)
    .await
    .unwrap();
    assert!(preserved);
    let owner_event: Value = sqlx::query_scalar(
        "SELECT after_state FROM grimoria.game_events
        WHERE character_id=$1 AND command_id=$2::uuid AND kind='character.physical_save_recorded'",
    )
    .bind(character)
    .bind(fresh["commandId"].as_str().unwrap())
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(owner_event["savingThrow"], result[0]["savingThrow"]);
    assert!(owner_event["dc"].is_null());
    let history = format!("{}/history?characterId={character}", f.base);
    for (actor, visible) in [(&f.players[0], true), (&f.players[1], false)] {
        let response = call(&f.app, actor, Method::GET, &history, None).await;
        assert_eq!(response.status(), StatusCode::OK);
        let saved = body(response).await;
        let event = saved["events"]
            .as_array()
            .unwrap()
            .iter()
            .find(|event| event["kind"] == "character.physical_save_recorded");
        assert_eq!(event.is_some(), visible);
        if let Some(event) = event {
            assert_eq!(event["after"]["savingThrow"], owner_event["savingThrow"]);
            assert!(event["after"]["dc"].is_null());
        }
    }
    let after = snapshot(&f, &f.dm).await;
    assert_eq!(
        after["active"]["creatureActionDamage"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn damage_reaction_saves_spend_dice_only_for_the_qualified_observed_opportunity(db: PgPool) {
    let f = Fixture::new(&db).await;
    let release = installed(&db, f.campaign).await;
    sqlx::query("UPDATE grimoria.catalog_entries SET entry=jsonb_set(entry,'{data,statBlock}',$3) WHERE release_id=$1 AND entry_id=$2")
        .bind(release).bind(CREATURE).bind(json!({
            "hitPoints":36,"armorClass":10,"reactions":[{
                "name":"Eco sintetica","description":"Reazione di prova.",
                "damage":[{"type":{"target":"damage-type.fixture.damagetype-force"},"dice":{"count":1,"sides":6}}]
            }],
            "actionEconomy":{"version":1,"damageReaction":{"id":"glass-echo","index":0,"radiusFeet":10,
                "incomingDamageTypes":["fire"],"physicalSave":{"ability":"wis","dc":14,"success":"none"},
                "conditionOnFailure":{"condition":"deafened","rounds":1}}}
        })).execute(&db).await.unwrap();
    sqlx::query("UPDATE grimoria.catalog_entries SET entry=jsonb_set(entry,'{data,effectLifecycle}',$3) WHERE release_id=$1 AND entry_id=$2")
        .bind(release).bind(SPELL_A).bind(json!({"version":1,"savingThrowAdvantages":["wis"],
            "physicalRollBonus":{"scopes":["save"],"sign":"subtract","count":1,"sides":4,"consume":"nextEligibleRoll"}}))
        .execute(&db).await.unwrap();
    let opened = call(
        &f.app,
        &f.dm,
        Method::POST,
        &format!("{}/sessions", f.base),
        Some(json!({})),
    )
    .await;
    assert_eq!(opened.status(), StatusCode::OK);
    apply(&f, &f.dm, "startEncounter", json!({
        "title":"Reazione sintetica","mode":"hidden","characters":[f.players[0].character],
        "creatures":[
            {"name":"Origine","kind":"enemy","quantity":1,"reference":{"releaseId":release,"entryId":CREATURE,"revision":1}},
            {"name":"Bersaglio","kind":"enemy","quantity":1,"maxHp":24,"armorClass":10}
        ]
    })).await;
    let view = snapshot(&f, &f.dm).await;
    let source = &participant(&view, "Origine")["id"];
    let target = &participant(&view, "Bersaglio")["id"];
    for (name, total) in [("Origine", 20), ("Bersaglio", 15), ("Viandante 0", 10)] {
        apply(
            &f,
            &f.dm,
            "initiative",
            json!({"rowId":participant(&view,name)["rowId"],"total":total}),
        )
        .await;
    }
    apply(&f, &f.dm, "startTurns", json!({})).await;
    apply(
        &f,
        &f.dm,
        "condition",
        json!({"participantId":target,"operation":"apply","effect":{
            "reference":reference(SPELL_A)
        }}),
    )
    .await;
    let damage = |damage_type| {
        json!({"participantId":source,"operation":{
            "kind":"damage","basis":"final","parts":[{"type":damage_type,"amount":3}]
        }})
    };
    apply(&f, &f.dm, "creatureHp", damage("cold")).await;
    let before = snapshot(&f, &f.dm).await;
    assert!(
        participant(&before, "Origine")["creatureActions"]["damageReaction"]["opportunity"]
            .is_null()
    );
    apply(&f, &f.dm, "creatureHp", damage("fire")).await;
    let current = snapshot(&f, &f.dm).await;
    let opportunity =
        &participant(&current, "Origine")["creatureActions"]["damageReaction"]["opportunity"];
    assert_eq!(opportunity["canUse"], true);
    let id = &opportunity["id"];
    let preview_path = format!("{}/combat/saving-throws/preview", f.base);
    let preview = |who: &Value| {
        json!({
            "encounterId":current["active"]["id"],"expectedRevision":current["active"]["revision"],
            "participantId":source,"reactionOpportunityId":id,"targetIds":[who]
        })
    };
    let outside = call(
        &f.app,
        &f.dm,
        Method::POST,
        &preview_path,
        Some(preview(source)),
    )
    .await;
    assert_eq!(outside.status(), StatusCode::CONFLICT);
    let offer = call(
        &f.app,
        &f.dm,
        Method::POST,
        &preview_path,
        Some(preview(target)),
    )
    .await;
    assert_eq!(offer.status(), StatusCode::OK);
    let offer = body(offer).await;
    let dice = &offer["targets"][0]["offer"]["physicalDice"];
    let token = &dice["token"];
    assert_eq!(offer["targets"][0]["offer"]["mode"], "advantage");
    assert_eq!(
        dice["dice"],
        json!([{"count":1,"sides":4,"sign":"subtract"}])
    );

    let resolution = |expected: &Value| {
        command(
            &current,
            "resolveDamageReaction",
            json!({
                "participantId":source,"opportunityId":id,"areaConfirmed":true,
                "physicalSave":{"targets":[{"targetParticipantId":target,"total":13,
                    "expectedMode":"advantage","expectedPhysicalDice":expected}],"damage":[3]}
            }),
        )
    };
    assert_eq!(
        send(&f, &f.dm, &resolution(&json!("scaduto")))
            .await
            .status(),
        StatusCode::CONFLICT
    );
    let rolled_back = snapshot(&f, &f.dm).await;
    assert_eq!(
        participant(&rolled_back, "Origine")["creatureActions"]["damageReaction"]["opportunity"],
        *opportunity
    );
    let unchanged = call(
        &f.app,
        &f.dm,
        Method::POST,
        &preview_path,
        Some(preview(target)),
    )
    .await;
    assert_eq!(unchanged.status(), StatusCode::OK);
    assert_eq!(body(unchanged).await, offer);

    let input = resolution(token);
    let recorded = send(&f, &f.dm, &input).await;
    assert_eq!(recorded.status(), StatusCode::OK);
    let outcome = body(recorded).await;
    let retry = send(&f, &f.dm, &input).await;
    assert_eq!(retry.status(), StatusCode::OK);
    assert_eq!(body(retry).await, outcome);
    let after = snapshot(&f, &f.dm).await;
    assert!(
        participant(&after, "Origine")["creatureActions"]["damageReaction"]["opportunity"]
            .is_null()
    );
    let bound: Value = sqlx::query_scalar(
        "SELECT after_state FROM grimoria.game_events
        WHERE campaign_id=$1 AND command_id=$2::uuid AND kind='combat.command'",
    )
    .bind(f.campaign)
    .bind(input["commandId"].as_str().unwrap())
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(bound["opportunityId"], *id);
    let result = &bound["physicalSave"]["results"][0];
    assert_eq!(result["savingThrow"]["total"], 13);
    assert_eq!(result["savingThrow"]["bonusDice"], dice["dice"]);
    assert_eq!(result["success"], false);
    assert_eq!(result["damage"], json!([{"type":"force","amount":3}]));
    assert!(result["conditionEffectId"].is_string());
    let mut again = resolution(token);
    again["expectedRevision"] = after["active"]["revision"].clone();
    assert_eq!(send(&f, &f.dm, &again).await.status(), StatusCode::CONFLICT);
}
