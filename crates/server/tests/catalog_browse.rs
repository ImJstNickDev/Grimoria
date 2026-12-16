#[path = "catalog_browse/manuals.rs"]
mod manuals;
#[path = "catalog_browse/operational.rs"]
mod operational;
#[path = "catalog_browse/physical_lookup.rs"]
mod physical_lookup;
#[path = "catalog_browse/variants.rs"]
mod variants;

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

async fn campaign_with_members(db: &PgPool, dm: Uuid, recipient: Uuid, other: Uuid) -> Uuid {
    let campaign = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO grimoria.campaigns(id,name,owner_id) VALUES($1,'Tavolo sintetico',$2)",
    )
    .bind(campaign)
    .bind(dm)
    .execute(db)
    .await
    .unwrap();
    for (account, role) in [(dm, "dm"), (recipient, "player"), (other, "player")] {
        sqlx::query(
            "INSERT INTO grimoria.memberships(campaign_id,account_id,role) VALUES($1,$2,$3)",
        )
        .bind(campaign)
        .bind(account)
        .bind(role)
        .execute(db)
        .await
        .unwrap();
    }
    campaign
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
async fn builder_catalog_searches_only_active_visible_options(db: PgPool) {
    let url = db.connect_options().to_url_lossy();
    grimoria_storage::migrate(url.as_str()).await.unwrap();
    let app = grimoria_server::platform::router(db.clone());
    let (dm, owner) = account(&db, "owner").await;
    let (recipient, player) = account(&db, "member").await;
    let (other, _) = account(&db, "member").await;
    let campaign = campaign_with_members(&db, dm, recipient, other).await;
    let base = format!("/api/v1/campaigns/{campaign}");
    let catalog = format!("{base}/builder/catalog");
    sqlx::query("INSERT INTO grimoria.campaign_modules(campaign_id,module_id,enabled) VALUES($1,'character-builder',true)")
        .bind(campaign)
        .execute(&db)
        .await
        .unwrap();
    let response = get(&app, &player, &catalog).await;
    assert_eq!(
        response,
        json!({"configured":false,"entries":[],"nextOffset":null})
    );

    let mut shield = rule("modern", "light", "Amber Shield");
    shield["kind"] = json!("item");
    shield["id"] = json!("item.modern.light");
    shield["translations"]["en"]["aliases"] = json!(["Wheel beacon"]);
    shield["translations"]["it"] =
        json!({"name":"Faro","description":"Esempio sintetico","aliases":[]});
    let mut hidden = shield.clone();
    hidden["id"] = json!("item.modern.vault");
    hidden["visibility"] = json!("dm");
    let mut old = shield.clone();
    old["id"] = json!("item.past.light");
    old["source"] = json!("past");
    let release = install(
        &app,
        &owner,
        pack(
            "synthetic.search",
            "1.0.0",
            vec![
                source("past", "2014", "phb"),
                source("modern", "2024", "phb"),
            ],
            vec![shield, hidden, old],
        ),
    )
    .await;
    let (status, lock) = request(
        &app,
        &owner,
        Method::PUT,
        &format!("{base}/catalog/lock"),
        json!({"ruleset":"2024","releaseIds":[release]}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{lock}");

    let query = format!("{catalog}?kind=item&q=wheel%20bea&limit=1");
    assert_eq!(
        get(&app, &player, &query).await,
        json!({"configured":true,"nextOffset":null,"entries":[{
            "reference":{"packId":"synthetic.search","packVersion":"1.0.0",
                         "entryId":"item.modern.light","revision":1},
            "kind":"item","name":"Faro","source":"modern","sourceName":"modern","edition":"2024","family":"phb"
        }]})
    );
    assert_eq!(get(&app, &owner, &query).await["nextOffset"], 1);
    let next = get(&app, &owner, &format!("{query}&offset=1")).await;
    assert_eq!(
        next["entries"][0]["reference"]["entryId"],
        "item.modern.vault"
    );
    assert_eq!(next["nextOffset"], Value::Null);
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn builder_catalog_groups_localized_species_before_pagination(db: PgPool) {
    grimoria_storage::migrate(db.connect_options().to_url_lossy().as_str())
        .await
        .unwrap();
    let app = grimoria_server::platform::router(db.clone());
    let (dm, owner) = account(&db, "owner").await;
    let (recipient, player) = account(&db, "member").await;
    let (other, _) = account(&db, "member").await;
    let campaign = campaign_with_members(&db, dm, recipient, other).await;
    sqlx::query("INSERT INTO grimoria.campaign_modules(campaign_id,module_id,enabled) VALUES($1,'character-builder',true)")
        .bind(campaign).execute(&db).await.unwrap();

    let book = |id, name, edition, family| {
        let mut book = source(id, edition, family);
        book["name"] = json!(name);
        book
    };
    let species = |source, slug, english, italian, visibility| {
        let mut entry = rule(source, slug, english);
        entry["id"] = json!(format!("species.{source}.{slug}"));
        entry["kind"] = json!("species");
        entry["visibility"] = json!(visibility);
        entry["translations"]["en"]["aliases"] = json!(["Silver beacon"]);
        entry["translations"]["it"] =
            json!({"name":italian,"description":"Esempio sintetico","aliases":[]});
        entry
    };
    let release = install(
        &app,
        &owner,
        pack(
            "synthetic.books",
            "1.0.0",
            vec![
                book("current", "Ultimo libro", "2024", "phb"),
                book("retired", "Primo libro", "2014", "phb"),
                book("zeta", "Àlbum", "2014", "appendix"),
                book("alpha", "Zodiaco", "2024", "zodiac"),
            ],
            vec![
                species("alpha", "early", "Oak", "Abete", "public"),
                species("zeta", "late", "Ivory", "Gesso", "public"),
                species("zeta", "early", "Grass", "Érba", "public"),
                species("current", "a", "Alpha", "Zaffiro", "public"),
                species("current", "b", "Beta", "Édera", "public"),
                species("current", "c", "Gamma", "Édera", "public"),
                species("current", "hidden", "Hidden", "Acero", "dm"),
                species("retired", "legacy", "Legacy", "Acacia", "public"),
            ],
        ),
    )
    .await;
    let base = format!("/api/v1/campaigns/{campaign}");
    let (status, lock) = request(
        &app,
        &owner,
        Method::PUT,
        &format!("{base}/catalog/lock"),
        json!({"ruleset":"2024","releaseIds":[release]}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{lock}");

    let query = format!("{base}/builder/catalog?kind=species&q=silver%20bea&limit=2");
    for (offset, next, expected) in [
        (0, json!(2), ["species.current.b", "species.current.c"]),
        (2, json!(4), ["species.current.a", "species.zeta.early"]),
        (4, Value::Null, ["species.zeta.late", "species.alpha.early"]),
    ] {
        let page = get(&app, &player, &format!("{query}&offset={offset}")).await;
        let ids = page["entries"]
            .as_array()
            .unwrap()
            .iter()
            .map(|entry| entry["reference"]["entryId"].as_str().unwrap())
            .collect::<Vec<_>>();
        assert_eq!(ids, expected);
        assert_eq!(page["nextOffset"], next);
    }

    let page = get(&app, &owner, &query).await;
    assert_eq!(
        page["entries"][0]["reference"]["entryId"],
        "species.current.hidden"
    );
    assert_eq!(page["entries"][0]["family"], "phb");

    sqlx::query(
        "INSERT INTO grimoria.catalog_language_preferences(account_id,language) VALUES($1,'en')",
    )
    .bind(recipient)
    .execute(&db)
    .await
    .unwrap();
    let page = get(&app, &player, &query).await;
    assert_eq!(
        page["entries"][0]["reference"]["entryId"],
        "species.current.a"
    );
    assert_eq!(page["entries"][0]["name"], "Alpha");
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
    let campaign = campaign_with_members(&db, dm, recipient, other).await;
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
    let detail = get(
        &app,
        &player,
        &format!("{base}/entries/{open}?includeLinks=true"),
    )
    .await;
    assert_eq!(detail["relations"], json!([]));
    assert_eq!(
        detail["links"],
        json!([{
            "target": retiring, "releaseId": first, "revision": 1, "name": "Earlier record",
            "packId": "fixture.mixed", "packVersion": "1.0.0"
        }])
    );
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
    let (status, error) = request(&app, &owner, Method::PUT, &lock_url, stale).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(error["error"]["code"], "catalog_lock_changed");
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
    let pinned_pack =
        format!("{base}/entries/{retiring}?packId=fixture.mixed&packVersion=1.0.0&revision=1");
    assert_eq!(
        get(&app, &player, &pinned_pack).await["releaseId"],
        json!(first)
    );
    assert_eq!(
        request(&app, &peer, Method::GET, &pinned_pack, Value::Null)
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    let wrong_pack_version =
        format!("{base}/entries/{retiring}?packId=fixture.mixed&packVersion=2.0.0&revision=1");
    assert_eq!(
        request(&app, &player, Method::GET, &wrong_pack_version, Value::Null)
            .await
            .0,
        StatusCode::NOT_FOUND
    );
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

fn illustrated_archive(mut pack: Value, files: &[(&str, Vec<u8>)]) -> Value {
    use base64::{Engine, engine::general_purpose::STANDARD};
    use sha2::{Digest, Sha256};
    use std::io::{Cursor, Write};
    use zip::{ZipWriter, write::SimpleFileOptions};
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    pack["manifest"]["assets"] = json!(
        files
            .iter()
            .map(|(path, bytes)| json!({
        "path":path,"sha256":format!("{:x}",Sha256::digest(bytes))}))
            .collect::<Vec<_>>()
    );
    for (name, field) in [("manifest.json", "manifest"), ("entries.json", "entries")] {
        zip.start_file(name, options).unwrap();
        zip.write_all(&serde_json::to_vec(&pack[field]).unwrap())
            .unwrap();
    }
    for (path, bytes) in files {
        zip.start_file(*path, options).unwrap();
        zip.write_all(bytes).unwrap();
    }
    json!({"archiveBase64":STANDARD.encode(zip.finish().unwrap().into_inner())})
}

fn image_bytes(format: image::ImageFormat, color: u8) -> Vec<u8> {
    let image = image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(
        2,
        2,
        image::Rgb([color, 32, 90]),
    ));
    let mut bytes = std::io::Cursor::new(Vec::new());
    image.write_to(&mut bytes, format).unwrap();
    bytes.into_inner()
}

fn thumbnail_bytes(color: u8) -> Vec<u8> {
    let image = image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(
        320,
        320,
        image::Rgb([color, 32, 90]),
    ));
    let mut bytes = std::io::Cursor::new(Vec::new());
    image
        .write_to(&mut bytes, image::ImageFormat::WebP)
        .unwrap();
    bytes.into_inner()
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn species_thumbnail_follows_campaign_release_revision_and_revelation(db: PgPool) {
    grimoria_storage::migrate(db.connect_options().to_url_lossy().as_str())
        .await
        .unwrap();
    let app = grimoria_server::platform::router(db.clone());
    let (dm, owner) = account(&db, "owner").await;
    let (recipient, player) = account(&db, "member").await;
    let (observer, peer) = account(&db, "member").await;
    let campaign = campaign_with_members(&db, dm, recipient, observer).await;
    let other_campaign = campaign_with_members(&db, dm, recipient, observer).await;
    sqlx::query("INSERT INTO grimoria.campaign_modules(campaign_id,module_id,enabled) VALUES($1,'character-builder',true)")
        .bind(campaign).execute(&db).await.unwrap();

    let sources = vec![source("ink", "2024", "phb"), source("past", "2014", "phb")];
    let species = |source, slug| {
        let mut entry = rule(source, slug, "Synthetic species");
        entry["id"] = json!(format!("species.{source}.{slug}"));
        entry["kind"] = json!("species");
        entry
    };
    let path = "assets/test.webp";
    let mut visible = species("ink", "visible");
    visible["thumbnail"] = json!(path);
    let mut restricted = species("ink", "restricted");
    restricted["thumbnail"] = json!(path);
    restricted["visibility"] = json!("dm");
    let mut historical = species("past", "visible");
    historical["thumbnail"] = json!(path);
    let missing = species("ink", "missing");
    let mut origin = rule("ink", "origin", "Restricted illustration");
    origin["visibility"] = json!("dm");
    origin["illustrations"] =
        json!([{"path":"assets/detail.png","alt":{"en":"Restricted detail"}}]);
    let mut derived = species("ink", "derived");
    derived["thumbnail"] = json!(path);
    derived["thumbnailSource"] = origin["id"].clone();
    let files = vec![
        (path, thumbnail_bytes(100)),
        (
            "assets/detail.png",
            image_bytes(image::ImageFormat::Png, 60),
        ),
    ];
    let release = install(
        &app,
        &owner,
        illustrated_archive(
            pack(
                "demo.species",
                "1.0.0",
                sources.clone(),
                vec![
                    visible.clone(),
                    restricted,
                    historical,
                    missing.clone(),
                    derived,
                    origin,
                ],
            ),
            &files,
        ),
    )
    .await;
    let base = format!("/api/v1/campaigns/{campaign}");
    let lock_url = format!("{base}/catalog/lock");
    let lock = |id| json!({"ruleset":"2024","releaseIds":[id]});
    assert_eq!(
        request(&app, &owner, Method::PUT, &lock_url, lock(release))
            .await
            .0,
        StatusCode::OK
    );
    let list_url = format!("{base}/builder/catalog?kind=species");
    let list = get(&app, &player, &list_url).await;
    let entries = list["entries"].as_array().unwrap();
    let exact = format!(
        "{base}/catalog/entries/species.ink.visible/thumbnail?releaseId={release}&revision=1"
    );
    assert_eq!(entries.len(), 3);
    assert!(entries[0].get("thumbnailUrl").is_none());
    assert!(entries[1].get("thumbnailUrl").is_none());
    assert_eq!(entries[2]["thumbnailUrl"], exact);
    assert!(!list.to_string().contains(path));
    assert_eq!(
        read_image(&app, &player, &exact, "image/webp").await,
        files[0].1
    );
    let restricted_url = exact.replace("species.ink.visible", "species.ink.restricted");
    let derived_url = exact.replace("species.ink.visible", "species.ink.derived");
    assert_eq!(
        read_image(&app, &owner, &derived_url, "image/webp").await,
        files[0].1
    );
    for denied in [
        restricted_url.clone(),
        derived_url.clone(),
        exact.replace("species.ink.visible", "species.past.visible"),
        exact.replace("species.ink.visible", "species.ink.missing"),
        exact.replace("revision=1", "revision=2"),
        exact.replace(&campaign.to_string(), &other_campaign.to_string()),
    ] {
        assert_eq!(
            request(&app, &player, Method::GET, &denied, Value::Null)
                .await
                .0,
            StatusCode::NOT_FOUND,
            "{denied}"
        );
    }

    let change_revelation = |method, entry| {
        let reveal =
            format!("{base}/catalog/entries/{entry}/revelations/{recipient}?releaseId={release}");
        app.clone().oneshot(
            Request::builder()
                .method(method)
                .uri(&reveal)
                .header(header::COOKIE, &owner)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from("{}"))
                .unwrap(),
        )
    };
    assert_eq!(
        change_revelation(Method::PUT, "species.ink.restricted")
            .await
            .unwrap()
            .status(),
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        read_image(&app, &player, &restricted_url, "image/webp").await,
        files[0].1
    );
    assert_eq!(
        request(&app, &peer, Method::GET, &restricted_url, Value::Null)
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        change_revelation(Method::DELETE, "species.ink.restricted")
            .await
            .unwrap()
            .status(),
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        request(&app, &player, Method::GET, &restricted_url, Value::Null)
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(get(&app, &player, &list_url).await, list);
    assert_eq!(
        change_revelation(Method::PUT, "rule.ink.origin")
            .await
            .unwrap()
            .status(),
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        get(&app, &player, &list_url).await["entries"][0]["thumbnailUrl"],
        derived_url
    );
    assert_eq!(
        read_image(&app, &player, &derived_url, "image/webp").await,
        files[0].1
    );
    assert_eq!(get(&app, &peer, &list_url).await, list);
    assert_eq!(
        change_revelation(Method::DELETE, "rule.ink.origin")
            .await
            .unwrap()
            .status(),
        StatusCode::NO_CONTENT
    );
    assert_eq!(get(&app, &player, &list_url).await, list);
    assert_eq!(
        request(&app, &player, Method::GET, &derived_url, Value::Null)
            .await
            .0,
        StatusCode::NOT_FOUND
    );

    let replacement = vec![(path, thumbnail_bytes(210))];
    let conflict = illustrated_archive(
        pack(
            "demo.species",
            "2.0.0",
            sources.clone(),
            vec![visible.clone()],
        ),
        &replacement,
    );
    assert_ne!(
        request(
            &app,
            &owner,
            Method::POST,
            "/api/v1/admin/catalog/install",
            conflict
        )
        .await
        .0,
        StatusCode::OK,
        "reusing the revision with new bytes at the same path must fail"
    );
    visible["revision"] = json!(2);
    let next = install(
        &app,
        &owner,
        illustrated_archive(
            pack("demo.species", "2.0.0", sources, vec![visible, missing]),
            &replacement,
        ),
    )
    .await;
    assert_eq!(
        request(&app, &owner, Method::PUT, &lock_url, lock(next))
            .await
            .0,
        StatusCode::OK
    );
    assert_eq!(
        request(&app, &player, Method::GET, &exact, Value::Null)
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    let next_url = exact
        .replace(&release.to_string(), &next.to_string())
        .replace("revision=1", "revision=2");
    assert_eq!(
        get(&app, &player, &list_url).await["entries"][1]["thumbnailUrl"],
        next_url
    );
    assert_eq!(
        read_image(&app, &player, &next_url, "image/webp").await,
        replacement[0].1
    );
}

async fn read_image(app: &Router, cookie: &str, url: &str, mime: &str) -> Vec<u8> {
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(url)
                .header(header::COOKIE, cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK, "{url}");
    assert_eq!(response.headers()[header::CONTENT_TYPE], mime);
    assert_eq!(
        response.headers()[header::CACHE_CONTROL],
        "private, no-store"
    );
    assert_eq!(
        response.headers()[header::X_CONTENT_TYPE_OPTIONS],
        "nosniff"
    );
    to_bytes(response.into_body(), 1024 * 1024)
        .await
        .unwrap()
        .to_vec()
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn illustrations_follow_exact_entry_and_revision_permissions(db: PgPool) {
    grimoria_storage::migrate(db.connect_options().to_url_lossy().as_str())
        .await
        .unwrap();
    let app = grimoria_server::platform::router(db.clone());
    let (dm, owner) = account(&db, "owner").await;
    let (recipient, player) = account(&db, "member").await;
    let (observer, peer) = account(&db, "member").await;
    let campaign = campaign_with_members(&db, dm, recipient, observer).await;
    let base = format!("/api/v1/campaigns/{campaign}/catalog");
    let sources = vec![source("ink", "2024", "phb"), source("past", "2014", "phb")];
    let mut card = rule("ink", "card", "Card");
    let mut hidden = rule("ink", "secret", "Hidden card");
    let mut legacy = rule("past", "legacy", "Legacy card");
    let files = vec![
        ("assets/card.png", image_bytes(image::ImageFormat::Png, 10)),
        (
            "assets/swatch.jpg",
            image_bytes(image::ImageFormat::Jpeg, 60),
        ),
        (
            "assets/tile.webp",
            image_bytes(image::ImageFormat::WebP, 100),
        ),
        (
            "assets/hidden.png",
            image_bytes(image::ImageFormat::Png, 160),
        ),
    ];
    card["illustrations"] = json!([
        {"path":files[0].0,"alt":{"en":"Blue grid","it":"Griglia blu"}},
        {"path":files[1].0,"alt":{"en":"A swatch"}},
        {"path":files[2].0,"alt":{"en":"A tile"}}
    ]);
    hidden["visibility"] = json!("dm");
    hidden["illustrations"] = json!([{"path":files[3].0,"alt":{"en":"Restricted grid"}}]);
    legacy["illustrations"] = hidden["illustrations"].clone();
    let archive = illustrated_archive(
        pack(
            "demo.cards",
            "1.0.0",
            sources.clone(),
            vec![card.clone(), hidden, legacy],
        ),
        &files,
    );
    let release = install(&app, &owner, archive).await;
    let lock = |id| json!({"ruleset":"2024","releaseIds":[id]});
    let lock_url = format!("{base}/lock");
    assert_eq!(
        request(&app, &owner, Method::PUT, &lock_url, lock(release))
            .await
            .0,
        StatusCode::OK
    );
    let detail_url = format!("{base}/entries/rule.ink.card");
    let detail = get(&app, &player, &detail_url).await;
    let illustrations = detail["illustrations"].as_array().unwrap();
    assert_eq!(illustrations.len(), 3);
    assert_eq!(illustrations[0]["alt"], "Griglia blu");
    assert_eq!(illustrations[1]["language"], "en");
    assert!(!detail.to_string().contains("hidden.png"));
    for (i, mime) in ["image/png", "image/jpeg", "image/webp"].iter().enumerate() {
        let url = illustrations[i]["url"].as_str().unwrap();
        assert_eq!(read_image(&app, &player, url, mime).await, files[i].1);
    }
    let exact = illustrations[0]["url"].as_str().unwrap();
    for invalid in [
        exact.replace("rule.ink.card", "rule.ink.secret"),
        exact.replace("rule.ink.card", "rule.past.legacy"),
        exact.replace("/illustrations/0", "/illustrations/3"),
        exact.replace("revision=1", "revision=2"),
    ] {
        assert_eq!(
            request(&app, &player, Method::GET, &invalid, Value::Null)
                .await
                .0,
            StatusCode::NOT_FOUND
        );
    }
    let private = exact.replace("rule.ink.card", "rule.ink.secret");
    assert_eq!(
        read_image(&app, &owner, &private, "image/png").await,
        files[3].1
    );
    let reveal =
        format!("{base}/entries/rule.ink.secret/revelations/{recipient}?releaseId={release}");
    let update_grant = |method: Method| {
        let req = Request::builder()
            .method(method)
            .uri(&reveal)
            .header(header::COOKIE, &owner)
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from("{}"))
            .unwrap();
        app.clone().oneshot(req)
    };
    assert_eq!(
        update_grant(Method::PUT).await.unwrap().status(),
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        read_image(&app, &player, &private, "image/png").await,
        files[3].1
    );
    let sync_url = format!("/api/v1/campaigns/{campaign}/sync");
    let before_player = get(&app, &player, &sync_url).await["sync"]["cursor"]
        .as_str()
        .unwrap()
        .to_owned();
    let before_peer = get(&app, &peer, &sync_url).await["sync"]["cursor"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(
        update_grant(Method::DELETE).await.unwrap().status(),
        StatusCode::NO_CONTENT
    );
    let recipient_events = get(&app, &player, &format!("{sync_url}?cursor={before_player}")).await;
    assert_eq!(recipient_events["sync"]["mode"], "replay");
    assert_eq!(
        recipient_events["sync"]["events"][0]["kind"],
        "catalog.concealed"
    );
    let peer_events = get(&app, &peer, &format!("{sync_url}?cursor={before_peer}")).await;
    assert_eq!(peer_events["sync"]["events"], json!([]));
    assert_eq!(peer_events["sync"]["cursor"], before_peer);
    assert_eq!(
        request(&app, &player, Method::GET, &private, Value::Null)
            .await
            .0,
        StatusCode::NOT_FOUND
    );

    sqlx::query("INSERT INTO grimoria.catalog_references(id,campaign_id,account_id,consumer,release_id,entry_id,revision)
        VALUES($1,$2,$3,'Scheda illustrata',$4,'rule.ink.card',1)")
        .bind(Uuid::new_v4()).bind(campaign).bind(recipient).bind(release).execute(&db).await.unwrap();
    card["revision"] = json!(2);
    card["illustrations"] = json!([{"path":files[0].0,"alt":{"en":"Revised grid"}}]);
    let replacement = vec![(files[0].0, image_bytes(image::ImageFormat::Png, 220))];
    let next = install(
        &app,
        &owner,
        illustrated_archive(
            pack("demo.cards", "2.0.0", sources, vec![card]),
            &replacement,
        ),
    )
    .await;
    assert_eq!(
        request(&app, &owner, Method::PUT, &lock_url, lock(next))
            .await
            .0,
        StatusCode::OK
    );
    let current = get(&app, &player, &detail_url).await;
    let updated_url = current["illustrations"][0]["url"].as_str().unwrap();
    assert_eq!(
        read_image(&app, &player, updated_url, "image/png").await,
        replacement[0].1
    );
    assert_eq!(
        read_image(&app, &player, exact, "image/png").await,
        files[0].1
    );
    assert_eq!(
        request(&app, &peer, Method::GET, exact, Value::Null)
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    sqlx::query(
        "UPDATE grimoria.memberships SET revoked_at=now() WHERE campaign_id=$1 AND account_id=$2",
    )
    .bind(campaign)
    .bind(recipient)
    .execute(&db)
    .await
    .unwrap();
    assert_eq!(
        request(&app, &player, Method::GET, exact, Value::Null)
            .await
            .0,
        StatusCode::NOT_FOUND
    );
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn historic_item_keeps_independent_fields_when_its_base_is_unavailable(db: PgPool) {
    grimoria_storage::migrate(db.connect_options().to_url_lossy().as_str())
        .await
        .unwrap();
    let app = grimoria_server::platform::router(db.clone());
    let (dm, owner) = account(&db, "owner").await;
    let (recipient, player) = account(&db, "member").await;
    let (peer, _) = account(&db, "member").await;
    let campaign = campaign_with_members(&db, dm, recipient, peer).await;

    let mut base = rule("glass", "case", "Glass case");
    base["kind"] = json!("item");
    base["id"] = json!("item.glass.case");
    let mut item = rule("glass", "casket", "Clockwork casket");
    item["kind"] = json!("magic-item");
    item["id"] = json!("magic-item.glass.casket");
    let charges = json!({"maximum":7,"recharge":"daily"});
    let link = json!({"target":base["id"]});
    item["data"] = json!({"base":link,"charges":charges,"rarity":"rare",
        "grants":[{"kind":"entry","entry":link,"quantity":3}]});
    let release = install(
        &app,
        &owner,
        pack(
            "fixture.glass",
            "1.0.0",
            vec![source("glass", "system", "glass")],
            vec![base, item],
        ),
    )
    .await;
    let catalog = format!("/api/v1/campaigns/{campaign}/catalog");
    let lock_url = format!("{catalog}/lock");
    let detail_url =
        format!("{catalog}/entries/magic-item.glass.casket?releaseId={release}&revision=1");
    assert_eq!(
        request(
            &app,
            &owner,
            Method::PUT,
            &lock_url,
            json!({"ruleset":"2024","releaseIds":[release]})
        )
        .await
        .0,
        StatusCode::OK
    );
    let active = get(&app, &player, &detail_url).await;
    assert_eq!(active["data"]["base"], link);
    assert_eq!(active["data"]["grants"][0]["quantity"], 3);

    sqlx::query("INSERT INTO grimoria.catalog_references(id,campaign_id,account_id,consumer,release_id,entry_id,revision)
        VALUES($1,$2,$3,'Scheda sintetica',$4,'magic-item.glass.casket',1)")
        .bind(Uuid::new_v4()).bind(campaign).bind(recipient).bind(release).execute(&db).await.unwrap();
    assert_eq!(
        request(
            &app,
            &owner,
            Method::PUT,
            &lock_url,
            json!({"ruleset":"2024","releaseIds":[]})
        )
        .await
        .0,
        StatusCode::OK
    );
    let historical = get(&app, &player, &detail_url).await;
    assert_eq!(
        historical["data"],
        json!({"charges":charges,"rarity":"rare","grants":[]})
    );
    assert!(!historical.to_string().contains("item.glass.case"));
}
