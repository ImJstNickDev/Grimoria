use super::{
    qualified::{Catalog, reference},
    *,
};

const FEATURE: &str = "trait.phb-2024.fixture-skill-versatility";
const PERMANENT: &str = "feature.phb-2024.fixture-independent-perception";
const PERCEPTION: &str = "skill.phb-2024.skill-perception";
const ATHLETICS: &str = "skill.phb-2024.skill-athletics";
const FAMILY: &str = "equipment.phb-2024.artisan-tools";
const SECRET: &str = "equipment.phb-2024.secret-kit";
const CHIME: &str = "equipment.foam.chime-kit";

async fn publish_tool(table: &Table, official: Uuid) -> Value {
    let (status, draft) = table
        .request(
            &table.dm,
            Method::POST,
            "/catalog/drafts",
            Some(&json!({"entry":{
                "id":CHIME,"kind":"equipment","source":"foam","revision":1,"visibility":"public",
                "translations":{"en":{"name":"Chime kit","description":"Synthetic example."}},
                "relations":[],"data":{"category":"tool"}
            }})),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{draft}");
    let (status, published) = table
        .request(
            &table.dm,
            Method::POST,
            "/catalog/publish",
            Some(&json!({
                "drafts":[{"id":draft["id"],"version":draft["version"]}],"scope":"campaign",
                "manifest":{"id":"fixture.foam-tools","version":"1.0.0","name":"Tool notes",
                    "schemaVersion":1,"sources":[{"id":"foam","name":"Foam studio","edition":"system","family":"foam"}],
                    "languages":["en"],"dependencies":[]}
            })),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{published}");
    let (status, locked) = table
        .request(
            &table.dm,
            Method::PUT,
            "/catalog/lock",
            Some(&json!({
                "ruleset":"2024","releaseIds":[official,published["releaseId"]],"expectedReleaseIds":[official]
            })),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{locked}");
    json!({"entryId":CHIME,"packId":"fixture.foam-tools","packVersion":"1.0.0","revision":1})
}

async fn acquired_choice(
    db: &PgPool,
    table: &Table,
    catalog: &Catalog,
    character: Uuid,
    independent: bool,
) {
    for id in [FEATURE, PERMANENT, PERCEPTION, ATHLETICS] {
        catalog.pin(db, table, character, id, 1).await;
    }
    let source = reference(FEATURE, 1);
    let permanent = reference(PERMANENT, 1);
    let initial = reference(PERCEPTION, 1);
    let sibling = reference(ATHLETICS, 1);
    let group =
        format!("{FEATURE}@official.phb-2024@1.3.0@1/species/skill-versatility-proficiency");
    let other_group = format!("{FEATURE}@official.phb-2024@1.3.0@1/species/field-skill");
    let option = |id: &str, entry: &Value| json!({"id":id,"entry":entry,"benefits":[{"kind":"proficiency","entry":entry}]});
    let initial_id = format!("{PERCEPTION}@official.phb-2024@1.3.0@1");
    let mut grants = vec![
        json!({"source":source,"level":1,"benefit":{"kind":"entry","entry":source,"quantity":1}}),
        json!({"source":source,"level":1,"benefit":{"kind":"proficiency","entry":initial}}),
        json!({"source":source,"level":1,"benefit":{"kind":"proficiency","entry":sibling}}),
    ];
    let mut initial_stats =
        json!({"key":PERCEPTION,"entry":initial,"sources":[source],"expertiseSources":[]});
    if independent {
        grants[1]["alsoGrantedBy"] = json!([{"source":permanent,"level":1}]);
        grants.push(
            json!({"source":permanent,"level":1,"benefit":{"kind":"expertise","entry":initial}}),
        );
        initial_stats["sources"] = json!([source, permanent]);
        initial_stats["expertiseSources"] = json!([permanent]);
    }
    sqlx::query("UPDATE grimoria.character_sheets SET mode='guided', evaluation=$2,
        state=state || $3 WHERE character_id=$1")
        .bind(character)
        .bind(json!({
            "grants":grants,
            "choices":[
                {"id":group,"source":source,"level":1,"min":1,"max":1,"options":[option(&initial_id,&initial)]},
                {"id":other_group,"source":source,"level":1,"min":1,"max":1,"options":[option("athletics",&sibling)]}
            ],
            "retainedChoices":{(group):[initial_id],(other_group):["athletics"]},
            "stats":{"proficiencies":[initial_stats,{"key":ATHLETICS,"entry":sibling,"sources":[source],"expertiseSources":[]}]}
        }))
        .bind(json!({"abilityScores":{"strength":10,"dexterity":10,"constitution":10,"intelligence":10,"wisdom":14,"charisma":10}}))
        .execute(db).await.unwrap();
}

fn offers(view: &Value) -> impl Iterator<Item = &Value> {
    view["pending"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|rest| rest["choices"].as_array().unwrap())
        .filter(|choice| choice["choice"]["kind"] == "replaceRestProficiency")
}

async fn rest(table: &Table, character: Uuid, kind: &str, confirmed: bool) -> Value {
    let mut declaration = table.declaration(&[character], kind).await;
    declaration["requirementsConfirmed"] = json!(confirmed);
    if !confirmed {
        declaration["participants"][0]["overrideReason"] = json!("Synthetic interruption");
    }
    let (status, result) = table
        .request(&table.dm, Method::POST, "/rests", Some(&declaration))
        .await;
    assert_eq!(status, StatusCode::OK, "{result}");
    result
}

async fn sheet_training(table: &Table, owner: &Actor, character: Uuid) -> (Value, Value) {
    let (status, sheet) = table
        .request(
            owner,
            Method::GET,
            &format!("/characters/{character}/sheet"),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{sheet}");
    let proficiency = sheet["effectiveProficiencies"].as_array().unwrap();
    let perception = proficiency
        .iter()
        .find(|row| row["entry"]["entryId"] == PERCEPTION)
        .cloned()
        .unwrap_or(Value::Null);
    let tool = proficiency
        .iter()
        .find(|row| row["entry"]["entryId"] == CHIME)
        .cloned()
        .expect("published tool must be in the effective sheet");
    assert!(
        proficiency
            .iter()
            .any(|row| row["entry"]["entryId"] == ATHLETICS),
        "the separate group from the same feature is unchanged: {sheet}"
    );
    (perception, tool)
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn completed_long_rest_swaps_exact_proficiency_and_resumes_without_losing_other_grants(
    db: PgPool,
) {
    let mut table = Table::new(&db).await;
    let first = table.character(&db, &table.player, 24).await;
    let second = table.character(&db, &table.other, 24).await;
    let catalog = Catalog::install(&db, &table).await;
    catalog.entry(&db, FEATURE, "trait", 1, json!({
        "choices":[
            {"id":"skill-versatility-proficiency","min":1,"max":1,"selection":{"kind":"skillOrToolProficiency"}},
            {"id":"field-skill","step":"proficiencies","min":1,"max":1,"options":[
                {"id":"athletics","entry":{"target":ATHLETICS},"grants":[{"kind":"proficiency","entry":{"target":ATHLETICS}}]}
            ]}
        ],
        "restProficiencyChoice":{"version":1,"trigger":"longRestCompleted","choiceGroup":"skill-versatility-proficiency"}
    }), true).await;
    for (id, kind, data, visible) in [
        (PERMANENT, "feature", json!({}), true),
        (PERCEPTION, "skill", json!({"ability":"wis"}), true),
        (ATHLETICS, "skill", json!({"ability":"str"}), true),
        (FAMILY, "equipment", json!({"tags":["at"]}), true),
        (SECRET, "equipment", json!({"category":"tool"}), false),
    ] {
        catalog.entry(&db, id, kind, 1, data, visible).await;
    }
    let tool = publish_tool(&table, catalog.release).await;
    acquired_choice(&db, &table, &catalog, first, false).await;
    acquired_choice(&db, &table, &catalog, second, true).await;

    let first_path = format!("/characters/{first}/rests");
    for (kind, confirmed) in [("short", true), ("long", false)] {
        rest(&table, first, kind, confirmed).await;
        let (status, view) = table
            .request(&table.player, Method::GET, &first_path, None)
            .await;
        assert_eq!(status, StatusCode::OK, "{view}");
        assert_eq!(offers(&view).count(), 0, "{view}");
    }

    for (character, owner, other) in [
        (first, &table.player, &table.other),
        (second, &table.other, &table.player),
    ] {
        let reply = rest(&table, character, "long", true).await;
        let path = format!("/characters/{character}/rests");
        let choices = format!("{path}/{}/choices", reply["restId"].as_str().unwrap());
        let (status, view) = table.request(owner, Method::GET, &path, None).await;
        assert_eq!(status, StatusCode::OK, "{view}");
        let mut pending = offers(&view);
        let offer = pending
            .next()
            .expect("expected a replacement after a completed Long Rest");
        assert!(pending.next().is_none(), "{view}");
        assert_eq!(
            offer["choice"]["plan"]["current"]["reference"],
            reference(PERCEPTION, 1)
        );
        let candidates = &offer["choice"]["plan"]["candidates"];
        assert_eq!(candidates.as_array().unwrap().len(), 1, "{candidates}");
        assert_eq!(candidates[0]["reference"], tool);
        assert_eq!(candidates[0]["category"], "tool");
        let invalid = resolution(
            &view,
            offer,
            json!({"kind":"replaceRestProficiency","selected":reference(SECRET,1)}),
        );
        assert_eq!(
            table
                .request(owner, Method::POST, &choices, Some(&invalid))
                .await
                .0,
            StatusCode::CONFLICT
        );
        let swap = resolution(
            &view,
            offer,
            json!({"kind":"replaceRestProficiency","selected":tool}),
        );
        let forbidden = table
            .request(other, Method::POST, &choices, Some(&swap))
            .await;
        assert!(
            matches!(forbidden.0, StatusCode::NOT_FOUND | StatusCode::FORBIDDEN),
            "{}",
            forbidden.1
        );
        let response = table
            .request(owner, Method::POST, &choices, Some(&swap))
            .await;
        assert_eq!(response.0, StatusCode::OK, "{}", response.1);
        assert_eq!(
            table
                .request(owner, Method::POST, &choices, Some(&swap))
                .await,
            response
        );
    }

    table.app = Table::router(&db, &table.web);
    let (lost, acquired) = sheet_training(&table, &table.player, first).await;
    assert_eq!(lost, Value::Null);
    assert_eq!(acquired["sources"], json!([reference(FEATURE, 1)]));
    let (kept, acquired) = sheet_training(&table, &table.other, second).await;
    assert_eq!(kept["sources"], json!([reference(PERMANENT, 1)]));
    assert_eq!(kept["expertiseSources"], json!([reference(PERMANENT, 1)]));
    assert_eq!(acquired["entry"], tool);
    let pinned: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM grimoria.catalog_references WHERE campaign_id=$1 AND entry_id=$2",
    )
    .bind(table.campaign)
    .bind(CHIME)
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(pinned, 2);

    let latest = rest(&table, first, "long", true).await;
    let (_, view) = table
        .request(&table.player, Method::GET, &first_path, None)
        .await;
    let offer = offers(&view)
        .next()
        .expect("original proficiency can be selected again");
    assert_eq!(offer["choice"]["plan"]["current"]["reference"], tool);
    assert_eq!(
        offer["choice"]["plan"]["candidates"][0]["reference"],
        reference(PERCEPTION, 1)
    );
    let keep = resolution(&view, offer, json!({"kind":"skip"}));
    let choices = format!(
        "{first_path}/{}/choices",
        latest["restId"].as_str().unwrap()
    );
    assert_eq!(
        table
            .request(&table.player, Method::POST, &choices, Some(&keep))
            .await
            .0,
        StatusCode::OK
    );
    let (_, kept_tool) = sheet_training(&table, &table.player, first).await;
    assert_eq!(kept_tool["entry"], tool);
}
