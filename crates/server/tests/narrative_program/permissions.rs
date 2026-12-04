use super::*;

async fn envelope(fixture: &Fixture, actor: &Member, mut fields: Value) -> Value {
    fields["protocolVersion"] = json!(1);
    fields["commandId"] = json!(Uuid::new_v4());
    fields["expectedMembershipEpoch"] = fixture.program(actor).await["membershipEpoch"].clone();
    fields
}

async fn accepted(response: Response) -> Value {
    let status = response.status();
    let data = body(response).await;
    assert_eq!(status, StatusCode::OK, "{data}");
    data
}

async fn upload(fixture: &Fixture, actor: &Member, character: Option<Uuid>) -> Value {
    let mut payload = envelope(
        fixture,
        actor,
        json!({
            "name": "bozza.txt", "mediaType": "text/plain", "content": "QXBwdW50byBpbiBib3p6YQ==",
            "characterId": character
        }),
    )
    .await;
    payload.as_object_mut().unwrap().remove("protocolVersion");
    accepted(
        fixture
            .api(
                actor,
                Method::POST,
                &format!("/chat/{}/uploads", actor.id),
                Some(payload),
            )
            .await,
    )
    .await
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn private_chat_staging_does_not_grant_dms_receipt_of_unshared_uploads(db: PgPool) {
    let f = Fixture::new(&db).await;
    let a = &f.players[0];
    let b = &f.players[1];
    let dm = &f.codm;
    let staged = upload(&f, a, a.character).await;
    let id = staged["id"].as_str().unwrap();
    let file = format!("{}/assets/{id}/content", f.base);
    let list_before =
        accepted(call(&f.app, dm, Method::GET, &format!("{}/assets", f.base), None).await).await;
    assert!(
        list_before["assets"]
            .as_array()
            .unwrap()
            .iter()
            .all(|asset| asset["id"] != id)
    );
    assert_eq!(
        call(&f.app, dm, Method::GET, &file, None).await.status(),
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        call(
            &f.app,
            dm,
            Method::PUT,
            &format!("{}/assets/{id}/audience", f.base),
            Some(json!({"audience":"campaign"})),
        )
        .await
        .status(),
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        call(
            &f.app,
            dm,
            Method::DELETE,
            &format!("{}/assets/{id}", f.base),
            None
        )
        .await
        .status(),
        StatusCode::NOT_FOUND
    );

    let other = envelope(
        &f,
        dm,
        json!({"characterId":b.character,"assetIds":[id],"body":"Allegato scambiato."}),
    )
    .await;
    let rejected = f
        .api(dm, Method::POST, &format!("/chat/{}", b.id), Some(other))
        .await;
    assert!(matches!(
        rejected.status(),
        StatusCode::NOT_FOUND | StatusCode::BAD_REQUEST | StatusCode::FORBIDDEN
    ));
    let body_data = envelope(
        &f,
        a,
        json!({"characterId":a.character,"assetIds":[id],"body":"Appunto inviato."}),
    )
    .await;
    let message = accepted(
        f.api(a, Method::POST, &format!("/chat/{}", a.id), Some(body_data))
            .await,
    )
    .await;
    let sent = accepted(
        f.api(
            dm,
            Method::GET,
            &format!(
                "/chat/{}/messages/{}",
                a.id,
                message["id"].as_str().unwrap()
            ),
            None,
        )
        .await,
    )
    .await;
    assert_eq!(sent["assets"][0]["id"], id);
    assert_eq!(
        call(&f.app, dm, Method::GET, &file, None).await.status(),
        StatusCode::OK
    );
    assert_eq!(
        call(&f.app, b, Method::GET, &file, None).await.status(),
        StatusCode::NOT_FOUND
    );
    let refiling = envelope(
        &f,
        dm,
        json!({"characterId":b.character,"assetIds":[id],"body":"Altro destinatario."}),
    )
    .await;
    assert_eq!(
        f.api(dm, Method::POST, &format!("/chat/{}", b.id), Some(refiling))
            .await
            .status(),
        StatusCode::BAD_REQUEST
    );
    let revoke = envelope(&f, dm, json!({"action":"revoke","expectedRevision":1})).await;
    accepted(
        f.api(
            dm,
            Method::PUT,
            &format!(
                "/chat/{}/messages/{}",
                a.id,
                message["id"].as_str().unwrap()
            ),
            Some(revoke),
        )
        .await,
    )
    .await;
    for member in [dm, a, b] {
        assert_eq!(
            call(&f.app, member, Method::GET, &file, None)
                .await
                .status(),
            StatusCode::NOT_FOUND
        );
    }
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn account_staging_is_manageable_with_an_active_character(db: PgPool) {
    let f = Fixture::new(&db).await;
    let a = &f.players[0];
    let no_character_attachment = upload(&f, a, None).await;
    let id = no_character_attachment["id"].as_str().unwrap();
    let route = format!("/chat/{}/uploads", a.id);
    let list = accepted(f.api(a, Method::GET, &route, None).await).await;
    assert!(
        list["assets"]
            .as_array()
            .unwrap()
            .iter()
            .any(|asset| asset["id"] == id),
        "Account-scoped staging should remain visible while a character is active."
    );
    assert_eq!(
        f.api(a, Method::DELETE, &format!("{route}/{id}"), None)
            .await
            .status(),
        StatusCode::NO_CONTENT
    );
    let remaining: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT FROM grimoria.assets WHERE id=$1)")
            .bind(Uuid::parse_str(id).unwrap())
            .fetch_one(&db)
            .await
            .unwrap();
    assert!(!remaining);
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn staging_quota_and_discard_have_consistent_retry_behavior(db: PgPool) {
    let f = Fixture::new(&db).await;
    let a = &f.players[0];
    let route = format!("/chat/{}/uploads", a.id);
    let mut files = Vec::new();
    for _ in 0..16 {
        files.push(upload(&f, a, a.character).await);
    }
    let mut extra = envelope(&f, a, json!({
        "name":"suono.txt","mediaType":"text/plain","content":"VWx0aW1hIG5vdGE=","characterId":a.character
    })).await;
    extra.as_object_mut().unwrap().remove("protocolVersion");
    let full = f.api(a, Method::POST, &route, Some(extra.clone())).await;
    assert_eq!(full.status(), StatusCode::BAD_REQUEST);
    let one = files[0]["id"].as_str().unwrap();
    assert_eq!(
        f.api(a, Method::DELETE, &format!("{route}/{one}"), None)
            .await
            .status(),
        StatusCode::NO_CONTENT
    );
    let stored = accepted(f.api(a, Method::POST, &route, Some(extra.clone())).await).await;
    let retried = accepted(f.api(a, Method::POST, &route, Some(extra)).await).await;
    assert_eq!(stored, retried);
    let listing = accepted(f.api(a, Method::GET, &route, None).await).await;
    assert_eq!(listing["assets"].as_array().unwrap().len(), 16);
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn former_enrollment_account_chat_notices_are_removed_from_dms_on_revocation(db: PgPool) {
    let f = Fixture::new(&db).await;
    let [_a, player, _b] = &f.players;
    let dm = &f.dm;
    let chat = format!("/chat/{}", player.id);
    let original = envelope(
        &f,
        player,
        json!({"characterId":null,"body":"Appunto del primo ingresso."}),
    )
    .await;
    let sent = accepted(
        f.api(player, Method::POST, &chat, Some(original.clone()))
            .await,
    )
    .await;
    let message_id = sent["id"].as_str().unwrap();
    let prior = accepted(f.api(dm, Method::GET, "/notices", None).await).await;
    assert_eq!(prior["items"][0]["kind"], "chat");
    assert_eq!(prior["items"][0]["targetId"], player.id.to_string());

    let dissolution = call(
        &f.app,
        dm,
        Method::DELETE,
        &format!("{}/members/{}", f.base, player.id),
        None,
    )
    .await;
    assert_eq!(dissolution.status(), StatusCode::NO_CONTENT);
    assert_eq!(
        f.api(player, Method::GET, &chat, None).await.status(),
        StatusCode::NOT_FOUND
    );
    let detached = accepted(f.api(dm, Method::GET, "/notices", None).await).await;
    assert_eq!(
        detached["items"],
        json!([]),
        "A notice cannot outlive its conversation's enrollment."
    );

    let invite = call(
        &f.app,
        dm,
        Method::POST,
        &format!("{}/invites", f.base),
        Some(json!({"role":"player"})),
    )
    .await;
    assert_eq!(invite.status(), StatusCode::CREATED);
    let token = body(invite).await["token"].clone();
    accepted(
        call(
            &f.app,
            player,
            Method::POST,
            "/api/v1/campaign-invites/accept",
            Some(json!({"token":token})),
        )
        .await,
    )
    .await;
    let thread = accepted(f.api(player, Method::GET, &chat, None).await).await;
    assert_eq!(thread["items"], json!([]));
    let current = accepted(f.api(dm, Method::GET, "/notices", None).await).await;
    assert_eq!(current["items"], json!([]));
    assert_eq!(
        f.api(
            dm,
            Method::GET,
            &format!("{chat}/messages/{message_id}"),
            None
        )
        .await
        .status(),
        StatusCode::NOT_FOUND
    );
    let retry = f.api(player, Method::POST, &chat, Some(original)).await;
    assert_eq!(retry.status(), StatusCode::CONFLICT);
    assert_eq!(body(retry).await["error"]["code"], "membership_changed");
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn receipt_delivery_stays_individual_and_legacy_sync_remains_separate(db: PgPool) {
    let f = Fixture::new(&db).await;
    let [a, b, excluded] = &f.players;
    let dm = &f.dm;
    let started = accepted(
        call(
            &f.app,
            dm,
            Method::POST,
            &format!("{}/sessions", f.base),
            Some(json!({})),
        )
        .await,
    )
    .await;
    let session = format!("{}/sessions/{}", f.base, started["id"].as_str().unwrap());
    let legacy = accepted(call(
        &f.app, dm, Method::POST, &format!("{session}/commands"), Some(json!({
            "protocolVersion":1,"commandId":Uuid::new_v4(),"type":"notification.send","expectedRevision":null,
            "payload":{"recipientId":a.id,"message":"Comunicazione precedente"}
        })),
    ).await).await;
    let payload = envelope(&f, dm, json!({
        "kind":"custom","mode":"normal","label":"Prova del ponte","dc":23,"publicDc":false,
        "recipients":[a.character,b.character],"notice":{"mode":"forced_dialog","dismissible":false}
    })).await;
    let roll = accepted(f.api(dm, Method::POST, "/rolls", Some(payload)).await).await;
    let id = roll["id"].as_str().unwrap();
    let roll_path = format!("/rolls/{id}");
    let receipt_path = format!("{roll_path}/receipt");
    let inbox = accepted(f.api(a, Method::GET, "/notices", None).await).await;
    assert_eq!(inbox["items"].as_array().unwrap().len(), 1);
    assert_eq!(inbox["items"][0]["targetId"], id);
    assert!(inbox["items"][0].get("dc").is_none());
    let notice = inbox["items"][0]["id"].clone();
    for actor in [excluded, a, a] {
        assert_eq!(
            f.api(
                actor,
                Method::PUT,
                "/notices/delivered",
                Some(json!({"ids":[notice]}))
            )
            .await
            .status(),
            StatusCode::NO_CONTENT
        );
    }
    let a_view = accepted(f.api(a, Method::GET, &roll_path, None).await).await;
    let b_view = accepted(f.api(b, Method::GET, &roll_path, None).await).await;
    assert!(a_view["recipients"][0]["deliveredAt"].is_string());
    assert!(a_view["recipients"][0]["readAt"].is_null());
    assert!(b_view["recipients"][0]["deliveredAt"].is_null());
    assert_eq!(
        f.api(excluded, Method::PUT, &receipt_path, Some(json!({})))
            .await
            .status(),
        StatusCode::NOT_FOUND
    );
    let mut first = None;
    for _ in 0..2 {
        assert_eq!(
            f.api(a, Method::PUT, &receipt_path, Some(json!({})))
                .await
                .status(),
            StatusCode::NO_CONTENT
        );
        let own = accepted(f.api(a, Method::GET, &roll_path, None).await).await;
        assert!(own["recipients"][0]["readAt"].is_string());
        assert_eq!(
            own["recipients"][0]["deliveredAt"],
            a_view["recipients"][0]["deliveredAt"]
        );
        if let Some(expected) = &first {
            assert_eq!(expected, &own["recipients"][0]["readAt"]);
        } else {
            first = Some(own["recipients"][0]["readAt"].clone());
        }
    }
    assert_eq!(
        accepted(f.api(a, Method::GET, "/notices", None).await).await["items"][0]["opened"],
        true
    );
    let answer = envelope(
        &f,
        a,
        json!({"action":"answer","expectedRevision":1,"total":26}),
    )
    .await;
    let target_path = format!("{roll_path}/{}", a.character.unwrap());
    let completed = accepted(
        f.api(a, Method::PUT, &target_path, Some(answer.clone()))
            .await,
    )
    .await;
    assert_eq!(
        completed,
        accepted(f.api(a, Method::PUT, &target_path, Some(answer)).await).await
    );
    assert_eq!(
        accepted(f.api(a, Method::GET, "/notices", None).await).await["items"],
        json!([])
    );
    let dm_row = accepted(f.api(&f.codm, Method::GET, &roll_path, None).await).await;
    assert_eq!(dm_row["dc"], 23);
    let dm_a = dm_row["recipients"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["characterId"] == a.character.unwrap().to_string())
        .unwrap();
    assert_eq!(dm_a["total"], 26);
    assert_eq!(dm_a["suggestedSuccess"], true);
    let legacy_only = accepted(
        call(
            &f.app,
            a,
            Method::GET,
            &format!("{session}/notifications"),
            None,
        )
        .await,
    )
    .await;
    assert_eq!(legacy_only["notifications"].as_array().unwrap().len(), 1);
    assert_eq!(
        legacy_only["notifications"][0]["id"],
        legacy["notificationId"]
    );
    assert_eq!(
        legacy_only["notifications"][0]["message"],
        "Comunicazione precedente"
    );
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn a_chat_reference_cannot_transfer_access_or_preserve_it_after_revocation(db: PgPool) {
    let f = Fixture::new(&db).await;
    let [a, b, _] = &f.players;
    let dm = &f.dm;
    let draft = f.save(dm, None, "Quaderno sotto chiave", json!([])).await;
    let id = f
        .publish(dm, publish(&f.program(dm).await, &draft, &[a], "silent"))
        .await;
    let reference = json!({"type":"publication","publicationId":id});
    let mut messages = Vec::new();
    for member in [a, b] {
        let path = format!("/chat/{}", member.id);
        let data = envelope(&f,dm,json!({"characterId":member.character,"body":"Appunto dalla biblioteca.","references":[reference]})).await;
        let sent = accepted(f.api(dm, Method::POST, &path, Some(data)).await).await;
        messages.push(format!("{path}/messages/{}", sent["id"].as_str().unwrap()));
    }
    let reference_a = accepted(f.api(a, Method::GET, &messages[0], None).await).await;
    assert_eq!(
        reference_a["references"][0]["title"],
        "Quaderno sotto chiave"
    );
    let reference_b = accepted(f.api(b, Method::GET, &messages[1], None).await).await;
    assert_eq!(reference_b["references"], json!([]));
    assert!(!reference_b.to_string().contains(&id));
    let revoke = program_action(&f.program(dm).await, "revoke", &[a]);
    accepted(
        f.api(dm, Method::PUT, &format!("/program/{id}"), Some(revoke))
            .await,
    )
    .await;
    let after = accepted(f.api(a, Method::GET, &messages[0], None).await).await;
    assert_eq!(after["references"], json!([]));
    assert!(!after.to_string().contains(&id));
}
