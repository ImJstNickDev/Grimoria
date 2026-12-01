use std::io::{Cursor, Write};

use axum::{
    Router,
    body::{Body, to_bytes},
    http::{Request, StatusCode, header},
};
use base64::{Engine, engine::general_purpose::STANDARD};
use grimoria_server::platform;
use grimoria_storage::{PgPool, migrate};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::ConnectOptions;
use tower::ServiceExt;
use uuid::Uuid;
use zip::{ZipWriter, write::SimpleFileOptions};

fn base() -> Value {
    serde_json::from_str(include_str!(
        "../../../contracts/compendium/fixtures/multisource.json"
    ))
    .unwrap()
}
fn supplement() -> Value {
    serde_json::from_str(include_str!(
        "../../../contracts/compendium/fixtures/supplement.json"
    ))
    .unwrap()
}

async fn actor(pool: &PgPool, role: &str) -> String {
    let id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO grimoria.accounts(id,username,name,role,password_hash)
                 VALUES($1,$2,$2,$2,'test hash')",
    )
    .bind(id)
    .bind(role)
    .execute(pool)
    .await
    .unwrap();
    let token = format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
    sqlx::query("INSERT INTO grimoria.sessions(token_hash,account_id,expires_at) VALUES($1,$2,now()+interval '1 hour')")
        .bind(Sha256::digest(&token).to_vec()).bind(id).execute(pool).await.unwrap();
    format!("__Host-grimoria_session={token}")
}

async fn setup(pool: &PgPool) -> (Router, String) {
    migrate(pool.connect_options().to_url_lossy().as_str())
        .await
        .unwrap();
    (platform::router(pool.clone()), actor(pool, "owner").await)
}

async fn call(app: &Router, cookie: &str, endpoint: &str, body: &Value) -> (StatusCode, Value) {
    let mut req = Request::builder()
        .uri(format!("/api/v1/admin/catalog/{endpoint}"))
        .header(header::COOKIE, cookie);
    let bytes = if body.is_null() {
        Body::empty()
    } else {
        req = req
            .method("POST")
            .header(header::CONTENT_TYPE, "application/json");
        Body::from(body.to_string())
    };
    let res = app.clone().oneshot(req.body(bytes).unwrap()).await.unwrap();
    assert_eq!(res.headers()[header::CACHE_CONTROL], "private, no-store");
    let status = res.status();
    let body = to_bytes(res.into_body(), 1024 * 1024).await.unwrap();
    (status, serde_json::from_slice(&body).unwrap())
}

async fn install(app: &Router, owner: &str, pack: &Value) -> Uuid {
    let (status, response) = call(app, owner, "install", pack).await;
    assert_eq!(status, StatusCode::OK, "{response}");
    serde_json::from_value(response["releaseId"].clone()).unwrap()
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn owner_preview_concurrent_retry_and_immutable_revisions(pool: PgPool) {
    let (app, owner) = setup(&pool).await;
    let pack = base();
    let admin = actor(&pool, "admin").await;
    for (endpoint, body) in [
        ("releases", Value::Null),
        ("validate", pack.clone()),
        ("install", pack.clone()),
    ] {
        assert_eq!(
            call(&app, &admin, endpoint, &body).await.0,
            StatusCode::FORBIDDEN
        );
    }
    let (_, preview) = call(&app, &owner, "validate", &pack).await;
    assert_eq!(preview["status"], "candidate", "{preview}");
    let (_, initial) = call(&app, &owner, "releases", &Value::Null).await;
    assert_eq!(initial["releases"], json!([]));
    let (first, second) = tokio::join!(install(&app, &owner, &pack), install(&app, &owner, &pack));
    assert_eq!(first, second);
    let mut changed = pack;
    changed["entries"][0]["translations"]["en"]["name"] = json!("Revised Prism Keeper");
    let (status, problem) = call(&app, &owner, "install", &changed).await;
    assert_eq!(status, StatusCode::CONFLICT, "{problem}");
    assert_eq!(problem["errors"][0]["file"], "manifest.json");
    changed["manifest"]["version"] = json!("1.1.0");
    let (status, problem) = call(&app, &owner, "install", &changed).await;
    assert_eq!(status, StatusCode::CONFLICT, "{problem}");
    assert_eq!(problem["errors"][0]["path"], "/entries/0/revision");
    changed["entries"][0]["revision"] = json!(2);
    let next = install(&app, &owner, &changed).await;
    assert_ne!(first, next);
    let versions:Vec<(i32,String)>=sqlx::query_as("SELECT e.revision,t.name FROM grimoria.catalog_entries e
       JOIN grimoria.catalog_translations t USING(release_id,entry_id) WHERE e.entry_id=$1 AND t.language='en'
       ORDER BY revision")
       .bind("class.glass2014.prism-keeper").fetch_all(&pool).await.unwrap();
    assert_eq!(
        versions,
        vec![
            (1, "Prism Keeper".into()),
            (2, "Revised Prism Keeper".into())
        ]
    );
    let campaign = Uuid::new_v4();
    sqlx::query("INSERT INTO grimoria.campaigns(id,name,owner_id) SELECT $1,'Test table',id FROM grimoria.accounts WHERE role='owner'")
        .bind(campaign).execute(&pool).await.unwrap();
    sqlx::query(
        "INSERT INTO grimoria.campaign_catalog_locks(campaign_id,ruleset) VALUES($1,'2024')",
    )
    .bind(campaign)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query("INSERT INTO grimoria.campaign_catalog_packs(campaign_id,pack_id,release_id) VALUES($1,'demo.almanac',$2)")
        .bind(campaign).bind(first).execute(&pool).await.unwrap();
    let (_, listing) = call(&app, &owner, "releases", &Value::Null).await;
    let rows = listing["releases"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0]["status"], "installed");
    assert_eq!(rows[1]["status"], "referenced");
    assert_eq!(rows[1]["campaignCount"], 1);
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn exact_dependencies_validate_paths_and_pin_cross_pack_references(pool: PgPool) {
    let (app, owner) = setup(&pool).await;
    let mut a = base();
    let mut b = supplement();
    let (_, missing) = call(&app, &owner, "validate", &b).await;
    assert_eq!(
        missing["errors"][0]["code"], "missing_dependency",
        "{missing}"
    );
    let a1 = install(&app, &owner, &a).await;
    let mut missing_target = b.clone();
    missing_target["entries"][0]["relations"][0]["target"] = json!("class.glass2024.missing");
    let (status, rejected) = call(&app, &owner, "install", &missing_target).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{rejected}");
    assert_eq!(rejected["errors"][0]["file"], "entries.json");
    let b1 = install(&app, &owner, &b).await;
    let (_, listing) = call(&app, &owner, "releases", &Value::Null).await;
    assert_eq!(listing["releases"][1]["referenceCount"], 1);
    assert_eq!(listing["releases"][1]["status"], "referenced");
    let target: Uuid = sqlx::query_scalar(
        "SELECT target_release_id FROM grimoria.catalog_relations WHERE release_id=$1",
    )
    .bind(b1)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(target, a1);
    a["manifest"]["version"] = json!("2.0.0");
    a["manifest"]["dependencies"] = json!([{"id":"demo.mirror","version":"1.0.0"}]);
    let (_, cycle) = call(&app, &owner, "validate", &a).await;
    assert_eq!(cycle["errors"][0]["code"], "dependency_cycle", "{cycle}");
    assert!(
        cycle["errors"][0]["message"]
            .as_str()
            .unwrap()
            .contains("demo.almanac@2.0.0 → demo.mirror@1.0.0 → demo.almanac@1.0.0")
    );
    a["manifest"]["dependencies"] = json!([]);
    a["entries"][1]["revision"] = json!(2);
    let a2 = install(&app, &owner, &a).await;
    b["manifest"]["version"] = json!("1.1.0");
    b["manifest"]["dependencies"][0]["version"] = json!("2.0.0");
    let (_, bound) = call(&app, &owner, "validate", &b).await;
    assert_eq!(bound["errors"][0]["code"], "revision_conflict", "{bound}");
    b["entries"][0]["revision"] = json!(2);
    let b2 = install(&app, &owner, &b).await;
    let target: Uuid = sqlx::query_scalar(
        "SELECT target_release_id FROM grimoria.catalog_relations WHERE release_id=$1",
    )
    .bind(b2)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(target, a2);
}

fn archive(pack: &Value, path: &str, content: &[u8]) -> Value {
    archive_members(pack, &[(path, content)])
}

fn archive_members(pack: &Value, assets: &[(&str, &[u8])]) -> Value {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    let manifest = serde_json::to_vec(&pack["manifest"]).unwrap();
    let entries = serde_json::to_vec(&pack["entries"]).unwrap();
    let json_files = [
        ("manifest.json", manifest.as_slice()),
        ("entries.json", entries.as_slice()),
    ];
    for (file, bytes) in json_files.into_iter().chain(assets.iter().copied()) {
        zip.start_file(file, options).unwrap();
        zip.write_all(bytes).unwrap();
    }
    json!({"archiveBase64":STANDARD.encode(zip.finish().unwrap().into_inner())})
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn verified_assets_and_sql_failure_rollback_the_entire_release(pool: PgPool) {
    let (app, owner) = setup(&pool).await;
    let mut a = base();
    install(&app, &owner, &a).await;
    let path = "assets/lantern.txt";
    let content = b"synthetic lantern notes";
    a["manifest"]["version"] = json!("1.1.0");
    a["manifest"]["assets"] =
        json!([{"path":path,"sha256":format!("{:x}",Sha256::digest(content))}]);
    for invalid in [&a, &archive(&a, path, b"damaged")] {
        let (status, errors) = call(&app, &owner, "install", invalid).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{errors}");
        assert_eq!(errors["errors"][0]["file"], path);
    }
    let good = archive(&a, path, content);
    // The final insertion fails after the release, revisions and translations were written.
    sqlx::query("ALTER TABLE grimoria.catalog_assets ADD CONSTRAINT forced_failure CHECK(false)")
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(
        call(&app, &owner, "install", &good).await.0,
        StatusCode::INTERNAL_SERVER_ERROR
    );
    let (_, listing) = call(&app, &owner, "releases", &Value::Null).await;
    assert_eq!(listing["releases"].as_array().unwrap().len(), 1);
    assert_eq!(listing["releases"][0]["entryCount"], 2);
    sqlx::query("ALTER TABLE grimoria.catalog_assets DROP CONSTRAINT forced_failure")
        .execute(&pool)
        .await
        .unwrap();
    let release = install(&app, &owner, &good).await;
    assert_eq!(install(&app, &owner, &good).await, release);
    let bytes: Vec<u8> = sqlx::query_scalar(
        "SELECT content FROM grimoria.catalog_assets WHERE release_id=$1 AND path=$2",
    )
    .bind(release)
    .bind(path)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(bytes, content);
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn token_asset_content_is_part_of_the_entry_revision(pool: PgPool) {
    let (app, owner) = setup(&pool).await;
    let path = "assets/moth.txt";
    let mut pack: Value = serde_json::from_str(include_str!(
        "../../../contracts/compendium/domains/lantern-atlas.fixture.json"
    ))
    .unwrap();
    let index = pack["entries"]
        .as_array()
        .unwrap()
        .iter()
        .position(|e| e["kind"] == "creature")
        .unwrap();
    pack["entries"][index]["data"]["vtt"]["tokenAsset"] = json!(path);
    let first = b"synthetic shape";
    pack["manifest"]["assets"] =
        json!([{"path":path,"sha256":format!("{:x}",Sha256::digest(first))}]);
    install(&app, &owner, &archive(&pack, path, first)).await;
    let second = b"synthetic variant";
    pack["manifest"]["version"] = json!("2.0.0");
    pack["manifest"]["assets"][0]["sha256"] = json!(format!("{:x}", Sha256::digest(second)));
    let (status, result) = call(&app, &owner, "install", &archive(&pack, path, second)).await;
    assert_eq!(status, StatusCode::CONFLICT, "{result}");
    assert_eq!(
        result["errors"][0]["path"],
        format!("/entries/{index}/revision")
    );
}

fn png(color: [u8; 3]) -> Vec<u8> {
    let image = image::RgbImage::from_pixel(2, 2, image::Rgb(color));
    let mut output = Cursor::new(Vec::new());
    image
        .write_to(&mut output, image::ImageFormat::Png)
        .unwrap();
    output.into_inner()
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn illustrations_are_validated_and_pinned_to_their_own_entry_revision(pool: PgPool) {
    let (app, owner) = setup(&pool).await;
    let mut pack = base();
    let map = "assets/map.png";
    let key = "assets/key.png";
    let overview = json!({"path":map,"alt":{"en":"Blue map","it":"Mappa blu"}});
    let solution = json!({"path":key,"alt":{"en":"Map key"}});
    pack["entries"][0]["illustrations"] = json!([overview]);
    pack["entries"][1]["illustrations"] = json!([overview, solution]);
    pack["entries"][1]["visibility"] = json!("dm");
    let blue = png([0, 0, 255]);
    let red = png([255, 0, 0]);
    let green = png([0, 255, 0]);
    let zip = |pack: &Value, key_bytes: &[u8]| {
        let assets = [(map, blue.as_slice()), (key, key_bytes)];
        let mut pack = pack.clone();
        pack["manifest"]["assets"] = json!(
            assets
                .iter()
                .map(|(path, bytes)| json!({
                    "path":path,"sha256":format!("{:x}",Sha256::digest(bytes))
                }))
                .collect::<Vec<_>>()
        );
        archive_members(&pack, &assets)
    };
    let (status, result) = call(&app, &owner, "install", &zip(&pack, &red[..8])).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{result}");
    assert_eq!(result["errors"][0]["code"], "invalid_illustration");
    assert_eq!(result["errors"][0]["file"], key);
    let (_, listing) = call(&app, &owner, "releases", &Value::Null).await;
    assert_eq!(listing["releases"], json!([]));
    let v1 = install(&app, &owner, &zip(&pack, &red)).await;
    assert_eq!(install(&app, &owner, &zip(&pack, &red)).await, v1);
    let (status, changed) = call(&app, &owner, "install", &zip(&pack, &green)).await;
    assert_eq!(status, StatusCode::CONFLICT, "{changed}");
    assert_eq!(changed["errors"][0]["code"], "release_conflict");
    pack["manifest"]["version"] = json!("1.1.0");
    let (status, changed) = call(&app, &owner, "install", &zip(&pack, &green)).await;
    assert_eq!(status, StatusCode::CONFLICT, "{changed}");
    assert_eq!(changed["errors"].as_array().unwrap().len(), 1);
    assert_eq!(changed["errors"][0]["path"], "/entries/1/revision");
    pack["entries"][1]["revision"] = json!(2);
    let v2 = install(&app, &owner, &zip(&pack, &green)).await;
    let versions: Vec<(Uuid, i32, String, Vec<u8>)> = sqlx::query_as(
        "SELECT e.release_id,e.revision,e.entry#>>'{illustrations,1,alt,en}',a.content
         FROM grimoria.catalog_entries e JOIN grimoria.catalog_assets a
           ON a.release_id=e.release_id AND a.path=e.entry#>>'{illustrations,1,path}'
         WHERE e.entry_id=$1 ORDER BY revision",
    )
    .bind(pack["entries"][1]["id"].as_str().unwrap())
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        versions,
        vec![
            (v1, 1, "Map key".into(), red),
            (v2, 2, "Map key".into(), green)
        ]
    );
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn decimal_prices_keep_v1_fingerprints_and_identical_archives_reuse_releases(pool: PgPool) {
    let (app, owner) = setup(&pool).await;
    let mut pack = base();
    let mut item = pack["entries"][1].clone();
    item["id"] = json!("item.glass2024.shard");
    item["kind"] = json!("item");
    item["data"] = json!({"weightLb":1000.0, "cost":{"amount":0.2,"currency":{"target":"currency.glass2024.gold"}}});
    let mut coin = item.clone();
    coin["id"] = json!("currency.glass2024.gold");
    coin["kind"] = json!("currency");
    coin["data"] = json!({"symbol":"gp"});
    pack["entries"].as_array_mut().unwrap().extend([item, coin]);
    let first = install(&app, &owner, &pack).await;
    let legacy: (String, String) = sqlx::query_as(
        "SELECT r.digest,e.fingerprint FROM grimoria.catalog_releases r
         JOIN grimoria.catalog_entries e ON e.release_id=r.id
         WHERE r.id=$1 AND e.entry_id='item.glass2024.shard'",
    )
    .bind(first)
    .fetch_one(&pool)
    .await
    .unwrap();

    let alternate = pack
        .to_string()
        .replace("\"amount\":0.2", "\"amount\":2.00e-1")
        .replace("\"weightLb\":1000.0", "\"weightLb\":1.00e+3");
    let mut alternate: Value = serde_json::from_str(&alternate).unwrap();
    assert_eq!(
        install(&app, &owner, &archive_members(&alternate, &[])).await,
        first
    );
    let unchanged: (String, String) = sqlx::query_as(
        "SELECT r.digest,e.fingerprint FROM grimoria.catalog_releases r
         JOIN grimoria.catalog_entries e ON e.release_id=r.id
         WHERE r.id=$1 AND e.entry_id='item.glass2024.shard'",
    )
    .bind(first)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(unchanged, legacy);

    alternate["manifest"]["version"] = json!("1.1.0");
    let second = install(&app, &owner, &alternate).await;
    let stable: String = sqlx::query_scalar(
        "SELECT fingerprint FROM grimoria.catalog_entries WHERE release_id=$1 AND entry_id='item.glass2024.shard'",
    ).bind(second).fetch_one(&pool).await.unwrap();
    assert_eq!(stable, legacy.1);

    alternate["manifest"]["version"] = json!("1.2.0");
    alternate["entries"][2]["data"]["cost"]["amount"] =
        serde_json::from_str("80000000000000.01").unwrap();
    let (status, result) = call(&app, &owner, "install", &alternate).await;
    assert_eq!(status, StatusCode::CONFLICT, "{result}");
    assert_eq!(result["errors"][0]["code"], "revision_conflict");
    alternate["entries"][2]["revision"] = json!(2);
    let corrected = install(&app, &owner, &alternate).await;
    assert_eq!(
        install(&app, &owner, &archive_members(&alternate, &[])).await,
        corrected
    );
    let precise: String = sqlx::query_scalar(
        "SELECT entry#>>'{data,cost,amount}' FROM grimoria.catalog_entries WHERE release_id=$1 AND entry_id='item.glass2024.shard'",
    ).bind(corrected).fetch_one(&pool).await.unwrap();
    assert_eq!(precise, "80000000000000.01");
}
