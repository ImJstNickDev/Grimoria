use super::{
    wild_resurgence::{combat, get, post, runtime_command},
    *,
};

const FEATURE: &str = "feature.testatelier.resonance";
const RESOURCE: &str = "resource.testatelier.spark";

fn reference(entry: &str) -> Value {
    json!({"entryId":entry,"packId":"homebrew.atelier","packVersion":"1.0.0","revision":1})
}

async fn publish(table: &Table) {
    let mut pack: Value = serde_json::from_str(include_str!(
        "../../../../contracts/rules/fixtures/resonance.json"
    ))
    .unwrap();
    pack["manifest"]["id"] = json!("homebrew.atelier");
    let entries = pack["entries"].as_array_mut().unwrap();
    entries.retain(|entry| !matches!(entry["kind"].as_str(), Some("shield" | "rule")));
    let feature = entries.iter_mut().find(|row| row["id"] == FEATURE).unwrap();
    feature["data"].as_object_mut().unwrap().remove("rules");
    feature["data"]["resourceConversions"] = json!({"version":1,"options":[
        {"id":"fill-spark", "spend":{"pool":{"kind":"spellSlot","kindFilter":"standard","level":1},"amount":2},
         "grant":{"pool":{"kind":"acquiredResource","target":RESOURCE},"amount":2,"capacity":"recover"},
         "requires":{"destination":"empty"},"frequency":"onceOnOwnTurn","rest":"beforeRecovery"},
        {"id":"store-slot", "spend":{"pool":{"kind":"acquiredResource","target":RESOURCE},"amount":1},
         "grant":{"pool":{"kind":"spellSlot","kindFilter":"standard","level":1},"amount":1,"capacity":"extraSlot","expires":"whenSpent"},
         "frequency":"oncePerLongRest","rest":"unavailable"}
    ]});
    let class = entries
        .iter_mut()
        .find(|row| row["id"] == "class.testatelier.artisan")
        .unwrap();
    class["data"]["spellcasting"] = json!({"ability":"int",
        "slots":[{"level":1,"progression":{"target":"progression.testatelier.slots"}}]});
    let mut witness = class.clone();
    witness["id"] = json!("class.testatelier.witness");
    witness["data"]["levels"] = json!([{"level":1}]);
    entries.push(witness);
    let entry = |id, kind, data| {
        json!({"id":id,"kind":kind,"source":"testatelier","revision":1,
        "visibility":"public","translations":{"en":{"name":id,"description":"Synthetic conversion fixture."}},"data":data,"relations":[]})
    };
    entries.push(entry(
        "resource.testatelier.slots",
        "resource",
        json!({"recovery":"long-rest","restRecovery":"full"}),
    ));
    entries.push(entry("progression.testatelier.slots","progression",json!({"resource":{"target":"resource.testatelier.slots"},"levels":[{"level":1,"maximum":3}]})));
    let mut drafts = Vec::new();
    for entry in entries.iter() {
        let saved = post(
            table,
            &table.dm,
            "/catalog/drafts",
            &json!({"entry":entry}),
            201,
        )
        .await;
        drafts.push(json!({"id":saved["id"],"version":saved["version"]}));
    }
    let release = post(
        table,
        &table.dm,
        "/catalog/publish",
        &json!({"drafts":drafts,"scope":"campaign","manifest":pack["manifest"]}),
        200,
    )
    .await;
    table
        .activate_releases(&[serde_json::from_value(release["releaseId"].clone()).unwrap()])
        .await;
}

async fn character(table: &Table, actor: &Actor, class: &str) -> Uuid {
    let draft = post(
        table,
        actor,
        "/builder/drafts",
        &json!({"name":"Artigiano","mode":"guided"}),
        201,
    )
    .await;
    let path = format!("/builder/drafts/{}", draft["id"].as_str().unwrap());
    let build = json!({"species":reference("species.testatelier.wayfarer"),"background":reference("background.testatelier.apprentice"),
        "classes":[reference(class)],"abilities":{"method":"standard-array","scores":{"str":10,"dex":14,"con":13,"int":15,"wis":12,"cha":8}}});
    let (status, saved) = table
        .request(
            actor,
            Method::PUT,
            &path,
            Some(&json!({"revision":draft["revision"],"name":"Artigiano","build":build})),
        )
        .await;
    assert_eq!(status, 200, "{saved}");
    assert_eq!(saved["evaluation"]["complete"], true, "{saved}");
    let sheet = post(
        table,
        actor,
        &format!("{path}/activate"),
        &json!({"revision":saved["revision"]}),
        201,
    )
    .await;
    serde_json::from_value(sheet["id"].clone()).unwrap()
}

fn option<'a>(view: &'a Value, id: &str) -> Option<&'a Value> {
    view["conversions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["optionId"] == id)
}

fn request(option: &Value) -> Value {
    let mut body = json!({"source":option["source"],"optionId":option["optionId"],
        "fromResourceId":option["fromResourceId"],"toResourceId":option["toResourceId"]});
    if let Some(turn) = option.get("expectedTurn") {
        body["expectedTurn"] = turn.clone();
    }
    body
}

fn pool<'a>(view: &'a Value, id: &Value) -> &'a Value {
    view["resources"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| &row["id"] == id)
        .unwrap()
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn acquired_homebrew_conversions_share_selected_capacity_turn_and_rest_cadence(db: PgPool) {
    let mut table = Table::new(&db).await;
    publish(&table).await;
    let artisan = character(&table, &table.player, "class.testatelier.artisan").await;
    let witness = character(&table, &table.other, "class.testatelier.witness").await;
    let runtime = format!("/characters/{artisan}/runtime");
    let rests = format!("/characters/{artisan}/rests");
    let initial = get(&table, &table.player, &runtime).await;
    let inverse = option(&initial, "store-slot").unwrap();
    let spark = &inverse["fromResourceId"];
    let slot = &inverse["toResourceId"];
    assert_eq!(inverse["source"], reference(FEATURE));
    assert_eq!(pool(&initial, slot)["current"], 3);
    assert_eq!(pool(&initial, spark)["current"], 2);
    assert!(option(&initial, "fill-spark").is_none());
    let witness_runtime = format!("/characters/{witness}/runtime");
    let unacquired = get(&table, &table.other, &witness_runtime).await;
    assert!(unacquired["conversions"].as_array().unwrap().is_empty());
    let convert = |conversion| json!({"kind":"convertResources","conversion":conversion});
    let original = request(inverse);
    post(
        &table,
        &table.other,
        &witness_runtime,
        &runtime_command(&unacquired, convert(original.clone())),
        409,
    )
    .await;
    post(
        &table,
        &table.other,
        &runtime,
        &runtime_command(&initial, convert(original.clone())),
        404,
    )
    .await;
    let mut forged = original.clone();
    forged["toResourceId"] = spark.clone();
    post(
        &table,
        &table.player,
        &runtime,
        &runtime_command(&initial, convert(forged)),
        409,
    )
    .await;
    let mut wrong_printing = original.clone();
    wrong_printing["source"]["revision"] = json!(2);
    post(
        &table,
        &table.player,
        &runtime,
        &runtime_command(&initial, convert(wrong_printing)),
        409,
    )
    .await;
    let once = runtime_command(&initial, convert(original.clone()));
    let receipt = post(&table, &table.player, &runtime, &once, 200).await;
    table.app = Table::router(&db, &table.web);
    assert_eq!(
        post(&table, &table.player, &runtime, &once, 200).await,
        receipt
    );
    let balanced = get(&table, &table.player, &runtime).await;
    assert_eq!(pool(&balanced, slot)["current"], 4);
    assert_eq!(pool(&balanced, slot)["maximum"], 4);
    assert_eq!(pool(&balanced, spark)["current"], 1);
    assert!(option(&balanced, "store-slot").is_none());
    post(
        &table,
        &table.player,
        &runtime,
        &runtime_command(&balanced, convert(original.clone())),
        409,
    )
    .await;
    let spend = |amount| json!({"kind":"spendResource","resourceId":spark,"amount":amount});
    post(
        &table,
        &table.player,
        &runtime,
        &runtime_command(&balanced, spend(1)),
        200,
    )
    .await;
    let physical = get(&table, &table.player, &runtime).await;
    let offer = option(&physical, "fill-spark").unwrap();
    assert_eq!(offer["requiresTurnAttestation"], true);
    assert_eq!(
        offer["amounts"],
        json!({"spend":2,"grant":2,"increasesCapacity":false})
    );
    post(
        &table,
        &table.player,
        &runtime,
        &runtime_command(&physical, convert(request(offer))),
        400,
    )
    .await;

    combat(
        &table,
        &table.dm,
        "startEncounter",
        json!({"title":"Artigiani","mode":"hidden","characters":[artisan,witness]}),
    )
    .await;
    let combat_view = get(&table, &table.dm, "/combat").await;
    for row in combat_view["active"]["participants"].as_array().unwrap() {
        let total = if row["characterId"] == json!(artisan) {
            20
        } else {
            10
        };
        combat(
            &table,
            &table.dm,
            "initiative",
            json!({"rowId":row["rowId"],"total":total}),
        )
        .await;
    }
    combat(&table, &table.dm, "startTurns", json!({})).await;
    let acting = get(&table, &table.player, &runtime).await;
    let observed = request(option(&acting, "fill-spark").unwrap());
    assert!(observed["expectedTurn"].is_object());
    let mut omit = observed.clone();
    omit.as_object_mut().unwrap().remove("expectedTurn");
    omit["confirmTurn"] = json!(true);
    post(
        &table,
        &table.player,
        &runtime,
        &runtime_command(&acting, convert(omit)),
        409,
    )
    .await;
    post(
        &table,
        &table.player,
        &runtime,
        &runtime_command(&acting, convert(observed.clone())),
        200,
    )
    .await;
    let filled = get(&table, &table.player, &runtime).await;
    assert_eq!(pool(&filled, slot)["current"], 2);
    assert_eq!(pool(&filled, spark)["current"], 2);
    post(
        &table,
        &table.player,
        &runtime,
        &runtime_command(&filled, spend(2)),
        200,
    )
    .await;

    let short = table.declaration(&[artisan], "short").await;
    let rest = post(&table, &table.dm, "/rests", &short, 200).await;
    let path = format!("{rests}/{}/choices", rest["restId"].as_str().unwrap());
    let same_turn = get(&table, &table.player, &rests).await;
    let choice = &same_turn["pending"][0]["choices"][0];
    assert_eq!(choice["choice"]["kind"], "convertResources");
    assert_eq!(choice["canResolve"], false);
    assert_eq!(choice["canSkip"], true);
    let reserved = get(&table, &table.player, &runtime).await;
    let held = post(
        &table,
        &table.player,
        &runtime,
        &runtime_command(&reserved, convert(observed)),
        409,
    )
    .await;
    assert!(
        held["error"]["message"]
            .as_str()
            .unwrap()
            .contains("scelta del riposo")
    );
    combat(&table, &table.dm, "nextTurn", json!({})).await;
    combat(&table, &table.dm, "nextTurn", json!({})).await;
    let ready = get(&table, &table.player, &rests).await;
    let choice = &ready["pending"][0]["choices"][0];
    assert_eq!(choice["canResolve"], true);
    let resolve = resolution(
        &ready,
        choice,
        convert(request(&choice["choice"]["conversions"][0])),
    );
    let done = post(&table, &table.player, &path, &resolve, 200).await;
    assert_eq!(
        post(&table, &table.player, &path, &resolve, 200).await,
        done
    );
    let spent = get(&table, &table.player, &runtime).await;
    assert_eq!(pool(&spent, spark)["current"], 2);
    assert_eq!(pool(&spent, slot)["current"], 0);
    assert!(option(&spent, "store-slot").is_none());
    combat(&table, &table.dm, "conclude", json!({})).await;
    let long = table.declaration(&[artisan], "long").await;
    post(&table, &table.dm, "/rests", &long, 200).await;
    let renewed = get(&table, &table.player, &runtime).await;
    assert_eq!(pool(&renewed, slot)["current"], 3);
    assert_eq!(pool(&renewed, slot)["maximum"], 3);
    assert!(option(&renewed, "store-slot").is_some());
}
