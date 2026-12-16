use super::{lifecycle::enter, *};

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn next_physical_save_dice_are_confirmed_once_across_competing_requests(db: PgPool) {
    let t = Fixture::new(&db, json!({"current":30,"maximum":30})).await;
    let release = effects::seed_effect_sources(&db, &t).await;
    t.post(&t.dm, "/sessions", json!({})).await;
    let effect_path = format!("/characters/{}/effects", t.character);
    let dm = t.get(&t.dm, &effect_path).await;
    let player = t.get(&t.player, &effect_path).await;

    let open = |kind, stat| {
        json!({"kind":kind,"stat":stat,"recipients":[t.character],"label":"Tiro sintetico","mode":"normal",
            "dc":14,"protocolVersion":1,"commandId":Uuid::new_v4(),"expectedMembershipEpoch":dm["membershipEpoch"]})
    };
    let roll_path =
        |receipt: &Value| format!("/narrative/rolls/{}", receipt["id"].as_str().unwrap());
    // An existing request reads the new effect at projection and confirmation time.
    let first = roll_path(&t.post(&t.dm, "/narrative/rolls", open("save", "con")).await);
    assert!(t.get(&t.player, &first).await["recipients"][0]["physicalDice"].is_null());

    let penalty = enter(
        &db,
        release,
        "dado-monouso-riservato",
        json!({"version":1,"physicalRollBonus":{
            "scopes":["save"],"count":1,"sides":4,"sign":"subtract","consume":"nextEligibleRoll"
        }}),
    )
    .await;
    sqlx::query(
        "UPDATE grimoria.catalog_entries SET visibility='dm' WHERE release_id=$1 AND entry_id=$2",
    )
    .bind(release)
    .bind(penalty["entryId"].as_str().unwrap())
    .execute(&db)
    .await
    .unwrap();
    let beneficial = enter(
        &db,
        release,
        "dado-monouso-alleato",
        json!({"version":1,"physicalRollBonus":{
            "scopes":["save"],"count":2,"sides":6,"sign":"add","consume":"nextEligibleRoll"
        }}),
    )
    .await;
    let repeat = enter(
        &db,
        release,
        "dado-ripetibile",
        json!({"version":1,"physicalRollBonus":{"scopes":["save"],"count":1,"sides":8}}),
    )
    .await;
    for source in [&penalty, &penalty, &beneficial, &repeat] {
        let view = t.get(&t.dm, &effect_path).await;
        t.post(&t.dm, &effect_path, command(&view, json!({"kind":"apply","effect":{
            "name":"","description":"","reference":source,"modifiers":[],"concentration":false
        }}))).await;
    }
    let ability = roll_path(
        &t.post(&t.dm, "/narrative/rolls", open("ability", "int"))
            .await,
    );
    assert!(t.get(&t.player, &ability).await["recipients"][0]["physicalDice"].is_null());
    let cancelled = roll_path(&t.post(&t.dm, "/narrative/rolls", open("save", "dex")).await);
    let second = roll_path(&t.post(&t.dm, "/narrative/rolls", open("save", "wis")).await);

    let detail = t.get(&t.player, &first).await;
    let first_token = detail["recipients"][0]["physicalDice"]["token"].clone();
    assert!(first_token.is_string());
    assert!(detail["dc"].is_null());
    assert!(detail["recipients"][0]["bonusDice"].is_null());
    assert!(!detail.to_string().contains("dado-monouso-riservato"));
    let dice = json!([{"count":1,"sides":4,"sign":"subtract"},{"count":2,"sides":6,"sign":"add"}]);
    assert_eq!(detail["recipients"][0]["physicalDice"]["dice"], dice);
    let (status, _) = t.request(&t.other, Method::GET, &first, Value::Null).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    let target = |roll: &str| format!("{roll}/{}", t.character);
    let (status, reply) = t
        .request(
            &t.dm,
            Method::PUT,
            &target(&cancelled),
            json!({
                "protocolVersion":1,"commandId":Uuid::new_v4(),"expectedRevision":1,
                "expectedMembershipEpoch":dm["membershipEpoch"],"action":"cancel"
            }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{reply}");
    assert_eq!(
        t.get(&t.player, &first).await["recipients"][0]["physicalDice"]["token"],
        first_token
    );
    let second_token =
        t.get(&t.player, &second).await["recipients"][0]["physicalDice"]["token"].clone();
    assert!(second_token.is_string());
    assert_ne!(first_token, second_token);
    let answer = |token: Option<&Value>, total| {
        let mut payload = json!({
            "protocolVersion":1,"commandId":Uuid::new_v4(),"expectedRevision":1,
            "expectedMembershipEpoch":player["membershipEpoch"],"action":"answer","total":total
        });
        if let Some(token) = token {
            payload["expectedPhysicalDice"] = token.clone();
        }
        payload
    };
    let first_target = target(&first);
    let second_target = target(&second);
    for wrong in [None, Some(&second_token)] {
        let (status, reply) = t
            .request(&t.player, Method::PUT, &first_target, answer(wrong, 13))
            .await;
        assert_eq!(status, StatusCode::CONFLICT, "{reply}");
    }
    let payloads = [
        answer(Some(&first_token), 13),
        answer(Some(&second_token), 15),
    ];
    let (a, b) = tokio::join!(
        t.request(&t.player, Method::PUT, &first_target, payloads[0].clone()),
        t.request(&t.player, Method::PUT, &second_target, payloads[1].clone()),
    );
    let (winner, loser, receipt) = match (a.0, b.0) {
        (StatusCode::OK, StatusCode::CONFLICT) => (0, 1, a.1),
        (StatusCode::CONFLICT, StatusCode::OK) => (1, 0, b.1),
        statuses => panic!("Risposte concorrenti inattese {statuses:?} {a:?} {b:?}"),
    };
    let details = [&first, &second];
    let targets = [&first_target, &second_target];
    let (status, retried) = t
        .request(
            &t.player,
            Method::PUT,
            targets[winner],
            payloads[winner].clone(),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{retried}");
    assert_eq!(retried, receipt);
    let winner_recipient = &t.get(&t.player, details[winner]).await["recipients"][0];
    assert!(winner_recipient["physicalDice"].is_null());
    let receipt_dice = winner_recipient["bonusDice"].as_array().unwrap();
    assert_eq!(
        receipt_dice[receipt_dice.len() - 2..],
        dice.as_array().unwrap()[..]
    );
    assert_eq!(winner_recipient["total"], payloads[winner]["total"]);

    let after_loss = &t.get(&t.player, details[loser]).await["recipients"][0];
    assert_eq!(after_loss["status"], "pending");
    assert!(after_loss["physicalDice"].is_null());
    let (status, reply) = t
        .request(&t.player, Method::PUT, targets[loser], answer(None, 18))
        .await;
    assert_eq!(status, StatusCode::OK, "{reply}");
    let loser_recipient = &t.get(&t.player, details[loser]).await["recipients"][0];
    assert_eq!(loser_recipient["total"], 18);
    if loser == 0 {
        assert!(loser_recipient["bonusDice"].is_null());
    } else {
        assert_eq!(
            loser_recipient["bonusDice"],
            json!([{"count":1,"sides":8,"sign":"add"}])
        );
    }
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn next_physical_save_dice_follow_concentration_checks_and_the_cast_turn_boundary(
    db: PgPool,
) {
    let t = Fixture::new(&db, json!({"current":30,"maximum":30})).await;
    let release = effects::seed_effect_sources(&db, &t).await;
    reaction::start(&t).await;
    let sheet = format!("/characters/{}/effects", t.character);
    let player = t.get(&t.player, &sheet).await;
    let session: Uuid = serde_json::from_value(player["sessionId"].clone()).unwrap();
    let epoch: Uuid = serde_json::from_value(player["membershipEpoch"].clone()).unwrap();
    let effect = enter(
        &db,
        release,
        "dado-con-scadenza",
        json!({"version":1,"physicalRollBonus":{
            "scopes":["save"],"count":1,"sides":4,"sign":"subtract","consume":"nextEligibleRoll"
        }}),
    )
    .await;
    sqlx::query(
        "UPDATE grimoria.catalog_entries SET entry=jsonb_set(entry,'{data,castEffectWindow}',$3)
        WHERE release_id=$1 AND entry_id=$2",
    )
    .bind(release)
    .bind(effect["entryId"].as_str().unwrap())
    .bind(json!({"version":1,"on":"failedSave","until":"endOfCasterNextTurn"}))
    .execute(&db)
    .await
    .unwrap();
    let dm = t.get(&t.dm, &sheet).await;
    let (status, reply) = t.request(&t.dm, Method::POST, &sheet,
        command(&dm, json!({"kind":"apply","effect":{
            "name":"","description":"","concentration":false,"modifiers":[],"reference":effect
        }}))
    ).await;
    assert_eq!(status, StatusCode::CONFLICT, "{reply}");

    let (encounter, turn): (Uuid, i32) = sqlx::query_as(
        "SELECT id,(state->>'frontier')::integer FROM grimoria.combat_encounters
         WHERE campaign_id=$1 AND ended_at IS NULL",
    )
    .bind(t.campaign)
    .fetch_one(&db)
    .await
    .unwrap();
    let apply = async || {
        let cast = Uuid::new_v4();
        sqlx::query("INSERT INTO grimoria.magic_casts
            (id,campaign_id,character_id,membership_epoch,session_id,status,selection,preview,spell_release_id,encounter_id,turn_number)
            VALUES($1,$2,$3,$4,$5,'confirmed',$6,$7,$8,$9,$10)")
            .bind(cast).bind(t.campaign).bind(t.character).bind(epoch).bind(session)
            .bind(json!({"spell":effect,"source":effect,"mode":"slot","level":1,"targets":[{"kind":"self"}]}))
            .bind(json!({"option":{"appliesEffect":true}})).bind(release).bind(encounter).bind(turn)
            .execute(&db).await.unwrap();
        let path = format!("/magic/{cast}/effects");
        let view = t.get(&t.dm, &path).await;
        t.post(&t.dm, &path, json!({
            "commandId":Uuid::new_v4(),"protocolVersion":1,"expectedSessionId":session,
            "expectedMembershipEpoch":view["membershipEpoch"],"castRevision":view["castRevision"],
            "expectedRevision":view["targets"][0]["revision"],"characterId":t.character,
            "attestedOutcome":"failedSave"
        })).await;
    };
    apply().await;
    let focus = concentration::start(&db, &t, release, "2024").await;
    let dm = t.get(&t.dm, &sheet).await;
    let save = t.post(&t.dm, &sheet, command(&dm, json!({
        "kind":"requestConcentrationCheck","concentrationId":focus,"dc":12,"circumstance":"Ambiente sintetico"
    }))).await;
    let roll = format!("/narrative/rolls/{}", save["rollId"].as_str().unwrap());
    let path = format!("{roll}/{}", t.character);
    let projected = t.get(&t.player, &roll).await;
    assert_eq!(projected["reason"], "concentration");
    let token = &projected["recipients"][0]["physicalDice"]["token"];
    assert!(token.is_string());
    let (status, reply) = t.request(&t.player, Method::PUT, &path, json!({
        "protocolVersion":1,"commandId":Uuid::new_v4(),"expectedRevision":1,
        "expectedMembershipEpoch":epoch,"action":"answer","total":14,"expectedPhysicalDice":token
    })).await;
    assert_eq!(status, StatusCode::OK, "{reply}");
    let answered = t.get(&t.player, &roll).await;
    assert_eq!(
        answered["recipients"][0]["concentrationOutcome"],
        "retained"
    );
    assert_eq!(
        answered["recipients"][0]["bonusDice"],
        json!([{"count":1,"sides":4,"sign":"subtract"}])
    );

    apply().await;
    let pending = t.post(&t.dm, "/narrative/rolls", json!({
        "kind":"save","stat":"wis","recipients":[t.character],"label":"Tiro sintetico","mode":"normal",
        "protocolVersion":1,"commandId":Uuid::new_v4(),"expectedMembershipEpoch":dm["membershipEpoch"]
    })).await;
    let pending_path = format!("/narrative/rolls/{}", pending["id"].as_str().unwrap());
    let saved = t.get(&t.player, &pending_path).await;
    let token = &saved["recipients"][0]["physicalDice"]["token"];
    assert!(token.is_string());

    // The casting turn's end and the other turn preserve the effect.
    for _ in 0..2 {
        reaction::combat(&t, "nextTurn", json!({})).await;
        assert_eq!(
            t.get(&t.player, &pending_path).await["recipients"][0]["physicalDice"]["token"],
            *token
        );
    }
    reaction::combat(&t, "nextTurn", json!({})).await;
    let expired = t.get(&t.player, &pending_path).await;
    assert!(expired["recipients"][0]["physicalDice"].is_null());
    assert_eq!(expired["recipients"][0]["status"], "pending");
    let (status, reply) = t.request(&t.player, Method::PUT, &format!("{pending_path}/{}", t.character), json!({
        "protocolVersion":1,"commandId":Uuid::new_v4(),"expectedRevision":1,
        "expectedMembershipEpoch":epoch,"action":"answer","total":14,"expectedPhysicalDice":token
    })).await;
    assert_eq!(status, StatusCode::CONFLICT, "{reply}");
    assert!(t.get(&t.player, &pending_path).await["recipients"][0]["total"].is_null());
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn next_physical_save_dice_are_spent_only_when_recording_a_death_save(db: PgPool) {
    let t = Fixture::new(&db, json!({"current":0,"maximum":30})).await;
    let release = effects::seed_effect_sources(&db, &t).await;
    t.post(&t.dm, "/sessions", json!({})).await;
    let effects = format!("/characters/{}/effects", t.character);
    for (name, scope) in [
        ("dado-tutti-i-ts", "save"),
        ("dado-sola-concentrazione", "concentration"),
    ] {
        let source = enter(
            &db,
            release,
            name,
            json!({"version":1,"physicalRollBonus":{
                "scopes":[scope],"count":1,"sides":6,"sign":"subtract","consume":"nextEligibleRoll"
            }}),
        )
        .await;
        let gm = t.get(&t.dm, &effects).await;
        t.post(&t.dm, &effects, command(&gm, json!({"kind":"apply","effect":{
            "name":"","description":"","reference":source,"modifiers":[],"concentration":false
        }}))).await;
    }
    let hp = t.hp();
    let player = t.get(&t.player, &hp).await;
    let dice = &player["deathSavePhysicalDice"];
    let token = &dice["token"];
    assert!(token.is_string());
    assert_eq!(
        dice["dice"],
        json!([{"count":1,"sides":6,"sign":"subtract"}])
    );
    let (status, _) = t
        .request(
            &t.player,
            Method::POST,
            &hp,
            command(&player, json!({"kind":"deathSave","natural":1,"total":10})),
        )
        .await;
    assert_eq!(status, StatusCode::CONFLICT);
    let operation = json!({"kind":"deathSave","natural":1,"total":-3,"expectedPhysicalDice":token});
    let preview = json!({"expectedRevision":player["revision"],"expectedSessionId":player["sessionId"],
        "expectedMembershipEpoch":player["membershipEpoch"],"operation":operation});
    for _ in 0..2 {
        let view = t
            .post(&t.player, &format!("{hp}/preview"), preview.clone())
            .await;
        assert_eq!(view["life"]["failures"], 2);
    }
    assert_eq!(t.get(&t.player, &hp).await["deathSavePhysicalDice"], *dice);
    let request = command(&player, operation);
    let receipt = t.post(&t.player, &hp, request.clone()).await;
    assert_eq!(receipt["life"]["failures"], 2);
    assert_eq!(t.post(&t.player, &hp, request).await, receipt);

    let after = t.get(&t.player, &hp).await;
    assert!(after["deathSavePhysicalDice"].is_null());
    let remaining = t.get(&t.dm, &effects).await;
    let active: Vec<_> = remaining["effects"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|row| row.get("physicalRollBonus"))
        .collect();
    assert_eq!(active.len(), 1);
    assert_eq!(active[0]["scopes"], json!(["concentration"]));
    let recovered = t
        .post(
            &t.player,
            &hp,
            command(&after, json!({"kind":"deathSave","natural":20,"total":8})),
        )
        .await;
    assert_eq!(recovered["life"]["state"], "healthy");
    assert_eq!(recovered["resolution"]["after"]["current"], 1);
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn next_physical_save_dice_are_not_spent_again_when_magic_links_a_confirmed_save(db: PgPool) {
    let t = Fixture::new(&db, json!({"current":30,"maximum":30})).await;
    let release = effects::seed_effect_sources(&db, &t).await;
    t.post(&t.dm, "/sessions", json!({})).await;
    let effects = format!("/characters/{}/effects", t.character);
    let hp = t.hp();
    let player = t.get(&t.player, &hp).await;
    let epoch: Uuid = serde_json::from_value(player["membershipEpoch"].clone()).unwrap();
    let session: Uuid = serde_json::from_value(player["sessionId"].clone()).unwrap();
    let penalty = enter(
        &db,
        release,
        "dado-da-rt",
        json!({"version":1,"savingThrowAdvantages":["con"],"physicalRollBonus":{
            "scopes":["save"],"count":1,"sides":4,"sign":"subtract","consume":"nextEligibleRoll"
        }}),
    )
    .await;
    let cast = Uuid::new_v4();
    let another_cast = Uuid::new_v4();
    let concurrent_cast = Uuid::new_v4();
    for (id, name, alteration) in [
        (
            cast,
            "incantesimo-da-verificare",
            json!({"save":"disadvantageFirst","targets":[0]}),
        ),
        (another_cast, "altro-incantesimo", Value::Null),
        (
            concurrent_cast,
            "incantesimo-concorrente",
            json!({"save":"disadvantageFirst","targets":[0]}),
        ),
    ] {
        let source = enter(&db, release, name, Value::Null).await;
        sqlx::query("UPDATE grimoria.catalog_entries SET entry=jsonb_set(entry,'{data,save}',$3) WHERE release_id=$1 AND entry_id=$2")
            .bind(release).bind(source["entryId"].as_str().unwrap()).bind(json!({"ability":"con","success":"negates"}))
            .execute(&db).await.unwrap();
        sqlx::query("INSERT INTO grimoria.magic_casts
            (id,campaign_id,character_id,membership_epoch,session_id,status,selection,preview,spell_release_id)
            VALUES($1,$2,$3,$4,$5,'confirmed',$6,$7,$8)")
            .bind(id).bind(t.campaign).bind(t.character).bind(epoch).bind(session)
            .bind(json!({"spell":source,"source":source,"mode":"slot","level":1,"targets":[{"kind":"self"}]}))
            .bind(json!({"option":{"saveDc":12},"metamagicEffect":alteration})).bind(release).execute(&db).await.unwrap();
    }
    let gm = t.get(&t.dm, &hp).await;
    let cast_save = |id| format!("/magic/{id}/saving-throw-receipts");
    let new_save = || {
        json!({"protocolVersion":1,"commandId":Uuid::new_v4(),"expectedSessionId":session,
        "expectedMembershipEpoch":gm["membershipEpoch"],"castRevision":1,"targetIndex":0})
    };
    let concurrent_path = cast_save(concurrent_cast);
    let picker = format!("{concurrent_path}?targetIndex=0");
    sqlx::query("INSERT INTO grimoria.campaign_modules(campaign_id,module_id,enabled) VALUES($1,'rtdungeon',false)")
        .bind(t.campaign).execute(&db).await.unwrap();
    assert_eq!(t.get(&t.dm, &picker).await["canRequest"], false);
    assert_eq!(
        t.request(&t.dm, Method::POST, &concurrent_path, new_save())
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    sqlx::query(
        "DELETE FROM grimoria.campaign_modules WHERE campaign_id=$1 AND module_id='rtdungeon'",
    )
    .bind(t.campaign)
    .execute(&db)
    .await
    .unwrap();
    assert_eq!(t.get(&t.dm, &picker).await["canRequest"], true);

    let co_dm = t.get(&t.second_dm, &hp).await;
    let magic = format!("/characters/{}/magic/commands", t.character);
    let communication = command(
        &co_dm,
        json!({"kind":"report","intentId":concurrent_cast,
        "intentRevision":1,"resultKind":"saveTotal","targetIndex":0,"total":13,"finalResult":false}),
    );
    let (requested, reported) = tokio::join!(
        t.request(&t.dm, Method::POST, &concurrent_path, new_save()),
        t.request(&t.second_dm, Method::POST, &magic, communication),
    );
    assert_eq!(reported.0, StatusCode::OK, "{}", reported.1);
    assert!(
        matches!(requested.0, StatusCode::OK | StatusCode::CONFLICT),
        "{requested:?}"
    );
    let manual: Value = sqlx::query_scalar("SELECT result FROM grimoria.magic_casts WHERE id=$1")
        .bind(concurrent_cast)
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(manual["entries"][0]["rollMode"], "disadvantage");
    assert!(manual["entries"][0]["linkedPhysicalSave"].is_null());
    let mistaken = t.post(&t.dm, &cast_save(another_cast), new_save()).await["rollId"].clone();
    let mistaken_path = format!(
        "/narrative/rolls/{}/{}",
        mistaken.as_str().unwrap(),
        t.character
    );
    let response = t.request(&t.player, Method::PUT, &mistaken_path, json!({
        "protocolVersion":1,"commandId":Uuid::new_v4(),"expectedMembershipEpoch":epoch,"expectedRevision":1,
        "action":"answer","total":14
    })).await;
    assert_eq!(response.0, StatusCode::OK, "{}", response.1);

    let apply = async || {
        let gm = t.get(&t.dm, &effects).await;
        t.post(&t.dm, &effects, command(&gm, json!({"kind":"apply","effect":{
            "name":"","description":"","reference":penalty,"modifiers":[],"concentration":false
        }}))).await;
    };
    let open = async || {
        let gm = t.get(&t.dm, &effects).await;
        t.post(&t.dm, "/narrative/rolls", json!({
            "kind":"save","stat":"con","recipients":[t.character],"label":"Tiro sintetico","mode":"normal","dc":12,
            "protocolVersion":1,"commandId":Uuid::new_v4(),"expectedMembershipEpoch":gm["membershipEpoch"]
        })).await
    };
    apply().await;
    let request = new_save();
    let roll = t.post(&t.dm, &cast_save(cast), request.clone()).await["rollId"].clone();
    assert_eq!(
        t.post(&t.dm, &cast_save(cast), request).await["rollId"],
        roll
    );
    let detail = format!("/narrative/rolls/{}", roll.as_str().unwrap());
    let projected = t.get(&t.player, &detail).await;
    assert_eq!(projected["mode"], "disadvantage");
    assert_eq!(projected["recipients"][0]["mode"], "normal");
    let token = projected["recipients"][0]["physicalDice"]["token"].clone();
    assert!(token.is_string());
    let (status, reply) = t.request(&t.player, Method::PUT, &format!("{detail}/{}", t.character), json!({
        "protocolVersion":1,"commandId":Uuid::new_v4(),"expectedMembershipEpoch":epoch,"expectedRevision":1,
        "action":"answer","total":14,"expectedPhysicalDice":token
    })).await;
    assert_eq!(status, StatusCode::OK, "{reply}");

    apply().await;
    let pending = open().await;
    let pending_path = format!("/narrative/rolls/{}", pending["id"].as_str().unwrap());
    let available = t.get(&t.player, &pending_path).await["recipients"][0]["physicalDice"].clone();
    assert!(available["token"].is_string());
    let receipts = format!("/magic/{cast}/saving-throw-receipts?targetIndex=0");
    assert_eq!(
        t.request(&t.player, Method::GET, &receipts, Value::Null)
            .await
            .0,
        StatusCode::FORBIDDEN
    );
    let list = t.get(&t.dm, &receipts).await;
    assert_eq!(
        list["choices"],
        json!([{"rollId":roll,"revision":2,"total":14,"label":"Tiro salvezza"}])
    );
    let gm = t.get(&t.dm, &hp).await;
    let base = |id: &Value, total, revision| {
        command(
            &gm,
            json!({
                "kind":"report","intentId":cast,"intentRevision":1,"resultKind":"saveTotal","targetIndex":0,
                "total":total,"finalResult":false,"saveReceipt":{"rollId":id,"revision":revision}
            }),
        )
    };
    let magic = format!("/characters/{}/magic/commands", t.character);
    for (id, total, revision) in [(&roll, 13, 2), (&roll, 14, 1), (&mistaken, 14, 2)] {
        let (status, reply) = t
            .request(&t.dm, Method::POST, &magic, base(id, total, revision))
            .await;
        assert_eq!(status, StatusCode::CONFLICT, "{reply}");
    }
    let co_dm = t.get(&t.second_dm, &hp).await;
    let changed = json!({"protocolVersion":1,"commandId":Uuid::new_v4(),
        "expectedMembershipEpoch":co_dm["membershipEpoch"],"expectedRevision":2,
        "action":"correct","total":15});
    let answer_path = format!("{detail}/{}", t.character);
    let linked = base(&roll, 14, 2);
    let (link, change) = tokio::join!(
        t.request(&t.dm, Method::POST, &magic, linked.clone()),
        t.request(&t.second_dm, Method::PUT, &answer_path, changed),
    );
    let (linked, receipt, total) = match (link.0, change.0) {
        (StatusCode::OK, StatusCode::CONFLICT) => (linked, link.1, 14),
        (StatusCode::CONFLICT, StatusCode::OK) => {
            let linked = base(&roll, 15, 3);
            let receipt = t.post(&t.dm, &magic, linked.clone()).await;
            (linked, receipt, 15)
        }
        pair => panic!("Risposte inattese {pair:?} {link:?} {change:?}"),
    };
    assert_eq!(t.post(&t.dm, &magic, linked).await, receipt);
    assert_eq!(t.get(&t.dm, &receipts).await["choices"], json!([]));
    let cast_report: Value =
        sqlx::query_scalar("SELECT result FROM grimoria.magic_casts WHERE id=$1")
            .bind(cast)
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!(cast_report["entries"][0]["total"], total);
    assert_eq!(cast_report["entries"][0]["rollMode"], "normal");
    assert_eq!(cast_report["entries"][0]["linkedPhysicalSave"], true);
    assert!(!cast_report.to_string().contains(roll.as_str().unwrap()));

    // An ordinary communication remains possible and leaves the next die intact.
    let manual = command(
        &gm,
        json!({"kind":"report","intentId":cast,"intentRevision":2,
        "resultKind":"saveTotal","targetIndex":0,"total":16}),
    );
    t.post(&t.dm, &magic, manual).await;
    assert_eq!(
        t.get(&t.player, &pending_path).await["recipients"][0]["physicalDice"],
        available
    );
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn next_physical_save_dice_do_not_link_a_receipt_from_a_revoked_recipient_enrollment(
    db: PgPool,
) {
    let t = Fixture::new(&db, json!({"current":30,"maximum":30})).await;
    let release = effects::seed_effect_sources(&db, &t).await;
    t.post(&t.dm, "/sessions", json!({})).await;
    let target = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO grimoria.characters(id,campaign_id,account_id,name,status)
        VALUES($1,$2,$3,'Destinatario sintetico','active')",
    )
    .bind(target)
    .bind(t.campaign)
    .bind(t.other.id)
    .execute(&db)
    .await
    .unwrap();
    sqlx::query("INSERT INTO grimoria.character_sheets(character_id,campaign_id,account_id,mode,build,state)
        VALUES($1,$2,$3,'transcription','{}','{\"hitPoints\":{\"current\":18,\"maximum\":18}}')")
        .bind(target).bind(t.campaign).bind(t.other.id).execute(&db).await.unwrap();
    let recipient: Uuid = sqlx::query_scalar(
        "SELECT grimoria.character_reveal_target(c.reveal_target_id,m.joined_at)
         FROM grimoria.characters c JOIN grimoria.memberships m
           ON (m.campaign_id,m.account_id)=(c.campaign_id,c.account_id) WHERE c.id=$1",
    )
    .bind(target)
    .fetch_one(&db)
    .await
    .unwrap();
    let source = enter(&db, release, "salvezza-iscrizione", Value::Null).await;
    sqlx::query("UPDATE grimoria.catalog_entries SET entry=jsonb_set(entry,'{data,save}',$3) WHERE release_id=$1 AND entry_id=$2")
        .bind(release).bind(source["entryId"].as_str().unwrap()).bind(json!({"ability":"con","success":"negates"}))
        .execute(&db).await.unwrap();
    let hp = t.hp();
    let gm = t.get(&t.dm, &hp).await;
    let player = t.get(&t.player, &hp).await;
    let epoch: Uuid = serde_json::from_value(player["membershipEpoch"].clone()).unwrap();
    let session: Uuid = serde_json::from_value(player["sessionId"].clone()).unwrap();
    let cast = Uuid::new_v4();
    sqlx::query("INSERT INTO grimoria.magic_casts
        (id,campaign_id,character_id,membership_epoch,session_id,status,selection,preview,spell_release_id)
        VALUES($1,$2,$3,$4,$5,'confirmed',$6,$7,$8)")
        .bind(cast).bind(t.campaign).bind(t.character).bind(epoch).bind(session)
        .bind(json!({"spell":source,"source":source,"mode":"slot","level":1,"targets":[{"kind":"person","id":recipient}]}))
        .bind(json!({"option":{"saveDc":12}})).bind(release).execute(&db).await.unwrap();
    let requests = format!("/magic/{cast}/saving-throw-receipts");
    let list = format!("{requests}?targetIndex=0");
    let roll = t
        .post(
            &t.dm,
            &requests,
            json!({
                "protocolVersion":1,"commandId":Uuid::new_v4(),"expectedSessionId":session,
                "expectedMembershipEpoch":gm["membershipEpoch"],"castRevision":1,"targetIndex":0
            }),
        )
        .await["rollId"]
        .clone();
    let recipient_hp = format!("/characters/{target}/hp");
    let owner = t.get(&t.other, &recipient_hp).await;
    let answer_path = format!("/narrative/rolls/{}/{target}", roll.as_str().unwrap());
    let result = t.request(&t.other, Method::PUT, &answer_path, json!({
        "protocolVersion":1,"commandId":Uuid::new_v4(),"expectedMembershipEpoch":owner["membershipEpoch"],
        "expectedRevision":1,"action":"answer","total":14
    })).await;
    assert_eq!(result.0, StatusCode::OK, "{}", result.1);
    assert_eq!(t.get(&t.dm, &list).await["choices"][0]["rollId"], roll);

    let (status, reply) = t
        .request(
            &t.dm,
            Method::DELETE,
            &format!("/members/{}", t.other.id),
            Value::Null,
        )
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT, "{reply}");
    assert_eq!(t.get(&t.dm, &list).await["choices"], json!([]));
    sqlx::query(
        "UPDATE grimoria.memberships SET joined_at=clock_timestamp(),revoked_at=NULL
        WHERE (campaign_id,account_id)=($1,$2)",
    )
    .bind(t.campaign)
    .bind(t.other.id)
    .execute(&db)
    .await
    .unwrap();
    let rejoined = t.get(&t.other, &recipient_hp).await;
    assert_eq!(rejoined["sessionId"], session.to_string());
    assert_ne!(rejoined["membershipEpoch"], owner["membershipEpoch"]);
    assert_eq!(t.get(&t.dm, &list).await["choices"], json!([]));
    let magic = format!("/characters/{}/magic/commands", t.character);
    let stale = command(
        &gm,
        json!({
            "kind":"report","intentId":cast,"intentRevision":1,"resultKind":"saveTotal","targetIndex":0,
            "total":14,"saveReceipt":{"rollId":roll,"revision":2}
        }),
    );
    let (status, reply) = t.request(&t.dm, Method::POST, &magic, stale).await;
    assert_eq!(status, StatusCode::CONFLICT, "{reply}");
}
