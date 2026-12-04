use std::path::Path;

use axum::{
    Router,
    body::{Body, to_bytes},
    http::{Request, StatusCode, header},
};
use grimoria_protocol::ReleaseInfo;
use grimoria_server::{application::StatusService, http::router};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{ConnectOptions, PgPool};
use tower::ServiceExt;
use uuid::Uuid;

struct Client {
    account: Uuid,
    cookie: String,
    app: Router,
}

impl Client {
    async fn new(app: &Router, db: &PgPool, role: &str) -> Self {
        let account = Uuid::new_v4();
        sqlx::query("INSERT INTO grimoria.accounts(id,username,name,role,password_hash) VALUES ($1,$2,'Fixture',$3,'unused')")
            .bind(account).bind(account.to_string()).bind(role).execute(db).await.unwrap();
        let token = format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
        sqlx::query("INSERT INTO grimoria.sessions(token_hash,account_id,expires_at) VALUES ($1,$2,now()+interval '1 day')")
            .bind(Sha256::digest(&token).to_vec()).bind(account).execute(db).await.unwrap();
        Self {
            account,
            cookie: format!("__Host-grimoria_session={token}"),
            app: app.clone(),
        }
    }

    async fn call(&self, method: &str, path: &str, data: Value) -> (StatusCode, Value) {
        let builder = Request::builder()
            .method(method)
            .uri(path)
            .header(header::COOKIE, &self.cookie)
            .header(header::CONTENT_TYPE, "application/json");
        let body = if data.is_null() {
            Body::empty()
        } else {
            Body::from(data.to_string())
        };
        let response = self
            .app
            .clone()
            .oneshot(builder.body(body).unwrap())
            .await
            .unwrap();
        let status = response.status();
        assert_eq!(
            response.headers().get(header::CACHE_CONTROL).unwrap(),
            "private, no-store"
        );
        let bytes = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
        (
            status,
            if bytes.is_empty() {
                Value::Null
            } else {
                serde_json::from_slice(&bytes).unwrap()
            },
        )
    }

    async fn expect(&self, method: &str, path: &str, input: Value, expected: StatusCode) -> Value {
        let (status, result) = self.call(method, path, input).await;
        assert_eq!(status, expected, "{method} {path}: {result}");
        result
    }

    async fn campaign(&self) -> (Uuid, String) {
        let response = self
            .expect(
                "POST",
                "/api/v1/campaigns",
                json!({"name":"Glass Table"}),
                StatusCode::CREATED,
            )
            .await;
        let id = response["id"].as_str().unwrap();
        (
            id.parse().unwrap(),
            format!("/api/v1/campaigns/{id}/catalog"),
        )
    }
}

async fn app(db: &PgPool) -> Router {
    grimoria_storage::migrate(db.connect_options().to_url_lossy().as_str())
        .await
        .unwrap();
    router(
        StatusService::new(ReleaseInfo {
            version: "test".into(),
            revision: "fixture".into(),
        }),
        db.clone(),
        Path::new("."),
    )
}

async fn membership(db: &PgPool, campaign: Uuid, account: Uuid, role: &str) {
    sqlx::query("INSERT INTO grimoria.memberships(campaign_id,account_id,role) VALUES($1,$2,$3)")
        .bind(campaign)
        .bind(account)
        .bind(role)
        .execute(db)
        .await
        .unwrap();
}

fn entry(kind: &str, slug: &str, visibility: &str, data: Value) -> Value {
    json!({"id":format!("{kind}.quartz.{slug}"),"kind":kind,"source":"quartz","revision":1,"visibility":visibility,
        "translations":{"en":{"name":slug,"description":"Synthetic example."}},"relations":[],"data":data})
}

fn publication(drafts: &[&Value], scope: &str) -> Value {
    let drafts: Vec<_> = drafts
        .iter()
        .map(|d| json!({"id":d["id"],"version":d["version"]}))
        .collect();
    json!({"drafts":drafts,"scope":scope,"manifest":{"id":"fixture.quartz","version":"1.0.0","name":"Quartz notes",
        "schemaVersion":1,"sources":[{"id":"quartz","name":"Quartz","edition":"system","family":"quartz"}],"languages":["en"],"dependencies":[]}})
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn official_namespace_requires_owner_import_and_preserves_retired_homebrew(db: PgPool) {
    let app = app(&db).await;
    let owner = Client::new(&app, &db, "owner").await;
    let (campaign, base) = owner.campaign().await;
    let authored = entry("item", "ledger", "public", json!({}));
    let draft = owner
        .expect(
            "POST",
            &format!("{base}/drafts"),
            json!({"entry":authored}),
            StatusCode::CREATED,
        )
        .await;
    assert!(draft["id"].is_string());
    for scope in ["instance", "campaign"] {
        let mut request = publication(&[&draft], scope);
        request["manifest"]["id"] = json!("official.synthetic-fixture");
        let reviewed = owner
            .expect(
                "POST",
                &format!("{base}/review"),
                request.clone(),
                StatusCode::OK,
            )
            .await;
        assert_eq!(reviewed["valid"], false, "{reviewed}");
        assert_eq!(reviewed["diagnostics"][0]["path"], "/manifest/id");
        let (status, _) = owner
            .call("POST", &format!("{base}/publish"), request)
            .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
    }

    let mut import = publication(&[&draft], "instance");
    import["manifest"]["id"] = json!("official.synthetic-fixture");
    let accepted = owner
        .expect(
            "POST",
            "/api/v1/admin/catalog/install",
            json!({"manifest":import["manifest"],"entries":[draft["entry"]]}),
            StatusCode::OK,
        )
        .await;
    let id: Uuid = serde_json::from_value(accepted["releaseId"].clone()).unwrap();
    let lock = format!("{base}/lock");
    let selection = json!({"ruleset":"2024","releaseIds":[id]});
    owner
        .expect("PUT", &lock, selection.clone(), StatusCode::OK)
        .await;

    // Fixture for an immutable Homebrew publication from before the namespace
    // policy. Keep its existing selection and rows available for consultation.
    sqlx::query("UPDATE grimoria.catalog_releases SET homebrew=true WHERE id=$1")
        .bind(id)
        .execute(&db)
        .await
        .unwrap();
    let before = owner
        .expect("GET", &lock, Value::Null, StatusCode::OK)
        .await;
    assert_eq!(before["releaseIds"], json!([id]));
    let release = before["available"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == json!(id))
        .unwrap();
    assert_eq!(release["selectable"], false);
    owner
        .expect("PUT", &lock, selection.clone(), StatusCode::CONFLICT)
        .await;
    owner
        .expect(
            "PUT",
            &lock,
            json!({"ruleset":"2024","releaseIds":[],"expectedReleaseIds":[id]}),
            StatusCode::OK,
        )
        .await;
    owner
        .expect("PUT", &lock, selection, StatusCode::CONFLICT)
        .await;
    let stored: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT FROM grimoria.catalog_entries WHERE release_id=$1) AND
         EXISTS(SELECT FROM grimoria.memberships WHERE campaign_id=$2 AND role='dm')",
    )
    .bind(id)
    .bind(campaign)
    .fetch_one(&db)
    .await
    .unwrap();
    assert!(stored);
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn official_origin_collision_suspends_only_affected_campaign_mechanics(db: PgPool) {
    let app = app(&db).await;
    let owner = Client::new(&app, &db, "owner").await;
    let player = Client::new(&app, &db, "member").await;
    let (campaign, catalog) = owner.campaign().await;
    membership(&db, campaign, player.account, "player").await;
    let (_, healthy_catalog) = owner.campaign().await;
    let healthy_game = healthy_catalog.trim_end_matches("/catalog");
    let game = catalog.trim_end_matches("/catalog");
    let feature = "spell.phb-2024.n-1-shield";
    let origin = json!({"id":feature,"kind":"spell","source":"phb-2024","revision":4,
        "visibility":"public","translations":{"en":{"name":"Fixture ward","description":"Synthetic example."}},
        "relations":[],"data":{"level":1,"school":"abjuration","castingTime":{"amount":1,"unit":"action"},
        "range":{"kind":"self"},"components":{"verbal":true},"duration":{"kind":"instantaneous"},"concentration":false}});
    let manifest = json!({"id":"official.phb-2024","version":"1.4.0","name":"Rules fixture","schemaVersion":1,
        "sources":[{"id":"phb-2024","name":"Synthetic handbook","edition":"2024","family":"phb"}],
        "languages":["en"],"dependencies":[]});
    let imported = owner
        .expect(
            "POST",
            "/api/v1/admin/catalog/install",
            json!({"manifest":manifest,"entries":[origin]}),
            StatusCode::OK,
        )
        .await;
    let trusted: Uuid = serde_json::from_value(imported["releaseId"].clone()).unwrap();

    // Historical Homebrew with the same serialized reference as the trusted
    // import. The campaign-scoped release and its provenance remain distinct.
    let pack = Uuid::new_v4();
    let release = Uuid::new_v4();
    sqlx::query("INSERT INTO grimoria.catalog_packs(id,pack_id,campaign_id) VALUES ($1,'official.phb-2024',$2)")
        .bind(pack).bind(campaign).execute(&db).await.unwrap();
    sqlx::query("INSERT INTO grimoria.catalog_releases(id,pack_key,pack_id,version,name,campaign_id,manifest,digest,homebrew)
                 VALUES ($1,$2,'official.phb-2024','1.4.0','Homebrew fixture',$3,$4,repeat('0',64),true)")
        .bind(release).bind(pack).bind(campaign).bind(&manifest).execute(&db).await.unwrap();
    sqlx::query(
        "INSERT INTO grimoria.catalog_sources(release_id,source_id,name,edition,family)
                 VALUES ($1,'phb-2024','Homebrew fixture','2024','phb')",
    )
    .bind(release)
    .execute(&db)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO grimoria.catalog_revisions(pack_key,entry_id,revision,fingerprint)
                 VALUES ($1,$2,4,'homebrew-fixture')",
    )
    .bind(pack)
    .bind(feature)
    .execute(&db)
    .await
    .unwrap();
    sqlx::query("INSERT INTO grimoria.catalog_entries(release_id,pack_key,entry_id,source_id,kind,revision,fingerprint,visibility,entry)
                 VALUES ($1,$2,$3,'phb-2024','spell',4,'homebrew-fixture','public',$4)")
        .bind(release).bind(pack).bind(feature).bind(&origin).execute(&db).await.unwrap();
    sqlx::query("INSERT INTO grimoria.catalog_translations(release_id,entry_id,language,name,description,aliases)
                 VALUES ($1,$2,'en','Homebrew fixture','Synthetic example.','{}')")
        .bind(release).bind(feature).execute(&db).await.unwrap();
    sqlx::query(
        "INSERT INTO grimoria.campaign_catalog_locks(campaign_id,ruleset) VALUES ($1,'2024')",
    )
    .bind(campaign)
    .execute(&db)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO grimoria.campaign_catalog_packs(campaign_id,pack_id,release_id)
                 VALUES ($1,'official.phb-2024',$2)",
    )
    .bind(campaign)
    .bind(release)
    .execute(&db)
    .await
    .unwrap();
    let character = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO grimoria.characters(id,campaign_id,account_id,name,status)
                 VALUES ($1,$2,$3,'Witness','active')",
    )
    .bind(character)
    .bind(campaign)
    .bind(player.account)
    .execute(&db)
    .await
    .unwrap();
    let reference =
        json!({"packId":"official.phb-2024","packVersion":"1.4.0","entryId":feature,"revision":4});
    let state = json!({"hitPoints":{"current":10,"maximum":10,"temporary":0},"effects":[
        {"id":Uuid::new_v4(),"reference":reference,"operational":true,"concentration":false,"declaredModifiers":[]}
    ]});
    sqlx::query("INSERT INTO grimoria.character_sheets(character_id,campaign_id,account_id,mode,revision,build,state)
                 VALUES ($1,$2,$3,'transcription',1,'{}',$4)")
        .bind(character).bind(campaign).bind(player.account).bind(&state).execute(&db).await.unwrap();
    sqlx::query("INSERT INTO grimoria.catalog_references(id,campaign_id,account_id,character_id,consumer,release_id,entry_id,revision)
                 VALUES ($1,$2,$3,$4,'fixture',$5,$6,4)")
        .bind(Uuid::new_v4()).bind(campaign).bind(player.account).bind(character).bind(release)
        .bind(feature).execute(&db).await.unwrap();
    let runtime = format!("{game}/characters/{character}/runtime");
    let sheet = format!("{game}/characters/{character}/sheet");
    let lock = format!("{catalog}/lock");
    owner
        .expect(
            "GET",
            &format!("{healthy_game}/combat"),
            Value::Null,
            StatusCode::OK,
        )
        .await;
    let denied = player
        .expect("GET", &runtime, Value::Null, StatusCode::CONFLICT)
        .await;
    assert_eq!(denied["error"]["code"], "catalog_provenance_conflict");
    assert!(!denied.to_string().contains(&release.to_string()));
    assert!(!denied.to_string().contains(feature));
    let raw = player
        .expect("GET", &sheet, Value::Null, StatusCode::OK)
        .await;
    assert_eq!(raw["mechanicsSuspended"], true);
    assert_eq!(raw["runtimeStatistics"]["values"], json!({}));
    let status = owner
        .expect("GET", &lock, Value::Null, StatusCode::OK)
        .await;
    let conflicts = status["mechanicsConflicts"].as_array().unwrap();
    assert!(
        conflicts
            .iter()
            .any(|row| row["kind"] == "selected" && row["releaseId"] == json!(release))
    );
    assert!(conflicts.iter().any(|row| row["kind"] == "sheet"
        && row["characterId"] == json!(character)
        && row["characterName"] == "Witness"));
    let public_lock = player
        .expect("GET", &lock, Value::Null, StatusCode::OK)
        .await;
    assert!(public_lock.get("mechanicsConflicts").is_none());
    let combat = format!("{game}/combat");
    let consultation = owner
        .expect("GET", &combat, Value::Null, StatusCode::OK)
        .await;
    assert_eq!(consultation["mechanicsSuspended"], true);
    assert!(consultation["concluded"].is_array());
    player
        .expect("GET", &combat, Value::Null, StatusCode::CONFLICT)
        .await;

    owner
        .expect(
            "PUT",
            &lock,
            json!({"ruleset":"2024","releaseIds":[trusted],"expectedReleaseIds":[release]}),
            StatusCode::OK,
        )
        .await;
    player
        .expect("GET", &runtime, Value::Null, StatusCode::CONFLICT)
        .await;
    let archive = format!("{game}/characters/{character}/archive");
    player
        .expect("POST", &archive, json!({}), StatusCode::CONFLICT)
        .await;
    owner
        .expect("POST", &archive, json!({}), StatusCode::OK)
        .await;
    let restored = owner
        .expect("GET", &combat, Value::Null, StatusCode::OK)
        .await;
    assert!(restored.get("mechanicsSuspended").is_none());
    let history = player
        .expect("GET", &sheet, Value::Null, StatusCode::OK)
        .await;
    assert_eq!(history["status"], "archived");
    assert_eq!(history["state"]["effects"][0]["reference"], reference);
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn publishing_cannot_change_the_provenance_of_an_imported_release(db: PgPool) {
    let app = app(&db).await;
    let owner = Client::new(&app, &db, "owner").await;
    let (_, base) = owner.campaign().await;
    let authored = entry(
        "background",
        "weaver",
        "public",
        json!({
            "guidedCompatibility":"2024",
            "originAbilityIncreases":"none"
        }),
    );
    let draft = owner
        .expect(
            "POST",
            &format!("{base}/drafts"),
            json!({"entry":authored}),
            StatusCode::CREATED,
        )
        .await;
    let publish = publication(&[&draft], "instance");
    let package = owner
        .expect(
            "POST",
            "/api/v1/admin/catalog/install",
            json!({
                "manifest":publish["manifest"], "entries":[draft["entry"]]
            }),
            StatusCode::OK,
        )
        .await;
    let review = owner
        .expect(
            "POST",
            &format!("{base}/review"),
            publish.clone(),
            StatusCode::OK,
        )
        .await;
    assert_eq!(review["valid"], false);
    assert_eq!(review["diagnostics"][0]["path"], "/manifest/version");
    owner
        .expect(
            "POST",
            &format!("{base}/publish"),
            publish,
            StatusCode::CONFLICT,
        )
        .await;
    let release: Uuid = serde_json::from_value(package["releaseId"].clone()).unwrap();
    let provenance: bool =
        sqlx::query_scalar("SELECT homebrew FROM grimoria.catalog_releases WHERE id=$1")
            .bind(release)
            .fetch_one(&db)
            .await
            .unwrap();
    assert!(!provenance);
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn concurrent_draft_edits_have_one_winner_and_reopen_with_exact_content(db: PgPool) {
    let app = app(&db).await;
    let dm = Client::new(&app, &db, "member").await;
    let co_dm = Client::new(&app, &db, "member").await;
    let outsider = Client::new(&app, &db, "owner").await;
    let (campaign, base) = dm.campaign().await;
    membership(&db, campaign, co_dm.account, "dm").await;
    let (_, other_base) = outsider.campaign().await;
    dm.expect(
        "POST",
        &format!("{base}/drafts"),
        json!({"entry":{"note":"bad\0text"}}),
        StatusCode::BAD_REQUEST,
    )
    .await;
    let incomplete = json!({"kind":"table","id":"table.quartz.sky"});
    let draft = dm
        .expect(
            "POST",
            &format!("{base}/drafts"),
            json!({"entry":incomplete}),
            StatusCode::CREATED,
        )
        .await;
    let id = draft["id"].as_str().unwrap();
    let row = format!("{base}/drafts/{id}");
    let opened = co_dm.expect("GET", &row, Value::Null, StatusCode::OK).await;
    assert_eq!(opened, draft);
    outsider
        .expect("GET", &row, Value::Null, StatusCode::NOT_FOUND)
        .await;
    outsider
        .expect(
            "GET",
            &format!("{other_base}/drafts/{id}"),
            Value::Null,
            StatusCode::NOT_FOUND,
        )
        .await;
    let review = dm
        .expect(
            "POST",
            &format!("{base}/review"),
            publication(&[&draft], "campaign"),
            StatusCode::OK,
        )
        .await;
    assert_eq!(review["valid"], false);
    assert!(!review["diagnostics"].as_array().unwrap().is_empty());
    let make_edit = |title: &str| json!({"version":1,"entry":{"id":"table.quartz.sky","kind":"table","title":title}});
    let (a, b) = tokio::join!(
        dm.call("PUT", &row, make_edit("A")),
        co_dm.call("PUT", &row, make_edit("B"))
    );
    assert!([a.0, b.0].contains(&StatusCode::CONFLICT));
    let winner = if a.0 == StatusCode::OK {
        a.1
    } else {
        assert_eq!(b.0, StatusCode::OK);
        b.1
    };
    assert_eq!(
        co_dm.expect("GET", &row, Value::Null, StatusCode::OK).await,
        winner
    );
    assert_eq!(winner["version"], 2);
    let copy = dm
        .expect(
            "POST",
            &format!("{row}/duplicate"),
            json!({"version":2,"entryId":"table.quartz.sky-copy","source":"quartz"}),
            StatusCode::CREATED,
        )
        .await;
    assert_ne!(copy["id"], winner["id"]);
    assert_eq!(copy["provenance"]["draftId"], winner["id"]);
    assert_eq!(copy["entry"]["title"], winner["entry"]["title"]);
    assert_eq!(
        dm.expect("GET", &row, Value::Null, StatusCode::OK).await,
        winner
    );
    dm.expect(
        "DELETE",
        &format!("{row}?version=1"),
        Value::Null,
        StatusCode::CONFLICT,
    )
    .await;
    dm.expect(
        "DELETE",
        &format!("{row}?version=2"),
        Value::Null,
        StatusCode::NO_CONTENT,
    )
    .await;
    dm.expect("GET", &row, Value::Null, StatusCode::NOT_FOUND)
        .await;
    sqlx::query("INSERT INTO grimoria.campaign_modules(campaign_id,module_id,enabled) VALUES($1,'compendium',false)")
        .bind(campaign).execute(&db).await.unwrap();
    dm.expect(
        "GET",
        &format!("{base}/drafts"),
        Value::Null,
        StatusCode::NOT_FOUND,
    )
    .await;
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn grouped_publication_preserves_history_and_reveal_is_per_recipient_and_membership(
    db: PgPool,
) {
    let app = app(&db).await;
    let dm = Client::new(&app, &db, "member").await;
    let player = Client::new(&app, &db, "member").await;
    let peer = Client::new(&app, &db, "member").await;
    let outsider = Client::new(&app, &db, "owner").await;
    let (campaign, base) = dm.campaign().await;
    let (_, other_base) = outsider.campaign().await;
    membership(&db, campaign, player.account, "player").await;
    membership(&db, campaign, peer.account, "player").await;
    let secret = entry(
        "table",
        "sky-map",
        "dm",
        json!({"columns":["Sky"],"rows":[{"cells":["Blue"]}]}),
    );
    let mut rule = entry("rule", "sky-rule", "public", json!({}));
    rule["relations"] = json!([{"kind":"references","target":secret["id"]}]);
    let create = format!("{base}/drafts");
    player
        .expect(
            "POST",
            &create,
            json!({"entry":secret}),
            StatusCode::FORBIDDEN,
        )
        .await;
    let table = dm
        .expect(
            "POST",
            &create,
            json!({"entry":secret}),
            StatusCode::CREATED,
        )
        .await;
    let rule_draft = dm
        .expect("POST", &create, json!({"entry":rule}), StatusCode::CREATED)
        .await;
    let review = format!("{base}/review");
    let publish = format!("{base}/publish");
    player
        .expect("GET", &create, Value::Null, StatusCode::FORBIDDEN)
        .await;
    dm.expect(
        "POST",
        &publish,
        publication(&[&table], "instance"),
        StatusCode::FORBIDDEN,
    )
    .await;
    let broken = publication(&[&rule_draft], "campaign");
    let invalid = dm
        .expect("POST", &review, broken.clone(), StatusCode::OK)
        .await;
    assert_eq!(invalid["valid"], false);
    assert!(
        invalid["diagnostics"]
            .to_string()
            .contains("unresolved_reference")
    );
    dm.expect("POST", &publish, broken, StatusCode::BAD_REQUEST)
        .await;
    let pack = publication(&[&table, &rule_draft], "campaign");
    assert_eq!(
        dm.expect("POST", &review, pack.clone(), StatusCode::OK)
            .await["valid"],
        true
    );
    let result = dm
        .expect("POST", &publish, pack.clone(), StatusCode::OK)
        .await;
    assert_eq!(
        dm.expect("POST", &publish, pack, StatusCode::OK).await,
        result
    );
    let release = result["releaseId"].as_str().unwrap();
    let row = format!("{create}/{}", table["id"].as_str().unwrap());
    dm.expect(
        "PUT",
        &row,
        json!({"version":1,"entry":secret}),
        StatusCode::CONFLICT,
    )
    .await;
    let lock = json!({"ruleset":"2024","releaseIds":[release]});
    outsider
        .expect(
            "PUT",
            &format!("{other_base}/lock"),
            lock.clone(),
            StatusCode::BAD_REQUEST,
        )
        .await;
    dm.expect("PUT", &format!("{base}/lock"), lock, StatusCode::OK)
        .await;
    let detail = format!("{base}/entries/table.quartz.sky-map");
    let pinned = format!("{detail}?releaseId={release}&revision=1");
    let search = format!("{base}/search?q=sky-map");
    let rule_page = format!("{base}/entries/rule.quartz.sky-rule");
    let excludes = |v: &Value| assert!(!v.to_string().contains("table.quartz.sky-map"), "{v}");
    excludes(
        &player
            .expect("GET", &search, Value::Null, StatusCode::OK)
            .await,
    );
    excludes(
        &player
            .expect("GET", &rule_page, Value::Null, StatusCode::OK)
            .await,
    );
    player
        .expect("GET", &pinned, Value::Null, StatusCode::NOT_FOUND)
        .await;
    let grant = format!(
        "{detail}/revelations/{}?releaseId={release}",
        player.account
    );
    player
        .expect("PUT", &grant, json!({}), StatusCode::FORBIDDEN)
        .await;
    for _ in 0..2 {
        dm.expect("PUT", &grant, json!({}), StatusCode::NO_CONTENT)
            .await;
    }
    let recipients = format!("{detail}/revelations?releaseId={release}");
    assert_eq!(
        dm.expect("GET", &recipients, Value::Null, StatusCode::OK)
            .await["accountIds"],
        json!([player.account])
    );
    player
        .expect("GET", &recipients, Value::Null, StatusCode::FORBIDDEN)
        .await;
    let count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM grimoria.audit_entries WHERE campaign_id=$1 AND action='catalog.revealed'",
    )
    .bind(campaign)
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(count, 1);
    player
        .expect("GET", &pinned, Value::Null, StatusCode::OK)
        .await;
    assert!(
        player
            .expect("GET", &search, Value::Null, StatusCode::OK)
            .await
            .to_string()
            .contains("table.quartz.sky-map")
    );
    peer.expect("GET", &pinned, Value::Null, StatusCode::NOT_FOUND)
        .await;
    dm.expect("DELETE", &grant, Value::Null, StatusCode::NO_CONTENT)
        .await;
    player
        .expect("GET", &pinned, Value::Null, StatusCode::NOT_FOUND)
        .await;
    dm.expect("PUT", &grant, json!({}), StatusCode::NO_CONTENT)
        .await;
    sqlx::query(
        "UPDATE grimoria.memberships SET joined_at=clock_timestamp() WHERE account_id=$1 AND campaign_id=$2",
    )
    .bind(player.account)
    .bind(campaign)
    .execute(&db)
    .await
    .unwrap();
    player
        .expect("GET", &pinned, Value::Null, StatusCode::NOT_FOUND)
        .await;
    let duplicate = json!({
        "releaseId":release, "originEntryId":"table.quartz.sky-map",
        "source":"fable", "entryId":"table.fable.sky"
    });
    let copy = dm
        .expect(
            "POST",
            &format!("{create}/duplicate"),
            duplicate,
            StatusCode::CREATED,
        )
        .await;
    assert_eq!(copy["provenance"]["releaseId"], release);
    assert_eq!(
        copy["entry"]["relations"],
        json!([{"kind":"variantOf","target":"table.quartz.sky-map"}])
    );
    let mut variant = publication(&[&copy], "campaign");
    variant["manifest"]["id"] = json!("fixture.fable");
    variant["manifest"]["sources"][0]["id"] = json!("fable");
    assert_eq!(
        dm.expect("POST", &review, variant.clone(), StatusCode::OK)
            .await["valid"],
        false
    );
    variant["manifest"]["dependencies"] = json!([{"id":"fixture.quartz","version":"1.0.0"}]);
    let result = dm
        .expect("POST", &publish, variant.clone(), StatusCode::OK)
        .await;
    // Even after the campaign disables the original manual, a retry of the
    // committed publication resolves to the same immutable release.
    dm.expect(
        "PUT",
        &format!("{base}/lock"),
        json!({"ruleset":"2024","releaseIds":[]}),
        StatusCode::OK,
    )
    .await;
    assert_eq!(
        dm.expect("POST", &publish, variant, StatusCode::OK).await,
        result
    );
    // An instance owner with the DM role on their own campaign can publish globally.
    let global = outsider
        .expect(
            "POST",
            &format!("{other_base}/drafts"),
            json!({"entry":entry("rule","example","public",json!({}))}),
            StatusCode::CREATED,
        )
        .await;
    let global_id = outsider
        .expect(
            "POST",
            &format!("{other_base}/publish"),
            publication(&[&global], "instance"),
            StatusCode::OK,
        )
        .await;
    dm.expect(
        "PUT",
        &format!("{base}/lock"),
        json!({"ruleset":"2024","releaseIds":[global_id["releaseId"]]}),
        StatusCode::OK,
    )
    .await;
}

fn image_archive(book: &str, color: [u8; 3], visibility: &str) -> (Value, Vec<u8>) {
    use base64::{Engine as _, engine::general_purpose::STANDARD};
    use std::io::{Cursor, Write};

    let mut buffer = Cursor::new(Vec::new());
    image::RgbImage::from_pixel(2, 2, image::Rgb(color))
        .write_to(&mut buffer, image::ImageFormat::Png)
        .unwrap();
    let png = buffer.into_inner();
    let path = "assets/map.png";
    let unrelated = "assets/secret.png";
    let digest = format!("{:x}", Sha256::digest(&png));
    let manifest = json!({
        "id":format!("fixture.{book}"),"name":book,"schemaVersion":1,"version":"1.0.0",
        "sources":[{"id":book,"name":book,"edition":"system","family":book}],
        "languages":["en"],"dependencies":[],
        "assets":[{"path":path,"sha256":digest},{"path":unrelated,"sha256":digest}],
    });
    let mut original = entry("rule", "sky", visibility, json!({}));
    original["source"] = json!(book);
    original["id"] = json!(format!("rule.{book}.sky"));
    original["illustrations"] = json!([{"path":path,"alt":{"en":format!("Map of {book}")}}]);
    let mut other = original.clone();
    other["kind"] = json!("creature");
    other["id"] = json!(format!("creature.{book}.answer"));
    other["visibility"] = json!("dm");
    other.as_object_mut().unwrap().remove("illustrations");
    other["data"] = json!({
        "statBlock":{"size":"small","hitPoints":7,"traits":[]},
        "vtt":{"size":"small","footprint":{"width":1,"height":1},"tokenAsset":unrelated}
    });
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let manifest = serde_json::to_vec(&manifest).unwrap();
    let entries = serde_json::to_vec(&[original, other]).unwrap();
    for (name, bytes) in [
        ("manifest.json", &manifest),
        ("entries.json", &entries),
        (path, &png),
        (unrelated, &png),
    ] {
        zip.start_file(name, zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(bytes).unwrap();
    }
    (
        json!({"archiveBase64":STANDARD.encode(zip.finish().unwrap().into_inner())}),
        png,
    )
}

async fn served_image(client: &Client, path: &str) -> Vec<u8> {
    let response = client
        .app
        .clone()
        .oneshot(
            Request::builder()
                .uri(path)
                .header(header::COOKIE, &client.cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()[header::CONTENT_TYPE], "image/png");
    assert_eq!(
        response.headers()[header::CACHE_CONTROL],
        "private, no-store"
    );
    to_bytes(response.into_body(), 1024 * 1024)
        .await
        .unwrap()
        .to_vec()
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn derived_manual_copies_only_its_authorized_illustrations_and_preserves_audience(
    db: PgPool,
) {
    let app = app(&db).await;
    let dm = Client::new(&app, &db, "owner").await;
    let player = Client::new(&app, &db, "member").await;
    let (campaign, base) = dm.campaign().await;
    membership(&db, campaign, player.account, "player").await;
    let lock = format!("{base}/lock");
    let review = format!("{base}/review");
    let publish = format!("{base}/publish");
    let draft_url = format!("{base}/drafts");
    let (night_book, night_png) = image_archive("night", [11, 22, 33], "dm");
    let (day_book, day_png) = image_archive("day", [88, 99, 111], "public");
    let install = "/api/v1/admin/catalog/install";
    let night = dm.expect("POST", install, night_book, StatusCode::OK).await["releaseId"].clone();
    let day = dm.expect("POST", install, day_book, StatusCode::OK).await["releaseId"].clone();
    let source_lock = json!({"ruleset":"2024","releaseIds":[day,night]});
    dm.expect("PUT", &lock, source_lock.clone(), StatusCode::OK)
        .await;
    let copy = |release: &Value, book: &str| {
        json!({
            "releaseId":release, "originEntryId":format!("rule.{book}.sky"),
            "entryId":format!("rule.quartz.{book}"),"source":"quartz"
        })
    };
    let copy_path = format!("{draft_url}/duplicate");
    let night_draft = dm
        .expect(
            "POST",
            &copy_path,
            copy(&night, "night"),
            StatusCode::CREATED,
        )
        .await;
    let day_draft = dm
        .expect("POST", &copy_path, copy(&day, "day"), StatusCode::CREATED)
        .await;
    let edit_url = format!("{draft_url}/{}", night_draft["id"].as_str().unwrap());
    // Deleting the initial working copy must not detach its child's catalog ancestry.
    let mut child = dm
        .expect(
            "POST",
            &format!("{edit_url}/duplicate"),
            json!({"version":1,"entryId":"rule.quartz.night-copy","source":"quartz"}),
            StatusCode::CREATED,
        )
        .await;
    assert_eq!(child["provenance"]["catalogOrigin"]["releaseId"], night);
    dm.expect(
        "DELETE",
        &format!("{edit_url}?version=1"),
        Value::Null,
        StatusCode::NO_CONTENT,
    )
    .await;
    let child_url = format!("{draft_url}/{}", child["id"].as_str().unwrap());
    let mut changed_entry = child["entry"].clone();
    changed_entry["visibility"] = json!("public");
    child = dm
        .expect(
            "PUT",
            &child_url,
            json!({"version":1,"entry":changed_entry}),
            StatusCode::OK,
        )
        .await;
    let manual = |drafts: &[&Value]| {
        let mut req = publication(drafts, "campaign");
        req["manifest"]["dependencies"] = json!([{"id":"fixture.day","version":"1.0.0"},{"id":"fixture.night","version":"1.0.0"}]);
        req
    };
    let invalid = dm
        .expect("POST", &review, manual(&[&child]), StatusCode::OK)
        .await;
    assert_eq!(invalid["diagnostics"][0]["code"], "inherited_asset");
    changed_entry["visibility"] = json!("dm");
    changed_entry["illustrations"][0]["path"] = json!("assets/secret.png");
    child = dm
        .expect(
            "PUT",
            &child_url,
            json!({"version":child["version"],"entry":changed_entry}),
            StatusCode::OK,
        )
        .await;
    let invalid = dm
        .expect("POST", &review, manual(&[&child]), StatusCode::OK)
        .await;
    assert_eq!(
        invalid["diagnostics"][0]["path"],
        "/entries/0/illustrations/0/path"
    );
    changed_entry["illustrations"][0]["path"] = json!("assets/map.png");
    child = dm
        .expect(
            "PUT",
            &child_url,
            json!({"version":child["version"],"entry":changed_entry}),
            StatusCode::OK,
        )
        .await;
    let request = manual(&[&child, &day_draft]);
    let report = dm
        .expect("POST", &review, request.clone(), StatusCode::OK)
        .await;
    assert_eq!(report["valid"], true, "{report}");
    let release = dm
        .expect("POST", &publish, request.clone(), StatusCode::OK)
        .await["releaseId"]
        .clone();
    let active = json!({"ruleset":"2024","releaseIds":[day,night,release]});
    dm.expect("PUT", &lock, active, StatusCode::OK).await;
    let day_url = format!("{base}/entries/rule.quartz.day");
    let night_url = format!("{base}/entries/rule.quartz.night-copy");
    let day_view = player
        .expect("GET", &day_url, Value::Null, StatusCode::OK)
        .await;
    let night_view = dm
        .expect("GET", &night_url, Value::Null, StatusCode::OK)
        .await;
    for (view, expected, viewer, book) in [
        (&day_view, &day_png, &player, "day"),
        (&night_view, &night_png, &dm, "night"),
    ] {
        assert_eq!(view["illustrations"][0]["alt"], format!("Map of {book}"));
        let url = view["illustrations"][0]["url"].as_str().unwrap();
        assert_eq!(served_image(viewer, url).await, *expected);
    }
    player
        .expect(
            "GET",
            night_view["illustrations"][0]["url"].as_str().unwrap(),
            Value::Null,
            StatusCode::NOT_FOUND,
        )
        .await;
    // The published draft's source paths can differ from its compiled release.
    let copy_of_published = dm
        .expect(
            "POST",
            &format!("{child_url}/duplicate"),
            json!({"version":child["version"],"entryId":"rule.quartz.third","source":"quartz"}),
            StatusCode::CREATED,
        )
        .await;
    let mut derived = publication(&[&copy_of_published], "instance");
    derived["manifest"]["id"] = json!("fixture.third");
    derived["manifest"]["dependencies"] = json!([{"id":"fixture.quartz","version":"1.0.0"}]);
    let denied = dm
        .expect("POST", &review, derived.clone(), StatusCode::OK)
        .await;
    assert_eq!(denied["diagnostics"][0]["code"], "inherited_asset");
    derived["scope"] = json!("campaign");
    assert_eq!(
        dm.expect("POST", &review, derived.clone(), StatusCode::OK)
            .await["valid"],
        true
    );
    let mut removed = copy_of_published["entry"].clone();
    removed.as_object_mut().unwrap().remove("illustrations");
    removed["visibility"] = json!("public");
    let no_images = dm
        .expect(
            "PUT",
            &format!("{draft_url}/{}", copy_of_published["id"].as_str().unwrap()),
            json!({"version":1,"entry":removed}),
            StatusCode::OK,
        )
        .await;
    derived["drafts"][0]["version"] = no_images["version"].clone();
    let clean = dm.expect("POST", &publish, derived, StatusCode::OK).await["releaseId"].clone();
    let files: i64 =
        sqlx::query_scalar("SELECT count(*) FROM grimoria.catalog_assets WHERE release_id=$1")
            .bind(serde_json::from_value::<Uuid>(clean).unwrap())
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!(files, 0);
    let token_draft = dm
        .expect(
            "POST",
            &copy_path,
            json!({
                "releaseId":night, "originEntryId":"creature.night.answer",
                "source":"quartz","entryId":"creature.quartz.answer"
            }),
            StatusCode::CREATED,
        )
        .await;
    let mut tokens = manual(&[&token_draft]);
    tokens["manifest"]["id"] = json!("fixture.tokens");
    let token_pack = dm.expect("POST", &publish, tokens, StatusCode::OK).await;
    let stored_token: Vec<u8> = sqlx::query_scalar(
        "SELECT a.content FROM grimoria.catalog_entries e JOIN grimoria.catalog_assets a
         ON a.release_id=e.release_id AND a.path=e.entry#>>'{data,vtt,tokenAsset}'
         WHERE e.release_id=$1 AND e.entry_id='creature.quartz.answer'",
    )
    .bind(serde_json::from_value::<Uuid>(token_pack["releaseId"].clone()).unwrap())
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(stored_token, night_png);
    dm.expect(
        "PUT",
        &lock,
        json!({"ruleset":"2024","releaseIds":[]}),
        StatusCode::OK,
    )
    .await;
    assert_eq!(
        dm.expect("POST", &publish, request, StatusCode::OK).await["releaseId"],
        release
    );
}
