use super::*;

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn private_provider_disclosure_is_bound_to_an_acquired_edge_and_membership_epoch(db: PgPool) {
    grimoria_storage::migrate(db.connect_options().to_url_lossy().as_str())
        .await
        .unwrap();
    let app = grimoria_server::platform::router(db.clone());
    let (dm, owner) = account(&db, "owner").await;
    let (recipient, player) = account(&db, "member").await;
    let (other, _) = account(&db, "member").await;
    let campaign = campaign_with_members(&db, dm, recipient, other).await;
    let base = format!("/api/v1/campaigns/{campaign}");
    sqlx::query("INSERT INTO grimoria.campaign_modules(campaign_id,module_id,enabled) VALUES($1,'character-builder',true)")
        .bind(campaign).execute(&db).await.unwrap();

    const PACK: &str = "fixture.scope";
    const SRC: &str = "scope";
    const LEFT: &str = "class.scope.left";
    const RIGHT: &str = "class.scope.right";
    const UNACQUIRED: &str = "class.scope.unacquired";
    const ITEM: &str = "magic-item.scope.private-relic";
    const SHARED: &str = "feature.scope.shared-recollection";
    const AMBIGUOUS: &str = "magic-item.scope.ambiguous-relic";
    let class = |slug, name, targets: &[&str]| {
        entry(
            "class",
            SRC,
            slug,
            name,
            json!({"hitDie":"d8",
        "levels":[{"level":1},{"level":2,"grants":targets.iter()
            .map(|id| json!({"kind":"entry","entry":{"target":id}})).collect::<Vec<_>>()}]}),
        )
    };
    let mut relic = entry(
        "magic-item",
        SRC,
        "private-relic",
        "Private Relic",
        json!({"charges":{"maximum":3,"recharge":"none"}}),
    );
    let mut shared = entry(
        "feature",
        SRC,
        "shared-recollection",
        "Shared Recollection",
        json!({}),
    );
    let mut ambiguous = entry(
        "magic-item",
        SRC,
        "ambiguous-relic",
        "Ambiguous Relic",
        json!({}),
    );
    for row in [&mut relic, &mut shared, &mut ambiguous] {
        row["visibility"] = json!("dm");
        row["availability"] = json!("operational");
    }
    let mut left = class("left", "First Class", &[ITEM, SHARED]);
    let levels = left["data"]["levels"].as_array_mut().unwrap();
    for (level, quantity) in [(3, 1), (4, 2)] {
        levels.push(json!({"level":level,"grants":[
            {"kind":"entry","entry":{"target":AMBIGUOUS},"quantity":quantity}
        ]}));
    }
    let release = install(
        &app,
        &owner,
        pack(
            PACK,
            "1.0.0",
            vec![source(SRC, "2024", "demo")],
            vec![
                left,
                class("right", "Other Class", &[SHARED]),
                class("unacquired", "Unused Class", &[ITEM]),
                relic,
                shared,
                ambiguous,
                entry(
                    "species",
                    SRC,
                    "origin",
                    "Synthetic Origin",
                    json!({"size":["medium"]}),
                ),
                entry(
                    "background",
                    SRC,
                    "background",
                    "Synthetic Background",
                    json!({"originAbilityIncreases":"none"}),
                ),
            ],
        ),
    )
    .await;
    assert_eq!(
        request(
            &app,
            &owner,
            Method::PUT,
            &format!("{base}/catalog/lock"),
            json!({"ruleset":"2024","releaseIds":[release]})
        )
        .await
        .0,
        StatusCode::OK
    );

    let drafts = format!("{base}/builder/drafts");
    let (status, draft) = request(
        &app,
        &player,
        Method::POST,
        &drafts,
        json!({"mode":"guided","name":"Build"}),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{draft}");
    let draft_url = format!("{drafts}/{}", draft["id"].as_str().unwrap());
    let mut build = json!({"species":reference(PACK,"species.scope.origin"),"background":reference(PACK,"background.scope.background"),
        "classes":[reference(PACK,LEFT),reference(PACK,RIGHT)],
        "abilities":{"method":"standard-array","scores":{"str":15,"dex":14,"con":13,"int":12,"wis":10,"cha":8}}});
    let (_, ready) = request(
        &app,
        &player,
        Method::PUT,
        &draft_url,
        json!({"revision":draft["revision"],"name":"Build","targetLevel":2,"build":build}),
    )
    .await;
    assert_eq!(ready["evaluation"]["complete"], true, "{ready}");
    let (status, sheet) = request(
        &app,
        &player,
        Method::POST,
        &format!("{draft_url}/activate"),
        json!({"revision":ready["revision"]}),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{sheet}");
    let character = sheet["id"].as_str().unwrap();
    let context = format!("{base}/characters/{character}");
    let scoped = format!("{context}/catalog/operational-grants");
    let sheet_url = format!("{context}/sheet");
    let page = get(&app, &owner, &scoped).await;
    assert_eq!(
        request(&app, &player, Method::GET, &scoped, Value::Null)
            .await
            .0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(page["grants"].as_array().unwrap().len(), 3);
    assert!(!page.to_string().contains(UNACQUIRED));
    assert!(!page.to_string().contains(AMBIGUOUS));
    let operation = |page: &Value, source: &str, target: &str, revealed| {
        let row = page["grants"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["source"]["entryId"] == source && row["target"]["entryId"] == target)
            .unwrap();
        json!({"source":row["source"],"target":row["target"],"path":row["path"],"revealed":revealed,
            "expectedSheetRevision":page["sheetRevision"],"expectedRecipientEpoch":page["recipientEpoch"]})
    };
    let mut guessed = operation(&page, LEFT, ITEM, true);
    guessed["source"]["entryId"] = json!(UNACQUIRED);
    assert_eq!(
        request(&app, &owner, Method::PUT, &scoped, guessed).await.0,
        StatusCode::NOT_FOUND
    );
    let mut stale = operation(&page, LEFT, ITEM, true);
    stale["target"]["revision"] = json!(2);
    assert_eq!(
        request(&app, &owner, Method::PUT, &scoped, stale).await.0,
        StatusCode::NOT_FOUND
    );
    for index in [2, 3] {
        let mut ambiguous = operation(&page, LEFT, ITEM, true);
        ambiguous["target"]["entryId"] = json!(AMBIGUOUS);
        ambiguous["path"] = json!(format!("/levels/{index}/grants/0/entry/target"));
        assert_eq!(
            request(&app, &owner, Method::PUT, &scoped, ambiguous)
                .await
                .0,
            StatusCode::NOT_FOUND
        );
    }
    assert_eq!(
        request(
            &app,
            &player,
            Method::PUT,
            &scoped,
            operation(&page, LEFT, ITEM, true)
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );
    let global = format!("{base}/catalog/entries/{ITEM}/revelations?releaseId={release}");
    assert_eq!(
        request(&app, &owner, Method::GET, &global, Value::Null)
            .await
            .0,
        StatusCode::NOT_FOUND
    );

    let active = get(&app, &owner, &sheet_url).await;
    let (status, unlocked) = request(
        &app,
        &owner,
        Method::POST,
        &format!("{context}/advancement/unlock"),
        json!({"revision":active["revision"]}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{unlocked}");
    build["classes"]
        .as_array_mut()
        .unwrap()
        .push(reference(PACK, LEFT));
    let advance = json!({"revision":unlocked["revision"],"advancementId":unlocked["lifecycle"]["advancement"]["id"],"build":build});
    let preview = format!("{context}/advancement/preview");
    let (status, blocked) = request(&app, &player, Method::POST, &preview, advance.clone()).await;
    assert_eq!(status, StatusCode::OK, "{blocked}");
    assert_eq!(blocked["evaluation"]["complete"], false);
    assert!(!blocked.to_string().contains(ITEM));
    let page = get(&app, &owner, &scoped).await;
    for (from, to) in [(LEFT, ITEM), (LEFT, SHARED), (RIGHT, SHARED)] {
        let command = operation(&page, from, to, true);
        let (status, receipt) = request(&app, &owner, Method::PUT, &scoped, command.clone()).await;
        assert_eq!(status, StatusCode::OK, "{receipt}");
        assert_eq!(receipt["target"], command["target"]);
        assert!(!receipt["receiptId"].is_null());
        let (_, retry) = request(&app, &owner, Method::PUT, &scoped, command).await;
        assert_eq!(retry, receipt);
    }
    let (status, allowed) = request(&app, &player, Method::POST, &preview, advance.clone()).await;
    assert_eq!(status, StatusCode::OK, "{allowed}");
    assert_eq!(allowed["evaluation"]["complete"], true, "{allowed}");
    let (status, third) = request(
        &app,
        &player,
        Method::POST,
        &format!("{context}/advancement/complete"),
        advance,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{third}");
    assert_eq!(third["state"]["level"], 3);

    let (status, unlocked) = request(
        &app,
        &owner,
        Method::POST,
        &format!("{context}/advancement/unlock"),
        json!({"revision":third["revision"]}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{unlocked}");
    build["classes"]
        .as_array_mut()
        .unwrap()
        .push(reference(PACK, RIGHT));
    let (status,fourth)=request(&app,&player,Method::POST,&format!("{context}/advancement/complete"),json!({
        "revision":unlocked["revision"],"advancementId":unlocked["lifecycle"]["advancement"]["id"],"build":build
    })).await;
    assert_eq!(status, StatusCode::OK, "{fourth}");
    assert_eq!(fourth["state"]["level"], 4);
    let inventory = format!("{context}/inventory");
    let carried = get(&app, &player, &inventory).await;
    let carried_item = carried["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["reference"]["entryId"] == ITEM)
        .unwrap();
    let item_id = carried_item["id"].clone();
    let balance = carried_item["gear"]["charges"]["current"].clone();
    let page = get(&app, &owner, &scoped).await;
    for target in [ITEM, SHARED] {
        assert_eq!(
            request(
                &app,
                &owner,
                Method::PUT,
                &scoped,
                operation(&page, LEFT, target, false)
            )
            .await
            .0,
            StatusCode::OK
        );
    }
    let visible = get(&app, &player, &sheet_url).await;
    assert!(!visible.to_string().contains(ITEM));
    assert!(visible.to_string().contains(SHARED));
    let hidden = get(&app, &player, &inventory).await;
    assert_eq!(hidden["items"][0]["id"], item_id);
    assert!(
        hidden["items"][0]["reference"].is_null()
            && hidden["items"][0]["gear"]["charges"].is_null()
    );
    assert_eq!(
        request(
            &app,
            &owner,
            Method::PUT,
            &scoped,
            operation(&page, LEFT, ITEM, true)
        )
        .await
        .0,
        StatusCode::OK
    );
    let refreshed = get(&app, &player, &inventory).await;
    assert_eq!(refreshed["items"][0]["gear"]["charges"]["current"], balance);
    assert_eq!(refreshed["items"][0]["id"], item_id);

    let old_epoch = get(&app, &owner, &scoped).await;
    sqlx::query("UPDATE grimoria.memberships SET joined_at=joined_at+interval '1 second' WHERE campaign_id=$1 AND account_id=$2")
        .bind(campaign).bind(recipient).execute(&db).await.unwrap();
    assert_eq!(
        request(
            &app,
            &owner,
            Method::PUT,
            &scoped,
            operation(&old_epoch, LEFT, ITEM, true)
        )
        .await
        .0,
        StatusCode::CONFLICT
    );
    assert!(
        !get(&app, &player, &inventory)
            .await
            .to_string()
            .contains(ITEM)
    );
    let new_epoch = get(&app, &owner, &scoped).await;
    assert_ne!(old_epoch["recipientEpoch"], new_epoch["recipientEpoch"]);
    assert!(
        new_epoch["grants"]
            .as_array()
            .unwrap()
            .iter()
            .all(|row| row["revealed"] == false)
    );
}
