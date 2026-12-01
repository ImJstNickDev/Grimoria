use axum::{
    Router,
    body::{Body, to_bytes},
    http::{Method, Request, StatusCode, header},
};
use serde_json::{Value, json};
use sqlx::{ConnectOptions, PgPool};
use tower::ServiceExt;
use uuid::Uuid;

async fn request(
    app: &Router,
    cookie: &str,
    method: Method,
    path: &str,
    body: Value,
) -> (StatusCode, Value) {
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .method(method)
                .uri(path)
                .header(header::COOKIE, cookie)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(body.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(
        response.headers()[header::CACHE_CONTROL],
        "private, no-store"
    );
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
    (status, serde_json::from_slice(&bytes).unwrap())
}

async fn account(db: &PgPool, role: &str) -> (Uuid, String) {
    let id = Uuid::new_v4();
    let token = format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
    sqlx::query("INSERT INTO grimoria.accounts(id,username,name,role,password_hash) VALUES($1,$2,'Persona sintetica',$3,'placeholder')")
        .bind(id).bind(id.to_string()).bind(role).execute(db).await.unwrap();
    sqlx::query("INSERT INTO grimoria.sessions(token_hash,account_id,expires_at) VALUES(sha256(convert_to($1,'UTF8')),$2,now()+interval '1 hour')")
        .bind(&token).bind(id).execute(db).await.unwrap();
    let cookie = if grimoria_server::platform::secure_cookies() {
        "__Host-grimoria_session"
    } else {
        "grimoria_session"
    };
    (id, format!("{cookie}={token}"))
}

fn rule(source: &str, slug: &str, name: &str) -> Value {
    json!({"id":format!("rule.{source}.{slug}"),"kind":"rule","source":source,"revision":1,"visibility":"public",
        "translations":{"en":{"name":name,"description":"Synthetic example","aliases":[]}},"data":{},"relations":[]})
}

fn source(id: &str, edition: &str, family: &str) -> Value {
    json!({"id":id,"name":id,"edition":edition,"family":family})
}

fn pack(id: &str, version: &str, sources: Vec<Value>, entries: Vec<Value>) -> Value {
    json!({"manifest":{"schemaVersion":1,"id":id,"name":id,"version":version,"sources":sources,
        "languages":["it","en"],"dependencies":[]},"entries":entries})
}

async fn install(app: &Router, cookie: &str, pack: Value) -> Uuid {
    let (status, response) = request(
        app,
        cookie,
        Method::POST,
        "/api/v1/admin/catalog/install",
        pack,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{response}");
    serde_json::from_value(response["releaseId"].clone()).unwrap()
}

async fn get(app: &Router, cookie: &str, path: &str) -> Value {
    let (status, response) = request(app, cookie, Method::GET, path, Value::Null).await;
    assert_eq!(status, StatusCode::OK, "{path} {response}");
    response
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn campaign_catalog_is_scoped_localized_and_stable_across_lock_changes(db: PgPool) {
    let url = db.connect_options().to_url_lossy();
    grimoria_storage::migrate(url.as_str()).await.unwrap();
    let app = grimoria_server::platform::router(db.clone());
    let (dm, owner) = account(&db, "owner").await;
    let (recipient, player) = account(&db, "member").await;
    let (other, peer) = account(&db, "member").await;
    let (_, outsider) = account(&db, "admin").await;
    let campaign = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO grimoria.campaigns(id,name,owner_id) VALUES($1,'Tavolo sintetico',$2)",
    )
    .bind(campaign)
    .bind(dm)
    .execute(&db)
    .await
    .unwrap();
    for (account, role) in [(dm, "dm"), (recipient, "player"), (other, "player")] {
        sqlx::query(
            "INSERT INTO grimoria.memberships(campaign_id,account_id,role) VALUES($1,$2,$3)",
        )
        .bind(campaign)
        .bind(account)
        .bind(role)
        .execute(&db)
        .await
        .unwrap();
    }
    let base = format!("/api/v1/campaigns/{campaign}/catalog");
    let legacy = "rule.past.sun";
    let secret = "rule.modern.secret";
    let open = "rule.modern.blue";
    let retiring = "rule.modern.retiring";
    let mut blue = rule("modern", "blue", "Blue Lamp");
    blue["translations"]["en"]["aliases"] = json!(["Foreign Beacon"]);
    blue["translations"]["it"] =
        json!({"name":"Lanterna Blu","description":"Esempio sintetico","aliases":[]});
    blue["data"] = json!({"references":[{"target":secret},{"target":legacy}],
    "choices":[{"id":"selection","min":1,"max":2,"options":[
        {"id":"concealed-grant","grants":[{"kind":"entry","entry":{"target":secret}}]},
        {"id":"open-choice","entry":{"target":retiring}}
    ]}]});
    blue["relations"] =
        json!([{"kind":"references","target":secret},{"kind":"references","target":legacy}]);
    let mut hidden = rule("modern", "secret", "Concealed Example");
    hidden["visibility"] = json!("dm");
    hidden["translations"]["en"]["aliases"] = json!(["Amber Vault"]);
    let sources = vec![
        source("past", "2014", "phb"),
        source("modern", "2024", "phb"),
    ];
    let entries = vec![
        rule("past", "sun", "Sun"),
        blue.clone(),
        hidden.clone(),
        rule("modern", "retiring", "Earlier record"),
    ];
    let first = install(
        &app,
        &owner,
        pack("fixture.mixed", "1.0.0", sources.clone(), entries),
    )
    .await;
    let mut creature = rule("supp", "quill", "Etched Quill");
    creature["kind"] = json!("creature");
    creature["id"] = json!("creature.supp.quill");
    creature["data"] = json!({"statBlock":{"size":"small","hitPoints":7,"traits":[{"name":"Quartz","description":"Synthesized example"}]},
        "vtt":{"size":"small","footprint":{"width":1,"height":1}}});
    let supplement = install(
        &app,
        &owner,
        pack(
            "fixture.supplement",
            "1.0.0",
            vec![source("supp", "2014", "supplement")],
            vec![rule("supp", "reed", "Reed"), creature],
        ),
    )
    .await;
    let put_lock = |ids: Vec<Uuid>| json!({"ruleset":"2024","releaseIds":ids});
    let lock_url = format!("{base}/lock");
    let initial = put_lock(vec![first, supplement]);
    assert_eq!(
        request(&app, &player, Method::PUT, &lock_url, initial.clone())
            .await
            .0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        request(&app, &owner, Method::PUT, &lock_url, initial)
            .await
            .0,
        StatusCode::OK
    );
    let list = get(&app, &player, &format!("{base}/search")).await;
    assert_eq!(list["total"], 4);
    let creature_url = format!("{base}/entries/creature.supp.quill");
    assert_eq!(
        get(&app, &player, &creature_url).await["data"]["statBlock"]["hitPoints"],
        7
    );
    let token = get(&app, &player, &format!("{creature_url}?projection=vtt")).await;
    assert_eq!(token["releaseId"], json!(supplement));
    assert_eq!(token["vtt"]["size"], "small");
    for detail in ["statBlock", "hitPoints", "Quartz", "description"] {
        assert!(!token.to_string().contains(detail), "{token}");
    }
    assert!(!list.to_string().contains(secret));
    assert!(!list.to_string().contains(legacy));
    assert!(
        list["facets"]["sources"]
            .as_array()
            .unwrap()
            .iter()
            .all(|s| s["id"] != "past")
    );
    for id in [legacy, secret] {
        assert_eq!(
            request(
                &app,
                &player,
                Method::GET,
                &format!("{base}/entries/{id}"),
                Value::Null
            )
            .await
            .0,
            StatusCode::NOT_FOUND
        );
    }
    assert_eq!(
        get(&app, &player, &format!("{base}/search?q=Amber")).await["total"],
        0
    );
    assert_eq!(
        get(&app, &owner, &format!("{base}/search?q=Amber")).await["total"],
        1
    );
    let hits = get(
        &app,
        &player,
        &format!("{base}/search?q=foreign+bea&source=modern&kind=rule"),
    )
    .await;
    assert_eq!(hits["items"][0]["name"], "Lanterna Blu");
    assert_eq!(hits["items"][0]["language"], "it");
    assert_eq!(
        get(&app, &player, &format!("{base}/entries/rule.supp.reed")).await["language"],
        "en"
    );
    let language_url = format!("{base}/language");
    assert_eq!(
        request(
            &app,
            &peer,
            Method::PUT,
            &language_url,
            json!({"language":"en"})
        )
        .await
        .0,
        StatusCode::OK
    );
    assert_eq!(
        get(&app, &peer, &format!("{base}/entries/{open}")).await["name"],
        "Blue Lamp"
    );
    // A prior sheet may point at a PHB 2014 entry. Its pin never restores the
    // old source to the links and choices offered by the active PHB 2024.
    sqlx::query("INSERT INTO grimoria.catalog_references(id,campaign_id,account_id,consumer,release_id,entry_id,revision)
        VALUES($1,$2,$3,'Scheda precedente',$4,$5,1)")
        .bind(Uuid::new_v4()).bind(campaign).bind(recipient).bind(first).bind(legacy).execute(&db).await.unwrap();
    assert_eq!(
        get(
            &app,
            &player,
            &format!("{base}/entries/{legacy}?releaseId={first}")
        )
        .await["id"],
        legacy
    );
    let detail = get(&app, &player, &format!("{base}/entries/{open}")).await;
    assert_eq!(detail["relations"], json!([]));
    assert_eq!(detail["data"]["references"], json!([]));
    let choice = &detail["data"]["choices"][0];
    assert_eq!(
        choice["options"],
        json!([{"id":"open-choice","entry":{"target":retiring}}])
    );
    assert_eq!(choice["max"], 1);
    let links = get(&app, &owner, &format!("{base}/entries/{open}")).await["relations"].clone();
    assert_eq!(
        links,
        json!([{"kind":"references","target":secret,"releaseId":first,"revision":1,"name":"Concealed Example","language":"en"}])
    );
    assert_eq!(detail["name"], "Lanterna Blu");
    assert_eq!(
        request(
            &app,
            &outsider,
            Method::GET,
            &format!("{base}/search"),
            Value::Null
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );

    for id in [retiring, open] {
        sqlx::query("INSERT INTO grimoria.catalog_references(id,campaign_id,account_id,consumer,release_id,entry_id,revision)
            VALUES($1,$2,$3,'Scheda sintetica',$4,$5,1)")
            .bind(Uuid::new_v4()).bind(campaign).bind(recipient).bind(first).bind(id).execute(&db).await.unwrap();
    }
    blue["revision"] = json!(2);
    blue["visibility"] = json!("dm");
    blue["data"] = json!({});
    blue["relations"] = json!([]);
    let next = install(
        &app,
        &owner,
        pack(
            "fixture.mixed",
            "1.1.0",
            sources,
            vec![blue, hidden, rule("modern", "added", "New record")],
        ),
    )
    .await;
    let preview = get(
        &app,
        &owner,
        &format!("{base}/diff?releaseIds={next},{supplement}"),
    )
    .await;
    assert_eq!(preview["removed"], json!([retiring]));
    assert_eq!(preview["changed"], json!([open]));
    assert_eq!(preview["added"], json!(["rule.modern.added"]));
    assert_eq!(preview["affected"].as_array().unwrap().len(), 2);
    assert!(!preview["affected"].to_string().contains(legacy));
    let old = get(&app, &player, &format!("{base}/entries/{retiring}")).await;
    assert_eq!(old["releaseId"], json!(first));
    let stale = json!({"ruleset":"2024","releaseIds":[next],"expectedReleaseIds":[]});
    assert_eq!(
        request(&app, &owner, Method::PUT, &lock_url, stale).await.0,
        StatusCode::CONFLICT
    );
    assert_eq!(
        request(
            &app,
            &owner,
            Method::PUT,
            &lock_url,
            put_lock(vec![next, supplement])
        )
        .await
        .0,
        StatusCode::OK
    );
    drop(app);
    let fresh = grimoria_storage::pool(url.as_str()).unwrap();
    let app = grimoria_server::platform::router(fresh);
    let historic = format!("{base}/entries/{retiring}?releaseId={first}&revision=1");
    assert_eq!(
        get(&app, &player, &historic).await["name"],
        "Earlier record"
    );
    assert_eq!(get(&app, &owner, &historic).await["revision"], 1);
    assert_eq!(get(&app, &peer, &language_url).await["language"], "en");
    assert_eq!(
        request(&app, &peer, Method::GET, &historic, Value::Null)
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    for url in [
        format!("{base}/entries/{retiring}"),
        format!("{base}/entries/{open}?releaseId={first}"),
    ] {
        assert_eq!(
            request(&app, &player, Method::GET, &url, Value::Null)
                .await
                .0,
            StatusCode::NOT_FOUND
        );
    }
    assert_eq!(
        get(
            &app,
            &player,
            &format!("{base}/entries/{retiring}?revision=1")
        )
        .await["releaseId"],
        json!(first)
    );
    // Two open tabs confirm a preview of the same starting lock.
    let replacement_a =
        json!({"ruleset":"2024","releaseIds":[next],"expectedReleaseIds":[next,supplement]});
    let replacement_b =
        json!({"ruleset":"2024","releaseIds":[supplement],"expectedReleaseIds":[next,supplement]});
    let (a, b) = tokio::join!(
        request(&app, &owner, Method::PUT, &lock_url, replacement_a),
        request(&app, &owner, Method::PUT, &lock_url, replacement_b)
    );
    let mut statuses = [a.0, b.0];
    statuses.sort();
    assert_eq!(statuses, [StatusCode::OK, StatusCode::CONFLICT]);
    sqlx::query(
        "UPDATE grimoria.memberships SET revoked_at=now() WHERE campaign_id=$1 AND account_id=$2",
    )
    .bind(campaign)
    .bind(recipient)
    .execute(&db)
    .await
    .unwrap();
    assert_eq!(
        request(&app, &player, Method::GET, &historic, Value::Null)
            .await
            .0,
        StatusCode::NOT_FOUND
    );
}
