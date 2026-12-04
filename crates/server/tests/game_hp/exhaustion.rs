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
