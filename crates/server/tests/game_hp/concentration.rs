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
