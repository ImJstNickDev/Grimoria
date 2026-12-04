use std::path::Path;

use axum::{
    Router,
    body::{Body, to_bytes},
    http::{Request, StatusCode, header},
};
use grimoria_protocol::ReleaseInfo;
use grimoria_server::{application::StatusService, http::router};
use serde_json::{Value, json};
use sqlx::{ConnectOptions, PgPool};
use tower::ServiceExt;
use uuid::Uuid;

struct Actor {
    app: Router,
    id: Uuid,
    cookie: String,
}

impl Actor {
    async fn new(app: &Router, db: &PgPool) -> Self {
        let id = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO grimoria.accounts(id,username,name,role,password_hash)
                     VALUES ($1,$2,'Fixture','member','unused')",
        )
        .bind(id)
        .bind(id.to_string())
        .execute(db)
        .await
        .unwrap();
        let token = format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
        sqlx::query(
            "INSERT INTO grimoria.sessions(token_hash,account_id,expires_at)
                     VALUES (sha256(convert_to($1,'UTF8')),$2,now()+interval '1 day')",
        )
        .bind(&token)
        .bind(id)
        .execute(db)
        .await
        .unwrap();
        Self {
            app: app.clone(),
            id,
            cookie: format!("__Host-grimoria_session={token}"),
        }
    }

    async fn member(&self, db: &PgPool, campaign: Uuid) {
        sqlx::query(
            "INSERT INTO grimoria.memberships(campaign_id,account_id,role)
                     VALUES ($1,$2,'player')",
        )
        .bind(campaign)
        .bind(self.id)
        .execute(db)
        .await
        .unwrap();
    }

    async fn request(&self, method: &str, path: &str, input: Value) -> (StatusCode, Value) {
        let body = if input.is_null() {
            Body::empty()
        } else {
            Body::from(input.to_string())
        };
        let request = Request::builder()
            .method(method)
            .uri(path)
            .header(header::HOST, "game.test")
            .header(header::ORIGIN, "https://game.test")
            .header(header::COOKIE, &self.cookie)
            .header(header::CONTENT_TYPE, "application/json")
            .body(body)
            .unwrap();
        let response = self.app.clone().oneshot(request).await.unwrap();
        let status = response.status();
        let body = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
        (status, serde_json::from_slice(&body).unwrap_or(Value::Null))
    }

    async fn expect(&self, method: &str, path: &str, input: Value, status: StatusCode) -> Value {
        let (actual, body) = self.request(method, path, input).await;
        assert_eq!(actual, status, "{method} {path}: {body}");
        body
    }

    async fn campaign(&self) -> Uuid {
        let campaign = self
            .expect(
                "POST",
                "/api/v1/campaigns",
                json!({"name":"Glass Table"}),
                StatusCode::CREATED,
            )
            .await;
        campaign["id"].as_str().unwrap().parse().unwrap()
    }
}

async fn fixtures(db: &PgPool) -> (Actor, Actor, Actor, String) {
    grimoria_storage::migrate(db.connect_options().to_url_lossy().as_str())
        .await
        .unwrap();
    let app = router(
        StatusService::new(ReleaseInfo {
            version: "test".into(),
            revision: "fixture".into(),
        }),
        db.clone(),
        Path::new("."),
    );
    let dm = Actor::new(&app, db).await;
    let owner = Actor::new(&app, db).await;
    let other_dm = Actor::new(&app, db).await;
    let campaign = dm.campaign().await;
    owner.member(db, campaign).await;
    (dm, owner, other_dm, format!("/api/v1/campaigns/{campaign}"))
}

fn wounded_transcription(item_id: Uuid) -> Value {
    json!({
        "level":7,
        "abilityScores":{"strength":17,"dexterity":9,"constitution":15,"intelligence":11,"wisdom":14,"charisma":20},
        "hitPoints":{"current":16,"maximum":48,"temporary":2},
        "resources":[
            {"id":Uuid::new_v4(),"kind":"spellSlot","slotLevel":2,"current":1,"maximum":3},
            {"id":Uuid::new_v4(),"kind":"pactSlot","slotLevel":4,"current":0,"maximum":2},
            {"id":Uuid::new_v4(),"kind":"custom","name":"Fiamma","current":1,"maximum":4}
        ],
        "coins":{"cp":3,"sp":19,"ep":1,"gp":237,"pp":0},
        "items":[{"id":item_id,"name":"Lanterna d’ossidiana","description":"Dono per il salvataggio del villaggio.","quantity":1}],
        "effects":[{"id":Uuid::new_v4(),"name":"Accecato","description":"Fino all’alba."}],
        "corrections":[{"id":Uuid::new_v4(),"label":"Bonus al tiro salvezza","value":"+2 assegnato al tavolo."}],
        "references":[]
    })
}

async fn save_draft(actor: &Actor, base: &str, transcription: Value) -> (String, Value) {
    let drafts = format!("{base}/builder/drafts");
    let draft = actor
        .expect(
            "POST",
            &drafts,
            json!({"mode":"transcription","name":"Ari"}),
            StatusCode::CREATED,
        )
        .await;
    let draft_path = format!("{drafts}/{}", draft["id"].as_str().unwrap());
    let saved = actor.expect("PUT", &draft_path, json!({
        "revision":draft["revision"],"name":draft["name"],"build":draft["build"],"transcription":transcription
    }), StatusCode::OK).await;
    (draft_path, saved)
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn activation_preserves_the_existing_level_seven_sheet_exactly(db: PgPool) {
    let (_, owner, _, base) = fixtures(&db).await;
    let input = wounded_transcription(Uuid::new_v4());
    let (path, saved) = save_draft(&owner, &base, input.clone()).await;
    let activation = format!("{path}/activate");
    let command = json!({"revision":saved["revision"]});
    let sheet = owner
        .expect("POST", &activation, command.clone(), StatusCode::CREATED)
        .await;
    assert_eq!(sheet["state"], input);
    let read = format!("{base}/characters/{}/sheet", sheet["id"].as_str().unwrap());
    let _ = owner.request("POST", &activation, command).await;
    let stored = owner
        .expect("GET", &read, Value::Null, StatusCode::OK)
        .await;
    assert_eq!(stored, sheet);
    let count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM grimoria.characters WHERE account_id=$1 AND status='active'",
    )
    .bind(owner.id)
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(count, 1);
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn catalog_publication_is_dm_only_retry_safe_and_keeps_the_possession(db: PgPool) {
    let (dm, owner, outsider, base) = fixtures(&db).await;
    let id = Uuid::new_v4();
    let input = wounded_transcription(id);
    let (path, saved) = save_draft(&owner, &base, input).await;
    let sheet = owner
        .expect(
            "POST",
            &format!("{path}/activate"),
            json!({"revision":saved["revision"]}),
            StatusCode::CREATED,
        )
        .await;
    let character = sheet["id"].as_str().unwrap();
    let endpoint = format!("{base}/characters/{character}/transcription/items/{id}/definition");
    owner
        .expect("POST", &endpoint, Value::Null, StatusCode::FORBIDDEN)
        .await;
    assert!(matches!(
        outsider.request("POST", &endpoint, Value::Null).await.0,
        StatusCode::FORBIDDEN | StatusCode::NOT_FOUND
    ));
    let other_campaign = outsider.campaign().await;
    let wrong_scope = format!(
        "/api/v1/campaigns/{other_campaign}/characters/{character}/transcription/items/{id}/definition"
    );
    outsider
        .expect("POST", &wrong_scope, Value::Null, StatusCode::NOT_FOUND)
        .await;

    let (first, second) = tokio::join!(
        dm.expect("POST", &endpoint, Value::Null, StatusCode::OK),
        dm.expect("POST", &endpoint, Value::Null, StatusCode::OK)
    );
    assert_ne!(first["created"], second["created"]);
    assert_eq!(first["reference"], second["reference"]);
    let reference = &first["reference"];
    let catalog = format!("{base}/catalog");
    let lock = dm
        .expect(
            "GET",
            &format!("{catalog}/lock"),
            Value::Null,
            StatusCode::OK,
        )
        .await;
    assert!(
        lock["available"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["id"] == reference["releaseId"])
    );
    dm.expect(
        "PUT",
        &format!("{catalog}/lock"),
        json!({"ruleset":"2024","releaseIds":[reference["releaseId"]]}),
        StatusCode::OK,
    )
    .await;
    let detail = dm
        .expect(
            "GET",
            &format!(
                "{catalog}/entries/{}?lang=it",
                reference["entryId"].as_str().unwrap()
            ),
            Value::Null,
            StatusCode::OK,
        )
        .await;
    assert_eq!(detail["kind"], "item");
    assert_eq!(detail["name"], "Lanterna d’ossidiana");
    assert_eq!(
        detail["description"],
        "Dono per il salvataggio del villaggio."
    );
    let stored = owner
        .expect(
            "GET",
            &format!("{base}/characters/{character}/sheet"),
            Value::Null,
            StatusCode::OK,
        )
        .await;
    assert_eq!(stored, sheet);
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn activation_pins_visible_exact_item_references_and_rejects_a_stale_revision(db: PgPool) {
    let (dm, owner, _, base) = fixtures(&db).await;
    let catalog = format!("{base}/catalog");
    let entry = json!({
        "id":"item.quartz.lantern","kind":"item","source":"quartz","revision":1,"visibility":"public",
        "translations":{"en":{"name":"Quartz Lantern","description":"An existing catalog item."}},
        "relations":[],"data":{}
    });
    let draft = dm
        .expect(
            "POST",
            &format!("{catalog}/drafts"),
            json!({"entry":entry}),
            StatusCode::CREATED,
        )
        .await;
    let publish = dm.expect("POST", &format!("{catalog}/publish"), json!({
        "drafts":[{"id":draft["id"],"version":draft["version"]}],"scope":"campaign",
        "manifest":{"id":"fixture.quartz","version":"1.0.0","name":"Quartz",
            "schemaVersion":1,"sources":[{"id":"quartz","name":"Quartz","edition":"system","family":"quartz"}],
            "languages":["en"],"dependencies":[]}
    }), StatusCode::OK).await;
    dm.expect(
        "PUT",
        &format!("{catalog}/lock"),
        json!({
            "ruleset":"2024","releaseIds":[publish["releaseId"]]
        }),
        StatusCode::OK,
    )
    .await;
    let reference = json!({"packId":"fixture.quartz","packVersion":"1.0.0","entryId":"item.quartz.lantern","revision":1});
    let mut invalid = reference.clone();
    invalid["revision"] = json!(2);
    let mut input = wounded_transcription(Uuid::new_v4());
    input["items"][0]["reference"] = invalid;
    let (path, saved) = save_draft(&owner, &base, input.clone()).await;
    let (status, error) = owner
        .request(
            "POST",
            &format!("{path}/activate"),
            json!({"revision":saved["revision"]}),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{error}");

    input["items"][0]["reference"] = reference.clone();
    input["items"][0]["name"] = json!("");
    input["effects"][0]["reference"] = reference.clone();
    input["effects"][0]["name"] = json!("");
    input["references"] = json!([reference.clone()]);
    let saved = owner.expect("PUT", &path, json!({
        "revision":saved["revision"],"name":saved["name"],"build":saved["build"],"transcription":input
    }), StatusCode::OK).await;
    let sheet = owner
        .expect(
            "POST",
            &format!("{path}/activate"),
            json!({"revision":saved["revision"]}),
            StatusCode::CREATED,
        )
        .await;
    let references = sheet["references"].as_array().unwrap();
    assert_eq!(references.len(), 1);
    for (field, value) in reference.as_object().unwrap() {
        assert_eq!(&references[0][field], value);
    }
    assert_eq!(references[0]["releaseId"], publish["releaseId"]);
    assert_eq!(sheet["state"]["items"][0]["quantity"], 1);
    assert_eq!(sheet["state"]["items"][0]["name"], "");
    assert_eq!(sheet["state"]["effects"][0]["name"], "");
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn transcription_records_proficiency_and_preserves_partial_unknown_ranks(db: PgPool) {
    let (_, owner, outsider, base) = fixtures(&db).await;
    let mut input = wounded_transcription(Uuid::new_v4());
    input["proficiencyRanks"] = json!({
        "skill.perception":"expertise",
        "skill.arcana":"half",
        "skill.persuasion":"proficient",
        "skill.insight":"none",
        "saving-throw.wis":"proficient",
        "saving-throw.dex":"none"
    });
    let (path, saved) = save_draft(&owner, &base, input.clone()).await;
    for invalid in [
        json!({"skill.invented":"proficient"}),
        json!({"saving-throw.con":"expertise"}),
        json!({"saving-throw.str":"half"}),
    ] {
        let mut bad = input.clone();
        bad["proficiencyRanks"] = invalid;
        owner
            .expect(
                "PUT",
                &path,
                json!({
                    "revision":saved["revision"],"name":saved["name"],"build":saved["build"],
                    "transcription":bad
                }),
                StatusCode::BAD_REQUEST,
            )
            .await;
    }

    let activation = format!("{path}/activate");
    let command = json!({"revision":saved["revision"]});
    let sheet = owner
        .expect("POST", &activation, command.clone(), StatusCode::CREATED)
        .await;
    assert_eq!(
        sheet["state"]["proficiencyRanks"],
        input["proficiencyRanks"]
    );
    let stats = &sheet["runtimeStatistics"];
    assert_eq!(
        stats["values"]["skill.perception"]["value"].as_f64(),
        Some(8.0)
    );
    assert_eq!(
        stats["values"]["perception.passive"]["value"].as_f64(),
        Some(18.0)
    );
    assert_eq!(stats["proficiencyRanks"]["skill.perception"], "expertise");
    assert_eq!(stats["values"]["skill.arcana"]["value"].as_f64(), Some(1.0));
    assert_eq!(
        stats["values"]["skill.persuasion"]["value"].as_f64(),
        Some(8.0)
    );
    assert_eq!(
        stats["values"]["skill.insight"]["value"].as_f64(),
        Some(2.0)
    );
    assert_eq!(
        stats["values"]["saving-throw.wis"]["value"].as_f64(),
        Some(5.0)
    );
    assert_eq!(
        stats["values"]["saving-throw.dex"]["value"].as_f64(),
        Some(-1.0)
    );
    assert!(
        stats["values"]["skill.perception"]["contributions"]
            .as_array()
            .unwrap()
            .iter()
            .any(|value| value["description"] == "Trascrizione · Maestria")
    );
    assert!(
        stats["unverifiedChecks"]
            .as_array()
            .unwrap()
            .contains(&json!("skill.stealth"))
    );
    assert!(
        !stats["unverifiedChecks"]
            .as_array()
            .unwrap()
            .contains(&json!("perception.passive"))
    );

    let sheet_path = format!("{base}/characters/{}/sheet", sheet["id"].as_str().unwrap());
    let _ = owner.request("POST", &activation, command).await;
    assert_eq!(
        owner
            .expect("GET", &sheet_path, Value::Null, StatusCode::OK)
            .await,
        sheet
    );
    assert_ne!(
        outsider.request("GET", &sheet_path, Value::Null).await.0,
        StatusCode::OK
    );
}
