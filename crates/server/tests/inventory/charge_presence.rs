use super::{
    weapon_profiles::{adopt, grant, install, row},
    *,
};

const RING: &str = "magic-item.charge-presence.ring";
const TOKEN: &str = "magic-item.charge-presence.token";

fn reference(entry_id: &str) -> Value {
    json!({"packId":"demo.charge-presence","packVersion":"1.0.0","entryId":entry_id,"revision":1})
}

async fn runtime(table: &Table) -> Value {
    let (status, data) = table
        .request(
            &table.first,
            Method::GET,
            &format!("characters/{}/runtime", table.first.character),
            Value::Null,
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{data}");
    data
}

fn charge_pool<'a>(view: &'a Value, item: &Value) -> Option<&'a Value> {
    let key = format!("item-charge.{}", item.as_str().unwrap());
    view["resources"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["key"] == key)
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn wearing_and_attunement_gate_charges_in_inventory_and_resources(db: PgPool) {
    let table = Table::new(db).await;
    let dm = &table.dm;
    let owner = &table.first;
    sqlx::query("UPDATE grimoria.accounts SET role='owner' WHERE id=$1")
        .bind(dm.account)
        .execute(&table.db)
        .await
        .unwrap();
    let pack = json!({
        "manifest":{"schemaVersion":1,"id":"demo.charge-presence","version":"1.0.0","name":"Charge Presence",
            "sources":[{"id":"charge-presence","name":"Charge Presence","family":"test","edition":"system"}],
            "languages":["en"],"dependencies":[]},
        "entries":[
            {"id":RING,"kind":"magic-item","source":"charge-presence","revision":1,"visibility":"public",
                "translations":{"en":{"name":"Charged ring","description":"Synthetic example."}},"relations":[],
                "data":{"attunement":true,"charges":{"maximum":3,"recharge":"dawn",
                    "recoveryRoll":{"count":1,"sides":3,"bonus":0},"spendPresence":"worn"}}},
            {"id":TOKEN,"kind":"magic-item","source":"charge-presence","revision":1,"visibility":"public",
                "translations":{"en":{"name":"Carried token","description":"Synthetic example."}},"relations":[],
                "data":{"charges":{"maximum":3,"recharge":"none"}}}
        ]
    });
    let (status, uploaded) = install(&table, pack).await;
    assert_eq!(status, StatusCode::OK, "{uploaded}");
    adopt(&table, vec![uploaded["releaseId"].clone()]).await;
    let ring = grant(&table, &reference(RING)).await;
    let carried = grant(&table, &reference(TOKEN)).await;
    let equip = |equipped| json!({"kind":"equip","itemId":ring,"equipped":equipped});
    let use_ring = || json!({"kind":"useItem","itemId":ring,"amount":1});
    let view = table.view(owner, owner).await;
    let gear = &row(&view, &ring)["gear"];
    assert_eq!(gear["canEquip"], true);
    assert_eq!(gear["canUse"], false);
    assert_eq!(gear["charges"]["current"], 3);
    assert_eq!(row(&view, &carried)["gear"]["canEquip"], false);
    assert_eq!(row(&view, &carried)["gear"]["canUse"], true);
    table
        .ok(owner, owner, json!({"kind":"useItem","itemId":carried}))
        .await;
    table.ok(owner, owner, equip(true)).await;
    let intent = table.intent(owner, owner, use_ring()).await;
    assert_eq!(
        table.submit(owner, owner, intent, false).await.0,
        StatusCode::CONFLICT
    );
    assert!(charge_pool(&runtime(&table).await, &ring).is_none());

    let (_, rests) = table.request(dm, Method::GET, "rests", Value::Null).await;
    let participant = rests["participants"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["characterId"] == json!(owner.character))
        .unwrap();
    let (status, rest) = table
        .request(
            dm,
            Method::POST,
            "rests",
            json!({"protocolVersion":1,"commandId":Uuid::new_v4(),
                "expectedSessionId":rests["sessionId"],"expectedMembershipEpoch":rests["membershipEpoch"],
                "kind":"short","requirementsConfirmed":true,
                "participants":[{"characterId":owner.character,"expectedRevision":participant["revision"]}]}),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{rest}");
    table
        .ok(
            dm,
            owner,
            json!({"kind":"attune","itemId":ring,"attuned":true,"restId":rest["restId"]}),
        )
        .await;
    table.ok(owner, owner, equip(false)).await;
    let attuned_view = table.view(owner, owner).await;
    assert_eq!(row(&attuned_view, &ring)["gear"]["canUse"], false);
    let intent = table.intent(owner, owner, use_ring()).await;
    assert_eq!(
        table.submit(owner, owner, intent, false).await.0,
        StatusCode::CONFLICT
    );
    let state = runtime(&table).await;
    let pool = charge_pool(&state, &ring).unwrap();
    assert_eq!(pool["current"], 3);
    let spend = json!({"kind":"spendResource","resourceId":pool["id"],"amount":1});
    let path = format!("characters/{}/runtime", owner.character);
    assert_eq!(
        table
            .request(
                owner,
                Method::POST,
                &path,
                Table::from_view(&state, spend.clone())
            )
            .await
            .0,
        StatusCode::CONFLICT
    );
    table.ok(dm, owner, json!({"kind":"correctCharges","itemId":ring,"current":1,"maximum":3,"reason":"Saldo iniziale attestato."})).await;
    table.ok(dm, owner, json!({"kind":"rechargeItem","itemId":ring,"event":"dawn","occurrence":1,"physicalTotal":2})).await;
    let state = runtime(&table).await;
    assert_eq!(charge_pool(&state, &ring).unwrap()["current"], 3);
    table.ok(owner, owner, equip(true)).await;
    let ready = table.view(owner, owner).await;
    assert_eq!(row(&ready, &ring)["gear"]["canUse"], true);
    table.ok(owner, owner, use_ring()).await;
    let state = runtime(&table).await;
    let command = Table::from_view(&state, spend);
    let debited = table
        .request(owner, Method::POST, &path, command.clone())
        .await;
    assert_eq!(debited.0, StatusCode::OK, "{}", debited.1);
    assert_eq!(
        table.request(owner, Method::POST, &path, command).await,
        debited
    );
    assert_eq!(
        charge_pool(&runtime(&table).await, &ring).unwrap()["current"],
        1
    );
}
