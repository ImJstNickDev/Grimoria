use super::{
    combat::{apply, command, send, snapshot},
    *,
};

async fn success(response: Response) -> Value {
    let status = response.status();
    let result = body(response).await;
    assert_eq!(status, StatusCode::OK, "{result}");
    result
}

async fn roll_command(f: &Fixture, actor: &Member, mut payload: Value) -> Value {
    payload["protocolVersion"] = json!(1);
    payload["commandId"] = json!(Uuid::new_v4());
    payload["expectedMembershipEpoch"] = snapshot(f, actor).await["membershipEpoch"].clone();
    payload
}

async fn hit(f: &Fixture, creature: &Value, encounter: &Value) -> (String, i64) {
    let roller = &f.players[0];
    let request = roll_command(f, &f.dm, json!({
        "kind":"attack","label":"Prova fisica","mode":"normal","recipients":[roller.character],
        "attackContext":{"target":{"kind":"creature","encounterId":encounter,"participantId":creature},
            "attackMode":"ranged","attackSource":"rangedWeapon","withinFiveFeet":true}
    })).await;
    let saved = success(f.api(&f.dm, Method::POST, "/rolls", Some(request)).await).await;
    let path = format!(
        "/rolls/{}/{}",
        saved["id"].as_str().unwrap(),
        roller.character.unwrap()
    );
    let answer = roll_command(
        f,
        roller,
        json!({"action":"answer","expectedRevision":1,"total":16}),
    )
    .await;
    let answered = success(f.api(roller, Method::PUT, &path, Some(answer)).await).await;
    let outcome = confirm_hit(f, &path, answered["revision"].as_i64().unwrap()).await;
    (path, outcome["revision"].as_i64().unwrap())
}

async fn confirm_hit(f: &Fixture, path: &str, revision: i64) -> Value {
    let resolve = roll_command(
        f,
        &f.dm,
        json!({"action":"resolveAttack","expectedRevision":revision,"attackHit":true}),
    )
    .await;
    let outcome = success(f.api(&f.dm, Method::PUT, path, Some(resolve)).await).await;
    assert_eq!(outcome["attackOutcome"], "hit");
    outcome
}

fn member<'a>(view: &'a Value, name: &str) -> &'a Value {
    view["active"]["participants"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["name"] == name)
        .expect("fixture participant")
}

fn reaction_budget(view: &Value, name: &str) -> i64 {
    member(view, name)["economy"]["pools"]
        .as_array()
        .unwrap()
        .iter()
        .find(|pool| pool["id"] == "reaction")
        .unwrap()["remaining"]
        .as_i64()
        .unwrap()
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn attested_hit_reaction_expires_and_a_concurrent_retry_consumes_one_reaction(db: PgPool) {
    let f = Fixture::new(&db).await;
    sqlx::query("UPDATE grimoria.accounts SET role='owner' WHERE id=$1")
        .bind(f.dm.id)
        .execute(&db)
        .await
        .unwrap();
    let pack = serde_json::from_str(include_str!(
        "../../../../contracts/rules/fixtures/creature-hit-reaction.json"
    ))
    .unwrap();
    let installed = success(
        call(
            &f.app,
            &f.dm,
            Method::POST,
            "/api/v1/admin/catalog/install",
            Some(pack),
        )
        .await,
    )
    .await;
    let release = &installed["releaseId"];
    success(
        call(
            &f.app,
            &f.dm,
            Method::PUT,
            &format!("{}/catalog/lock", f.base),
            Some(json!({
                "ruleset":"2024","releaseIds":[release],"expectedReleaseIds":[]
            })),
        )
        .await,
    )
    .await;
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

    let seed = |name| {
        json!({"name":name,"kind":"enemy","group":"Sentinelle","quantity":1,
        "reference":{"releaseId":release,"entryId":"creature.workshop.sentry","revision":1}})
    };
    let [roller, witness, excluded] = &f.players;
    apply(
        &f,
        &f.dm,
        "startEncounter",
        json!({
            "title":"Officina","mode":"hidden","characters":[roller.character,witness.character],
            "creatures":[seed("Sentinella A"),seed("Sentinella B")]
        }),
    )
    .await;
    let view = snapshot(&f, &f.dm).await;
    let encounter = &view["active"]["id"];
    let a = &member(&view, "Sentinella A")["id"];
    let b = &member(&view, "Sentinella B")["id"];
    let attacker = &member(&view, "Viandante 0")["id"];
    for (name, total) in [
        ("Viandante 0", 20),
        ("Sentinella A", 15),
        ("Viandante 1", 10),
    ] {
        apply(
            &f,
            &f.dm,
            "initiative",
            json!({"rowId":member(&view, name)["rowId"],"total":total}),
        )
        .await;
    }
    apply(&f, &f.dm, "startTurns", json!({})).await;
    assert_eq!(
        snapshot(&f, &f.dm).await["active"]["hitReactions"],
        json!([])
    );

    hit(&f, a, encounter).await;
    let ready = snapshot(&f, &f.dm).await;
    let [offer] = ready["active"]["hitReactions"]
        .as_array()
        .unwrap()
        .as_slice()
    else {
        panic!("one qualifying hit: {ready}");
    };
    assert_eq!(offer["name"], "Workshop Counter");
    assert_eq!(offer["sourceId"], a.clone());
    assert_eq!(offer["targetId"], attacker.clone());
    assert_eq!(offer["canUse"], true);
    assert_eq!(offer["attacks"][0]["name"], "Copper Mallet");

    let hidden = snapshot(&f, witness).await;
    assert!(hidden["active"].is_object());
    assert!(hidden["active"].get("hitReactions").is_none());
    assert_eq!(snapshot(&f, excluded).await["active"], Value::Null);
    for marker in [a, attacker, &offer["id"]] {
        assert!(!hidden.to_string().contains(marker.as_str().unwrap()));
    }

    let payload = json!({"participantId":a,"reactionId":offer["id"],"choice":0,
        "dice":[17],"hit":true,"damage":[6]});
    let same = command(&ready, "resolveHitReaction", payload);
    let (first, retry) = tokio::join!(send(&f, &f.dm, &same), send(&f, &f.dm, &same));
    assert_eq!(success(first).await, success(retry).await);
    let spent = snapshot(&f, &f.dm).await;
    assert_eq!(reaction_budget(&spent, "Sentinella A"), 0);
    assert_eq!(reaction_budget(&spent, "Sentinella B"), 1);
    assert_eq!(spent["active"]["hitReactions"], json!([]));
    let [damage] = spent["active"]["creatureActionDamage"]
        .as_array()
        .unwrap()
        .as_slice()
    else {
        panic!("one recorded attack result: {spent}");
    };
    assert_eq!(damage["targetId"], attacker.clone());
    assert_eq!(damage["damage"], json!([{"type":"bludgeoning","amount":6}]));
    assert!(
        snapshot(&f, witness).await["active"]
            .get("creatureActionDamage")
            .is_none()
    );
    assert_eq!(snapshot(&f, excluded).await["active"], Value::Null);

    let (path, revision) = hit(&f, b, encounter).await;
    let later = snapshot(&f, &f.dm).await;
    let [offer] = later["active"]["hitReactions"]
        .as_array()
        .unwrap()
        .as_slice()
    else {
        panic!("the independent creature still has a reaction: {later}");
    };
    apply(&f, &f.dm, "nextTurn", json!({})).await;
    confirm_hit(&f, &path, revision).await;
    let expired = snapshot(&f, &f.dm).await;
    assert_eq!(expired["active"]["hitReactions"], json!([]));
    let stale = command(
        &expired,
        "resolveHitReaction",
        json!({"participantId":b,
        "reactionId":offer["id"],"choice":0,"dice":[1],"hit":false}),
    );
    assert_eq!(send(&f, &f.dm, &stale).await.status(), StatusCode::CONFLICT);
    assert_eq!(
        reaction_budget(&snapshot(&f, &f.dm).await, "Sentinella B"),
        1
    );
}
