use super::*;

async fn source(db: &PgPool, t: &Fixture, profile: &str) -> Value {
    let release = Uuid::new_v4();
    let pack = Uuid::new_v4();
    let pack_id = format!("official.phb-{profile}");
    let entry = format!("condition.phb-{profile}.condition-exhaustion");
    sqlx::query("INSERT INTO grimoria.catalog_packs(id,pack_id) VALUES($1,$2)")
        .bind(pack)
        .bind(&pack_id)
        .execute(db)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO grimoria.catalog_releases(id,pack_key,pack_id,version,name,manifest,digest)
          VALUES($1,$2,$3,'1.3.0','Sintetico','{}',repeat('0',64))",
    )
    .bind(release)
    .bind(pack)
    .bind(&pack_id)
    .execute(db)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO grimoria.catalog_sources(release_id,source_id,name,edition,family)
          VALUES($1,'s','Sintetico',$2,'phb')",
    )
    .bind(release)
    .bind(profile)
    .execute(db)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO grimoria.catalog_revisions(pack_key,entry_id,revision,fingerprint)
          VALUES($1,$2,1,'synthetic')",
    )
    .bind(pack)
    .bind(&entry)
    .execute(db)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO grimoria.catalog_entries
          (release_id,pack_key,entry_id,source_id,kind,revision,fingerprint,visibility,entry)
          VALUES($1,$2,$3,'s','condition',1,'synthetic','public','{\"data\":{}}')",
    )
    .bind(release)
    .bind(pack)
    .bind(&entry)
    .execute(db)
    .await
    .unwrap();
    sqlx::query("INSERT INTO grimoria.catalog_translations(release_id,entry_id,language,name,description,aliases)
          VALUES($1,$2,'en','Esaurimento sintetico','Fixture','{}')")
        .bind(release).bind(&entry).execute(db).await.unwrap();
    sqlx::query(
        "INSERT INTO grimoria.campaign_catalog_locks(campaign_id,ruleset) VALUES($1,'2024')",
    )
    .bind(t.campaign)
    .execute(db)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO grimoria.campaign_catalog_packs(campaign_id,pack_id,release_id)
          VALUES($1,$2,$3)",
    )
    .bind(t.campaign)
    .bind(&pack_id)
    .bind(release)
    .execute(db)
    .await
    .unwrap();
    json!({"packId":pack_id,"packVersion":"1.3.0","entryId":entry,"revision":1})
}

async fn rest(t: &Fixture, confirmed: bool) -> (Value, Value) {
    let dm = t.get(&t.dm, "/rests").await;
    let input = json!({"protocolVersion":1,"commandId":Uuid::new_v4(),"expectedSessionId":dm["sessionId"],
        "expectedMembershipEpoch":dm["membershipEpoch"],"kind":"long","requirementsConfirmed":true,
        "participants":[{"characterId":t.character,"expectedRevision":dm["participants"][0]["revision"],
            "exhaustionRecoveryConfirmed":confirmed}]});
    (t.post(&t.dm, "/rests", input.clone()).await, input)
}

fn exhaustion_effect(view: &Value) -> &Value {
    view["effects"]
        .as_array()
        .unwrap()
        .iter()
        .find(|effect| effect.get("exhaustionLevel").is_some())
        .unwrap_or(&Value::Null)
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn only_an_exact_acquired_cause_immunity_prevents_new_exhaustion(db: PgPool) {
    let t = Fixture::new(&db, json!({"current":20,"maximum":20})).await;
    let exhaustion = source(&db, &t, "2024").await;
    let trait_id = "trait.synthetic.no-need";
    let reference =
        json!({"packId":"official.phb-2024","packVersion":"1.3.0","entryId":trait_id,"revision":1});
    let release: Uuid=sqlx::query_scalar("SELECT release_id FROM grimoria.campaign_catalog_packs WHERE campaign_id=$1 AND pack_id='official.phb-2024'")
        .bind(t.campaign).fetch_one(&db).await.unwrap();
    sqlx::query(
        "INSERT INTO grimoria.catalog_revisions(pack_key,entry_id,revision,fingerprint)
        SELECT pack_key,$2,1,'synthetic' FROM grimoria.catalog_releases WHERE id=$1",
    )
    .bind(release)
    .bind(trait_id)
    .execute(&db)
    .await
    .unwrap();
    sqlx::query("INSERT INTO grimoria.catalog_entries(release_id,pack_key,entry_id,source_id,kind,revision,fingerprint,visibility,entry)
        SELECT id,pack_key,$2,'s','trait',1,'synthetic','public',$3 FROM grimoria.catalog_releases WHERE id=$1")
        .bind(release).bind(trait_id).bind(json!({"data":{"exhaustionCauseImmunity":{"version":1,"causes":["dehydration","malnutrition","suffocation"]}}}))
        .execute(&db).await.unwrap();
    sqlx::query("INSERT INTO grimoria.catalog_translations(release_id,entry_id,language,name,description,aliases)
        VALUES($1,$2,'en','Tratto sintetico','Fixture','{}')")
        .bind(release).bind(trait_id).execute(&db).await.unwrap();
    sqlx::query("INSERT INTO grimoria.catalog_references(id,campaign_id,account_id,character_id,consumer,release_id,entry_id,revision)
        VALUES(gen_random_uuid(),$1,$2,$3,'test',$4,$5,1)")
        .bind(t.campaign).bind(t.player.id).bind(t.character).bind(release).bind(trait_id)
        .execute(&db).await.unwrap();
    let set_grant = async |revision: i32| {
        let mut learned = reference.clone();
        learned["revision"] = json!(revision);
        sqlx::query("UPDATE grimoria.character_sheets SET evaluation=$2 WHERE character_id=$1")
            .bind(t.character)
            .bind(json!({"grants":[{"benefit":{"kind":"entry","entry":learned}}]}))
            .execute(&db)
            .await
            .unwrap();
    };
    let path = format!("/characters/{}/effects", t.character);
    let view = t.get(&t.dm, &path).await;
    set_grant(2).await;
    t.post(
        &t.dm,
        &path,
        command(
            &view,
            json!({"kind":"recordExhaustionCause","reference":exhaustion,"exposure":"dehydration"}),
        ),
    )
    .await;
    let view = t.get(&t.dm, &path).await;
    let effect = exhaustion_effect(&view);
    let effect_id = effect["id"].clone();
    assert_eq!(effect["exhaustionLevel"], 1);
    set_grant(1).await;
    for (exposure, total) in [
        ("dehydration", None),
        ("malnutrition", None),
        ("limitedFood", Some(2)),
        ("suffocation", None),
    ] {
        let (status, response) = t
            .request(
                &t.dm,
                Method::POST,
                &path,
                command(
                    &view,
                    json!({"kind":"recordExhaustionCause",
            "effectId":effect_id,"exposure":exposure,"total":total}),
                ),
            )
            .await;
        assert_eq!(status, StatusCode::CONFLICT, "{response}");
        assert_eq!(response["error"]["code"], "exhaustion_cause_immune");
    }
    assert_eq!(t.get(&t.dm, &path).await, view);
    t.post(&t.dm,&path,command(&view,json!({"kind":"correct","effectId":effect_id,
        "effect":{"name":"","description":"","concentration":false,"modifiers":[],"reference":exhaustion,"exhaustionLevel":2}}))).await;
    let after = t.get(&t.player, &path).await;
    assert_eq!(exhaustion_effect(&after)["exhaustionLevel"], 2);
    assert_eq!(
        exhaustion_effect(&after)["exhaustionCauses"]["dehydration"]["levels"],
        1
    );
    assert!(!after.to_string().contains(trait_id));
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn revised_exhaustion_tracks_mixed_causes_and_recovers_only_eligible_levels(db: PgPool) {
    let t = Fixture::new(&db, json!({"current":18,"maximum":22})).await;
    let reference = source(&db, &t, "2024").await;
    t.post(&t.dm, "/sessions", json!({})).await;
    let endpoint = format!("/characters/{}/effects", t.character);
    let edit = async |operation| {
        t.post(
            &t.dm,
            &endpoint,
            command(&t.get(&t.dm, &endpoint).await, operation),
        )
        .await
    };
    edit(json!({"kind":"apply","effect":{"name":"Riparo sintetico","description":"","concentration":false,"modifiers":[]}})).await;
    edit(json!({"kind":"apply","effect":{"name":"","description":"","concentration":false,"modifiers":[],
        "reference":reference,"exhaustionLevel":1}})).await;
    let id = exhaustion_effect(&t.get(&t.dm, &endpoint).await)["id"].clone();
    let exposure = |kind| json!({"kind":"recordExhaustionCause","effectId":id,"exposure":kind});
    let forbidden = t
        .request(
            &t.player,
            Method::POST,
            &endpoint,
            command(&t.get(&t.player, &endpoint).await, exposure("dehydration")),
        )
        .await;
    assert_eq!(forbidden.0, StatusCode::FORBIDDEN);
    let wrong_edition = command(
        &t.get(&t.dm, &endpoint).await,
        json!({"kind":"recordExhaustionCause","effectId":id,"exposure":"halfWater","total":3}),
    );
    assert_eq!(
        t.request(&t.dm, Method::POST, &endpoint, wrong_edition)
            .await
            .0,
        StatusCode::BAD_REQUEST
    );
    let attempt = command(&t.get(&t.dm, &endpoint).await, exposure("dehydration"));
    let event = t.post(&t.dm, &endpoint, attempt.clone()).await;
    assert_eq!(t.post(&t.dm, &endpoint, attempt).await, event);
    edit(json!({"kind":"recordExhaustionCause","effectId":id,"exposure":"limitedFood","total":10}))
        .await;
    assert_eq!(
        exhaustion_effect(&t.get(&t.player, &endpoint).await)["exhaustionLevel"],
        2
    );
    edit(json!({"kind":"recordExhaustionCause","effectId":id,"exposure":"limitedFood","total":9}))
        .await;
    edit(exposure("suffocation")).await;
    edit(exposure("suffocation")).await;
    let mixed = t.get(&t.player, &endpoint).await;
    assert_eq!(exhaustion_effect(&mixed)["exhaustionLevel"], 5);
    assert_eq!(
        exhaustion_effect(&mixed)["exhaustionCauses"],
        json!({
        "dehydration":{"levels":1,"locked":true},"malnutrition":{"levels":1,"locked":true},
        "suffocation":{"levels":2,"locked":true}})
    );
    let (_, input) = rest(&t, false).await;
    t.post(&t.dm, "/rests", input).await;
    let level =
        async || exhaustion_effect(&t.get(&t.player, &endpoint).await)["exhaustionLevel"].clone();
    assert_eq!(level().await, 4);
    rest(&t, false).await;
    assert_eq!(level().await, 4);
    let resolve = |cause| json!({"kind":"resolveExhaustionCause","effectId":id,"cause":cause});
    edit(resolve("dehydration")).await;
    assert_eq!(level().await, 4);
    assert_eq!(
        exhaustion_effect(&t.get(&t.player, &endpoint).await)["exhaustionCauses"]["dehydration"]["locked"],
        false
    );
    edit(exposure("dehydration")).await;
    assert_eq!(
        exhaustion_effect(&t.get(&t.player, &endpoint).await)["exhaustionCauses"]["dehydration"],
        json!({"levels":2,"locked":true,"lockedLevels":1})
    );
    rest(&t, false).await;
    assert_eq!(level().await, 4);
    assert_eq!(
        exhaustion_effect(&t.get(&t.player, &endpoint).await)["exhaustionCauses"]["dehydration"],
        json!({"levels":1,"locked":true})
    );
    edit(resolve("dehydration")).await;
    rest(&t, false).await;
    assert_eq!(level().await, 3);
    edit(resolve("suffocation")).await;
    assert_eq!(level().await, 1);
    assert_eq!(
        exhaustion_effect(&t.get(&t.player, &endpoint).await)["exhaustionCauses"],
        json!({"malnutrition":{"levels":1,"locked":true}})
    );
    let correction = |level| {
        json!({"kind":"correct","effectId":id,"effect":{
      "name":"","description":"","concentration":false,"modifiers":[],"reference":reference,"exhaustionLevel":level}})
    };
    edit(correction(2)).await;
    assert_eq!(
        exhaustion_effect(&t.get(&t.player, &endpoint).await)["exhaustionCauses"],
        json!({"malnutrition":{"levels":1,"locked":true}})
    );
    edit(correction(1)).await;
    edit(resolve("malnutrition")).await;
    rest(&t, false).await;
    let remaining = t.get(&t.player, &endpoint).await;
    assert!(exhaustion_effect(&remaining).is_null());
    assert_eq!(remaining["effects"][0]["name"], "Riparo sintetico");
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn classic_water_requires_a_confirmed_save_and_doubles_the_gain_when_already_exhausted(
    db: PgPool,
) {
    let t = Fixture::new(&db, json!({"current":18,"maximum":22})).await;
    let reference = source(&db, &t, "2014").await;
    let endpoint = format!("/characters/{}/effects", t.character);
    t.post(&t.dm, "/sessions", json!({})).await;
    let edit = async |operation| {
        t.post(
            &t.dm,
            &endpoint,
            command(&t.get(&t.dm, &endpoint).await, operation),
        )
        .await
    };
    edit(json!({"kind":"recordExhaustionCause","reference":reference,"exposure":"malnutrition"}))
        .await;
    let id = exhaustion_effect(&t.get(&t.dm, &endpoint).await)["id"].clone();
    edit(json!({"kind":"recordExhaustionCause","effectId":id,"exposure":"halfWater","total":15}))
        .await;
    let profile = async || exhaustion_effect(&t.get(&t.player, &endpoint).await).clone();
    assert_eq!(profile().await["exhaustionLevel"], 1);
    edit(json!({"kind":"recordExhaustionCause","effectId":id,"exposure":"halfWater","total":14}))
        .await;
    assert_eq!(profile().await["exhaustionLevel"], 3);
    assert_eq!(
        profile().await["exhaustionCauses"]["dehydration"]["levels"],
        2
    );
    rest(&t, true).await;
    assert_eq!(profile().await["exhaustionLevel"], 3);
    edit(json!({"kind":"resolveExhaustionCause","effectId":id,"cause":"dehydration"})).await;
    let unlocked = profile().await;
    assert_eq!(unlocked["exhaustionCauses"]["dehydration"]["locked"], false);
    assert_eq!(
        unlocked["exhaustionCauses"]["malnutrition"]["locked"],
        false
    );
    rest(&t, false).await;
    assert_eq!(profile().await["exhaustionLevel"], 3);
    rest(&t, true).await;
    assert_eq!(profile().await["exhaustionLevel"], 2);
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn resurrection_preserves_attributions_and_rejects_a_still_fatal_total(db: PgPool) {
    let t = Fixture::new(&db, json!({"current":18,"maximum":22})).await;
    let reference = source(&db, &t, "2024").await;
    t.post(&t.dm, "/sessions", json!({})).await;
    let effects = format!("/characters/{}/effects", t.character);
    let death = format!("/characters/{}/death", t.character);
    let revive = format!("{}/resurrection", t.hp());
    let edit = async |operation| {
        t.post(
            &t.dm,
            &effects,
            command(&t.get(&t.dm, &effects).await, operation),
        )
        .await
    };
    edit(json!({"kind":"recordExhaustionCause","reference":reference,"exposure":"malnutrition"}))
        .await;
    let id = exhaustion_effect(&t.get(&t.dm, &effects).await)["id"].clone();
    for _ in 1..5 {
        edit(json!({"kind":"recordExhaustionCause","effectId":id,"exposure":"malnutrition"})).await;
    }
    let fatal = command(
        &t.get(&t.dm, &effects).await,
        json!({"kind":"recordExhaustionCause",
         "effectId":id,"exposure":"malnutrition"}),
    );
    let first = t.post(&t.dm, &effects, fatal.clone()).await;
    assert_eq!(t.post(&t.dm, &effects, fatal).await, first);
    let pending = t.get(&t.dm, &t.hp()).await;
    assert_eq!(pending["life"]["state"], "pending");
    t.post(
        &t.dm,
        &death,
        json!({"revision":pending["revision"],"action":"finalize"}),
    )
    .await;
    let archived = t.get(&t.dm, &t.hp()).await;
    assert_eq!(archived["resurrection"]["blockedByExhaustion"], true);
    let resurrection = |view: &Value| {
        json!({"protocolVersion":1,"commandId":Uuid::new_v4(),"expectedRevision":view["revision"],
        "expectedSessionId":view["sessionId"],"expectedMembershipEpoch":view["membershipEpoch"],
        "hitPoints":5,"circumstance":"Ritorno sintetico"})
    };
    assert_eq!(
        t.request(&t.dm, Method::POST, &revive, resurrection(&archived))
            .await
            .0,
        StatusCode::CONFLICT
    );
    assert_eq!(t.get(&t.dm, &t.hp()).await["life"]["state"], "finalized");
    edit(json!({"kind":"resolveExhaustionCause","effectId":id,"cause":"malnutrition"})).await;
    let receipt = t
        .post(&t.dm, &revive, resurrection(&t.get(&t.dm, &t.hp()).await))
        .await;
    assert_eq!(receipt["exhaustionLevel"], 5);
    assert_eq!(
        exhaustion_effect(&t.get(&t.player, &effects).await)["exhaustionCauses"],
        json!({"malnutrition":{"levels":5,"locked":false}})
    );
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn resurrection_can_reactivate_a_character_with_nonfatal_protected_exhaustion(db: PgPool) {
    let t = Fixture::new(&db, json!({"current":8,"maximum":20})).await;
    let reference = source(&db, &t, "2024").await;
    let effects = format!("/characters/{}/effects", t.character);
    let death = format!("/characters/{}/death", t.character);
    t.post(&t.dm, "/sessions", json!({})).await;
    t.post(
        &t.dm,
        &effects,
        command(
            &t.get(&t.dm, &effects).await,
            json!({"kind":"recordExhaustionCause","reference":reference,"exposure":"dehydration"}),
        ),
    )
    .await;
    let current = t.get(&t.dm, &t.hp()).await;
    let pending = t
        .post(
            &t.dm,
            &death,
            json!({"revision":current["revision"],"action":"declare"}),
        )
        .await;
    t.post(
        &t.dm,
        &death,
        json!({"revision":pending["revision"],"action":"finalize"}),
    )
    .await;
    let archived = t.get(&t.dm, &t.hp()).await;
    assert!(
        archived["resurrection"]
            .get("blockedByExhaustion")
            .is_none()
    );
    assert_eq!(archived["resurrection"]["exhaustionLevelAfter"], 1);
    let revived=t.post(&t.dm,&format!("{}/resurrection",t.hp()),json!({"protocolVersion":1,"commandId":Uuid::new_v4(),
        "expectedRevision":archived["revision"],"expectedSessionId":archived["sessionId"],
        "expectedMembershipEpoch":archived["membershipEpoch"],"hitPoints":4,"circumstance":"Ritorno sintetico"})).await;
    assert_eq!(revived["exhaustionLevel"], 1);
    assert_eq!(t.get(&t.player, &t.hp()).await["life"]["state"], "healthy");
    assert_eq!(
        exhaustion_effect(&t.get(&t.player, &effects).await)["exhaustionCauses"],
        json!({"dehydration":{"levels":1,"locked":true}})
    );
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn exhaustion_rest_and_physical_rolls_follow_the_condition_edition(db: PgPool) {
    for profile in ["2014", "2024"] {
        let t = Fixture::new(&db, json!({"current":25,"maximum":25})).await;
        let reference = source(&db, &t, profile).await;
        let effect_path = format!("/characters/{}/effects", t.character);
        let sheet = format!("/characters/{}/sheet", t.character);
        t.post(&t.dm, "/sessions", json!({})).await;
        let revision = t.get(&t.dm, &effect_path).await;
        assert_eq!(revision["exhaustionSources"][0]["reference"], reference);
        let effect = json!({"name":"","description":"","concentration":false,"modifiers":[],
            "reference":reference,"exhaustionLevel":4});
        t.post(
            &t.dm,
            &effect_path,
            command(&revision, json!({"kind":"apply","effect":effect})),
        )
        .await;
        let hp = t.get(&t.player, &t.hp()).await;
        let expected = if profile == "2014" { 12 } else { 25 };
        assert_eq!(hp["hitPoints"]["maximum"], expected);
        assert_eq!(hp["hitPoints"]["current"], expected);
        assert_eq!(
            t.get(&t.player, &sheet).await["state"]["hitPoints"]["maximum"],
            expected
        );
        let effects = t.get(&t.player, &effect_path).await;
        assert_eq!(effects["effects"][0]["exhaustionLevel"], 4);
        assert_eq!(effects["effects"][0]["edition"], profile);

        if profile == "2014" {
            let (receipt, input) = rest(&t, false).await;
            assert_eq!(t.post(&t.dm, "/rests", input).await, receipt);
            assert_eq!(
                t.get(&t.player, &effect_path).await["effects"][0]["exhaustionLevel"],
                4
            );
            let mode = t.get(&t.dm, &t.hp()).await;
            t.post(
                &t.dm,
                "/narrative/rolls",
                json!({"protocolVersion":1,"commandId":Uuid::new_v4(),
                "expectedMembershipEpoch":mode["membershipEpoch"],"recipients":[t.character],
                "label":"Prova sintetica","kind":"ability","stat":"dex","mode":"normal"}),
            )
            .await;
            let roll = &t.get(&t.player, "/narrative/rolls?pending=true").await["items"][0];
            assert_eq!(roll["recipients"][0]["mode"], "disadvantage");
            let (receipt, input) = rest(&t, true).await;
            assert_eq!(t.post(&t.dm, "/rests", input).await, receipt);
        } else {
            let (receipt, input) = rest(&t, false).await;
            assert_eq!(t.post(&t.dm, "/rests", input).await, receipt);
        }
        let effects = t.get(&t.player, &effect_path).await;
        assert_eq!(effects["effects"][0]["exhaustionLevel"], 3);
        assert_eq!(t.get(&t.player, &t.hp()).await["hitPoints"]["maximum"], 25);
        assert_eq!(t.get(&t.player, &t.hp()).await["hitPoints"]["current"], 25);
    }
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn resurrection_recovers_one_exhaustion_level_after_finalized_death_in_each_edition(
    db: PgPool,
) {
    for (profile, initial, returned, restored) in [("2014", 4, 3, 25), ("2024", 6, 5, 25)] {
        let t = Fixture::new(&db, json!({"current":25,"maximum":25,"temporary":3})).await;
        let reference = source(&db, &t, profile).await;
        let effects = format!("/characters/{}/effects", t.character);
        let endpoint = format!("{}/resurrection", t.hp());
        let death = format!("/characters/{}/death", t.character);
        let sheet = format!("/characters/{}/sheet", t.character);
        t.post(&t.dm, "/sessions", json!({})).await;
        let item = Uuid::new_v4();
        let held = json!({"attuned":true,"equipped":true,"charges":{"current":2},
            "attunementGateOverride":{"characterId":t.character}});
        sqlx::query("INSERT INTO grimoria.inventory_items (id,campaign_id,character_id,quantity,definition,runtime,secrets) VALUES ($1,$2,$3,1,'{}',$4,'[]')")
            .bind(item).bind(t.campaign).bind(t.character).bind(&held).execute(&db).await.unwrap();
        let view = t.get(&t.dm, &effects).await;
        t.post(
            &t.dm,
            &effects,
            command(
                &view,
                json!({"kind":"apply","effect":{
            "name":"","description":"","concentration":false,"modifiers":[],
            "reference":reference,"exhaustionLevel":initial}}),
            ),
        )
        .await;
        if profile == "2014" {
            let current = t.get(&t.dm, &t.hp()).await;
            let declared = t
                .post(
                    &t.dm,
                    &death,
                    json!({"revision":current["revision"],"action":"declare"}),
                )
                .await;
            let reversed = t
                .post(
                    &t.dm,
                    &death,
                    json!({"revision":declared["revision"],"action":"reverse"}),
                )
                .await;
            assert_eq!(reversed["lifecycle"]["deathState"], "alive");
            assert_eq!(
                t.get(&t.player, &effects).await["effects"][0]["exhaustionLevel"],
                4
            );
            t.post(
                &t.dm,
                &death,
                json!({"revision":reversed["revision"],"action":"declare"}),
            )
            .await;
        }
        let pending = t.get(&t.dm, &t.hp()).await;
        assert_eq!(pending["life"]["state"], "pending");
        assert!(pending.get("resurrection").is_none());
        let resurrection = |view: &Value| {
            json!({"protocolVersion":1,"commandId":Uuid::new_v4(),
            "expectedRevision":view["revision"],"expectedSessionId":view["sessionId"],
            "expectedMembershipEpoch":view["membershipEpoch"],"hitPoints":restored,
            "circumstance":"Ritorno sintetico"})
        };
        assert_eq!(
            t.request(&t.dm, Method::POST, &endpoint, resurrection(&pending))
                .await
                .0,
            StatusCode::CONFLICT
        );
        let runtime = || {
            sqlx::query_scalar::<_, Value>(
                "SELECT runtime FROM grimoria.inventory_items WHERE id=$1",
            )
            .bind(item)
            .fetch_one(&db)
        };
        assert_eq!(runtime().await.unwrap(), held);
        let archived = t
            .post(
                &t.dm,
                &death,
                json!({"revision":pending["revision"],"action":"finalize"}),
            )
            .await;
        assert_eq!(archived["status"], "archived");
        assert_eq!(
            runtime().await.unwrap(),
            json!({"attuned":false,"equipped":true,"charges":{"current":2}})
        );
        if profile == "2024" {
            // Simulate an archived sheet which predates removal of attunement at confirmed death.
            sqlx::query("UPDATE grimoria.inventory_items SET runtime=$2 WHERE id=$1")
                .bind(item)
                .bind(&held)
                .execute(&db)
                .await
                .unwrap();
        }
        let owner = t.get(&t.player, &t.hp()).await;
        assert!(owner.get("resurrection").is_none());
        assert_eq!(
            t.request(&t.player, Method::POST, &endpoint, resurrection(&owner))
                .await
                .0,
            StatusCode::FORBIDDEN
        );
        let view = t.get(&t.dm, &t.hp()).await;
        assert_eq!(view["resurrection"]["maximum"], restored);
        assert_eq!(view["resurrection"]["exhaustionLevelAfter"], returned);
        let input = resurrection(&view);
        if profile == "2014" {
            let other = Uuid::new_v4();
            sqlx::query(
                "INSERT INTO grimoria.characters(id,campaign_id,account_id,name,status)
                 VALUES($1,$2,$3,'Secondo PG sintetico','active')",
            )
            .bind(other)
            .bind(t.campaign)
            .bind(t.player.id)
            .execute(&db)
            .await
            .unwrap();
            assert_eq!(
                t.request(&t.dm, Method::POST, &endpoint, input.clone())
                    .await
                    .0,
                StatusCode::CONFLICT
            );
            sqlx::query("UPDATE grimoria.characters SET status='archived' WHERE id=$1")
                .bind(other)
                .execute(&db)
                .await
                .unwrap();
        }
        let receipt = t.post(&t.dm, &endpoint, input.clone()).await;
        assert_eq!(t.post(&t.dm, &endpoint, input).await, receipt);
        assert_eq!(receipt["exhaustionLevel"], returned);
        assert_eq!(
            runtime().await.unwrap(),
            json!({"attuned":false,"equipped":true,"charges":{"current":2}})
        );
        assert_eq!(receipt["hitPoints"]["temporary"], 0);
        assert_eq!(receipt["hitPoints"]["current"], restored);
        let living = t.get(&t.player, &sheet).await;
        assert_eq!(living["status"], "active");
        assert_eq!(living["lifecycle"]["deathState"], "alive");
        assert_eq!(living["state"]["hitPoints"]["maximum"], restored);
        assert_eq!(
            t.get(&t.player, &effects).await["effects"][0]["exhaustionLevel"],
            returned
        );
        let history: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM grimoria.game_events
               WHERE character_id=$1 AND kind='character.resurrected'",
        )
        .bind(t.character)
        .fetch_one(&db)
        .await
        .unwrap();
        assert_eq!(history, 1);
        assert_eq!(
            t.request(
                &t.dm,
                Method::POST,
                &endpoint,
                resurrection(&t.get(&t.dm, &t.hp()).await)
            )
            .await
            .0,
            StatusCode::CONFLICT
        );
    }
}
