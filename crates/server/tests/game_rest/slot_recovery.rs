use super::{
    qualified::{Catalog, reference},
    *,
};

const CLASS_A: &str = "class.phb-2024.fixture-study";
const CLASS_B: &str = "class.phb-2024.fixture-meditation";
const CLASS_PACT: &str = "class.phb-2024.fixture-pact";
const DAILY: &str = "feature.phb-2024.fixture-daily-recovery";
const LONG: &str = "feature.phb-2024.fixture-rest-recovery";
const UNACQUIRED: &str = "feature.phb-2024.fixture-unacquired-recovery";

async fn install(db: &PgPool, table: &Table) -> Catalog {
    let catalog = Catalog::install(db, table).await;
    for class in [CLASS_A, CLASS_B, CLASS_PACT] {
        catalog.entry(db, class, "class", 1, json!({}), true).await;
    }
    for (feature, class, cadence, study) in [
        (DAILY, CLASS_A, "gameDay", Some("studiedSpellbook")),
        (LONG, CLASS_B, "longRest", None),
        (UNACQUIRED, CLASS_B, "longRest", None),
    ] {
        let mut data = json!({"slotRecovery":{
            "version":1,"class":{"target":class},"maxSlotLevel":5,"cadence":cadence
        }});
        if let Some(study) = study {
            data["slotRecovery"]["attestation"] = json!(study);
        }
        catalog.entry(db, feature, "feature", 2, data, true).await;
        sqlx::query(
            "INSERT INTO grimoria.catalog_relations
             VALUES ($1,$2,'/slotRecovery/class/target',$1,$3)",
        )
        .bind(catalog.release)
        .bind(feature)
        .bind(class)
        .execute(db)
        .await
        .unwrap();
    }
    catalog
}

async fn configure(
    db: &PgPool,
    table: &Table,
    catalog: &Catalog,
    character: Uuid,
    levels: [(usize, &str); 3],
    features: &[&str],
) -> [Uuid; 5] {
    for class in [CLASS_A, CLASS_B, CLASS_PACT] {
        catalog.pin(db, table, character, class, 1).await;
    }
    for feature in [DAILY, LONG, UNACQUIRED] {
        catalog.pin(db, table, character, feature, 2).await;
    }
    let classes: Vec<_> = levels
        .into_iter()
        .flat_map(|(level, class)| std::iter::repeat_n(reference(class, 1), level))
        .collect();
    let grants: Vec<_> = features
        .iter()
        .map(|source| json!({"benefit":{"kind":"entry","entry":reference(source,2)}}))
        .collect();
    let slots = [1, 2, 5, 6, 2].map(|_| Uuid::new_v4());
    let resources = [(1, 3), (2, 2), (5, 1), (6, 1), (2, 2)]
        .into_iter()
        .enumerate()
        .map(|(index, (level, maximum))| {
            json!({
                "kind":if index == 4 {"pactSlot"} else {"spellSlot"},
                "id":slots[index],"current":0,"maximum":maximum,"slotLevel":level,
            })
        })
        .collect::<Vec<_>>();
    sqlx::query(
        "UPDATE grimoria.character_sheets
        SET mode='guided', build=$2, evaluation=$3, state=state || $4 WHERE character_id=$1",
    )
    .bind(character)
    .bind(json!({"classes":classes}))
    .bind(json!({"grants":grants}))
    .bind(json!({"level":classes.len(),"resources":resources}))
    .execute(db)
    .await
    .unwrap();
    slots
}

async fn spend(db: &PgPool, character: Uuid) {
    sqlx::query("UPDATE grimoria.character_sheets SET state=jsonb_set(state,'{resources}',
        (SELECT jsonb_agg(r || '{\"current\":0}'::jsonb) FROM jsonb_array_elements(state->'resources') r))
        WHERE character_id=$1")
        .bind(character).execute(db).await.unwrap();
}

async fn declare(table: &Table, characters: &[Uuid], kind: &str, new_day: bool) -> (Value, Value) {
    let mut command = table.declaration(characters, kind).await;
    if new_day {
        command["participants"][0]["newGameDay"] = json!(true);
    }
    let (status, reply) = table
        .request(&table.dm, Method::POST, "/rests", Some(&command))
        .await;
    assert_eq!(status, StatusCode::OK, "{reply}");
    (command, reply)
}

async fn view(table: &Table, owner: &Actor, character: Uuid) -> Value {
    let (status, value) = table
        .request(
            owner,
            Method::GET,
            &format!("/characters/{character}/rests"),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{value}");
    value
}

fn choice<'a>(view: &'a Value, source: &str) -> Option<&'a Value> {
    view["pending"][0]["choices"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["choice"]["plan"]["source"]["entryId"] == source)
}

async fn resolve(
    table: &Table,
    owner: &Actor,
    character: Uuid,
    view: &Value,
    feature: &str,
    selection: Value,
) -> (StatusCode, Value, Value) {
    let command = resolution(view, choice(view, feature).unwrap(), selection);
    let path = choice_path(character, view);
    let (status, response) = table
        .request(owner, Method::POST, &path, Some(&command))
        .await;
    (status, response, command)
}

fn choice_path(character: Uuid, view: &Value) -> String {
    format!(
        "/characters/{character}/rests/{}/choices",
        view["pending"][0]["restId"].as_str().unwrap()
    )
}

fn recover(allocations: &[(Uuid, u32)], confirmed: bool) -> Value {
    let allocations: Vec<_> = allocations
        .iter()
        .map(|(slot, amount)| json!({"resourceId":slot,"amount":amount}))
        .collect();
    json!({"kind":"recoverSpellSlots","allocations":allocations,"confirmed":confirmed})
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn acquired_slot_recovery_respects_each_class_budget_cadence_and_retry(db: PgPool) {
    let table = Table::new(&db).await;
    let first = table.character(&db, &table.player, 24).await;
    let second = table.character(&db, &table.other, 24).await;
    let catalog = install(&db, &table).await;
    let [one, two, _, _, pact] = configure(
        &db,
        &table,
        &catalog,
        first,
        [(3, CLASS_A), (5, CLASS_B), (3, CLASS_PACT)],
        &[DAILY, LONG],
    )
    .await;
    let [second_one, _, second_five, second_six, _] = configure(
        &db,
        &table,
        &catalog,
        second,
        [(0, CLASS_A), (11, CLASS_B), (3, CLASS_PACT)],
        &[LONG],
    )
    .await;
    declare(&table, &[first, second], "short", false).await;

    let first_view = view(&table, &table.player, first).await;
    assert_eq!(
        choice(&first_view, DAILY).unwrap()["choice"]["plan"]["budget"],
        2
    );
    assert_eq!(
        choice(&first_view, LONG).unwrap()["choice"]["plan"]["budget"],
        3
    );
    assert!(choice(&first_view, UNACQUIRED).is_none());
    assert!(
        first_view["pending"][0]["changes"]["after"]["resources"]
            .as_array()
            .unwrap()
            .iter()
            .any(|pool| pool["resourceId"] == pact.to_string() && pool["current"] == 2)
    );
    let path = choice_path(first, &first_view);
    assert_eq!(
        table
            .request(
                &table.other,
                Method::GET,
                &format!("/characters/{first}/rests"),
                None
            )
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    for invalid in [
        recover(&[(two, 1)], false),
        recover(&[(pact, 1)], true),
        recover(&[(one, 1), (two, 1)], true),
        recover(&[(one, 1), (one, 1)], true),
    ] {
        let (status, reply, _) =
            resolve(&table, &table.player, first, &first_view, DAILY, invalid).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{reply}");
    }
    let (status, receipt, command) = resolve(
        &table,
        &table.player,
        first,
        &first_view,
        DAILY,
        recover(&[(two, 1)], true),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{receipt}");
    assert_eq!(
        table
            .request(&table.player, Method::POST, &path, Some(&command))
            .await,
        (status, receipt)
    );
    let after_daily = view(&table, &table.player, first).await;
    let plan = &choice(&after_daily, LONG).unwrap()["choice"]["plan"];
    assert_eq!(plan["slots"][1]["recoverable"], 1);
    let (status, reply, _) = resolve(
        &table,
        &table.player,
        first,
        &after_daily,
        LONG,
        recover(&[(one, 1), (two, 1)], false),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{reply}");

    let second_view = view(&table, &table.other, second).await;
    let plan = &choice(&second_view, LONG).unwrap()["choice"]["plan"];
    assert_eq!(plan["budget"], 6);
    assert!(
        plan["slots"]
            .as_array()
            .unwrap()
            .iter()
            .all(|slot| slot["level"].as_u64().unwrap() < 6)
    );
    let (status, reply, _) = resolve(
        &table,
        &table.other,
        second,
        &second_view,
        LONG,
        recover(&[(second_six, 1)], false),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{reply}");
    let (status, reply, _) = resolve(
        &table,
        &table.other,
        second,
        &second_view,
        LONG,
        recover(&[(second_five, 1), (second_one, 1)], false),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{reply}");

    declare(&table, &[first], "short", false).await;
    let first_view = view(&table, &table.player, first).await;
    assert!(choice(&first_view, DAILY).is_none());
    assert!(choice(&first_view, LONG).is_none());
    let roster = table
        .request(&table.dm, Method::GET, "/rests", None)
        .await
        .1;
    let first_row = roster["participants"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["characterId"] == first.to_string())
        .unwrap();
    assert_eq!(first_row["dailySlotRecoveryUsed"], true);

    declare(&table, &[first], "long", false).await;
    spend(&db, first).await;
    declare(&table, &[first], "short", false).await;
    let first_view = view(&table, &table.player, first).await;
    assert!(choice(&first_view, DAILY).is_none());
    let (status, reply, _) = resolve(
        &table,
        &table.player,
        first,
        &first_view,
        LONG,
        json!({"kind":"skip"}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{reply}");

    let (declaration, receipt) = declare(&table, &[first], "short", true).await;
    let first_view = view(&table, &table.player, first).await;
    assert!(choice(&first_view, LONG).is_some());
    let (status, reply, _) = resolve(
        &table,
        &table.player,
        first,
        &first_view,
        DAILY,
        recover(&[(one, 1)], true),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{reply}");
    assert_eq!(
        table
            .request(&table.dm, Method::POST, "/rests", Some(&declaration))
            .await,
        (StatusCode::OK, receipt)
    );
    let first_view = view(&table, &table.player, first).await;
    let (status, reply, _) = resolve(
        &table,
        &table.player,
        first,
        &first_view,
        LONG,
        json!({"kind":"skip"}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{reply}");
    declare(&table, &[first], "short", false).await;
    assert!(choice(&view(&table, &table.player, first).await, DAILY).is_none());
}
