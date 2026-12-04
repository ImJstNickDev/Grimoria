use super::*;

async fn command(f: &Fixture, actor: &Member, mut fields: Value) -> Value {
    fields["protocolVersion"] = json!(1);
    fields["commandId"] = json!(Uuid::new_v4());
    fields["expectedMembershipEpoch"] = f.program(actor).await["membershipEpoch"].clone();
    fields
}
async fn result(response: Response) -> Value {
    let status = response.status();
    let value = body(response).await;
    assert_eq!(status, StatusCode::OK, "{value}");
    value
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn secret_physical_roll_survives_program_changes_and_retains_individual_responses(
    db: PgPool,
) {
    let f = Fixture::new(&db).await;
    let [a, b, c] = &f.players;
    let template = json!({"kind":"skill","stat":"skill.perception","label":"Figure al molo","instructions":"Osserva il pontile.",
        "mode":"advantage","dc":19,"publicDc":false,"recipients":[a.character,b.character],"notice":{"mode":"forced_dialog","priority":40,"dismissible":false}});
    let create = command(&f, &f.dm, template).await;
    let saved = result(
        f.api(&f.dm, Method::POST, "/rolls", Some(create.clone()))
            .await,
    )
    .await;
    assert_eq!(
        saved,
        result(f.api(&f.dm, Method::POST, "/rolls", Some(create)).await).await
    );
    let id = saved["id"].as_str().unwrap();
    let rolls = |key: &str| format!("/rolls/{id}{key}");
    let target = format!("/{0}", a.character.unwrap());
    let ask = result(f.api(a, Method::GET, &rolls(""), None).await).await;
    assert!(ask.get("dc").is_none());
    assert_eq!(ask["recipients"].as_array().unwrap().len(), 1);
    assert_eq!(
        f.api(c, Method::GET, &rolls(""), None).await.status(),
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        result(f.api(c, Method::GET, "/notices", None).await).await["items"],
        json!([])
    );
    let notice = result(f.api(a, Method::GET, "/notices", None).await).await["items"][0].clone();
    assert!(notice.get("dc").is_none());
    let notice_route = format!("/notices/{}", notice["id"].as_str().unwrap());
    assert_eq!(
        f.api(
            a,
            Method::PUT,
            &notice_route,
            Some(json!({"action":"dismiss"}))
        )
        .await
        .status(),
        StatusCode::FORBIDDEN
    );
    let document = f
        .save(&f.dm, None, "Il contratto delle maree", json!([]))
        .await;
    f.publish(
        &f.dm,
        publish(&f.program(&f.dm).await, &document, &[a], "silent"),
    )
    .await;
    assert_eq!(
        result(f.api(a, Method::GET, "/rolls?pending=true", None).await).await["items"][0]["id"],
        saved["id"]
    );
    let answer = command(
        &f,
        a,
        json!({"action":"answer","expectedRevision":1,"total":26}),
    )
    .await;
    let answer_path = rolls(&target);
    let (one, two) = tokio::join!(
        f.api(a, Method::PUT, &answer_path, Some(answer.clone())),
        f.api(a, Method::PUT, &answer_path, Some(answer.clone()))
    );
    assert_eq!(result(one).await, result(two).await);
    let own = result(f.api(a, Method::GET, &rolls(""), None).await).await;
    assert_eq!(own["recipients"][0]["total"], 26);
    assert!(own["recipients"][0].get("suggestedSuccess").is_none());
    let dm = result(f.api(&f.codm, Method::GET, &rolls(""), None).await).await;
    assert_eq!(dm["dc"], 19);
    assert!(
        dm["recipients"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["suggestedSuccess"] == true)
    );
    assert_eq!(
        result(f.api(b, Method::GET, &rolls(""), None).await).await["recipients"][0]["status"],
        "pending"
    );
    let correct = command(
        &f,
        &f.codm,
        json!({"action":"correct","expectedRevision":2,"total":-2}),
    )
    .await;
    result(
        f.api(&f.codm, Method::PUT, &rolls(&target), Some(correct))
            .await,
    )
    .await;
    assert_eq!(
        result(f.api(a, Method::GET, &rolls(""), None).await).await["recipients"][0]["total"],
        -2
    );
    let cancel = command(&f, &f.dm, json!({"action":"cancel","expectedRevision":1})).await;
    result(
        f.api(
            &f.dm,
            Method::PUT,
            &rolls(&format!("/{}", b.character.unwrap())),
            Some(cancel),
        )
        .await,
    )
    .await;
    f.character(&db, a, "Altro viandante").await;
    assert_eq!(
        f.api(a, Method::GET, &rolls(""), None).await.status(),
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        f.api(a, Method::PUT, &rolls(&target), Some(answer))
            .await
            .status(),
        StatusCode::NOT_FOUND
    );
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn chat_rejoins_two_dms_without_leaking_quotes_assets_or_character_knowledge(db: PgPool) {
    let f = Fixture::new(&db).await;
    let a = &f.players[0];
    let excluded = &f.players[1];
    let channel = format!("/chat/{}", a.id);
    let upload=command(&f,a,json!({"name":"diario.txt","mediaType":"text/plain","content":"TGEgbHVuYQ==","characterId":a.character})).await;
    let mut upload = upload;
    upload.as_object_mut().unwrap().remove("protocolVersion");
    let file = result(
        f.api(a, Method::POST, &format!("{channel}/uploads"), Some(upload))
            .await,
    )
    .await;
    let send=command(&f,a,json!({"body":"La parola segreta è corallo.","characterId":a.character,"assetIds":[file["id"]]})).await;
    let sent = result(f.api(a, Method::POST, &channel, Some(send.clone())).await).await;
    assert_eq!(
        sent,
        result(f.api(a, Method::POST, &channel, Some(send)).await).await
    );
    for dm in [&f.dm, &f.codm] {
        let visible = result(f.api(dm, Method::GET, &channel, None).await).await;
        assert!(
            visible["items"]
                .as_array()
                .unwrap()
                .iter()
                .any(|line| line["id"] == sent["id"])
        );
        let reply = command(
            &f,
            dm,
            json!({"body":"Risposta dal tavolo","characterId":a.character,"quoteId":sent["id"]}),
        )
        .await;
        result(f.api(dm, Method::POST, &channel, Some(reply)).await).await;
    }
    let rows = result(f.api(a, Method::GET, &channel, None).await).await["items"]
        .as_array()
        .unwrap()
        .clone();
    assert_eq!(rows.len(), 3);
    assert_ne!(rows[0]["authorName"], rows[1]["authorName"]);
    assert_eq!(rows[0]["quote"]["body"], "La parola segreta è corallo.");
    assert_eq!(rows[2]["assets"][0]["name"], "diario.txt");
    assert_eq!(
        f.api(excluded, Method::GET, &channel, None).await.status(),
        StatusCode::NOT_FOUND
    );
    let bytes = format!("{}/assets/{}/content", f.base, file["id"].as_str().unwrap());
    assert_eq!(
        call(&f.app, excluded, Method::GET, &bytes, None)
            .await
            .status(),
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        call(&f.app, a, Method::GET, &bytes, None).await.status(),
        StatusCode::OK
    );
    let revoke = command(&f, &f.codm, json!({"action":"revoke","expectedRevision":1})).await;
    let path = format!("{channel}/messages/{}", sent["id"].as_str().unwrap());
    result(f.api(&f.codm, Method::PUT, &path, Some(revoke)).await).await;
    assert_eq!(
        f.api(a, Method::GET, &path, None).await.status(),
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        call(&f.app, a, Method::GET, &bytes, None).await.status(),
        StatusCode::NOT_FOUND
    );
    assert!(
        result(f.api(a, Method::GET, &channel, None).await).await["items"][0]["quote"].is_null()
    );
    let historic = body(
        call(
            &f.app,
            &f.dm,
            Method::GET,
            &format!("{}/history", f.base),
            None,
        )
        .await,
    )
    .await;
    assert!(historic.to_string().contains("corallo"));
    let own = body(call(&f.app, a, Method::GET, &format!("{}/history", f.base), None).await).await;
    assert!(!own.to_string().contains("corallo"));
    f.character(&db, a, "Nuova identità").await;
    assert_eq!(
        result(f.api(a, Method::GET, &channel, None).await).await["items"],
        json!([])
    );
    assert_eq!(
        result(f.api(a, Method::GET, "/notices", None).await).await["items"],
        json!([])
    );
    assert_eq!(
        result(f.api(&f.dm, Method::GET, &channel, None).await).await["items"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn between_session_policy_allows_preparation_and_consultation(db: PgPool) {
    let f = Fixture::new(&db).await;
    let a = &f.players[0];
    assert_eq!(
        f.api(
            a,
            Method::PUT,
            "/chat-policy",
            Some(json!({"expected":true,"betweenSessions":false}))
        )
        .await
        .status(),
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        f.api(
            &f.dm,
            Method::PUT,
            "/chat-policy",
            Some(json!({"expected":true,"betweenSessions":false}))
        )
        .await
        .status(),
        StatusCode::NO_CONTENT
    );
    let draft = f
        .save(&f.dm, None, "Bozza prima del gioco", json!([]))
        .await;
    let send = publish(&f.program(&f.dm).await, &draft, &[a], "silent");
    assert_eq!(
        f.api(&f.dm, Method::POST, "/program", Some(send.clone()))
            .await
            .status(),
        StatusCode::FORBIDDEN
    );
    let chat = command(
        &f,
        a,
        json!({"body":"Fuori sessione","characterId":a.character}),
    )
    .await;
    assert_eq!(
        f.api(a, Method::POST, &format!("/chat/{}", a.id), Some(chat))
            .await
            .status(),
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        f.api(a, Method::GET, &format!("/chat/{}", a.id), None)
            .await
            .status(),
        StatusCode::OK
    );
    assert_eq!(
        call(
            &f.app,
            &f.dm,
            Method::POST,
            &format!("{}/sessions", f.base),
            Some(json!({}))
        )
        .await
        .status(),
        StatusCode::OK
    );
    f.publish(&f.dm, send).await;
}
