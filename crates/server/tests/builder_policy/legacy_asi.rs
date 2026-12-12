use super::*;

const PACK: &str = "qa.handbooks";
const CLASS: &str = "class.leggio2014.shore-warden";
const FIRST_FEAT: &str = "feat.leggio2014.ebb-memory";
const SECOND_FEAT: &str = "feat.leggio2014.anchor-keeping";
const MODERN_FEAT: &str = "feat.leggio2024.storm-charts";
const INCREASE: &str = "dexterity-two";

fn handbook_with_asi() -> Value {
    let mut handbook = handbook(false);
    // Use a classic core book alongside a revised supplement. Selecting two
    // core books deliberately hides the classic class before Builder starts.
    let revised = handbook["manifest"]["sources"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|source| source["id"] == "leggio2024")
        .unwrap();
    revised["family"] = json!("coastal-supplement");
    let entries = handbook["entries"].as_array_mut().unwrap();
    let class = entries.iter_mut().find(|row| row["id"] == CLASS).unwrap();
    let mut levels: Vec<_> = (1..=8).map(|level| json!({"level":level})).collect();
    for index in [3, 7] {
        levels[index]["choices"] = json!([{
            "id":"asi", "min":1, "max":1,
            "options":[{"id":INCREASE,"label":"Destrezza +2","grants":[
                {"kind":"modifier","modifier":{"stat":"ability.dex","operation":"add","value":2}}
            ]}]
        }]);
        levels[index]["featChoices"] = json!([{
            "id":"legacy-feat", "count":1, "alternativeTo":"asi", "requiresPolicy":"legacyAsiFeats",
            "entries":[{"target":FIRST_FEAT},{"target":SECOND_FEAT},{"target":MODERN_FEAT}]
        }]);
    }
    class["data"]["levels"] = json!(levels);
    for (id, source, ability) in [
        (FIRST_FEAT, "leggio2014", "ability.wis"),
        (SECOND_FEAT, "leggio2014", "ability.con"),
        (MODERN_FEAT, "leggio2024", "ability.cha"),
    ] {
        entries.push(json!({
            "id":id,"kind":"feat","source":source,"revision":1,"visibility":"public",
            "translations":{"en":{"name":id,"description":"Synthetic feat."}},"relations":[],
            "data":{"modifiers":[{"stat":ability,"operation":"add","value":1}]}
        }));
    }
    handbook
}

fn legacy_build() -> Value {
    let mut build = super::build();
    build["classes"] = json!(vec![reference(PACK, CLASS); 7]);
    build
}

fn feat_id(entry: &str) -> String {
    format!("{entry}@{PACK}@1.0.0@1")
}

fn asi(result: &Value, level: u8) -> &Value {
    result["evaluation"]["choices"]
        .as_array()
        .unwrap()
        .iter()
        .find(|group| {
            group["level"] == level && group["id"].as_str().is_some_and(|id| id.ends_with("/asi"))
        })
        .unwrap_or_else(|| panic!("ASI at level {level} missing in {result}"))
}

fn option_ids(group: &Value) -> Vec<&str> {
    group["options"]
        .as_array()
        .unwrap()
        .iter()
        .map(|option| option["id"].as_str().unwrap())
        .collect()
}

fn score(result: &Value, ability: &str) -> f64 {
    result["evaluation"]["stats"]["values"][ability]["value"]
        .as_f64()
        .unwrap()
}

fn policy_command(policy: &Value, enabled: bool) -> Value {
    json!({
        "protocolVersion":1,"commandId":Uuid::new_v4(),"expectedRevision":policy["revision"],
        "expectedMembershipEpoch":policy["membershipEpoch"],"outsideSession":policy["outsideSession"],
        "actions":policy["actions"],"legacyAsiFeats":enabled
    })
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn legacy_asi_policy_gates_new_feats_and_preserves_acquired_benefits(db: PgPool) {
    migrate(&db).await;
    let (dm, dm_cookie) = account(&db, "owner").await;
    let (player, player_cookie) = account(&db, "member").await;
    let current = campaign(&db, dm, player).await;
    let other = campaign(&db, dm, player).await;
    let app = grimoria_server::platform::router(db);
    let installed = expect(
        &app,
        &dm_cookie,
        Method::POST,
        "/api/v1/admin/catalog/install",
        handbook_with_asi(),
        StatusCode::OK,
    )
    .await;
    assert_eq!(installed["status"], "installed", "{installed}");
    for campaign in [current, other] {
        // The ASI rule is tied to the class source edition. Both campaigns
        // use the normal catalog lock with the 2014 class and feats available.
        lock_release(&app, &dm_cookie, campaign, &installed["releaseId"]).await;
    }
    let policy = path(current, "game/policy");
    let off = expect(
        &app,
        &dm_cookie,
        Method::GET,
        &policy,
        Value::Null,
        StatusCode::OK,
    )
    .await;
    assert!(!off["legacyAsiFeats"].as_bool().unwrap_or(false));
    expect(
        &app,
        &player_cookie,
        Method::PUT,
        &policy,
        policy_command(&off, true),
        StatusCode::FORBIDDEN,
    )
    .await;

    let (draft, created) = create_draft(&app, &player_cookie, current).await;
    let saved = save_draft(
        &app,
        &player_cookie,
        &draft,
        &created["revision"],
        json!({}),
        legacy_build(),
    )
    .await;
    let group_four = asi(&saved, 4)["id"].as_str().unwrap().to_owned();
    assert_eq!(option_ids(asi(&saved, 4)), [INCREASE]);
    let first = feat_id(FIRST_FEAT);
    let second = feat_id(SECOND_FEAT);
    let modern = feat_id(MODERN_FEAT);
    let select = |ids: &[&str]| {
        let mut build = legacy_build();
        build["choices"] = json!({(&group_four):ids});
        build
    };
    let rejected = save_draft(
        &app,
        &player_cookie,
        &draft,
        &saved["revision"],
        json!({}),
        select(&[&first]),
    )
    .await;
    assert_eq!(rejected["evaluation"]["complete"], false, "{rejected}");
    assert!(rejected["build"]["choices"].get(&group_four).is_none());
    let activate = format!("{draft}/activate");
    expect(
        &app,
        &player_cookie,
        Method::POST,
        &activate,
        json!({"revision":rejected["revision"]}),
        StatusCode::UNPROCESSABLE_ENTITY,
    )
    .await;
    for (field, value) in [
        ("legacyAsiFeats", json!(true)),
        ("confirmedLegacyAsiChoices", json!({(&group_four):[&first]})),
    ] {
        let mut forged = select(&[&first]);
        forged[field] = value;
        let (status, response) = request(
            &app,
            Method::PUT,
            &draft,
            Some(&player_cookie),
            json!({"name":"Brina","revision":rejected["revision"],"build":forged}),
        )
        .await;
        assert!(status.is_client_error(), "{field}: {response}");
    }

    let on = expect(
        &app,
        &dm_cookie,
        Method::PUT,
        &policy,
        policy_command(&off, true),
        StatusCode::OK,
    )
    .await;
    assert_eq!(on["legacyAsiFeats"], true);
    let offered = expect(
        &app,
        &player_cookie,
        Method::GET,
        &draft,
        Value::Null,
        StatusCode::OK,
    )
    .await;
    let group = asi(&offered, 4);
    assert_eq!(group["id"], group_four);
    assert_eq!(group["min"], 1);
    assert_eq!(group["max"], 1);
    let mut candidates = option_ids(group);
    candidates.sort_unstable();
    assert_eq!(
        candidates,
        [INCREASE, second.as_str(), first.as_str(), modern.as_str()]
    );
    assert!(
        group["options"]
            .as_array()
            .unwrap()
            .iter()
            .all(|option| option["available"] == true)
    );
    let (other_draft, other_created) = create_draft(&app, &player_cookie, other).await;
    let other_saved = save_draft(
        &app,
        &player_cookie,
        &other_draft,
        &other_created["revision"],
        json!({}),
        legacy_build(),
    )
    .await;
    assert_eq!(option_ids(asi(&other_saved, 4)), [INCREASE]);

    let selected = save_draft(
        &app,
        &player_cookie,
        &draft,
        &offered["revision"],
        json!({}),
        select(&[&first]),
    )
    .await;
    assert_eq!(selected["evaluation"]["complete"], true, "{selected}");
    let sheet = expect(
        &app,
        &player_cookie,
        Method::POST,
        &activate,
        json!({"revision":selected["revision"]}),
        StatusCode::CREATED,
    )
    .await;
    assert_eq!(sheet["state"]["level"], 7);
    assert_eq!(sheet["build"]["choices"][&group_four], json!([&first]));
    assert_eq!(score(&sheet, "ability.wis"), 13.0);
    assert_eq!(score(&sheet, "ability.dex"), 15.0);
    let sheet_path = path(
        current,
        &format!("characters/{}", sheet["id"].as_str().unwrap()),
    );
    let advancement = format!("{sheet_path}/advancement");
    let unlocked = expect(
        &app,
        &dm_cookie,
        Method::POST,
        &format!("{advancement}/unlock"),
        json!({"revision":sheet["revision"]}),
        StatusCode::OK,
    )
    .await;
    let mut next = sheet["build"].clone();
    next["classes"]
        .as_array_mut()
        .unwrap()
        .push(reference(PACK, CLASS));
    let intent = json!({
        "revision":unlocked["revision"],"advancementId":unlocked["lifecycle"]["advancement"]["id"],
        "build":next
    });
    let preview_path = format!("{advancement}/preview");
    let complete_path = format!("{advancement}/complete");
    let advance_options = expect(
        &app,
        &player_cookie,
        Method::POST,
        &preview_path,
        intent.clone(),
        StatusCode::OK,
    )
    .await;
    let group_eight = asi(&advance_options, 8)["id"].as_str().unwrap().to_owned();
    let options = option_ids(asi(&advance_options, 8));
    assert!(options.contains(&second.as_str()));
    assert!(options.contains(&modern.as_str()));
    let advance_with = |ids: &[&str]| {
        let mut input = intent.clone();
        input["build"]["choices"][&group_eight] = json!(ids);
        input
    };
    let double = advance_with(&[INCREASE, &second]);
    let preview = expect(
        &app,
        &player_cookie,
        Method::POST,
        &preview_path,
        double.clone(),
        StatusCode::OK,
    )
    .await;
    assert_eq!(preview["evaluation"]["complete"], false, "{preview}");
    assert!(
        preview["evaluation"]["issues"]
            .as_array()
            .unwrap()
            .iter()
            .any(|issue| { issue["path"] == group_eight && issue["code"] == "too_many_choices" }),
        "{preview}"
    );
    expect(
        &app,
        &player_cookie,
        Method::POST,
        &complete_path,
        double,
        StatusCode::BAD_REQUEST,
    )
    .await;

    let pending = advance_with(&[&second]);
    let allowed = expect(
        &app,
        &player_cookie,
        Method::POST,
        &preview_path,
        pending.clone(),
        StatusCode::OK,
    )
    .await;
    assert_eq!(allowed["evaluation"]["complete"], true, "{allowed}");
    assert_eq!(score(&allowed, "ability.con"), 15.0);
    let withdrawn = expect(
        &app,
        &dm_cookie,
        Method::PUT,
        &policy,
        policy_command(&on, false),
        StatusCode::OK,
    )
    .await;
    assert!(!withdrawn["legacyAsiFeats"].as_bool().unwrap_or(false));
    let rechecked = expect(
        &app,
        &player_cookie,
        Method::POST,
        &preview_path,
        pending.clone(),
        StatusCode::OK,
    )
    .await;
    assert_eq!(rechecked["evaluation"]["complete"], false, "{rechecked}");
    assert_eq!(option_ids(asi(&rechecked, 8)), [INCREASE]);
    expect(
        &app,
        &player_cookie,
        Method::POST,
        &complete_path,
        pending,
        StatusCode::BAD_REQUEST,
    )
    .await;

    let input = advance_with(&[INCREASE]);
    let committed = expect(
        &app,
        &player_cookie,
        Method::POST,
        &complete_path,
        input.clone(),
        StatusCode::OK,
    )
    .await;
    assert_eq!(committed["state"]["level"], 8);
    assert_eq!(committed["build"]["choices"][&group_four], json!([&first]));
    assert_eq!(
        committed["build"]["choices"][&group_eight],
        json!([INCREASE])
    );
    assert_eq!(score(&committed, "ability.wis"), 13.0);
    assert_eq!(score(&committed, "ability.dex"), 17.0);
    assert_eq!(score(&committed, "ability.con"), 14.0);
    let references = committed["references"].as_array().unwrap();
    assert_eq!(
        references
            .iter()
            .filter(|row| row["entryId"] == FIRST_FEAT)
            .count(),
        1
    );
    assert!(references.iter().all(|row| row["entryId"] != SECOND_FEAT));
    let replayed = expect(
        &app,
        &player_cookie,
        Method::POST,
        &complete_path,
        input,
        StatusCode::OK,
    )
    .await;
    assert_eq!(replayed, committed);
}
