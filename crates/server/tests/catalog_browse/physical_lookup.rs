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
    let (status, lock) = request(
        &app,
        &owner,
        Method::PUT,
        &format!("{path}/lock"),
        json!({"ruleset":"2024","releaseIds":[release]}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{lock}");
    let item = format!("{path}/entries/table.wayfinder.paths");

    let public = get(&app, &player, &item).await;
    assert_eq!(public["canLookupPhysicalTotal"], false);
    assert_eq!(public["data"]["rows"].as_array().unwrap().len(), 3);
    assert!(!public.to_string().contains("Passaggio riservato"));
    assert_eq!(public["data"]["columns"][0], "Tiro · Totale");
    assert_eq!(public["data"]["notes"].as_array().unwrap().len(), 1);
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
