use super::*;

const PACK: &str = "qa.handbooks";
const CLASS: &str = "class.leggio2014.shore-warden";
const OLDER: &str = "feat.leggio2014-feats.mist-trail";
const MODERN: &str = "feat.leggio2024.mist-trail";
const LOCKED: &str = "feat.leggio2014-feats.high-watch";
const HIDDEN: &str = "feat.leggio2014-feats.closed-gate";
const UNRELATED: &str = "feat.leggio2014-feats.harbor-craft";
const ALREADY_OFFERED: &str = "feat.leggio2014.foam-sense";

fn printings_book() -> Value {
    let mut pack = handbook(false);
    let sources = pack["manifest"]["sources"].as_array_mut().unwrap();
    sources
        .iter_mut()
        .find(|source| source["id"] == "leggio2014")
        .unwrap()["family"] = json!("classic-classes");
    sources.push(json!({"id":"leggio2014-feats","name":"Synthetic older printings","edition":"2014","family":"phb"}));
    let entries = pack["entries"].as_array_mut().unwrap();
    let class = entries
        .iter_mut()
        .find(|entry| entry["id"] == CLASS)
        .unwrap();
    class["data"]["levels"] = json!([
        {"level":1,"choices":[{"id":"ordinary-printing","min":0,"max":1,
          "options":[{"id":"attempt","entry":{"target":OLDER}}]}]},
        {"level":2},{"level":3},{"level":4,
          "choices":[{"id":"asi","min":1,"max":1,"options":[{"id":"increase","grants":[
            {"kind":"modifier","modifier":{"stat":"ability.dex","operation":"add","value":2}}
          ]}]}],
          "featChoices":[{"id":"legacy-feat","count":1,"alternativeTo":"asi","requiresPolicy":"legacyAsiFeats",
                          "entries":[{"target":OLDER},{"target":MODERN},{"target":LOCKED},
                                     {"target":HIDDEN},{"target":ALREADY_OFFERED}]}]}
    ]);
    let mut older = feat(OLDER, "leggio2014-feats", "public");
    older["relations"] = json!([{"kind":"equivalentTo","target":MODERN}]);
    older["data"] = json!({"modifiers":[{"stat":"ability.wis","operation":"add","value":1}]});
    let mut modern = feat(MODERN, "leggio2024", "public");
    modern["data"] = json!({"modifiers":[{"stat":"ability.con","operation":"add","value":1}]});
    let mut already_offered = feat(ALREADY_OFFERED, "leggio2014", "public");
    already_offered["data"] = json!({});
    entries.extend([
        older,
        modern,
        feat(LOCKED, "leggio2014-feats", "public"),
        feat(HIDDEN, "leggio2014-feats", "dm"),
        feat(UNRELATED, "leggio2014-feats", "public"),
        already_offered,
    ]);
    pack
}

async fn setup(db: &PgPool) -> (Router, Uuid, Uuid, String, String, Value) {
    migrate(db).await;
    let (dm, dm_cookie) = account(db, "owner").await;
    let (player, player_cookie) = account(db, "member").await;
    let campaign = campaign(db, dm, player).await;
    let app = grimoria_server::platform::router(db.clone());
    let installed = expect(
        &app,
        &dm_cookie,
        Method::POST,
        "/api/v1/admin/catalog/install",
        printings_book(),
        StatusCode::OK,
    )
    .await;
    lock_release(&app, &dm_cookie, campaign, &installed["releaseId"]).await;
    (
        app,
        campaign,
        player,
        dm_cookie,
        player_cookie,
        installed["releaseId"].clone(),
    )
}

async fn enable(app: &Router, dm: &str, campaign: Uuid) {
    let path = path(campaign, "game/policy");
    let current = expect(app, dm, Method::GET, &path, Value::Null, StatusCode::OK).await;
    expect(app,dm,Method::PUT,&path,json!({"protocolVersion":1,"commandId":Uuid::new_v4(),
        "expectedRevision":current["revision"],"expectedMembershipEpoch":current["membershipEpoch"],
        "outsideSession":current["outsideSession"],"actions":current["actions"],"legacyAsiFeats":true}),StatusCode::OK).await;
}

fn selected_build(level: usize) -> Value {
    let mut value = build();
    value["classes"] = json!(vec![reference(PACK, CLASS); level]);
    value
}

fn change(page: &Value, operation: Value) -> Value {
    json!({"revision":page["revision"],"expectedMembershipEpoch":page["membershipEpoch"],
           "advancementId":page["advancementId"],"operation":operation})
}

fn authorizing(page: &Value, id: &str) -> Value {
    change(
        page,
        json!({"kind":"authorize","reference":reference(PACK,id),"reason":"Stampa attestata dal Dungeon Master"}),
    )
}

fn asi(report: &Value) -> &Value {
    report["evaluation"]["choices"]
        .as_array()
        .unwrap()
        .iter()
        .find(|group| {
            group["level"] == 4 && group["id"].as_str().is_some_and(|id| id.ends_with("/asi"))
        })
        .unwrap()
}

fn option<'a>(group: &'a Value, id: &str) -> Option<&'a Value> {
    group["options"]
        .as_array()
        .unwrap()
        .iter()
        .find(|option| option["entry"]["entryId"] == id)
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn draft_printing_override_is_exact_visible_revocable_and_bound_to_membership(db: PgPool) {
    let (app, campaign, player, dm, user, release) = setup(&db).await;
    let (draft, created) = create_draft(&app, &user, campaign).await;
    let endpoint = format!("{draft}/legacy-feat-printings");
    let off = expect(
        &app,
        &dm,
        Method::GET,
        &endpoint,
        Value::Null,
        StatusCode::OK,
    )
    .await;
    assert_eq!(off["enabled"], false);
    expect(
        &app,
        &dm,
        Method::POST,
        &endpoint,
        authorizing(&off, OLDER),
        StatusCode::CONFLICT,
    )
    .await;
    enable(&app, &dm, campaign).await;
    let unplanned = expect(
        &app,
        &dm,
        Method::GET,
        &endpoint,
        Value::Null,
        StatusCode::OK,
    )
    .await;
    assert_eq!(unplanned["classPlanRequired"], true);
    assert_eq!(unplanned["printings"], json!([]));
    expect(
        &app,
        &dm,
        Method::POST,
        &endpoint,
        authorizing(&unplanned, OLDER),
        StatusCode::NOT_FOUND,
    )
    .await;
    let original = save_draft(
        &app,
        &user,
        &draft,
        &created["revision"],
        json!({}),
        selected_build(4),
    )
    .await;
    let before = expect(
        &app,
        &user,
        Method::GET,
        &draft,
        Value::Null,
        StatusCode::OK,
    )
    .await;
    assert_eq!(before["revision"], original["revision"]);
    assert!(option(asi(&before), MODERN).is_some());
    assert_eq!(
        option(asi(&before), ALREADY_OFFERED).unwrap()["available"],
        true
    );
    assert!(option(asi(&before), OLDER).is_none());
    let page = expect(
        &app,
        &dm,
        Method::GET,
        &endpoint,
        Value::Null,
        StatusCode::OK,
    )
    .await;
    assert!(
        page["printings"]
            .as_array()
            .unwrap()
            .iter()
            .any(|entry| entry["reference"] == reference(PACK, OLDER))
    );
    assert_eq!(page["classPlanRequired"], false);
    for rejected in [HIDDEN, MODERN, UNRELATED, ALREADY_OFFERED] {
        assert!(
            page["printings"]
                .as_array()
                .unwrap()
                .iter()
                .all(|entry| entry["reference"] != reference(PACK, rejected))
        );
        expect(
            &app,
            &dm,
            Method::POST,
            &endpoint,
            authorizing(&page, rejected),
            StatusCode::NOT_FOUND,
        )
        .await;
    }
    expect(
        &app,
        &user,
        Method::GET,
        &endpoint,
        Value::Null,
        StatusCode::FORBIDDEN,
    )
    .await;
    expect(
        &app,
        &user,
        Method::POST,
        &endpoint,
        authorizing(&page, OLDER),
        StatusCode::FORBIDDEN,
    )
    .await;
    let mut wrong = authorizing(&page, OLDER);
    wrong["operation"]["reference"]["revision"] = json!(999);
    expect(
        &app,
        &dm,
        Method::POST,
        &endpoint,
        wrong,
        StatusCode::NOT_FOUND,
    )
    .await;
    let approved = expect(
        &app,
        &dm,
        Method::POST,
        &endpoint,
        authorizing(&page, OLDER),
        StatusCode::OK,
    )
    .await;
    assert_eq!(
        approved["decisions"][0]["reference"],
        reference(PACK, OLDER)
    );
    assert_eq!(approved["decisions"][0]["name"], OLDER);
    assert!(
        approved["printings"]
            .as_array()
            .unwrap()
            .iter()
            .all(|entry| entry["reference"] != reference(PACK, OLDER))
    );
    let allowed = expect(
        &app,
        &user,
        Method::GET,
        &draft,
        Value::Null,
        StatusCode::OK,
    )
    .await;
    assert_eq!(approved["revision"], allowed["revision"]);
    assert_eq!(option(asi(&allowed), OLDER).unwrap()["available"], true);
    assert!(option(asi(&allowed), LOCKED).is_none());
    let alternative = asi(&allowed)["id"].as_str().unwrap();
    let older_option = option(asi(&allowed), OLDER).unwrap()["id"].clone();
    let ordinary = allowed["evaluation"]["choices"]
        .as_array()
        .unwrap()
        .iter()
        .find(|group| {
            group["id"]
                .as_str()
                .is_some_and(|id| id.ends_with("/ordinary-printing"))
        })
        .unwrap();
    assert!(option(ordinary, OLDER).is_none_or(|option| option["available"] == false));
    let ordinary_id = ordinary["id"].as_str().unwrap();
    let mut attempted = allowed["build"].clone();
    attempted["choices"] = json!({(alternative):[older_option],(ordinary_id):["attempt"]});
    let preview = format!("{draft}/evaluate");
    let intention = |draft: &Value| json!({"revision":draft["revision"],"name":draft["name"],"build":attempted});
    let evaluated = expect(
        &app,
        &user,
        Method::POST,
        &preview,
        intention(&allowed),
        StatusCode::OK,
    )
    .await;
    let retained = &evaluated["evaluation"]["retainedChoices"];
    assert_eq!(retained[alternative], json!([older_option]));
    assert!(retained.get(ordinary_id).is_none());
    let unchanged = expect(
        &app,
        &user,
        Method::GET,
        &draft,
        Value::Null,
        StatusCode::OK,
    )
    .await;
    assert_eq!(unchanged["revision"], allowed["revision"]);
    assert_eq!(unchanged["build"], allowed["build"]);

    let listing = expect(
        &app,
        &user,
        Method::GET,
        &path(campaign, "builder/catalog?kind=feat"),
        Value::Null,
        StatusCode::OK,
    )
    .await;
    assert!(
        !listing["entries"]
            .as_array()
            .unwrap()
            .iter()
            .any(|row| row["reference"]["entryId"] == OLDER)
    );

    let locked = expect(
        &app,
        &dm,
        Method::POST,
        &endpoint,
        authorizing(&approved, LOCKED),
        StatusCode::OK,
    )
    .await;
    let limited = expect(
        &app,
        &user,
        Method::GET,
        &draft,
        Value::Null,
        StatusCode::OK,
    )
    .await;
    assert_eq!(option(asi(&limited), LOCKED).unwrap()["available"], false);
    assert!(
        !limited
            .to_string()
            .contains("Stampa attestata dal Dungeon Master")
    );

    let older_decision = approved["decisions"][0]["id"].clone();
    let revoked = expect(
        &app,
        &dm,
        Method::POST,
        &endpoint,
        change(&locked, json!({"kind":"revoke","id":older_decision})),
        StatusCode::OK,
    )
    .await;
    let restricted = expect(
        &app,
        &user,
        Method::GET,
        &draft,
        Value::Null,
        StatusCode::OK,
    )
    .await;
    assert!(option(asi(&restricted), OLDER).is_none());
    assert_eq!(option(asi(&restricted), MODERN).unwrap()["available"], true);
    expect(
        &app,
        &user,
        Method::POST,
        &preview,
        intention(&allowed),
        StatusCode::CONFLICT,
    )
    .await;
    let rejected = expect(
        &app,
        &user,
        Method::POST,
        &preview,
        intention(&restricted),
        StatusCode::OK,
    )
    .await;
    assert!(
        rejected["evaluation"]["retainedChoices"]
            .get(alternative)
            .is_none()
    );
    let regranted = expect(
        &app,
        &dm,
        Method::POST,
        &endpoint,
        authorizing(&revoked, OLDER),
        StatusCode::OK,
    )
    .await;

    sqlx::query("UPDATE grimoria.memberships SET joined_at=joined_at+interval '1 second' WHERE campaign_id=$1 AND account_id=$2")
        .bind(campaign).bind(player).execute(&db).await.unwrap();
    expect(
        &app,
        &dm,
        Method::POST,
        &endpoint,
        authorizing(&regranted, MODERN),
        StatusCode::CONFLICT,
    )
    .await;
    let rejoined = expect(
        &app,
        &user,
        Method::GET,
        &draft,
        Value::Null,
        StatusCode::OK,
    )
    .await;
    assert!(option(asi(&rejoined), OLDER).is_none());
    assert!(option(asi(&rejoined), LOCKED).is_none());

    assert!(release.is_string());
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn advancement_printing_override_applies_only_to_the_open_window(db: PgPool) {
    let (app, campaign, _, dm, user, release) = setup(&db).await;
    enable(&app, &dm, campaign).await;
    let (draft, created) = create_draft(&app, &user, campaign).await;
    let saved = save_draft(
        &app,
        &user,
        &draft,
        &created["revision"],
        json!({}),
        selected_build(3),
    )
    .await;
    let sheet = expect(
        &app,
        &user,
        Method::POST,
        &format!("{draft}/activate"),
        json!({"revision":saved["revision"]}),
        StatusCode::CREATED,
    )
    .await;
    let character = sheet["id"].as_str().unwrap();
    let advance = path(campaign, &format!("characters/{character}/advancement"));
    let endpoint = format!("{advance}/legacy-feat-printings");
    expect(
        &app,
        &dm,
        Method::GET,
        &endpoint,
        Value::Null,
        StatusCode::CONFLICT,
    )
    .await;
    let unlocked = expect(
        &app,
        &dm,
        Method::POST,
        &format!("{advance}/unlock"),
        json!({"revision":sheet["revision"]}),
        StatusCode::OK,
    )
    .await;
    let window = unlocked["lifecycle"]["advancement"]["id"].clone();
    let page = expect(
        &app,
        &dm,
        Method::GET,
        &endpoint,
        Value::Null,
        StatusCode::OK,
    )
    .await;
    assert_eq!(page["advancementId"], window);
    let mut old_window = authorizing(&page, OLDER);
    old_window["advancementId"] = json!(Uuid::new_v4());
    expect(
        &app,
        &dm,
        Method::POST,
        &endpoint,
        old_window,
        StatusCode::CONFLICT,
    )
    .await;
    expect(
        &app,
        &user,
        Method::POST,
        &endpoint,
        authorizing(&page, OLDER),
        StatusCode::FORBIDDEN,
    )
    .await;
    let decision = expect(
        &app,
        &dm,
        Method::POST,
        &endpoint,
        authorizing(&page, OLDER),
        StatusCode::OK,
    )
    .await;
    let preview = format!("{advance}/preview");
    let mut build = unlocked["build"].clone();
    build["classes"]
        .as_array_mut()
        .unwrap()
        .push(reference(PACK, CLASS));
    let intent = |page: &Value, build: &Value| json!({"revision":page["revision"],"advancementId":window,"build":build});
    expect(
        &app,
        &user,
        Method::POST,
        &preview,
        intent(&page, &build),
        StatusCode::CONFLICT,
    )
    .await;
    let offered = expect(
        &app,
        &user,
        Method::POST,
        &preview,
        intent(&decision, &build),
        StatusCode::OK,
    )
    .await;
    let option = option(asi(&offered), OLDER).unwrap();
    assert_eq!(option["available"], true);
    let group = asi(&offered)["id"].as_str().unwrap();
    build["choices"][group] = json!([option["id"]]);
    let confirmed = expect(
        &app,
        &user,
        Method::POST,
        &format!("{advance}/complete"),
        intent(&decision, &build),
        StatusCode::OK,
    )
    .await;
    assert_eq!(confirmed["state"]["level"], 4);
    assert_eq!(
        confirmed["evaluation"]["stats"]["values"]["ability.wis"]["value"],
        13.0
    );
    assert!(
        confirmed["references"]
            .as_array()
            .unwrap()
            .iter()
            .any(|ref_| ref_["entryId"] == OLDER && ref_["releaseId"] == release)
    );
    expect(
        &app,
        &dm,
        Method::POST,
        &endpoint,
        change(
            &decision,
            json!({"kind":"revoke","id":decision["decisions"][0]["id"]}),
        ),
        StatusCode::CONFLICT,
    )
    .await;
}
