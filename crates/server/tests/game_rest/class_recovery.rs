use super::{PgPool, Table, json, qualified};

const BARDIC_INSPIRATION: &str = "feature.phb-2024.classfeature-bard-xphb-1-bardic-inspiration";
const BACKFILL: &str = include_str!("../../../storage/migrations/0035_bardic_inspiration.sql");

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn backfill_preserves_existing_bardic_inspiration_balance(db: PgPool) {
    let table = Table::new(&db).await;
    let acquired = table.character(&db, &table.player, 12).await;
    let unpinned = table.character(&db, &table.other, 12).await;
    let catalog = qualified::Catalog::install(&db, &table).await;
    catalog
        .entry(&db, BARDIC_INSPIRATION, "feature", 3, json!({}), true)
        .await;
    catalog
        .pin(&db, &table, acquired, BARDIC_INSPIRATION, 3)
        .await;

    let source = qualified::reference(BARDIC_INSPIRATION, 3);
    let report =
        |grants| json!({"stats":{"values":{"ability.cha.modifier":{"value":3.0}}},"grants":grants});
    let acquired_report = report(json!([{"benefit":{"kind":"entry","entry":source}}]));
    for (sheet, evaluation) in [
        (acquired, report(json!([]))),
        (unpinned, acquired_report.clone()),
    ] {
        sqlx::query(
            "UPDATE grimoria.character_sheets
                     SET mode = 'guided', evaluation = $1,
                         state = jsonb_set(state, '{resources}', '[]')
                     WHERE character_id = $2",
        )
        .bind(evaluation)
        .bind(sheet)
        .execute(&db)
        .await
        .unwrap();
    }

    let apply = || async {
        sqlx::raw_sql(BACKFILL)
            .execute(&db)
            .await
            .unwrap()
            .rows_affected()
    };
    assert_eq!(apply().await, 0);
    sqlx::query("UPDATE grimoria.character_sheets SET evaluation = $1 WHERE character_id = $2")
        .bind(acquired_report)
        .bind(acquired)
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(apply().await, 1);
    let read = || async {
        sqlx::query_scalar::<_, serde_json::Value>(
            "SELECT state->'resources' FROM grimoria.character_sheets WHERE character_id = $1",
        )
        .bind(acquired)
        .fetch_one(&db)
        .await
        .unwrap()
    };
    let resources = read().await;
    assert_eq!(resources.as_array().unwrap().len(), 1);
    assert_eq!(resources[0]["key"], BARDIC_INSPIRATION);
    assert_eq!(resources[0]["reference"], source);
    assert_eq!(resources[0]["current"], 3);
    assert_eq!(resources[0]["maximum"], 3);
    sqlx::query(
        "UPDATE grimoria.character_sheets
                 SET state = jsonb_set(state, '{resources,0,current}', '1')
                 WHERE character_id = $1",
    )
    .bind(acquired)
    .execute(&db)
    .await
    .unwrap();
    assert_eq!(apply().await, 0);
    let updated = read().await;
    assert_eq!(updated.as_array().unwrap().len(), 1);
    assert_eq!(updated[0]["id"], resources[0]["id"]);
    assert_eq!(updated[0]["current"], 1);
    assert_eq!(updated[0]["maximum"], 3);
}
