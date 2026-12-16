use super::*;

const SHARED: &str = "resource.lantern.shared-ink";
const DELAYED: &str = "resource.lantern.delayed";
const LINEAGE: &str = "lineage.lantern.reed";
const BACKGROUND: &str = "background.lantern.lamplighter";
const KEEPER: &str = "class.lantern.keeper";
const SCRIBE: &str = "class.lantern.scribe";

fn pool<'a>(runtime: &'a Value, entry: &str) -> Option<&'a Value> {
    runtime["resources"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["reference"] == reference(entry))
}

async fn spend(fixture: &Fixture, runtime_path: &str, runtime: &Value, id: &Value) -> StatusCode {
    request(
        &fixture.app,
        &fixture.player,
        Method::POST,
        runtime_path,
        json!({
            "protocolVersion": 1,
            "commandId": Uuid::new_v4(),
            "expectedSessionId": runtime["sessionId"],
            "expectedMembershipEpoch": runtime["membershipEpoch"],
            "expectedRevision": runtime["revision"],
            "operation": {"kind":"spendResource", "resourceId":id, "amount":1},
        }),
    )
    .await
    .0
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn earned_reserve_levels_preserve_independent_and_spent_balances(db: PgPool) {
    let fixture = Fixture::with_pack(&db, |pack| {
        let entries = pack["entries"].as_array_mut().unwrap();
        let index = |id: &str| entries.iter().position(|row| row["id"] == id).unwrap();
        let (keeper, species, background, lineage, template) = (
            index(KEEPER),
            index("species.lantern.vellum"),
            index(BACKGROUND),
            index(LINEAGE),
            index("resource.lantern.marks"),
        );
        entries[keeper]["data"]["levels"][0]
            .as_object_mut()
            .unwrap()
            .remove("choices");
        entries[keeper]["data"]["levels"][1]
            .as_object_mut()
            .unwrap()
            .remove("replacements");
        entries[species]["data"]["grants"] = json!([
            {"kind":"entry", "entry":{"target":LINEAGE}}
        ]);
        entries[background]["data"] = json!({"grants":[
            {"kind":"resource", "entry":{"target":SHARED}, "amount":1}
        ]});
        entries[lineage]["data"]["grants"] = json!([
            {"kind":"resource", "entry":{"target":SHARED}, "amount":1, "minLevel":3},
            {"kind":"resource", "entry":{"target":DELAYED}, "amount":1, "minLevel":5},
            {"kind":"resource", "entry":{"target":SHARED}, "amount":1, "minLevel":2,
                "class":{"target":SCRIBE}},
        ]);
        for (resource, name) in [(SHARED, "Shared ink"), (DELAYED, "Late ink")] {
            let mut entry = entries[template].clone();
            entry["id"] = json!(resource);
            entry["translations"]["en"]["name"] = json!(name);
            entries.push(entry);
        }
    })
    .await;
    let drafts = format!("/api/v1/campaigns/{}/builder/drafts", fixture.campaign);
    let (status, draft) = request(
        &fixture.app,
        &fixture.player,
        Method::POST,
        &drafts,
        json!({"mode":"guided", "name":"Mela"}),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{draft}");
    let draft_path = format!("{drafts}/{}", draft["id"].as_str().unwrap());
    let (status, saved) = request(
        &fixture.app,
        &fixture.player,
        Method::PUT,
        &draft_path,
        json!({
            "revision":draft["revision"], "name":"Mela", "targetLevel":1,
            "wizardStep":"proficiencies",
            "build":{
                "classes":[reference(KEEPER)],
                "species":reference("species.lantern.vellum"),
                "background":reference(BACKGROUND),
                "abilities":{"method":"standard-array","scores":{
                    "str":8,"dex":15,"con":14,"int":13,"wis":12,"cha":10
                }},
            },
        }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    let (status, mut sheet) = request(
        &fixture.app,
        &fixture.player,
        Method::POST,
        &format!("{draft_path}/activate"),
        json!({"revision":saved["revision"]}),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{sheet}");
    let character: Uuid = serde_json::from_value(sheet["id"].clone()).unwrap();
    let (status, session) = request(
        &fixture.app,
        &fixture.dm,
        Method::POST,
        &format!("/api/v1/campaigns/{}/sessions", fixture.campaign),
        json!({}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{session}");
    let runtime_path = format!("{}/{character}/runtime", fixture.characters());
    let read = || {
        request(
            &fixture.app,
            &fixture.player,
            Method::GET,
            &runtime_path,
            Value::Null,
        )
    };
    let (status, initial) = read().await;
    assert_eq!(status, StatusCode::OK, "{initial}");
    let shared_id = pool(&initial, SHARED).unwrap()["id"].clone();
    assert_eq!(pool(&initial, SHARED).unwrap()["maximum"], 1);
    assert_eq!(
        spend(&fixture, &runtime_path, &initial, &shared_id).await,
        StatusCode::OK
    );

    for (level, class, current, maximum) in [
        (2, SCRIBE, 0, 1),
        (3, KEEPER, 1, 2),
        (4, KEEPER, 0, 2),
        (5, KEEPER, 0, 2),
        (6, SCRIBE, 1, 3),
    ] {
        sheet = fixture.read_sheet(character).await;
        let (status, unlocked) = fixture
            .advance(
                &fixture.dm,
                character,
                "unlock",
                json!({"revision":sheet["revision"]}),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "{unlocked}");
        let mut build = sheet["build"].clone();
        build["classes"]
            .as_array_mut()
            .unwrap()
            .push(reference(class));
        let input = json!({
            "revision":unlocked["revision"],
            "advancementId":unlocked["lifecycle"]["advancement"]["id"],
            "build":build,
        });
        let (status, preview) = fixture
            .advance(&fixture.player, character, "preview", input.clone())
            .await;
        assert_eq!(status, StatusCode::OK, "{preview}");
        assert_eq!(preview["evaluation"]["complete"], true, "{preview}");
        let expected = pool(&preview["state"], SHARED).unwrap();
        assert_eq!(expected["current"], current);
        assert_eq!(expected["maximum"], maximum);
        assert_eq!(expected["id"], shared_id);
        assert_eq!(pool(&preview["state"], DELAYED).is_some(), level >= 5);
        assert_eq!(
            fixture.read_sheet(character).await["state"],
            unlocked["state"]
        );

        let (status, completed) = fixture
            .advance(&fixture.player, character, "complete", input.clone())
            .await;
        assert_eq!(status, StatusCode::OK, "{completed}");
        assert_eq!(
            fixture
                .advance(&fixture.player, character, "complete", input)
                .await,
            (status, completed.clone()),
        );
        let (status, live) = read().await;
        assert_eq!(status, StatusCode::OK, "{live}");
        let shared = pool(&live, SHARED).unwrap();
        assert_eq!(shared["id"], shared_id);
        assert_eq!(shared["current"], current);
        assert_eq!(shared["maximum"], maximum);
        let sources = shared["sources"].as_array().unwrap();
        assert!(sources.contains(&reference(BACKGROUND)));
        assert_eq!(sources.contains(&reference(LINEAGE)), level >= 3);
        if level < 5 {
            assert!(pool(&live, DELAYED).is_none());
            assert_eq!(
                spend(&fixture, &runtime_path, &live, &json!(Uuid::new_v4())).await,
                StatusCode::NOT_FOUND,
            );
        } else {
            assert_eq!(pool(&live, DELAYED).unwrap()["maximum"], 1);
            assert_eq!(pool(&live, DELAYED).unwrap()["current"], 1);
        }
        if level == 3 {
            assert_eq!(
                spend(&fixture, &runtime_path, &live, &shared_id).await,
                StatusCode::OK
            );
        }
    }
}
