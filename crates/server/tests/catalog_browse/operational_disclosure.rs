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
    const PREPARED: &str = "spell.scope.reserved-note";
    const REPEATED: &str = "magic-item.scope.repeated-relic";
    const FIRST_PATH: &str = "/levels/2/grants/0/entry/target";
    const SECOND_PATH: &str = "/levels/3/grants/0/entry/target";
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
    let mut repeated = entry(
        "magic-item",
        SRC,
        "repeated-relic",
        "Repeated Relic",
        json!({}),
    );
    let mut spell = entry(
        "spell",
        SRC,
        "reserved-note",
        "Reserved Note",
        json!({"level":1,"school":"abjuration","castingTime":{"amount":1,"unit":"action"},
            "range":{"kind":"self"},"components":{"verbal":true},
            "duration":{"kind":"instantaneous"},"concentration":false}),
    );
    for row in [&mut relic, &mut shared, &mut repeated, &mut spell] {
        row["visibility"] = json!("dm");
        row["availability"] = json!("operational");
    }
    let mut left = class("left", "First Class", &[ITEM, SHARED]);
    let mut right = class("right", "Other Class", &[SHARED]);
    let prepared =
        |owner| json!({"kind":"entry","entry":{"target":PREPARED},"preparedFor":{"target":owner}});
    for (row, owner) in [(&mut left, LEFT), (&mut right, RIGHT)] {
        row["data"]["levels"][1]["grants"]
            .as_array_mut()
            .unwrap()
            .push(prepared(owner));
    }
    let levels = left["data"]["levels"].as_array_mut().unwrap();
    for (level, quantity) in [(3, 1), (4, 2)] {
        levels.push(json!({"level":level,"grants":[
            {"kind":"entry","entry":{"target":REPEATED},"quantity":quantity}
        ]}));
    }
    levels[3]["grants"].as_array_mut().unwrap().extend([
        json!({"kind":"entry","entry":{"target":SHARED}}),
        prepared(LEFT),
    ]);
    let release = install(
        &app,
        &owner,
        pack(
            PACK,
            "1.0.0",
            vec![source(SRC, "2024", "demo")],
            vec![
                left,
                right,
                class("unacquired", "Unused Class", &[ITEM]),
                relic,
                shared,
                repeated,
                spell,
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
    assert_eq!(page["grants"].as_array().unwrap().len(), 9);
    assert!(!page.to_string().contains(UNACQUIRED));
    let command = |page: &Value, row: &Value, revealed| {
        json!({"source":row["source"],"target":row["target"],"path":row["path"],"revealed":revealed,
            "expectedSheetRevision":page["sheetRevision"],"expectedRecipientEpoch":page["recipientEpoch"]})
    };
    let operation = |page: &Value, source: &str, target: &str, revealed| {
        let row = page["grants"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["source"]["entryId"] == source && row["target"]["entryId"] == target)
            .unwrap();
        command(page, row, revealed)
    };
    let repeated_operation = |page: &Value, path: &str, revealed| {
        let row = page["grants"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| {
                row["source"]["entryId"] == LEFT
                    && row["target"]["entryId"] == REPEATED
                    && row["path"] == path
            })
            .unwrap();
        command(page, row, revealed)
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
    let mut wrong_path = repeated_operation(&page, FIRST_PATH, true);
    wrong_path["path"] = json!("/levels/1/grants/0/entry/target");
    assert_eq!(
        request(&app, &owner, Method::PUT, &scoped, wrong_path)
            .await
            .0,
        StatusCode::NOT_FOUND
    );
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
    for (from, to) in [
        (LEFT, ITEM),
        (LEFT, SHARED),
        (RIGHT, SHARED),
        (LEFT, PREPARED),
        (RIGHT, PREPARED),
    ] {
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

    let granted = get(&app, &owner, &scoped).await;
    assert_eq!(
        request(
            &app,
            &owner,
            Method::PUT,
            &scoped,
            operation(&granted, LEFT, SHARED, true)
        )
        .await
        .0,
        StatusCode::OK
    );

    // Reconstruct the pathless report format from a real acquired sheet. The
    // first class has multiple declared paths for each target, while the other
    // class has a unique path and independently disclosed it.
    let id = Uuid::parse_str(character).unwrap();
    let old_report: Value = sqlx::query_scalar(
        "SELECT evaluation FROM grimoria.character_sheets WHERE character_id=$1",
    )
    .bind(id)
    .fetch_one(&db)
    .await
    .unwrap();
    let mut legacy = old_report.clone();
    for field in ["grants", "alwaysPreparedSpells", "grantedSpells"] {
        for row in legacy[field].as_array_mut().into_iter().flatten() {
            let object = row.as_object_mut().unwrap();
            object.remove("grantPath");
            object.remove("grantLevel");
            for origin in object
                .get_mut("alsoGrantedBy")
                .and_then(Value::as_array_mut)
                .into_iter()
                .flatten()
            {
                origin.as_object_mut().unwrap().remove("grantPath");
            }
        }
    }
    let replace_report = |report| {
        sqlx::query("UPDATE grimoria.character_sheets SET evaluation=$2 WHERE character_id=$1")
            .bind(id)
            .bind(report)
            .execute(&db)
    };
    replace_report(legacy).await.unwrap();
    let projected = get(&app, &player, &sheet_url).await;
    for target in [SHARED, PREPARED] {
        let grant = projected["evaluation"]["grants"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["benefit"]["entry"]["entryId"] == target)
            .unwrap();
        assert_eq!(grant["source"]["entryId"], RIGHT, "{grant}");
        assert!(grant["alsoGrantedBy"].as_array().is_none_or(Vec::is_empty));
    }
    let prepared = projected["evaluation"]["alwaysPreparedSpells"]
        .as_array()
        .unwrap();
    assert_eq!(prepared.len(), 1, "{prepared:?}");
    assert_eq!(prepared[0]["source"]["entryId"], RIGHT);
    assert_eq!(prepared[0]["class"]["entryId"], RIGHT);
    replace_report(old_report).await.unwrap();
    let future = get(&app, &owner, &scoped).await;
    for target in [SHARED, PREPARED] {
        let row = future["grants"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| {
                row["source"]["entryId"] == LEFT
                    && row["target"]["entryId"] == target
                    && row["sourceLevel"] == 4
            })
            .unwrap();
        assert_eq!(
            request(
                &app,
                &owner,
                Method::PUT,
                &scoped,
                command(&future, row, true)
            )
            .await
            .0,
            StatusCode::OK
        );
    }

    let mut active = get(&app, &owner, &sheet_url).await;
    let page = get(&app, &owner, &scoped).await;
    // Consent for a future level cannot satisfy the earlier acquisition.
    let (status, consent) = request(
        &app,
        &owner,
        Method::PUT,
        &scoped,
        repeated_operation(&page, SECOND_PATH, true),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{consent}");
    for (level, path, other) in [(5, FIRST_PATH, SECOND_PATH), (6, SECOND_PATH, FIRST_PATH)] {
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
        let attempt = json!({"revision":unlocked["revision"],"advancementId":unlocked["lifecycle"]["advancement"]["id"],"build":build});
        let page = get(&app, &owner, &scoped).await;
        if level == 6 {
            let (status, revoked) = request(
                &app,
                &owner,
                Method::PUT,
                &scoped,
                repeated_operation(&page, path, false),
            )
            .await;
            assert_eq!(status, StatusCode::OK, "{revoked}");
        }
        assert!(
            page["grants"]
                .as_array()
                .unwrap()
                .iter()
                .any(|row| row["path"] == other
                    && row["target"]["entryId"] == REPEATED
                    && row["revealed"] == true)
        );
        let (status, blocked) =
            request(&app, &player, Method::POST, &preview, attempt.clone()).await;
        assert_eq!(status, StatusCode::OK, "{blocked}");
        assert_eq!(blocked["evaluation"]["complete"], false, "{blocked}");
        let (status, receipt) = request(
            &app,
            &owner,
            Method::PUT,
            &scoped,
            repeated_operation(&page, path, true),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{receipt}");
        let (status, completed) = request(
            &app,
            &player,
            Method::POST,
            &format!("{context}/advancement/complete"),
            attempt,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{completed}");
        assert_eq!(completed["state"]["level"], level);
        active = completed;
    }
    let owned = get(&app, &player, &inventory).await;
    let owned_id = |quantity| {
        owned["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["quantity"] == quantity && row["reference"]["entryId"] == REPEATED)
            .unwrap()["id"]
            .clone()
    };
    let first = owned_id(1);
    let second = owned_id(2);
    assert_ne!(first, second);
    let page = get(&app, &owner, &scoped).await;
    assert_eq!(
        request(
            &app,
            &owner,
            Method::PUT,
            &scoped,
            repeated_operation(&page, FIRST_PATH, false)
        )
        .await
        .0,
        StatusCode::OK
    );
    let owned = get(&app, &player, &inventory).await;
    let by_id = |id: &Value| {
        owned["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| &row["id"] == id)
            .unwrap()
    };
    assert_eq!(by_id(&first)["quantity"], 1);
    assert!(by_id(&first)["reference"].is_null());
    assert_eq!(by_id(&second)["reference"]["entryId"], REPEATED);
    let projected = get(&app, &player, &sheet_url).await;
    let matching: Vec<_> = projected["evaluation"]["grants"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|row| row["benefit"]["entry"]["entryId"] == REPEATED)
        .collect();
    assert_eq!(matching.len(), 1, "{matching:?}");
    assert_eq!(matching[0]["grantPath"], SECOND_PATH);
    assert_eq!(matching[0]["benefit"]["quantity"], 2);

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
