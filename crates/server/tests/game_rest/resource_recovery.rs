use super::{
    qualified::{Catalog, reference},
    *,
};

const RESOURCE: &str = "feature.phb-2024.fixture-inspiration";
const FONT: &str = "feature.phb-2024.fixture-slot-recovery";

async fn linked(
    db: &PgPool,
    table: &Table,
    catalog: &Catalog,
    character: Uuid,
    feature: &str,
    target: &str,
    target_kind: &str,
    declaration: Value,
) {
    let data = if target_kind == "resource" {
        json!({"recovery":"long-rest","restRecovery":"full","maximumByProficiency":true,"proficiencyMultiplier":2})
    } else {
        json!({})
    };
    catalog.entry(db, target, target_kind, 1, data, true).await;
    catalog
        .entry(
            db,
            feature,
            "feature",
            2,
            json!({"resourceRecovery":declaration}),
            true,
        )
        .await;
    sqlx::query("INSERT INTO grimoria.catalog_relations VALUES ($1,$2,'/resourceRecovery/resource/target',$1,$3)")
        .bind(catalog.release).bind(feature).bind(target).execute(db).await.unwrap();
    catalog.pin(db, table, character, target, 1).await;
    catalog.pin(db, table, character, feature, 2).await;
    sqlx::query("UPDATE grimoria.character_sheets SET evaluation=$2 WHERE character_id=$1")
        .bind(character)
        .bind(json!({"grants":[{"benefit":{"kind":"entry","entry":reference(feature,2)}}]}))
        .execute(db)
        .await
        .unwrap();
}

async fn read(table: &Table, actor: &Actor, path: &str) -> Value {
    let (status, view) = table.request(actor, Method::GET, path, None).await;
    assert_eq!(status, StatusCode::OK, "{view}");
    view
}

fn runtime_command(view: &Value, operation: Value) -> Value {
    json!({
        "protocolVersion":1,"commandId":Uuid::new_v4(),
        "expectedSessionId":view["sessionId"],"expectedRevision":view["revision"],
        "expectedMembershipEpoch":view["membershipEpoch"], "operation":operation,
    })
}

fn balance(view: &Value, id: Uuid) -> u64 {
    view["resources"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == json!(id))
        .unwrap()["current"]
        .as_u64()
        .unwrap()
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn acquired_slot_recovery_conversion_spends_one_ordinary_or_pact_slot_atomically(db: PgPool) {
    let table = Table::new(&db).await;
    let character = table.character(&db, &table.player, 24).await;
    let catalog = Catalog::install(&db, &table).await;
    linked(
        &db,
        &table,
        &catalog,
        character,
        FONT,
        RESOURCE,
        "feature",
        json!({"version":1,"trigger":"spendSpellSlot","resource":{"target":RESOURCE}}),
    )
    .await;
    let [ordinary, pact, remaining, pool] = [(); 4].map(|_| Uuid::new_v4());
    sqlx::query("UPDATE grimoria.character_sheets SET state=jsonb_set(state,'{resources}',$2) WHERE character_id=$1")
        .bind(character).bind(json!([
            {"id":ordinary,"kind":"spellSlot","slotLevel":4,"current":1,"maximum":2},
            {"id":pact,"kind":"pactSlot","slotLevel":3,"current":1,"maximum":2},
            {"id":remaining,"kind":"spellSlot","slotLevel":1,"current":1,"maximum":2},
            {"id":pool,"kind":"custom","key":RESOURCE,"reference":reference(RESOURCE,1),"current":0,"maximum":2},
        ])).execute(&db).await.unwrap();
    let path = format!("/characters/{character}/runtime");
    let view = read(&table, &table.player, &path).await;
    assert_eq!(view["conversions"].as_array().unwrap().len(), 3);
    let convert = |view: &Value, slot: Uuid, revision: i32| {
        runtime_command(
            view,
            json!({
                "kind":"convert","conversionId":"slotToResource","fromResourceId":slot,"source":reference(FONT,revision),
            }),
        )
    };
    let stale_source = convert(&view, ordinary, 1);
    assert_eq!(
        table
            .request(&table.player, Method::POST, &path, Some(&stale_source))
            .await
            .0,
        StatusCode::CONFLICT
    );
    let good = convert(&view, ordinary, 2);
    assert_eq!(
        table
            .request(&table.other, Method::POST, &path, Some(&good))
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    let (status, receipt) = table
        .request(&table.player, Method::POST, &path, Some(&good))
        .await;
    assert_eq!(status, StatusCode::OK, "{receipt}");
    assert_eq!(
        table
            .request(&table.player, Method::POST, &path, Some(&good))
            .await,
        (status, receipt)
    );
    let view = read(&table, &table.player, &path).await;
    assert_eq!(balance(&view, ordinary), 0);
    assert_eq!(balance(&view, pact), 1);
    assert_eq!(balance(&view, pool), 1);

    let (status, reply) = table
        .request(
            &table.player,
            Method::POST,
            &path,
            Some(&convert(&view, pact, 2)),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{reply}");
    let full = read(&table, &table.player, &path).await;
    assert!(full["conversions"].as_array().unwrap().is_empty());
    assert_eq!(balance(&full, pact), 0);
    assert_eq!(balance(&full, pool), 2);
    assert_eq!(
        table
            .request(
                &table.player,
                Method::POST,
                &path,
                Some(&convert(&full, remaining, 2))
            )
            .await
            .0,
        StatusCode::CONFLICT
    );
    assert_eq!(
        balance(&read(&table, &table.player, &path).await, remaining),
        1
    );
}

async fn combat(table: &Table, kind: &str, payload: Value) -> Value {
    let view = read(table, &table.dm, "/combat").await;
    let command = json!({
        "protocolVersion":1,"commandId":Uuid::new_v4(),"kind":kind,"payload":payload,
        "expectedRevision":view["active"]["revision"].as_i64().unwrap_or(0),
        "encounterId":view["active"]["id"],"expectedSessionId":view["sessionId"],
        "expectedMembershipEpoch":view["membershipEpoch"],
    });
    let (status, reply) = table
        .request(&table.dm, Method::POST, "/combat/commands", Some(&command))
        .await;
    assert_eq!(status, StatusCode::OK, "{kind}: {reply}");
    reply
}

fn bonus<'a>(view: &'a Value, source: &str) -> &'a Value {
    view["bonusRecoveries"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["source"]["entryId"] == source)
        .unwrap()
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn bonus_recovery_rearms_the_ability_at_rest_without_creating_a_die(db: PgPool) {
    const FIRST: &str = "feature.phb-2024.fixture-bonus-first";
    const SECOND: &str = "feature.phb-2024.fixture-bonus-second";
    const POOL_A: &str = "resource.phb-2024.fixture-dice-a";
    const POOL_B: &str = "resource.phb-2024.fixture-dice-b";
    const REVISED: &str = "resource.phb-2024.fighter-psi-warrior-number-1-2";
    let table = Table::new(&db).await;
    let character = table.character(&db, &table.player, 24).await;
    let catalog = Catalog::install(&db, &table).await;
    for (feature, resource) in [(FIRST, POOL_A), (SECOND, POOL_B)] {
        linked(&db, &table, &catalog, character, feature, resource, "resource",
            json!({"version":1,"trigger":"bonusAction","rearm":"shortOrLong","resource":{"target":resource}})).await;
    }
    catalog
        .entry(&db, REVISED, "resource", 1, json!({}), true)
        .await;
    catalog.pin(&db, &table, character, REVISED, 1).await;
    let [first, second, revised] = [(); 3].map(|_| Uuid::new_v4());
    let grants =
        [FIRST, SECOND].map(|entry| json!({"benefit":{"kind":"entry","entry":reference(entry,2)}}));
    let definitions = [POOL_A, POOL_B].map(|entry|
        json!({"key":entry,"entry":reference(entry,1),"maximum":6,"recovery":"long-rest","sources":[reference(entry,1)]}));
    let balances = [(POOL_A, first), (POOL_B, second), (REVISED, revised)].map(|(entry, id)|
        json!({"key":entry,"id":id,"kind":"custom","reference":reference(entry,1),"current":0,"maximum":6}));
    sqlx::query(
        "UPDATE grimoria.character_sheets SET evaluation=$2,state=state||$3 WHERE character_id=$1",
    )
    .bind(character)
    .bind(json!({"grants":grants,"stats":{"resources":definitions}}))
    .bind(json!({"level":6,"resources":balances}))
    .execute(&db)
    .await
    .unwrap();

    let path = format!("/characters/{character}/runtime");
    let recover = |view: &Value, feature: &str, expected: Value, confirm: bool| {
        runtime_command(
            view,
            json!({"kind":"recoverWithAbility","source":reference(feature,2),"expectedTurn":expected,"confirmBonusAction":confirm}),
        )
    };
    let view = read(&table, &table.player, &path).await;
    assert_eq!(view["bonusRecoveries"].as_array().unwrap().len(), 2);
    assert_eq!(bonus(&view, FIRST)["expended"], false);
    let unconfirmed = recover(&view, FIRST, Value::Null, false);
    assert_eq!(
        table
            .request(&table.player, Method::POST, &path, Some(&unconfirmed))
            .await
            .0,
        StatusCode::BAD_REQUEST
    );
    let confirmed = recover(&view, FIRST, Value::Null, true);
    let (status, receipt) = table
        .request(&table.player, Method::POST, &path, Some(&confirmed))
        .await;
    assert_eq!(status, StatusCode::OK, "{receipt}");
    assert_eq!(
        table
            .request(&table.player, Method::POST, &path, Some(&confirmed))
            .await,
        (status, receipt)
    );
    let used = read(&table, &table.player, &path).await;
    assert_eq!(bonus(&used, FIRST)["expended"], true);
    assert_eq!(bonus(&used, SECOND)["expended"], false);
    assert_eq!(balance(&used, first), 1);
    assert_eq!(balance(&used, second), 0);
    assert_eq!(
        table
            .request(
                &table.player,
                Method::POST,
                &path,
                Some(&recover(&used, FIRST, Value::Null, true))
            )
            .await
            .0,
        StatusCode::CONFLICT
    );

    let correction = json!({"kind":"rearmRecovery","source":reference(FIRST,2)});
    assert_eq!(
        table
            .request(
                &table.player,
                Method::POST,
                &path,
                Some(&runtime_command(&used, correction.clone()))
            )
            .await
            .0,
        StatusCode::FORBIDDEN
    );
    let dm = read(&table, &table.dm, &path).await;
    let (status, reply) = table
        .request(
            &table.dm,
            Method::POST,
            &path,
            Some(&runtime_command(&dm, correction)),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{reply}");
    let rearmed = read(&table, &table.player, &path).await;
    assert_eq!(bonus(&rearmed, FIRST)["expended"], false);
    assert_eq!(balance(&rearmed, first), 1);

    combat(
        &table,
        "startEncounter",
        json!({"title":"Qualifica sintetica","characters":[character]}),
    )
    .await;
    let fight = read(&table, &table.dm, "/combat").await;
    combat(
        &table,
        "initiative",
        json!({"rowId":fight["active"]["rows"][0]["id"],"total":18}),
    )
    .await;
    combat(&table, "startTurns", json!({})).await;
    let ready = read(&table, &table.player, &path).await;
    let token = bonus(&ready, FIRST)["expectedTurn"].clone();
    assert!(!token.is_null());
    assert_eq!(bonus(&ready, FIRST)["confirmBonusAction"], false);
    let (status, reply) = table
        .request(
            &table.player,
            Method::POST,
            &path,
            Some(&recover(&ready, FIRST, token, false)),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{reply}");
    let in_turn = read(&table, &table.player, &path).await;
    assert_eq!(balance(&in_turn, first), 2);
    assert_eq!(bonus(&in_turn, SECOND)["blockedReason"], "combatTurn");
    assert_eq!(
        table
            .request(
                &table.player,
                Method::POST,
                &path,
                Some(&recover(
                    &in_turn,
                    SECOND,
                    bonus(&in_turn, SECOND)["expectedTurn"].clone(),
                    false
                ))
            )
            .await
            .0,
        StatusCode::CONFLICT
    );
    assert_eq!(
        balance(&read(&table, &table.player, &path).await, second),
        0
    );
    combat(&table, "conclude", json!({})).await;

    for (kind, first_amount, second_amount, revised_amount) in
        [("short", 2, 0, 1), ("long", 6, 6, 6)]
    {
        let declaration = table.declaration(&[character], kind).await;
        let (status, reply) = table
            .request(&table.dm, Method::POST, "/rests", Some(&declaration))
            .await;
        assert_eq!(status, StatusCode::OK, "{reply}");
        let view = read(&table, &table.player, &path).await;
        assert_eq!(bonus(&view, FIRST)["expended"], false);
        assert_eq!(bonus(&view, SECOND)["expended"], false);
        assert_eq!(balance(&view, first), first_amount);
        assert_eq!(balance(&view, second), second_amount);
        assert_eq!(balance(&view, revised), revised_amount);
    }
}
