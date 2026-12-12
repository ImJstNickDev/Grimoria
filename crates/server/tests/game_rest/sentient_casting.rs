use super::qualified::{Catalog, reference};
use super::*;

#[allow(clippy::too_many_arguments)]
async fn fixture_item(
    db: &PgPool,
    table: &Table,
    catalog: &Catalog,
    character: Uuid,
    entry: &str,
    data: Value,
    runtime: Value,
    edges: &[(&str, &str)],
) -> Uuid {
    let diagnostics =
        grimoria_compendium::domain_schema::validate_data("magic-item", &data, "/fixture");
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    let extracted = grimoria_compendium::domain_schema::references(&data);
    for (path, target) in edges {
        assert!(
            extracted
                .iter()
                .any(|edge| edge.0 == *path && edge.1 == *target),
            "Missing embedded edge {path} to {target}"
        );
    }
    catalog
        .entry(db, entry, "magic-item", 1, data.clone(), true)
        .await;
    for (path, target) in edges {
        sqlx::query("INSERT INTO grimoria.catalog_relations(release_id,entry_id,kind,target_release_id,target_entry_id) VALUES ($1,$2,$3,$1,$4)")
            .bind(catalog.release).bind(entry).bind(path).bind(target).execute(db).await.unwrap();
    }
    let item = Uuid::new_v4();
    sqlx::query("INSERT INTO grimoria.inventory_items(id,campaign_id,character_id,quantity,definition,runtime) VALUES ($1,$2,$3,1,$4,$5)")
        .bind(item).bind(table.campaign).bind(character)
        .bind(json!({"name":"Oggetto sintetico","reference":reference(entry,1),"mechanics":{"releaseId":catalog.release,"kind":"magic-item","data":data}}))
        .bind(runtime).execute(db).await.unwrap();
    item
}

fn command(view: &Value, operation: Value) -> Value {
    json!({"protocolVersion":1,"commandId":Uuid::new_v4(),"expectedMembershipEpoch":view["membershipEpoch"],
        "expectedSessionId":view["sessionId"],"expectedRevision":view["revision"],"operation":operation})
}

async fn cast_view(table: &Table, actor: &Actor, route: &str) -> Value {
    let (status, projection) = table.request(actor, Method::GET, route, None).await;
    assert_eq!(status, StatusCode::OK, "{projection}");
    projection
}

async fn assert_dedicated_intent(table: &Table, view: &Value, cast: &Value, wielder: Uuid) {
    assert_eq!(cast["caster"]["kind"], "item");
    assert_eq!(cast["wielderId"], json!(wielder));
    let id = cast["id"].as_str().unwrap();
    let effects = format!("/magic/{id}/effects");
    let saves = format!("/magic/{id}/saving-throw-receipts?targetIndex=0");
    for path in [&effects, &saves] {
        let (status, body) = table.request(&table.dm, Method::GET, path, None).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{path}: {body}");
    }
    let application = json!({"protocolVersion":1,"commandId":Uuid::new_v4(),
        "expectedMembershipEpoch":view["membershipEpoch"],"expectedSessionId":view["sessionId"],
        "expectedRevision":view["revision"],"castRevision":cast["castRevision"],"characterId":wielder});
    let (status, body) = table
        .request(&table.dm, Method::POST, &effects, Some(&application))
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{effects}: {body}");
}

async fn combat(table: &Table, kind: &str, payload: Value) -> Value {
    let panel = cast_view(table, &table.dm, "/combat").await;
    let request = json!({"protocolVersion":1,"commandId":Uuid::new_v4(),"expectedMembershipEpoch":panel["membershipEpoch"],
        "expectedSessionId":panel["sessionId"],"expectedRevision":panel["active"]["revision"].as_i64().unwrap_or(0),
        "encounterId":panel["active"]["id"],"kind":kind,"payload":payload});
    let (status, receipt) = table
        .request(&table.dm, Method::POST, "/combat/commands", Some(&request))
        .await;
    assert_eq!(status, StatusCode::OK, "{kind}: {receipt}");
    receipt
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn sentient_item_cast_begins_and_ends_on_its_wielders_actual_turn_without_concentration(
    db: PgPool,
) {
    let mut table = Table::new(&db).await;
    let catalog = Catalog::install(&db, &table).await;
    let wielder = table.character(&db, &table.player, 16).await;
    let other = table.character(&db, &table.other, 16).await;
    let spell = "spell.phb-2024.fixture-sentient-speed";
    let source = "magic-item.phb-2024.fixture-turn-staff";
    catalog.entry(&db,spell,"spell",1,json!({"level":3,"duration":{"kind":"timed","unit":"minute","amount":1,"endsOn":["elapsed","concentration-lost"]},"concentration":true,
        "rules":{"version":1,"trigger":"effectApplied","contributions":[{"stat":"armor.class","operation":"add","value":{"op":"constant","value":2}}]}}),true).await;
    let instance = fixture_item(&db,&table,&catalog,wielder,source,json!({"attunement":true,"charges":{"maximum":3,"recharge":"dawn"},"sentientCasting":[
        {"target":spell,"trigger":"turnStart","concentration":false,"audience":"wielder","endsAtTurnEnd":true,"oncePerDawn":true,"requiresEquipped":true}
    ]}),json!({"attuned":true,"equipped":true,"charges":{"current":2,"maximum":3}}),&[("/sentientCasting/0/target",spell)]).await;
    combat(
        &table,
        "startEncounter",
        json!({"title":"Incontro sintetico","characters":[wielder,other]}),
    )
    .await;
    let view = cast_view(&table, &table.dm, "/combat").await;
    let member = view["active"]["participants"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["characterId"] == json!(wielder))
        .unwrap()["id"]
        .clone();
    for row in view["active"]["rows"].as_array().unwrap() {
        let total = if row["members"].as_array().unwrap().contains(&member) {
            12
        } else {
            18
        };
        combat(
            &table,
            "initiative",
            json!({"rowId":row["id"],"total":total}),
        )
        .await;
    }
    let route = format!("/characters/{wielder}/magic/sentient");
    let view = cast_view(&table, &table.dm, &route).await;
    let cast = json!({"kind":"cast","itemId":instance,"expectedItemRevision":1,"ability":0});
    let request = command(&view, cast.clone());
    let player = cast_view(&table, &table.player, &route).await;
    assert_eq!(
        table
            .request(
                &table.player,
                Method::POST,
                &route,
                Some(&command(&player, cast.clone()))
            )
            .await
            .0,
        StatusCode::FORBIDDEN
    );
    let (status, queued) = table
        .request(&table.dm, Method::POST, &route, Some(&request))
        .await;
    assert_eq!(status, StatusCode::OK, "{queued}");
    assert_eq!(queued["result"]["state"], "scheduled");
    assert_dedicated_intent(&table, &view, &queued["result"], wielder).await;
    assert_eq!(
        table
            .request(&table.dm, Method::POST, &route, Some(&request))
            .await
            .1,
        queued
    );
    assert_eq!(
        cast_view(&table, &table.player, &route).await["casts"],
        json!([])
    );
    combat(&table, "startTurns", json!({})).await;
    assert_eq!(
        cast_view(&table, &table.dm, &route).await["casts"][0]["state"],
        "scheduled"
    );
    combat(&table, "nextTurn", json!({})).await;
    let active = cast_view(&table, &table.dm, &route).await;
    let current = &active["casts"][0];
    assert_eq!(current["state"], "active");
    assert_dedicated_intent(&table, &active, current, wielder).await;
    assert_eq!(current["caster"]["id"], json!(instance));
    assert_eq!(current["duration"]["amount"], 1);
    assert_eq!(current["concentration"], false);
    assert_eq!(active["items"][0]["abilities"][0]["available"], false);
    let effect: Value = sqlx::query_scalar(
        "SELECT state->'effects' FROM grimoria.character_sheets WHERE character_id=$1",
    )
    .bind(wielder)
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(effect[0]["duration"]["roundsRemaining"], 10);
    assert_eq!(effect[0]["concentration"], false);
    let cast_id = current["id"].clone();
    let start_encounter = current["startEncounterId"].clone();
    assert_eq!(cast_id, effect[0]["id"]);
    combat(&table, "conclude", json!({})).await;
    let reopened_pool = PgPool::connect_with((*db.connect_options()).clone())
        .await
        .unwrap();
    table.app = grimoria_server::http::router(
        grimoria_server::application::StatusService::new(grimoria_protocol::ReleaseInfo {
            version: "0.5.10".into(),
            revision: "synthetic-restart".into(),
        }),
        reopened_pool,
        table.web.path(),
    );
    let suspended = cast_view(&table, &table.dm, &route).await;
    let current = &suspended["casts"][0];
    assert_eq!(current["id"], cast_id);
    assert_eq!(current["state"], "active");
    assert_eq!(current["clock"]["status"], "suspended");
    assert_eq!(current["clock"]["roundsRemaining"], 10);
    let elapsed = command(
        &suspended,
        json!({"kind":"elapse","castId":cast_id,"castRevision":current["castRevision"],"rounds":3}),
    );
    let (status, reduced) = table
        .request(&table.dm, Method::POST, &route, Some(&elapsed))
        .await;
    assert_eq!(status, StatusCode::OK, "{reduced}");
    assert_eq!(reduced["result"]["clock"]["roundsRemaining"], 7);
    assert_eq!(
        table
            .request(&table.dm, Method::POST, &route, Some(&elapsed))
            .await
            .1,
        reduced
    );
    combat(
        &table,
        "startEncounter",
        json!({"title":"Incontro ripreso","characters":[wielder]}),
    )
    .await;
    let next_encounter = cast_view(&table, &table.dm, "/combat").await;
    let next_id: Uuid = serde_json::from_value(next_encounter["active"]["id"].clone()).unwrap();
    let row_id = &next_encounter["active"]["rows"][0]["id"];
    combat(&table, "initiative", json!({"rowId":row_id,"total":15})).await;
    combat(&table, "startTurns", json!({})).await;
    let still = cast_view(&table, &table.dm, &route).await;
    assert_eq!(still["casts"][0]["clock"]["status"], "suspended");
    assert_eq!(still["casts"][0]["clock"]["roundsRemaining"], 7);
    let resume = command(
        &still,
        json!({"kind":"resume","castId":cast_id,"castRevision":still["casts"][0]["castRevision"],"expectedTurn":still["expectedTurn"]}),
    );
    let (status, resumed) = table
        .request(&table.dm, Method::POST, &route, Some(&resume))
        .await;
    assert_eq!(status, StatusCode::OK, "{resumed}");
    assert_eq!(resumed["result"]["id"], cast_id);
    assert_eq!(resumed["result"]["startEncounterId"], start_encounter);
    assert_eq!(
        resumed["result"]["clock"],
        json!({"anchor":"activatorReturn","status":"counting","roundsRemaining":7})
    );
    let persisted: Value = sqlx::query_scalar(
        "SELECT state->'effects' FROM grimoria.character_sheets WHERE character_id=$1",
    )
    .bind(wielder)
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(persisted[0]["id"], cast_id);
    assert_eq!(persisted[0]["duration"]["encounterId"], json!(next_id));
    assert_eq!(persisted[0]["duration"]["roundsRemaining"], 7);
    let current_boundary: i32 =
        sqlx::query_scalar("SELECT MAX(visit) FROM grimoria.combat_visits WHERE encounter_id=$1")
            .bind(next_id)
            .fetch_one(&db)
            .await
            .unwrap();
    let active = cast_view(&table, &table.dm, &route).await;
    let current = &active["casts"][0];
    let request = command(
        &active,
        json!({"kind":"end","castId":current["id"],"castRevision":current["castRevision"],"expectedTurn":active["expectedTurn"]}),
    );
    let (status, ending) = table
        .request(&table.dm, Method::POST, &route, Some(&request))
        .await;
    assert_eq!(status, StatusCode::OK, "{ending}");
    assert_eq!(ending["result"]["dismissScheduled"], true);
    assert_eq!(
        cast_view(&table, &table.player, &route).await["casts"][0]["state"],
        "active"
    );
    combat(&table, "nextTurn", json!({})).await;
    let ended = cast_view(&table, &table.dm, &route).await;
    assert_eq!(ended["casts"][0]["state"], "ended");
    assert_eq!(ended["casts"][0]["endTurn"], current_boundary);
    let current_runtime: Value =
        sqlx::query_scalar("SELECT runtime FROM grimoria.inventory_items WHERE id=$1")
            .bind(instance)
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!(current_runtime["charges"]["current"], 2);
    assert_eq!(current_runtime["sentientSpent"]["0"], true);
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM grimoria.game_events WHERE campaign_id=$1 AND kind='magic.sentient_cast'")
        .bind(table.campaign).fetch_one(&db).await.unwrap();
    assert_eq!(count, 1);
    let dawn = command(
        &ended,
        json!({"kind":"dawn","itemId":instance,"expectedItemRevision":ended["items"][0]["itemRevision"],"occurrence":1}),
    );
    let (status, restored) = table
        .request(&table.dm, Method::POST, &route, Some(&dawn))
        .await;
    assert_eq!(status, StatusCode::OK, "{restored}");
    assert_eq!(
        cast_view(&table, &table.dm, &route).await["items"][0]["abilities"][0]["available"],
        true
    );
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn sentient_item_followup_is_separate_from_wielder_payment_and_private_at_retry(db: PgPool) {
    let table = Table::new(&db).await;
    let catalog = Catalog::install(&db, &table).await;
    let wielder = table.character(&db, &table.player, 16).await;
    let ordinary = "spell.phb-2024.fixture-wielder-cast";
    let followup = "spell.phb-2024.fixture-private-followup";
    let source = "magic-item.phb-2024.fixture-observing-ring";
    catalog.entry(&db,ordinary,"spell",1,json!({"level":1,"castingTime":{"amount":1,"unit":"action"},"components":{},"duration":{"kind":"instantaneous"},"range":{"kind":"touch"}}),true).await;
    catalog.entry(&db,followup,"spell",1,json!({"level":2,"duration":{"kind":"timed","amount":8,"unit":"hour"},"save":{"ability":"wis","success":"custom"},"concentration":true}),true).await;
    let instance = fixture_item(&db,&table,&catalog,wielder,source,json!({"attunement":true,"charges":{"maximum":3,"recharge":"dawn"},
        "itemCasting":[{"version":1,"target":ordinary,"edition":"2024","baseLevel":1,"maxLevel":1,"baseCharges":1,"chargesPerLevel":0,"consumeItem":false,"requiresEquipped":false,"requiresAttuned":true,"components":"none"}],
        "sentientCasting":[{"target":followup,"trigger":"afterWielderCast","audience":"dm","saveDc":18,"concentration":false}]}),
        json!({"attuned":true,"charges":{"current":2,"maximum":3}}),&[("/itemCasting/0/target",ordinary),("/sentientCasting/0/target",followup)]).await;
    let magic = format!("/characters/{wielder}/magic");
    let route = format!("{magic}/sentient");
    let options = table
        .request(
            &table.player,
            Method::POST,
            &format!("{magic}/options"),
            Some(&json!({"spell":reference(ordinary,1)})),
        )
        .await;
    assert_eq!(options.0, StatusCode::OK, "{}", options.1);
    let opts = options.1;
    let selection = json!({"mode":"item","spell":reference(ordinary,1),"source":reference(source,1),"level":1,
        "resourceId":opts["options"][0]["resourceId"],"itemId":instance,"targets":[{"kind":"self"}]});
    let commands = format!("{magic}/commands");
    let preparation = command(
        &opts,
        json!({"kind":"prepare","expectedTurn":null,"expectedConcentrationId":null,"selection":selection}),
    );
    let (status, draft) = table
        .request(&table.player, Method::POST, &commands, Some(&preparation))
        .await;
    assert_eq!(status, StatusCode::OK, "{draft}");
    let confirm = command(
        &opts,
        json!({"kind":"confirm","intentId":draft["intentId"],"intentRevision":1}),
    );
    let (status, paid) = table
        .request(&table.player, Method::POST, &commands, Some(&confirm))
        .await;
    assert_eq!(status, StatusCode::OK, "{paid}");
    assert_eq!(
        table
            .request(&table.player, Method::POST, &commands, Some(&confirm))
            .await
            .1,
        paid
    );
    let dm = cast_view(&table, &table.dm, &route).await;
    let cast = &dm["casts"][0];
    assert_eq!(dm["casts"].as_array().unwrap().len(), 1);
    assert_eq!(cast["state"], "pendingSave");
    assert_eq!(cast["parentCastId"], paid["intentId"]);
    assert_eq!(cast["saveDc"], 18);
    assert_dedicated_intent(&table, &dm, cast, wielder).await;
    let ordinary_intent = paid["intentId"].as_str().unwrap();
    cast_view(
        &table,
        &table.dm,
        &format!("/magic/{ordinary_intent}/effects"),
    )
    .await;
    assert_eq!(
        table
            .request(&table.other, Method::GET, &route, None)
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        cast_view(&table, &table.player, &route).await["casts"],
        json!([])
    );
    let request = command(
        &dm,
        json!({"kind":"requestSave","castId":cast["id"],"castRevision":cast["castRevision"]}),
    );
    let (status, asked) = table
        .request(&table.dm, Method::POST, &route, Some(&request))
        .await;
    assert_eq!(status, StatusCode::OK, "{asked}");
    assert_eq!(
        table
            .request(&table.dm, Method::POST, &route, Some(&request))
            .await
            .1,
        asked
    );
    let roll = asked["result"]["rollId"].as_str().unwrap();
    let roll_route = format!("/narrative/rolls/{roll}");
    let roll_view = cast_view(&table, &table.player, &roll_route).await;
    assert!(!roll_view.to_string().contains(followup));
    assert!(!roll_view.to_string().contains("\"dc\""));
    let player = cast_view(&table, &table.player, &route).await;
    let answer = json!({"protocolVersion":1,"commandId":Uuid::new_v4(),"expectedMembershipEpoch":player["membershipEpoch"],
        "expectedRevision":1,"action":"answer","total":16});
    let (status, recorded) = table
        .request(
            &table.player,
            Method::PUT,
            &format!("{roll_route}/{wielder}"),
            Some(&answer),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{recorded}");
    let dm = cast_view(&table, &table.dm, &route).await;
    let cast = &dm["casts"][0];
    assert_eq!(cast["recordedTotal"], 16);
    let resolve = command(
        &dm,
        json!({"kind":"resolve","castId":cast["id"],"castRevision":cast["castRevision"],"instruction":"Destino sintetico"}),
    );
    let (status, resolved) = table
        .request(&table.dm, Method::POST, &route, Some(&resolve))
        .await;
    assert_eq!(status, StatusCode::OK, "{resolved}");
    assert_eq!(resolved["result"]["concentration"], false);
    assert_eq!(resolved["result"]["outcome"]["succeeded"], false);
    assert_eq!(
        table
            .request(&table.dm, Method::POST, &route, Some(&resolve))
            .await
            .1,
        resolved
    );
    assert_eq!(
        cast_view(&table, &table.player, &route).await["casts"],
        json!([])
    );
    let (_, history) = table
        .request(&table.player, Method::GET, "/history", None)
        .await;
    assert!(!history.to_string().contains("sentient"));
    assert!(!history.to_string().contains("Destino sintetico"));
    let current: Value =
        sqlx::query_scalar("SELECT runtime FROM grimoria.inventory_items WHERE id=$1")
            .bind(instance)
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!(current["charges"]["current"], 1);
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM grimoria.game_events WHERE campaign_id=$1 AND kind='magic.sentient_cast'")
        .bind(table.campaign).fetch_one(&db).await.unwrap();
    assert_eq!(count, 1);
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn sentient_item_control_requires_its_own_charm_and_holds_its_own_focus(db: PgPool) {
    let table = Table::new(&db).await;
    let catalog = Catalog::install(&db, &table).await;
    let wielder = table.character(&db, &table.player, 16).await;
    let spell = "spell.phb-2024.fixture-held-instruction";
    let condition = "condition.phb-2024.condition-charmed";
    let source = "magic-item.phb-2024.fixture-speaking-vessel";
    catalog
        .entry(
            &db,
            spell,
            "spell",
            1,
            json!({"level":2,"duration":{"kind":"timed","unit":"hour","amount":8},
        "save":{"ability":"wis","success":"custom"},"concentration":true}),
            true,
        )
        .await;
    catalog
        .entry(&db, condition, "condition", 1, json!({}), true)
        .await;
    let instance = fixture_item(&db,&table,&catalog,wielder,source,json!({"attunement":true,
        "sentientControl":{"saveDc":15,"condition":{"target":condition}},"sentientCasting":[
        {"target":spell,"condition":{"target":condition},"trigger":"whileControllingWielder","concentration":true,"audience":"wielder","saveDc":18}
    ]}),json!({"attuned":true}),&[("/sentientCasting/0/target",spell),("/sentientCasting/0/condition/target",condition),
        ("/sentientControl/condition/target",condition)]).await;
    let route = format!("/characters/{wielder}/magic/sentient");
    let before = cast_view(&table, &table.dm, &route).await;
    assert_eq!(before["items"][0]["abilities"][0]["available"], false);
    let check = command(
        &before,
        json!({"kind":"control","itemId":instance,"expectedItemRevision":1,"physicalTotal":14,"expectedTurn":null}),
    );
    let (status, outcome) = table
        .request(&table.dm, Method::POST, &route, Some(&check))
        .await;
    assert_eq!(status, StatusCode::OK, "{outcome}");
    assert_eq!(outcome["result"]["control"]["checkSucceeded"], false);
    assert_eq!(
        table
            .request(&table.dm, Method::POST, &route, Some(&check))
            .await
            .1,
        outcome
    );
    let inventory = format!("/characters/{wielder}/inventory");
    let player = cast_view(&table, &table.player, &inventory).await;
    let detune = json!({"kind":"attune","itemId":instance,"attuned":false});
    let (_, denied) = table
        .request(
            &table.player,
            Method::POST,
            &inventory,
            Some(&command(&player, detune)),
        )
        .await;
    assert!(
        denied["error"]["message"]
            .as_str()
            .unwrap_or_default()
            .contains("volontariamente"),
        "{denied}"
    );
    let drop_item = json!({"kind":"dropItem","itemId":instance,"expectedItemRevision":player["items"][0]["revision"],
        "quantity":1,"name":"Deposito di prova","context":"Incontro sintetico"});
    let (status, denied) = table
        .request(
            &table.player,
            Method::POST,
            &inventory,
            Some(&command(&player, drop_item)),
        )
        .await;
    assert_eq!(status, StatusCode::CONFLICT, "{denied}");
    assert!(
        denied["error"]["message"]
            .as_str()
            .unwrap_or_default()
            .contains("confermare il trasferimento"),
        "{denied}"
    );
    for (physical_total, failed_save) in [(10, true), (20, false), (10, true)] {
        let current = cast_view(&table, &table.dm, &route).await;
        let cast = command(
            &current,
            json!({"kind":"cast","itemId":instance,"expectedItemRevision":current["items"][0]["itemRevision"],"ability":0}),
        );
        let (status, pending) = table
            .request(&table.dm, Method::POST, &route, Some(&cast))
            .await;
        assert_eq!(status, StatusCode::OK, "{pending}");
        let pending = &pending["result"];
        let current = cast_view(&table, &table.dm, &route).await;
        assert!(
            current["casts"]
                .as_array()
                .unwrap()
                .iter()
                .all(|row| row["state"] != "active")
        );
        let resolve = command(
            &current,
            json!({"kind":"resolve","castId":pending["id"],"castRevision":pending["castRevision"],
            "physicalTotal":physical_total,"instruction":"Azione sintetica"}),
        );
        let (status, active) = table
            .request(&table.dm, Method::POST, &route, Some(&resolve))
            .await;
        assert_eq!(status, StatusCode::OK, "{active}");
        assert_eq!(active["result"]["concentration"], failed_save);
    }
    let active = cast_view(&table, &table.dm, &route).await;
    let events = active["casts"].as_array().unwrap();
    assert_eq!(
        events.iter().filter(|row| row["state"] == "active").count(),
        1
    );
    assert_eq!(
        events
            .iter()
            .filter(|row| row["endReason"] == "concentrationReplaced")
            .count(),
        1
    );
    let effects: Value = sqlx::query_scalar(
        "SELECT state->'effects' FROM grimoria.character_sheets WHERE character_id=$1",
    )
    .bind(wielder)
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(effects.as_array().unwrap().len(), 2);
    assert!(
        effects
            .as_array()
            .unwrap()
            .iter()
            .all(|effect| effect["concentrationId"].is_null())
    );
    let cast = events.iter().find(|row| row["state"] == "active").unwrap();
    assert_dedicated_intent(&table, &active, cast, wielder).await;
    assert_eq!(cast["clock"]["status"], "suspended");
    let elapsed = command(
        &active,
        json!({"kind":"elapse","castId":cast["id"],"castRevision":cast["castRevision"],"rounds":4800}),
    );
    let (status, ended) = table
        .request(&table.dm, Method::POST, &route, Some(&elapsed))
        .await;
    assert_eq!(status, StatusCode::OK, "{ended}");
    assert_eq!(ended["result"]["endReason"], "elapsed");
    assert_eq!(ended["result"]["clock"]["roundsRemaining"], 0);
    let effects: Value = sqlx::query_scalar(
        "SELECT state->'effects' FROM grimoria.character_sheets WHERE character_id=$1",
    )
    .bind(wielder)
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(effects.as_array().unwrap().len(), 1);
    let dm = cast_view(&table, &table.dm, &inventory).await;
    let drop_item = json!({"kind":"dropItem","itemId":instance,"expectedItemRevision":dm["items"][0]["revision"],
        "quantity":1,"name":"Deposito di prova","context":"Incontro sintetico"});
    let (status, dropped) = table
        .request(
            &table.dm,
            Method::POST,
            &inventory,
            Some(&command(&dm, drop_item)),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{dropped}");
    let effects: Value = sqlx::query_scalar(
        "SELECT state->'effects' FROM grimoria.character_sheets WHERE character_id=$1",
    )
    .bind(wielder)
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(effects, json!([]));
}
