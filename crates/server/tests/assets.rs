use std::str::FromStr;

use axum::{
    Router,
    body::{Body, to_bytes},
    http::{Method, Request, StatusCode, header},
    response::Response,
};
use base64::{Engine as _, engine::general_purpose};
use grimoria_protocol::ReleaseInfo;
use grimoria_server::{application::StatusService, http::router};
use grimoria_storage::{PgPool, migrate, pool};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::ConnectOptions;
use tempfile::TempDir;
use tower::ServiceExt;
use uuid::Uuid;

// A complete, independently encoded 1×1 RGB PNG.
const PNG: &str =
    "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAIAAACQd1PeAAAADElEQVR4nGP4z8AAAAMBAQDJ/pLvAAAAAElFTkSuQmCC";

// A blank 100 × 100 PDF with one page and a cross-reference table.
const PDF: &str = concat!(
    "JVBERi0xLjQKMSAwIG9iago8PCAvVHlwZSAvQ2F0YWxvZyAvUGFnZXMgMiAwIFIgPj4KZW5kb2JqCjIgMCBvYmoK",
    "PDwgL1R5cGUgL1BhZ2VzIC9Db3VudCAxIC9LaWRzIFszIDAgUl0gPj4KZW5kb2JqCjMgMCBvYmoKPDwgL1R5cGUg",
    "L1BhZ2UgL1BhcmVudCAyIDAgUiAvTWVkaWFCb3ggWzAgMCAxMDAgMTAwXSA+PgplbmRvYmoKeHJlZgowIDQKMDAw",
    "MDAwMDAwMCA2NTUzNSBmIAowMDAwMDAwMDA5IDAwMDAwIG4gCjAwMDAwMDAwNTggMDAwMDAgbiAKMDAwMDAwMDEx",
    "NSAwMDAwMCBuIAp0cmFpbGVyCjw8IC9TaXplIDQgL1Jvb3QgMSAwIFIgPj4Kc3RhcnR4cmVmCjE4NgolJUVPRgo=",
);

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn validates_files_and_recovers_assets_after_a_server_restart(db: PgPool) {
    let fixture = Fixture::new(&db).await;
    let app = fixture.app(&db);
    let base = fixture.assets_path();

    for invalid in [
        json!({"name":"scena.png","mediaType":"image/png","content":"aW52YWxpZA=="}),
        json!({"name":"scena.png","mediaType":"image/png","content":"iVBORw0KGgo="}),
        json!({"name":"../scena.png","mediaType":"image/png","content":PNG}),
        json!({"name":"scena.html","mediaType":"image/png","content":PNG}),
        json!({"name":"scena.svg","mediaType":"image/svg+xml","content":"PHN2Zy8+"}),
        json!({"name":"finto.pdf","mediaType":"application/pdf","content":
            general_purpose::STANDARD.encode(b"%PDF-1.7\n%%EOF\n")}),
        json!({"name":"scena.png","mediaType":"image/png","content":"?"}),
        json!({"name":"scena.png","mediaType":"image/png","content":"A".repeat(7 * 1024 * 1024)}),
    ] {
        let response = call(&app, Method::POST, &base, &fixture.dm, Some(invalid)).await;
        assert!(
            matches!(
                response.status(),
                StatusCode::BAD_REQUEST | StatusCode::PAYLOAD_TOO_LARGE
            ),
            "unexpected upload status {}",
            response.status()
        );
    }

    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM grimoria.assets")
            .fetch_one(&db)
            .await
            .unwrap(),
        0
    );

    let response = call(
        &app,
        Method::POST,
        &base,
        &fixture.dm,
        Some(json!({"name":"Città.png","mediaType":"image/png","content":PNG})),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let asset = json_body(response).await;
    let id = asset["id"].as_str().unwrap();
    let expected = general_purpose::STANDARD.decode(PNG).unwrap();
    assert_eq!(asset["sizeBytes"], expected.len());
    assert_eq!(asset["audience"], "private");
    assert_eq!(asset["name"], "Città.png");

    drop(app);
    let restarted_pool = pool(db.connect_options().to_url_lossy().as_str()).unwrap();
    let restarted_app = fixture.app(&restarted_pool);
    let response = call(
        &restarted_app,
        Method::GET,
        &format!("{base}/{id}/content"),
        &fixture.dm,
        None,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()[header::CONTENT_TYPE], "image/png");
    assert_eq!(response.headers()["x-content-type-options"], "nosniff");
    assert!(
        response.headers()[header::CACHE_CONTROL]
            .to_str()
            .unwrap()
            .contains("no-store")
    );
    assert!(
        response.headers()[header::CONTENT_DISPOSITION]
            .to_str()
            .unwrap()
            .contains("filename*=UTF-8''Citt%C3%A0.png")
    );
    assert_eq!(
        to_bytes(response.into_body(), 1024).await.unwrap(),
        expected
    );
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn scopes_asset_metadata_and_bytes_to_current_memberships_and_character(db: PgPool) {
    let fixture = Fixture::new(&db).await;
    let app = fixture.app(&db);
    let base = fixture.assets_path();

    let sync_path = format!("/api/v1/campaigns/{}/sync", fixture.campaign);
    let response = call(&app, Method::GET, &sync_path, &fixture.other_player, None).await;
    assert_eq!(response.status(), StatusCode::OK);
    let before_private_upload = json_body(response).await;

    let upload = json!({"name":"Segreto.png","mediaType":"image/png","content":PNG});
    let response = call(
        &app,
        Method::POST,
        &base,
        &fixture.player,
        Some(upload.clone()),
    )
    .await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    let response = call(&app, Method::POST, &base, &fixture.dm, Some(upload)).await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let asset = json_body(response).await;
    let id = asset["id"].as_str().unwrap();
    let file = format!("{base}/{id}/content");
    assert_eq!(
        call(&app, Method::GET, &file, &fixture.player, None)
            .await
            .status(),
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        call(&app, Method::GET, &file, &fixture.outside, None)
            .await
            .status(),
        StatusCode::NOT_FOUND
    );
    let response = call(&app, Method::GET, &base, &fixture.player, None).await;
    assert_eq!(json_body(response).await, json!({"assets":[]}));

    let response = call(&app, Method::GET, &sync_path, &fixture.other_player, None).await;
    assert_eq!(json_body(response).await, before_private_upload);

    let character_path = format!("/api/v1/campaigns/{}/characters", fixture.campaign);
    let response = call(
        &app,
        Method::POST,
        &character_path,
        &fixture.player,
        Some(json!({"name":"Artefice"})),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let character = json_body(response).await;
    let character_id = character["id"].as_str().unwrap();
    let response = call(
        &app,
        Method::POST,
        &format!("{character_path}/{character_id}/activate"),
        &fixture.player,
        Some(json!({})),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);

    let response = call(&app, Method::GET, &sync_path, &fixture.other_player, None).await;
    let before_targeted_grant = json_body(response).await;

    let audience = format!("{base}/{id}/audience");
    let character_grant = json!({"audience":"character","characterId":character_id});
    let response = call(
        &app,
        Method::PUT,
        &audience,
        &fixture.dm,
        Some(character_grant),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let response = call(&app, Method::GET, &base, &fixture.player, None).await;
    let visible = json_body(response).await;
    assert_eq!(visible["assets"][0]["id"], id);
    assert!(visible["assets"][0].get("audience").is_none());
    assert!(visible["assets"][0].get("characterId").is_none());
    assert_eq!(
        call(&app, Method::GET, &file, &fixture.player, None)
            .await
            .status(),
        StatusCode::OK
    );
    assert_eq!(
        call(&app, Method::GET, &file, &fixture.other_player, None)
            .await
            .status(),
        StatusCode::NOT_FOUND
    );

    let response = call(&app, Method::GET, &sync_path, &fixture.other_player, None).await;
    assert_eq!(json_body(response).await, before_targeted_grant);

    let other_campaign = create_campaign(&app, &fixture.dm).await;
    let wrong = format!("/api/v1/campaigns/{other_campaign}/assets/{id}/content");
    assert_eq!(
        call(&app, Method::GET, &wrong, &fixture.dm, None)
            .await
            .status(),
        StatusCode::NOT_FOUND
    );

    let response = call(
        &app,
        Method::POST,
        &format!("{character_path}/{character_id}/archive"),
        &fixture.player,
        Some(json!({})),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        call(&app, Method::GET, &file, &fixture.player, None)
            .await
            .status(),
        StatusCode::NOT_FOUND
    );
    let response = call(&app, Method::GET, &base, &fixture.player, None).await;
    assert_eq!(json_body(response).await, json!({"assets":[]}));

    let response = call(
        &app,
        Method::PUT,
        &audience,
        &fixture.dm,
        Some(json!({"audience":"campaign"})),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        call(&app, Method::GET, &file, &fixture.player, None)
            .await
            .status(),
        StatusCode::OK
    );
    assert_eq!(
        call(&app, Method::GET, &file, &fixture.other_player, None)
            .await
            .status(),
        StatusCode::OK
    );

    let member = format!(
        "/api/v1/campaigns/{}/members/{}",
        fixture.campaign, fixture.player_id
    );
    assert_eq!(
        call(&app, Method::DELETE, &member, &fixture.dm, Some(json!({})))
            .await
            .status(),
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        call(&app, Method::GET, &file, &fixture.player, None)
            .await
            .status(),
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        call(&app, Method::GET, &base, &fixture.player, None)
            .await
            .status(),
        StatusCode::NOT_FOUND
    );
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn blocks_revoked_dungeon_master_and_disabled_module(db: PgPool) {
    let fixture = Fixture::new(&db).await;
    let app = fixture.app(&db);
    let base = fixture.assets_path();
    let (second_dm_id, second_dm) = account(&db, "second-dm", "member").await;
    sqlx::query(
        "INSERT INTO grimoria.memberships (campaign_id, account_id, role) VALUES ($1, $2, 'dm')",
    )
    .bind(fixture.campaign)
    .bind(second_dm_id)
    .execute(&db)
    .await
    .unwrap();

    let upload = json!({"name":"Note.pdf","mediaType":"application/pdf","content":PDF});
    let response = call(&app, Method::POST, &base, &fixture.dm, Some(upload.clone())).await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let asset = json_body(response).await;
    let id = asset["id"].as_str().unwrap();
    let file = format!("{base}/{id}/content");
    let audience = format!("{base}/{id}/audience");
    let resource = format!("{base}/{id}");

    let response = call(&app, Method::GET, &file, &second_dm, None).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()[header::CONTENT_TYPE], "application/pdf");
    assert!(
        response.headers()[header::CONTENT_DISPOSITION]
            .to_str()
            .unwrap()
            .starts_with("attachment;")
    );

    assert_eq!(
        to_bytes(response.into_body(), 1024).await.unwrap(),
        general_purpose::STANDARD.decode(PDF).unwrap(),
    );

    let member = format!(
        "/api/v1/campaigns/{}/members/{second_dm_id}",
        fixture.campaign
    );
    let response = call(&app, Method::DELETE, &member, &fixture.dm, Some(json!({}))).await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);

    for (method, path, body) in [
        (Method::GET, base.as_str(), None),
        (Method::GET, file.as_str(), None),
        (Method::POST, base.as_str(), Some(upload.clone())),
        (
            Method::PUT,
            audience.as_str(),
            Some(json!({"audience":"campaign"})),
        ),
        (Method::DELETE, resource.as_str(), Some(json!({}))),
    ] {
        let response = call(&app, method, path, &second_dm, body).await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
    }

    let module = format!(
        "/api/v1/campaigns/{}/modules/campaign-assets",
        fixture.campaign
    );
    let response = call(
        &app,
        Method::PUT,
        &module,
        &fixture.dm,
        Some(json!({"enabled":false})),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    for (method, path, body) in [
        (Method::GET, base.as_str(), None),
        (Method::GET, file.as_str(), None),
        (Method::POST, base.as_str(), Some(upload)),
        (
            Method::PUT,
            audience.as_str(),
            Some(json!({"audience":"campaign"})),
        ),
        (Method::DELETE, resource.as_str(), Some(json!({}))),
    ] {
        let response = call(&app, method, path, &fixture.dm, body).await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
    }

    assert_eq!(
        sqlx::query_scalar::<_, String>("SELECT audience FROM grimoria.assets WHERE id = $1")
            .bind(Uuid::from_str(id).unwrap())
            .fetch_one(&db)
            .await
            .unwrap(),
        "private"
    );
}

struct Fixture {
    web: TempDir,
    campaign: Uuid,
    dm: String,
    player: String,
    player_id: Uuid,
    other_player: String,
    outside: String,
}

impl Fixture {
    async fn new(db: &PgPool) -> Self {
        migrate(db.connect_options().to_url_lossy().as_str())
            .await
            .unwrap();
        let (_, dm) = account(db, "test-dm", "member").await;
        let (player_id, player) = account(db, "test-player", "member").await;
        let (other_player_id, other_player) = account(db, "second-player", "member").await;
        let (_, outside) = account(db, "outside-owner", "owner").await;
        let web = tempfile::tempdir().unwrap();
        let campaign = create_campaign(&test_app(db, &web), &dm).await;
        for player in [player_id, other_player_id] {
            sqlx::query("INSERT INTO grimoria.memberships (campaign_id, account_id, role) VALUES ($1, $2, 'player')")
                .bind(campaign)
                .bind(player)
                .execute(db)
                .await
                .unwrap();
        }
        Self {
            web,
            campaign,
            dm,
            player,
            player_id,
            other_player,
            outside,
        }
    }

    fn app(&self, db: &PgPool) -> Router {
        test_app(db, &self.web)
    }

    fn assets_path(&self) -> String {
        format!("/api/v1/campaigns/{}/assets", self.campaign)
    }
}

fn test_app(db: &PgPool, web: &TempDir) -> Router {
    router(
        StatusService::new(ReleaseInfo {
            version: "2.0.0-test".into(),
            revision: "synthetic".into(),
        }),
        db.clone(),
        web.path(),
    )
}

async fn account(db: &PgPool, username: &str, role: &str) -> (Uuid, String) {
    let id = Uuid::new_v4();
    let token = format!("{}{}", id.simple(), Uuid::new_v4().simple());
    sqlx::query("INSERT INTO grimoria.accounts (id, username, name, role, password_hash) VALUES ($1, $2, $2, $3, 'test-only')")
        .bind(id)
        .bind(username)
        .bind(role)
        .execute(db)
        .await
        .unwrap();
    sqlx::query("INSERT INTO grimoria.sessions (token_hash, account_id, expires_at) VALUES ($1, $2, now() + interval '1 hour')")
        .bind(Sha256::digest(token.as_bytes()).to_vec())
        .bind(id)
        .execute(db)
        .await
        .unwrap();
    (id, format!("__Host-grimoria_session={token}"))
}

async fn create_campaign(app: &Router, dm: &str) -> Uuid {
    let response = call(
        app,
        Method::POST,
        "/api/v1/campaigns",
        dm,
        Some(json!({"name":"Campagna sintetica"})),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    Uuid::from_str(json_body(response).await["id"].as_str().unwrap()).unwrap()
}

async fn call(
    app: &Router,
    method: Method,
    path: &str,
    cookie: &str,
    data: Option<Value>,
) -> Response {
    app.clone()
        .oneshot(
            Request::builder()
                .method(method)
                .uri(path)
                .header(header::HOST, "grimoria.test")
                .header(header::ORIGIN, "https://grimoria.test")
                .header(header::COOKIE, cookie)
                .header(header::CONTENT_TYPE, "application/json")
                .body(data.map_or_else(Body::empty, |json| Body::from(json.to_string())))
                .unwrap(),
        )
        .await
        .unwrap()
}

async fn json_body(response: Response) -> Value {
    let body = to_bytes(response.into_body(), 64 * 1024).await.unwrap();
    serde_json::from_slice(&body).unwrap()
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases and ffprobe"]
async fn validates_streamed_videos_and_limits_ranges_to_current_grants(db: PgPool) {
    use axum::Extension;
    use grimoria_server::platform::assets::MediaStore;

    const MP4: &[u8] = include_bytes!("../../../tools/studio-probe/assets/probe.mp4");
    const WEBM: &[u8] = include_bytes!("../../../tools/studio-probe/assets/probe.webm");
    let fixture = Fixture::new(&db).await;
    let directory = tempfile::tempdir().unwrap();
    let media = MediaStore::new(directory.path().to_owned(), 100_000, 135_000, 2).unwrap();
    let app = fixture.app(&db).layer(Extension(media.clone()));
    let base = fixture.assets_path();
    let upload = |cookie: &str, name: &str, size: usize, bytes: &'static [u8]| {
        app.clone().oneshot(
            Request::builder()
                .method(Method::PUT)
                .uri(format!("{base}/video"))
                .header(header::HOST, "grimoria.test")
                .header(header::ORIGIN, "https://grimoria.test")
                .header(header::COOKIE, cookie)
                .header(header::CONTENT_TYPE, "application/octet-stream")
                .header("x-grimoria-filename", name)
                .header("x-grimoria-size", size)
                .body(Body::from(bytes))
                .unwrap(),
        )
    };

    for (status, cookie, name, size, bytes) in [
        (
            StatusCode::FORBIDDEN,
            &fixture.player,
            "clip.mp4",
            MP4.len(),
            MP4,
        ),
        (
            StatusCode::BAD_REQUEST,
            &fixture.dm,
            "clip.mp4",
            MP4.len(),
            &MP4[..128],
        ),
        (
            StatusCode::BAD_REQUEST,
            &fixture.dm,
            "clip.mp4",
            WEBM.len(),
            WEBM,
        ),
        (
            StatusCode::PAYLOAD_TOO_LARGE,
            &fixture.dm,
            "clip.mp4",
            100_001,
            MP4,
        ),
    ] {
        assert_eq!(
            upload(cookie, name, size, bytes).await.unwrap().status(),
            status
        );
        assert_eq!(std::fs::read_dir(directory.path()).unwrap().count(), 0);
    }

    // Both transfers fit independently, but only one can commit under the shared quota.
    let clients = tokio::join!(
        upload(&fixture.dm, "Sequenza%20privata.mp4", MP4.len(), MP4),
        upload(&fixture.dm, "Sequenza%20privata.mp4", MP4.len(), MP4),
    );
    let (a, b) = (clients.0.unwrap(), clients.1.unwrap());
    let (response, rejected) = if a.status() == StatusCode::CREATED {
        (a, b)
    } else {
        (b, a)
    };
    assert_eq!(response.status(), StatusCode::CREATED);
    assert_eq!(rejected.status(), StatusCode::INSUFFICIENT_STORAGE);
    assert_eq!(std::fs::read_dir(directory.path()).unwrap().count(), 1);
    let clip = json_body(response).await;
    assert_eq!(clip["sizeBytes"], MP4.len());
    assert_eq!(clip["mediaType"], "video/mp4");
    assert_eq!(clip["audience"], "private");
    assert_eq!(clip["name"], "Sequenza privata.mp4");
    assert!(clip["durationMs"].as_i64().unwrap() >= 1_000);

    // A private upload refreshes the DM's list without forcing a campaign snapshot.
    let audience: Vec<Option<Uuid>> = sqlx::query_scalar(
        "SELECT recipient_id FROM grimoria.outbox_events WHERE campaign_id=$1 AND kind='assets.created'",
    )
    .bind(fixture.campaign)
    .fetch_all(&db)
    .await
    .unwrap();
    let uploader: Uuid = sqlx::query_scalar("SELECT uploaded_by FROM grimoria.assets WHERE id=$1")
        .bind(Uuid::parse_str(clip["id"].as_str().unwrap()).unwrap())
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(audience, vec![Some(uploader)]);

    let response = upload(&fixture.dm, "clip.webm", WEBM.len(), WEBM)
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::CREATED);
    let second = json_body(response).await;
    assert_eq!(second["mediaType"], "video/webm");
    assert_eq!(
        upload(&fixture.dm, "second.mp4", MP4.len(), MP4)
            .await
            .unwrap()
            .status(),
        StatusCode::INSUFFICIENT_STORAGE
    );
    let response = call(&app, Method::GET, &base, &fixture.player, None).await;
    assert_eq!(json_body(response).await, json!({"assets":[]}));

    let id = Uuid::parse_str(clip["id"].as_str().unwrap()).unwrap();
    let clip_path = format!("{base}/{id}/content");
    let range = |app: &Router, method: Method, cookie: &str, range: &str| {
        app.clone().oneshot(
            Request::builder()
                .method(method)
                .uri(&clip_path)
                .header(header::HOST, "grimoria.test")
                .header(header::COOKIE, cookie)
                .header(header::RANGE, range)
                .body(Body::empty())
                .unwrap(),
        )
    };
    let response = range(&app, Method::GET, &fixture.player, "bytes=17-24")
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    assert!(!response.headers().contains_key(header::CONTENT_RANGE));

    let doc = Uuid::new_v4();
    let revision = Uuid::new_v4();
    let actor: Uuid = sqlx::query_scalar("SELECT uploaded_by FROM grimoria.assets WHERE id=$1")
        .bind(id)
        .fetch_one(&db)
        .await
        .unwrap();
    let content = json!({"assetIds":[id]});
    sqlx::query("INSERT INTO grimoria.narrative_documents (id,campaign_id,author_id,draft_revision,content) VALUES ($1,$2,$3,$4,$5)")
        .bind(doc).bind(fixture.campaign).bind(actor).bind(revision).bind(&content)
        .execute(&db).await.unwrap();
    sqlx::query("INSERT INTO grimoria.narrative_revisions (id,campaign_id,document_id,content) VALUES ($1,$2,$3,$4)")
        .bind(revision).bind(fixture.campaign).bind(doc).bind(&content)
        .execute(&db).await.unwrap();
    let publications = [Uuid::new_v4(), Uuid::new_v4()];
    for publication in publications {
        sqlx::query("INSERT INTO grimoria.narrative_publications (id,campaign_id,revision_id,author_id,notice) VALUES ($1,$2,$3,$4,'{}')")
            .bind(publication).bind(fixture.campaign).bind(revision).bind(actor)
            .execute(&db).await.unwrap();
        sqlx::query(
            "INSERT INTO grimoria.narrative_targets (publication_id,campaign_id,account_id,joined_at,notice,is_current)
             SELECT $1,campaign_id,account_id,joined_at,'{}',false
             FROM grimoria.memberships WHERE (campaign_id,account_id)=($2,$3)",
        )
        .bind(publication).bind(fixture.campaign).bind(fixture.player_id)
        .execute(&db).await.unwrap();
    }

    let response = range(&app, Method::GET, &fixture.other_player, "bytes=999999-")
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    assert!(!response.headers().contains_key(header::CONTENT_RANGE));
    let response = range(&app, Method::GET, &fixture.player, "bytes=999999-")
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::RANGE_NOT_SATISFIABLE);
    assert_eq!(
        response.headers()[header::CONTENT_RANGE],
        format!("bytes */{}", MP4.len())
    );
    let response = range(&app, Method::HEAD, &fixture.player, "bytes=17-24")
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::PARTIAL_CONTENT);
    assert_eq!(response.headers()[header::CONTENT_LENGTH], "8");
    assert!(to_bytes(response.into_body(), 8).await.unwrap().is_empty());

    assert_eq!(
        call(
            &app,
            Method::DELETE,
            &format!("{base}/{id}"),
            &fixture.dm,
            None
        )
        .await
        .status(),
        StatusCode::CONFLICT
    );
    let fresh_media = MediaStore::new(directory.path().to_owned(), 100_000, 135_000, 2).unwrap();
    let restarted = fixture.app(&db).layer(Extension(fresh_media));
    for (index, publication) in publications.into_iter().enumerate() {
        sqlx::query(
            "UPDATE grimoria.narrative_targets SET revoked_at=now() WHERE publication_id=$1",
        )
        .bind(publication)
        .execute(&db)
        .await
        .unwrap();
        let response = range(&restarted, Method::GET, &fixture.player, "bytes=17-24")
            .await
            .unwrap();
        if index == 0 {
            assert_eq!(response.status(), StatusCode::PARTIAL_CONTENT);
            assert_eq!(
                response.headers()[header::CONTENT_RANGE],
                format!("bytes 17-24/{}", MP4.len())
            );
            assert_eq!(response.headers()[header::CONTENT_TYPE], "video/mp4");
            assert!(
                response.headers()[header::CACHE_CONTROL]
                    .to_str()
                    .unwrap()
                    .contains("no-store")
            );
            assert_eq!(
                to_bytes(response.into_body(), 8).await.unwrap(),
                &MP4[17..25]
            );
        } else {
            assert_eq!(response.status(), StatusCode::NOT_FOUND);
        }
    }

    let unused = second["id"].as_str().unwrap();
    assert_eq!(
        call(
            &app,
            Method::DELETE,
            &format!("{base}/{unused}"),
            &fixture.dm,
            None
        )
        .await
        .status(),
        StatusCode::NO_CONTENT
    );
    assert!(!directory.path().join(format!("{unused}.media")).exists());
    let referenced = directory.path().join(format!("{id}.media"));
    assert!(referenced.exists());

    let orphan = directory.path().join(format!("{}.media", Uuid::new_v4()));
    let interrupted = directory.path().join(format!("{}.part", Uuid::new_v4()));
    let recent = directory.path().join(format!("{}.part", Uuid::new_v4()));
    for path in [&orphan, &interrupted, &recent] {
        std::fs::write(path, b"test file").unwrap();
    }
    let old = std::fs::FileTimes::new()
        .set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(3 * 60 * 60));
    for path in [&orphan, &interrupted, &referenced] {
        std::fs::File::options()
            .write(true)
            .open(path)
            .unwrap()
            .set_times(old)
            .unwrap();
    }

    let cleanup = tokio::spawn(media.maintain(db.clone()));
    let result = tokio::time::timeout(std::time::Duration::from_secs(3), async {
        while orphan.exists() || interrupted.exists() {
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
    })
    .await;
    cleanup.abort();
    result.expect("Expired orphan and incomplete upload were not collected");
    assert!(referenced.exists());
    assert!(recent.exists());
}
