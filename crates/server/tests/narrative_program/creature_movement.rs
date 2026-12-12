use super::combat::{apply, command, send, snapshot};
use super::*;

const CREATURE: &str = "creature.brasswork.messenger";
const NAME: &str = "Messaggero di latta";
const OVERRIDE_CREATURE: &str = "creature.brasswork.messenger-override";
const OVERRIDE_NAME: &str = "Messaggero da traino";

fn participant(view: &Value) -> &Value {
    view["active"]["participants"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["name"] == NAME)
        .unwrap()
}

fn pool(view: &Value) -> &Value {
    participant(view)["economy"]["pools"]
        .as_array()
        .unwrap()
        .iter()
        .find(|pool| pool["id"] == "movement")
        .unwrap()
}

fn mode<'a>(view: &'a Value, mode: &str) -> &'a Value {
    pool(view)["movementModes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| entry["mode"] == mode)
        .unwrap()
}

async fn setup(db: &PgPool, source_edition: &str) -> Fixture {
    let f = Fixture::new(db).await;
    sqlx::query("UPDATE grimoria.accounts SET role='owner' WHERE id=$1")
        .bind(f.dm.id)
        .execute(db)
        .await
        .unwrap();
    let mut pack: Value = serde_json::from_str(include_str!(
        "../../../../contracts/compendium/domains/summon.fixture.json"
    ))
    .unwrap();
    let block = &mut pack["entries"][0]["data"]["statBlock"];
    block["movement"] = json!([
        {"mode":"walk","feet":30}, {"mode":"fly","feet":60}, {"mode":"hover","equals":"fly"},
        {"mode":"swim","feet":20}, {"mode":"climb","equals":"walk"}
    ]);
    block["notes"] =
        json!([{"name":"Movement","description":"Può scavare soltanto in materiali attestati."}]);
    let mut ambiguous = pack["entries"][0].clone();
    ambiguous["id"] = json!(OVERRIDE_CREATURE);
    ambiguous["data"]["statBlock"]["movement"] = json!([
        {"mode":"walk","feet":40}, {"mode":"walk","feet":20}
    ]);
    pack["entries"].as_array_mut().unwrap().push(ambiguous);
    pack["manifest"]["sources"][0]["edition"] = json!(source_edition);
    let installed = call(
        &f.app,
        &f.dm,
        Method::POST,
        "/api/v1/admin/catalog/install",
        Some(pack),
    )
    .await;
    let status = installed.status();
    let installed = body(installed).await;
    assert_eq!(status, StatusCode::OK, "{installed}");
    let release = &installed["releaseId"];
    let lock = call(
        &f.app,
        &f.dm,
        Method::PUT,
        &format!("{}/catalog/lock", f.base),
        Some(json!({
            "ruleset":"2024","releaseIds":[release],"expectedReleaseIds":[],
        })),
    )
    .await;
    assert_eq!(lock.status(), StatusCode::OK, "{}", body(lock).await);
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
        "title":"Movimento sintetico","mode":"public","characters":[f.players[0].character,f.players[1].character],
        "creatures":[{"name":NAME,"kind":"familiar","quantity":1,"controller":f.players[0].character,
            "visibility":{"identity":true,"initiative":true},
            "reference":{"releaseId":release,"entryId":CREATURE,"revision":1}},
            {"name":OVERRIDE_NAME,"kind":"enemy","quantity":1,"speedFeet":40,
                "reference":{"releaseId":release,"entryId":OVERRIDE_CREATURE,"revision":1}}]
    })).await;
    let initial = snapshot(&f, &f.dm).await;
    let row_id = &participant(&initial)["rowId"];
    for (index, row) in initial["active"]["rows"]
        .as_array()
        .unwrap()
        .iter()
        .enumerate()
    {
        let total = if &row["id"] == row_id { 30 } else { 12 - index };
        apply(
            &f,
            &f.dm,
            "initiative",
            json!({"rowId":row["id"],"total":total}),
        )
        .await;
    }
    apply(&f, &f.dm, "startTurns", json!({})).await;
    f
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn creature_speed_modes_share_the_ledger_and_follow_private_combat_conditions(db: PgPool) {
    let f = setup(&db, "2024").await;
    let dm = &f.dm;
    let controller = &f.players[0];
    let observer = &f.players[1];
    let view = snapshot(&f, dm).await;
    let member = participant(&view);
    let id = &member["id"];
    let explicit = view["active"]["participants"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["name"] == OVERRIDE_NAME)
        .unwrap();
    assert_eq!(explicit["creatureMovement"]["speeds"][0]["baseFeet"], 40.0);
    assert_eq!(explicit["creatureMovement"]["unresolvedModes"], json!([]));
    assert!(explicit.get("movementWalkOverride").is_none());
    assert_eq!(member["creatureMovement"]["hover"], true);
    assert_eq!(
        member["creatureMovement"]["notes"][0],
        "Può scavare soltanto in materiali attestati."
    );
    assert_eq!(mode(&view, "walk")["remaining"], 30);
    assert_eq!(mode(&view, "fly")["remaining"], 60);
    assert_eq!(mode(&view, "climb")["remaining"], 30);
    assert_eq!(mode(&view, "swim")["remaining"], 20);
    assert_eq!(pool(&view)["movementModes"].as_array().unwrap().len(), 4);

    let observer_view = snapshot(&f, observer).await;
    assert!(
        participant(&observer_view)
            .get("creatureMovement")
            .is_none()
    );
    assert!(participant(&observer_view).get("economy").is_none());
    let flight = json!({"participantId":id,"poolId":"movement","operation":"spend","movementMode":"fly","amount":20,"confirm":true});
    let unauthorized = command(&observer_view, "economy", flight.clone());
    assert_eq!(
        send(&f, observer, &unauthorized).await.status(),
        StatusCode::NOT_FOUND
    );

    // Existing clients still spend walking movement when they omit movementMode.
    let without_attestation = command(
        &view,
        "economy",
        json!({"participantId":id,"poolId":"movement",
        "operation":"spend","amount":5}),
    );
    assert_eq!(
        send(&f, dm, &without_attestation).await.status(),
        StatusCode::CONFLICT
    );
    apply(
        &f,
        dm,
        "economy",
        json!({"participantId":id,"poolId":"movement","operation":"spend","amount":5,"confirm":true}),
    )
    .await;
    let owned = snapshot(&f, controller).await;
    assert!(participant(&owned).get("creatureMovement").is_none());
    assert_eq!(mode(&owned, "fly")["remaining"], 55);
    let mut request = command(&owned, "economy", flight);
    request["expectedRevision"] = participant(&owned)["economy"]["revision"].clone();
    for _ in 0..2 {
        assert_eq!(
            send(&f, controller, &request).await.status(),
            StatusCode::OK
        );
    }
    let view = snapshot(&f, dm).await;
    assert_eq!(pool(&view)["used"], 25);
    assert_eq!(mode(&view, "walk")["remaining"], 5);
    assert_eq!(mode(&view, "fly")["remaining"], 35);
    assert_eq!(mode(&view, "climb")["remaining"], 5);
    assert_eq!(mode(&view, "swim")["remaining"], 0);
    let unavailable = command(
        &view,
        "economy",
        json!({"participantId":id,"poolId":"movement",
        "operation":"spend","movementMode":"swim","amount":1}),
    );
    assert_eq!(
        send(&f, dm, &unavailable).await.status(),
        StatusCode::CONFLICT
    );

    apply(
        &f,
        dm,
        "condition",
        json!({"participantId":id,"operation":"apply",
        "effect":{"condition":"restrained","name":"Trattenuto"}}),
    )
    .await;
    let view = snapshot(&f, dm).await;
    assert_eq!(pool(&view)["used"], 25);
    assert!(
        pool(&view)["movementModes"]
            .as_array()
            .unwrap()
            .iter()
            .all(|mode| mode["remaining"] == 0)
    );
    assert_eq!(participant(&view)["creatureMovement"]["hover"], true);
    let effect = participant(&view)["effects"]
        .as_array()
        .unwrap()
        .iter()
        .find(|effect| effect["name"] == "Trattenuto")
        .unwrap();
    apply(
        &f,
        dm,
        "endEffect",
        json!({"participantId":id,"effectId":effect["id"]}),
    )
    .await;
    assert_eq!(mode(&snapshot(&f, dm).await, "fly")["remaining"], 35);

    apply(&f, dm, "economy", json!({"participantId":id,"poolId":"action","operation":"spend","amount":1,"choice":"dash"})).await;
    let after_dash = snapshot(&f, dm).await;
    assert_eq!(mode(&after_dash, "walk")["remaining"], 35);
    assert_eq!(mode(&after_dash, "fly")["remaining"], 35);
    assert_eq!(mode(&after_dash, "fly")["dashBonusAtTable"], false);
    apply(
        &f,
        dm,
        "economy",
        json!({"participantId":id,"poolId":"movement","operation":"spend",
        "movementMode":"fly","amount":5,"confirm":true}),
    )
    .await;
    let resumed = snapshot(&f, dm).await;
    assert_eq!(pool(&resumed)["used"], 30);
    assert_eq!(mode(&resumed, "fly")["remaining"], 30);
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn revised_dash_choices_use_the_pinned_table_and_one_movement_ledger(db: PgPool) {
    let f = setup(&db, "2014").await;
    let dm = &f.dm;
    let controller = &f.players[0];
    let observer = &f.players[1];
    let view = snapshot(&f, dm).await;
    let id = participant(&view)["id"].clone();
    assert!(
        participant(&view)["economy"]["dashModes"]
            .as_array()
            .unwrap()
            .iter()
            .any(|option| option["mode"] == "fly" && option["feet"] == 60)
    );
    let dash = |pool, mode, confirm| {
        json!({"participantId":id,"poolId":pool,
        "operation":"spend","amount":1,"choice":"dash","dashMode":mode,"confirm":confirm})
    };
    let other = snapshot(&f, observer).await;
    let attempt = command(&other, "economy", dash("action", "fly", true));
    assert_eq!(
        send(&f, observer, &attempt).await.status(),
        StatusCode::NOT_FOUND
    );
    for (mode, confirm) in [("burrow", true), ("fly", false)] {
        let attempt = command(&view, "economy", dash("action", mode, confirm));
        assert_eq!(send(&f, dm, &attempt).await.status(), StatusCode::CONFLICT);
    }
    let owned = snapshot(&f, controller).await;
    let mut request = command(&owned, "economy", dash("action", "fly", true));
    request["expectedRevision"] = participant(&owned)["economy"]["revision"].clone();
    let first = send(&f, controller, &request).await;
    assert_eq!(first.status(), StatusCode::OK);
    let repeated = send(&f, controller, &request).await;
    assert_eq!(repeated.status(), StatusCode::OK);
    assert_eq!(body(first).await, body(repeated).await);
    let view = snapshot(&f, dm).await;
    assert_eq!(mode(&view, "fly")["maximum"], 120);
    assert_eq!(mode(&view, "fly")["dashBonusAtTable"], false);
    assert_eq!(mode(&view, "walk")["maximum"], 30);
    assert_eq!(mode(&view, "walk")["dashBonusAtTable"], false);
    apply(&f, dm, "configureEconomy", json!({"participantId":id,"reason":"Secondo Scatto",
        "pools":[{"id":"extra","kind":"action","label":"Azione aggiuntiva","maximum":1,"reset":"startTurn"}]})).await;
    apply(&f, dm, "economy", dash("extra", "swim", true)).await;
    apply(
        &f,
        dm,
        "economy",
        json!({"participantId":id,"poolId":"movement","operation":"spend",
        "movementMode":"fly","amount":35,"confirm":true}),
    )
    .await;
    let view = snapshot(&f, dm).await;
    assert_eq!(pool(&view)["used"], 35);
    assert_eq!(mode(&view, "fly")["remaining"], 85);
    assert_eq!(mode(&view, "swim")["remaining"], 5);
    assert_eq!(mode(&view, "walk")["remaining"], 0);
    apply(
        &f,
        dm,
        "economy",
        json!({"participantId":id,"poolId":"extra","operation":"restore",
        "amount":1,"reason":"Correzione del secondo Scatto"}),
    )
    .await;
    apply(&f, dm, "economy", dash("extra", "atTable", true)).await;
    let unresolved = snapshot(&f, dm).await;
    assert_eq!(mode(&unresolved, "fly")["remaining"], 85);
    assert_eq!(mode(&unresolved, "swim")["maximum"], 20);
    assert_eq!(mode(&unresolved, "fly")["dashBonusAtTable"], true);
    for _ in unresolved["active"]["rows"].as_array().unwrap() {
        apply(&f, dm, "nextTurn", json!({})).await;
    }
    let new_turn = snapshot(&f, dm).await;
    assert_eq!(pool(&new_turn)["used"], 0);
    assert_eq!(mode(&new_turn, "fly")["remaining"], 60);
    assert_eq!(mode(&new_turn, "fly")["dashBonusAtTable"], false);
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn character_dash_2024_extends_only_the_selected_mode(db: PgPool) {
    let f = Fixture::new(&db).await;
    let dm = &f.dm;
    let player = &f.players[0];
    let character = player.character.unwrap();
    let feet = |value| json!({"base":value,"value":value,"unit":"feet","contributions":[]});
    sqlx::query("INSERT INTO grimoria.character_sheets(character_id,campaign_id,account_id,mode,build,state,evaluation)
                 VALUES($1,$2,$3,'transcription','{}',$4,$5)")
        .bind(character)
        .bind(f.campaign)
        .bind(player.id)
        .bind(json!({"effects":[{"id":Uuid::new_v4(),"name":"Volo della prova","operational":true,
            "declaredModifiers":[{"kind":"fly","amount":60}]}]}))
        .bind(json!({"stats":{"values":{"movement.walk":feet(30),"movement.swim":feet(20)}}}))
        .execute(&db)
        .await
        .unwrap();
    let opened = call(
        &f.app,
        dm,
        Method::POST,
        &format!("{}/sessions", f.base),
        Some(json!({})),
    )
    .await;
    assert_eq!(opened.status(), StatusCode::OK);

    for revised in [false, true] {
        if revised {
            let lock = call(
                &f.app,
                dm,
                Method::PUT,
                &format!("{}/catalog/lock", f.base),
                Some(json!({"ruleset":"2024","releaseIds":[],"expectedReleaseIds":[]})),
            )
            .await;
            assert_eq!(lock.status(), StatusCode::OK, "{}", body(lock).await);
        }
        apply(
            &f,
            dm,
            "startEncounter",
            json!({"title":"Scatto del personaggio","mode":"public","characters":[character]}),
        )
        .await;
        let current = snapshot(&f, dm).await;
        let id = current["active"]["participants"][0]["id"].clone();
        let row = &current["active"]["rows"][0]["id"];
        apply(&f, dm, "initiative", json!({"rowId":row,"total":15})).await;
        apply(&f, dm, "startTurns", json!({})).await;

        let dash = |pool, mode: Option<&str>| {
            let mut input = json!({"participantId":id,"poolId":pool,"operation":"spend","amount":1,"choice":"dash","confirm":true});
            if let Some(mode) = mode {
                input["dashMode"] = json!(mode);
            }
            input
        };
        let movement = |mode, amount| {
            json!({"participantId":id,"poolId":"movement","operation":"spend",
            "movementMode":mode,"amount":amount,"confirm":true})
        };
        let movement_pool = |view: &Value| {
            view["active"]["participants"][0]["economy"]["pools"]
                .as_array()
                .unwrap()
                .iter()
                .find(|pool| pool["id"] == "movement")
                .unwrap()
                .clone()
        };
        let current = snapshot(&f, dm).await;
        let economy = &current["active"]["participants"][0]["economy"];
        if !revised {
            assert!(economy.get("dashModes").is_none());
            assert!(movement_pool(&current).get("movementModes").is_none());
            let invalid = command(&current, "economy", dash("action", Some("fly")));
            assert_eq!(send(&f, dm, &invalid).await.status(), StatusCode::CONFLICT);
            apply(&f, dm, "economy", dash("action", None)).await;
            assert_eq!(movement_pool(&snapshot(&f, dm).await)["maximum"], 60);
            apply(&f, dm, "conclude", json!({})).await;
            continue;
        }

        assert!(
            economy["dashModes"]
                .as_array()
                .unwrap()
                .iter()
                .any(|entry| entry["mode"] == "fly" && entry["feet"] == 60)
        );
        apply(&f, dm, "economy", movement("fly", 5)).await;
        let controller = snapshot(&f, player).await;
        let mut request = command(&controller, "economy", dash("action", Some("fly")));
        request["expectedRevision"] =
            controller["active"]["participants"][0]["economy"]["revision"].clone();
        let first = send(&f, player, &request).await;
        assert_eq!(first.status(), StatusCode::OK);
        let repeated = send(&f, player, &request).await;
        assert_eq!(repeated.status(), StatusCode::OK);
        assert_eq!(body(first).await, body(repeated).await);

        let budget = |pool: &Value, mode: &str| {
            pool["movementModes"]
                .as_array()
                .unwrap()
                .iter()
                .find(|entry| entry["mode"] == mode)
                .unwrap()
                .clone()
        };
        let after_dash = movement_pool(&snapshot(&f, dm).await);
        assert_eq!(budget(&after_dash, "fly")["remaining"], 115);
        assert_eq!(budget(&after_dash, "walk")["remaining"], 25);
        assert_eq!(budget(&after_dash, "walk")["dashBonusAtTable"], false);
        apply(&f, dm, "economy", movement("fly", 30)).await;
        let current = snapshot(&f, dm).await;
        assert_eq!(budget(&movement_pool(&current), "walk")["remaining"], 0);
        let attempted_walk = command(&current, "economy", movement("walk", 1));
        assert_eq!(
            send(&f, dm, &attempted_walk).await.status(),
            StatusCode::CONFLICT
        );

        apply(&f, dm, "configureEconomy", json!({"participantId":id,"reason":"Secondo Scatto",
            "pools":[{"id":"extra","kind":"action","label":"Azione aggiuntiva","maximum":1,"reset":"startTurn"}]})).await;
        apply(&f, dm, "economy", dash("extra", Some("swim"))).await;
        let after_second = movement_pool(&snapshot(&f, dm).await);
        assert_eq!(after_second["used"], 35);
        assert_eq!(budget(&after_second, "fly")["remaining"], 85);
        assert_eq!(budget(&after_second, "swim")["remaining"], 5);
        assert_eq!(budget(&after_second, "walk")["remaining"], 0);
        assert_eq!(budget(&after_second, "fly")["dashBonusAtTable"], false);
        assert_eq!(budget(&after_second, "swim")["dashBonusAtTable"], false);
    }
}
