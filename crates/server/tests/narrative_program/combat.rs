use super::*;

pub(super) async fn snapshot(f: &Fixture, actor: &Member) -> Value {
    let r = call(
        &f.app,
        actor,
        Method::GET,
        &format!("{}/combat", f.base),
        None,
    )
    .await;
    assert_eq!(r.status(), StatusCode::OK);
    body(r).await
}

pub(super) async fn send(f: &Fixture, actor: &Member, cmd: &Value) -> Response {
    call(
        &f.app,
        actor,
        Method::POST,
        &format!("{}/combat/commands", f.base),
        Some(cmd.clone()),
    )
    .await
}
pub(super) fn command(view: &Value, kind: &str, payload: Value) -> Value {
    json!({"commandId":Uuid::new_v4(),"protocolVersion":1,"kind":kind,"payload":payload,
        "expectedRevision":view["active"]["revision"].as_i64().unwrap_or(0),
        "encounterId":view["active"]["id"],"expectedSessionId":view["sessionId"],
        "expectedMembershipEpoch":view["membershipEpoch"]})
}
pub(super) async fn apply(f: &Fixture, actor: &Member, kind: &str, payload: Value) -> Value {
    let view = snapshot(f, actor).await;
    let cmd = command(&view, kind, payload);
    let response = send(f, actor, &cmd).await;
    let status = response.status();
    let result = body(response).await;
    assert_eq!(status, StatusCode::OK, "{kind}: {result}");
    result
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn private_encounter_and_competing_turns(db: PgPool) {
    let f = Fixture::new(&db).await;
    let resp = call(
        &f.app,
        &f.dm,
        Method::POST,
        &format!("{}/sessions", f.base),
        Some(json!({})),
    )
    .await;
    assert_eq!(resp.status(), StatusCode::OK);
    let seed = json!({"name":"Sentinella segreta","kind":"enemy","maxHp":36,"quantity":3,"group":"Guardie","visibility":{"identity":true,"initiative":true,"health":true}});
    let def = apply(
        &f,
        &f.dm,
        "saveDefinition",
        json!({"title":"Cripta","mode":"hidden","creatures":[seed]}),
    )
    .await;
    apply(&f,&f.dm,"startEncounter",json!({"definitionId":def["id"],"definitionRevision":def["revision"],"characters":[f.players[0].character]})).await;
    let view = snapshot(&f, &f.dm).await;
    let rows = view["active"]["rows"].as_array().unwrap().clone();
    assert_eq!(rows.len(), 2);
    for row in &rows {
        let total = if row["members"].as_array().unwrap().len() == 3 {
            18
        } else {
            16
        };
        apply(
            &f,
            &f.dm,
            "initiative",
            json!({"rowId":row["id"],"total":total}),
        )
        .await;
    }
    apply(&f, &f.dm, "startTurns", json!({})).await;
    let player = snapshot(&f, &f.players[0]).await;
    assert_eq!(player["active"]["rows"].as_array().unwrap().len(), 1);
    assert!(!player.to_string().contains("Sentinella"));
    assert!(player["active"]["currentRow"].is_null());
    assert!(snapshot(&f, &f.players[2]).await["active"].is_null());
    let unauthorized = command(&player, "nextTurn", json!({}));
    assert_eq!(
        send(&f, &f.players[0], &unauthorized).await.status(),
        StatusCode::FORBIDDEN
    );
    let first = command(&snapshot(&f, &f.dm).await, "nextTurn", json!({}));
    let second = command(&snapshot(&f, &f.codm).await, "nextTurn", json!({}));
    let (a, b) = tokio::join!(send(&f, &f.dm, &first), send(&f, &f.codm, &second));
    assert!(matches!(
        (a.status(), b.status()),
        (StatusCode::OK, StatusCode::CONFLICT) | (StatusCode::CONFLICT, StatusCode::OK)
    ));
    let (winner, cmd) = if a.status() == StatusCode::OK {
        (&f.dm, &first)
    } else {
        (&f.codm, &second)
    };
    assert_eq!(send(&f, winner, cmd).await.status(), StatusCode::OK);
    let before = snapshot(&f, &f.dm).await;
    apply(&f, &f.dm, "previousTurn", json!({})).await;
    apply(&f, &f.dm, "nextTurn", json!({})).await;
    let after = snapshot(&f, &f.dm).await;
    assert_eq!(before["active"]["round"], after["active"]["round"]);
    assert_eq!(
        before["active"]["currentRow"],
        after["active"]["currentRow"]
    );
    apply(&f, &f.dm, "nextTurn", json!({})).await;
    let after = snapshot(&f, &f.dm).await;
    assert_eq!(after["active"]["round"], 2);
    let logged: Vec<_> = after["active"]["log"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|event| event["kind"] == "combat.round.started")
        .map(|event| event["detail"]["round"].as_i64().unwrap())
        .collect();
    assert_eq!(logged, vec![2, 1]);
}
