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
