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
    catalog
        .entry(db, target, target_kind, 1, json!({}), true)
        .await;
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
