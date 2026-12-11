use super::*;

pub(super) async fn start(db: &PgPool, t: &Fixture, release: Uuid, edition: &str) -> Uuid {
    // The concurrent casting integration exercises the shared adapter. This
    // fixture isolates the ordinary PF and RTDungeon routes after a cast.
    let id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO grimoria.character_concentrations
       (campaign_id,character_id,id,release_id,entry_id,source_revision,edition)
       VALUES($1,$2,$3,$4,'spell.phb-2024.n-1-shield',3,$5)",
    )
    .bind(t.campaign)
    .bind(t.character)
    .bind(id)
    .bind(release)
    .bind(edition)
    .execute(db)
    .await
    .unwrap();
    id
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn environmental_concentration_is_dm_declared_private_and_tied_to_one_instance(db: PgPool) {
    let t = Fixture::new(&db, json!({"current":30,"maximum":30})).await;
    let release = effects::seed_effect_sources(&db, &t).await;
    let legacy = Uuid::new_v4();
    let pack = Uuid::new_v4();
    let feat = "feat.phb-2014.war-caster";
    sqlx::query("INSERT INTO grimoria.catalog_packs(id,pack_id) VALUES($1,'official.phb-2014')")
        .bind(pack)
        .execute(&db)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO grimoria.catalog_releases(id,pack_key,pack_id,version,name,manifest,digest)
        VALUES($1,$2,'official.phb-2014','1.3.0','Sintetico','{}',repeat('0',64))",
    )
    .bind(legacy)
    .bind(pack)
    .execute(&db)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO grimoria.catalog_sources(release_id,source_id,name,edition,family)
        VALUES($1,'synthetic','Fonte sintetica','2014','phb')",
    )
    .bind(legacy)
    .execute(&db)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO grimoria.catalog_revisions(pack_key,entry_id,revision,fingerprint)
        VALUES($1,$2,1,'synthetic')",
    )
    .bind(pack)
    .bind(feat)
    .execute(&db)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO grimoria.catalog_entries
        (release_id,pack_key,entry_id,source_id,kind,revision,fingerprint,visibility,entry)
        VALUES($1,$2,$3,'synthetic','feat',1,'synthetic','public','{\"data\":{}}')",
    )
    .bind(legacy)
    .bind(pack)
    .bind(feat)
    .execute(&db)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO grimoria.catalog_translations(release_id,entry_id,language,name,description,aliases)
         VALUES($1,$2,'en','Talento sintetico','Fixture','{}')",
    )
    .bind(legacy)
    .bind(feat)
    .execute(&db)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO grimoria.catalog_references
        (id,campaign_id,account_id,character_id,consumer,release_id,entry_id,revision)
        VALUES(gen_random_uuid(),$1,$2,$3,'test',$4,$5,1)",
    )
    .bind(t.campaign)
    .bind(t.player.id)
    .bind(t.character)
    .bind(legacy)
    .bind(feat)
    .execute(&db)
    .await
    .unwrap();
    let reference =
        json!({"packId":"official.phb-2014","packVersion":"1.3.0","entryId":feat,"revision":1});
    sqlx::query("UPDATE grimoria.character_sheets SET evaluation=$2 WHERE character_id=$1")
        .bind(t.character)
        .bind(json!({"grants":[{"benefit":{"kind":"entry","entry":reference}}]}))
        .execute(&db)
        .await
        .unwrap();
    t.post(&t.dm, "/sessions", json!({})).await;
    let concentration = start(&db, &t, release, "2014").await;
    let endpoint = format!("/characters/{}/effects", t.character);
    let operation = json!({"kind":"requestConcentrationCheck","concentrationId":concentration,
        "dc":16,"circumstance":"Tempesta sintetica riservata"});
    let player = t.get(&t.player, &endpoint).await;
    assert_eq!(player["canRequestConcentrationCheck"], false);
    let (status, _) = t
        .request(
            &t.player,
            Method::POST,
            &endpoint,
            command(&player, operation.clone()),
        )
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let dm = t.get(&t.dm, &endpoint).await;
    assert_eq!(dm["canRequestConcentrationCheck"], true);
    let request = command(&dm, operation);
    let receipt = t.post(&t.dm, &endpoint, request.clone()).await;
    assert_eq!(t.post(&t.dm, &endpoint, request).await, receipt);
    assert_eq!(t.get(&t.player, &t.hp()).await["hitPoints"]["current"], 30);

    let dm_rolls = t.get(&t.dm, "/narrative/rolls?pending=true").await;
    assert_eq!(dm_rolls["items"].as_array().unwrap().len(), 1);
    assert_eq!(dm_rolls["items"][0]["id"], receipt["rollId"]);
    assert_eq!(dm_rolls["items"][0]["dc"], 16);
    assert_eq!(
        dm_rolls["items"][0]["recipients"][0]["concentrationTrigger"],
        "environment"
    );
    assert_eq!(dm_rolls["items"][0]["mode"], "normal");
    let own = t.get(&t.player, "/narrative/rolls?pending=true").await;
    assert!(own["items"][0].get("dc").is_none());
    assert!(
        own["items"][0]["recipients"][0]
            .get("concentrationTrigger")
            .is_none()
    );
    assert!(!own.to_string().contains("Tempesta"));
    let history = format!("/history?characterId={}", t.character);
    assert!(
        t.get(&t.dm, &history)
            .await
            .to_string()
            .contains("Tempesta")
    );
    assert!(
        !t.get(&t.player, &history)
            .await
            .to_string()
            .contains("Tempesta")
    );
    assert_eq!(
        t.get(&t.other, "/narrative/rolls?pending=true").await["items"],
        json!([])
    );

    t.post(
        &t.dm,
        &t.hp(),
        command(
            &t.get(&t.dm, &t.hp()).await,
            json!({"kind":"damage","basis":"final","parts":[{"type":"generic","amount":1}]}),
        ),
    )
    .await;
    let dm_rolls = t.get(&t.dm, "/narrative/rolls?pending=true").await;
    let damage = dm_rolls["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] != receipt["rollId"])
        .unwrap();
    assert_eq!(damage["mode"], "advantage");
    let path = format!(
        "/narrative/rolls/{}/{}",
        receipt["rollId"].as_str().unwrap(),
        t.character
    );
    let (status, result) = t.request(&t.player, Method::PUT, &path, json!({
        "protocolVersion":1,"commandId":Uuid::new_v4(),"expectedMembershipEpoch":player["membershipEpoch"],
        "expectedRevision":1,"action":"answer","total":15,
    })).await;
    assert_eq!(status, StatusCode::OK, "{result}");
    assert!(t.get(&t.player, &endpoint).await["concentration"].is_null());
    assert_eq!(
        t.get(&t.dm, "/narrative/rolls?pending=true").await["items"],
        json!([])
    );

    let another = start(&db, &t, release, "2014").await;
    let dm = t.get(&t.dm, &endpoint).await;
    let receipt = t
        .post(
            &t.dm,
            &endpoint,
            command(
                &dm,
                json!({
                    "kind":"requestConcentrationCheck", "concentrationId":another,
                    "dc":16, "circumstance":"Prova del rinnovo sessione"
                }),
            ),
        )
        .await;
    let has_notice = async || {
        t.get(&t.player, "/narrative/notices").await["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item["targetId"] == receipt["rollId"])
    };
    assert!(has_notice().await);
    let end = format!("/sessions/{}/end", dm["sessionId"].as_str().unwrap());
    assert_eq!(
        t.request(&t.dm, Method::POST, &end, json!({})).await.0,
        StatusCode::NO_CONTENT
    );
    t.post(&t.dm, "/sessions", json!({})).await;
    assert!(!has_notice().await);
    let roll = format!("/narrative/rolls/{}", receipt["rollId"].as_str().unwrap());
    assert_eq!(
        t.get(&t.player, &roll).await["recipients"][0]["status"],
        "expired"
    );
    let response_path = format!("{roll}/{}", t.character);
    assert_eq!(
        t.request(
            &t.player,
            Method::PUT,
            &response_path,
            json!({"protocolVersion":1,"commandId":Uuid::new_v4(),"expectedMembershipEpoch":player["membershipEpoch"],
                   "expectedRevision":1,"action":"answer","total":1}),
        )
        .await
        .0,
        StatusCode::CONFLICT
    );
    assert_eq!(
        t.get(&t.player, &endpoint).await["concentration"]["id"],
        json!(another)
    );
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn concentration_checks_count_final_damage_once_and_remove_only_dependent_effects(
    db: PgPool,
) {
    let t = Fixture::new(&db, json!({"current":100,"maximum":100,"temporary":100})).await;
    let release = effects::seed_effect_sources(&db, &t).await;
    let cast = start(&db, &t, release, "2024").await;
    let endpoint = format!("/characters/{}/effects", t.character);
    let hp = t.hp();
    t.post(&t.dm, "/sessions", json!({})).await;
    let view = t.get(&t.player, &endpoint).await;
    assert_eq!(view["concentration"]["id"], json!(cast));
    assert_eq!(view["concentration"]["title"], "Concentrazione");
    assert!(view["concentration"].get("reference").is_none());
    for dependent in [false, true] {
        let mut effect = json!({"name":"Protezione sintetica","description":"",
            "concentration":true,"modifiers":[{"kind":"immunity","damageType":"fire"}]});
        if dependent {
            effect["concentrationId"] = json!(cast);
        }
        t.post(
            &t.dm,
            &endpoint,
            command(
                &t.get(&t.dm, &endpoint).await,
                json!({"kind":"apply","effect":effect}),
            ),
        )
        .await;
    }
    let immunity = command(
        &t.get(&t.dm, &hp).await,
        json!({"kind":"damage","basis":"original","parts":[{"type":"fire","amount":70}]}),
    );
    let zero = t.post(&t.dm, &hp, immunity).await;
    assert_eq!(zero["resolution"]["totalDamage"], 0);
    assert_eq!(
        t.get(&t.dm, "/narrative/rolls?pending=true").await["items"],
        json!([])
    );

    let request = command(
        &t.get(&t.dm, &hp).await,
        json!({"kind":"damage","basis":"original","parts":[{"type":"fire","amount":77},
             {"type":"cold","amount":48},{"type":"cold","amount":28}]}),
    );
    let damage = t.post(&t.dm, &hp, request.clone()).await;
    assert_eq!(t.post(&t.dm, &hp, request).await, damage);
    assert_eq!(damage["resolution"]["absorbedTemporary"], 76);
    assert_eq!(damage["resolution"]["after"]["current"], 100);
    let admin = t.get(&t.dm, "/narrative/rolls?pending=true").await;
    assert_eq!(admin["items"].as_array().unwrap().len(), 1);
    let roll = &admin["items"][0];
    assert_eq!(roll["reason"], "concentration");
    assert_eq!(roll["dc"], 30);
    let path = format!(
        "/narrative/rolls/{}/{}",
        roll["id"].as_str().unwrap(),
        t.character
    );
    let own = t.get(&t.player, "/narrative/rolls?pending=true").await;
    assert!(own["items"][0].get("dc").is_none());
    assert_eq!(
        t.get(&t.other, "/narrative/rolls?pending=true").await["items"],
        json!([])
    );
    let answer = json!({
        "protocolVersion":1,"commandId":Uuid::new_v4(),
        "expectedMembershipEpoch": view["membershipEpoch"],
        "expectedRevision":1,"action":"answer","total":29,
    });
    let (status, result) = t
        .request(&t.player, Method::PUT, &path, answer.clone())
        .await;
    assert_eq!(status, StatusCode::OK, "{result}");
    assert_eq!(
        t.request(&t.player, Method::PUT, &path, answer).await,
        (status, result)
    );
    let remaining = t.get(&t.player, &endpoint).await;
    assert!(remaining["concentration"].is_null());
    assert_eq!(remaining["effects"].as_array().unwrap().len(), 1);
    assert_eq!(remaining["effects"][0]["concentration"], true);
    let count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM grimoria.game_events
        WHERE character_id=$1 AND kind='character.concentration_ended'",
    )
    .bind(t.character)
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(count, 1);

    let second = start(&db, &t, release, "2014").await;
    let end = command(
        &t.get(&t.player, &endpoint).await,
        json!({"kind":"endConcentration","concentrationId":second}),
    );
    let ended = t.post(&t.player, &endpoint, end.clone()).await;
    assert_eq!(t.post(&t.player, &endpoint, end).await, ended);
    assert_eq!(
        t.get(&t.player, &endpoint).await["concentration"],
        Value::Null
    );
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn applying_a_physical_cast_result_commits_exactly_one_check_for_effective_damage(
    db: PgPool,
) {
    let t = Fixture::new(&db, json!({"current":100,"maximum":100,"temporary":100})).await;
    let release = effects::seed_effect_sources(&db, &t).await;
    start(&db, &t, release, "2014").await;
    t.post(&t.dm, "/sessions", json!({})).await;
    let hp = t.hp();
    let sheet = format!("/characters/{}/effects", t.character);
    let spell = lifecycle::enter(&db, release, "danno-fisico", Value::Null).await;
    let cast = Uuid::new_v4();
    let player = t.get(&t.player, &sheet).await;
    sqlx::query("INSERT INTO grimoria.magic_casts(id,campaign_id,character_id,membership_epoch,session_id,status,selection,preview,result,spell_release_id)
        VALUES($1,$2,$3,$4,$5,'resolved',$6,'{}',$7,$8)")
        .bind(cast).bind(t.campaign).bind(t.character)
        .bind(serde_json::from_value::<Uuid>(player["membershipEpoch"].clone()).unwrap())
        .bind(serde_json::from_value::<Uuid>(player["sessionId"].clone()).unwrap())
        .bind(json!({"spell":spell,"source":spell,"mode":"slot","level":1,"targets":[{"kind":"self"}]}))
        .bind(json!({"entries":[{"kind":"damage","total":136}]})).bind(release).execute(&db).await.unwrap();
    let before = t.get(&t.dm, &hp).await;
    t.post(
        &t.dm,
        &hp,
        command(
            &before,
            json!({"kind":"configureRules","mode":"automatic",
        "defenses":[{"type":"fire","kind":"immunity","applicability":"always"}]}),
        ),
    )
    .await;
    let make = |view: &Value, total: u16| {
        let mut input = command(
            view,
            json!({"kind":"damage","basis":"final",
            "parts":[{"type":"cold","amount":40},{"type":"cold","amount":36}]}),
        );
        input["castResult"] = json!({"castId":cast,"resultIndex":0,"reportedTotal":total});
        input
    };
    let before = t.get(&t.dm, &hp).await;
    let (rc, stale) = t
        .request(&t.dm, Method::POST, &hp, make(&before, 137))
        .await;
    assert_eq!(rc, StatusCode::CONFLICT, "{stale}");
    assert_eq!(t.get(&t.dm, &hp).await, before);
    assert_eq!(
        t.get(&t.player, "/narrative/rolls?pending=true").await["items"],
        json!([])
    );
    let intent = make(&before, 136);
    let applied = t.post(&t.dm, &hp, intent.clone()).await;
    assert_eq!(applied["resolution"]["totalDamage"], 76);
    assert_eq!(applied["resolution"]["absorbedTemporary"], 76);
    assert_eq!(applied["resolution"]["after"]["current"], 100);
    assert_eq!(t.post(&t.dm, &hp, intent).await, applied);
    let rolls = t.get(&t.dm, "/narrative/rolls?pending=true").await;
    assert_eq!(rolls["items"].as_array().unwrap().len(), 1);
    assert_eq!(rolls["items"][0]["reason"], "concentration");
    assert_eq!(rolls["items"][0]["dc"], 38);
    let current = t.get(&t.dm, &hp).await;
    let (rc, duplicate) = t
        .request(&t.dm, Method::POST, &hp, make(&current, 136))
        .await;
    assert_eq!(rc, StatusCode::CONFLICT, "{duplicate}");
    assert_eq!(t.get(&t.dm, &hp).await, current);
    assert_eq!(t.get(&t.dm, "/narrative/rolls?pending=true").await, rolls);
    let capture = t.get(&t.dm, &format!("/magic/{cast}/health")).await;
    assert_eq!(
        capture["results"][0]["targets"][0]["settled"]["effectiveAmount"], 76,
        "{capture}"
    );
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn lowering_automation_preserves_pending_concentration_for_a_dm_decision(db: PgPool) {
    let t = Fixture::new(&db, json!({"current":50,"maximum":50})).await;
    let release = effects::seed_effect_sources(&db, &t).await;
    let focus = start(&db, &t, release, "2024").await;
    t.post(&t.dm, "/sessions", json!({})).await;
    let hp = t.hp();
    let effects = format!("/characters/{}/effects", t.character);
    for (mode, restore_automatic) in [("assisted", false), ("manual", true)] {
        t.post(
            &t.dm,
            &hp,
            command(
                &t.get(&t.dm, &hp).await,
                json!({"kind":"configureRules","mode":"automatic","defenses":[]}),
            ),
        )
        .await;
        t.post(
            &t.dm,
            &hp,
            command(
                &t.get(&t.dm, &hp).await,
                json!({"kind":"damage","basis":"final","parts":[{"type":"generic","amount":4}]}),
            ),
        )
        .await;
        let open = t.get(&t.dm, "/narrative/rolls?pending=true").await;
        let id = open["items"][0]["id"].as_str().unwrap();
        let roll = format!("/narrative/rolls/{id}");
        let target = format!("{roll}/{}", t.character);
        let setting = command(
            &t.get(&t.dm, &hp).await,
            json!({"kind":"configureRules","mode":mode,"defenses":[]}),
        );
        assert_eq!(
            t.post(&t.dm, &hp, setting.clone()).await,
            t.post(&t.dm, &hp, setting).await
        );
        if restore_automatic {
            t.post(
                &t.dm,
                &hp,
                command(
                    &t.get(&t.dm, &hp).await,
                    json!({"kind":"configureRules","mode":"automatic","defenses":[]}),
                ),
            )
            .await;
        }
        let player = t.get(&t.player, &effects).await;
        let (status,response) = t.request(&t.player, Method::PUT, &target, json!({
            "protocolVersion":1,"commandId":Uuid::new_v4(),"expectedMembershipEpoch":player["membershipEpoch"],
            "expectedRevision":1,"action":"answer","total":3
        })).await;
        assert_eq!(status, StatusCode::OK, "{response}");
        assert_eq!(
            t.get(&t.player, &effects).await["concentration"]["id"],
            json!(focus)
        );
        let asked = t.get(&t.second_dm, &roll).await;
        assert_eq!(asked["recipients"][0]["suggestedSuccess"], false);
        assert!(asked["recipients"][0]["concentrationOutcome"].is_null());
        let co_dm = t.get(&t.second_dm, &effects).await;
        let decision = if restore_automatic {
            "lost"
        } else {
            "retained"
        };
        let resolution = json!({"protocolVersion":1,"commandId":Uuid::new_v4(),"expectedMembershipEpoch":co_dm["membershipEpoch"],
            "expectedRevision":2,"action":"correct","total":3,"concentrationOutcome":decision});
        let (status, response) = t
            .request(&t.second_dm, Method::PUT, &target, resolution.clone())
            .await;
        assert_eq!(status, StatusCode::OK, "{response}");
        assert_eq!(
            t.request(&t.second_dm, Method::PUT, &target, resolution)
                .await,
            (status, response)
        );
        assert_eq!(
            t.get(&t.dm, &roll).await["recipients"][0]["concentrationOutcome"],
            decision
        );
    }
    assert!(t.get(&t.player, &effects).await["concentration"].is_null());
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn concentration_counts_real_turns_and_explicitly_resumes_suspended_duration(db: PgPool) {
    let t = Fixture::new(&db, json!({"current":30,"maximum":30})).await;
    let release = effects::seed_effect_sources(&db, &t).await;
    reaction::start(&t).await;
    let effect_path = format!("/characters/{}/effects", t.character);
    let anchored = async || {
        let id = start(&db, &t, release, "2024").await;
        let view = t.get(&t.dm, "/combat").await;
        let caster = view["active"]["participants"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["characterId"] == json!(t.character))
            .unwrap();
        sqlx::query("UPDATE grimoria.character_concentrations SET duration=$2 WHERE id=$1")
            .bind(id)
            .bind(
                json!({"anchor":"activatorReturn","status":"counting","roundsRemaining":1,
                "encounterId":view["active"]["id"],"anchorCharacterId":t.character,
                "anchorParticipantId":caster["id"]}),
            )
            .execute(&db)
            .await
            .unwrap();
        id
    };
    let id = anchored().await;
    assert_eq!(
        t.get(&t.player, &effect_path).await["concentration"]["duration"]["status"],
        "counting"
    );
    reaction::combat(&t, "nextTurn", json!({})).await;
    assert_eq!(
        t.get(&t.player, &effect_path).await["concentration"]["id"],
        id.to_string()
    );
    reaction::combat(&t, "nextTurn", json!({})).await;
    assert!(t.get(&t.player, &effect_path).await["concentration"].is_null());
    let expired: i64 = sqlx::query_scalar("SELECT count(*) FROM grimoria.game_events
        WHERE character_id=$1 AND kind='character.concentration_ended' AND after_state->>'reason'='expired'")
        .bind(t.character).fetch_one(&db).await.unwrap();
    assert_eq!(expired, 1);

    let second = anchored().await;
    reaction::combat(&t, "conclude", json!({})).await;
    assert_eq!(
        t.get(&t.player, &effect_path).await["concentration"]["duration"]["status"],
        "suspended"
    );
    reaction::start(&t).await;
    let suspended = t.get(&t.dm, &effect_path).await;
    assert_eq!(
        suspended["concentration"]["duration"]["status"],
        "suspended"
    );
    assert_eq!(suspended["concentration"]["duration"]["roundsRemaining"], 1);
    let resume = command(
        &suspended,
        json!({"kind":"resumeConcentration","concentrationId":second}),
    );
    let receipt = t.post(&t.dm, &effect_path, resume.clone()).await;
    assert_eq!(t.post(&t.dm, &effect_path, resume).await, receipt);
    assert_eq!(
        t.get(&t.player, &effect_path).await["concentration"]["duration"]["status"],
        "counting"
    );
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn acquired_homebrew_concentration_rules_filter_school_spell_and_trigger(db: PgPool) {
    let t = Fixture::new(&db, json!({"current":30,"maximum":30})).await;
    let release = effects::seed_effect_sources(&db, &t).await;
    let spell = "spell.phb-2024.n-1-shield";
    let entry = "feat.demo.private-ward";
    let reference =
        json!({"packId":"official.phb-2024","packVersion":"1.3.0","entryId":entry,"revision":2});
    sqlx::query(
        "INSERT INTO grimoria.catalog_revisions(pack_key,entry_id,revision,fingerprint)
        SELECT pack_key,$2,2,'synthetic' FROM grimoria.catalog_releases WHERE id=$1",
    )
    .bind(release)
    .bind(entry)
    .execute(&db)
    .await
    .unwrap();
    sqlx::query("INSERT INTO grimoria.catalog_entries(release_id,pack_key,entry_id,source_id,kind,revision,fingerprint,visibility,entry)
        SELECT $1,pack_key,$2,'synthetic','feat',2,'synthetic','public',$3 FROM grimoria.catalog_releases WHERE id=$1")
        .bind(release).bind(entry).bind(json!({"data":{"concentrationCheck":{"version":1,"benefit":"maintain","on":"damage","school":"conjuration"}}})).execute(&db).await.unwrap();
    sqlx::query("INSERT INTO grimoria.catalog_translations(release_id,entry_id,language,name,description,aliases) VALUES ($1,$2,'en','Ward','Fixture','{}')")
        .bind(release).bind(entry).execute(&db).await.unwrap();
    sqlx::query("INSERT INTO grimoria.catalog_references(id,campaign_id,account_id,character_id,consumer,release_id,entry_id,revision) VALUES(gen_random_uuid(),$1,$2,$3,'test',$4,$5,2)")
        .bind(t.campaign).bind(t.player.id).bind(t.character).bind(release).bind(entry).execute(&db).await.unwrap();
    sqlx::query("UPDATE grimoria.catalog_entries SET entry=jsonb_set(entry,'{data}', $3) WHERE release_id=$1 AND entry_id=$2").bind(release).bind(spell).bind(json!({"school":"conjuration"})).execute(&db).await.unwrap();
    t.post(&t.dm, "/sessions", json!({})).await;
    let concentration = start(&db, &t, release, "2024").await;
    let count = || {
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM grimoria.concentration_checks WHERE concentration_id=$1",
        )
        .bind(concentration)
        .fetch_one(&db)
    };
    let damage = || async {
        let q = command(
            &t.get(&t.dm, &t.hp()).await,
            json!({"kind":"damage","basis":"final","parts":[{"type":"generic","amount":1}]}),
        );
        let result = t.post(&t.dm, &t.hp(), q.clone()).await;
        assert_eq!(t.post(&t.dm, &t.hp(), q).await, result);
    };
    damage().await;
    assert_eq!(
        count().await.unwrap(),
        1,
        "a pin alone does not grant the benefit"
    );
    sqlx::query("UPDATE grimoria.character_sheets SET evaluation=$2 WHERE character_id=$1")
        .bind(t.character)
        .bind(json!({"grants":[{"benefit":{"kind":"entry","entry":reference}}]}))
        .execute(&db)
        .await
        .unwrap();
    damage().await;
    assert_eq!(
        count().await.unwrap(),
        1,
        "a qualified damage event maintains the matching school"
    );
    let effects = format!("/characters/{}/effects", t.character);
    t.post(
        &t.dm,
        &effects,
        command(
            &t.get(&t.dm, &effects).await,
            json!({"kind":"requestConcentrationCheck","concentrationId":concentration,
        "dc":16,"circumstance":"Ambiente sintetico"}),
        ),
    )
    .await;
    assert_eq!(
        count().await.unwrap(),
        2,
        "environmental requests remain eligible"
    );
    let change = |rule: Value| {
        sqlx::query("UPDATE grimoria.catalog_entries SET entry=jsonb_set(entry,'{data,concentrationCheck}',$3) WHERE release_id=$1 AND entry_id=$2")
        .bind(release).bind(entry).bind(rule).execute(&db)
    };
    change(json!({"version":1,"benefit":"maintain","on":"damage","school":"illusion"}))
        .await
        .unwrap();
    damage().await;
    assert_eq!(count().await.unwrap(), 3);
    change(json!({"version":1,"benefit":"maintain","on":"damage","spell":{"target":spell}}))
        .await
        .unwrap();
    damage().await;
    assert_eq!(
        count().await.unwrap(),
        4,
        "an unresolved exact spell reference cannot protect the cast"
    );
    sqlx::query("INSERT INTO grimoria.catalog_relations(release_id,entry_id,kind,target_release_id,target_entry_id) VALUES($1,$2,'/concentrationCheck/spell/target',$1,$3)")
        .bind(release).bind(entry).bind(spell).execute(&db).await.unwrap();
    damage().await;
    assert_eq!(count().await.unwrap(), 4);
    change(json!({"version":1,"benefit":"maintain","on":"damage"}))
        .await
        .unwrap();
    damage().await;
    assert_eq!(
        count().await.unwrap(),
        5,
        "an unscoped rule from another release cannot protect the cast"
    );
    change(json!({"version":1,"benefit":"advantage","on":"anySave"}))
        .await
        .unwrap();
    damage().await;
    let rolls = t.get(&t.dm, "/narrative/rolls?pending=true").await;
    assert!(
        rolls["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["mode"] == "advantage")
    );
}
