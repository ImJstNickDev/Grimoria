use super::*;

const FEATURE: &str = "feature.synthetic.deflection";

async fn seed_reaction(db: &PgPool, t: &Fixture) -> Value {
    let release = effects::seed_effect_sources(db, t).await;
    sqlx::query(
        "INSERT INTO grimoria.catalog_revisions(pack_key,entry_id,revision,fingerprint)
        SELECT pack_key,$2,1,'synthetic' FROM grimoria.catalog_releases WHERE id=$1",
    )
    .bind(release)
    .bind(FEATURE)
    .execute(db)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO grimoria.catalog_entries
        (release_id,pack_key,entry_id,revision,fingerprint,visibility,source_id,kind,entry)
        SELECT id,pack_key,$2,1,'synthetic','public','synthetic','feature',$3
        FROM grimoria.catalog_releases WHERE id=$1",
    )
    .bind(release)
    .bind(FEATURE)
    .bind(
        json!({"data":{"damageReaction":{"version":1,"trigger":"hit",
            "damageTypes":["bludgeoning"],
            "reduction":{"kind":"physicalDiePlusAbilityAndClassLevel","sides":10,
                "ability":"dex","classId":"monk"},"onNegated":"redirect"}}}),
    )
    .execute(db)
    .await
    .unwrap();
    sqlx::query("INSERT INTO grimoria.catalog_translations(release_id,entry_id,language,name,description,aliases)
        VALUES($1,$2,'en','Deviazione sintetica','Dado sintetico','{}')")
        .bind(release).bind(FEATURE).execute(db).await.unwrap();
    sqlx::query(
        "INSERT INTO grimoria.catalog_references
        (id,campaign_id,account_id,character_id,consumer,release_id,entry_id,revision)
        VALUES(gen_random_uuid(),$1,$2,$3,'test', $4,$5,1)",
    )
    .bind(t.campaign)
    .bind(t.player.id)
    .bind(t.character)
    .bind(release)
    .bind(FEATURE)
    .execute(db)
    .await
    .unwrap();
    let reference =
        json!({"packId":"official.phb-2024","packVersion":"1.3.0","entryId":FEATURE,"revision":1});
    let class = json!({"packId":"official.phb-2024","packVersion":"1.3.0","entryId":"class.phb-2024.monk","revision":3});
    sqlx::query("UPDATE grimoria.character_sheets SET build=$2, evaluation=$3, state=state||$4 WHERE character_id=$1")
        .bind(t.character).bind(json!({"classes":[class, class, class]}))
        .bind(json!({"grants":[{"benefit":{"kind":"entry","entry":reference}}],
            "stats":{"values":{"ability.dex.modifier":{"base":3,"value":3,"contributions":[]}}}}))
        .bind(json!({"level":3,"abilities":{"dex":16}})).execute(db).await.unwrap();
    reference
}

pub(super) async fn combat(t: &Fixture, kind: &str, payload: Value) -> Value {
    let view = t.get(&t.dm, "/combat").await;
    t.post(
        &t.dm,
        "/combat/commands",
        json!({
            "commandId":Uuid::new_v4(),"protocolVersion":1,"kind":kind,"payload":payload,
            "expectedRevision":view["active"]["revision"].as_i64().unwrap_or(0),
            "encounterId":view["active"]["id"],"expectedSessionId":view["sessionId"],
            "expectedMembershipEpoch":view["membershipEpoch"],
        }),
    )
    .await
}

pub(super) async fn start(t: &Fixture) {
    if t.get(&t.dm, &t.hp()).await["sessionId"].is_null() {
        t.post(&t.dm, "/sessions", json!({})).await;
    }
    let definition = combat(
        t,
        "saveDefinition",
        json!({"title":"Difesa","mode":"hidden",
        "creatures":[{"name":"Gufo","kind":"enemy","maxHp":20,"quantity":1,"visibility":{}}]}),
    )
    .await;
    combat(
        t,
        "startEncounter",
        json!({"definitionId":definition["id"],"definitionRevision":definition["revision"],
        "characters":[t.character]}),
    )
    .await;
    let view = t.get(&t.dm, "/combat").await;
    let caster = view["active"]["participants"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["characterId"] == json!(t.character))
        .unwrap();
    for row in view["active"]["rows"].as_array().unwrap() {
        let total = if row["members"].as_array().unwrap().contains(&caster["id"]) {
            18
        } else {
            12
        };
        combat(t, "initiative", json!({"rowId":row["id"],"total":total})).await;
    }
    combat(t, "startTurns", json!({})).await;
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn damage_reaction_waits_for_physical_result_and_spends_once(db: PgPool) {
    let t = Fixture::new(&db, json!({"current":30,"maximum":30,"temporary":2})).await;
    let source = seed_reaction(&db, &t).await;
    start(&t).await;
    let hp = t.hp();
    let path = format!("{hp}/reactions");
    let operation =
        json!({"kind":"damage","basis":"original","parts":[{"type":"bludgeoning","amount":18}]});
    let offer = async || {
        let view = t.get(&t.dm, &hp).await;
        let mut input = command(&view, operation.clone());
        input["source"] = source.clone();
        input["context"] = json!({"attackHit":true,"attackerVisible":false,"rangedWeapon":false});
        input
    };
    assert_eq!(t.get(&t.dm, &path).await["options"][0]["source"], source);
    let issued = offer().await;
    let first = t.post(&t.dm, &path, issued.clone()).await;
    assert_eq!(t.post(&t.dm, &path, issued).await, first);
    assert_eq!(t.get(&t.player, &hp).await["hitPoints"]["current"], 30);
    assert_eq!(t.get(&t.player, &path).await["pending"], first);
    assert_eq!(
        t.request(&t.other, Method::GET, &path, Value::Null).await.0,
        StatusCode::NOT_FOUND
    );
    let epoch = t.get(&t.player, &hp).await["membershipEpoch"].clone();
    let response_path = format!("{path}/{}", first["id"].as_str().unwrap());
    let decline = json!({"protocolVersion":1,"commandId":Uuid::new_v4(),"expectedMembershipEpoch":epoch,
        "expectedRevision":1,"action":"decline"});
    assert_eq!(
        t.request(&t.player, Method::PUT, &response_path, decline)
            .await
            .1["status"],
        "declined"
    );
    assert_eq!(t.get(&t.player, &hp).await["hitPoints"]["current"], 14);
    t.post(
        &t.dm,
        &hp,
        command(&t.get(&t.dm, &hp).await, json!({"kind":"heal","amount":16})),
    )
    .await;
    let expired = t.post(&t.dm, &path, offer().await).await;
    let feed = t.get(&t.player, "/narrative/notices").await;
    assert!(
        feed["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|row| row["targetId"] == expired["id"])
    );
    let old = format!("{path}/{}", expired["id"].as_str().unwrap());
    combat(&t, "nextTurn", json!({})).await;
    assert!(t.get(&t.player, &path).await["pending"].is_null());
    let feed = t.get(&t.player, "/narrative/notices").await;
    assert!(
        !feed["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|row| row["targetId"] == expired["id"])
    );
    let stale = json!({"protocolVersion":1,"commandId":Uuid::new_v4(),"expectedMembershipEpoch":epoch,
        "expectedRevision":1,"action":"decline"});
    assert_eq!(
        t.request(&t.player, Method::PUT, &old, stale).await.0,
        StatusCode::CONFLICT
    );
    combat(&t, "nextTurn", json!({})).await;
    let second = t.post(&t.dm, &path, offer().await).await;
    let response_path = format!("{path}/{}", second["id"].as_str().unwrap());
    let mut invalid = json!({"protocolVersion":1,"commandId":Uuid::new_v4(),
        "expectedMembershipEpoch":epoch,"expectedRevision":1,"action":"accept","physicalRoll":11});
    assert_eq!(
        t.request(&t.player, Method::PUT, &response_path, invalid.clone())
            .await
            .0,
        StatusCode::BAD_REQUEST
    );
    invalid["physicalRoll"] = json!(8);
    let mut other = invalid.clone();
    other["commandId"] = json!(Uuid::new_v4());
    let (a, b) = tokio::join!(
        t.request(&t.player, Method::PUT, &response_path, invalid.clone()),
        t.request(&t.player, Method::PUT, &response_path, other.clone())
    );
    let (winner, competing) = if a.0 == StatusCode::OK {
        (a, b)
    } else {
        (b, a)
    };
    assert_eq!(winner.0, StatusCode::OK, "{}", winner.1);
    assert_eq!(competing.0, StatusCode::CONFLICT);
    assert_eq!(winner.1["reaction"]["reduced"], 14);
    assert_eq!(winner.1["damage"]["resolution"]["totalDamage"], 4);
    assert_eq!(t.get(&t.player, &hp).await["hitPoints"]["current"], 26);
    assert_eq!(t.get(&t.player, &path).await["options"], json!([]));
    let retries = [
        t.request(&t.player, Method::PUT, &response_path, invalid)
            .await,
        t.request(&t.player, Method::PUT, &response_path, other)
            .await,
    ];
    assert!(retries.contains(&winner));

    combat(&t, "nextTurn", json!({})).await;
    combat(&t, "nextTurn", json!({})).await;
    let previous = t.post(&t.dm, &path, offer().await).await;
    let earlier_session = t.get(&t.dm, &hp).await["sessionId"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(
        t.request(
            &t.dm,
            Method::POST,
            &format!("/sessions/{earlier_session}/end"),
            json!({})
        )
        .await
        .0,
        StatusCode::NO_CONTENT,
    );
    start(&t).await;
    assert_ne!(t.get(&t.dm, &hp).await["sessionId"], earlier_session);
    let response_path = format!("{path}/{}", previous["id"].as_str().unwrap());
    let outdated = json!({"protocolVersion":1,"commandId":Uuid::new_v4(),"expectedMembershipEpoch":epoch,
        "expectedRevision":1,"action":"decline"});
    assert_eq!(
        t.request(&t.player, Method::PUT, &response_path, outdated)
            .await
            .0,
        StatusCode::CONFLICT
    );
    assert_eq!(t.get(&t.player, &hp).await["hitPoints"]["current"], 26);
}

#[sqlx::test(migrations = false)]
#[ignore = "local timing sample, requires PostgreSQL with permission to create test databases"]
async fn measure_damage_concentration_and_turn_journeys(db: PgPool) {
    use std::{collections::BTreeMap, time::Instant};

    let t = Fixture::new(&db, json!({"current":30,"maximum":30})).await;
    let source = seed_reaction(&db, &t).await;
    let release: Uuid = sqlx::query_scalar(
        "SELECT release_id FROM grimoria.campaign_catalog_packs WHERE campaign_id=$1",
    )
    .bind(t.campaign)
    .fetch_one(&db)
    .await
    .unwrap();
    start(&t).await;
    let hp = t.hp();
    let reactions = format!("{hp}/reactions");
    let epoch = t.get(&t.player, &hp).await["membershipEpoch"].clone();
    let mut timings: BTreeMap<&str, Vec<f64>> = BTreeMap::new();

    for sample in 0..32 {
        let mut measured = |name, started: Instant| {
            if sample >= 2 {
                timings
                    .entry(name)
                    .or_default()
                    .push(started.elapsed().as_secs_f64() * 1000.0);
            }
        };
        concentration::start(&db, &t, release, "2024").await;
        let view = t.get(&t.dm, &hp).await;
        let mut offer = command(
            &view,
            json!({"kind":"damage","basis":"original",
            "parts":[{"type":"bludgeoning","amount":18}]}),
        );
        offer["source"] = source.clone();
        offer["context"] = json!({"attackHit":true,"attackerVisible":true,"rangedWeapon":false});
        let started = Instant::now();
        let pending = t.post(&t.dm, &reactions, offer).await;
        measured("offerta reazione", started);
        let path = format!("{reactions}/{}", pending["id"].as_str().unwrap());
        let reply = json!({"protocolVersion":1,"commandId":Uuid::new_v4(),"expectedMembershipEpoch":epoch,
            "expectedRevision":1,"action":"accept","physicalRoll":8});
        let started = Instant::now();
        let (status, result) = t.request(&t.player, Method::PUT, &path, reply).await;
        measured("risposta, PF e richiesta concentrazione", started);
        assert_eq!(status, StatusCode::OK, "{result}");
        assert_eq!(result["damage"]["resolution"]["totalDamage"], 4);
        let started = Instant::now();
        let rolls = t.get(&t.player, "/narrative/rolls?pending=true").await;
        measured("lettura richieste RTDungeon", started);
        let roll = &rolls["items"][0];
        let path = format!(
            "/narrative/rolls/{}/{}",
            roll["id"].as_str().unwrap(),
            t.character
        );
        let reply = json!({"protocolVersion":1,"commandId":Uuid::new_v4(),"expectedMembershipEpoch":epoch,
            "expectedRevision":1,"action":"answer","total":1});
        let started = Instant::now();
        let (status, result) = t.request(&t.player, Method::PUT, &path, reply).await;
        measured("risoluzione concentrazione", started);
        assert_eq!(status, StatusCode::OK, "{result}");
        let view = t.get(&t.dm, &hp).await;
        let hit = command(
            &view,
            json!({"kind":"damage","basis":"final","parts":[{"type":"generic","amount":1}]}),
        );
        let started = Instant::now();
        t.post(&t.dm, &hp, hit).await;
        measured("danno semplice", started);
        let view = t.get(&t.dm, &hp).await;
        t.post(
            &t.dm,
            &hp,
            command(&view, json!({"kind":"heal","amount":5})),
        )
        .await;
        for _ in 0..2 {
            let view = t.get(&t.dm, "/combat").await;
            let turn = json!({"commandId":Uuid::new_v4(),"protocolVersion":1,"kind":"nextTurn",
                "payload":{},"expectedRevision":view["active"]["revision"],"encounterId":view["active"]["id"],
                "expectedSessionId":view["sessionId"],"expectedMembershipEpoch":view["membershipEpoch"]});
            let started = Instant::now();
            t.post(&t.dm, "/combat/commands", turn).await;
            measured("avanzamento turno", started);
        }
    }

    for (name, mut samples) in timings {
        samples.sort_by(f64::total_cmp);
        let n = samples.len();
        let median = (samples[(n - 1) / 2] + samples[n / 2]) / 2.0;
        let p95 = samples[(n * 95).div_ceil(100) - 1];
        println!("{name}: n={n}, mediana={median:.2} ms, p95={p95:.2} ms");
    }
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn acquired_reaction_extension_supersedes_base_and_covers_the_new_damage_type(db: PgPool) {
    let t = Fixture::new(&db, json!({"current":30,"maximum":30})).await;
    seed_reaction(&db, &t).await;
    let upgrade = "feature.synthetic.react-extension";
    let release: Uuid = sqlx::query_scalar(
        "SELECT release_id FROM grimoria.campaign_catalog_packs WHERE campaign_id=$1",
    )
    .bind(t.campaign)
    .fetch_one(&db)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO grimoria.catalog_revisions(pack_key,entry_id,revision,fingerprint)
        SELECT pack_key,$2,1,'synthetic' FROM grimoria.catalog_releases WHERE id=$1",
    )
    .bind(release)
    .bind(upgrade)
    .execute(&db)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO grimoria.catalog_entries
        (release_id,pack_key,entry_id,revision,fingerprint,visibility,source_id,kind,entry)
        SELECT id,pack_key,$2,1,'synthetic','public','synthetic','feature',$3
        FROM grimoria.catalog_releases WHERE id=$1",
    )
    .bind(release)
    .bind(upgrade)
    .bind(
        json!({"data":{"damageReaction":{"version":1,"trigger":"hit",
            "supersedes":{"target":FEATURE},"onNegated":"redirect",
            "reduction":{"kind":"physicalDiePlusAbilityAndClassLevel","sides":10,
                "ability":"dex","classId":"monk"}}}}),
    )
    .execute(&db)
    .await
    .unwrap();
    sqlx::query("INSERT INTO grimoria.catalog_relations(release_id,entry_id,kind,target_release_id,target_entry_id)
        VALUES($1,$2,'/damageReaction/supersedes/target',$1,$3)")
        .bind(release).bind(upgrade).bind(FEATURE).execute(&db).await.unwrap();
    sqlx::query("INSERT INTO grimoria.catalog_translations(release_id,entry_id,language,name,description,aliases)
        VALUES($1,$2,'en','Estensione sintetica','Dado sintetico','{}')")
        .bind(release).bind(upgrade).execute(&db).await.unwrap();
    sqlx::query(
        "INSERT INTO grimoria.catalog_references
        (id,campaign_id,account_id,character_id,consumer,release_id,entry_id,revision)
        VALUES(gen_random_uuid(),$1,$2,$3,'test', $4,$5,1)",
    )
    .bind(t.campaign)
    .bind(t.player.id)
    .bind(t.character)
    .bind(release)
    .bind(upgrade)
    .execute(&db)
    .await
    .unwrap();
    let reference =
        json!({"packId":"official.phb-2024","packVersion":"1.3.0","entryId":upgrade,"revision":1});
    sqlx::query(
        "UPDATE grimoria.character_sheets SET evaluation=jsonb_set(evaluation,'{grants}',
        (evaluation->'grants')||$2) WHERE character_id=$1",
    )
    .bind(t.character)
    .bind(json!([{"benefit":{"kind":"entry","entry":reference}}]))
    .execute(&db)
    .await
    .unwrap();
    start(&t).await;
    let path = format!("{}/reactions", t.hp());
    let available = t.get(&t.dm, &path).await;
    assert_eq!(available["options"].as_array().unwrap().len(), 1);
    assert_eq!(available["options"][0]["source"], reference);
    let hp = t.get(&t.dm, &t.hp()).await;
    let mut offer = command(
        &hp,
        json!({"kind":"damage","basis":"original",
        "parts":[{"type":"fire","amount":7}]}),
    );
    offer["source"] = reference;
    offer["context"] = json!({"attackHit":true,"attackerVisible":true,"rangedWeapon":false});
    let pending = t.post(&t.dm, &path, offer).await;
    let owner = t.get(&t.player, &t.hp()).await;
    let answer = json!({"protocolVersion":1,"commandId":Uuid::new_v4(),
        "expectedMembershipEpoch":owner["membershipEpoch"],"expectedRevision":1,
        "action":"accept","physicalRoll":1});
    let path = format!("{path}/{}", pending["id"].as_str().unwrap());
    let (status, result) = t.request(&t.player, Method::PUT, &path, answer).await;
    assert_eq!(status, StatusCode::OK, "{result}");
    assert_eq!(result["reaction"]["followUp"], "redirect");
    assert_eq!(result["damage"]["resolution"]["totalDamage"], 0);
    assert_eq!(t.get(&t.player, &t.hp()).await["hitPoints"]["current"], 30);
}
