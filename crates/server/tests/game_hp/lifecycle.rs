use super::*;

pub(super) async fn enter(db: &PgPool, release: Uuid, slug: &str, mechanics: Value) -> Value {
    let entry = format!("spell.synthetic.{slug}");
    enter_exact(db, release, &entry, "spell", slug, mechanics).await
}

async fn enter_exact(
    db: &PgPool,
    release: Uuid,
    entry: &str,
    kind: &str,
    title: &str,
    mechanics: Value,
) -> Value {
    sqlx::query(
        "INSERT INTO grimoria.catalog_revisions(pack_key,entry_id,revision,fingerprint)
        SELECT pack_key,$2,1,'synthetic' FROM grimoria.catalog_releases WHERE id=$1",
    )
    .bind(release)
    .bind(entry)
    .execute(db)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO grimoria.catalog_entries
        (release_id,pack_key,entry_id,revision,fingerprint,visibility,source_id,kind,entry)
        SELECT id,pack_key,$2,1,'synthetic','public','synthetic',$3,$4
        FROM grimoria.catalog_releases WHERE id=$1",
    )
    .bind(release)
    .bind(entry)
    .bind(kind)
    .bind(if mechanics.is_null() {
        json!({"data":{}})
    } else {
        json!({"data":{"effectLifecycle": mechanics}})
    })
    .execute(db)
    .await
    .unwrap();
    sqlx::query("INSERT INTO grimoria.catalog_translations(release_id,entry_id,language,name,description,aliases)
        VALUES($1,$2,'en',$3,'Fixture','{}')")
        .bind(release).bind(entry).bind(title).execute(db).await.unwrap();
    json!({"packId":"official.phb-2024","packVersion":"1.3.0","entryId":entry,"revision":1})
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn effect_dice_are_physical_and_concentration_end_materializes_only_its_consequence(
    db: PgPool,
) {
    let t = Fixture::new(&db, json!({"current":50,"maximum":50})).await;
    let release = effects::seed_effect_sources(&db, &t).await;
    let cast = concentration::start(&db, &t, release, "2024").await;
    t.post(&t.dm, "/sessions", json!({})).await;
    let blessing = enter(
        &db,
        release,
        "Tiro favorevole",
        json!({"version":1,"physicalRollBonus":{
        "scopes":["attack","save"],"count":1,"sides":4}}),
    )
    .await;
    let bane = enter(
        &db,
        release,
        "Tiro sfavorevole",
        json!({"version":1,"physicalRollBonus":{
        "scopes":["attack","save"],"count":1,"sides":4,"sign":"subtract"}}),
    )
    .await;
    let ending = enter(
        &db,
        release,
        "Velocità sintetica",
        json!({"version":1,"onEnd":{
        "kind":"restrictMovementAndActions","until":"endOfTargetNextTurn"}}),
    )
    .await;
    let path = format!("/characters/{}/effects", t.character);
    for (reference, dependency) in [
        (&blessing, None),
        (&blessing, None),
        (&bane, None),
        (&ending, Some(cast)),
    ] {
        let view = t.get(&t.dm, &path).await;
        t.post(
            &t.dm,
            &path,
            command(
                &view,
                json!({"kind":"apply",
            "effect":{"name":"","description":"","reference":reference,
                "modifiers":[],"concentration":false,"concentrationId":dependency}}),
            ),
        )
        .await;
    }
    let hp = t.get(&t.dm, &t.hp()).await;
    t.post(
        &t.dm,
        &t.hp(),
        command(
            &hp,
            json!({"kind":"damage","basis":"final",
        "parts":[{"type":"generic","amount":7}]}),
        ),
    )
    .await;
    let roll = &t.get(&t.player, "/narrative/rolls?pending=true").await["items"][0];
    assert_eq!(roll["reason"], "concentration");
    assert_eq!(
        roll["recipients"][0]["bonusDice"],
        json!([
            {"count":1,"sides":4,"sign":"add"},{"count":1,"sides":4,"sign":"subtract"},
        ])
    );
    assert!(roll.get("dc").is_none());
    let owner = t.get(&t.player, &path).await;
    t.post(
        &t.player,
        &path,
        command(
            &owner,
            json!({"kind":"endConcentration","concentrationId":cast}),
        ),
    )
    .await;
    let after = t.get(&t.player, &path).await;
    assert!(after["concentration"].is_null());
    let effects = after["effects"].as_array().unwrap();
    assert_eq!(effects.len(), 4);
    let consequence = effects
        .iter()
        .find(|row| row["name"] == "Recupero dall’effetto")
        .unwrap();
    assert_eq!(consequence["duration"]["status"], "suspended");
    assert_eq!(consequence["duration"]["anchor"], "turnEnd");
    assert_eq!(
        t.get(&t.player, "/narrative/rolls?pending=true").await["items"],
        json!([])
    );
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn scoped_physical_penalty_is_fresh_per_roll_and_ends_on_its_intelligence_save(db: PgPool) {
    let t = Fixture::new(&db, json!({"current":50,"maximum":50})).await;
    let release = effects::seed_effect_sources(&db, &t).await;
    concentration::start(&db, &t, release, "2024").await;
    t.post(&t.dm, "/sessions", json!({})).await;
    let penalty = enter(&db, release, "penalita-fisica", json!({"version":1,
        "physicalRollBonus":{"scopes":["attack","abilityCheck","concentration"],"count":1,"sides":6,"sign":"subtract"},
        "endOnSave":{"ability":"int","when":"endOfTargetTurn"}
    })).await;
    let bane = enter(&db, release, "sottrazione-ordinaria", json!({"version":1,
        "physicalRollBonus":{"scopes":["attack","save","concentration"],"count":1,"sides":4,"sign":"subtract"}
    })).await;
    let target = Uuid::new_v4();
    sqlx::query("INSERT INTO grimoria.characters(id,campaign_id,account_id,name,status) VALUES($1,$2,$3,'Bersaglio sintetico','active')")
        .bind(target).bind(t.campaign).bind(t.other.id).execute(&db).await.unwrap();
    let sheet = format!("/characters/{}/effects", t.character);
    let mut ids = Vec::new();
    for source in [&penalty, &penalty, &bane] {
        let view = t.get(&t.dm, &sheet).await;
        t.post(&t.dm, &sheet, command(&view, json!({"kind":"apply","effect":{
            "name":"","description":"","reference":source,"modifiers":[],"concentration":false
        }}))).await;
        let updated = t.get(&t.dm, &sheet).await;
        ids.push(updated["effects"].as_array().unwrap().last().unwrap()["id"].clone());
    }
    let view = t.get(&t.dm, &sheet).await;
    let expected_request = |kind: &str, stat: Option<&str>, fields: Value| {
        let mut payload = json!({"kind":kind,"stat":stat,"recipients":[t.character],"label":"Tiro fisico", "mode":"normal",
            "protocolVersion":1,"commandId":Uuid::new_v4(),"expectedMembershipEpoch":view["membershipEpoch"]});
        payload
            .as_object_mut()
            .unwrap()
            .extend(fields.as_object().unwrap().clone());
        payload
    };
    let six = json!({"count":1,"sides":6,"sign":"subtract"});
    let four = json!({"count":1,"sides":4,"sign":"subtract"});
    for (kind, stat, context, expected) in [
        (
            "attack",
            None,
            json!({"attackContext":{"target":{"kind":"character","characterId":target}}}),
            json!([six, four]),
        ),
        ("ability", Some("int"), json!({}), json!([six])),
        ("skill", Some("perception"), json!({}), json!([six])),
        ("initiative", None, json!({}), json!([six])),
        ("save", Some("con"), json!({}), json!([four])),
    ] {
        let sent = expected_request(kind, stat, context);
        let receipt = t.post(&t.dm, "/narrative/rolls", sent.clone()).await;
        assert_eq!(receipt, t.post(&t.dm, "/narrative/rolls", sent).await);
        let detail = t
            .get(
                &t.player,
                &format!("/narrative/rolls/{}", receipt["id"].as_str().unwrap()),
            )
            .await;
        assert_eq!(
            detail["recipients"][0]["bonusDice"], expected,
            "{kind}: {detail}"
        );
    }
    let mut concentration_rolls = Vec::new();
    for amount in [4, 6] {
        let hp = t.get(&t.dm, &t.hp()).await;
        t.post(&t.dm,&t.hp(),command(&hp,json!({"kind":"damage","basis":"final","parts":[{"type":"generic","amount":amount}]}))).await;
        let view = t.get(&t.player, "/narrative/rolls?pending=true").await;
        let roll = &view["items"][0];
        assert_eq!(roll["reason"], "concentration");
        assert_eq!(roll["recipients"][0]["bonusDice"], json!([six, four]));
        concentration_rolls.push(roll["id"].clone());
    }
    assert_ne!(concentration_rolls[0], concentration_rolls[1]);

    for (id, total, expected) in [(0, 13, "retained"), (1, 15, "ended"), (0, 18, "ended")] {
        let sent = expected_request(
            "save",
            Some("int"),
            json!({"endEffectId":ids[id],"expectedSessionId":view["sessionId"],"dc":15}),
        );
        let roll = t.post(&t.dm, "/narrative/rolls", sent).await;
        let path = format!("/narrative/rolls/{}", roll["id"].as_str().unwrap());
        let player = t.get(&t.player, &path).await;
        assert_eq!(player["recipients"][0]["bonusDice"], json!([four]));
        let player_sheet = t.get(&t.player, &sheet).await;
        let (status,response) = t.request(&t.player,Method::PUT,&format!("{path}/{}",t.character),json!({
            "protocolVersion":1,"commandId":Uuid::new_v4(),"expectedMembershipEpoch":player_sheet["membershipEpoch"],
            "expectedRevision":1,"action":"answer","total":total
        })).await;
        assert_eq!(status, StatusCode::OK, "{response}");
        let (status,response) = t.request(&t.second_dm,Method::PUT,&format!("{path}/{}",t.character),json!({
            "protocolVersion":1,"commandId":Uuid::new_v4(),"expectedMembershipEpoch":t.get(&t.second_dm,&sheet).await["membershipEpoch"],
            "expectedRevision":2,"action":"resolveEffectSave"
        })).await;
        assert_eq!(status, StatusCode::OK, "{response}");
        assert_eq!(response["effectSaveOutcome"], expected);
    }
    let after = t
        .post(
            &t.dm,
            "/narrative/rolls",
            expected_request("skill", Some("perception"), json!({})),
        )
        .await;
    let view = t
        .get(
            &t.player,
            &format!("/narrative/rolls/{}", after["id"].as_str().unwrap()),
        )
        .await;
    assert!(view["recipients"][0].get("bonusDice").is_none());
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn revised_end_consequence_breaks_the_other_casters_concentration(db: PgPool) {
    let t = Fixture::new(&db, json!({"current":30,"maximum":30})).await;
    let release = effects::seed_effect_sources(&db, &t).await;
    t.post(&t.dm, "/sessions", json!({})).await;
    let first = concentration::start(&db, &t, release, "2024").await;
    let target = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO grimoria.characters(id,campaign_id,account_id,name,status)
                  VALUES($1,$2,$3,'Secondo','active')",
    )
    .bind(target)
    .bind(t.campaign)
    .bind(t.other.id)
    .execute(&db)
    .await
    .unwrap();
    sqlx::query("INSERT INTO grimoria.character_sheets(character_id,campaign_id,account_id,mode,build,state)
         VALUES($1,$2,$3,'transcription','{}','{\"hitPoints\":{\"current\":18,\"maximum\":18}}')")
        .bind(target).bind(t.campaign).bind(t.other.id).execute(&db).await.unwrap();
    let second = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO grimoria.character_concentrations
       (campaign_id,character_id,id,release_id,entry_id,source_revision,edition)
       VALUES($1,$2,$3,$4,'spell.phb-2024.n-1-shield',3,'2024')",
    )
    .bind(t.campaign)
    .bind(target)
    .bind(second)
    .bind(release)
    .execute(&db)
    .await
    .unwrap();
    let source = enter(
        &db,
        release,
        "cessazione-2024",
        json!({"version":1,"onEnd":{
        "kind":"incapacitatedAndZeroSpeed","until":"endOfTargetNextTurn"}}),
    )
    .await;
    let target_path = format!("/characters/{target}/effects");
    let dm = t.get(&t.dm, &target_path).await;
    t.post(
        &t.dm,
        &target_path,
        command(
            &dm,
            json!({"kind":"apply","effect":{
        "name":"","description":"","reference":source,"modifiers":[],
        "concentration":false,"concentrationId":first}}),
        ),
    )
    .await;
    let caster_path = format!("/characters/{}/effects", t.character);
    let owner = t.get(&t.player, &caster_path).await;
    t.post(
        &t.player,
        &caster_path,
        command(
            &owner,
            json!({"kind":"endConcentration","concentrationId":first}),
        ),
    )
    .await;
    let after = t.get(&t.other, &target_path).await;
    assert!(after["concentration"].is_null());
    assert_eq!(after["effects"][0]["condition"], "incapacitated");
    let ended: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM grimoria.character_concentrations
        WHERE id=ANY($1) AND ended_at IS NOT NULL",
    )
    .bind([first, second])
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(ended, 2);
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn a_creature_keeps_its_own_cast_effect_consequence_after_concentration_ends(db: PgPool) {
    let t = Fixture::new(&db, json!({"current":30,"maximum":30})).await;
    let release = effects::seed_effect_sources(&db, &t).await;
    reaction::start(&t).await;
    let spell = enter(
        &db,
        release,
        "cessazione-creatura",
        json!({"version":1,"condition":{"kind":"invisible","edition":"2024"},"onEnd":{
        "kind":"incapacitatedAndZeroSpeed","until":"endOfTargetNextTurn"}}),
    )
    .await;
    let cast = concentration::start(&db, &t, release, "2024").await;
    let player = t.get(&t.player, &t.hp()).await;
    let epoch: Uuid = serde_json::from_value(player["membershipEpoch"].clone()).unwrap();
    let session: Uuid = serde_json::from_value(player["sessionId"].clone()).unwrap();
    sqlx::query("INSERT INTO grimoria.magic_casts
        (id,campaign_id,character_id,membership_epoch,session_id,status,selection,preview,spell_release_id)
        VALUES($1,$2,$3,$4,$5,'confirmed',$6,$7,$8)")
        .bind(cast).bind(t.campaign).bind(t.character).bind(epoch).bind(session)
        .bind(json!({"spell":spell,"source":spell,"mode":"slot","level":1,
            "targets":[{"kind":"area","text":"Una zona del tavolo"}]}))
        .bind(json!({"option":{"appliesEffect":true},"concentrationAfter":cast}))
        .bind(release).execute(&db).await.unwrap();
    let path = format!("/magic/{cast}/effects");
    assert_eq!(
        t.request(&t.player, Method::GET, &path, Value::Null)
            .await
            .0,
        StatusCode::FORBIDDEN
    );
    let list = t.get(&t.dm, &path).await;
    let creature = &list["creatures"][0];
    assert_eq!(creature["name"], "Gufo");
    assert_ne!(creature["participantId"], creature["presentationId"]);
    let apply = json!({"commandId":Uuid::new_v4(),"protocolVersion":1,"expectedSessionId":session,
        "expectedMembershipEpoch":list["membershipEpoch"],"castRevision":list["castRevision"],
        "expectedRevision":creature["expectedRevision"],"encounterId":creature["encounterId"],
        "participantId":creature["participantId"]});
    let receipt = t.post(&t.dm, &path, apply.clone()).await;
    assert_eq!(t.post(&t.dm, &path, apply).await, receipt);
    assert_eq!(t.get(&t.dm, &path).await["creatures"][0]["applied"], true);
    let active = t.get(&t.dm, "/combat").await;
    let target_view = active["active"]["participants"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == creature["participantId"])
        .unwrap();
    let active_effect = &target_view["effects"][0];
    assert_eq!(active_effect["reference"], spell);
    assert_eq!(active_effect["qualified"], true);
    assert_eq!(active_effect["condition"], "invisible");
    let sheet = format!("/characters/{}/effects", t.character);
    let end = command(
        &t.get(&t.player, &sheet).await,
        json!({"kind":"endConcentration","concentrationId":cast}),
    );
    t.post(&t.player, &sheet, end.clone()).await;
    let active = t.get(&t.dm, "/combat").await;
    let find_target = |view: &Value| {
        view["active"]["participants"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["name"] == "Gufo")
            .unwrap()
            .clone()
    };
    let target = find_target(&active);
    let applied = &target["effects"][0];
    assert_eq!(applied["name"], "Recupero dall’effetto", "{target}");
    assert_eq!(applied["condition"], "incapacitated");
    assert_eq!(
        find_target(&t.get(&t.dm, "/combat").await)["effects"],
        target["effects"]
    );
    t.post(&t.player, &sheet, end).await;
    assert_eq!(
        find_target(&t.get(&t.dm, "/combat").await)["effects"],
        target["effects"]
    );
    reaction::combat(&t, "nextTurn", json!({})).await;
    assert_eq!(
        find_target(&t.get(&t.dm, "/combat").await)["effects"],
        target["effects"]
    );
    reaction::combat(&t, "nextTurn", json!({})).await;
    assert_eq!(
        find_target(&t.get(&t.dm, "/combat").await)["effects"],
        json!([])
    );
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn area_attestation_and_disease_rules_are_active_only_for_the_recorded_subject(db: PgPool) {
    let t = Fixture::new(&db, json!({"current":12,"maximum":30})).await;
    let release = effects::seed_effect_sources(&db, &t).await;
    t.post(&t.dm, "/sessions", json!({})).await;
    let silence = enter(
        &db,
        release,
        "area-sintetica",
        json!({"version":1,
        "castingRestriction":{"kind":"verbalUnavailable"},
        "wholeTargetInside":{"thunderImmunity":true,"deafened":true}}),
    )
    .await;
    let floor = enter(
        &db,
        release,
        "spossatezza-sintetica",
        json!({"version":1,
        "recoveryRestriction":{"kind":"exhaustionFloorOne"}}),
    )
    .await;
    let disease = enter(
        &db,
        release,
        "riposo-sintetico",
        json!({"version":1,
        "recoveryRestriction":{"kind":"noLongRestHealingOrExhaustion"}}),
    )
    .await;
    let effects = format!("/characters/{}/effects", t.character);
    for (source, attestation) in [(silence, true), (floor, false), (disease, false)] {
        let view = t.get(&t.dm, &effects).await;
        t.post(
            &t.dm,
            &effects,
            command(
                &view,
                json!({"kind":"apply","effect":{
            "name":"","description":"","reference":source,"modifiers":[],
            "concentration":false,"wholeTargetInside":attestation}}),
            ),
        )
        .await;
    }
    let view = t.get(&t.player, &effects).await;
    assert_eq!(view["effects"][0]["condition"], "deafened");
    assert!(view["effects"][0].get("wholeTargetInside").is_none());
    assert_eq!(
        t.get(&t.dm, &effects).await["effects"][0]["wholeTargetInside"],
        true
    );
    let hp = t.hp();
    let view = t.get(&t.dm, &hp).await;
    let damage = t
        .post(
            &t.dm,
            &hp,
            command(
                &view,
                json!({"kind":"damage","basis":"original",
        "parts":[{"type":"thunder","amount":7}]}),
            ),
        )
        .await;
    assert_eq!(damage["resolution"]["totalDamage"], 0);
    let roster = t.get(&t.dm, "/rests").await;
    let rest = json!({"protocolVersion":1,"commandId":Uuid::new_v4(),"expectedSessionId":roster["sessionId"],
        "expectedMembershipEpoch":roster["membershipEpoch"],"kind":"long","requirementsConfirmed":true,
        "participants":[{"characterId":t.character,"expectedRevision":roster["participants"][0]["revision"]}]});
    t.post(&t.dm, "/rests", rest).await;
    assert_eq!(t.get(&t.player, &hp).await["hitPoints"]["current"], 12);
    let view = t.get(&t.dm, &effects).await;
    let disease = view["effects"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["name"] == "riposo-sintetico")
        .unwrap();
    t.post(
        &t.dm,
        &effects,
        command(&view, json!({"kind":"end","effectId":disease["id"]})),
    )
    .await;
    let roster = t.get(&t.dm, "/rests").await;
    t.post(
        &t.dm,
        "/rests",
        json!({"protocolVersion":1,"commandId":Uuid::new_v4(),"expectedSessionId":roster["sessionId"],
            "expectedMembershipEpoch":roster["membershipEpoch"],"kind":"long","requirementsConfirmed":true,
            "participants":[{"characterId":t.character,"expectedRevision":roster["participants"][0]["revision"]}]}),
    )
    .await;
    assert_eq!(t.get(&t.player, &hp).await["hitPoints"]["current"], 30);
    assert_eq!(
        t.get(&t.player, &format!("/characters/{}/sheet", t.character))
            .await["runtimeStatistics"]["values"]["roll.attack"]["value"]
            .as_f64(),
        Some(-2.0)
    );
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn damage_through_temporary_points_ends_only_waking_effects(db: PgPool) {
    let t = Fixture::new(&db, json!({"current":30,"maximum":30,"temporary":5})).await;
    let release = effects::seed_effect_sources(&db, &t).await;
    reaction::start(&t).await;
    let source = enter(
        &db,
        release,
        "sonno-sintetico",
        json!({"version":1,"endOnDamage":true}),
    )
    .await;
    let sleep = json!({"name":"", "description":"", "reference":source, "modifiers":[],
        "concentration":false,"condition":"unconscious"});
    let unrelated = json!({"name":"Vincolo", "description":"", "modifiers":[],
        "concentration":false,"condition":"grappled"});
    let path = format!("/characters/{}/effects", t.character);
    let combat = t.get(&t.dm, "/combat").await;
    let creature = combat["active"]["participants"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["name"] == "Gufo")
        .unwrap()["id"]
        .clone();
    for effect in [sleep, unrelated] {
        let view = t.get(&t.dm, &path).await;
        t.post(
            &t.dm,
            &path,
            command(&view, json!({"kind":"apply","effect":effect})),
        )
        .await;
        reaction::combat(
            &t,
            "condition",
            json!({"participantId":creature,
            "operation":"apply", "effect":effect}),
        )
        .await;
    }
    for (damage, effects_after) in [(0, 2), (3, 1)] {
        let operation = json!({"kind":"damage","basis":"final",
            "parts":[{"type":"generic","amount":damage}]});
        let view = t.get(&t.dm, &t.hp()).await;
        t.post(&t.dm, &t.hp(), command(&view, operation.clone()))
            .await;
        reaction::combat(
            &t,
            "creatureHp",
            json!({"participantId":creature,
            "operation":operation}),
        )
        .await;
        let effects = t.get(&t.player, &path).await;
        assert_eq!(effects["effects"].as_array().unwrap().len(), effects_after);
        let combat = t.get(&t.dm, "/combat").await;
        let creature_view = combat["active"]["participants"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["id"] == creature)
            .unwrap();
        assert_eq!(
            creature_view["effects"].as_array().unwrap().len(),
            effects_after
        );
        assert!(
            creature_view["effects"]
                .as_array()
                .unwrap()
                .iter()
                .any(|effect| effect["condition"] == "grappled")
        );
    }
    let hp = t.get(&t.player, &t.hp()).await;
    assert_eq!(hp["hitPoints"]["current"], 30);
    assert_eq!(hp["hitPoints"]["temporary"], 2);
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn the_dm_can_record_an_automatic_failure_without_a_physical_total(db: PgPool) {
    let t = Fixture::new(&db, json!({"current":30,"maximum":30})).await;
    effects::seed_effect_sources(&db, &t).await;
    t.post(&t.dm, "/sessions", json!({})).await;
    let effects = format!("/characters/{}/effects", t.character);
    let profile = t.get(&t.dm, &effects).await;
    t.post(&t.dm, &effects, command(&profile, json!({"kind":"apply","effect":{
        "name":"Blocco","description":"","modifiers":[],"concentration":false,"condition":"paralyzed"
    }}))).await;
    let dm = t.get(&t.dm, &t.hp()).await;
    let another_dm = t.get(&t.second_dm, &t.hp()).await;
    let owner = t.get(&t.player, &t.hp()).await;
    let roll = t
        .post(
            &t.dm,
            "/narrative/rolls",
            json!({"protocolVersion":1,"commandId":Uuid::new_v4(),
         "expectedMembershipEpoch":dm["membershipEpoch"],"recipients":[t.character],
         "label":"Salvezza sintetica","kind":"save","stat":"dex","mode":"normal","dc":18}),
        )
        .await;
    let roll_path = format!("/narrative/rolls/{}", roll["id"].as_str().unwrap());
    let pending = t.get(&t.player, &roll_path).await;
    assert!(pending.get("dc").is_none());
    assert_eq!(pending["recipients"][0]["automaticFailure"], true);
    assert_eq!(pending["recipients"][0]["canConfirmAutomaticFailure"], true);
    let change = format!("{roll_path}/{}", t.character);
    let attempt = |profile: &Value, action: &str, total: Option<i32>| {
        json!({"protocolVersion":1,
        "commandId":Uuid::new_v4(),"expectedMembershipEpoch":profile["membershipEpoch"],
        "expectedRevision":pending["recipients"][0]["revision"],"action":action,"total":total})
    };
    assert_eq!(
        t.request(
            &t.player,
            Method::PUT,
            &change,
            attempt(&owner, "confirmFailure", None)
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        t.request(
            &t.player,
            Method::PUT,
            &change,
            attempt(&owner, "answer", Some(20))
        )
        .await
        .0,
        StatusCode::CONFLICT
    );
    let confirmation = attempt(&another_dm, "confirmFailure", None);
    let result = t
        .request(&t.second_dm, Method::PUT, &change, confirmation.clone())
        .await;
    assert_eq!(result.0, StatusCode::OK, "{}", result.1);
    assert_eq!(
        t.request(&t.second_dm, Method::PUT, &change, confirmation)
            .await,
        result
    );
    let answered = t.get(&t.dm, &roll_path).await;
    assert_eq!(answered["recipients"][0]["status"], "answered");
    assert!(answered["recipients"][0]["total"].is_null());
    assert_eq!(answered["recipients"][0]["suggestedSuccess"], false);
    let player_answered = t.get(&t.player, &roll_path).await;
    assert!(
        player_answered["recipients"][0]
            .get("suggestedSuccess")
            .is_none()
    );
    assert!(player_answered.get("dc").is_none());
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn revised_initiative_conditions_cancel_each_other_on_the_same_request(db: PgPool) {
    let t = Fixture::new(&db, json!({"current":30,"maximum":30})).await;
    let release = effects::seed_effect_sources(&db, &t).await;
    t.post(&t.dm, "/sessions", json!({})).await;
    let path = format!("/characters/{}/effects", t.character);
    for (name, slug, code, expected, end_after) in [
        (
            "Sorpreso",
            "status-surprised",
            None,
            Some("disadvantage"),
            true,
        ),
        (
            "Invisibile",
            "condition-invisible",
            Some("invisible"),
            Some("advantage"),
            false,
        ),
        (
            "Stordito",
            "condition-stunned",
            Some("stunned"),
            None,
            false,
        ),
    ] {
        let source = enter_exact(
            &db,
            release,
            &format!("condition.phb-2024.{slug}"),
            "condition",
            name,
            Value::Null,
        )
        .await;
        let view = t.get(&t.dm, &path).await;
        t.post(
            &t.dm,
            &path,
            command(
                &view,
                json!({"kind":"apply", "effect":{
                    "name":"","description":"","reference":source,"modifiers":[],
                    "concentration":false,"condition":code
                }}),
            ),
        )
        .await;
        let roll = t
            .post(
                &t.dm,
                "/narrative/rolls",
                json!({"protocolVersion":1,"commandId":Uuid::new_v4(),
         "expectedMembershipEpoch":view["membershipEpoch"],"recipients":[t.character],
         "label":"Iniziativa sintetica","kind":"initiative","mode":"normal"}),
            )
            .await;
        let result = t
            .get(
                &t.player,
                &format!("/narrative/rolls/{}", roll["id"].as_str().unwrap()),
            )
            .await;
        assert_eq!(result["recipients"][0]["mode"].as_str(), expected);
        if end_after {
            let view = t.get(&t.dm, &path).await;
            t.post(
                &t.dm,
                &path,
                command(
                    &view,
                    json!({"kind":"end",
                "effectId":view["effects"][0]["id"]}),
                ),
            )
            .await;
        }
    }
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn a_cast_relation_applies_a_condition_and_a_confirmed_save_ends_only_its_instance(
    db: PgPool,
) {
    let t = Fixture::new(&db, json!({"current":30,"maximum":30})).await;
    let release = effects::seed_effect_sources(&db, &t).await;
    t.post(&t.dm, "/sessions", json!({})).await;
    let sheet = format!("/characters/{}/effects", t.character);
    let dm = t.get(&t.dm, &sheet).await;
    let player = t.get(&t.player, &sheet).await;
    let hidden = enter(
        &db,
        release,
        "invisibilita-sintetica",
        json!({
            "version":1,"condition":{"kind":"invisible","edition":"2024"}
        }),
    )
    .await;
    let immobilized = enter(
        &db,
        release,
        "blocco-sintetico",
        json!({
            "version":1,"condition":{"kind":"paralyzed","edition":"2024"},
            "endOnSave":{"ability":"wis","when":"endOfTargetTurn"}
        }),
    )
    .await;
    let mut ids = Vec::new();
    for (source, condition) in [(hidden, "invisible"), (immobilized, "paralyzed")] {
        let cast = Uuid::new_v4();
        sqlx::query("INSERT INTO grimoria.magic_casts
            (id,campaign_id,character_id,membership_epoch,session_id,status,selection,preview,spell_release_id)
            VALUES($1,$2,$3,$4,$5,'confirmed',$6,$7,$8)")
            .bind(cast).bind(t.campaign).bind(t.character)
            .bind(serde_json::from_value::<Uuid>(player["membershipEpoch"].clone()).unwrap())
            .bind(serde_json::from_value::<Uuid>(dm["sessionId"].clone()).unwrap())
            .bind(json!({"spell":source,"source":source,"mode":"slot","level":1,"targets":[{"kind":"self"}]}))
            .bind(json!({"option":{"appliesEffect":true}})).bind(release).execute(&db).await.unwrap();
        let path = format!("/magic/{cast}/effects");
        let view = t.get(&t.dm, &path).await;
        let target = &view["targets"][0];
        let receipt = t.post(&t.dm, &path, json!({
            "commandId":Uuid::new_v4(),"protocolVersion":1,"expectedSessionId":view["sessionId"],
            "expectedMembershipEpoch":view["membershipEpoch"],"castRevision":view["castRevision"],
            "expectedRevision":target["revision"],"characterId":t.character
        })).await;
        let id = receipt["effectId"].clone();
        let after = t.get(&t.player, &sheet).await;
        let effect = after["effects"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["id"] == id)
            .unwrap();
        assert_eq!(effect["condition"], condition);
        assert_eq!(effect["reference"], source);
        assert!(effect.get("endOnSave").is_none());
        ids.push(id);
    }
    let dm_effects = t.get(&t.dm, &sheet).await;
    assert!(dm_effects["effects"][0].get("endOnSave").is_none());
    assert_eq!(dm_effects["effects"][1]["endOnSave"]["ability"], "wis");
    let request = |target: &Value, ability: &str| {
        json!({"protocolVersion":1,"commandId":Uuid::new_v4(),
            "expectedSessionId":dm["sessionId"],"expectedMembershipEpoch":dm["membershipEpoch"],
            "recipients":[t.character],"label":"Tiro sintetico","kind":"save","stat":ability,
            "mode":"normal","dc":15,"endEffectId":target
        })
    };
    assert_eq!(
        t.request(
            &t.dm,
            Method::POST,
            "/narrative/rolls",
            request(&ids[0], "wis")
        )
        .await
        .0,
        StatusCode::CONFLICT
    );
    assert_eq!(
        t.request(
            &t.dm,
            Method::POST,
            "/narrative/rolls",
            request(&ids[1], "con")
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    let retained = t
        .post(&t.dm, "/narrative/rolls", request(&ids[1], "wis"))
        .await;
    let ended = t
        .post(&t.dm, "/narrative/rolls", request(&ids[1], "wis"))
        .await;
    let obsolete = t
        .post(&t.dm, "/narrative/rolls", request(&ids[1], "wis"))
        .await;
    for (roll, total, expected) in [(retained, 14, "retained"), (ended, 15, "ended")] {
        let path = format!("/narrative/rolls/{}", roll["id"].as_str().unwrap());
        let read = t.get(&t.player, &path).await;
        assert!(read.get("dc").is_none());
        assert!(read["recipients"][0].get("endEffectId").is_none());
        let target = format!("{path}/{}", t.character);
        assert_eq!(t.request(&t.player, Method::PUT, &target, json!({
            "protocolVersion":1,"commandId":Uuid::new_v4(),"expectedMembershipEpoch":player["membershipEpoch"],
            "expectedRevision":read["recipients"][0]["revision"],"action":"answer","total":total
        })).await.0, StatusCode::OK);
        assert_eq!(
            t.get(&t.player, &sheet).await["effects"]
                .as_array()
                .unwrap()
                .len(),
            2
        );
        let read = t.get(&t.dm, &path).await;
        assert_eq!(read["recipients"][0]["canResolveEffectSave"], true);
        let confirmation = json!({"protocolVersion":1,"commandId":Uuid::new_v4(),
            "expectedMembershipEpoch":dm["membershipEpoch"],"expectedRevision":read["recipients"][0]["revision"],
            "action":"resolveEffectSave"});
        let mut forbidden = confirmation.clone();
        forbidden["commandId"] = json!(Uuid::new_v4());
        forbidden["expectedMembershipEpoch"] = player["membershipEpoch"].clone();
        assert_eq!(
            t.request(&t.player, Method::PUT, &target, forbidden)
                .await
                .0,
            StatusCode::FORBIDDEN
        );
        let result = t
            .request(&t.dm, Method::PUT, &target, confirmation.clone())
            .await;
        assert_eq!(result.0, StatusCode::OK, "{}", result.1);
        assert_eq!(result.1["effectSaveOutcome"], expected);
        assert_eq!(
            t.request(&t.dm, Method::PUT, &target, confirmation).await,
            result
        );
    }
    let remaining = t.get(&t.player, &sheet).await;
    assert_eq!(remaining["effects"].as_array().unwrap().len(), 1);
    assert_eq!(remaining["effects"][0]["id"], ids[0]);
    let obsolete = format!("/narrative/rolls/{}", obsolete["id"].as_str().unwrap());
    assert_eq!(
        t.get(&t.player, &obsolete).await["recipients"][0]["status"],
        "expired"
    );
    assert_eq!(t.request(&t.player, Method::PUT, &format!("{obsolete}/{}", t.character), json!({
        "protocolVersion":1,"commandId":Uuid::new_v4(),"expectedMembershipEpoch":player["membershipEpoch"],
        "expectedRevision":1,"action":"answer","total":20
    })).await.0, StatusCode::CONFLICT);
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn natural_turn_expiry_runs_the_same_consequence_for_sheet_and_creature(db: PgPool) {
    let t = Fixture::new(&db, json!({"current":30,"maximum":30})).await;
    let release = effects::seed_effect_sources(&db, &t).await;
    reaction::start(&t).await;
    let focus = concentration::start(&db, &t, release, "2024").await;
    let source = enter(
        &db,
        release,
        "conseguenza-alla-scadenza",
        json!({"version":1,
            "onEnd":{"kind":"incapacitatedAndZeroSpeed","until":"endOfTargetNextTurn"}
        }),
    )
    .await;
    let sheet = format!("/characters/{}/effects", t.character);
    let encounter = t.get(&t.dm, "/combat").await;
    let participants = encounter["active"]["participants"].as_array().unwrap();
    let player = participants
        .iter()
        .find(|row| row["characterId"] == json!(t.character))
        .unwrap();
    let creature = participants
        .iter()
        .find(|row| row["name"] == "Gufo")
        .unwrap();
    let creature_id = &creature["id"];
    let applied =
        json!({"name":"","description":"","reference":source,"modifiers":[],"concentration":false});
    for participant in [&player["id"], creature_id] {
        for effect in [
            applied.clone(),
            json!({"name":"Indipendente","condition":"invisible"}),
        ] {
            reaction::combat(
                &t,
                "condition",
                json!({"participantId":participant,"operation":"apply","effect":effect}),
            )
            .await;
        }
        let view = t.get(&t.dm, "/combat").await;
        let current = view["active"]["participants"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| &row["id"] == participant)
            .unwrap();
        assert_eq!(current["effects"].as_array().unwrap().len(), 2);
        let id = current["effects"][0]["id"].clone();
        reaction::combat(&t,"anchorEffect",json!({"participantId":participant,"effectId":id,
            "rounds":1,"anchor":"turnEnd","anchorParticipantId":participant,"expectedSheetRevision":current["sheetRevision"]})).await;
    }
    assert_eq!(
        t.get(&t.dm, &sheet).await["concentration"]["id"],
        json!(focus)
    );
    reaction::combat(&t, "nextTurn", json!({})).await;
    let residual = t.get(&t.dm, &sheet).await;
    assert!(residual["concentration"].is_null());
    let assert_new = |items: &Value| {
        let effects = items.as_array().unwrap();
        assert_eq!(effects.len(), 2, "{items}");
        assert!(
            effects
                .iter()
                .any(|effect| effect["name"] == "Indipendente")
        );
        let next = effects
            .iter()
            .find(|effect| effect["name"] == "Recupero dall’effetto")
            .unwrap();
        assert_eq!(next["duration"]["roundsRemaining"], 1);
        assert_eq!(next["duration"]["anchor"], "turnEnd");
    };
    assert_new(&residual["effects"]);
    reaction::combat(&t, "nextTurn", json!({})).await;
    let owl = |view: &Value| {
        view["active"]["participants"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| &row["id"] == creature_id)
            .unwrap()["effects"]
            .clone()
    };
    assert_new(&owl(&t.get(&t.dm, "/combat").await));
    reaction::combat(&t, "nextTurn", json!({})).await;
    assert_eq!(
        t.get(&t.dm, &sheet).await["effects"][0]["name"],
        "Indipendente"
    );
    assert_eq!(
        t.get(&t.dm, &sheet).await["effects"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    reaction::combat(&t, "nextTurn", json!({})).await;
    let final_owl = owl(&t.get(&t.dm, "/combat").await);
    assert_eq!(final_owl.as_array().unwrap().len(), 1);
    assert_eq!(final_owl[0]["name"], "Indipendente");
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn a_boundary_cannot_restore_an_effect_retired_by_the_same_concentration_cascade(db: PgPool) {
    let t = Fixture::new(&db, json!({"current":30,"maximum":30})).await;
    let release = effects::seed_effect_sources(&db, &t).await;
    t.post(&t.dm, "/sessions", json!({})).await;
    let focus = concentration::start(&db, &t, release, "2024").await;
    let ally = Uuid::from_u128(u128::MAX);
    sqlx::query("INSERT INTO grimoria.characters(id,campaign_id,account_id,name,status) VALUES($1,$2,$3,'Alleato','active')")
        .bind(ally).bind(t.campaign).bind(t.other.id).execute(&db).await.unwrap();
    sqlx::query("INSERT INTO grimoria.character_sheets(character_id,campaign_id,account_id,mode,build,state)
        VALUES($1,$2,$3,'transcription','{}',$4)")
        .bind(ally).bind(t.campaign).bind(t.other.id).bind(json!({"hitPoints":{"current":18,"maximum":18}}))
        .execute(&db).await.unwrap();
    let source = enter(
        &db,
        release,
        "scadenza-incapacitante",
        json!({"version":1,"onEnd":{
        "kind":"incapacitatedAndZeroSpeed","until":"endOfTargetNextTurn"}}),
    )
    .await;
    reaction::combat(
        &t,
        "startEncounter",
        json!({"title":"Due partecipanti","mode":"hidden","characters":[t.character,ally]}),
    )
    .await;
    let view = t.get(&t.dm, "/combat").await;
    let participant = |character: Uuid| {
        view["active"]["participants"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["characterId"] == character.to_string())
            .unwrap()["id"]
            .clone()
    };
    let caster = participant(t.character);
    for row in view["active"]["rows"].as_array().unwrap() {
        let total = if row["members"].as_array().unwrap().contains(&caster) {
            18
        } else {
            12
        };
        reaction::combat(&t, "initiative", json!({"rowId":row["id"],"total":total})).await;
    }
    reaction::combat(&t, "startTurns", json!({})).await;
    let caster_path = format!("/characters/{}/effects", t.character);
    let ally_path = format!("/characters/{ally}/effects");
    for (path, effect) in [
        (
            &caster_path,
            json!({"name":"","description":"","concentration":false,"modifiers":[],"reference":source}),
        ),
        (
            &ally_path,
            json!({"name":"Indipendente","description":"","concentration":false,"modifiers":[]}),
        ),
        (
            &ally_path,
            json!({"name":"Dipendente","description":"","concentration":false,"modifiers":[],"concentrationId":focus}),
        ),
    ] {
        t.post(
            &t.dm,
            path,
            command(
                &t.get(&t.dm, path).await,
                json!({"kind":"apply","effect":effect}),
            ),
        )
        .await;
    }
    for (path, id, rounds) in [
        (&caster_path, caster.clone(), 1),
        (&ally_path, participant(ally), 2),
    ] {
        let current = t.get(&t.dm, path).await;
        reaction::combat(&t,"anchorEffect",json!({"participantId":id,"anchorParticipantId":caster,
            "effectId":current["effects"][0]["id"],"expectedSheetRevision":current["revision"],"anchor":"turnEnd","rounds":rounds})).await;
    }
    reaction::combat(&t, "nextTurn", json!({})).await;
    assert!(t.get(&t.player, &caster_path).await["concentration"].is_null());
    let ally_state = t.get(&t.other, &ally_path).await;
    assert_eq!(
        ally_state["effects"].as_array().unwrap().len(),
        1,
        "{ally_state}"
    );
    assert_eq!(ally_state["effects"][0]["name"], "Indipendente");
    assert_eq!(ally_state["effects"][0]["duration"]["roundsRemaining"], 1);
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn real_turn_ends_open_one_persistent_save_for_each_affected_participant(db: PgPool) {
    let t = Fixture::new(&db, json!({"current":30,"maximum":30})).await;
    let release = effects::seed_effect_sources(&db, &t).await;
    reaction::start(&t).await;
    let source = enter(
        &db,
        release,
        "vincolo-di-turno",
        json!({
            "version":1,"condition":{"kind":"paralyzed","edition":"2024"},
            "endOnSave":{"ability":"wis","when":"endOfTargetTurn"},
            "savingThrowAdvantages":["wis"],
            "physicalRollBonus":{"scopes":["save"],"sign":"subtract","count":1,"sides":6,
                "consume":"nextEligibleRoll"}
        }),
    )
    .await;
    let sheet = format!("/characters/{}/effects", t.character);
    let dm = t.get(&t.dm, &sheet).await;
    let creature_row = |view: &Value| {
        view["active"]["participants"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["name"] == "Gufo")
            .unwrap()
            .clone()
    };
    let creature = creature_row(&t.get(&t.dm, "/combat").await)["id"].clone();
    let effect =
        json!({"name":"","description":"","reference":source,"modifiers":[],"concentration":false});
    t.post(
        &t.dm,
        &sheet,
        command(&dm, json!({"kind":"apply","effect":effect})),
    )
    .await;
    for payload in [
        effect,
        json!({"name":"Altro effetto","condition":"invisible"}),
    ] {
        reaction::combat(
            &t,
            "condition",
            json!({"participantId":creature,
            "operation":"apply", "effect":payload}),
        )
        .await;
    }
    let dm_effects = t.get(&t.dm, &sheet).await;
    let id = dm_effects["effects"][0]["id"].clone();
    assert_eq!(dm_effects["effects"][0]["endOnSave"]["available"], false);
    let save_request = |window: &Value| {
        json!({"protocolVersion":1,"commandId":Uuid::new_v4(),
            "expectedSessionId":dm["sessionId"],"expectedMembershipEpoch":dm["membershipEpoch"],
            "recipients":[t.character],"label":"Tiro sintetico","kind":"save","stat":"wis",
            "mode":"normal","dc":15,"endEffectId":id,"effectSaveWindowId":window
        })
    };
    assert_eq!(
        t.request(
            &t.dm,
            Method::POST,
            "/narrative/rolls",
            save_request(&Value::Null)
        )
        .await
        .0,
        StatusCode::CONFLICT
    );
    reaction::combat(&t, "nextTurn", json!({})).await;
    let ready = t.get(&t.dm, &sheet).await;
    assert_eq!(ready["effects"][0]["endOnSave"]["available"], true);
    let first_window = &ready["effects"][0]["endOnSave"]["opportunityId"];
    assert!(first_window.is_string());
    assert!(
        creature_row(&t.get(&t.dm, "/combat").await)
            .get("effectSaves")
            .is_none()
    );
    let request = save_request(first_window);
    let first = t.post(&t.dm, "/narrative/rolls", request.clone()).await;
    assert_eq!(t.post(&t.dm, "/narrative/rolls", request).await, first);
    assert_eq!(
        t.request(
            &t.dm,
            Method::POST,
            "/narrative/rolls",
            save_request(first_window)
        )
        .await
        .0,
        StatusCode::CONFLICT
    );
    reaction::combat(&t, "nextTurn", json!({})).await;
    let combat = t.get(&t.dm, "/combat").await;
    let window = creature_row(&combat)["effectSaves"][0].clone();
    assert_eq!(window["ability"], "wis");
    let offer = &window["physicalSaveOffer"];
    let token = &offer["physicalDice"]["token"];
    assert_eq!(offer["mode"], "advantage");
    assert_eq!(
        offer["physicalDice"]["dice"],
        json!([{"count":1,"sides":6,"sign":"subtract"}])
    );
    assert!(token.is_string());
    let creature_save = |view: &Value, window: &Value, total: i32| {
        json!({
            "commandId":Uuid::new_v4(),"protocolVersion":1,"kind":"resolveCreatureEffectSave",
            "expectedRevision":view["active"]["revision"],"encounterId":view["active"]["id"],
            "expectedSessionId":view["sessionId"],"expectedMembershipEpoch":view["membershipEpoch"],
            "payload":{"participantId":creature,"opportunityId":window["id"],"dc":15,"total":total,
                "expectedPhysicalDice":window["physicalSaveOffer"]["physicalDice"]["token"],
                "expectedMode":window["physicalSaveOffer"]["mode"]}
        })
    };
    let mut forbidden = creature_save(&combat, &window, 20);
    forbidden["expectedMembershipEpoch"] =
        t.get(&t.player, &sheet).await["membershipEpoch"].clone();
    assert_eq!(
        t.request(&t.player, Method::POST, "/combat/commands", forbidden)
            .await
            .0,
        StatusCode::FORBIDDEN
    );
    let mut stale_token = creature_save(&combat, &window, 14);
    stale_token["payload"]["expectedPhysicalDice"] = json!("token-superato");
    assert_eq!(
        t.request(&t.dm, Method::POST, "/combat/commands", stale_token)
            .await
            .0,
        StatusCode::CONFLICT
    );
    assert_eq!(
        creature_row(&t.get(&t.dm, "/combat").await)["effectSaves"][0],
        window
    );
    let fail = creature_save(&combat, &window, 14);
    let failed_command = fail["commandId"].clone();
    let receipt = t.post(&t.dm, "/combat/commands", fail.clone()).await;
    assert_eq!(t.post(&t.dm, "/combat/commands", fail).await, receipt);
    let after = creature_row(&t.get(&t.dm, "/combat").await);
    assert!(after.get("effectSaves").is_none());
    assert_eq!(after["effects"].as_array().unwrap().len(), 2);
    let recorded: Value = sqlx::query_scalar(
        "SELECT after_state FROM grimoria.game_events
        WHERE campaign_id=$1 AND command_id=$2::uuid AND after_state ? 'savingThrow'",
    )
    .bind(t.campaign)
    .bind(failed_command.as_str().unwrap())
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(recorded["opportunityId"], window["id"]);
    assert_eq!(recorded["total"], 14);
    assert_eq!(recorded["savingThrow"]["total"], 14);
    assert_eq!(
        recorded["savingThrow"]["bonusDice"],
        offer["physicalDice"]["dice"]
    );
    assert_eq!(recorded["success"], false);
    assert!(recorded["savingThrow"]["id"].is_string());
    reaction::combat(&t, "nextTurn", json!({})).await;
    let path = format!("/narrative/rolls/{}", first["id"].as_str().unwrap());
    assert_eq!(
        t.get(&t.player, &path).await["recipients"][0]["status"],
        "expired"
    );
    assert_eq!(
        t.request(
            &t.dm,
            Method::POST,
            "/narrative/rolls",
            save_request(first_window)
        )
        .await
        .0,
        StatusCode::CONFLICT
    );
    let ready = t.get(&t.dm, &sheet).await;
    let second_window = &ready["effects"][0]["endOnSave"]["opportunityId"];
    assert_ne!(first_window, second_window);
    let second = t
        .post(&t.dm, "/narrative/rolls", save_request(second_window))
        .await;
    reaction::combat(&t, "nextTurn", json!({})).await;
    let combat = t.get(&t.dm, "/combat").await;
    let next = creature_row(&combat)["effectSaves"][0].clone();
    assert_ne!(window["id"], next["id"]);
    assert_eq!(next["physicalSaveOffer"]["mode"], "advantage");
    assert!(next["physicalSaveOffer"]["physicalDice"].is_null());
    let mut replayed = creature_save(&combat, &next, 15);
    replayed["payload"]["expectedPhysicalDice"] = token.clone();
    assert_eq!(
        t.request(&t.dm, Method::POST, "/combat/commands", replayed)
            .await
            .0,
        StatusCode::CONFLICT
    );

    assert_eq!(
        t.request(
            &t.dm,
            Method::POST,
            "/combat/commands",
            creature_save(&combat, &window, 20)
        )
        .await
        .0,
        StatusCode::CONFLICT
    );
    let success = creature_save(&combat, &next, 15);
    let receipt = t.post(&t.dm, "/combat/commands", success.clone()).await;
    assert_eq!(t.post(&t.dm, "/combat/commands", success).await, receipt);
    let after = creature_row(&t.get(&t.dm, "/combat").await);
    assert_eq!(after["effects"].as_array().unwrap().len(), 1);
    assert_eq!(after["effects"][0]["condition"], "invisible");
    let path = format!("/narrative/rolls/{}", second["id"].as_str().unwrap());
    let pending = t.get(&t.player, &path).await;
    assert_eq!(pending["recipients"][0]["status"], "pending");
    let player = t.get(&t.player, &sheet).await;
    let token = &pending["recipients"][0]["physicalDice"]["token"];
    assert!(token.is_string());
    assert_eq!(pending["recipients"][0]["mode"], "advantage");
    let target = format!("{path}/{}", t.character);
    assert_eq!(t.request(&t.player, Method::PUT, &target, json!({
        "protocolVersion":1,"commandId":Uuid::new_v4(),"expectedMembershipEpoch":player["membershipEpoch"],
        "expectedRevision":pending["recipients"][0]["revision"],"action":"answer","total":15,
        "expectedPhysicalDice":token
    })).await.0, StatusCode::OK);
    let answered = t.get(&t.dm, &path).await;
    let result = t.request(&t.dm, Method::PUT, &target, json!({
        "protocolVersion":1,"commandId":Uuid::new_v4(),"expectedMembershipEpoch":dm["membershipEpoch"],
        "expectedRevision":answered["recipients"][0]["revision"],"action":"resolveEffectSave"
    })).await;
    assert_eq!(result.0, StatusCode::OK, "{}", result.1);
    assert_eq!(result.1["effectSaveOutcome"], "ended");
    assert_eq!(t.get(&t.player, &sheet).await["effects"], json!([]));
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn prevented_healing_preserves_damage_temporary_points_and_explicit_corrections(db: PgPool) {
    let t = Fixture::new(&db, json!({"current":8,"maximum":30})).await;
    let release = effects::seed_effect_sources(&db, &t).await;
    reaction::start(&t).await;
    let source = enter(
        &db,
        release,
        "cura-sospesa",
        json!({
            "version":1,"preventHealing":true
        }),
    )
    .await;
    let sheet = format!("/characters/{}/effects", t.character);
    let apply =
        json!({"name":"","description":"","reference":source,"modifiers":[],"concentration":false});
    let view = t.get(&t.dm, &sheet).await;
    t.post(
        &t.dm,
        &sheet,
        command(&view, json!({"kind":"apply","effect":apply})),
    )
    .await;
    let creature_row = |view: &Value| {
        view["active"]["participants"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["name"] == "Gufo")
            .unwrap()
            .clone()
    };
    let creature = creature_row(&t.get(&t.dm, "/combat").await)["id"].clone();
    reaction::combat(
        &t,
        "condition",
        json!({"participantId":creature,
        "operation":"apply","effect":apply}),
    )
    .await;
    let hp = t.hp();
    for (operation, expected) in [
        (
            json!({"kind":"setCurrent","current":15}),
            json!({"current":15,"temporary":0}),
        ),
        (
            json!({"kind":"grantTemporary","amount":5}),
            json!({"current":15,"temporary":5}),
        ),
        (
            json!({"kind":"damage","basis":"final","parts":[{"type":"generic","amount":4}]}),
            json!({"current":15,"temporary":1}),
        ),
        (
            json!({"kind":"heal","amount":5}),
            json!({"current":15,"temporary":1}),
        ),
    ] {
        let view = t.get(&t.dm, &hp).await;
        let after = t.post(&t.dm, &hp, command(&view, operation.clone())).await;
        if operation["kind"] == "heal" {
            assert_eq!(after["resolution"]["healingPrevented"], true);
        }
        assert_eq!(after["resolution"]["after"]["current"], expected["current"]);
        assert_eq!(
            after["resolution"]["after"]["temporary"],
            expected["temporary"]
        );
        reaction::combat(
            &t,
            "creatureHp",
            json!({"participantId":creature,"operation":operation}),
        )
        .await;
        let active = creature_row(&t.get(&t.dm, "/combat").await);
        assert_eq!(active["hp"], expected["current"]);
        assert_eq!(active["temporaryHp"], expected["temporary"]);
    }
    let rest = t.get(&t.dm, "/rests").await;
    t.post(&t.dm, "/rests", json!({"protocolVersion":1,"commandId":Uuid::new_v4(),
        "expectedSessionId":rest["sessionId"],"expectedMembershipEpoch":rest["membershipEpoch"],
        "kind":"long","requirementsConfirmed":true,
        "participants":[{"characterId":t.character,"expectedRevision":rest["participants"][0]["revision"]}]})).await;
    assert_eq!(t.get(&t.player, &hp).await["hitPoints"]["current"], 15);
    let view = t.get(&t.dm, &hp).await;
    t.post(
        &t.dm,
        &hp,
        command(&view, json!({"kind":"setCurrent","current":0})),
    )
    .await;
    let view = t.get(&t.dm, &hp).await;
    let saved = t
        .post(
            &t.dm,
            &hp,
            command(&view, json!({"kind":"deathSave","natural":20,"total":20})),
        )
        .await;
    assert_eq!(saved["life"]["state"], "dying");
    assert_eq!(saved["resolution"]["healingPrevented"], true);
    assert_eq!(saved["resolution"]["after"]["current"], 0);
    let view = t.get(&t.dm, &sheet).await;
    t.post(
        &t.dm,
        &sheet,
        command(
            &view,
            json!({"kind":"end","effectId":view["effects"][0]["id"]}),
        ),
    )
    .await;
    let view = t.get(&t.dm, &hp).await;
    let healed = t
        .post(
            &t.dm,
            &hp,
            command(&view, json!({"kind":"heal","amount":5})),
        )
        .await;
    assert_eq!(healed["life"]["state"], "healthy");
    assert_eq!(healed["resolution"]["after"]["current"], 5);
    let current = creature_row(&t.get(&t.dm, "/combat").await);
    reaction::combat(
        &t,
        "endEffect",
        json!({"participantId":creature,"effectId":current["effects"][0]["id"]}),
    )
    .await;
    reaction::combat(
        &t,
        "creatureHp",
        json!({"participantId":creature,"operation":{"kind":"heal","amount":5}}),
    )
    .await;
    assert_eq!(creature_row(&t.get(&t.dm, "/combat").await)["hp"], 20);
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn automatic_creature_effect_save_cannot_be_succeeded_by_an_artificial_total(db: PgPool) {
    let t = Fixture::new(&db, json!({"current":30,"maximum":30})).await;
    let release = effects::seed_effect_sources(&db, &t).await;
    reaction::start(&t).await;
    let restrained = enter(
        &db,
        release,
        "vincolo-automatico",
        json!({
            "version":1,"condition":{"kind":"paralyzed","edition":"2024"},
            "endOnSave":{"ability":"dex","when":"endOfTargetTurn"},
            "physicalRollBonus":{"scopes":["save"],"sign":"subtract","count":1,"sides":6,
                "consume":"nextEligibleRoll"}
        }),
    )
    .await;
    let separate = enter(
        &db,
        release,
        "secondo-vincolo",
        json!({
            "version":1,"endOnSave":{"ability":"wis","when":"endOfTargetTurn"}
        }),
    )
    .await;
    let creature_row = |view: &Value| {
        view["active"]["participants"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["name"] == "Gufo")
            .unwrap()
            .clone()
    };
    let creature = creature_row(&t.get(&t.dm, "/combat").await)["id"].clone();
    for reference in [&restrained, &separate] {
        reaction::combat(
            &t,
            "condition",
            json!({
                "participantId":creature,"operation":"apply","effect":{"reference":reference}
            }),
        )
        .await;
    }
    for _ in 0..2 {
        reaction::combat(&t, "nextTurn", json!({})).await;
    }
    let view = t.get(&t.dm, "/combat").await;
    let windows = creature_row(&view)["effectSaves"].clone();
    let window = |ability: &str| {
        windows
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["ability"] == ability)
            .unwrap()
    };
    let dex = window("dex");
    let wis = window("wis");
    assert_eq!(dex["physicalSaveOffer"]["automaticFailure"], true);
    assert!(dex["physicalSaveOffer"]["physicalDice"].is_null());
    let wis_token = &wis["physicalSaveOffer"]["physicalDice"]["token"];
    assert!(wis_token.is_string());

    let resolve = |view: &Value,
                   id: &Value,
                   dc: Option<i32>,
                   total: Option<i32>,
                   token: Option<&Value>| {
        json!({
            "commandId":Uuid::new_v4(),"protocolVersion":1,"kind":"resolveCreatureEffectSave",
            "expectedRevision":view["active"]["revision"],"encounterId":view["active"]["id"],
            "expectedSessionId":view["sessionId"],"expectedMembershipEpoch":view["membershipEpoch"],
            "payload":{"participantId":creature,"opportunityId":id,"dc":dc,"total":total,"expectedPhysicalDice":token}
        })
    };
    let recorded = resolve(&view, &dex["id"], Some(15), Some(99), None);
    let response = t.post(&t.dm, "/combat/commands", recorded.clone()).await;
    assert_eq!(
        t.post(&t.dm, "/combat/commands", recorded.clone()).await,
        response
    );
    let persisted: (String, Option<i32>, Option<i32>) =
        sqlx::query_as("SELECT status,dc,total FROM grimoria.effect_turn_saves WHERE id=$1::uuid")
            .bind(dex["id"].as_str().unwrap())
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!(persisted, ("resolved".to_owned(), None, None));
    let event: Value = sqlx::query_scalar(
        "SELECT after_state FROM grimoria.game_events
        WHERE campaign_id=$1 AND command_id=$2::uuid AND kind='combat.command'",
    )
    .bind(t.campaign)
    .bind(recorded["commandId"].as_str().unwrap())
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(event["automaticFailure"], true);
    assert_eq!(event["success"], false);
    assert!(event["savingThrow"].is_null());
    let after = t.get(&t.dm, "/combat").await;
    let member = creature_row(&after);
    assert_eq!(member["effects"].as_array().unwrap().len(), 2);
    assert_eq!(
        member["effectSaves"][0]["physicalSaveOffer"]["physicalDice"]["token"],
        *wis_token
    );
    t.post(
        &t.dm,
        "/combat/commands",
        resolve(&after, &wis["id"], Some(15), Some(17), Some(wis_token)),
    )
    .await;
    let member = creature_row(&t.get(&t.dm, "/combat").await);
    assert_eq!(member["effects"].as_array().unwrap().len(), 1);
    assert_eq!(member["effects"][0]["id"], dex["effectId"]);

    for _ in 0..2 {
        reaction::combat(&t, "nextTurn", json!({})).await;
    }
    let fresh = t.get(&t.dm, "/combat").await;
    let next = creature_row(&fresh)["effectSaves"][0].clone();
    assert_eq!(next["effectId"], dex["effectId"]);
    let command = resolve(&fresh, &next["id"], None, None, None);
    t.post(&t.dm, "/combat/commands", command).await;
    let member = creature_row(&t.get(&t.dm, "/combat").await);
    assert_eq!(member["effects"][0]["id"], dex["effectId"]);
}
