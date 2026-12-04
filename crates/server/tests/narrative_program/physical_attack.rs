use super::*;

async fn request(f: &Fixture, actor: &Member, mut fields: Value) -> Value {
    fields["protocolVersion"] = json!(1);
    fields["commandId"] = json!(Uuid::new_v4());
    fields["expectedMembershipEpoch"] = f.program(actor).await["membershipEpoch"].clone();
    fields
}

async fn success(response: Response) -> Value {
    let status = response.status();
    let result = body(response).await;
    assert_eq!(status, StatusCode::OK, "{result}");
    result
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn a_close_hit_against_a_hidden_paralyzed_creature_is_critical_after_attestation(db: PgPool) {
    let f = Fixture::new(&db).await;
    let [a, b, _] = &f.players;
    let open = call(
        &f.app,
        &f.dm,
        Method::POST,
        &format!("{}/sessions", f.base),
        Some(json!({})),
    )
    .await;
    assert_eq!(open.status(), StatusCode::OK);
    combat::apply(&f, &f.dm, "startEncounter", json!({
        "title":"La cripta", "mode":"hidden", "characters":[a.character,b.character],
        "creatures":[{"name":"Custode velato","kind":"enemy","maxHp":30,"armorClass":18,"quantity":1}]
    })).await;
    let view = combat::snapshot(&f, &f.dm).await;
    let target = view["active"]["participants"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["name"] == "Custode velato")
        .unwrap();
    combat::apply(&f, &f.dm, "condition", json!({"participantId":target["id"],"operation":"apply",
        "effect":{"name":"Vincolo segreto","description":"","concentration":false,"modifiers":[],"condition":"paralyzed"}})).await;
    let create = request(&f, &f.dm, json!({
        "kind":"attack","label":"Tiro fisico","mode":"normal","recipients":[a.character],"adjustment":5,
        "attackContext":{"target":{"kind":"creature","encounterId":view["active"]["id"],"participantId":target["id"]},"withinFiveFeet":true}
    })).await;
    let saved = success(
        f.api(&f.dm, Method::POST, "/rolls", Some(create.clone()))
            .await,
    )
    .await;
    assert_eq!(
        saved,
        success(f.api(&f.dm, Method::POST, "/rolls", Some(create)).await).await
    );
    let detail = format!("/rolls/{}", saved["id"].as_str().unwrap());
    let modify = format!("{detail}/{}", a.character.unwrap());
    let own = success(f.api(a, Method::GET, &detail, None).await).await;
    assert_eq!(own["mode"], "advantage");
    assert_eq!(own["recipients"][0]["modifier"], 5.0);
    assert!(own.get("attackContext").is_none());
    assert!(own.get("attackTargetName").is_none());
    assert!(!own.to_string().contains(target["id"].as_str().unwrap()));
    assert!(!own.to_string().contains("Vincolo segreto"));
    assert_eq!(
        f.api(b, Method::GET, &detail, None).await.status(),
        StatusCode::NOT_FOUND
    );

    let hit = request(
        &f,
        &f.dm,
        json!({"action":"resolveAttack","expectedRevision":1,"attackHit":true}),
    )
    .await;
    assert_eq!(
        f.api(&f.dm, Method::PUT, &modify, Some(hit)).await.status(),
        StatusCode::CONFLICT
    );
    let answer = request(
        &f,
        a,
        json!({"action":"answer","expectedRevision":1,"total":11}),
    )
    .await;
    success(f.api(a, Method::PUT, &modify, Some(answer)).await).await;
    let unauthorized = request(
        &f,
        a,
        json!({"action":"resolveAttack","expectedRevision":2,"attackHit":true}),
    )
    .await;
    assert_eq!(
        f.api(a, Method::PUT, &modify, Some(unauthorized))
            .await
            .status(),
        StatusCode::FORBIDDEN
    );
    let before = success(f.api(&f.codm, Method::GET, &detail, None).await).await;
    assert_eq!(before["attackTargetName"], "Custode velato");
    assert_eq!(before["recipients"][0]["canResolveAttack"], true);
    assert!(before["recipients"][0].get("attackOutcome").is_none());

    let miss = request(
        &f,
        &f.codm,
        json!({"action":"resolveAttack","expectedRevision":2,"attackHit":false}),
    )
    .await;
    let first = success(
        f.api(&f.codm, Method::PUT, &modify, Some(miss.clone()))
            .await,
    )
    .await;
    assert_eq!(first["attackOutcome"], "miss");
    assert_eq!(
        first,
        success(f.api(&f.codm, Method::PUT, &modify, Some(miss)).await).await
    );

    let correction = request(
        &f,
        &f.dm,
        json!({"action":"resolveAttack","expectedRevision":3,"attackHit":true}),
    )
    .await;
    let amended = success(f.api(&f.dm, Method::PUT, &modify, Some(correction)).await).await;
    assert_eq!(amended["attackOutcome"], "critical");
    assert_eq!(amended["attackCriticalCause"], "condition");
    let own = success(f.api(a, Method::GET, &detail, None).await).await;
    assert_eq!(own["recipients"][0]["total"], 11);
    assert!(own["recipients"][0].get("attackOutcome").is_none());
    assert!(own["recipients"][0].get("canResolveAttack").is_none());
    let creature = combat::snapshot(&f, &f.dm).await["active"]["participants"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == target["id"])
        .unwrap()
        .clone();
    assert_eq!(creature["hp"], 30);
}

fn condition(kind: &str, edition: &str) -> Value {
    json!({"id":Uuid::new_v4(),"operational":true,"lifecycle":{"version":1,"condition":{"kind":kind,"edition":edition}}})
}

async fn effects(db: &PgPool, f: &Fixture, member: &Member, effects: Vec<Value>) {
    sqlx::query("INSERT INTO grimoria.character_sheets(character_id,campaign_id,account_id,mode,build,state)
        VALUES($1,$2,$3,'transcription','{}',jsonb_build_object('effects',$4::jsonb))
        ON CONFLICT (character_id) DO UPDATE SET state=excluded.state")
        .bind(member.character).bind(f.campaign).bind(member.id).bind(json!(effects))
        .execute(db).await.unwrap();
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn qualified_editions_use_relative_sight_distance_and_grapple_source(db: PgPool) {
    let f = Fixture::new(&db).await;
    let [a, b, outsider] = &f.players;
    let session = success(
        call(
            &f.app,
            &f.dm,
            Method::POST,
            &format!("{}/sessions", f.base),
            Some(json!({})),
        )
        .await,
    )
    .await;
    let session_id = session["id"].as_str().unwrap();
    let target = json!({"kind":"character","characterId":b.character});
    let base = json!({"kind":"attack","label":"Tiro fisico", "mode":"normal", "recipients":[a.character], "adjustment":7, "attackContext":{"target":target}});
    let bonus = json!({"id":Uuid::new_v4(),"operational":true,
        "reference":{"packId":"test.physical-attack","packVersion":"1.0.0","entryId":"spell.test.bonus","revision":1},
        "lifecycle":{"version":1,"physicalRollBonus":{"scopes":["attack","save"],"count":1,"sides":4}}});
    let exhaustion =
        json!({"id":Uuid::new_v4(),"operational":true,"exhaustion":{"edition":"2024","level":1}});
    effects(
        &db,
        &f,
        a,
        vec![condition("grappled", "2024"), bonus, exhaustion],
    )
    .await;
    effects(&db, &f, b, vec![condition("prone", "2014")]).await;

    for (distance, grapple, expected) in [
        (Some(true), "another", "normal"),
        (Some(true), "targetOnly", "advantage"),
        (Some(false), "targetOnly", "disadvantage"),
        (None, "targetOnly", "normal"),
        (None, "another", "disadvantage"),
    ] {
        let mut fields = base.clone();
        fields["attackContext"]["withinFiveFeet"] = json!(distance);
        fields["attackContext"]["grappleSource"] = json!(grapple);
        let create = request(&f, &f.dm, fields).await;
        let saved = success(f.api(&f.dm, Method::POST, "/rolls", Some(create)).await).await;
        let detail = format!("/rolls/{}", saved["id"].as_str().unwrap());
        let own = success(f.api(a, Method::GET, &detail, None).await).await;
        assert_eq!(own["mode"], expected, "{distance:?}, {grapple}: {own}");
        assert_eq!(own["recipients"][0]["modifier"], 5.0);
        assert_eq!(
            own["recipients"][0]["bonusDice"],
            json!([{"count":1,"sides":4,"sign":"add"}])
        );
    }

    effects(
        &db,
        &f,
        a,
        vec![
            condition("grappled", "2014"),
            condition("invisible", "2024"),
        ],
    )
    .await;
    let mut last = String::new();
    for (edition, can_see, sees_attacker, expected) in [
        ("2014", Some(true), Some(true), "disadvantage"),
        ("2024", Some(true), Some(true), "normal"),
        ("2024", None, Some(true), "normal"),
        ("2024", Some(false), Some(true), "disadvantage"),
        ("2024", Some(false), Some(false), "normal"),
        ("2024", Some(true), Some(false), "advantage"),
    ] {
        effects(&db, &f, b, vec![condition("invisible", edition)]).await;
        let mut fields = base.clone();
        fields["attackContext"]["grappleSource"] = json!("another");
        fields["attackContext"]["attackerSeesTarget"] = json!(can_see);
        fields["attackContext"]["targetSeesAttacker"] = json!(sees_attacker);
        let create = request(&f, &f.dm, fields).await;
        let saved = success(f.api(&f.dm, Method::POST, "/rolls", Some(create)).await).await;
        last = format!("/rolls/{}", saved["id"].as_str().unwrap());
        let own = success(f.api(a, Method::GET, &last, None).await).await;
        assert_eq!(
            own["mode"], expected,
            "{edition}, {can_see:?}, {sees_attacker:?}: {own}"
        );
    }
    let invalid = request(&f, outsider, base.clone()).await;
    assert_eq!(
        f.api(outsider, Method::POST, "/rolls", Some(invalid))
            .await
            .status(),
        StatusCode::FORBIDDEN
    );
    let mut wrong_target = base.clone();
    wrong_target["attackContext"]["target"]["characterId"] = json!(Uuid::new_v4());
    let invalid = request(&f, &f.dm, wrong_target).await;
    assert_eq!(
        f.api(&f.dm, Method::POST, "/rolls", Some(invalid))
            .await
            .status(),
        StatusCode::NOT_FOUND
    );

    let notice = success(f.api(a, Method::GET, "/notices", None).await).await;
    assert!(!notice["items"].as_array().unwrap().is_empty());
    let closed = call(
        &f.app,
        &f.dm,
        Method::POST,
        &format!("{}/sessions/{session_id}/end", f.base),
        Some(json!({})),
    )
    .await;
    assert_eq!(closed.status(), StatusCode::NO_CONTENT);
    success(
        call(
            &f.app,
            &f.dm,
            Method::POST,
            &format!("{}/sessions", f.base),
            Some(json!({})),
        )
        .await,
    )
    .await;
    let historical = success(f.api(a, Method::GET, &last, None).await).await;
    assert_eq!(historical["recipients"][0]["status"], "expired");
    let notices = success(f.api(a, Method::GET, "/notices", None).await).await;
    assert_eq!(notices["items"], json!([]));
    let answer = request(
        &f,
        a,
        json!({"action":"answer","expectedRevision":1,"total":24}),
    )
    .await;
    assert_eq!(
        f.api(
            a,
            Method::PUT,
            &format!("{last}/{}", a.character.unwrap()),
            Some(answer)
        )
        .await
        .status(),
        StatusCode::CONFLICT
    );
}
