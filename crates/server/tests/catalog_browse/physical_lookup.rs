use super::*;

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn physical_table_lookup_keeps_revision_scope_intervals_and_private_rows(db: PgPool) {
    grimoria_storage::migrate(db.connect_options().to_url_lossy().as_str())
        .await
        .unwrap();
    let app = grimoria_server::platform::router(db.clone());
    let (dm, owner) = account(&db, "owner").await;
    let (recipient, player) = account(&db, "member").await;
    let (other, _) = account(&db, "member").await;
    let campaign = campaign_with_members(&db, dm, recipient, other).await;
    let path = format!("/api/v1/campaigns/{campaign}/catalog");
    let fixture: Value = serde_json::from_str(include_str!(
        "../../../../contracts/compendium/domains/table.fixture.json"
    ))
    .unwrap();
    let mut fixture = fixture;
    fixture["entries"][0]["data"]["rows"][2]["houseRuleBounds"] = json!({"min":0,"max":0});
    let release = install(&app, &owner, fixture.clone()).await;
    let mixed_pack: Value = serde_json::from_str(include_str!(
        "../../../../contracts/compendium/domains/table-reference.fixture.json"
    ))
    .unwrap();
    let mixed_release = install(&app, &owner, mixed_pack).await;
    let (status, lock) = request(
        &app,
        &owner,
        Method::PUT,
        &format!("{path}/lock"),
        json!({"ruleset":"2024","releaseIds":[release, mixed_release]}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{lock}");
    let item = format!("{path}/entries/table.wayfinder.paths");

    let public = get(&app, &player, &item).await;
    assert_eq!(public["canLookupPhysicalTotal"], false);
    assert_eq!(public["data"]["rows"].as_array().unwrap().len(), 4);
    assert!(!public.to_string().contains("Passaggio riservato"));
    assert_eq!(public["data"]["columns"][0], "Tiro · Totale");
    assert_eq!(
        public["data"]["rows"][3]["bounds"],
        json!({"min":6,"max":10})
    );
    assert!(public["data"]["rows"][3].get("references").is_none());
    let protected = request(
        &app,
        &player,
        Method::GET,
        &format!("{item}?physicalTotal=6"),
        Value::Null,
    )
    .await;
    assert_eq!(protected.0, StatusCode::FORBIDDEN);
    assert!(!protected.1.to_string().contains("Passaggio riservato"));

    for (total, row) in [
        (i32::MIN, Some(1)),
        (-1, Some(1)),
        (1, Some(2)),
        (4, Some(2)),
        (5, None),
        (6, Some(3)),
        (10, Some(3)),
        (11, Some(0)),
        (i32::MAX, Some(0)),
    ] {
        let response = get(
            &app,
            &owner,
            &format!("{item}?releaseId={release}&revision=1&physicalTotal={total}"),
        )
        .await;
        assert_eq!(
            response["physicalLookupResult"],
            json!({"total":total,"rowIndex":row})
        );
        if row == Some(3) {
            assert_eq!(
                response["data"]["rows"][3]["cells"][1],
                "Passaggio riservato"
            );
            assert_eq!(response["data"]["notes"].as_array().unwrap().len(), 1);
        }
    }

    let policy = get(
        &app,
        &owner,
        &format!("{item}?releaseId={release}&revision=1&physicalTotal=0"),
    )
    .await;
    assert_eq!(
        policy["physicalLookupResult"],
        json!({"total":0,"rowIndex":2,"houseRule":true})
    );
    assert_eq!(policy["data"]["rows"][2]["cells"][0], "Da 1 a 4");
    let legacy = format!("{path}/entries/table.wayfinder.archive");
    let old_data = get(&app, &owner, &legacy).await;
    assert!(old_data.get("canLookupPhysicalTotal").is_none());
    assert_eq!(
        old_data["data"]["rows"][0]["roll"],
        json!({"min":1,"max":20})
    );
    assert_eq!(
        request(
            &app,
            &owner,
            Method::GET,
            &format!("{legacy}?physicalTotal=1"),
            Value::Null
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    let mixed = format!(
        "{path}/entries/table.patrol.stations?releaseId={mixed_release}&revision=1&lang=en"
    );
    let display = get(&app, &player, &mixed).await;
    assert_eq!(display["data"]["rows"][0]["referenceOnly"], true);
    assert!(!display.to_string().contains("Cancello"));
    assert_eq!(
        request(
            &app,
            &player,
            Method::GET,
            &format!("{mixed}&physicalTotal=1"),
            Value::Null
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );
    for (total, row) in [
        (0, None),
        (1, Some(1)),
        (2, Some(1)),
        (3, Some(2)),
        (4, Some(2)),
        (5, None),
    ] {
        let response = get(&app, &owner, &format!("{mixed}&physicalTotal={total}")).await;
        assert_eq!(
            response["physicalLookupResult"],
            json!({"total":total,"rowIndex":row})
        );
        assert_eq!(response["data"]["rows"][0]["cells"][1], "Cancello");
    }

    let mut conflicting = fixture;
    conflicting["entries"][0]["data"]["rows"][0]["bounds"]
        .as_object_mut()
        .unwrap()
        .remove("minExclusive");
    let (status, report) = request(
        &app,
        &owner,
        Method::POST,
        "/api/v1/admin/catalog/validate",
        conflicting,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{report}");
    assert_eq!(report["valid"], false);
    assert!(
        report
            .to_string()
            .contains("overlapping_physical_intervals"),
        "{report}"
    );
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn table_rows_keep_source_coordinates_with_legacy_and_restricted_references(db: PgPool) {
    grimoria_storage::migrate(db.connect_options().to_url_lossy().as_str())
        .await
        .unwrap();
    let app = grimoria_server::platform::router(db.clone());
    let (dm, owner) = account(&db, "owner").await;
    let (recipient, player) = account(&db, "member").await;
    let (other, _) = account(&db, "member").await;
    let campaign = campaign_with_members(&db, dm, recipient, other).await;
    let path = format!("/api/v1/campaigns/{campaign}/catalog");
    let old = "rule.past.sun";
    let secret = "rule.modern.secret";
    let known = "rule.modern.signpost";
    let table = "table.modern.landmarks";
    let first = json!({"cells":["1", "Earlier road"], "bounds":{"min":1,"max":1},
        "roll":{"min":1,"max":1}, "references":[{"target":old}]});
    let second = json!({"cells":["2 via SECRET-CLAUSE", "Hidden Vault {@rule SECRET-CLAUSE}"],
        "bounds":{"min":2,"max":2}, "houseRuleBounds":{"min":0,"max":0},
        "references":[{"target":secret},{"target":known}]});
    let third = json!({"cells":["3", "Open crossroads"], "bounds":{"min":3,"max":3},
        "references":[{"target":known}]});
    let landmarks = json!({"id":table,"kind":"table","source":"modern","revision":1,
        "visibility":"public","relations":[{"kind":"references","target":old},{"kind":"references","target":secret}],
        "translations":{"en":{"name":"Landmarks","description":"Earlier road. Hidden Vault {@rule SECRET-CLAUSE}. Open crossroads."}},
        "data":{"columns":["Total","Landmark"],"physicalLookup":{"version":1},
            "notes":["Hidden Vault opens via SECRET-CLAUSE."],"rows":[first,second,third]}});
    let mut hidden = rule("modern", "secret", "Hidden Vault");
    hidden["visibility"] = json!("dm");
    let release = install(
        &app,
        &owner,
        pack(
            "fixture.table-sources",
            "1.0.0",
            vec![
                source("past", "2014", "phb"),
                source("modern", "2024", "phb"),
            ],
            vec![
                rule("past", "sun", "Earlier road"),
                hidden,
                rule("modern", "signpost", "Open crossroads"),
                landmarks,
            ],
        ),
    )
    .await;
    let (status, lock) = request(
        &app,
        &owner,
        Method::PUT,
        &format!("{path}/lock"),
        json!({"ruleset":"2024","releaseIds":[release]}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{lock}");

    // An individually pinned historical link must not reappear in an active table.
    sqlx::query("INSERT INTO grimoria.catalog_references(id,campaign_id,account_id,consumer,release_id,entry_id,revision)
        VALUES($1,$2,$3,'Scheda precedente',$4,$5,1)")
        .bind(Uuid::new_v4()).bind(campaign).bind(recipient).bind(release).bind(old).execute(&db).await.unwrap();
    let item =
        format!("{path}/entries/{table}?releaseId={release}&revision=1&lang=en&includeLinks=true");
    let public = get(&app, &player, &item).await;
    let rows = public["data"]["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0]["cells"], first["cells"]);
    assert_eq!(rows[0]["bounds"], first["bounds"]);
    assert_eq!(rows[0]["roll"], first["roll"]);
    assert!(rows[0].get("references").is_none());
    assert_eq!(rows[1]["cells"], json!(["", "Restricted outcome"]));
    assert_eq!(rows[1]["bounds"], second["bounds"]);
    assert_eq!(rows[1]["houseRuleBounds"], second["houseRuleBounds"]);
    assert_eq!(rows[1]["references"], json!([{"target":known}]));
    assert_eq!(rows[2], third);
    assert_eq!(public["links"].as_array().unwrap().len(), 1);
    assert_eq!(public["links"][0]["target"], known);
    let public_text = public.to_string();
    for datum in [secret, old, "Hidden Vault", "SECRET-CLAUSE"] {
        assert!(!public_text.contains(datum), "{public}");
    }
    assert_eq!(public["canLookupPhysicalTotal"], false);
    assert_eq!(
        request(
            &app,
            &player,
            Method::GET,
            &format!("{item}&physicalTotal=1"),
            Value::Null
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );

    for (total, outcome) in [
        (0, json!({"total":0,"rowIndex":1,"houseRule":true})),
        (1, json!({"total":1,"rowIndex":0})),
        (2, json!({"total":2,"rowIndex":1})),
        (3, json!({"total":3,"rowIndex":2})),
        (4, json!({"total":4,"rowIndex":null})),
    ] {
        let master = get(&app, &owner, &format!("{item}&physicalTotal={total}")).await;
        assert_eq!(master["physicalLookupResult"], outcome);
        assert_eq!(master["data"]["rows"].as_array().unwrap().len(), 3);
        assert_eq!(master["data"]["rows"][0]["cells"], first["cells"]);
        assert!(master["data"]["rows"][0].get("references").is_none());
        assert_eq!(master["data"]["rows"][1], second);
        assert!(
            master["description"]
                .as_str()
                .unwrap()
                .contains("Hidden Vault")
        );
        let linked = master["links"].as_array().unwrap();
        assert_eq!(linked.len(), 2);
        assert!(linked.iter().any(|link| link["target"] == secret));
        assert!(linked.iter().any(|link| link["target"] == known));
    }
}
