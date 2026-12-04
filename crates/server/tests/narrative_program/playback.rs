use super::*;

async fn sequence(fixture: &Fixture, ending: &str, duration: i64) -> Value {
    let dm = &fixture.dm;
    let overview = fixture.program(dm).await;
    let mut draft = draft_body(&overview, None, "Veduta del santuario", json!([]));
    draft["content"] = json!({
        "kind":"sequence","title":"Veduta del santuario",
        "sequence":{"ending":ending,"segments":[
            {"id":Uuid::new_v4(),"type":"animation","text":"Una luce rivela l'ingresso.",
             "effect":"reveal","durationMs":duration}
        ]}
    });
    let saved = fixture.api(dm, Method::POST, "/library", Some(draft)).await;
    let status = saved.status();
    let data = body(saved).await;
    assert_eq!(status, StatusCode::OK, "{data}");
    data
}

fn control(overview: &Value, playback: &Value, action: &str) -> Value {
    json!({
        "protocolVersion":1,"commandId":Uuid::new_v4(),
        "expectedMembershipEpoch":overview["membershipEpoch"],
        "expectedProgramRevision":overview["programRevision"],
        "expectedPlaybackRevision":playback["revision"],
        "action":action
    })
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn playback_forks_are_private_revisioned_and_idempotent(db: PgPool) {
    let fixture = Fixture::new(&db).await;
    let dm = &fixture.dm;
    let codm = &fixture.codm;
    let [a, b, excluded] = &fixture.players;
    let anonymous = fixture
        .app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("{}/narrative/clock", fixture.base))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(anonymous.status(), StatusCode::UNAUTHORIZED);
    let clock = body(fixture.api(a, Method::GET, "/clock", None).await).await;
    assert!(clock["serverMs"].as_i64().is_some_and(|ms| ms > 0));
    let unrelated = body(
        call(
            &fixture.app,
            dm,
            Method::POST,
            "/api/v1/campaigns",
            Some(json!({"name":"Un'altra campagna"})),
        )
        .await,
    )
    .await;
    assert_eq!(
        call(
            &fixture.app,
            a,
            Method::GET,
            &format!(
                "/api/v1/campaigns/{}/narrative/clock",
                unrelated["id"].as_str().unwrap()
            ),
            None
        )
        .await
        .status(),
        StatusCode::NOT_FOUND
    );
    let draft = sequence(&fixture, "end", 30_000).await;
    assert!(fixture.program(a).await["current"].is_null());
    let publication = fixture
        .publish(
            dm,
            publish(&fixture.program(dm).await, &draft, &[a, b], "normal"),
        )
        .await;
    let overview = fixture.program(dm).await;
    assert_eq!(
        overview["programs"][0]["content"]["sequence"]["segments"][0]["type"],
        "animation"
    );
    let original = &overview["programs"][0]["playbacks"][0];
    assert_eq!(original["status"], "preparing");
    let instance = original["id"].as_str().unwrap();
    let path = format!("/program/{publication}/playback/{instance}");
    let devices = format!("{path}/devices");
    let report = format!("{path}/device");
    let first = fixture.program(a).await;
    assert_eq!(first["current"]["playbacks"][0]["id"], instance);
    assert!(first["current"]["playbacks"][0].get("accountIds").is_none());
    assert!(
        first["current"]["playbacks"][0]
            .get("programRevision")
            .is_none()
    );
    assert!(fixture.program(excluded).await["current"].is_null());
    let telemetry = json!({
        "deviceId":Uuid::new_v4(),"revision":1,"serial":2,"status":"ready","positionMs":0
    });
    for member in [a, b] {
        assert_eq!(
            fixture
                .api(member, Method::PUT, &report, Some(telemetry.clone()))
                .await
                .status(),
            StatusCode::NO_CONTENT
        );
    }
    assert_eq!(
        fixture
            .api(excluded, Method::PUT, &report, Some(telemetry.clone()))
            .await
            .status(),
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        fixture.api(a, Method::GET, &devices, None).await.status(),
        StatusCode::NOT_FOUND
    );
    let status = body(fixture.api(dm, Method::GET, &devices, None).await).await;
    assert_eq!(status.as_array().unwrap().len(), 2);
    assert_eq!(status[0]["status"], "ready");

    let play = control(&overview, original, "play");
    let started = fixture
        .api(dm, Method::PUT, &path, Some(play.clone()))
        .await;
    let status = started.status();
    let result = body(started).await;
    assert_eq!(status, StatusCode::OK, "{result}");
    assert_eq!(
        result,
        body(fixture.api(dm, Method::PUT, &path, Some(play)).await).await
    );
    assert_eq!(
        fixture
            .api(a, Method::PUT, &report, Some(telemetry))
            .await
            .status(),
        StatusCode::CONFLICT
    );
    let dm_view = fixture.program(dm).await;
    let codm_view = fixture.program(codm).await;
    let current = &dm_view["programs"][0]["playbacks"][0];
    assert!(current["anchorServerMs"].is_i64());
    let mut seek = control(&dm_view, current, "seek");
    seek["accountIds"] = json!([a.id]);
    seek["positionMs"] = json!(5000);
    let competing = control(&codm_view, current, "pause");
    let response = fixture.api(dm, Method::PUT, &path, Some(seek)).await;
    let status = response.status();
    let fork = body(response).await;
    assert_eq!(status, StatusCode::OK, "{fork}");
    assert_ne!(fork["id"], instance);
    assert_eq!(
        fixture
            .api(codm, Method::PUT, &path, Some(competing))
            .await
            .status(),
        StatusCode::CONFLICT
    );
    assert_eq!(
        fixture.program(b).await["current"]["playbacks"][0]["id"],
        instance
    );
    assert_eq!(
        fixture.program(a).await["current"]["playbacks"][0]["positionMs"],
        5000
    );
    assert_eq!(
        fixture.api(a, Method::PUT, &report, Some(json!({
            "deviceId":Uuid::new_v4(),"revision":2,"serial":1,"status":"playing","positionMs":400
        }))).await.status(),StatusCode::NOT_FOUND
    );
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn natural_end_retires_cinematic_notice_and_preserves_a_held_frame(db: PgPool) {
    let fixture = Fixture::new(&db).await;
    let dm = &fixture.dm;
    let player = &fixture.players[0];
    let worker = tokio::spawn(grimoria_server::platform::work_playback(db.clone()));

    for ending in ["hold", "end"] {
        let draft = sequence(&fixture, ending, 150).await;
        let mut publish = publish(&fixture.program(dm).await, &draft, &[player], "cinematic");
        publish["notice"]["dismissible"] = json!(false);
        let id = fixture.publish(dm, publish).await;
        let overview = fixture.program(dm).await;
        let playback = &overview["programs"][0]["playbacks"][0];
        let instance = playback["id"].as_str().unwrap();
        let notices = body(fixture.api(player, Method::GET, "/notices", None).await).await;
        assert_eq!(notices["items"][0]["mode"], "cinematic");
        let start = fixture
            .api(
                dm,
                Method::PUT,
                &format!("/program/{id}/playback/{instance}"),
                Some(control(&overview, playback, "play")),
            )
            .await;
        assert_eq!(start.status(), StatusCode::OK);
        tokio::time::timeout(std::time::Duration::from_secs(5), async {
            loop {
                let current = fixture.program(player).await["current"].clone();
                if current.is_null() || current["playbacks"][0]["status"] == "ended" {
                    if ending == "hold" {
                        assert_eq!(current["playbacks"][0]["positionMs"], 150);
                        assert_eq!(current["notice"]["mode"], "normal");
                    } else {
                        assert!(current.is_null());
                    }
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_millis(60)).await;
            }
        })
        .await
        .expect("authoritative completion");
        let notices = body(fixture.api(player, Method::GET, "/notices", None).await).await;
        assert!(
            notices["items"]
                .as_array()
                .unwrap()
                .iter()
                .all(|item| item["targetId"] != id)
        );
    }
    worker.abort();
    let events: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM grimoria.game_events WHERE kind='narrative.playback.finished' AND actor_id IS NULL",
    ).fetch_one(&db).await.unwrap();
    assert_eq!(events, 2);
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn play_overview_receipts_and_reports_share_account_leases(db: PgPool) {
    let fixture = Fixture::new(&db).await;
    let dm = &fixture.dm;
    let [a, b, _] = &fixture.players;
    let draft = sequence(&fixture, "end", 30_000).await;
    let publication = fixture
        .publish(
            dm,
            publish(&fixture.program(dm).await, &draft, &[a, b], "normal"),
        )
        .await;
    let overview = fixture.program(dm).await;
    let playback = &overview["programs"][0]["playbacks"][0];
    let instance = playback["id"].as_str().unwrap();
    let control_path = format!("/program/{publication}/playback/{instance}");
    let report_path = format!("{control_path}/device");
    let receipt_path = format!("/inventory/{publication}/receipt");

    // An overview holds a shared account lease before it reads the Program.
    // Keep both leases alive to reproduce the lock upgrade while requests race.
    let mut account_leases = db.begin().await.unwrap();
    sqlx::query("SELECT id FROM grimoria.accounts WHERE id=ANY($1) ORDER BY id FOR SHARE")
        .bind([a.id, b.id].as_slice())
        .fetch_all(&mut *account_leases)
        .await
        .unwrap();

    let report = |player| {
        fixture.api(
            player,
            Method::PUT,
            &report_path,
            Some(json!({
                "deviceId":Uuid::new_v4(),"revision":1,"serial":1,"status":"ready","positionMs":0
            })),
        )
    };
    let receipt = |player| {
        fixture.api(
            player,
            Method::PUT,
            &receipt_path,
            Some(json!({"state":"read"})),
        )
    };
    let (a_report, a_second, b_report, b_second, a_receipt, b_receipt, a_view, b_view, play) =
        tokio::time::timeout(std::time::Duration::from_secs(8), async {
            tokio::join!(
                report(a),
                report(a),
                report(b),
                report(b),
                receipt(a),
                receipt(b),
                fixture.api(a, Method::GET, "/program", None),
                fixture.api(b, Method::GET, "/program", None),
                fixture.api(
                    dm,
                    Method::PUT,
                    &control_path,
                    Some(control(&overview, playback, "play"))
                ),
            )
        })
        .await
        .expect("playback requests must finish while both account leases remain shared");
    account_leases.commit().await.unwrap();
    for response in [a_report, a_second, b_report, b_second] {
        assert!(
            matches!(
                response.status(),
                StatusCode::NO_CONTENT | StatusCode::CONFLICT
            ),
            "unexpected report status {}",
            response.status()
        );
    }
    for response in [a_receipt, b_receipt, a_view, b_view, play] {
        assert_eq!(response.status(), StatusCode::OK);
    }
    assert_eq!(
        fixture.program(a).await["current"]["playbacks"][0]["status"],
        "playing"
    );
    assert_eq!(
        fixture.program(b).await["current"]["playbacks"][0]["status"],
        "playing"
    );
}
