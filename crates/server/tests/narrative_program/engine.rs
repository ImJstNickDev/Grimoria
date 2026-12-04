#[path = "material_rewards.rs"]
mod material_rewards;
use super::*;

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn incomplete_experiences_stay_in_library_and_never_enter_program(db: PgPool) {
    let f = Fixture::new(&db).await;
    let overview = f.program(&f.dm).await;
    let mut draft = draft_body(&overview, None, "La parola dimenticata", json!([]));
    let graph =
        json!({"version":1,"registryVersion":1,"entry":"","nodes":[],"edges":[],"variables":[]});
    draft["content"] =
        json!({"kind":"experience","title":"La parola dimenticata","experience":graph});
    let saved = f.api(&f.dm, Method::POST, "/library", Some(draft)).await;
    assert_eq!(saved.status(), StatusCode::OK);
    let doc = body(saved).await;
    let send = publish(&overview, &doc, &[&f.players[0]], "normal");
    let ordinary = f
        .api(&f.dm, Method::POST, "/program", Some(send.clone()))
        .await;
    assert!(!ordinary.status().is_success());
    let run = f.api(&f.dm, Method::POST, "/engine/runs", Some(send)).await;
    assert_eq!(run.status(), StatusCode::BAD_REQUEST);
    let validation = body(
        f.api(
            &f.dm,
            Method::POST,
            "/engine/validate",
            Some(json!({"graph":graph})),
        )
        .await,
    )
    .await;
    assert!(!validation["issues"].as_array().unwrap().is_empty());
    assert_eq!(f.program(&f.players[0]).await["current"], Value::Null);
    let denied = f
        .api(&f.players[0], Method::GET, "/engine/registry", None)
        .await;
    assert_eq!(denied.status(), StatusCode::FORBIDDEN);
}
fn node(id: &str, op: &str, params: Value) -> Value {
    json!({"id":id,"op":op,"version":1,"params":params})
}
fn edge(from: &str, port: &str, to: &str) -> Value {
    json!({"from":from,"port":port,"to":to})
}
fn graph(nodes: Vec<Value>, edges: Vec<Value>, variables: Value) -> Value {
    json!({"version":1,"registryVersion":1,"entry":nodes[0]["id"],"nodes":nodes,"edges":edges,"variables":variables})
}
async fn ok(f: &Fixture, who: &Member, method: Method, path: &str, data: Option<Value>) -> Value {
    let res = f.api(who, method, path, data).await;
    let status = res.status();
    let value = body(res).await;
    assert_eq!(status, StatusCode::OK, "{path} {value}");
    value
}
async fn run(f: &Fixture, g: &Value, audience: &[&Member]) -> Value {
    let dm = &f.dm;
    let overview = f.program(dm).await;
    let mut draft = draft_body(&overview, None, "Esperienza", json!([]));
    draft["content"] = json!({"kind":"experience","title":"Il sigillo del corvo","experience":g});
    let saved = ok(f, dm, Method::POST, "/library", Some(draft)).await;
    let validate = ok(
        f,
        dm,
        Method::POST,
        "/engine/validate",
        Some(json!({"graph":g})),
    )
    .await;
    assert_eq!(validate["issues"], json!([]));
    let input = publish(&overview, &saved, audience, "normal");
    let started = ok(f, dm, Method::POST, "/engine/runs", Some(input.clone())).await;
    assert_eq!(
        started,
        ok(f, dm, Method::POST, "/engine/runs", Some(input)).await
    );
    started
}
async fn run_view(f: &Fixture, who: &Member, run: &Value) -> Value {
    ok(
        f,
        who,
        Method::GET,
        &format!("/engine/runs/{}", run["id"].as_str().unwrap()),
        None,
    )
    .await
}
async fn control_body(f: &Fixture, who: &Member, run: &Value, action: Value) -> Value {
    let mut cmd = action;
    cmd["protocolVersion"] = json!(1);
    cmd["commandId"] = json!(Uuid::new_v4());
    cmd["expectedMembershipEpoch"] = f.program(who).await["membershipEpoch"].clone();
    cmd["expectedRevision"] = run["revision"].clone();
    cmd
}
async fn act(f: &Fixture, who: &Member, view: &Value, action: Value) -> Value {
    let cmd = control_body(f, who, view, action).await;
    let path = format!("/engine/runs/{}", view["id"].as_str().unwrap());
    ok(f, who, Method::PUT, &path, Some(cmd)).await
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn authorized_branches_reveal_independently_and_recover_with_stable_receipts(db: PgPool) {
    let f = Fixture::new(&db).await;
    let [a, b, excluded] = &f.players;
    let g = graph(
        vec![
            node(
                "question",
                "prompt",
                json!({"kind":"text","title":"Pronuncia la parola","variable":"parola"}),
            ),
            node(
                "compare",
                "branch",
                json!({"condition":{"variable":"parola","operator":"eq","value":"CORVO"}}),
            ),
            node(
                "secret",
                "reveal",
                json!({"mode":"player","kind":"code","title":"Sigillo","secret":"ALBA-CREMISI","persist":true}),
            ),
            node(
                "hint",
                "publish",
                json!({"document":{"kind":"text","title":"Indizio","markdown":"Cerca la piuma."},"persist":true}),
            ),
            node("end", "end", json!({})),
        ],
        vec![
            edge("question", "next", "compare"),
            edge("compare", "yes", "secret"),
            edge("compare", "no", "hint"),
            edge("secret", "next", "end"),
            edge("hint", "next", "end"),
        ],
        json!([{"id":"parola","type":"text","scope":"player","initial":""}]),
    );
    let started = run(&f, &g, &[a, b]).await;
    let path = format!("/engine/runs/{}", started["id"].as_str().unwrap());
    assert_eq!(
        f.api(excluded, Method::GET, &path, None).await.status(),
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        ok(&f, excluded, Method::GET, "/engine/runs", None).await["items"],
        json!([])
    );
    let first = run_view(&f, a, &started).await;
    for private in ["CORVO", "ALBA-CREMISI", "Cerca la piuma.", "compare"] {
        assert!(!first.to_string().contains(private));
    }
    let v_b = run_view(&f, b, &started).await;
    let cmd=control_body(&f,a,&first,json!({"action":"respond","activationId":first["interaction"]["activationId"],"value":"CORVO"})).await;
    assert_eq!(
        ok(&f, a, Method::PUT, &path, Some(cmd.clone())).await,
        ok(&f, a, Method::PUT, &path, Some(cmd)).await
    );
    assert_eq!(run_view(&f, b, &started).await, v_b);
    act(&f,b,&v_b,json!({"action":"respond","activationId":v_b["interaction"]["activationId"],"value":"ombra"})).await;
    assert_eq!(
        f.program(b).await["current"]["content"]["markdown"],
        "Cerca la piuma."
    );
    let seal = run_view(&f, a, &started).await;
    assert!(!seal.to_string().contains("ALBA-CREMISI"));
    let cmd = control_body(
        &f,
        a,
        &seal,
        json!({"action":"reveal","activationId":seal["interaction"]["activationId"]}),
    )
    .await;
    assert_eq!(
        ok(&f, a, Method::PUT, &path, Some(cmd.clone())).await,
        ok(&f, a, Method::PUT, &path, Some(cmd)).await
    );
    let known = run_view(&f, a, &started).await;
    assert_eq!(known["reveals"][0]["secret"], "ALBA-CREMISI");
    assert_eq!(
        f.program(a).await["current"]["content"]["markdown"],
        "ALBA-CREMISI"
    );
    assert!(
        !run_view(&f, b, &started)
            .await
            .to_string()
            .contains("ALBA-CREMISI")
    );
    let co = run_view(&f, &f.codm, &started).await;
    assert_eq!(co["status"], "completed");
    act(
        &f,
        &f.codm,
        &co,
        json!({"action":"revoke","participantId":a.character}),
    )
    .await;
    assert_eq!(
        f.api(a, Method::GET, &path, None).await.status(),
        StatusCode::NOT_FOUND
    );
    assert!(f.program(a).await["current"].is_null());
    assert_eq!(
        f.program(b).await["current"]["content"]["markdown"],
        "Cerca la piuma."
    );
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn simulation_is_private_and_never_issues_real_domain_operations(db: PgPool) {
    let f = Fixture::new(&db).await;
    let g = graph(
        vec![
            node(
                "intro",
                "publish",
                json!({"document":{"kind":"text","title":"Visione","markdown":"La campana suona."}}),
            ),
            node(
                "gift",
                "gameAction",
                json!({"operation":"grantHeroicInspiration"}),
            ),
            node("end", "end", json!({})),
        ],
        vec![edge("intro", "next", "gift"), edge("gift", "next", "end")],
        json!([]),
    );
    let before = f.program(&f.dm).await;
    let cmd = json!({"protocolVersion":1,"commandId":Uuid::new_v4(),"expectedMembershipEpoch":before["membershipEpoch"],"title":"Simulazione privata","participants":3,"graph":g});
    let sim = ok(&f, &f.dm, Method::POST, "/engine/simulations", Some(cmd)).await;
    let view = run_view(&f, &f.dm, &sim).await;
    assert_eq!(view["graph"], g);
    let traces = view["trace"]["participants"].as_object().unwrap();
    assert_eq!(traces.len(), 3);
    for trace in traces.values() {
        assert_eq!(trace["completedNodes"], json!(["intro", "gift", "end"]));
    }
    let path = format!("/engine/runs/{}", sim["id"].as_str().unwrap());
    for who in [&f.codm, &f.players[0]] {
        assert_eq!(
            f.api(who, Method::GET, &path, None).await.status(),
            StatusCode::NOT_FOUND
        );
    }
    assert_eq!(view["status"], "completed");
    assert!(
        view["effects"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["kind"] == "publish" && e["content"]["markdown"] == "La campana suona.")
    );
    for who in [&f.codm, &f.players[0], &f.players[1], &f.players[2]] {
        assert_eq!(
            ok(&f, who, Method::GET, "/engine/runs", None).await["items"],
            json!([])
        );
    }
    assert_eq!(before, f.program(&f.dm).await);
    let totals:(i64,i64,i64,i64)=sqlx::query_as("SELECT (SELECT count(*) FROM grimoria.narrative_publications),(SELECT count(*) FROM grimoria.notifications),(SELECT count(*) FROM grimoria.narrative_rolls),(SELECT count(*) FROM grimoria.game_events WHERE kind LIKE 'character.inspiration%')").fetch_one(&db).await.unwrap();
    assert_eq!(totals, (0, 0, 0, 0));
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn program_takeover_requires_explicit_reclaim_and_a_scoped_retry(db: PgPool) {
    let f = Fixture::new(&db).await;
    let [a, b, _] = &f.players;
    let g = graph(
        vec![
            node(
                "first",
                "publish",
                json!({"document":{"kind":"text","title":"Prima luce","markdown":"Le acque si calmano."}}),
            ),
            node(
                "choice",
                "prompt",
                json!({"title":"Continuare?","kind":"confirm"}),
            ),
            node(
                "second",
                "publish",
                json!({"document":{"kind":"text","title":"Seconda luce","markdown":"Il ponte emerge."},"persist":true}),
            ),
            node("end", "end", json!({})),
        ],
        vec![
            edge("first", "next", "choice"),
            edge("choice", "next", "second"),
            edge("second", "next", "end"),
        ],
        json!([]),
    );
    let started = run(&f, &g, &[a, b]).await;
    let other = f.save(&f.codm, None, "Messaggio urgente", json!([])).await;
    f.publish(
        &f.codm,
        publish(&f.program(&f.codm).await, &other, &[a], "normal"),
    )
    .await;
    for player in [a, b] {
        let view = run_view(&f, player, &started).await;
        act(&f,player,&view,json!({"action":"respond","activationId":view["interaction"]["activationId"],"value":true})).await;
    }
    assert_eq!(
        f.program(a).await["current"]["content"]["title"],
        "Messaggio urgente"
    );
    assert_eq!(
        f.program(b).await["current"]["content"]["title"],
        "Seconda luce"
    );
    let dm = run_view(&f, &f.dm, &started).await;
    let blocked = dm["paths"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["waiting"] == "effect")
        .unwrap();
    assert!(blocked["error"].is_string());
    let action = control_body(
        &f,
        &f.dm,
        &dm,
        json!({"action":"reclaim","participantId":a.character}),
    )
    .await;
    let second = control_body(
        &f,
        &f.codm,
        &dm,
        json!({"action":"reclaim","participantId":a.character}),
    )
    .await;
    let path = format!("/engine/runs/{}", started["id"].as_str().unwrap());
    let (one, two) = tokio::join!(
        f.api(&f.dm, Method::PUT, &path, Some(action)),
        f.api(&f.codm, Method::PUT, &path, Some(second))
    );
    assert!(matches!(
        (one.status(), two.status()),
        (StatusCode::OK, StatusCode::CONFLICT) | (StatusCode::CONFLICT, StatusCode::OK)
    ));
    let updated = run_view(&f, &f.dm, &started).await;
    act(
        &f,
        &f.dm,
        &updated,
        json!({"action":"retry","activationId":blocked["activationId"]}),
    )
    .await;
    assert_eq!(
        f.program(a).await["current"]["content"]["title"],
        "Seconda luce"
    );
    let count:i64=sqlx::query_scalar("SELECT count(*) FROM grimoria.narrative_targets t JOIN grimoria.narrative_publications p ON t.publication_id=p.id JOIN grimoria.narrative_revisions r ON p.revision_id=r.id WHERE r.content->>'title'='Seconda luce'").fetch_one(&db).await.unwrap();
    assert_eq!(count, 2);
}
#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn physical_roll_and_authoritative_media_resume_from_committed_domain_state(db: PgPool) {
    let f = Fixture::new(&db).await;
    let [a, b, excluded] = &f.players;
    let overview = f.program(&f.dm).await;
    let mut draft = draft_body(&overview, None, "La visione", json!([]));
    draft["content"] = json!({"kind":"sequence","title":"La visione","sequence":{"ending":"end","segments":[
        {"id":Uuid::new_v4(),"type":"animation","text":"Una piuma attraversa il cielo.","effect":"reveal","durationMs":1000}]}});
    let seq = ok(&f, &f.dm, Method::POST, "/library", Some(draft)).await;
    let g = graph(
        vec![
            node(
                "door",
                "publish",
                json!({"document":{"kind":"markdown","title":"La porta","markdown":"Una runa chiude il passaggio."}}),
            ),
            node(
                "die",
                "roll",
                json!({"title":"Arcano","rollKind":"skill","stat":"arcana","dc":15,"timeoutMs":1800}),
            ),
            node(
                "seal",
                "reveal",
                json!({"title":"Il sigillo","mode":"immediate","secret":"Il nome è Orma.","persist":true}),
            ),
            node(
                "vision",
                "publish",
                json!({"documentId":seq["id"],"versionId":seq["revision"],"forced":true,"waitForCompletion":true}),
            ),
            node(
                "choice",
                "prompt",
                json!({"title":"Seguire la visione?","kind":"confirm"}),
            ),
            node("end", "end", json!({})),
        ],
        vec![
            edge("door", "next", "die"),
            edge("die", "success", "seal"),
            edge("die", "failure", "vision"),
            edge("die", "timeout", "end"),
            edge("seal", "next", "end"),
            edge("vision", "next", "choice"),
            edge("vision", "interrupted", "end"),
            edge("choice", "next", "end"),
        ],
        json!([]),
    );
    let started = run(&f, &g, &[a, b]).await;
    let mut first_roll = String::new();
    for (who, total) in [(a, 18), (b, 11)] {
        let v = run_view(&f, who, &started).await;
        assert!(v["interaction"].get("dc").is_none());
        let roll = v["interaction"]["rollId"].as_str().unwrap();
        if who.id == a.id {
            first_roll = roll.to_owned();
        }
        let data = ok(&f, who, Method::GET, &format!("/rolls/{roll}"), None).await;
        assert!(data.get("dc").is_none());
        let input = json!({"protocolVersion":1,"commandId":Uuid::new_v4(),"expectedMembershipEpoch":f.program(who).await["membershipEpoch"],
            "expectedRevision":data["recipients"][0]["revision"],"action":"answer","total":total});
        ok(
            &f,
            who,
            Method::PUT,
            &format!("/rolls/{roll}/{}", who.character.unwrap()),
            Some(input),
        )
        .await;
    }
    tokio::time::sleep(std::time::Duration::from_secs(2)).await;
    // Responses commit with no worker connected. A new process consumes the durable signals.
    let engine = tokio::spawn(grimoria_server::platform::work_engine(db.clone()));
    let live = tokio::spawn(grimoria_server::platform::work_playback(db.clone()));
    let wait = async {
        loop {
            let b_view = f.program(b).await;
            if b_view["current"]["content"]["kind"] == "sequence" {
                assert_eq!(b_view["current"]["notice"]["mode"], "cinematic");
                assert_eq!(b_view["current"]["playbacks"][0]["status"], "playing");
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(40)).await;
        }
    };
    tokio::time::timeout(std::time::Duration::from_secs(8), wait)
        .await
        .unwrap();
    assert_eq!(
        f.program(a).await["current"]["content"]["markdown"],
        "Il nome è Orma."
    );
    assert!(
        !run_view(&f, b, &started)
            .await
            .to_string()
            .contains("Il nome è Orma.")
    );
    assert_eq!(
        ok(&f, excluded, Method::GET, "/engine/runs", None).await["items"],
        json!([])
    );
    engine.abort();
    let _ = engine.await;
    tokio::time::sleep(std::time::Duration::from_secs(3)).await;
    let engine = tokio::spawn(grimoria_server::platform::work_engine(db.clone()));
    tokio::time::timeout(std::time::Duration::from_secs(8), async {
        loop {
            if run_view(&f, b, &started).await["interaction"]["title"] == "Seguire la visione?" {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(60)).await;
        }
    })
    .await
    .unwrap();
    let data = ok(
        &f,
        &f.codm,
        Method::GET,
        &format!("/rolls/{first_roll}"),
        None,
    )
    .await;
    let recipient = data["recipients"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["characterId"] == json!(a.character))
        .unwrap();
    let correction = json!({"protocolVersion":1,"commandId":Uuid::new_v4(),"expectedMembershipEpoch":f.program(&f.codm).await["membershipEpoch"],
        "expectedRevision":recipient["revision"],"action":"correct","total":9});
    ok(
        &f,
        &f.codm,
        Method::PUT,
        &format!("/rolls/{first_roll}/{}", a.character.unwrap()),
        Some(correction),
    )
    .await;
    let corrected = run_view(&f, a, &started).await;
    assert_eq!(corrected["responses"][0]["response"], 18);
    assert_eq!(corrected["responses"][0]["correctedResponse"], 9);
    assert_eq!(corrected["reveals"].as_array().unwrap().len(), 1);
    let before = run_view(&f, b, &started).await;
    let old = b.character.unwrap();
    f.character(&db, b, "Nuovo personaggio").await;
    assert_eq!(
        f.api(
            b,
            Method::GET,
            &format!("/engine/runs/{}", started["id"].as_str().unwrap()),
            None
        )
        .await
        .status(),
        StatusCode::NOT_FOUND
    );
    assert!(f.program(b).await["current"].is_null());
    let cmd=control_body(&f,b,&before,json!({"action":"respond","activationId":before["interaction"]["activationId"],"value":true})).await;
    assert!(
        !f.api(
            b,
            Method::PUT,
            &format!("/engine/runs/{}", started["id"].as_str().unwrap()),
            Some(cmd)
        )
        .await
        .status()
        .is_success()
    );
    let persisted:i64=sqlx::query_scalar("SELECT count(*) FROM grimoria.narrative_run_effects WHERE character_id=$1 AND kind='publish'").bind(old).fetch_one(&db).await.unwrap();
    assert_eq!(persisted, 2);
    engine.abort();
    live.abort();
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn hidden_asset_grants_begin_at_unlock_and_retain_independent_sources(db: PgPool) {
    let f = Fixture::new(&db).await;
    let [a, b, c] = &f.players;
    let asset = body(
        call(
            &f.app,
            &f.dm,
            Method::POST,
            &format!("{}/assets", f.base),
            Some(json!({"name":"runa.txt","mediaType":"text/plain","content":"UnVuYSBwcml2YXRh"})),
        )
        .await,
    )
    .await;
    let id = asset["id"].as_str().unwrap();
    let file = format!("{}/assets/{id}/content", f.base);
    let sealed = f.save(&f.dm, None, "Mappa privata", json!([id])).await;
    let g = graph(
        vec![
            node("door", "wait", json!({"kind":"event","event":"apri"})),
            node(
                "share",
                "publish",
                json!({"documentId":sealed["id"],"versionId":sealed["revision"],"persist":true}),
            ),
            node("end", "end", json!({})),
        ],
        vec![edge("door", "next", "share"), edge("share", "next", "end")],
        json!([]),
    );
    let started = run(&f, &g, &[a, b]).await;
    for who in [a, b, c] {
        let res = f
            .app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::GET)
                    .uri(&file)
                    .header(header::HOST, "grimoria.test")
                    .header(header::COOKIE, &who.cookie)
                    .header(header::RANGE, "bytes=0-4")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::NOT_FOUND);
        assert!(
            !ok(&f, who, Method::GET, "/engine/runs", None)
                .await
                .to_string()
                .contains(id)
        );
    }
    let staff = run_view(&f, &f.codm, &started).await;
    act(
        &f,
        &f.codm,
        &staff,
        json!({"action":"signal","value":"apri"}),
    )
    .await;
    assert_eq!(
        call(&f.app, a, Method::GET, &file, None).await.status(),
        StatusCode::OK
    );
    let independent = f
        .save(&f.dm, None, "Appunti già ricevuti", json!([id]))
        .await;
    f.publish(
        &f.dm,
        publish(&f.program(&f.dm).await, &independent, &[a], "normal"),
    )
    .await;
    for who in [b, a] {
        let staff = run_view(&f, &f.dm, &started).await;
        act(
            &f,
            &f.dm,
            &staff,
            json!({"action":"revoke","participantId":who.character}),
        )
        .await;
    }
    assert_eq!(
        call(&f.app, b, Method::GET, &file, None).await.status(),
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        call(&f.app, c, Method::GET, &file, None).await.status(),
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        call(&f.app, a, Method::GET, &file, None).await.status(),
        StatusCode::OK
    );
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn three_private_paths_converge_and_release_only_after_the_final_answer(db: PgPool) {
    let f = Fixture::new(&db).await;
    let [a, b, c] = &f.players;
    let g = graph(
        vec![
            node(
                "call",
                "prompt",
                json!({"kind":"choice","title":"Scegli un sentiero","options":[{"id":"dawn","label":"Alba"},{"id":"night","label":"Notte"}]}),
            ),
            node(
                "dawn",
                "publish",
                json!({"document":{"kind":"text","title":"Alba","markdown":"Una luna d’argento."},"persist":true}),
            ),
            node(
                "night",
                "publish",
                json!({"document":{"kind":"text","title":"Notte","markdown":"Il corvo nero."},"persist":true}),
            ),
            node("join", "sync", json!({})),
            node(
                "summons",
                "prompt",
                json!({"kind":"confirm","title":"Ritrovarsi alla torre?"}),
            ),
            node("end", "end", json!({})),
        ],
        vec![
            edge("call", "option:dawn", "dawn"),
            edge("call", "next", "night"),
            edge("dawn", "next", "join"),
            edge("night", "next", "join"),
            edge("join", "next", "summons"),
            edge("summons", "next", "end"),
        ],
        json!([]),
    );
    let started = run(&f, &g, &[a, b, c]).await;
    for (who, option) in [(a, "dawn"), (b, "night")] {
        let view = run_view(&f, who, &started).await;
        act(&f,who,&view,json!({"action":"respond","activationId":view["interaction"]["activationId"],"value":option})).await;
        assert!(run_view(&f, who, &started).await["interaction"].is_null());
    }
    assert_eq!(
        f.program(a).await["current"]["content"]["markdown"],
        "Una luna d’argento."
    );
    assert_eq!(
        f.program(b).await["current"]["content"]["markdown"],
        "Il corvo nero."
    );
    let view = run_view(&f, c, &started).await;
    assert!(!view.to_string().contains("Il corvo nero."));
    act(&f,c,&view,json!({"action":"respond","activationId":view["interaction"]["activationId"],"value":"dawn"})).await;
    for who in [a, b, c] {
        assert_eq!(
            run_view(&f, who, &started).await["interaction"]["title"],
            "Ritrovarsi alla torre?"
        );
    }
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn revoked_conductor_suspends_and_codm_explicitly_resumes_then_cancels(db: PgPool) {
    let f = Fixture::new(&db).await;
    let [a, b, _] = &f.players;
    let g = graph(
        vec![
            node(
                "door",
                "prompt",
                json!({"kind":"confirm","title":"Aprire la porta?"}),
            ),
            node(
                "inside",
                "publish",
                json!({"document":{"kind":"text","title":"Il cortile","markdown":"Le quattro torri."},"persist":true}),
            ),
            node("hold", "wait", json!({"kind":"dm"})),
            node("end", "end", json!({})),
        ],
        vec![
            edge("door", "next", "inside"),
            edge("inside", "next", "hold"),
            edge("hold", "next", "end"),
        ],
        json!([]),
    );
    let started = run(&f, &g, &[a, b]).await;
    sqlx::query("UPDATE grimoria.accounts SET suspended=true WHERE id=$1")
        .bind(f.dm.id)
        .execute(&db)
        .await
        .unwrap();
    let worker = tokio::spawn(grimoria_server::platform::work_engine(db.clone()));
    let paused = tokio::time::timeout(std::time::Duration::from_secs(6), async {
        loop {
            let view = run_view(&f, &f.codm, &started).await;
            if view["status"] == "paused" {
                break view;
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(paused["pauseReason"], "authorization_revoked");
    act(&f, &f.codm, &paused, json!({"action":"resume"})).await;
    for who in [a, b] {
        let view = run_view(&f, who, &started).await;
        act(&f,who,&view,json!({"action":"respond","activationId":view["interaction"]["activationId"],"value":true})).await;
        assert_eq!(
            f.program(who).await["current"]["content"]["title"],
            "Il cortile"
        );
    }
    let independent = f
        .save(&f.codm, None, "Il documento del secondo tavolo", json!([]))
        .await;
    f.publish(
        &f.codm,
        publish(&f.program(&f.codm).await, &independent, &[b], "normal"),
    )
    .await;
    let view = run_view(&f, &f.codm, &started).await;
    act(&f, &f.codm, &view, json!({"action":"cancel"})).await;
    assert!(f.program(a).await["current"].is_null());
    assert_eq!(
        f.program(b).await["current"]["content"]["title"],
        "Il documento del secondo tavolo"
    );
    worker.abort();
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn configured_audience_routes_a_subset_without_enrolling_other_characters(db: PgPool) {
    let f = Fixture::new(&db).await;
    let [a, b, excluded] = &f.players;
    let g = graph(
        vec![
            node(
                "cast",
                "audience",
                json!({"characters":[a.character,excluded.character]}),
            ),
            node(
                "chosen",
                "prompt",
                json!({"kind":"multiple","title":"Scegli due rune","options":[{"id":"a","label":"Alba"},{"id":"b","label":"Bruma"},{"id":"c","label":"Cielo"}],"minSelections":2,"maxSelections":2}),
            ),
            node(
                "other",
                "prompt",
                json!({"kind":"confirm","title":"Attendi fuori?"}),
            ),
            node("end", "end", json!({})),
        ],
        vec![
            edge("cast", "yes", "chosen"),
            edge("cast", "no", "other"),
            edge("chosen", "next", "end"),
            edge("other", "next", "end"),
        ],
        json!([]),
    );
    let started = run(&f, &g, &[a, b]).await;
    let chosen = run_view(&f, a, &started).await;
    let other = run_view(&f, b, &started).await;
    assert_eq!(chosen["interaction"]["minSelections"], 2);
    assert_eq!(other["interaction"]["title"], "Attendi fuori?");
    assert!(!other.to_string().contains("Scegli due rune"));
    assert_eq!(
        ok(&f, excluded, Method::GET, "/engine/runs", None).await["items"],
        json!([])
    );
    for selection in [json!(["a"]), json!(["a", "b", "c"])] {
        let update=control_body(&f,a,&chosen,json!({"action":"respond","activationId":chosen["interaction"]["activationId"],"value":selection})).await;
        assert!(
            !f.api(
                a,
                Method::PUT,
                &format!("/engine/runs/{}", started["id"].as_str().unwrap()),
                Some(update)
            )
            .await
            .status()
            .is_success()
        );
    }
    act(&f,a,&chosen,json!({"action":"respond","activationId":chosen["interaction"]["activationId"],"value":["a","c"]})).await;
    let before = f.program(&f.dm).await;
    let simulated=ok(&f,&f.dm,Method::POST,"/engine/simulations",Some(json!({"commandId":Uuid::new_v4(),"protocolVersion":1,"expectedMembershipEpoch":before["membershipEpoch"],"graph":g,"title":"Le due rune","participants":2}))).await;
    let previews = run_view(&f, &f.dm, &simulated).await["previews"].clone();
    assert!(
        previews.to_string().contains("Attendi fuori?")
            && previews.to_string().contains("Scegli due rune")
    );
    assert_eq!(f.program(&f.dm).await, before);
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn run_history_pages_apply_membership_before_the_cursor(db: PgPool) {
    let f = Fixture::new(&db).await;
    let [a, b, _] = &f.players;
    let graph = graph(vec![node("end", "end", json!({}))], vec![], json!([]));
    let oldest = run(&f, &graph, &[a]).await;
    let private = run(&f, &graph, &[b]).await;
    let newest = run(&f, &graph, &[a]).await;
    let page = ok(&f, a, Method::GET, "/engine/runs?limit=1", None).await;
    assert_eq!(page["items"][0]["id"], newest["id"]);
    assert_eq!(page["nextCursor"], newest["id"]);
    let next = ok(
        &f,
        a,
        Method::GET,
        &format!(
            "/engine/runs?limit=1&before={}",
            page["nextCursor"].as_str().unwrap()
        ),
        None,
    )
    .await;
    assert_eq!(next["items"][0]["id"], oldest["id"]);
    assert!(next["nextCursor"].is_null());
    let unseen = f
        .api(
            a,
            Method::GET,
            &format!("/engine/runs?before={}", private["id"].as_str().unwrap()),
            None,
        )
        .await;
    assert_eq!(unseen.status(), StatusCode::NOT_FOUND);
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn studio_layout_follows_draft_revisions_without_changing_the_runtime(db: PgPool) {
    let f = Fixture::new(&db).await;
    let player = &f.players[0];
    let dm_program = f.program(&f.dm).await;
    let codm_program = f.program(&f.codm).await;
    let graph = graph(
        vec![
            node("wait", "wait", json!({"kind":"dm"})),
            node("end", "end", json!({})),
        ],
        vec![edge("wait", "next", "end")],
        json!([]),
    );
    let mut draft = draft_body(&dm_program, None, "Studio", json!([]));
    draft["content"] = json!({"kind":"experience","title":"Studio","experience":graph});
    let first = ok(&f, &f.dm, Method::POST, "/library", Some(draft.clone())).await;
    let path = format!("/library/{}", first["id"].as_str().unwrap());
    let legacy = ok(&f, &f.dm, Method::GET, &path, None).await;
    assert!(legacy["content"].get("editorLayout").is_none());
    let first_run = ok(
        &f,
        &f.dm,
        Method::POST,
        "/engine/runs",
        Some(publish(&dm_program, &first, &[player], "silent")),
    )
    .await;

    let layout = json!({
        "version":1,"positions":{"wait":{"x":20.25,"y":60},"end":{"x":450,"y":-30}},
        "groups":[{"id":"opening","title":"Ingresso","nodes":["wait","end"],"comment":"Nota riservata"}],
        "viewport":{"x":0,"y":7,"zoom":0.75}
    });
    let mut layout_save = draft_body(&codm_program, Some(&first), "Studio", json!([]));
    layout_save["content"] = draft["content"].clone();
    layout_save["content"]["editorLayout"] = layout.clone();
    let second = ok(
        &f,
        &f.codm,
        Method::POST,
        "/library",
        Some(layout_save.clone()),
    )
    .await;
    assert_ne!(second["revision"], first["revision"]);
    assert_eq!(
        ok(&f, &f.codm, Method::POST, "/library", Some(layout_save)).await,
        second
    );
    let mut stale = draft_body(&dm_program, Some(&first), "Studio", json!([]));
    stale["content"] = draft["content"].clone();
    stale["content"]["editorLayout"] = json!({"version":1,"positions":{},"groups":[]});
    assert_eq!(
        f.api(&f.dm, Method::POST, "/library", Some(stale))
            .await
            .status(),
        StatusCode::CONFLICT
    );

    for bad_layout in [
        json!({"version":2,"positions":{},"groups":[]}),
        json!({"version":1,"positions":{"wait":{"x":1e100,"y":0}},"groups":[]}),
        json!({"version":1,"positions":{"wait":{"x":0,"y":0,"secret":"privato"}},"groups":[]}),
        json!({"version":1,"positions":{},"groups":[{"id":"intro","title":"A","nodes":["wait","wait"]}]}),
        json!({"version":1,"positions":{},"groups":[],"viewport":{"x":0,"y":0,"zoom":0}}),
    ] {
        let mut invalid = draft_body(&dm_program, Some(&second), "Studio", json!([]));
        invalid["content"] = draft["content"].clone();
        invalid["content"]["editorLayout"] = bad_layout;
        assert_eq!(
            f.api(&f.dm, Method::POST, "/library", Some(invalid))
                .await
                .status(),
            StatusCode::BAD_REQUEST
        );
    }
    let detail_response = f.api(&f.dm, Method::GET, &path, None).await;
    assert_eq!(
        detail_response.headers()[header::CACHE_CONTROL],
        "private, no-store"
    );
    let detail = body(detail_response).await;
    assert_eq!(detail["revision"], second["revision"]);
    assert_eq!(detail["content"]["editorLayout"], layout);
    assert_eq!(detail["content"]["experience"], graph);
    assert_eq!(detail["revisions"][0]["id"], first["revision"]);
    assert!(
        detail["revisions"][0]["content"]
            .get("editorLayout")
            .is_none()
    );
    assert_eq!(detail["revisions"][0]["content"]["experience"], graph);
    let shelf = ok(&f, &f.dm, Method::GET, "/library?kind=experience", None).await;
    assert!(shelf["items"][0]["content"].get("editorLayout").is_none());
    assert_eq!(
        f.api(player, Method::GET, &path, None).await.status(),
        StatusCode::FORBIDDEN
    );

    let second_run = ok(
        &f,
        &f.dm,
        Method::POST,
        "/engine/runs",
        Some(publish(
            &f.program(&f.dm).await,
            &second,
            &[player],
            "silent",
        )),
    )
    .await;
    for run in [&first_run, &second_run] {
        let staff = run_view(&f, &f.codm, run).await;
        assert_eq!(staff["graph"], graph);
        assert_eq!(staff["paths"][0]["nodeId"], "wait");
        assert_eq!(staff["paths"][0]["waiting"], "dm");
        let public = run_view(&f, player, run).await;
        assert!(public.get("trace").is_none() && public.get("graph").is_none());
        assert!(!public.to_string().contains("Nota riservata"));
    }
    let staff_list = ok(&f, &f.dm, Method::GET, "/engine/runs", None).await;
    for item in staff_list["items"].as_array().unwrap() {
        assert!(item.get("trace").is_none() && item.get("graph").is_none());
    }

    for run in [&first_run, &second_run] {
        let view = run_view(&f, &f.dm, run).await;
        act(
            &f,
            &f.dm,
            &view,
            json!({"action":"continue","activationId":view["paths"][0]["activationId"]}),
        )
        .await;
    }
    let first_view = run_view(&f, &f.dm, &first_run).await;
    let second_view = run_view(&f, &f.dm, &second_run).await;
    assert_eq!(first_view["status"], "completed");
    for field in ["status", "paths", "trace", "variables", "effects"] {
        assert_eq!(first_view[field], second_view[field], "{field}");
    }
    let character = player.character.unwrap().to_string();
    assert_eq!(
        first_view["trace"]["participants"][&character]["completedNodes"],
        json!(["wait", "end"])
    );
    assert_eq!(
        first_view["trace"]["participants"][&character]["traversedEdges"],
        json!([edge("wait", "next", "end")])
    );

    let mut future = draft_body(&dm_program, Some(&second), "Studio", json!([]));
    future["content"] = draft["content"].clone();
    future["content"]["experience"] = json!({"version":99,"extra":{"keep":[1,2,3]}});
    ok(&f, &f.dm, Method::POST, "/library", Some(future.clone())).await;
    let future_detail = ok(&f, &f.dm, Method::GET, &path, None).await;
    assert_eq!(
        future_detail["content"]["experience"],
        future["content"]["experience"]
    );
    assert_eq!(future_detail["content"]["editorLayout"], layout);
    assert_eq!(run_view(&f, &f.dm, &second_run).await["graph"], graph);
    assert_eq!(
        future_detail["revisions"][0]["content"]["experience"],
        graph
    );
    assert_eq!(
        future_detail["revisions"][0]["content"]["editorLayout"],
        layout
    );
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn studio_saves_drafts_with_more_nodes_than_the_execution_limit(db: PgPool) {
    let f = Fixture::new(&db).await;
    let ids: Vec<_> = (0..181).map(|i| format!("n{i}")).collect();
    let graph = graph(
        ids.iter().map(|id| node(id, "end", json!({}))).collect(),
        Vec::new(),
        json!([]),
    );
    let positions: serde_json::Map<String, Value> = ids
        .iter()
        .enumerate()
        .map(|(i, id)| (id.clone(), json!({"x":0,"y":i*50})))
        .collect();
    let layout = json!({"version":1,"positions":positions,
        "groups":[{"id":"all","title":"Tutti i nodi","nodes":ids}]
    });
    let mut draft = draft_body(&f.program(&f.dm).await, None, "Bozza estesa", json!([]));
    draft["content"] = json!({"kind":"experience","title":"Bozza estesa","experience":graph,"editorLayout":layout});
    let saved = ok(&f, &f.dm, Method::POST, "/library", Some(draft)).await;
    let detailed = ok(
        &f,
        &f.dm,
        Method::GET,
        &format!("/library/{}", saved["id"].as_str().unwrap()),
        None,
    )
    .await;
    assert_eq!(detailed["content"]["experience"], graph);
    assert_eq!(detailed["content"]["editorLayout"], layout);
    let validated = ok(
        &f,
        &f.dm,
        Method::POST,
        "/engine/validate",
        Some(json!({"graph":graph})),
    )
    .await;
    assert_eq!(validated["issues"][0]["code"], "graph_limit");
}
