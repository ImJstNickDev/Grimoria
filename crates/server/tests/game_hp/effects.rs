use super::*;

const LONGSTRIDER: &str = "spell.phb-2024.n-1-longstrider";
const GRAPPLED: &str = "condition.phb-2024.condition-grappled";
const EMERGING_SHIELD: &str = "spell.phb-2024.n-1-shield";

fn reference(entry: &str, revision: i32) -> Value {
    json!({"packId":"official.phb-2024","packVersion":"1.3.0","entryId":entry,"revision":revision})
}

async fn seed_effect_sources(db: &PgPool, fixture: &Fixture) {
    let release = Uuid::new_v4();
    let pack = Uuid::new_v4();
    sqlx::query("INSERT INTO grimoria.catalog_packs (id,pack_id) VALUES ($1,'official.phb-2024')")
        .bind(pack)
        .execute(db)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO grimoria.catalog_releases (id,pack_key,pack_id,version,name,manifest,digest)
         VALUES ($1,$2,'official.phb-2024','1.3.0','Sintetico','{}',repeat('0',64))",
    )
    .bind(release)
    .bind(pack)
    .execute(db)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO grimoria.catalog_sources (release_id,source_id,name,edition,family)
         VALUES ($1,'synthetic','Fonte sintetica','2024','phb')",
    )
    .bind(release)
    .execute(db)
    .await
    .unwrap();
    for (id, kind, revision, visibility, name) in [
        (LONGSTRIDER, "spell", 3, "public", "Passo sintetico"),
        (GRAPPLED, "condition", 1, "public", "Presa sintetica"),
        (EMERGING_SHIELD, "spell", 3, "dm", "Scudo riservato"),
    ] {
        sqlx::query(
            "INSERT INTO grimoria.catalog_revisions (pack_key,entry_id,revision,fingerprint)
             VALUES ($1,$2,$3,'synthetic')",
        )
        .bind(pack)
        .bind(id)
        .bind(revision)
        .execute(db)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO grimoria.catalog_entries
             (release_id,pack_key,entry_id,source_id,kind,revision,fingerprint,visibility,entry)
             VALUES ($1,$2,$3,'synthetic',$4,$5,'synthetic',$6,'{\"data\":{}}')",
        )
        .bind(release)
        .bind(pack)
        .bind(id)
        .bind(kind)
        .bind(revision)
        .bind(visibility)
        .execute(db)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO grimoria.catalog_translations (release_id,entry_id,language,name,description,aliases)
             VALUES ($1,$2,'en',$3,'Contenuto sintetico','{}')",
        ).bind(release).bind(id).bind(name).execute(db).await.unwrap();
    }
    sqlx::query(
        "INSERT INTO grimoria.campaign_catalog_locks (campaign_id,ruleset) VALUES ($1,'2024')",
    )
    .bind(fixture.campaign)
    .execute(db)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO grimoria.campaign_catalog_packs (campaign_id,pack_id,release_id)
         VALUES ($1,'official.phb-2024',$2)",
    )
    .bind(fixture.campaign)
    .bind(release)
    .execute(db)
    .await
    .unwrap();
}

fn apply(effect: Value) -> Value {
    json!({"kind":"apply","effect":effect})
}

fn sourced(entry: &str, revision: i32) -> Value {
    json!({"name":"","description":"Spiegazione privata","concentration":false,
          "reference":reference(entry,revision),"modifiers":[]})
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn effects_recalculate_sheets_and_damage_with_private_revisioned_commands(db: PgPool) {
    let t = Fixture::new(&db, json!({"current":20,"maximum":20})).await;
    seed_effect_sources(&db, &t).await;
    let legacy = Uuid::new_v4();
    let stat = |base, unit| json!({"base":base,"value":base,"unit":unit,"contributions":[]});
    sqlx::query("UPDATE grimoria.character_sheets SET state=jsonb_set(state,'{effects}',$2), evaluation=$3 WHERE character_id=$1")
        .bind(t.character)
        .bind(json!([{"id":legacy,"name":"Annotazione di trascrizione","description":"Manuale."}]))
        .bind(json!({"stats":{"values":{"armor.class":stat(16,None),"movement.walk":stat(30,Some("feet")),"movement.swim":stat(20,Some("feet"))}},
                      "armorClassPolicy":{"appliedValue":16}}))
        .execute(&db).await.unwrap();

    let endpoint = format!("/characters/{}/effects", t.character);
    let sheet = format!("/characters/{}/sheet", t.character);
    let history = format!("/history?characterId={}", t.character);
    let hp = t.hp();
    t.post(&t.dm, "/sessions", json!({})).await;
    t.post(
        &t.dm,
        &hp,
        command(
            &t.get(&t.dm, &hp).await,
            json!({"kind":"configureRules","mode":"automatic","defenses":[]}),
        ),
    )
    .await;
    let player = t.get(&t.player, &endpoint).await;
    assert_eq!(player["effects"][0]["id"], json!(legacy));
    assert_eq!(player["canManage"], false);
    assert_eq!(
        t.request(&t.other, Method::GET, &endpoint, Value::Null)
            .await
            .0,
        StatusCode::NOT_FOUND
    );

    let custom = json!({"name":"Protezione del tavolo","description":"Fino a termine esplicito.",
                        "concentration":true,"modifiers":[{"kind":"armorClass","amount":2},
                                                              {"kind":"resistance","damageType":"fire"}]});
    let initial = t.get(&t.dm, &endpoint).await;
    let add = command(&initial, apply(custom.clone()));
    assert_eq!(
        t.request(
            &t.player,
            Method::POST,
            &endpoint,
            command(&player, apply(custom.clone()))
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );
    let replay = t.post(&t.dm, &endpoint, add.clone()).await;
    assert_eq!(t.post(&t.dm, &endpoint, add).await, replay);
    let stale = t
        .request(
            &t.second_dm,
            Method::POST,
            &endpoint,
            command(
                &t.get(&t.second_dm, &endpoint).await,
                apply(sourced(LONGSTRIDER, 999)),
            ),
        )
        .await;
    assert_eq!(stale.0, StatusCode::BAD_REQUEST);
    let stats = t.get(&t.player, &sheet).await;
    assert_eq!(
        stats["evaluation"]["armorClassPolicy"]["appliedValue"].as_f64(),
        Some(18.0)
    );
    assert_eq!(
        stats["runtimeStatistics"]["values"]["armor.class"]["contributions"][0]["description"],
        "Protezione del tavolo"
    );
    let preview_damage = async || {
        let view = t.get(&t.player, &hp).await;
        t.post(&t.player,&format!("{hp}/preview"),json!({
            "expectedRevision":view["revision"],"expectedSessionId":view["sessionId"],
            "expectedMembershipEpoch":view["membershipEpoch"],
            "operation":{"kind":"damage","basis":"original","parts":[{"type":"fire","amount":7}]}
        })).await
    };
    assert_eq!(
        preview_damage().await["resolution"]["parts"][0]["finalAmount"],
        3
    );

    let first = t.get(&t.dm, &endpoint).await;
    let second = t.get(&t.second_dm, &endpoint).await;
    let (a, b) = tokio::join!(
        t.request(
            &t.dm,
            Method::POST,
            &endpoint,
            command(&first, apply(sourced(LONGSTRIDER, 3)))
        ),
        t.request(
            &t.second_dm,
            Method::POST,
            &endpoint,
            command(&second, apply(sourced(LONGSTRIDER, 3)))
        )
    );
    assert!(
        (a.0 == StatusCode::OK && b.0 == StatusCode::CONFLICT)
            || (b.0 == StatusCode::OK && a.0 == StatusCode::CONFLICT)
    );
    let stats = t.get(&t.player, &sheet).await;
    assert_eq!(
        stats["runtimeStatistics"]["values"]["movement.walk"]["value"].as_f64(),
        Some(40.0)
    );
    assert_eq!(
        stats["runtimeStatistics"]["values"]["movement.swim"]["value"].as_f64(),
        Some(30.0)
    );

    for effect in [
        sourced(LONGSTRIDER, 3),
        sourced(GRAPPLED, 1),
        sourced(EMERGING_SHIELD, 3),
    ] {
        let current = t.get(&t.second_dm, &endpoint).await;
        t.post(&t.second_dm, &endpoint, command(&current, apply(effect)))
            .await;
    }
    let player = t.get(&t.player, &endpoint).await;
    let views = player["effects"].as_array().unwrap();
    assert_eq!(
        views
            .iter()
            .filter(|e| e["name"] == "Passo sintetico")
            .count(),
        2
    );
    let mut copies = views
        .iter()
        .filter(|effect| effect["name"] == "Passo sintetico");
    assert_eq!(
        copies.next().unwrap()["qualifiedContributionSuppressed"],
        false
    );
    let duplicate = copies.next().unwrap();
    assert_eq!(duplicate["qualifiedContributionSuppressed"], true);
    assert_eq!(duplicate["modifiers"], json!([]));
    let hidden = views
        .iter()
        .find(|e| e["name"] == "Effetto riservato")
        .unwrap();
    assert_eq!(hidden["reference"], Value::Null);
    assert_eq!(hidden["description"], "");
    let stats = t.get(&t.player, &sheet).await;
    assert_eq!(
        stats["evaluation"]["armorClassPolicy"]["appliedValue"].as_f64(),
        Some(23.0)
    );
    assert_eq!(
        stats["runtimeStatistics"]["values"]["movement.walk"]["value"].as_f64(),
        Some(0.0)
    );
    assert_eq!(
        stats["runtimeStatistics"]["values"]["movement.swim"]["value"].as_f64(),
        Some(0.0)
    );

    let effect = |name| views.iter().find(|e| e["name"] == name).unwrap()["id"].clone();
    let dm = t.get(&t.dm, &endpoint).await;
    t.post(
        &t.dm,
        &endpoint,
        command(
            &dm,
            json!({"kind":"end","effectId":effect("Presa sintetica")}),
        ),
    )
    .await;
    assert_eq!(
        t.get(&t.player, &sheet).await["runtimeStatistics"]["values"]["movement.walk"]["value"]
            .as_f64(),
        Some(40.0)
    );
    let dm = t.get(&t.dm, &endpoint).await;
    t.post(&t.dm,&endpoint,command(&dm,json!({"kind":"correct","effectId":effect("Protezione del tavolo"),
        "effect":{"name":"Protezione corretta","description":"","concentration":false,"modifiers":[]}}))).await;
    assert_eq!(
        preview_damage().await["resolution"]["parts"][0]["finalAmount"],
        7
    );
    assert_eq!(
        t.get(&t.player, &sheet).await["evaluation"]["armorClassPolicy"]["appliedValue"].as_f64(),
        Some(21.0)
    );

    let dm_history = t.get(&t.dm, &history).await;
    let events = dm_history["events"].as_array().unwrap();
    assert_eq!(
        events
            .iter()
            .filter(|event| event["kind"] == "character.effect_applied")
            .count(),
        5
    );
    assert!(
        events
            .iter()
            .any(|event| event["kind"] == "character.effect_ended")
    );
    assert!(
        events
            .iter()
            .any(|event| event["kind"] == "character.effect_corrected")
    );
    assert!(
        !t.get(&t.player, &history)
            .await
            .to_string()
            .contains(EMERGING_SHIELD)
    );
    assert!(
        t.get(&t.other, &history).await["events"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    let recipients: Vec<Uuid> = sqlx::query_scalar(
        "SELECT DISTINCT recipient_id FROM grimoria.outbox_events
         WHERE campaign_id=$1 AND kind='character.sheet_changed'",
    )
    .bind(t.campaign)
    .fetch_all(&db)
    .await
    .unwrap();
    assert!(recipients.contains(&t.player.id));
    assert!(recipients.contains(&t.second_dm.id));
    assert!(!recipients.contains(&t.other.id));
}
