use super::*;

#[path = "operational_disclosure.rs"]
mod disclosure;

fn entry(kind: &str, source: &str, slug: &str, name: &str, data: Value) -> Value {
    let mut entry = rule(source, slug, name);
    entry["id"] = json!(format!("{kind}.{source}.{slug}"));
    entry["kind"] = json!(kind);
    entry["data"] = data;
    entry
}

fn reference(pack: &str, id: &str) -> Value {
    json!({"entryId":id,"packId":pack,"packVersion":"1.0.0","revision":1})
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn operational_references_follow_acquired_grants_without_becoming_catalog_roots(db: PgPool) {
    grimoria_storage::migrate(db.connect_options().to_url_lossy().as_str())
        .await
        .unwrap();
    let app = grimoria_server::platform::router(db.clone());
    let (dm, owner) = account(&db, "owner").await;
    let (recipient, player) = account(&db, "member").await;
    let (other, peer) = account(&db, "member").await;
    let campaign = campaign_with_members(&db, dm, recipient, other).await;
    let base = format!("/api/v1/campaigns/{campaign}");
    sqlx::query("INSERT INTO grimoria.campaign_modules(campaign_id,module_id,enabled) VALUES($1,'character-builder',true)")
        .bind(campaign).execute(&db).await.unwrap();

    let leaf_id = "language.grantleaf.hidden-vocabulary";
    let canonical_id = "language.grantleaf.visible-vocabulary";
    let grant_id = "feature.grantrelay.hidden-training";
    let disallowed_root = "species.grantrelay.hidden-origin";
    let anchor_id = "species.grantorigin.origin";
    let pictured = "assets/training.webp";
    let mut leaf = entry(
        "language",
        "grantleaf",
        "hidden-vocabulary",
        "Hidden Vocabulary",
        json!({}),
    );
    leaf["availability"] = json!("operational");
    let canonical = entry(
        "language",
        "grantleaf",
        "visible-vocabulary",
        "Visible Vocabulary",
        json!({}),
    );
    let leaf_pack = pack(
        "fixture.grantleaf",
        "1.0.0",
        vec![source("grantleaf", "2024", "demo")],
        vec![leaf, canonical],
    );
    let leaf_release = install(&app, &owner, leaf_pack).await;

    let mut relay = entry(
        "feature",
        "grantrelay",
        "hidden-training",
        "Hidden Training",
        json!({"grants":[
            {"kind":"entry","entry":{"target":leaf_id}}, {"kind":"entry","entry":{"target":canonical_id}}
        ]}),
    );
    relay["availability"] = json!("operational");
    relay["visibility"] = json!("dm");
    relay["illustrations"] = json!([{"path":pictured,"alt":{"en":"Synthetic training card"}}]);
    let mut hidden_origin = entry(
        "species",
        "grantrelay",
        "hidden-origin",
        "Hidden Origin",
        json!({"size":["medium"],"movement":[{"mode":"walk","feet":30}]}),
    );
    hidden_origin["availability"] = json!("operational");
    let mut relay_pack = pack(
        "fixture.grantrelay",
        "1.0.0",
        vec![source("grantrelay", "2024", "demo")],
        vec![relay, hidden_origin],
    );
    relay_pack["manifest"]["dependencies"] = json!([{"id":"fixture.grantleaf","version":"1.0.0"}]);
    let relay_release = install(
        &app,
        &owner,
        illustrated_archive(
            relay_pack,
            &[(pictured, image_bytes(image::ImageFormat::WebP, 22))],
        ),
    )
    .await;

    let mut anchor = entry(
        "species",
        "grantorigin",
        "origin",
        "Public Origin",
        json!({
            "size":["medium"],"movement":[{"mode":"walk","feet":30}],"grants":[{"kind":"entry","entry":{"target":grant_id}}]
        }),
    );
    anchor["relations"] = json!([{"kind":"references","target":disallowed_root}]);
    let class = entry(
        "class",
        "grantorigin",
        "class",
        "Public Class",
        json!({"hitDie":"d8","levels":[{"level":1}]}),
    );
    let background = entry(
        "background",
        "grantorigin",
        "background",
        "Public Background",
        json!({"originAbilityIncreases":"none"}),
    );
    let mut origin_pack = pack(
        "fixture.grantorigin",
        "1.0.0",
        vec![source("grantorigin", "2024", "demo")],
        vec![anchor, class, background],
    );
    origin_pack["manifest"]["dependencies"] =
        json!([{"id":"fixture.grantrelay","version":"1.0.0"}]);
    let origin_release = install(&app, &owner, origin_pack).await;

    let lock_url = format!("{base}/catalog/lock");
    let select = |release_ids: Vec<Uuid>| json!({"ruleset":"2024","releaseIds":release_ids});
    assert_eq!(
        request(
            &app,
            &owner,
            Method::PUT,
            &lock_url,
            select(vec![origin_release, relay_release])
        )
        .await
        .0,
        StatusCode::CONFLICT
    );
    assert_eq!(
        request(
            &app,
            &owner,
            Method::PUT,
            &lock_url,
            select(vec![origin_release, relay_release, leaf_release])
        )
        .await
        .0,
        StatusCode::OK
    );

    let entries = format!("{base}/catalog/entries");
    for who in [&owner, &player, &peer] {
        let all = get(&app, who, &format!("{base}/catalog/search")).await;
        assert_eq!(all["total"], 4);
        for id in [grant_id, leaf_id, disallowed_root] {
            assert!(!all.to_string().contains(id));
        }
        let anchor = get(
            &app,
            who,
            &format!("{entries}/{anchor_id}?includeLinks=true"),
        )
        .await;
        assert!(
            !anchor.to_string().contains(grant_id) && !anchor.to_string().contains(disallowed_root)
        );
        let known = get(&app, who, &format!("{entries}/{canonical_id}")).await;
        assert_eq!(known["name"], "Visible Vocabulary");
        let builder = get(&app, who, &format!("{base}/builder/catalog?kind=species")).await;
        assert!(!builder.to_string().contains(disallowed_root));
        for url in [
            format!("{entries}/{grant_id}"),
            format!("{entries}/{grant_id}?releaseId={relay_release}&revision=1"),
            format!("{entries}/{grant_id}/illustrations/0?releaseId={relay_release}&revision=1"),
            format!("{entries}/{leaf_id}?packId=fixture.grantleaf&packVersion=1.0.0&revision=1"),
        ] {
            assert_eq!(
                request(&app, who, Method::GET, &url, Value::Null).await.0,
                StatusCode::NOT_FOUND,
                "{url}"
            );
        }
    }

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
    let mut changes = json!({"revision":draft["revision"],"name":"Build","build":{
        "species":reference("fixture.grantorigin",anchor_id),
        "background":reference("fixture.grantorigin","background.grantorigin.background"),
        "classes":[reference("fixture.grantorigin","class.grantorigin.class")],
        "abilities":{"method":"standard-array","scores":{"str":15,"dex":14,"con":13,"int":12,"wis":10,"cha":8}}
    }});
    let (status, invisible) =
        request(&app, &player, Method::PUT, &draft_url, changes.clone()).await;
    assert_eq!(status, StatusCode::OK, "{invisible}");
    assert!(!invisible.to_string().contains(grant_id) && !invisible.to_string().contains(leaf_id));
    assert!(
        invisible["evaluation"]["issues"]
            .as_array()
            .unwrap()
            .iter()
            .any(|issue| issue["code"] == "grant_unavailable")
    );

    // A contextual reveal is independent of ordinary catalog lookup.
    sqlx::query("INSERT INTO grimoria.catalog_entry_revelations(campaign_id,account_id,release_id,entry_id,membership_joined_at)
                 SELECT campaign_id,account_id,$3,$4,joined_at FROM grimoria.memberships WHERE campaign_id=$1 AND account_id=$2")
        .bind(campaign).bind(recipient).bind(relay_release).bind(grant_id).execute(&db).await.unwrap();
    let exposed = get(&app, &player, &draft_url).await;
    assert_eq!(exposed["evaluation"]["complete"], true, "{exposed}");
    let granted = exposed["evaluation"]["references"].as_array().unwrap();
    assert!(granted.contains(&reference("fixture.grantrelay", grant_id)));
    assert!(granted.contains(&reference("fixture.grantleaf", leaf_id)));
    assert!(granted.contains(&reference("fixture.grantleaf", canonical_id)));
    assert!(!exposed.to_string().contains(disallowed_root));

    let (status, sheet) = request(
        &app,
        &player,
        Method::POST,
        &format!("{draft_url}/activate"),
        json!({"revision":exposed["revision"]}),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{sheet}");
    let sheet_url = format!("{base}/characters/{}/sheet", sheet["id"].as_str().unwrap());
    let active = get(&app, &player, &sheet_url).await;
    assert!(
        active["references"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["entryId"] == leaf_id),
        "{active}"
    );
    assert!(
        active["evaluation"]["grants"]
            .as_array()
            .unwrap()
            .iter()
            .any(|grant| grant["benefit"]["kind"] == "proficiency"
                && grant["benefit"]["entry"]["entryId"] == leaf_id
                && grant["source"]["entryId"] == grant_id
                && grant["grantPath"] == "/grants/0/entry/target"),
        "{active}"
    );
    for url in [
        format!("{entries}/{grant_id}?releaseId={relay_release}&revision=1"),
        format!("{entries}/{grant_id}/illustrations/0?releaseId={relay_release}&revision=1"),
    ] {
        assert_eq!(
            request(&app, &player, Method::GET, &url, Value::Null)
                .await
                .0,
            StatusCode::NOT_FOUND,
            "{url}"
        );
    }
    assert_eq!(
        request(&app, &owner, Method::PUT, &lock_url, select(vec![]))
            .await
            .0,
        StatusCode::OK
    );
    assert!(
        get(&app, &player, &sheet_url)
            .await
            .to_string()
            .contains(leaf_id)
    );
    assert_eq!(
        request(
            &app,
            &player,
            Method::GET,
            &format!("{entries}/{leaf_id}?releaseId={leaf_release}&revision=1"),
            Value::Null
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );

    // Revoke the relay while leaving the transitive leaf public.
    sqlx::query("DELETE FROM grimoria.catalog_entry_revelations WHERE campaign_id=$1 AND account_id=$2 AND release_id=$3 AND entry_id=$4")
        .bind(campaign).bind(recipient).bind(relay_release).bind(grant_id).execute(&db).await.unwrap();
    let revoked = get(&app, &player, &sheet_url).await;
    assert!(
        !revoked.to_string().contains(grant_id) && !revoked.to_string().contains(leaf_id),
        "{revoked}"
    );

    assert_eq!(
        request(
            &app,
            &owner,
            Method::PUT,
            &lock_url,
            select(vec![origin_release, relay_release, leaf_release])
        )
        .await
        .0,
        StatusCode::OK
    );
    let (status, attempt) = request(
        &app,
        &player,
        Method::POST,
        &drafts,
        json!({"mode":"guided","name":"Guess"}),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{attempt}");
    changes["revision"] = attempt["revision"].clone();
    changes["build"]["species"] = reference("fixture.grantrelay", disallowed_root);
    let (_, attempt) = request(
        &app,
        &player,
        Method::PUT,
        &format!("{drafts}/{}", attempt["id"].as_str().unwrap()),
        changes,
    )
    .await;
    assert_eq!(attempt["evaluation"]["complete"], false, "{attempt}");
    assert!(
        attempt["evaluation"]["issues"]
            .as_array()
            .unwrap()
            .iter()
            .any(|issue| issue["path"] == "/species" && issue["code"] == "reference_unavailable")
    );
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn revoking_a_grant_hides_its_inventory_definition_and_preserves_the_instance(db: PgPool) {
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

    const PACK: &str = "fixture.revocation";
    const SOURCE: &str = "revocation";
    const GATE: &str = "feature.revocation.primary-gate";
    const FALLBACK: &str = "feature.revocation.alternate-gate";
    const BRIDGE: &str = "feature.revocation.operational-bridge";
    const INTERMEDIARY: &str = "feature.revocation.catalog-intermediary";
    const SHARED: &str = "feature.revocation.shared-benefit";
    const LOCKET: &str = "magic-item.revocation.quiet-locket";
    const LOCKET_TAG: &str = "fixture.revocation:private-lining";
    const BEACON: &str = "magic-item.revocation.active-beacon";
    let grant = |ids: &[&str]| {
        ids.iter()
            .map(|id| json!({"kind":"entry","entry":{"target":id}}))
            .collect::<Vec<_>>()
    };
    let feature = |slug, name, targets: &[&str], visibility, operational| {
        let mut row = entry(
            "feature",
            SOURCE,
            slug,
            name,
            json!({"grants":grant(targets)}),
        );
        row["visibility"] = json!(visibility);
        if operational {
            row["availability"] = json!("operational");
        }
        row
    };
    let item = |slug, name| {
        let mut row = entry(
            "magic-item",
            SOURCE,
            slug,
            name,
            json!({"charges":{"maximum":3,"recharge":"none"}}),
        );
        row["availability"] = json!("operational");
        row
    };
    let mut locket = item("quiet-locket", "Quiet Locket");
    locket["data"]["tags"] = json!([LOCKET_TAG]);
    locket["data"]["modifiers"] = json!([{"stat":"armorClass","operation":"add","value":2}]);
    let release = install(
        &app,
        &owner,
        pack(
            PACK,
            "1.0.0",
            vec![source(SOURCE, "2024", "demo")],
            vec![
                entry(
                    "species",
                    SOURCE,
                    "origin",
                    "Synthetic Origin",
                    json!({"size":["medium"],"grants":grant(&[GATE,FALLBACK])}),
                ),
                entry(
                    "class",
                    SOURCE,
                    "class",
                    "Synthetic Class",
                    json!({"hitDie":"d8","levels":[{"level":1}]}),
                ),
                entry(
                    "background",
                    SOURCE,
                    "background",
                    "Synthetic Background",
                    json!({"originAbilityIncreases":"none"}),
                ),
                feature(
                    "primary-gate",
                    "First permission",
                    &[BRIDGE, SHARED],
                    "dm",
                    false,
                ),
                feature(
                    "alternate-gate",
                    "Other permission",
                    &[SHARED, BEACON],
                    "dm",
                    false,
                ),
                feature(
                    "operational-bridge",
                    "Bridge profile",
                    &[INTERMEDIARY],
                    "public",
                    true,
                ),
                feature(
                    "catalog-intermediary",
                    "Visible definition",
                    &[LOCKET],
                    "public",
                    false,
                ),
                entry(
                    "feature",
                    SOURCE,
                    "shared-benefit",
                    "Shared Benefit",
                    json!({"modifiers":[]}),
                ),
                locket,
                item("active-beacon", "Active Beacon"),
            ]
            .into_iter()
            .map(|mut row| {
                if row["id"] == SHARED {
                    row["availability"] = json!("operational");
                }
                row
            })
            .collect(),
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

    let revelation = |entry| {
        format!("{base}/catalog/entries/{entry}/revelations/{recipient}?releaseId={release}")
    };
    let reveal = |method, cookie: &str, path: String| {
        let command = Request::builder()
            .method(method)
            .uri(path)
            .header(header::COOKIE, cookie)
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::empty())
            .unwrap();
        app.clone().oneshot(command)
    };
    assert_eq!(
        reveal(Method::PUT, &player, revelation(GATE))
            .await
            .unwrap()
            .status(),
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        reveal(Method::PUT, &owner, revelation(BRIDGE))
            .await
            .unwrap()
            .status(),
        StatusCode::NOT_FOUND
    );
    for gate in [GATE, FALLBACK] {
        assert_eq!(
            reveal(Method::PUT, &owner, revelation(gate))
                .await
                .unwrap()
                .status(),
            StatusCode::NO_CONTENT
        );
    }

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
    let (status,ready)=request(&app,&player,Method::PUT,&draft_url,json!({"revision":draft["revision"],"name":"Build","build":{
        "species":reference(PACK,"species.revocation.origin"),"background":reference(PACK,"background.revocation.background"),
        "classes":[reference(PACK,"class.revocation.class")],
        "abilities":{"method":"standard-array","scores":{"str":15,"dex":14,"con":13,"int":12,"wis":10,"cha":8}}
    }})).await;
    assert_eq!(status, StatusCode::OK, "{ready}");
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
    let inventory = format!("{base}/characters/{character}/inventory");
    let sheet_url = format!("{base}/characters/{character}/sheet");
    let (status, session) = request(
        &app,
        &owner,
        Method::POST,
        &format!("{base}/sessions"),
        json!({}),
    )
    .await;
    assert!(status.is_success(), "{session}");
    let view = get(&app, &player, &inventory).await;
    fn find<'a>(view: &'a Value, field: &str, expected: &Value) -> &'a Value {
        view["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row[field] == *expected)
            .unwrap_or_else(|| panic!("{view}"))
    }
    let locket = find(&view, "name", &json!("Quiet Locket"))["id"].clone();
    let beacon = find(&view, "name", &json!("Active Beacon"))["id"].clone();
    let command = |view: &Value, operation| {
        json!({"protocolVersion":1,"commandId":Uuid::new_v4(),
        "expectedRevision":view["revision"],"expectedSessionId":view["sessionId"],
        "expectedMembershipEpoch":view["membershipEpoch"],"operation":operation})
    };
    let armor_class = async || {
        get(&app, &player, &sheet_url).await["runtimeStatistics"]["values"]["armor.class"].clone()
    };
    let base_armor = armor_class().await["value"].as_f64().unwrap();
    let (status, equipped) = request(
        &app,
        &player,
        Method::POST,
        &inventory,
        command(
            &view,
            json!({"kind":"equip","itemId":locket,"equipped":true}),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{equipped}");
    let permitted_armor = armor_class().await;
    assert_eq!(permitted_armor["value"], base_armor + 2.0);
    assert!(
        permitted_armor["contributions"]
            .as_array()
            .unwrap()
            .iter()
            .any(|row| row["source"]["entryId"] == LOCKET && row["amount"] == 2.0),
        "{permitted_armor}"
    );
    let view = get(&app, &player, &inventory).await;
    let (status, spent) = request(
        &app,
        &player,
        Method::POST,
        &inventory,
        command(&view, json!({"kind":"useItem","itemId":locket,"amount":1})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{spent}");
    let view = get(&app, &owner, &inventory).await;
    let alias = json!({"kind":"customizeItem","itemId":locket,"expectedItemRevision":find(&view,"id",&locket)["revision"],
        "name":"Travel Gift","description":"Personal engraving","reason":"Recorded table alias"});
    let (status, aliased) = request(
        &app,
        &owner,
        Method::POST,
        &inventory,
        command(&view, alias),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{aliased}");
    assert_eq!(
        reveal(Method::DELETE, &owner, revelation(GATE))
            .await
            .unwrap()
            .status(),
        StatusCode::NO_CONTENT
    );

    let revoked = get(&app, &player, &inventory).await;
    let item = find(&revoked, "id", &locket);
    assert_eq!(item["quantity"], 1);
    assert_eq!(item["name"], "Travel Gift");
    assert_eq!(item["description"], "Personal engraving");
    assert!(
        item["reference"].is_null() && item["gear"]["charges"].is_null(),
        "{item}"
    );
    for private in [LOCKET, "Quiet Locket", LOCKET_TAG] {
        assert!(!item.to_string().contains(private), "{item}");
    }
    assert_eq!(
        find(&revoked, "id", &beacon)["gear"]["charges"]["current"],
        3
    );
    let (status, denied) = request(
        &app,
        &player,
        Method::POST,
        &inventory,
        command(
            &revoked,
            json!({"kind":"useItem","itemId":locket,"amount":1}),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{denied}");

    let still_owned = get(&app, &player, &sheet_url).await;
    let revoked_armor = &still_owned["runtimeStatistics"]["values"]["armor.class"];
    assert_eq!(revoked_armor["value"], base_armor + 2.0);
    assert!(
        !revoked_armor["contributions"]
            .as_array()
            .unwrap()
            .iter()
            .any(|row| row["source"]["entryId"] == LOCKET
                || row["description"] == "Bonus dell’equipaggiamento"),
        "{revoked_armor}"
    );
    for private in [LOCKET, "Quiet Locket", LOCKET_TAG] {
        assert!(!still_owned.to_string().contains(private));
    }
    let addressed = still_owned["evaluation"]["grants"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["benefit"]["entry"]["entryId"] == SHARED)
        .unwrap();
    assert_eq!(addressed["source"]["entryId"], FALLBACK);
    assert!(still_owned.to_string().contains(INTERMEDIARY));
    assert_eq!(
        reveal(Method::PUT, &owner, revelation(GATE))
            .await
            .unwrap()
            .status(),
        StatusCode::NO_CONTENT
    );
    let again = get(&app, &player, &inventory).await;
    let recovered = find(&again, "id", &locket);
    assert_eq!(recovered["quantity"], 1);
    assert_eq!(recovered["gear"]["equipped"], true);
    assert_eq!(recovered["gear"]["charges"]["current"], 2);
    assert_eq!(recovered["reference"], reference(PACK, LOCKET));
    let (status, unequipped) = request(
        &app,
        &player,
        Method::POST,
        &inventory,
        command(
            &again,
            json!({"kind":"equip","itemId":locket,"equipped":false}),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{unequipped}");
    assert_eq!(armor_class().await["value"], base_armor);
}
