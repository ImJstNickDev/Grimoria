use axum::{
    Router,
    body::{Body, to_bytes},
    http::{Method, Request, StatusCode, header},
};
use serde_json::{Value, json};
use sqlx::{ConnectOptions, PgPool};
use tower::ServiceExt;
use uuid::Uuid;

async fn request(
    app: &Router,
    cookie: &str,
    method: Method,
    path: &str,
    body: Value,
) -> (StatusCode, Value) {
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .method(method)
                .uri(path)
                .header(header::COOKIE, cookie)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(body.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

async fn account(db: &PgPool, role: &str) -> (Uuid, String) {
    let id = Uuid::new_v4();
    let token = format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
    sqlx::query("INSERT INTO grimoria.accounts(id,username,name,role,password_hash) VALUES($1,$2,'Persona sintetica',$3,'placeholder')")
        .bind(id).bind(id.to_string()).bind(role).execute(db).await.unwrap();
    sqlx::query("INSERT INTO grimoria.sessions(token_hash,account_id,expires_at) VALUES(sha256(convert_to($1,'UTF8')),$2,now()+interval '1 hour')")
        .bind(&token).bind(id).execute(db).await.unwrap();
    let cookie = if grimoria_server::platform::secure_cookies() {
        "__Host-grimoria_session"
    } else {
        "grimoria_session"
    };
    (id, format!("{cookie}={token}"))
}

async fn setup(db: &PgPool) -> (Router, Uuid, Uuid, String, String) {
    let url = db.connect_options().to_url_lossy();
    grimoria_storage::migrate(url.as_str()).await.unwrap();
    let (dm, dm_cookie) = account(db, "owner").await;
    let (player, player_cookie) = account(db, "member").await;
    let campaign = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO grimoria.campaigns(id,name,owner_id) VALUES($1,'Tavolo sintetico',$2)",
    )
    .bind(campaign)
    .bind(dm)
    .execute(db)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO grimoria.memberships(campaign_id,account_id,role) VALUES($1,$2,'dm'),($1,$3,'player')",
    )
    .bind(campaign)
    .bind(dm)
    .bind(player)
    .execute(db)
    .await
    .unwrap();
    (
        grimoria_server::platform::router(db.clone()),
        campaign,
        player,
        dm_cookie,
        player_cookie,
    )
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn migration_preview_requires_a_campaign_dm(db: PgPool) {
    let (app, campaign, _, _, player) = setup(&db).await;
    let character = Uuid::new_v4();
    let path = format!("/api/v1/campaigns/{campaign}/characters/{character}/migration/preview");
    let (status, response) = request(
        &app,
        &player,
        Method::POST,
        &path,
        json!({"packId":"fixture.sheet", "fromVersion":"1.0.0", "toVersion":"1.1.0"}),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{response}");
}

const PACK: &str = "fixture.sheet";
const ITEM: &str = "item.migration.chime";
const RETIRED: &str = "item.migration.vial";
const BADGE: &str = "item.migration.badge";
const EMBLEM: &str = "item.migration.emblem";

fn reference(entry: &str, version: &str, revision: i32) -> Value {
    json!({"packId":PACK,"packVersion":version,"entryId":entry,"revision":revision})
}

fn item(id: &str, name: &str, revision: i32) -> Value {
    json!({
        "id":id,"kind":"item","source":"migration","revision":revision,"visibility":"public",
        "translations":{"en":{"name":name,"description":"Synthetic","aliases":[]}},
        "data":{"weightLb":1},"relations":[]
    })
}

async fn install(app: &Router, dm: &str, version: &str, entries: Vec<Value>) -> Value {
    let (status, body) = request(
        app,
        dm,
        Method::POST,
        "/api/v1/admin/catalog/install",
        json!({"manifest":{"schemaVersion":1,"id":PACK,"name":"Synthetic Migration Pack","version":version,
            "sources":[{"id":"migration","name":"Synthetic Archive","edition":"2024","family":"phb"}],
            "languages":["en"],"dependencies":[]},"entries":entries}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    body["releaseId"].clone()
}

async fn set_lock(app: &Router, dm: &str, campaign: &str, ids: Vec<Value>) {
    let (status, body) = request(
        app,
        dm,
        Method::PUT,
        &format!("{campaign}/catalog/lock"),
        json!({"ruleset":"2024","releaseIds":ids}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
}

async fn create_sheet(app: &Router, cookie: &str, campaign: &str) -> Value {
    let (status, draft) = request(
        app,
        cookie,
        Method::POST,
        &format!("{campaign}/builder/drafts"),
        json!({"name":"Aria","mode":"transcription"}),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{draft}");
    let path = format!(
        "{campaign}/builder/drafts/{}",
        draft["id"].as_str().unwrap()
    );
    let (status, saved) = request(
        app,
        cookie,
        Method::PUT,
        &path,
        json!({"revision":draft["revision"],"name":draft["name"],"build":draft["build"],
            "transcription": {
                "level":3,"hitPoints":{"current":12,"maximum":21,"temporary":2},
                "coins":{"gp":47},"resources":[],"effects":[],
                "items":[{"id":Uuid::new_v4(),"name":"Wind Chime","description":"From the bridge",
                    "quantity":2,"reference":reference(ITEM,"1.0.0",1)}],
                "corrections":[{"id":Uuid::new_v4(),"label":"Bonus","value":"+1"}],
                "references":[reference(RETIRED,"1.0.0",1),reference(BADGE,"1.0.0",1)]
            }
        }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    let (status, sheet) = request(
        app,
        cookie,
        Method::POST,
        &format!("{path}/activate"),
        json!({"revision":saved["revision"]}),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{sheet}");
    sheet
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn migration_updates_only_the_selected_sheet_and_preserves_retired_details(db: PgPool) {
    let (app, campaign_id, _, dm, player) = setup(&db).await;
    let (peer_id, peer) = account(&db, "member").await;
    sqlx::query(
        "INSERT INTO grimoria.memberships(campaign_id,account_id,role) VALUES($1,$2,'player')",
    )
    .bind(campaign_id)
    .bind(peer_id)
    .execute(&db)
    .await
    .unwrap();
    let campaign = format!("/api/v1/campaigns/{campaign_id}");
    let badge = item(BADGE, "Copper Badge", 1);
    let mut emblem = item(EMBLEM, "Service Emblem", 1);
    emblem["relations"] = json!([{"kind":"revisionOf","target":BADGE}]);
    let first = install(
        &app,
        &dm,
        "1.0.0",
        vec![
            item(ITEM, "Wind Chime", 1),
            item(RETIRED, "Blue Vial", 1),
            badge.clone(),
        ],
    )
    .await;
    let second = install(
        &app,
        &dm,
        "1.1.0",
        vec![item(ITEM, "Brass Chime", 2), badge.clone(), emblem.clone()],
    )
    .await;
    set_lock(&app, &dm, &campaign, vec![first.clone()]).await;
    let selected = create_sheet(&app, &player, &campaign).await;
    let other = create_sheet(&app, &peer, &campaign).await;
    let (status, diff) = request(
        &app,
        &dm,
        Method::GET,
        &format!(
            "{campaign}/catalog/diff?releaseIds={}",
            second.as_str().unwrap()
        ),
        Value::Null,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{diff}");
    assert_eq!(diff["changed"], json!([ITEM]));
    assert_eq!(diff["removed"], json!([RETIRED]));
    let affected = diff["affected"].as_array().unwrap();
    assert_eq!(affected.len(), 4);
    for sheet in [&selected, &other] {
        let rows: Vec<_> = affected
            .iter()
            .filter(|row| row["characterId"] == sheet["id"])
            .collect();
        assert_eq!(rows.len(), 2);
        for row in rows {
            assert_eq!(row["characterName"], sheet["name"]);
            assert_eq!(
                row["consumer"],
                format!("character:{}", sheet["id"].as_str().unwrap())
            );
        }
    }
    set_lock(&app, &dm, &campaign, vec![second.clone()]).await;
    let character = format!("{campaign}/characters/{}", selected["id"].as_str().unwrap());
    let preview = format!("{character}/migration/preview");
    let apply = format!("{character}/migration/apply");
    let input = json!({"packId":PACK,"fromVersion":"1.0.0","toVersion":"1.1.0"});
    let (status, stale) = request(&app, &dm, Method::POST, &preview, input.clone()).await;
    assert_eq!(status, StatusCode::OK, "{stale}");
    let changes = stale["changes"].as_array().unwrap();
    assert_eq!(changes.len(), 3);
    assert_eq!(changes[0]["from"], reference(BADGE, "1.0.0", 1));
    assert_eq!(changes[0]["to"], reference(EMBLEM, "1.1.0", 1));
    assert_eq!(changes[0]["status"], "replaced");
    assert_eq!(changes[1]["from"], reference(ITEM, "1.0.0", 1));
    assert_eq!(changes[1]["to"], reference(ITEM, "1.1.0", 2));
    assert_eq!(changes[1]["status"], "changed");
    assert_eq!(changes[2]["status"], "retired");
    assert_eq!(changes[2]["to"], Value::Null);

    // Replacing and restoring the lock invalidates previews from its prior revision.
    set_lock(&app, &dm, &campaign, vec![first.clone()]).await;
    set_lock(&app, &dm, &campaign, vec![second.clone()]).await;
    let mut command = input.clone();
    command["expectedSheetRevision"] = stale["sheetRevision"].clone();
    command["expectedLockRevision"] = stale["lockRevision"].clone();
    command["selectedRefs"] = json!([reference(ITEM, "1.0.0", 1)]);
    let (status, body) = request(&app, &dm, Method::POST, &apply, command.clone()).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    let (status, fresh) = request(&app, &dm, Method::POST, &preview, input).await;
    assert_eq!(status, StatusCode::OK, "{fresh}");
    command["expectedLockRevision"] = fresh["lockRevision"].clone();

    let mut invalid = command.clone();
    invalid["selectedRefs"]
        .as_array_mut()
        .unwrap()
        .push(reference(RETIRED, "1.0.0", 1));
    let (status, body) = request(&app, &dm, Method::POST, &apply, invalid).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    let (_, unchanged) = request(
        &app,
        &player,
        Method::GET,
        &format!("{character}/sheet"),
        Value::Null,
    )
    .await;
    assert_eq!(unchanged, selected);

    let (one, two) = tokio::join!(
        request(&app, &dm, Method::POST, &apply, command.clone()),
        request(&app, &dm, Method::POST, &apply, command)
    );
    let (ok, conflict) = if one.0 == StatusCode::OK {
        (one, two)
    } else {
        (two, one)
    };
    assert_eq!(ok.0, StatusCode::OK, "{}", ok.1);
    assert_eq!(conflict.0, StatusCode::CONFLICT, "{}", conflict.1);
    let upgraded = ok.1;
    let mut expected_state = selected["state"].clone();
    expected_state["items"][0]["reference"] = reference(ITEM, "1.1.0", 2);
    assert_eq!(upgraded["state"], expected_state);
    assert_eq!(upgraded["revision"], 2);
    assert_eq!(upgraded["history"].as_array().unwrap().len(), 2);
    assert!(
        upgraded["references"]
            .as_array()
            .unwrap()
            .iter()
            .any(|entry| entry["entryId"] == RETIRED && entry["releaseId"] == first)
    );
    let (status, older) = request(
        &app,
        &peer,
        Method::GET,
        &format!(
            "{campaign}/characters/{}/sheet",
            other["id"].as_str().unwrap()
        ),
        Value::Null,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{older}");
    assert_eq!(older, other);
    let (status, detail) = request(
        &app,
        &player,
        Method::GET,
        &format!(
            "{campaign}/catalog/entries/{RETIRED}?releaseId={}&revision=1",
            first.as_str().unwrap()
        ),
        Value::Null,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    assert_eq!(detail["name"], "Blue Vial");

    let (status, renamed) = request(&app, &dm, Method::POST, &apply, json!({
        "packId":PACK,"fromVersion":"1.0.0","toVersion":"1.1.0",
        "expectedSheetRevision":upgraded["revision"],"expectedLockRevision":fresh["lockRevision"],
        "selectedRefs":[reference(BADGE,"1.0.0",1)]
    })).await;
    assert_eq!(status, StatusCode::OK, "{renamed}");
    assert_eq!(
        renamed["state"]["references"],
        json!([
            reference(RETIRED, "1.0.0", 1),
            reference(EMBLEM, "1.1.0", 1)
        ])
    );

    let third = install(
        &app,
        &dm,
        "1.2.0",
        vec![item(ITEM, "Glass Chime", 3), badge, emblem],
    )
    .await;
    let (status, next_diff) = request(
        &app,
        &dm,
        Method::GET,
        &format!(
            "{campaign}/catalog/diff?releaseIds={}",
            third.as_str().unwrap()
        ),
        Value::Null,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{next_diff}");
    let affected = next_diff["affected"].as_array().unwrap();
    assert_eq!(affected.len(), 2, "{next_diff}");
    assert!(
        affected
            .iter()
            .any(|row| row["characterId"] == upgraded["id"] && row["releaseId"] == second)
    );
    assert!(
        affected
            .iter()
            .any(|row| row["characterId"] == other["id"] && row["releaseId"] == first)
    );
}

const CLASS: &str = "class.migration.ringer";
const BACKGROUND: &str = "background.migration.archivist";
const SPECIES: &str = "species.migration.fogfolk";
const GOLD: &str = "currency.migration.gold";
const COPPER: &str = "currency.migration.copper";

fn guide_entry(id: &str, name: &str, revision: i32, data: Value) -> Value {
    let mut entry = item(id, name, revision);
    entry["kind"] = json!(id.split('.').next().unwrap());
    entry["data"] = data;
    entry
}

fn guided_entries(revision: i32) -> Vec<Value> {
    let bell = if revision == 1 {
        "Bronze Bell"
    } else {
        "Silver Bell"
    };
    vec![
        guide_entry(
            CLASS,
            "Bell Ringer",
            revision,
            json!({
                "hitDie":"d8",
                "levels":[{"level":1,"grants":[
                    {"kind":"entry","entry":{"target":ITEM}},
                    {"kind":"entry","entry":{"target":GOLD},"quantity":1}
                ],"choices":[{"id":"ringing", "min":1, "max":1,
                "options":[{"id":"dawn","choices":[{"id":"tempo","min":1,"max":1,
                    "options":[{"id":"steady","grants":[{"kind":"rule","description":"Steady rhythm."}]}]}]}]
                }]}]
            }),
        ),
        guide_entry(
            SPECIES,
            "Fogfolk",
            revision,
            json!({"size":["medium"],"movement":[{"mode":"walk","feet":30}]}),
        ),
        guide_entry(
            BACKGROUND,
            "Archivist",
            1,
            json!({"originAbilityIncreases":"none"}),
        ),
        guide_entry(
            ITEM,
            bell,
            revision,
            json!({"weightLb":1,"cost":{"amount":2,"currency":{"target":COPPER}}}),
        ),
        guide_entry(GOLD, "Gold coin", 1, json!({"symbol":"gp"})),
        guide_entry(COPPER, "Copper coin", 1, json!({"symbol":"cp"})),
    ]
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn guided_migration_keeps_nested_selections_and_requires_applied_dependencies(db: PgPool) {
    let (app, campaign_id, _, dm, player) = setup(&db).await;
    let campaign = format!("/api/v1/campaigns/{campaign_id}");
    let first = install(&app, &dm, "1.0.0", guided_entries(1)).await;
    let second = install(&app, &dm, "1.1.0", guided_entries(2)).await;
    set_lock(&app, &dm, &campaign, vec![first]).await;
    let (status, draft) = request(
        &app,
        &player,
        Method::POST,
        &format!("{campaign}/builder/drafts"),
        json!({"mode":"guided","name":"Aria"}),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{draft}");
    let draft_path = format!(
        "{campaign}/builder/drafts/{}",
        draft["id"].as_str().unwrap()
    );
    let mut build = json!({
        "species":reference(SPECIES,"1.0.0",1),"background":reference(BACKGROUND,"1.0.0",1),
        "classes":[reference(CLASS,"1.0.0",1)],
        "abilities":{"method":"standard-array","scores":{"str":15,"dex":14,"con":13,"int":12,"wis":10,"cha":8}},
        "purchases":[{"entry":reference(ITEM,"1.0.0",1),"quantity":1}],
        "choices":{}
    });
    let mut revision = draft["revision"].clone();
    for (label, selection) in [("ringing", "dawn"), ("tempo", "steady")] {
        let (status, saved) = request(
            &app,
            &player,
            Method::PUT,
            &draft_path,
            json!({"revision":revision,"name":"Aria","build":build}),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{saved}");
        revision = saved["revision"].clone();
        let group = saved["evaluation"]["choices"]
            .as_array()
            .unwrap()
            .iter()
            .find(|group| group["label"] == label)
            .expect("available choice group");
        build["choices"][group["id"].as_str().unwrap()] = json!([selection]);
    }
    let (status, saved) = request(
        &app,
        &player,
        Method::PUT,
        &draft_path,
        json!({"revision":revision,"name":"Aria","build":build}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(saved["evaluation"]["complete"], true, "{saved}");
    let (status, correction) = request(
        &app,
        &dm,
        Method::POST,
        &format!("{draft_path}/overrides"),
        json!({"revision":saved["revision"],"kind":"armor-class","value":16,"reason":"Correzione del tavolo"}),
    ).await;
    assert_eq!(status, StatusCode::CREATED, "{correction}");
    let (status, sheet) = request(
        &app,
        &player,
        Method::POST,
        &format!("{draft_path}/activate"),
        json!({"revision":correction["revision"]}),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{sheet}");
    assert_eq!(sheet["evaluation"]["shop"]["spentCopper"], 2);
    assert!(
        sheet["evaluation"]["shop"]["currencyReferences"]
            .as_array()
            .unwrap()
            .contains(&reference(COPPER, "1.0.0", 1))
    );
    assert!(
        !sheet["references"]
            .as_array()
            .unwrap()
            .iter()
            .any(|pin| pin["entryId"] == COPPER)
    );
    set_lock(&app, &dm, &campaign, vec![second]).await;
    let character = format!("{campaign}/characters/{}", sheet["id"].as_str().unwrap());
    let (status, reopened) = request(
        &app,
        &player,
        Method::GET,
        &format!("{character}/sheet"),
        Value::Null,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{reopened}");
    assert_eq!(reopened["references"], sheet["references"]);
    assert_eq!(reopened["state"], sheet["state"]);
    assert_eq!(reopened["build"]["choices"], sheet["build"]["choices"]);
    assert_eq!(
        reopened["evaluation"]["retainedChoices"],
        sheet["evaluation"]["retainedChoices"]
    );
    assert!(reopened["evaluation"].get("shop").is_none());
    assert!(
        reopened["history"][0]["details"]
            .get("startingShop")
            .is_none()
    );
    assert!(!reopened.to_string().contains(COPPER));
    let (status, preview) = request(
        &app,
        &dm,
        Method::POST,
        &format!("{character}/migration/preview"),
        json!({"packId":PACK,"fromVersion":"1.0.0","toVersion":"1.1.0"}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{preview}");
    let class_diff = preview["changes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["from"]["entryId"] == CLASS)
        .unwrap();
    assert!(
        class_diff["dependencies"]
            .as_array()
            .unwrap()
            .iter()
            .any(|row| row["from"] == reference(ITEM, "1.0.0", 1)
                && row["to"] == reference(ITEM, "1.1.0", 2)),
        "{class_diff}"
    );
    let apply = format!("{character}/migration/apply");
    let mut command = json!({"packId":PACK,"fromVersion":"1.0.0","toVersion":"1.1.0",
        "expectedSheetRevision":preview["sheetRevision"],"expectedLockRevision":preview["lockRevision"],
        "selectedRefs":[reference(CLASS,"1.0.0",1)]});
    let (status, response) = request(&app, &dm, Method::POST, &apply, command.clone()).await;
    assert_eq!(status, StatusCode::CONFLICT, "{response}");
    let (_, unchanged) = request(
        &app,
        &player,
        Method::GET,
        &format!("{character}/sheet"),
        Value::Null,
    )
    .await;
    assert_eq!(unchanged, reopened);

    command["selectedRefs"] = json!([reference(SPECIES, "1.0.0", 1)]);
    let (status, independent) = request(&app, &dm, Method::POST, &apply, command.clone()).await;
    assert_eq!(status, StatusCode::OK, "{independent}");
    assert_eq!(
        independent["build"]["classes"],
        json!([reference(CLASS, "1.0.0", 1)])
    );
    assert_eq!(independent["build"]["choices"], sheet["build"]["choices"]);
    command["expectedSheetRevision"] = independent["revision"].clone();
    command["selectedRefs"] = json!([
        reference(CLASS, "1.0.0", 1),
        reference(ITEM, "1.0.0", 1),
        reference(GOLD, "1.0.0", 1)
    ]);
    let (status, migrated) = request(&app, &dm, Method::POST, &apply, command).await;
    assert_eq!(status, StatusCode::OK, "{migrated}");
    assert_eq!(
        migrated["build"]["classes"],
        json!([reference(CLASS, "1.1.0", 2)])
    );
    assert_eq!(
        migrated["build"]["background"],
        reference(BACKGROUND, "1.0.0", 1)
    );
    assert_eq!(migrated["evaluation"]["complete"], true);
    assert_eq!(
        migrated["evaluation"]["armorClassPolicy"]["appliedValue"],
        16.0
    );
    assert_eq!(
        migrated["evaluation"]["armorClassPolicy"]["corrected"],
        true
    );
    assert_eq!(
        migrated["evaluation"]["retainedChoices"],
        migrated["build"]["choices"]
    );
    let stored_choices = migrated["build"]["choices"].as_object().unwrap();
    assert_eq!(stored_choices.len(), 2);
    assert!(
        stored_choices
            .keys()
            .all(|id| id.contains("@1.1.0@2") && !id.contains("@1.0.0@1"))
    );
    assert_eq!(
        migrated["state"]["items"][0]["reference"],
        reference(ITEM, "1.1.0", 2)
    );
    assert_eq!(migrated["state"]["items"][0]["name"], "Silver Bell");
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn applied_effect_changes_formula_only_after_an_authorized_sheet_migration(db: PgPool) {
    const SOURCE: &str = "feature.migration.ward";
    let (app, campaign_id, _, dm, player) = setup(&db).await;
    let campaign = format!("/api/v1/campaigns/{campaign_id}");
    let entries = |revision, bonus| {
        vec![
            item(ITEM, "Wind Chime", 1),
            item(RETIRED, "Blue Vial", 1),
            item(BADGE, "Copper Badge", 1),
            guide_entry(
                SOURCE,
                "Ward",
                revision,
                json!({"rules":{"version":1,"trigger":"effectApplied",
          "contributions":[{"stat":"armor.class","operation":"add","value":{"op":"constant","value":bonus}}]}}),
            ),
        ]
    };
    let first = install(&app, &dm, "1.0.0", entries(1, 3)).await;
    let second = install(&app, &dm, "1.1.0", entries(2, 7)).await;
    set_lock(&app, &dm, &campaign, vec![first]).await;
    let sheet = create_sheet(&app, &player, &campaign).await;
    let character = format!("{campaign}/characters/{}", sheet["id"].as_str().unwrap());
    let endpoint = format!("{character}/effects");
    let (status, body) = request(
        &app,
        &dm,
        Method::POST,
        &format!("{campaign}/sessions"),
        json!({}),
    )
    .await;
    assert!(status.is_success(), "{body}");
    let (status, state) = request(&app, &dm, Method::GET, &endpoint, Value::Null).await;
    assert_eq!(status, StatusCode::OK, "{state}");
    let source = reference(SOURCE, "1.0.0", 1);
    let command = json!({"protocolVersion":1,"commandId":Uuid::new_v4(),"expectedRevision":state["revision"],
      "expectedSessionId":state["sessionId"],"expectedMembershipEpoch":state["membershipEpoch"],
      "operation":{"kind":"apply","effect":{"name":"","description":"","reference":source,"concentration":false,"modifiers":[]}}});
    let (status, body) = request(&app, &dm, Method::POST, &endpoint, command).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    set_lock(&app, &dm, &campaign, vec![second]).await;
    let (_, old) = request(&app, &player, Method::GET, &endpoint, Value::Null).await;
    assert_eq!(old["effects"][0]["reference"], source);
    assert_eq!(old["effects"][0]["modifiers"][0]["amount"], 3);
    let mut select = json!({"packId":PACK,"fromVersion":"1.0.0","toVersion":"1.1.0"});
    let (status, preview) = request(
        &app,
        &dm,
        Method::POST,
        &format!("{character}/migration/preview"),
        select.clone(),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{preview}");
    select["expectedSheetRevision"] = preview["sheetRevision"].clone();
    select["expectedLockRevision"] = preview["lockRevision"].clone();
    select["selectedRefs"] = json!([source]);
    let (status, body) = request(
        &app,
        &dm,
        Method::POST,
        &format!("{character}/migration/apply"),
        select,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (_, new) = request(&app, &player, Method::GET, &endpoint, Value::Null).await;
    assert_eq!(new["effects"].as_array().unwrap().len(), 1);
    assert_eq!(new["effects"][0]["id"], old["effects"][0]["id"]);
    assert_eq!(
        new["effects"][0]["reference"],
        reference(SOURCE, "1.1.0", 2)
    );
    assert_eq!(new["effects"][0]["modifiers"][0]["amount"], 7);
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn homebrew_class_acquires_and_activates_a_rule_through_the_guided_builder(db: PgPool) {
    let (app, campaign_id, _, dm, player) = setup(&db).await;
    let campaign = format!("/api/v1/campaigns/{campaign_id}");
    let mut peers = Vec::new();
    for role in ["dm", "player", "player"] {
        let (id, cookie) = account(&db, "member").await;
        sqlx::query(
            "INSERT INTO grimoria.memberships(campaign_id,account_id,role) VALUES($1,$2,$3)",
        )
        .bind(campaign_id)
        .bind(id)
        .bind(role)
        .execute(&db)
        .await
        .unwrap();
        peers.push(cookie);
    }
    let pack = serde_json::from_str(include_str!(
        "../../../contracts/rules/fixtures/resonance.json"
    ))
    .unwrap();
    let (status, installed) = request(
        &app,
        &dm,
        Method::POST,
        "/api/v1/admin/catalog/install",
        pack,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{installed}");
    set_lock(&app, &dm, &campaign, vec![installed["releaseId"].clone()]).await;
    let drafts = format!("{campaign}/builder/drafts");
    let (status, draft) = request(
        &app,
        &player,
        Method::POST,
        &drafts,
        json!({"name":"Aria","mode":"guided"}),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{draft}");
    let path = format!("{drafts}/{}", draft["id"].as_str().unwrap());
    let atelier = |entry: &str| json!({"packId":"demo.atelier","packVersion":"1.0.0","entryId":entry,"revision":1});
    let build = json!({"species":atelier("species.testatelier.wayfarer"),"background":atelier("background.testatelier.apprentice"),
        "classes":[atelier("class.testatelier.artisan")],"abilities":{"method":"standard-array","scores":{"str":10,"dex":14,"con":13,"int":15,"wis":12,"cha":8}}});
    let (status, saved) = request(
        &app,
        &player,
        Method::PUT,
        &path,
        json!({"revision":draft["revision"],"name":"Aria","build":build}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(
        saved["evaluation"]["complete"], true,
        "{}",
        saved["evaluation"]["issues"]
    );
    let (status, sheet) = request(
        &app,
        &player,
        Method::POST,
        &format!("{path}/activate"),
        json!({"revision":saved["revision"]}),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{sheet}");
    let (status, body) = request(
        &app,
        &dm,
        Method::POST,
        &format!("{campaign}/sessions"),
        json!({}),
    )
    .await;
    assert!(status.is_success(), "{body}");
    let target = format!(
        "{campaign}/characters/{}/runtime",
        sheet["id"].as_str().unwrap()
    );
    let (status, initial) = request(&app, &player, Method::GET, &target, Value::Null).await;
    assert_eq!(status, StatusCode::OK, "{initial}");
    let ability = &initial["activations"][0];
    assert_eq!(
        ability["reference"],
        atelier("feature.testatelier.resonance")
    );
    assert_eq!(ability["canActivate"], true, "{ability}");
    let resource_id = &ability["cost"]["resourceId"];
    let balance = |view: &Value| {
        view["resources"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| &r["id"] == resource_id)
            .unwrap()["current"]
            .as_i64()
            .unwrap()
    };
    assert_eq!(balance(&initial), 2);
    let intent = json!({"protocolVersion":1,"commandId":Uuid::new_v4(),"expectedRevision":initial["revision"],
      "expectedMembershipEpoch":initial["membershipEpoch"],"expectedSessionId":initial["sessionId"],
      "operation":{"kind":"activateAbility","reference":ability["reference"],"expectedTurn":null,"confirmBonusAction":true,"confirmRequirements":true}});
    let (status, receipt) = request(&app, &player, Method::POST, &target, intent.clone()).await;
    assert_eq!(status, StatusCode::OK, "{receipt}");
    assert_eq!(
        request(&app, &player, Method::POST, &target, intent)
            .await
            .1,
        receipt
    );
    let (status, observed) = request(&app, &peers[0], Method::GET, &target, Value::Null).await;
    assert_eq!(status, StatusCode::OK, "{observed}");
    assert_eq!(observed["activations"][0]["active"], true);
    assert_eq!(balance(&observed), 1);
    for peer in &peers[1..] {
        let (status, body) = request(&app, peer, Method::GET, &target, Value::Null).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    }
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn imported_homebrew_prism_is_a_casting_focus_only_after_equipping(db: PgPool) {
    let (app, campaign_id, _, dm, player) = setup(&db).await;
    let base = format!("/api/v1/campaigns/{campaign_id}");
    let pack = serde_json::from_str(include_str!(
        "../../../contracts/rules/fixtures/glasswork.json"
    ))
    .unwrap();
    let (status, installed) = request(
        &app,
        &dm,
        Method::POST,
        "/api/v1/admin/catalog/install",
        pack,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{installed}");
    set_lock(&app, &dm, &base, vec![installed["releaseId"].clone()]).await;
    let reference = |entry: &str| json!({"packId":"demo.prism-atelier","packVersion":"1.0.0","entryId":entry,"revision":1});
    let class = reference("class.prismatelier.glassworker");
    let spell = reference("spell.prismatelier.refraction");
    let draft = format!("{base}/builder/drafts");
    let (_, new) = request(
        &app,
        &player,
        Method::POST,
        &draft,
        json!({"name":"Nilo","mode":"guided"}),
    )
    .await;
    let draft = format!("{draft}/{}", new["id"].as_str().unwrap());
    let mut build = json!({"species":reference("species.prismatelier.kiln-born"),"background":reference("background.prismatelier.glassblower"),
      "classes":[class],"abilities":{"method":"standard-array","scores":{"str":10,"dex":14,"con":13,"int":15,"wis":12,"cha":8}},"choices":{}});
    let (_, first) = request(
        &app,
        &player,
        Method::PUT,
        &draft,
        json!({"revision":new["revision"],"name":"Nilo","build":build}),
    )
    .await;
    if first["evaluation"]["complete"] != true {
        for choice in first["evaluation"]["choices"].as_array().unwrap() {
            let option = choice["options"]
                .as_array()
                .unwrap()
                .iter()
                .find(|r| r["entry"] == spell)
                .unwrap();
            build["choices"][choice["id"].as_str().unwrap()] = json!([option["id"]]);
        }
    }
    let (_, saved) = request(
        &app,
        &player,
        Method::PUT,
        &draft,
        json!({"revision":first["revision"],"name":"Nilo","build":build}),
    )
    .await;
    assert_eq!(saved["evaluation"]["complete"], true, "{saved}");
    let (status, activated) = request(
        &app,
        &player,
        Method::POST,
        &format!("{draft}/activate"),
        json!({"revision":saved["revision"]}),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{activated}");
    assert!(
        request(
            &app,
            &dm,
            Method::POST,
            &format!("{base}/sessions"),
            json!({})
        )
        .await
        .0
        .is_success()
    );
    let target = format!("{base}/characters/{}", activated["id"].as_str().unwrap());
    let inv = format!("{target}/inventory");
    let (_, items) = request(&app, &player, Method::GET, &inv, Value::Null).await;
    let item = &items["items"][0]["id"];
    assert!(item.is_string(), "{items}");
    let opts = format!("{target}/magic/options");
    let (_, before) = request(&app, &player, Method::POST, &opts, json!({"spell":spell})).await;
    assert_eq!(before["options"][0]["focuses"], json!([]), "{before}");
    let cmd = |view: &Value, op| json!({"protocolVersion":1,"commandId":Uuid::new_v4(),"expectedRevision":view["revision"],"expectedSessionId":view["sessionId"],"expectedMembershipEpoch":view["membershipEpoch"],"operation":op});
    let (status, equipped) = request(
        &app,
        &player,
        Method::POST,
        &inv,
        cmd(
            &items,
            json!({"kind":"equip","itemId":item,"equipped":true}),
        ),
    )
    .await;
    assert!(status.is_success(), "{equipped}");
    let (_, now) = request(&app, &player, Method::POST, &opts, json!({"spell":spell})).await;
    assert_eq!(&now["options"][0]["focuses"][0]["id"], item, "{now}");
    let api = format!("{target}/magic/commands");
    let config = json!({"spell":spell,"source":class,"mode":"cantrip","level":0,"focusId":item,"attestations":{"voice":true,"hands":true}});
    let (status,draft)=request(&app,&player,Method::POST,&api,cmd(&now,json!({"kind":"prepare","selection":config,"expectedTurn":null,"expectedConcentrationId":null}))).await;
    assert!(status.is_success(), "{draft}");
    let (status, confirmed) = request(
        &app,
        &player,
        Method::POST,
        &api,
        cmd(
            &now,
            json!({"kind":"confirm","intentId":draft["intentId"],"intentRevision":1}),
        ),
    )
    .await;
    assert!(status.is_success(), "{confirmed}");
}
