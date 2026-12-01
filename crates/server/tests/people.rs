use axum::{
    Router,
    body::{Body, to_bytes},
    http::{Request, StatusCode, header},
};
use grimoria_protocol::ReleaseInfo;
use grimoria_server::{application::StatusService, http::router};
use grimoria_storage::PgPool;
use serde_json::Value;
use sqlx::ConnectOptions;
use tempfile::TempDir;
use tower::ServiceExt;
use uuid::Uuid;

fn app(db: PgPool) -> (Router, TempDir) {
    let web = tempfile::tempdir().unwrap();
    let status = StatusService::new(ReleaseInfo {
        version: "2.3.4".into(),
        revision: "synthetic".into(),
    });

    (router(status, db, web.path()), web)
}

#[tokio::test]
async fn people_projection_requires_authentication() {
    let db = grimoria_storage::pool("postgresql://test@localhost/grimoria").unwrap();
    db.close().await;
    let (app, _web) = app(db);
    let response = app
        .oneshot(
            Request::builder()
                .uri(format!("/api/v1/campaigns/{}/people", Uuid::new_v4()))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    assert!(
        response.headers()[header::CACHE_CONTROL]
            .to_str()
            .unwrap()
            .split(',')
            .any(|directive| directive.trim() == "no-store")
    );
    let body = to_bytes(response.into_body(), 16 * 1024).await.unwrap();
    let json: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(json["error"]["code"], "unauthorized");
}

struct Actor {
    id: Uuid,
    cookie: String,
}

async fn actor(db: &PgPool, username: &str, name: &str) -> Actor {
    let id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO grimoria.accounts (id, username, name, role, password_hash)
        VALUES ($1, $2, $3, 'member', 'unused')",
    )
    .bind(id)
    .bind(username)
    .bind(name)
    .execute(db)
    .await
    .unwrap();
    let token = format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
    sqlx::query(
        "INSERT INTO grimoria.sessions (token_hash, account_id, expires_at)
        VALUES (sha256(convert_to($1, 'UTF8')), $2, now() + interval '1 day')",
    )
    .bind(&token)
    .bind(id)
    .execute(db)
    .await
    .unwrap();
    Actor {
        id,
        cookie: format!("__Host-grimoria_session={token}"),
    }
}

async fn campaign(db: &PgPool, dm: &Actor, players: &[&Actor]) -> String {
    let campaign = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO grimoria.campaigns (id, name, owner_id)
        VALUES ($1, 'Campagna sintetica', $2)",
    )
    .bind(campaign)
    .bind(dm.id)
    .execute(db)
    .await
    .unwrap();

    let members =
        std::iter::once((dm.id, "dm")).chain(players.iter().map(|player| (player.id, "player")));
    for (account, role) in members {
        sqlx::query(
            "INSERT INTO grimoria.memberships (campaign_id, account_id, role)
            VALUES ($1, $2, $3)",
        )
        .bind(campaign)
        .bind(account)
        .bind(role)
        .execute(db)
        .await
        .unwrap();
    }

    format!("/api/v1/campaigns/{campaign}")
}

async fn request(
    app: &Router,
    actor: &Actor,
    method: &str,
    uri: &str,
    body: Value,
) -> (StatusCode, Value) {
    let mut request = Request::builder()
        .method(method)
        .uri(uri)
        .header(header::HOST, "game.test")
        .header(header::ORIGIN, "https://game.test")
        .header(header::COOKIE, &actor.cookie);
    let body = if body.is_null() {
        Body::empty()
    } else {
        request = request.header(header::CONTENT_TYPE, "application/json");
        Body::from(body.to_string())
    };
    let response = app
        .clone()
        .oneshot(request.body(body).unwrap())
        .await
        .unwrap();
    assert!(
        response.headers()[header::CACHE_CONTROL]
            .to_str()
            .unwrap()
            .split(',')
            .any(|directive| directive.trim() == "no-store")
    );
    let status = response.status();
    let body = to_bytes(response.into_body(), 64 * 1024).await.unwrap();
    let value = if body.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&body).unwrap()
    };
    (status, value)
}

async fn create(app: &Router, actor: &Actor, campaign: &str, name: &str) -> String {
    let (status, result) = request(
        app,
        actor,
        "POST",
        &format!("{campaign}/characters"),
        serde_json::json!({ "name": name }),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{result}");
    assert_eq!(result["status"], "inactive");
    result["id"].as_str().unwrap().into()
}

async fn transition(
    app: &Router,
    actor: &Actor,
    campaign: &str,
    character: &str,
    action: &str,
) -> (StatusCode, Value) {
    request(
        app,
        actor,
        "POST",
        &format!("{campaign}/characters/{character}/{action}"),
        serde_json::json!({}),
    )
    .await
}

async fn roster(app: &Router, actor: &Actor, campaign: &str) -> Value {
    let (status, result) = request(
        app,
        actor,
        "GET",
        &format!("{campaign}/people"),
        Value::Null,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{result}");
    result
}

fn person<'a>(roster: &'a Value, actor: &Actor) -> &'a Value {
    roster["people"]
        .as_array()
        .unwrap()
        .iter()
        .find(|person| person["accountId"] == actor.id.to_string())
        .unwrap()
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn simultaneous_activations_compete_for_one_slot_per_campaign(db: PgPool) {
    grimoria_storage::migrate(db.connect_options().to_url_lossy().as_str())
        .await
        .unwrap();
    let (app, _web) = app(db.clone());
    let dm = actor(&db, "fixture-dm", "Nome DM").await;
    let player = actor(&db, "fixture-player", "Nome giocatore").await;
    let first = campaign(&db, &dm, &[&player]).await;
    let second = campaign(&db, &dm, &[&player]).await;

    let a = create(&app, &player, &first, "Ardere").await;
    let b = create(&app, &player, &first, "Brenno").await;
    let elsewhere = create(&app, &player, &second, "Celio").await;

    let (activated_a, activated_b) = tokio::join!(
        transition(&app, &player, &first, &a, "activate"),
        transition(&app, &player, &first, &b, "activate"),
    );
    let (active, waiting, successful, conflict) = if activated_a.0 == StatusCode::OK {
        (&a, &b, activated_a, activated_b)
    } else {
        (&b, &a, activated_b, activated_a)
    };
    assert_eq!(successful.0, StatusCode::OK, "{}", successful.1);
    assert_eq!(conflict.0, StatusCode::CONFLICT, "{}", conflict.1);
    assert_eq!(
        roster(&app, &player, &first).await["activeCharacterId"],
        *active
    );

    assert_eq!(
        transition(&app, &player, &second, &elsewhere, "activate")
            .await
            .0,
        StatusCode::OK
    );
    assert_eq!(
        transition(&app, &player, &second, active, "archive")
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        transition(&app, &player, &first, active, "archive").await.1["status"],
        "archived"
    );
    assert_eq!(
        transition(&app, &player, &first, waiting, "activate")
            .await
            .1["status"],
        "active"
    );
    assert_eq!(
        transition(&app, &player, &first, active, "activate")
            .await
            .0,
        StatusCode::CONFLICT
    );
    let (_, list) = request(
        &app,
        &player,
        "GET",
        &format!("{first}/characters"),
        Value::Null,
    )
    .await;
    assert!(
        list["characters"]
            .as_array()
            .unwrap()
            .iter()
            .any(|entry| { entry["id"] == *active && entry["status"] == "archived" }),
        "{list}"
    );
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn name_grants_follow_the_exact_active_character_and_respect_revocation(db: PgPool) {
    use serde_json::json;

    grimoria_storage::migrate(db.connect_options().to_url_lossy().as_str())
        .await
        .unwrap();
    let (app, _web) = app(db.clone());
    let dm = actor(&db, "fixture-dm", "Nome DM").await;
    let source = actor(&db, "fixture-source", "Nome account nascosto").await;
    let recipient = actor(&db, "fixture-recipient", "Nome destinatario").await;
    let other = actor(&db, "fixture-other", "Altro giocatore").await;
    let campaign = campaign(&db, &dm, &[&source, &recipient, &other]).await;
    let identity_url = format!("{campaign}/identity");
    let name = "Nome personaggio riservato";
    let subject = create(&app, &source, &campaign, name).await;
    let recipient_character = create(&app, &recipient, &campaign, "Primo destinatario").await;
    let other_character = create(&app, &other, &campaign, "Altro personaggio").await;
    for (actor, character) in [
        (&source, &subject),
        (&recipient, &recipient_character),
        (&other, &other_character),
    ] {
        assert_eq!(
            transition(&app, actor, &campaign, character, "activate")
                .await
                .0,
            StatusCode::OK
        );
    }

    let (status, _) = request(
        &app,
        &source,
        "PUT",
        &identity_url,
        json!({ "mode": "character", "alias": "Penombra" }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let before = roster(&app, &recipient, &campaign).await;
    let hidden = person(&before, &source);
    assert_eq!(hidden["displayName"], "Penombra");
    assert!(hidden.get("characterName").is_none());
    assert!(hidden.get("accountName").is_none());
    assert!(hidden.get("activeCharacterId").is_none());
    assert!(!before.to_string().contains(name));
    assert_ne!(hidden["revealTargetId"], subject);
    let identified_dm = person(&before, &dm);
    assert_eq!(identified_dm["displayName"], "Nome DM");
    assert_eq!(identified_dm["role"], "dm");

    let dm_view = roster(&app, &dm, &campaign).await;
    assert_eq!(person(&dm_view, &source)["displayName"], name);
    let source_view = roster(&app, &source, &campaign).await;
    let target = person(&source_view, &recipient)["revealTargetId"].clone();
    assert!(target.is_string());
    assert_ne!(target, recipient_character);
    let reveal_url = format!("{campaign}/characters/{subject}/reveal");
    let selective = json!({ "audience": "character", "targetId": target });
    let sync_url = format!("{campaign}/sync");
    let (_, recipient_sync) = request(&app, &recipient, "GET", &sync_url, Value::Null).await;
    let (_, other_sync) = request(&app, &other, "GET", &sync_url, Value::Null).await;
    let recipient_cursor = recipient_sync["sync"]["cursor"].as_str().unwrap();
    let other_cursor = other_sync["sync"]["cursor"].as_str().unwrap();
    assert_eq!(
        request(&app, &other, "POST", &reveal_url, selective.clone())
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    for _ in 0..2 {
        assert_eq!(
            request(&app, &source, "POST", &reveal_url, selective.clone())
                .await
                .0,
            StatusCode::OK
        );
    }
    let (_, recipient_sync) = request(
        &app,
        &recipient,
        "GET",
        &format!("{sync_url}?cursor={recipient_cursor}"),
        Value::Null,
    )
    .await;
    assert_eq!(recipient_sync["sync"]["mode"], "snapshot");
    assert!(!recipient_sync.to_string().contains(name));
    let (_, other_sync) = request(
        &app,
        &other,
        "GET",
        &format!("{sync_url}?cursor={other_cursor}"),
        Value::Null,
    )
    .await;
    assert_eq!(other_sync["sync"]["mode"], "replay");
    assert_eq!(other_sync["sync"]["cursor"], other_cursor);
    assert_eq!(other_sync["sync"]["events"], json!([]));
    let after = roster(&app, &recipient, &campaign).await;
    assert_eq!(person(&after, &source)["characterName"], name);
    assert_eq!(person(&after, &source)["displayName"], name);
    let untouched = roster(&app, &other, &campaign).await;
    assert!(!untouched.to_string().contains(name));
    assert_eq!(person(&untouched, &source)["displayName"], "Penombra");

    let (_, audit) = request(&app, &dm, "GET", &format!("{campaign}/audit"), Value::Null).await;
    let audit = audit.to_string();
    assert_eq!(audit.matches("character.name.reveal").count(), 1);
    assert!(audit.contains(&subject));
    assert!(audit.contains(&source.id.to_string()));
    assert!(!audit.contains(name));
    let (audit_status, denied) = request(
        &app,
        &recipient,
        "GET",
        &format!("{campaign}/audit"),
        Value::Null,
    )
    .await;
    assert!(audit_status.is_client_error());
    assert!(!denied.to_string().contains("character.name.reveal"));

    let replacement = create(&app, &recipient, &campaign, "Secondo destinatario").await;
    assert_eq!(
        transition(&app, &recipient, &campaign, &recipient_character, "archive")
            .await
            .0,
        StatusCode::OK
    );
    assert_eq!(
        transition(&app, &recipient, &campaign, &replacement, "activate")
            .await
            .0,
        StatusCode::OK
    );
    let refreshed = roster(&app, &recipient, &campaign).await;
    assert_eq!(refreshed["activeCharacterId"], replacement);
    assert!(!refreshed.to_string().contains(name));
    assert_ne!(person(&refreshed, &recipient)["revealTargetId"], target);
    assert_eq!(
        request(&app, &dm, "POST", &reveal_url, selective).await.0,
        StatusCode::NOT_FOUND
    );

    assert_eq!(
        request(
            &app,
            &source,
            "PUT",
            &identity_url,
            json!({ "mode": "alias", "alias": "Penombra" })
        )
        .await
        .0,
        StatusCode::OK
    );
    assert_eq!(
        request(
            &app,
            &dm,
            "POST",
            &reveal_url,
            json!({ "audience": "campaign" })
        )
        .await
        .0,
        StatusCode::OK
    );
    for viewer in [&recipient, &other] {
        let view = roster(&app, viewer, &campaign).await;
        assert_eq!(person(&view, &source)["characterName"], name);
        assert_eq!(person(&view, &source)["displayName"], "Penombra");
    }
    assert_eq!(
        request(
            &app,
            &dm,
            "DELETE",
            &format!("{campaign}/members/{}", recipient.id),
            Value::Null
        )
        .await
        .0,
        StatusCode::NO_CONTENT
    );
    let (status, denied) = request(
        &app,
        &recipient,
        "GET",
        &format!("{campaign}/people"),
        Value::Null,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert!(!denied.to_string().contains(name));
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn builder_adopts_an_active_legacy_identity_without_bypassing_campaign_rules(db: PgPool) {
    use serde_json::json;

    grimoria_storage::migrate(db.connect_options().to_url_lossy().as_str())
        .await
        .unwrap();
    let (app, _web) = app(db.clone());
    let dm = actor(&db, "builder-dm", "Il Dungeon Master").await;
    let player = actor(&db, "builder-owner", "Giocatore").await;
    let other = actor(&db, "builder-other", "Altra persona").await;
    let campaign = campaign(&db, &dm, &[&player, &other]).await;
    let legacy = create(&app, &player, &campaign, "Personaggio esistente").await;
    assert_eq!(
        transition(&app, &player, &campaign, &legacy, "activate")
            .await
            .0,
        StatusCode::OK
    );
    let legacy_other = create(&app, &other, &campaign, "Personaggio inattivo").await;

    let campaign_id = Uuid::parse_str(campaign.rsplit('/').next().unwrap()).unwrap();
    sqlx::query(
        "INSERT INTO grimoria.campaign_catalog_locks(campaign_id,ruleset) VALUES($1,'2024')",
    )
    .bind(campaign_id)
    .execute(&db)
    .await
    .unwrap();
    let drafts = format!("{campaign}/builder/drafts");
    let start = json!({"mode":"transcription","legacyCharacterId":legacy});
    assert_eq!(
        request(&app, &other, "POST", &drafts, start.clone())
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    let (status, draft) = request(&app, &player, "POST", &drafts, start).await;
    assert_eq!(status, StatusCode::CREATED, "{draft}");
    assert_eq!(draft["name"], "Personaggio esistente");
    assert_eq!(draft["legacyCharacterId"], legacy);

    let url = format!("{drafts}/{}", draft["id"].as_str().unwrap());
    assert_eq!(
        request(&app, &other, "GET", &url, Value::Null).await.0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        request(&app, &dm, "GET", &url, Value::Null).await.0,
        StatusCode::OK
    );
    let update = json!({"name":"Personaggio esistente", "build":{}, "revision":draft["revision"],
        "transcription":{"level":7,"hitPoints":{"current":14,"maximum":22,"temporary":0},
           "resources":[],"coins":{"cp":0,"sp":0,"ep":0,"gp":42,"pp":0},"items":[],"effects":[],"corrections":[],"references":[]}});
    let mut preview_input = update.clone();
    preview_input["name"] = json!("Nome solo in anteprima");
    assert_eq!(
        request(
            &app,
            &player,
            "POST",
            &format!("{url}/evaluate"),
            preview_input
        )
        .await
        .0,
        StatusCode::OK
    );
    let (_, after_preview) = request(&app, &player, "GET", &url, Value::Null).await;
    assert_eq!(after_preview["revision"], draft["revision"]);
    assert_eq!(after_preview["name"], draft["name"]);
    assert_eq!(after_preview["transcription"], Value::Null);
    let (status, updated) = request(&app, &player, "PUT", &url, update.clone()).await;
    assert_eq!(status, StatusCode::OK, "{updated}");
    assert_eq!(
        request(&app, &player, "PUT", &url, update).await.0,
        StatusCode::CONFLICT
    );
    assert_eq!(
        request(&app, &player, "GET", &url, Value::Null).await.1["revision"],
        updated["revision"]
    );

    assert_eq!(
        request(
            &app,
            &other,
            "POST",
            &format!("{campaign}/characters"),
            json!({"name":"Scorciatoia"})
        )
        .await
        .0,
        StatusCode::CONFLICT
    );
    assert_eq!(
        transition(&app, &other, &campaign, &legacy_other, "activate")
            .await
            .0,
        StatusCode::CONFLICT
    );
    let (status, sheet) = request(
        &app,
        &player,
        "POST",
        &format!("{url}/activate"),
        json!({"revision":updated["revision"]}),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{sheet}");
    assert_eq!(sheet["id"], legacy);
    assert_eq!(sheet["state"]["hitPoints"]["current"], 14);
    assert_eq!(sheet["history"][0]["action"], "activated");
    assert_eq!(
        roster(&app, &player, &campaign).await["activeCharacterId"],
        legacy
    );
    assert_eq!(
        transition(&app, &player, &campaign, &legacy, "archive")
            .await
            .0,
        StatusCode::CONFLICT
    );
    assert_eq!(
        request(
            &app,
            &other,
            "GET",
            &format!("{campaign}/characters/{legacy}/sheet"),
            Value::Null
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
    sqlx::query("INSERT INTO grimoria.campaign_modules(campaign_id,module_id,enabled) VALUES($1,'character-builder',false)")
        .bind(campaign_id).execute(&db).await.unwrap();
    assert_eq!(
        request(&app, &other, "GET", &drafts, Value::Null).await.0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        transition(&app, &other, &campaign, &legacy_other, "activate")
            .await
            .0,
        StatusCode::OK
    );
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn retracting_a_catalog_entry_filters_saved_projections_but_keeps_sheet_pins(db: PgPool) {
    use serde_json::json;

    grimoria_storage::migrate(db.connect_options().to_url_lossy().as_str())
        .await
        .unwrap();
    let (app, _web) = app(db.clone());
    let dm = actor(&db, "projection-dm", "Il Dungeon Master").await;
    sqlx::query("UPDATE grimoria.accounts SET role='owner' WHERE id=$1")
        .bind(dm.id)
        .execute(&db)
        .await
        .unwrap();
    let player = actor(&db, "projection-player", "Giocatore").await;
    let campaign = campaign(&db, &dm, &[&player]).await;
    let entry = "item.synth.segreto";
    let hidden_name = "Sigillo Segreto Sintetico";
    let pack = json!({
        "manifest":{"schemaVersion":1,"id":"synthetic.projection","name":"Synthetic Projection","version":"1.0.0",
            "languages":["en"],"dependencies":[],"sources":[{"id":"synth","name":"Synth","edition":"system","family":"synth"}]},
        "entries":[{"id":entry,"source":"synth","kind":"item","revision":1,"visibility":"dm",
            "translations":{"en":{"name":hidden_name,"description":"Synthetic","aliases":[]}},"data":{},"relations":[]}]
    });
    let (status, installed) =
        request(&app, &dm, "POST", "/api/v1/admin/catalog/install", pack).await;
    assert_eq!(status, StatusCode::OK, "{installed}");
    let release = installed["releaseId"].as_str().unwrap();
    assert_eq!(
        request(
            &app,
            &dm,
            "PUT",
            &format!("{campaign}/catalog/lock"),
            json!({"ruleset":"2024","releaseIds":[release]})
        )
        .await
        .0,
        StatusCode::OK
    );
    let grant = format!(
        "{campaign}/catalog/entries/{entry}/revelations/{}?releaseId={release}",
        player.id
    );
    assert!(
        request(&app, &dm, "PUT", &grant, json!({}))
            .await
            .0
            .is_success()
    );

    let drafts = format!("{campaign}/builder/drafts");
    let (status, draft) = request(
        &app,
        &player,
        "POST",
        &drafts,
        json!({"mode":"transcription","name":"Giocabile"}),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{draft}");
    let draft_url = format!("{drafts}/{}", draft["id"].as_str().unwrap());
    let reference =
        json!({"packId":"synthetic.projection","packVersion":"1.0.0","entryId":entry,"revision":1});
    let (status, saved) = request(&app, &player, "PUT", &draft_url, json!({"revision":draft["revision"],
        "name":"Giocabile","build":{},"transcription":{"level":1,"hitPoints":{"current":5,"maximum":9},
            "items":[{"id":Uuid::new_v4(),"name":hidden_name,"quantity":1,"reference":reference}]}})).await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    let (status, sheet) = request(
        &app,
        &player,
        "POST",
        &format!("{draft_url}/activate"),
        json!({"revision":saved["revision"]}),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{sheet}");
    assert_eq!(sheet["state"]["items"][0]["name"], hidden_name);
    assert_eq!(sheet["references"][0]["name"], hidden_name);
    let character: Uuid = serde_json::from_value(sheet["id"].clone()).unwrap();
    let sheet_url = format!("{campaign}/characters/{character}/sheet");
    sqlx::query("UPDATE grimoria.character_sheet_history SET details=$2 WHERE character_id=$1")
        .bind(character)
        .bind(json!({"replacement":{"reference":reference,"name":hidden_name}}))
        .execute(&db)
        .await
        .unwrap();

    assert!(
        request(&app, &dm, "DELETE", &grant, Value::Null)
            .await
            .0
            .is_success()
    );
    for url in [&draft_url, &drafts, &sheet_url] {
        let (status, response) = request(&app, &player, "GET", url, Value::Null).await;
        assert_eq!(status, StatusCode::OK, "{response}");
        assert!(!response.to_string().contains(entry), "{url} {response}");
        assert!(
            !response.to_string().contains(hidden_name),
            "{url} {response}"
        );
    }
    let (_, after) = request(&app, &player, "GET", &sheet_url, Value::Null).await;
    assert_eq!(after["state"]["hitPoints"]["current"], 5);
    assert_eq!(
        request(&app, &dm, "GET", &sheet_url, Value::Null).await.1["state"]["items"][0]["name"],
        hidden_name
    );
    let remaining: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM grimoria.catalog_references WHERE character_id=$1",
    )
    .bind(character)
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(remaining, 1);
}
