use super::*;

async fn enter(db: &PgPool, release: Uuid, slug: &str, mechanics: Value) -> Value {
    let entry = format!("spell.synthetic.{slug}");
    sqlx::query(
        "INSERT INTO grimoria.catalog_revisions(pack_key,entry_id,revision,fingerprint)
        SELECT pack_key,$2,1,'synthetic' FROM grimoria.catalog_releases WHERE id=$1",
    )
    .bind(release)
    .bind(&entry)
    .execute(db)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO grimoria.catalog_entries
        (release_id,pack_key,entry_id,revision,fingerprint,visibility,source_id,kind,entry)
        SELECT id,pack_key,$2,1,'synthetic','public','synthetic','spell',$3
        FROM grimoria.catalog_releases WHERE id=$1",
    )
    .bind(release)
    .bind(&entry)
    .bind(json!({"data":{"effectLifecycle": mechanics}}))
    .execute(db)
    .await
    .unwrap();
    sqlx::query("INSERT INTO grimoria.catalog_translations(release_id,entry_id,language,name,description,aliases)
        VALUES($1,$2,'en',$3,'Fixture','{}')")
        .bind(release).bind(&entry).bind(slug).execute(db).await.unwrap();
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
        json!({"version":1,"onEnd":{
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
}
