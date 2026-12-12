use super::{qualified::Catalog, *};

const FEATURE: &str = "feature.phb-2024.classfeature-druid-xphb-5-wild-resurgence";
const SHAPE: &str = "resource.phb-2024.druid-wild-shape-1-1";

pub(super) async fn get(table: &Table, actor: &Actor, path: &str) -> Value {
    let (status, view) = table.request(actor, Method::GET, path, None).await;
    assert_eq!(status, 200, "{path}: {view}");
    view
}

pub(super) async fn post(
    table: &Table,
    actor: &Actor,
    path: &str,
    body: &Value,
    expected: u16,
) -> Value {
    let (status, result) = table.request(actor, Method::POST, path, Some(body)).await;
    assert_eq!(status, expected, "{path}: {result}");
    result
}

pub(super) async fn combat(table: &Table, actor: &Actor, kind: &str, payload: Value) {
    let view = get(table, actor, "/combat").await;
    post(table, actor, "/combat/commands", &json!({
        "protocolVersion":1, "commandId":Uuid::new_v4(), "expectedSessionId":view["sessionId"],
        "expectedMembershipEpoch":view["membershipEpoch"], "encounterId":view["active"]["id"],
        "expectedRevision":view["active"]["revision"].as_i64().unwrap_or(0), "kind":kind, "payload":payload,
    }), 200).await;
}

pub(super) fn runtime_command(view: &Value, operation: Value) -> Value {
    json!({
        "protocolVersion":1, "commandId":Uuid::new_v4(), "expectedSessionId":view["sessionId"],
        "expectedMembershipEpoch":view["membershipEpoch"], "expectedRevision":view["revision"], "operation":operation,
    })
}

fn offer(view: &Value) -> &Value {
    view["conversions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|conversion| conversion["id"] == "slotToWildShape")
        .unwrap_or(&Value::Null)
}

fn current(view: &Value, id: Uuid) -> u64 {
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
async fn wild_resurgence_shares_one_observed_visit_between_runtime_and_rest(db: PgPool) {
    let mut table = Table::new(&db).await;
    let druid = table.character(&db, &table.player, 24).await;
    let other = table.character(&db, &table.other, 24).await;
    let helper = actor(&db).await;
    sqlx::query(
        "INSERT INTO grimoria.memberships (campaign_id, account_id, role) VALUES ($1,$2,'dm')",
    )
    .bind(table.campaign)
    .bind(helper.id)
    .execute(&db)
    .await
    .unwrap();
    let catalog = Catalog::install(&db, &table).await;
    for (entry, kind, revision) in [(FEATURE, "feature", 3), (SHAPE, "resource", 1)] {
        catalog
            .entry(&db, entry, kind, revision, json!({}), true)
            .await;
        catalog.pin(&db, &table, druid, entry, revision).await;
    }
    let slot = Uuid::new_v4();
    let shape = Uuid::new_v4();
    let reference = |entry, revision| json!({"entryId":entry,"revision":revision,"packId":"official.phb-2024","packVersion":"1.3.0"});
    sqlx::query("UPDATE grimoria.character_sheets SET state=state || $2, evaluation=$3 WHERE character_id=$1")
        .bind(druid).bind(json!({"resources":[
            {"id":shape,"key":SHAPE,"kind":"custom","current":0,"maximum":2,"reference":reference(SHAPE,1)},
            {"id":slot,"kind":"spellSlot","slotLevel":1,"current":4,"maximum":4},
        ]})).bind(json!({"grants":[{"benefit":{"kind":"entry","entry":reference(FEATURE,3)}}]}))
        .execute(&db).await.unwrap();
    let runtime = format!("/characters/{druid}/runtime");
    let rests = format!("/characters/{druid}/rests");
    let convert = |turn: &Value| json!({"kind":"convert","conversionId":"slotToWildShape","fromResourceId":slot,"expectedTurn":turn});
    let legacy = json!({"kind":"convert","conversionId":"slotToWildShape","fromResourceId":slot,"confirmTurn":true});
    let spend = |amount| json!({"kind":"spendResource","resourceId":shape,"amount":amount});

    combat(
        &table,
        &table.dm,
        "startEncounter",
        json!({"title":"Iniziativa osservata","mode":"hidden","characters":[druid,other]}),
    )
    .await;
    let preparation = get(&table, &table.player, &runtime).await;
    assert_eq!(offer(&preparation)["fromResourceId"], json!(slot));
    assert!(offer(&preparation).get("expectedTurn").is_none());
    post(
        &table,
        &table.player,
        &runtime,
        &runtime_command(&preparation, convert(&Value::Null)),
        400,
    )
    .await;
    let view = get(&table, &table.dm, "/combat").await;
    for participant in view["active"]["participants"].as_array().unwrap() {
        let total = if participant["characterId"] == json!(druid) {
            20
        } else {
            10
        };
        combat(
            &table,
            &table.dm,
            "initiative",
            json!({"rowId":participant["rowId"],"total":total}),
        )
        .await;
    }
    combat(&table, &helper, "startTurns", json!({})).await;
    let own = get(&table, &table.player, &runtime).await;
    let turn = offer(&own)["expectedTurn"].clone();
    assert_eq!(offer(&own)["source"], reference(FEATURE, 3));
    assert!(turn.is_object());
    let dm_view = get(&table, &helper, &runtime).await;
    assert_eq!(offer(&dm_view)["expectedTurn"], turn);
    post(
        &table,
        &helper,
        &runtime,
        &runtime_command(&dm_view, legacy.clone()),
        409,
    )
    .await;
    post(
        &table,
        &table.player,
        &runtime,
        &runtime_command(&own, legacy.clone()),
        409,
    )
    .await;
    let fight_before = get(&table, &table.dm, "/combat").await;
    let first = runtime_command(&dm_view, convert(&turn));
    let committed = post(&table, &helper, &runtime, &first, 200).await;
    table.app = Table::router(&db, &table.web);
    assert_eq!(
        post(&table, &helper, &runtime, &first, 200).await,
        committed
    );
    let fight_after = get(&table, &table.dm, "/combat").await;
    let economy = |view: &Value| {
        view["active"]["participants"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["characterId"] == json!(druid))
            .unwrap()["economy"]
            .clone()
    };
    assert!(economy(&fight_before).is_object());
    assert_eq!(economy(&fight_before), economy(&fight_after));
    assert_eq!(
        fight_before["active"]["revision"],
        fight_after["active"]["revision"]
    );
    let conversion_events = fight_after["active"]["log"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|row| row["kind"] == "character.resource_converted")
        .map(|row| &row["id"])
        .collect::<Vec<_>>();
    assert_eq!(conversion_events, vec![&committed["eventId"]]);
    let restored = get(&table, &table.player, &runtime).await;
    assert_eq!(
        (current(&restored, slot), current(&restored, shape)),
        (3, 1)
    );
    post(
        &table,
        &table.player,
        &runtime,
        &runtime_command(&restored, spend(1)),
        200,
    )
    .await;
    let depleted = get(&table, &table.player, &runtime).await;
    assert!(offer(&depleted).is_null());
    post(
        &table,
        &table.player,
        &runtime,
        &runtime_command(&depleted, convert(&turn)),
        409,
    )
    .await;

    let declaration = table.declaration(&[druid], "short").await;
    let rest = post(&table, &table.dm, "/rests", &declaration, 200).await;
    let choice_path = format!("{rests}/{}/choices", rest["restId"].as_str().unwrap());
    let pending = get(&table, &table.player, &rests).await;
    let choice = &pending["pending"][0]["choices"][0];
    assert_eq!(choice["choice"]["kind"], "convertWildShape");
    assert_eq!(choice["canResolve"], false);
    assert_eq!(choice["canSkip"], true);
    let rest_convert = |turn: &Value| json!({"kind":"convertWildShape","conversionId":"slotToWildShape","fromResourceId":slot,"expectedTurn":turn});
    post(
        &table,
        &table.player,
        &choice_path,
        &resolution(&pending, choice, rest_convert(&turn)),
        409,
    )
    .await;
    let reserved = get(&table, &table.player, &runtime).await;
    let reject = post(
        &table,
        &table.player,
        &runtime,
        &runtime_command(&reserved, convert(&turn)),
        409,
    )
    .await;
    assert!(
        reject["error"]["message"]
            .as_str()
            .unwrap()
            .contains("sezione del riposo")
    );

    for step in ["nextTurn", "previousTurn", "nextTurn"] {
        combat(&table, &helper, step, json!({})).await;
        let blocked = get(&table, &table.player, &rests).await;
        assert_eq!(blocked["pending"][0]["choices"][0]["canResolve"], false);
        assert!(offer(&get(&table, &table.player, &runtime).await).is_null());
    }
    assert_eq!(
        post(&table, &helper, &runtime, &first, 200).await,
        committed
    );
    combat(&table, &helper, "nextTurn", json!({})).await;
    let reopened = get(&table, &table.player, &rests).await;
    let choice = &reopened["pending"][0]["choices"][0];
    let next = &choice["choice"]["conversions"][0]["expectedTurn"];
    assert_eq!(choice["canResolve"], true);
    assert!(next.is_object());
    assert_ne!(*next, turn);
    post(
        &table,
        &table.player,
        &choice_path,
        &resolution(&reopened, choice, rest_convert(&turn)),
        409,
    )
    .await;
    let command = resolution(&reopened, choice, rest_convert(next));
    post(&table, &helper, &choice_path, &command, 403).await;
    let resolved = post(&table, &table.player, &choice_path, &command, 200).await;
    assert_eq!(
        post(&table, &table.player, &choice_path, &command, 200).await,
        resolved
    );
    let after_rest = get(&table, &table.player, &runtime).await;
    assert_eq!(current(&after_rest, slot), 2);
    let available = current(&after_rest, shape);
    assert!(available > 0);
    post(
        &table,
        &table.player,
        &runtime,
        &runtime_command(&after_rest, spend(available)),
        200,
    )
    .await;
    let spent = get(&table, &table.player, &runtime).await;
    assert!(offer(&spent).is_null());
    post(
        &table,
        &table.player,
        &runtime,
        &runtime_command(&spent, convert(next)),
        409,
    )
    .await;
    assert_eq!(
        current(&get(&table, &table.player, &runtime).await, slot),
        2
    );

    combat(&table, &helper, "nextTurn", json!({})).await;
    combat(
        &table,
        &helper,
        "remove",
        json!({"participantId":next["participantId"]}),
    )
    .await;
    let suspended = get(&table, &table.player, &runtime).await;
    assert!(offer(&suspended).is_null());
    post(
        &table,
        &table.player,
        &runtime,
        &runtime_command(&suspended, legacy.clone()),
        409,
    )
    .await;
    combat(&table, &helper, "reinforce", json!({"characters":[druid]})).await;
    let returning = get(&table, &table.player, &runtime).await;
    assert!(offer(&returning).is_null());
    post(
        &table,
        &table.player,
        &runtime,
        &runtime_command(&returning, legacy.clone()),
        409,
    )
    .await;
    combat(&table, &helper, "conclude", json!({})).await;
    let physical = get(&table, &table.player, &runtime).await;
    assert!(offer(&physical).get("expectedTurn").is_none());
    post(
        &table,
        &table.player,
        &runtime,
        &runtime_command(&physical, convert(next)),
        409,
    )
    .await;
    post(
        &table,
        &table.player,
        &runtime,
        &runtime_command(&physical, legacy),
        200,
    )
    .await;
    assert_eq!(
        current(&get(&table, &table.player, &runtime).await, slot),
        1
    );
}
