use axum::{
    Router,
    body::{Body, to_bytes},
    http::{Method, Request, StatusCode, header},
};
use serde_json::{Value, json};
use sqlx::{ConnectOptions, PgPool};
use tower::ServiceExt;
use uuid::Uuid;

#[path = "builder_lifecycle/reserve_grants.rs"]
mod reserve_grants;

struct Actor {
    id: Uuid,
    cookie: String,
}

async fn account(db: &PgPool, campaign: Option<(Uuid, &str)>, role: &str) -> Actor {
    let id = Uuid::new_v4();
    let token = format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
    sqlx::query(
        "INSERT INTO grimoria.accounts (id, username, name, role, password_hash)
        VALUES ($1, $2, 'Persona sintetica', $3, 'unused')",
    )
    .bind(id)
    .bind(id.to_string())
    .bind(role)
    .execute(db)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO grimoria.sessions (token_hash, account_id, expires_at)
        VALUES (sha256(convert_to($1, 'UTF8')), $2, now() + interval '1 day')",
    )
    .bind(&token)
    .bind(id)
    .execute(db)
    .await
    .unwrap();
    if let Some((campaign, role)) = campaign {
        enroll(db, campaign, id, role).await;
    }
    let cookie_name = if grimoria_server::platform::secure_cookies() {
        "__Host-grimoria_session"
    } else {
        "grimoria_session"
    };
    Actor {
        id,
        cookie: format!("{cookie_name}={token}"),
    }
}

async fn enroll(db: &PgPool, campaign: Uuid, account: Uuid, role: &str) {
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

async fn request(
    app: &Router,
    actor: &Actor,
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
                .header(header::COOKIE, &actor.cookie)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(body.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
    let value = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap()
    };
    (status, value)
}

struct Fixture {
    app: Router,
    campaign: Uuid,
    dm: Actor,
    player: Actor,
    other: Actor,
    release: Uuid,
    state: Value,
    build: Value,
}

impl Fixture {
    async fn new(db: &PgPool) -> Self {
        Self::with_pack(db, |_| {}).await
    }

    async fn with_pack(db: &PgPool, customize: impl FnOnce(&mut Value)) -> Self {
        grimoria_storage::migrate(db.connect_options().to_url_lossy().as_str())
            .await
            .unwrap();
        let app = grimoria_server::platform::router(db.clone());
        let campaign = Uuid::new_v4();
        let dm = account(db, None, "owner").await;
        sqlx::query(
            "INSERT INTO grimoria.campaigns (id, name, owner_id)
              VALUES ($1, 'Tavolo sintetico', $2)",
        )
        .bind(campaign)
        .bind(dm.id)
        .execute(db)
        .await
        .unwrap();
        enroll(db, campaign, dm.id, "dm").await;
        let player = account(db, Some((campaign, "player")), "member").await;
        let other = account(db, Some((campaign, "player")), "member").await;
        let mut pack: Value = serde_json::from_str(include_str!(
            "../../../contracts/compendium/domains/lantern-atlas.fixture.json"
        ))
        .unwrap();
        let spellcasting = json!({
            "ability": "wis",
            "slots": [{"level": 1, "progression": {"target": "progression.lantern.margin"}}],
            "contribution": {"divisor": 1, "rounding": "down"}
        });
        let entries = pack["entries"].as_array_mut().unwrap();
        let keeper = &mut entries
            .iter_mut()
            .find(|entry| entry["id"] == "class.lantern.keeper")
            .unwrap()["data"];
        keeper["spellcasting"] = spellcasting.clone();
        keeper["levels"][0]["choices"] = json!([
            {"id":"learn","min":1,"max":1,"options":[
                {"id":"fan","entry":{"target":"spell.lantern.fan"},"choices":[
                    {"id":"fragment","min":1,"max":1,"options":[
                        {"id":"memory","grants":[{"kind":"rule","description":"An option tied to the old spell"}]}
                    ]}
                ]}
            ]},
            {"id":"remember","min":1,"max":1,"options":[
                {"id":"keepsake","grants":[{"kind":"rule","description":"An independent prior option"}]}
            ]}
        ]);
        keeper["levels"][1]["features"] = json!([{"target":"trait.lantern.corner"}]);
        keeper["levels"][1]["replacements"] = json!([{
            "id":"renew","kind":"spell","options":[{"id":"pool","entry":{"target":"spell.lantern.pool"}}]
        }]);
        keeper["levels"][7]["grants"] = json!([
            {"kind":"modifier","modifier":{"stat":"ability.con","operation":"add","value":2}}
        ]);
        entries.push(json!({
            "id": "class.lantern.scribe",
            "kind": "class",
            "source": "lantern",
            "revision": 1,
            "visibility": "public",
            "translations": {"en": {"name": "Lantern Scribe", "description": "A synthetic class."}},
            "data": {"hitDie": "d6", "spellcasting": spellcasting, "levels": [
                {"level": 1, "features": [{"target": "trait.lantern.corner"}]}
            ]},
            "relations": []
        }));
        customize(&mut pack);
        let (status, installed) = request(
            &app,
            &dm,
            Method::POST,
            "/api/v1/admin/catalog/install",
            pack,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{installed}");
        let release = serde_json::from_value(installed["releaseId"].clone()).unwrap();
        let (status, locked) = request(
            &app,
            &dm,
            Method::PUT,
            &format!("/api/v1/campaigns/{campaign}/catalog/lock"),
            json!({"ruleset":"2024","releaseIds":[release]}),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{locked}");
        let state = json!({"level":1,"hitPoints":{"current":0,"maximum":12,"temporary":2},
            "resources":[
                {"id":Uuid::new_v4(),"kind":"custom","name":"Dono","current":1,"maximum":3},
                {"id":Uuid::new_v4(),"kind":"spellSlot","slotLevel":1,"current":1,"maximum":2}
            ],
            "coins":{"cp":0,"sp":0,"ep":0,"gp":71,"pp":0},
            "items":[{"id":Uuid::new_v4(),"name":"Ricordo","description":"Dal Dungeon Master","quantity":1}],
            "effects":[{"id":Uuid::new_v4(),"name":"Morente","description":"Esito da determinare"}],
            "corrections":[],"references":[]});
        let build = json!({"classes":[reference("class.lantern.keeper")]});
        Self {
            app,
            campaign,
            dm,
            player,
            other,
            release,
            state,
            build,
        }
    }

    async fn sheet(&self, db: &PgPool) -> Uuid {
        let id = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO grimoria.characters (id, campaign_id, account_id, name, status)
            VALUES ($1, $2, $3, 'Presenza', 'active')",
        )
        .bind(id)
        .bind(self.campaign)
        .bind(self.player.id)
        .execute(db)
        .await
        .unwrap();
        sqlx::query("INSERT INTO grimoria.character_sheets (character_id, campaign_id, account_id, mode, build, state)
            VALUES ($1, $2, $3, 'transcription', $4, $5)").bind(id).bind(self.campaign).bind(self.player.id)
            .bind(&self.build).bind(&self.state).execute(db).await.unwrap();
        sqlx::query(
            "INSERT INTO grimoria.character_sheet_history
            (character_id, campaign_id, revision, actor_id, action, details)
            VALUES ($1, $2, 1, $3, 'activated', '{}')",
        )
        .bind(id)
        .bind(self.campaign)
        .bind(self.player.id)
        .execute(db)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO grimoria.catalog_references
            (id, campaign_id, account_id, character_id, consumer, release_id, entry_id, revision)
            VALUES ($1, $2, $3, $4, $5, $6, 'class.lantern.keeper', 1)",
        )
        .bind(Uuid::new_v4())
        .bind(self.campaign)
        .bind(self.player.id)
        .bind(id)
        .bind(format!("character:{id}"))
        .bind(self.release)
        .execute(db)
        .await
        .unwrap();
        id
    }

    fn characters(&self) -> String {
        format!("/api/v1/campaigns/{}/characters", self.campaign)
    }

    async fn read_sheet(&self, character: Uuid) -> Value {
        let (status, sheet) = request(
            &self.app,
            &self.player,
            Method::GET,
            &format!("{}/{character}/sheet", self.characters()),
            Value::Null,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{sheet}");
        sheet
    }

    async fn death(
        &self,
        actor: &Actor,
        character: Uuid,
        revision: i32,
        action: &str,
    ) -> (StatusCode, Value) {
        request(
            &self.app,
            actor,
            Method::POST,
            &format!("{}/{character}/death", self.characters()),
            json!({"revision":revision,"action":action}),
        )
        .await
    }

    async fn advance(
        &self,
        actor: &Actor,
        character: Uuid,
        action: &str,
        body: Value,
    ) -> (StatusCode, Value) {
        request(
            &self.app,
            actor,
            Method::POST,
            &format!("{}/{character}/advancement/{action}", self.characters()),
            body,
        )
        .await
    }
}

fn reference(entry_id: &str) -> Value {
    json!({"packId":"synthetic.lantern","packVersion":"1.0.0","entryId":entry_id,"revision":1})
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn discard_requires_the_creation_visit_and_preserves_a_concurrent_save_or_override(
    db: PgPool,
) {
    let fixture = Fixture::new(&db).await;
    let drafts = format!("/api/v1/campaigns/{}/builder/drafts", fixture.campaign);
    let characters = format!("/api/v1/campaigns/{}/characters", fixture.campaign);
    let legacy = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO grimoria.characters (id,campaign_id,account_id,name,status)
         VALUES ($1,$2,$3,'Personaggio da completare','inactive')",
    )
    .bind(legacy)
    .bind(fixture.campaign)
    .bind(fixture.player.id)
    .execute(&db)
    .await
    .unwrap();
    let (status, draft) = request(
        &fixture.app,
        &fixture.player,
        Method::POST,
        &drafts,
        json!({"mode":"guided","provisional":true,"legacyCharacterId":legacy}),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{draft}");
    let id = draft["id"].as_str().unwrap();
    let path = format!("{drafts}/{id}");
    let discard = format!("{path}/provisional");
    let body = json!({"revision":draft["revision"],"discardToken":draft["discardToken"]});
    assert!(body["discardToken"].is_string());
    let (_, read) = request(&fixture.app, &fixture.player, Method::GET, &path, json!({})).await;
    assert!(read.get("discardToken").is_none());
    let (_, list) = request(
        &fixture.app,
        &fixture.player,
        Method::GET,
        &drafts,
        json!({}),
    )
    .await;
    assert!(
        list["drafts"]
            .as_array()
            .unwrap()
            .iter()
            .all(|draft| draft.get("discardToken").is_none())
    );
    let (status, _) = request(
        &fixture.app,
        &fixture.other,
        Method::DELETE,
        &discard,
        body.clone(),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, _) = request(
        &fixture.app,
        &fixture.dm,
        Method::DELETE,
        &discard,
        body.clone(),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = request(
        &fixture.app,
        &fixture.player,
        Method::DELETE,
        &discard,
        json!({"revision":draft["revision"],"discardToken":Uuid::new_v4()}),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    for _ in 0..2 {
        let (status, _) = request(
            &fixture.app,
            &fixture.player,
            Method::DELETE,
            &discard,
            body.clone(),
        )
        .await;
        assert_eq!(status, StatusCode::NO_CONTENT);
    }
    let (status, _) = request(&fixture.app, &fixture.player, Method::GET, &path, json!({})).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (_, roster) = request(
        &fixture.app,
        &fixture.player,
        Method::GET,
        &characters,
        json!({}),
    )
    .await;
    assert_eq!(roster["characters"][0]["id"], json!(legacy));

    for changed_by_dm in [false, true] {
        let (_, draft) = request(
            &fixture.app,
            &fixture.player,
            Method::POST,
            &drafts,
            json!({"mode":"guided","provisional":true}),
        )
        .await;
        let path = format!("{drafts}/{}", draft["id"].as_str().unwrap());
        let discard = format!("{path}/provisional");
        let (status, changed) = if changed_by_dm {
            request(&fixture.app, &fixture.dm, Method::POST, &format!("{path}/overrides"),
                json!({"revision":draft["revision"],"kind":"armor-class","value":15,"reason":"Annotata al tavolo"})).await
        } else {
            request(
                &fixture.app,
                &fixture.player,
                Method::PUT,
                &path,
                json!({
                    "revision":draft["revision"],"name":"","build":{},"wizardStep":"species",
                }),
            )
            .await
        };
        assert_eq!(
            status,
            if changed_by_dm {
                StatusCode::CREATED
            } else {
                StatusCode::OK
            },
            "{changed}"
        );
        let (status, _) = request(
            &fixture.app,
            &fixture.player,
            Method::DELETE,
            &discard,
            json!({"revision":draft["revision"],"discardToken":draft["discardToken"]}),
        )
        .await;
        assert_eq!(status, StatusCode::CONFLICT);
        let (_, read) = request(&fixture.app, &fixture.player, Method::GET, &path, json!({})).await;
        assert_eq!(
            read["revision"].as_i64().unwrap(),
            draft["revision"].as_i64().unwrap() + 1
        );
    }
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn canonically_persists_structured_profile_numbers(db: PgPool) {
    let fixture = Fixture::new(&db).await;
    let drafts = format!("/api/v1/campaigns/{}/builder/drafts", fixture.campaign);
    let (status, draft) = request(
        &fixture.app,
        &fixture.player,
        Method::POST,
        &drafts,
        json!({"mode":"guided","name":"Cenerino"}),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{draft}");
    let path = format!("{drafts}/{}", draft["id"].as_str().unwrap());
    let mut revision = draft["revision"].as_i64().unwrap();
    let long_decimal = format!("1.{}", "0".repeat(16_400));
    for (number, age) in [("0e999999999999999999999999", 0), ("1.0", 1), ("1e0", 1)] {
        let body = format!(
            r#"{{"revision":{revision},"name":"Cenerino","build":{{"profile":{{"age":{{"value":{number},"unit":"year"}},"height":{{"value":{long_decimal},"unit":"cm"}},"weight":{{"value":170,"unit":"lb"}}}}}}}}"#
        );
        let (status, saved) = request(
            &fixture.app,
            &fixture.player,
            Method::PUT,
            &path,
            serde_json::from_str(&body).unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{number}: {saved}");
        revision = saved["revision"].as_i64().unwrap();
        let (status, reopened) = request(
            &fixture.app,
            &fixture.player,
            Method::GET,
            &path,
            Value::Null,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{reopened}");
        let expected = json!({"value":age,"unit":"year"});
        assert_eq!(saved["build"]["profile"]["age"], expected);
        assert_eq!(reopened["build"]["profile"]["age"], expected);
        assert_eq!(
            reopened["build"]["profile"]["height"]["value"].as_f64(),
            Some(1.0)
        );
        assert_eq!(reopened["build"]["profile"]["weight"]["value"], 170);
    }
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn character_profile_survives_draft_reopening_and_respects_sheet_visibility(db: PgPool) {
    let fixture = Fixture::new(&db).await;
    let drafts = format!("/api/v1/campaigns/{}/builder/drafts", fixture.campaign);
    let (status, draft) = request(
        &fixture.app,
        &fixture.player,
        Method::POST,
        &drafts,
        json!({"mode":"transcription"}),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{draft}");
    let path = format!("{drafts}/{}", draft["id"].as_str().unwrap());
    let profile = json!({
        "gender":"Non binario","alignment":"segue soltanto il suo giuramento","age":"  Cent’anni  ",
        "height":"alto come una porta","weight":"55 kg","eyes":"Azzurri","skin":"Bronzea",
        "hair":"Argento","appearance":"Porta un mantello di velluto.",
        "backstory":"**Memoria di Cenerino**\n\n- Una lettera\n- Una lanterna",
        "personalityTraits":"Colleziona lettere.","ideals":"Verità.",
        "bonds":"Registro d’archivio/Lanterna@Rive@1895@1",
        "flaws":"Non sa mantenere un segreto."
    });
    let body = json!({
        "revision":draft["revision"],"name":"Cenerino",
        "build":{"profile":profile},
        "transcription":{"level":1,"hitPoints":{"current":9,"maximum":9}}
    });
    let mut too_long = body.clone();
    too_long["build"]["profile"]["eyes"] = json!("a".repeat(101));
    let (status, problem) =
        request(&fixture.app, &fixture.player, Method::PUT, &path, too_long).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{problem}");
    let mut invalid_text = body.clone();
    invalid_text["build"]["profile"]["backstory"] = json!("Testo\0nullo");
    let (status, problem) = request(
        &fixture.app,
        &fixture.player,
        Method::POST,
        &format!("{path}/evaluate"),
        invalid_text,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{problem}");

    let mut wrong_unit = body.clone();
    wrong_unit["build"]["profile"]["height"] = json!({"value": 166.5, "unit": "kg"});
    let (status, problem) = request(
        &fixture.app,
        &fixture.player,
        Method::PUT,
        &path,
        wrong_unit,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{problem}");
    assert_eq!(problem["error"]["code"], "invalid_profile_height");

    let (status, saved) = request(
        &fixture.app,
        &fixture.player,
        Method::PUT,
        &path,
        body.clone(),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(saved["build"]["profile"], profile);
    for actor in [&fixture.player, &fixture.dm] {
        let (status, reopened) =
            request(&fixture.app, actor, Method::GET, &path, Value::Null).await;
        assert_eq!(status, StatusCode::OK, "{reopened}");
        assert_eq!(reopened["build"]["profile"], profile);
        let (status, summaries) =
            request(&fixture.app, actor, Method::GET, &drafts, Value::Null).await;
        assert_eq!(status, StatusCode::OK, "{summaries}");
        assert!(summaries["drafts"][0]["build"].get("profile").is_none());
    }

    let mut edited = body;
    edited["revision"] = saved["revision"].clone();
    edited["name"] = json!("Cenerino del Porto");
    edited["build"] = saved["build"].clone();
    let (status, saved) = request(&fixture.app, &fixture.player, Method::PUT, &path, edited).await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(saved["build"]["profile"], profile);

    let (status, active) = request(
        &fixture.app,
        &fixture.player,
        Method::POST,
        &format!("{path}/activate"),
        json!({"revision":saved["revision"]}),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{active}");
    assert_eq!(active["status"], "active");
    assert_eq!(active["build"]["profile"], profile);
    let character = serde_json::from_value::<Uuid>(active["id"].clone()).unwrap();
    let sheet = format!("{}/{character}/sheet", fixture.characters());
    assert_eq!(
        fixture.read_sheet(character).await["build"]["profile"],
        profile
    );
    let (status, dm_copy) =
        request(&fixture.app, &fixture.dm, Method::GET, &sheet, Value::Null).await;
    assert_eq!(status, StatusCode::OK, "{dm_copy}");
    assert_eq!(dm_copy["build"]["profile"], profile);

    for path in [&path, &sheet] {
        let (status, problem) =
            request(&fixture.app, &fixture.other, Method::GET, path, Value::Null).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{problem}");
    }
    let (status, people) = request(
        &fixture.app,
        &fixture.other,
        Method::GET,
        &format!("/api/v1/campaigns/{}/people", fixture.campaign),
        Value::Null,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{people}");
    let public = people["people"]
        .as_array()
        .unwrap()
        .iter()
        .find(|person| person["accountId"] == json!(fixture.player.id))
        .unwrap();
    assert!(public.get("characterName").is_none());
    assert!(!people.to_string().contains("Memoria di Cenerino"));

    sqlx::query(
        "INSERT INTO grimoria.characters (id,campaign_id,account_id,name,status)
         VALUES (gen_random_uuid(),$1,$2,'Personaggio destinatario','active')",
    )
    .bind(fixture.campaign)
    .bind(fixture.other.id)
    .execute(&db)
    .await
    .unwrap();
    let (status, revelation) = request(
        &fixture.app,
        &fixture.player,
        Method::POST,
        &format!("{}/{character}/reveal", fixture.characters()),
        json!({"audience":"campaign"}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{revelation}");
    let (_, people) = request(
        &fixture.app,
        &fixture.other,
        Method::GET,
        &format!("/api/v1/campaigns/{}/people", fixture.campaign),
        Value::Null,
    )
    .await;
    let public = people["people"]
        .as_array()
        .unwrap()
        .iter()
        .find(|person| person["accountId"] == json!(fixture.player.id))
        .unwrap();
    assert_eq!(public["characterName"], "Cenerino del Porto");
    assert!(!people.to_string().contains("Memoria di Cenerino"));
    let (status, problem) = request(
        &fixture.app,
        &fixture.other,
        Method::GET,
        &sheet,
        Value::Null,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{problem}");
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn only_the_dm_can_finalize_a_pending_death_and_free_the_active_slot(db: PgPool) {
    let fixture = Fixture::new(&db).await;
    let character = fixture.sheet(&db).await;
    let before = fixture.read_sheet(character).await;
    assert_eq!(before["status"], "active");
    assert!(before["build"].get("profile").is_none());
    assert_eq!(before["state"]["hitPoints"]["current"], 0);
    assert_eq!(before["references"][0]["entryId"], "class.lantern.keeper");
    assert_eq!(
        fixture.death(&fixture.dm, character, 1, "finalize").await.0,
        StatusCode::CONFLICT
    );
    assert_eq!(
        fixture
            .death(&fixture.player, character, 1, "declare")
            .await
            .0,
        StatusCode::FORBIDDEN
    );
    assert_ne!(
        request(
            &fixture.app,
            &fixture.player,
            Method::POST,
            &format!("{}/{character}/archive", fixture.characters()),
            json!({})
        )
        .await
        .0,
        StatusCode::OK
    );

    let (status, pending) = fixture.death(&fixture.dm, character, 1, "declare").await;
    assert_eq!(status, StatusCode::OK, "{pending}");
    assert_eq!(pending["lifecycle"]["deathState"], "pending");
    assert_eq!(pending["status"], "active");
    assert_eq!(pending["revision"], 2);
    let (status, reversed) = fixture.death(&fixture.dm, character, 2, "reverse").await;
    assert_eq!(status, StatusCode::OK, "{reversed}");
    assert_eq!(reversed["status"], "active");
    assert_eq!(reversed["lifecycle"]["deathState"], "alive");

    let (_, second) = fixture.death(&fixture.dm, character, 3, "declare").await;
    assert_eq!(second["lifecycle"]["deathState"], "pending");
    assert_eq!(
        fixture.death(&fixture.dm, character, 2, "finalize").await.0,
        StatusCode::CONFLICT
    );
    let (first, retry) = tokio::join!(
        fixture.death(&fixture.dm, character, 4, "finalize"),
        fixture.death(&fixture.dm, character, 4, "finalize"),
    );
    assert_eq!(first.0, StatusCode::OK, "{}", first.1);
    assert_eq!(retry, first);
    let archived = fixture.read_sheet(character).await;
    assert_eq!(archived["status"], "archived");
    assert_eq!(archived["lifecycle"]["deathState"], "finalized");
    assert_eq!(archived["state"], before["state"]);
    assert_eq!(archived["build"], before["build"]);
    assert_eq!(archived["references"], before["references"]);
    assert_eq!(archived["history"].as_array().unwrap().len(), 5);
    assert_eq!(
        fixture.death(&fixture.dm, character, 5, "reverse").await.0,
        StatusCode::CONFLICT
    );
    assert_eq!(
        request(
            &fixture.app,
            &fixture.other,
            Method::GET,
            &format!("{}/{character}/sheet", fixture.characters()),
            Value::Null
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );

    let drafts = format!("/api/v1/campaigns/{}/builder/drafts", fixture.campaign);
    let (status, draft) = request(
        &fixture.app,
        &fixture.player,
        Method::POST,
        &drafts,
        json!({"name":"Nuova presenza","mode":"transcription"}),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{draft}");
    let draft_path = format!("{drafts}/{}", draft["id"].as_str().unwrap());
    let (status, draft) = request(
        &fixture.app,
        &fixture.player,
        Method::PUT,
        &draft_path,
        json!({"revision":draft["revision"],"name":"Nuova presenza","build":{},
            "transcription":{"level":1,"hitPoints":{"current":9,"maximum":9}}}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{draft}");
    let (status, active) = request(
        &fixture.app,
        &fixture.player,
        Method::POST,
        &format!("{draft_path}/activate"),
        json!({"revision":draft["revision"]}),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{active}");
    assert_eq!(active["status"], "active");
    assert_eq!(fixture.read_sheet(character).await, archived);
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn advancement_unlock_preserves_spent_slots_and_cannot_be_applied_twice(db: PgPool) {
    let fixture = Fixture::new(&db).await;
    let character = fixture.sheet(&db).await;
    let profile = json!({
        "backstory": "Un ricordo del primo livello.",
        "age": "Cent’anni",
        "height": "alto come una porta",
        "weight": "leggero come una piuma",
        "alignment": "segue soltanto il suo giuramento"
    });
    sqlx::query("UPDATE grimoria.character_sheets SET build=build || jsonb_build_object('profile',$2::jsonb) WHERE character_id=$1")
        .bind(character)
        .bind(&profile)
        .execute(&db)
        .await
        .unwrap();
    let mut next = fixture.build.clone();
    next["classes"]
        .as_array_mut()
        .unwrap()
        .push(reference("class.lantern.scribe"));
    next["hpRolls"] = json!({"2":4});

    let mut body = json!({
        "revision":1, "advancementId":Uuid::new_v4(), "build":next, "constitutionModifier":2
    });
    assert_eq!(
        fixture
            .advance(&fixture.player, character, "complete", body.clone())
            .await
            .0,
        StatusCode::CONFLICT
    );
    assert_eq!(
        fixture
            .advance(&fixture.player, character, "unlock", json!({"revision":1}))
            .await
            .0,
        StatusCode::FORBIDDEN
    );
    let (status, unlocked) = fixture
        .advance(&fixture.dm, character, "unlock", json!({"revision":1}))
        .await;
    assert_eq!(status, StatusCode::OK, "{unlocked}");
    assert_eq!(unlocked["revision"], 2);
    assert_eq!(unlocked["state"]["level"], 1);
    assert_eq!(unlocked["lifecycle"]["advancement"]["fromLevel"], 1);
    assert_eq!(unlocked["lifecycle"]["advancement"]["toLevel"], 2);
    body["revision"] = json!(2);
    body["advancementId"] = unlocked["lifecycle"]["advancement"]["id"].clone();

    assert_eq!(
        fixture
            .advance(&fixture.other, character, "preview", body.clone())
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    let mut tampered = body.clone();
    tampered["build"]["classes"][0] = reference("class.lantern.scribe");
    assert_eq!(
        fixture
            .advance(&fixture.player, character, "complete", tampered)
            .await
            .0,
        StatusCode::BAD_REQUEST
    );
    let (status, preview) = fixture
        .advance(&fixture.player, character, "preview", body.clone())
        .await;
    assert_eq!(status, StatusCode::OK, "{preview}");
    assert_eq!(preview["evaluation"]["complete"], true, "{preview}");
    assert_eq!(preview["state"]["hitPoints"]["maximum"], 18);
    assert_eq!(preview["state"]["resources"][1]["current"], 2);
    assert_eq!(preview["state"]["resources"][1]["maximum"], 3);
    assert_eq!(fixture.read_sheet(character).await["state"], fixture.state);

    let (first, retry) = tokio::join!(
        fixture.advance(&fixture.player, character, "complete", body.clone()),
        fixture.advance(&fixture.player, character, "complete", body.clone())
    );
    assert_eq!(first.0, StatusCode::OK, "{}", first.1);
    assert_eq!(retry, first);
    let sheet = first.1;
    assert_eq!(sheet["revision"], 3);
    assert_eq!(sheet["build"]["profile"], profile);
    assert!(sheet["lifecycle"]["advancement"].is_null());
    assert_eq!(sheet["state"]["level"], 2);
    assert_eq!(
        sheet["state"]["hitPoints"],
        json!({"current":0,"maximum":18,"temporary":2})
    );
    for field in ["coins", "items", "effects", "corrections", "references"] {
        assert_eq!(sheet["state"][field], fixture.state[field]);
    }
    assert_eq!(
        sheet["state"]["resources"][0],
        fixture.state["resources"][0]
    );
    assert_eq!(
        sheet["state"]["resources"][1]["id"],
        fixture.state["resources"][1]["id"]
    );
    assert_eq!(
        sheet["evaluation"]["classLevels"].as_array().unwrap().len(),
        2
    );
    assert_eq!(sheet["evaluation"]["levels"][1]["classLevel"], 1);
    assert_eq!(
        sheet["evaluation"]["levels"][1]["class"]["entryId"],
        "class.lantern.scribe"
    );
    assert!(
        sheet["references"]
            .as_array()
            .unwrap()
            .iter()
            .any(|entry| entry["entryId"] == "class.lantern.keeper")
    );
    assert!(
        sheet["references"]
            .as_array()
            .unwrap()
            .iter()
            .any(|entry| entry["entryId"] == "class.lantern.scribe")
    );
    assert_eq!(sheet["history"].as_array().unwrap().len(), 3);

    body["constitutionModifier"] = json!(1);
    assert_eq!(
        fixture
            .advance(&fixture.player, character, "complete", body)
            .await
            .0,
        StatusCode::CONFLICT
    );
    assert_eq!(
        fixture
            .advance(&fixture.dm, character, "unlock", json!({"revision":1}))
            .await
            .1["revision"],
        3
    );
    assert!(fixture.read_sheet(character).await["lifecycle"]["advancement"].is_null());
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL"]
async fn advancement_preserves_operational_inventory_after_legacy_import(db: PgPool) {
    let f = Fixture::new(&db).await;
    let character = f.sheet(&db).await;
    let bag = format!("{}/{character}/inventory", f.characters());
    let read = || request(&f.app, &f.dm, Method::GET, &bag, Value::Null);
    let (status, initial) = read().await;
    assert_eq!(status, StatusCode::OK, "{initial}");
    let old = &initial["items"][0];
    let operations = [
        json!({"kind":"correctItem","itemId":old["id"],"expectedItemRevision":old["revision"],"quantity":0,"reason":"Oggetto perso prima del passaggio di livello"}),
        json!({"kind":"assign","reward":{"kind":"grantItem","distribution":"each","quantity":2,"item":{"name":"Gettone del santuario"},"reason":"Ricompensa prima del passaggio di livello"}}),
        json!({"kind":"walletEntry","direction":"debit","coins":{"gp":11},"reason":"Spesa prima del passaggio di livello"}),
    ];
    for operation in operations {
        let (_, inventory) = read().await;
        let command = json!({"commandId":Uuid::new_v4(),"protocolVersion":1,"expectedRevision":inventory["revision"],
            "expectedSessionId":inventory["sessionId"],"expectedMembershipEpoch":inventory["membershipEpoch"],"operation":operation});
        let (status, result) = request(&f.app, &f.dm, Method::POST, &bag, command).await;
        assert_eq!(status, StatusCode::OK, "{result}");
    }
    let (_, before) = read().await;
    assert_eq!(before["wallet"]["gp"], 60);
    assert_eq!(before["items"].as_array().unwrap().len(), 1);
    assert_eq!(before["items"][0]["quantity"], 2);
    let (status, unlocked) = f
        .advance(
            &f.dm,
            character,
            "unlock",
            json!({"revision":before["revision"]}),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{unlocked}");
    let mut next = f.build.clone();
    next["classes"]
        .as_array_mut()
        .unwrap()
        .push(reference("class.lantern.scribe"));
    next["hpRolls"] = json!({"2":4});
    let command = json!({"revision":unlocked["revision"], "advancementId":unlocked["lifecycle"]["advancement"]["id"],
        "build":next,"constitutionModifier":2});
    let (status, advanced) = f.advance(&f.player, character, "complete", command).await;
    assert_eq!(status, StatusCode::OK, "{advanced}");
    assert_eq!(advanced["state"]["level"], 2);
    let (_, after) = read().await;
    assert_eq!(after["items"], before["items"]);
    assert_eq!(after["wallet"], before["wallet"]);
    let projected = &f.read_sheet(character).await["state"];
    assert_eq!(projected["items"].as_array().unwrap().len(), 1);
    assert_eq!(projected["items"][0]["id"], before["items"][0]["id"]);
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn advancement_resolves_active_subclass_of_pinned_historical_class(db: PgPool) {
    let mut fixture = Fixture::with_pack(&db, |pack| {
        pack["manifest"]["sources"][0]["edition"] = json!("2014");
        pack["manifest"]["sources"][0]["family"] = json!("phb");
    })
    .await;
    fixture.state["level"] = json!(4);
    let keeper = reference("class.lantern.keeper");
    fixture.build["classes"] = json!(vec![keeper.clone(); 4]);
    let character = fixture.sheet(&db).await;

    let install = |pack| {
        request(
            &fixture.app,
            &fixture.dm,
            Method::POST,
            "/api/v1/admin/catalog/install",
            pack,
        )
    };
    let (status, newer) = install(json!({
        "manifest":{"schemaVersion":1,"id":"synthetic.new-atlas","name":"New Atlas","version":"1.0.0",
            "sources":[{"id":"new-atlas","name":"New Atlas","edition":"2024","family":"phb"}],
            "languages":["en"],"dependencies":[]},
        "entries":[{"id":"feature.new-atlas.marker","kind":"feature","source":"new-atlas","revision":1,
            "visibility":"public","translations":{"en":{"name":"Marker","description":"A synthetic feature."}},
            "data":{},"relations":[]}]
    })).await;
    assert_eq!(status, StatusCode::OK, "{newer}");
    let subclass_id = "subclass.supplement.margin-reader";
    let (status, supplement) = install(json!({
        "manifest":{"schemaVersion":1,"id":"synthetic.supplement","name":"Atlas Supplement","version":"1.0.0",
            "sources":[{"id":"supplement","name":"Atlas Supplement","edition":"2014","family":"atlas"}],
            "languages":["en"],"dependencies":[{"id":"synthetic.lantern","version":"1.0.0"}]},
        "entries":[{"id":subclass_id,"kind":"subclass","source":"supplement","revision":1,"visibility":"public",
            "translations":{"en":{"name":"Margin Reader","description":"A synthetic subclass."}},
            "data":{"parent":{"target":"class.lantern.keeper"},"levels":[{"level":5}]},"relations":[]}]
    })).await;
    assert_eq!(status, StatusCode::OK, "{supplement}");

    let campaign = format!("/api/v1/campaigns/{}", fixture.campaign);
    let lock_path = format!("{campaign}/catalog/lock");
    let lock = |releases, expected| {
        request(
            &fixture.app,
            &fixture.dm,
            Method::PUT,
            &lock_path,
            json!({"ruleset":"2024","releaseIds":releases,"expectedReleaseIds":expected}),
        )
    };
    let mixed = json!([fixture.release, newer["releaseId"], supplement["releaseId"]]);
    let without_supplement = json!([fixture.release, newer["releaseId"]]);
    let (status, locked) = lock(mixed.clone(), json!([fixture.release])).await;
    assert_eq!(status, StatusCode::OK, "{locked}");

    let drafts = format!("{campaign}/builder/drafts");
    let (status, draft) = request(
        &fixture.app,
        &fixture.player,
        Method::POST,
        &drafts,
        json!({"mode":"guided"}),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{draft}");
    let draft_id = draft["id"].as_str().unwrap();
    let (status, fresh) = request(
        &fixture.app,
        &fixture.player,
        Method::PUT,
        &format!("{drafts}/{draft_id}"),
        json!({"revision":draft["revision"],"name":"New Keeper","targetLevel":1,"build":{"classes":[keeper]}}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{fresh}");
    assert_eq!(fresh["evaluation"]["complete"], false);
    assert!(
        fresh["evaluation"]["issues"]
            .as_array()
            .unwrap()
            .iter()
            .any(|issue| issue["path"] == "/classes/0"),
        "{fresh}"
    );

    let (status, unlocked) = fixture
        .advance(&fixture.dm, character, "unlock", json!({"revision":1}))
        .await;
    assert_eq!(status, StatusCode::OK, "{unlocked}");
    let command = json!({"revision":unlocked["revision"],"advancementId":unlocked["lifecycle"]["advancement"]["id"],
        "build":{"classes":vec![keeper; 5]},"constitutionModifier":2});
    let preview = || fixture.advance(&fixture.player, character, "preview", command.clone());
    let option = |view: &Value| {
        view["evaluation"]["choices"]
            .as_array()
            .unwrap()
            .iter()
            .find_map(|group| {
                group["options"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|option| {
                        option["available"] == true && option["entry"]["entryId"] == subclass_id
                    })
                    .map(|option| {
                        (
                            group["id"].as_str().unwrap().to_owned(),
                            option["id"].clone(),
                        )
                    })
            })
    };
    let (status, available) = preview().await;
    assert_eq!(status, StatusCode::OK, "{available}");
    let (choice, selection) =
        option(&available).expect("active supplement offered for pinned class");

    let (status, revoked) = lock(without_supplement.clone(), mixed.clone()).await;
    assert_eq!(status, StatusCode::OK, "{revoked}");
    let (status, hidden) = preview().await;
    assert_eq!(status, StatusCode::OK, "{hidden}");
    assert!(option(&hidden).is_none(), "{hidden}");

    let (status, restored) = lock(mixed, without_supplement).await;
    assert_eq!(status, StatusCode::OK, "{restored}");
    let mut selected = command;
    selected["build"]["choices"] = json!({(choice):[selection]});
    let (status, completed) = fixture
        .advance(&fixture.player, character, "complete", selected)
        .await;
    assert_eq!(status, StatusCode::OK, "{completed}");
    assert_eq!(completed["state"]["level"], 5);
    assert!(
        completed["references"]
            .as_array()
            .unwrap()
            .iter()
            .any(|entry| {
                entry["entryId"] == subclass_id && entry["releaseId"] == supplement["releaseId"]
            }),
        "{completed}"
    );
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn a_declared_spell_replacement_preserves_other_choices_and_historical_pins(db: PgPool) {
    let mut fixture = Fixture::new(&db).await;
    let class_key = "class.lantern.keeper@synthetic.lantern@1.0.0@1";
    let learn = format!("{class_key}/levels/{class_key}/1/learn");
    let remember = format!("{class_key}/levels/{class_key}/1/remember");
    let fragment = format!("{class_key}/{learn}/fan/fragment");
    fixture.build["choices"] =
        json!({(&learn):["fan"],(&remember):["keepsake"],(&fragment):["memory"]});
    let character = fixture.sheet(&db).await;
    sqlx::query(
        "INSERT INTO grimoria.catalog_references
        (id,campaign_id,account_id,character_id,consumer,release_id,entry_id,revision)
        VALUES ($1,$2,$3,$4,$5,$6,'spell.lantern.fan',1)",
    )
    .bind(Uuid::new_v4())
    .bind(fixture.campaign)
    .bind(fixture.player.id)
    .bind(character)
    .bind(format!("character:{character}"))
    .bind(fixture.release)
    .execute(&db)
    .await
    .unwrap();

    let (status, unlocked) = fixture
        .advance(&fixture.dm, character, "unlock", json!({"revision":1}))
        .await;
    assert_eq!(status, StatusCode::OK, "{unlocked}");
    let mut candidate = fixture.build.clone();
    candidate["classes"]
        .as_array_mut()
        .unwrap()
        .push(reference("class.lantern.keeper"));
    let mut input = json!({"revision":2,
        "advancementId":unlocked["lifecycle"]["advancement"]["id"],
        "build":candidate, "constitutionModifier":0});
    let (status, preview) = fixture
        .advance(&fixture.player, character, "preview", input.clone())
        .await;
    assert_eq!(status, StatusCode::OK, "{preview}");
    let replacement = preview["evaluation"]["replacements"]
        .as_array()
        .unwrap()
        .iter()
        .find(|replacement| replacement["level"] == 2)
        .unwrap();
    let id = replacement["id"].as_str().unwrap();
    input["build"]["replacements"] =
        json!({(id):{"choiceId":learn,"oldOption":"fan","newOption":"unknown"}});
    assert_eq!(
        fixture
            .advance(&fixture.player, character, "complete", input.clone())
            .await
            .0,
        StatusCode::BAD_REQUEST
    );
    input["build"]["replacements"][id]["newOption"] = json!("pool");
    let (status, preview) = fixture
        .advance(&fixture.player, character, "preview", input.clone())
        .await;
    assert_eq!(status, StatusCode::OK, "{preview}");
    assert_eq!(preview["evaluation"]["complete"], true, "{preview}");
    let replacements = preview["evaluation"]["appliedReplacements"]
        .as_array()
        .unwrap();
    assert_eq!(replacements.len(), 1);
    assert_eq!(replacements[0]["removed"]["entryId"], "spell.lantern.fan");
    assert_eq!(replacements[0]["acquired"]["entryId"], "spell.lantern.pool");
    let additions = preview["additions"].as_array().unwrap();
    assert!(
        additions
            .iter()
            .any(|grant| grant["benefit"]["entry"]["entryId"] == "trait.lantern.corner")
    );
    assert!(
        !additions
            .iter()
            .any(|grant| grant["benefit"]["entry"]["entryId"] == "spell.lantern.pool")
    );

    let (status, advanced) = fixture
        .advance(&fixture.player, character, "complete", input)
        .await;
    assert_eq!(status, StatusCode::OK, "{advanced}");
    assert_eq!(advanced["build"]["choices"][&remember], json!(["keepsake"]));
    assert!(advanced["build"]["choices"].get(&fragment).is_none());
    assert_eq!(
        advanced["history"][2]["details"]["retiredChoices"][&fragment],
        json!(["memory"])
    );
    assert_eq!(advanced["build"]["replacements"][id]["newOption"], "pool");
    assert_eq!(advanced["evaluation"]["classLevels"][0]["level"], 2);
    let refs = advanced["references"].as_array().unwrap();
    assert!(
        refs.iter()
            .any(|entry| entry["entryId"] == "spell.lantern.fan")
    );
    assert!(
        refs.iter()
            .any(|entry| entry["entryId"] == "spell.lantern.pool")
    );
    assert!(
        !advanced["evaluation"]["grants"]
            .as_array()
            .unwrap()
            .iter()
            .any(|grant| grant["benefit"]["entry"]["entryId"] == "spell.lantern.fan")
    );
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn a_transcript_can_supply_class_levels_and_keeps_new_ability_gains(db: PgPool) {
    let mut fixture = Fixture::new(&db).await;
    fixture.build = json!({});
    fixture.state["level"] = json!(7);
    fixture.state["hitPoints"] = json!({"current":17,"maximum":50,"temporary":2});
    fixture.state["abilityScores"] = json!({
        "strength":17,"dexterity":9,"constitution":14,"intelligence":11,"wisdom":14,"charisma":20
    });
    let character = fixture.sheet(&db).await;
    let class = reference("class.lantern.keeper");
    let mut revision = 1;
    let mut maximum = 65;
    for level in [8, 9] {
        let (status, unlocked) = fixture
            .advance(
                &fixture.dm,
                character,
                "unlock",
                json!({"revision":revision}),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "{unlocked}");
        let (status, advanced) = fixture
            .advance(
                &fixture.player,
                character,
                "complete",
                json!({
                    "revision":unlocked["revision"],
                    "advancementId":unlocked["lifecycle"]["advancement"]["id"],
                    "build":{"classes":vec![class.clone(); level]},
                }),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "{advanced}");
        assert_eq!(advanced["evaluation"]["classLevels"][0]["level"], level);
        assert_eq!(advanced["state"]["abilityScores"]["constitution"], 16);
        assert_eq!(
            advanced["state"]["hitPoints"],
            json!({"current":17,"maximum":maximum,"temporary":2})
        );
        for field in ["coins", "items", "effects"] {
            assert_eq!(advanced["state"][field], fixture.state[field]);
        }
        revision += 2;
        maximum += 8;
    }
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn preview_keeps_concealed_operational_entries_out_of_the_response(db: PgPool) {
    let mut fixture = Fixture::new(&db).await;
    fixture.state["items"].as_array_mut().unwrap().push(json!({
        "id":Uuid::new_v4(),"name":"Un armadio riservato","description":"Dettaglio riservato","quantity":1,
        "reference":reference("item.lantern.case")
    }));
    let character = fixture.sheet(&db).await;
    // Model a catalog entry whose current visibility no longer allows the owner
    // to see a formerly recorded attachment. The persisted state still holds it.
    sqlx::query(
        "UPDATE grimoria.catalog_entries SET visibility = 'dm'
        WHERE release_id = $1 AND entry_id = 'item.lantern.case'",
    )
    .bind(fixture.release)
    .execute(&db)
    .await
    .unwrap();
    let (_, unlocked) = fixture
        .advance(&fixture.dm, character, "unlock", json!({"revision":1}))
        .await;
    let body = json!({
        "revision":unlocked["revision"], "advancementId":unlocked["lifecycle"]["advancement"]["id"],
        "build":{"classes":[reference("class.lantern.keeper"), reference("class.lantern.scribe")]},
        "constitutionModifier":0
    });
    let (status, preview) = fixture
        .advance(&fixture.player, character, "preview", body.clone())
        .await;
    assert_eq!(status, StatusCode::OK, "{preview}");
    assert_eq!(preview["evaluation"]["complete"], true);
    assert_eq!(preview["state"]["items"].as_array().unwrap().len(), 1);
    assert!(!preview.to_string().contains("Dettaglio riservato"));
    let (status, updated) = fixture
        .advance(&fixture.player, character, "complete", body)
        .await;
    assert_eq!(status, StatusCode::OK, "{updated}");
    assert_eq!(updated["state"]["items"].as_array().unwrap().len(), 1);
    let persisted: Value =
        sqlx::query_scalar("SELECT state FROM grimoria.character_sheets WHERE character_id=$1")
            .bind(character)
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!(persisted["items"], fixture.state["items"]);
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn activating_a_draft_rejects_an_always_prepared_spell_in_the_optional_quota(db: PgPool) {
    let fixture = Fixture::with_pack(&db, |pack| {
        let entries = pack["entries"].as_array_mut().unwrap();
        let named = |id: &str| entries.iter().position(|row| row["id"] == id).unwrap();
        let keeper = named("class.lantern.keeper");
        let background = named("background.lantern.lamplighter");
        let mut prepared = entries[named("progression.lantern.margin")].clone();
        prepared["id"] = json!("progression.lantern.preparation");
        prepared["data"]["levels"] = json!([{"level":1,"maximum":1}]);
        entries.push(prepared);
        entries[background]["data"]
            .as_object_mut()
            .unwrap()
            .remove("abilityOptions");
        let data = &mut entries[keeper]["data"];
        data["levels"][0].as_object_mut().unwrap().remove("choices");
        data["levels"][0]["grants"] = json!([{
            "kind":"entry", "entry":{"target":"spell.lantern.fan"},
            "preparedFor":{"target":"class.lantern.keeper"}
        }]);
        data["spellcasting"]["prepared"] = json!({"target":"progression.lantern.preparation"});
        data["spellcasting"]["list"] = json!({"entries":[
            {"target":"spell.lantern.fan"}, {"target":"spell.lantern.pool"}
        ]});
    })
    .await;
    let drafts = format!("/api/v1/campaigns/{}/builder/drafts", fixture.campaign);
    let (status, draft) = request(
        &fixture.app,
        &fixture.player,
        Method::POST,
        &drafts,
        json!({"mode":"guided","name":"Brina"}),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{draft}");
    let draft_path = format!("{drafts}/{}", draft["id"].as_str().unwrap());
    let mut body = json!({"revision":draft["revision"], "name":"Brina", "targetLevel":1, "build":{
        "classes":[reference("class.lantern.keeper")],
        "species":reference("species.lantern.vellum"),
        "background":reference("background.lantern.lamplighter"),
        "abilities":{"method":"standard-array","scores":{"str":8,"dex":15,"con":14,"int":13,"wis":12,"cha":10}}
    }});
    let (status, preview) = request(
        &fixture.app,
        &fixture.player,
        Method::POST,
        &format!("{draft_path}/evaluate"),
        body.clone(),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{preview}");
    let evaluation = &preview["evaluation"];
    assert_eq!(
        evaluation["alwaysPreparedSpells"].as_array().unwrap().len(),
        1
    );
    assert_eq!(
        evaluation["alwaysPreparedSpells"][0]["entry"],
        reference("spell.lantern.fan")
    );
    let prepared = evaluation["choices"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["label"] == "Incantesimi preparati")
        .unwrap();
    assert_eq!(prepared["min"], 1);
    let options = prepared["options"].as_array().unwrap();
    let automatic = options
        .iter()
        .find(|row| row["entry"]["entryId"] == "spell.lantern.fan")
        .unwrap();
    let eligible = options
        .iter()
        .find(|row| row["entry"]["entryId"] == "spell.lantern.pool")
        .unwrap();
    assert_eq!(automatic["available"], false);
    assert_eq!(eligible["available"], true);

    let choice = prepared["id"].as_str().unwrap();
    body["build"]["choices"] = json!({ (choice): [automatic["id"].clone()] });
    let (status, saved) = request(
        &fixture.app,
        &fixture.player,
        Method::PUT,
        &draft_path,
        body.clone(),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    let activate = format!("{draft_path}/activate");
    let (status, problem) = request(
        &fixture.app,
        &fixture.player,
        Method::POST,
        &activate,
        json!({"revision":saved["revision"]}),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{problem}");

    body["revision"] = saved["revision"].clone();
    body["build"]["choices"] = json!({ (choice): [eligible["id"].clone()] });
    let (status, saved) = request(
        &fixture.app,
        &fixture.player,
        Method::PUT,
        &draft_path,
        body,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    let (status, sheet) = request(
        &fixture.app,
        &fixture.player,
        Method::POST,
        &activate,
        json!({"revision":saved["revision"]}),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{sheet}");
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn guided_background_policy_keeps_only_the_exact_saved_legacy_selection(db: PgPool) {
    let fixture = Fixture::with_pack(&db, |pack| {
        pack["manifest"]["sources"].as_array_mut().unwrap().extend([
            json!({"id":"earlier","name":"Earlier Stories","edition":"2014","family":"earlier"}),
            json!({"id":"third-party","name":"Third-party Fiction","edition":"2014","family":"other"}),
            json!({"id":"current","name":"Current Stories","edition":"2024","family":"current"}),
        ]);
        let entries = pack["entries"].as_array_mut().unwrap();
        for (source, slug, name, visibility, data) in [
            ("earlier", "weaver", "Earlier Weaver", "public", json!({"grants":[{
                "kind":"rule","description":"An independent tradition."
            }]})),
            ("third-party", "baker", "Earlier Baker", "public", json!({})),
            ("current", "rider", "Current Rider", "public", json!({})),
            ("current", "maker", "Current Maker", "public", json!({"originAbilityIncreases":"none"})),
            ("earlier", "private", "Unrevealed Story", "dm", json!({})),
        ] {
            entries.push(json!({
                "id":format!("background.{source}.{slug}"),"kind":"background","source":source,
                "revision":1,"visibility":visibility,"translations":{"en":{"name":name,"description":"Fictional background."}},
                "data":data,"relations":[]
            }));
        }
        entries.push(json!({
            "id":"feat.current.footwork","kind":"feat","source":"current","revision":1,
            "visibility":"public","translations":{"en":{"name":"Footwork","description":"Fictional feat."}},
            "data":{"category":"origin"},"relations":[]
        }));
    }).await;
    let campaign = format!("/api/v1/campaigns/{}", fixture.campaign);
    let base = format!("{campaign}/builder/drafts");
    let mut authored = Vec::new();
    for (slug, compatible) in [("binder", "2024"), ("recorder", "historical")] {
        let (status, draft) = request(
            &fixture.app,
            &fixture.dm,
            Method::POST,
            &format!("{campaign}/catalog/drafts"),
            json!({"entry":{
                "id":format!("background.authored.{slug}"),"kind":"background","source":"authored",
                "visibility":"public", "revision":1,"relations":[],
                "translations":{"en":{"name":slug,"description":"Fictional homebrew background."}},
                "data":{"guidedCompatibility":compatible,
                    "modifiers":[{"stat":"ability.wis","operation":"add","value":1}]}
            }}),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "{draft}");
        authored.push(json!({"id":draft["id"],"version":draft["version"]}));
    }
    let (status, published) = request(&fixture.app, &fixture.dm, Method::POST,
        &format!("{campaign}/catalog/publish"), json!({
            "drafts":authored,"scope":"campaign",
            "manifest":{"schemaVersion":1,"id":"synthetic.authored","version":"1.0.0","name":"Authored Fiction",
                "sources":[{"id":"authored","name":"Authored Fiction","edition":"2024","family":"authored"}],
                "languages":["en"],"dependencies":[]}
        })).await;
    assert_eq!(status, StatusCode::OK, "{published}");
    let (status, locked) = request(
        &fixture.app,
        &fixture.dm,
        Method::PUT,
        &format!("{campaign}/catalog/lock"),
        json!({"ruleset":"2024","releaseIds":[fixture.release,published["releaseId"]]}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{locked}");
    let (status, page) = request(
        &fixture.app,
        &fixture.player,
        Method::GET,
        &format!("{campaign}/builder/catalog?kind=background"),
        Value::Null,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{page}");
    let entries = page["entries"].as_array().unwrap();
    let eligibility = |id: &str| {
        entries
            .iter()
            .find(|row| row["reference"]["entryId"] == id)
            .map(|row| row["guidedSelectable"].as_bool().unwrap_or(true))
    };
    assert_eq!(eligibility("background.earlier.weaver"), Some(false));
    assert_eq!(eligibility("background.third-party.baker"), Some(false));
    assert_eq!(eligibility("background.current.rider"), Some(false));
    assert_eq!(eligibility("background.current.maker"), Some(true));
    assert_eq!(eligibility("background.earlier.private"), None);
    assert_eq!(eligibility("background.authored.binder"), Some(true));
    assert_eq!(eligibility("background.authored.recorder"), Some(false));
    assert!(
        entries
            .iter()
            .all(|entry| entry.get("_backgroundPolicy").is_none())
    );
    let (status, detail) = request(
        &fixture.app,
        &fixture.player,
        Method::GET,
        &format!(
            "{campaign}/catalog/entries/background.earlier.weaver?releaseId={}&revision=1",
            fixture.release
        ),
        Value::Null,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{detail}");

    let (status, draft) = request(
        &fixture.app,
        &fixture.player,
        Method::POST,
        &base,
        json!({"mode":"guided","name":"Riva"}),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{draft}");
    let url = format!("{base}/{}", draft["id"].as_str().unwrap());
    let (status, compatible) = request(&fixture.app, &fixture.player, Method::POST,
        &format!("{url}/evaluate"), json!({"revision":draft["revision"],"name":"Riva","build":{
            "background":{"entryId":"background.authored.binder","packId":"synthetic.authored",
                "packVersion":"1.0.0","revision":1},
            "abilities":{"method":"standard-array","scores":{"str":15,"dex":14,"con":13,"int":12,"wis":10,"cha":8}}
        }})).await;
    assert_eq!(status, StatusCode::OK, "{compatible}");
    assert_eq!(
        compatible["evaluation"]["stats"]["values"]["ability.wis"]["value"],
        11.0
    );
    let mut change = json!({"revision":draft["revision"],"name":"Riva","build":{
        "background":reference("background.earlier.weaver")
    }});
    let (status, preview) = request(
        &fixture.app,
        &fixture.player,
        Method::POST,
        &format!("{url}/evaluate"),
        change.clone(),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{preview}");
    assert!(
        preview["evaluation"]["issues"]
            .as_array()
            .unwrap()
            .iter()
            .any(|issue| issue["path"] == "/background"
                && issue["code"] == "guided_background_unavailable")
    );
    for _ in 0..2 {
        let (status, rejected) = request(
            &fixture.app,
            &fixture.player,
            Method::PUT,
            &url,
            change.clone(),
        )
        .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{rejected}");
        assert_eq!(rejected["error"]["code"], "guided_background_unavailable");
    }
    let (_, reopened) = request(
        &fixture.app,
        &fixture.player,
        Method::GET,
        &url,
        Value::Null,
    )
    .await;
    assert_eq!(reopened["revision"], draft["revision"]);
    assert!(reopened["build"]["background"].is_null());

    let old_choices = json!({
        "background.earlier.weaver@synthetic.lantern@1.0.0@1/background/origin-ability-increases":["str-2-dex-1"],
        "background.earlier.weaver@synthetic.lantern@1.0.0@1/background/origin-feat":[
            "feat.current.footwork@synthetic.lantern@1.0.0@1"
        ]
    });
    sqlx::query("UPDATE grimoria.builder_drafts SET build=$2 WHERE id=$1")
        .bind(Uuid::parse_str(draft["id"].as_str().unwrap()).unwrap())
        .bind(json!({"background": reference("background.earlier.weaver"), "choices":old_choices}))
        .execute(&db)
        .await
        .unwrap();
    let (status, reopened) = request(
        &fixture.app,
        &fixture.player,
        Method::GET,
        &url,
        Value::Null,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{reopened}");
    assert_eq!(reopened["build"]["choices"], old_choices);
    assert!(
        reopened["evaluation"]["grants"]
            .as_array()
            .unwrap()
            .iter()
            .any(|grant| grant["benefit"]["entry"]["entryId"] == "feat.current.footwork")
    );

    change["build"]["background"] = reference("background.current.maker");
    change["build"]["choices"] = old_choices;
    let (status, saved) = request(
        &fixture.app,
        &fixture.player,
        Method::PUT,
        &url,
        change.clone(),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(saved["build"]["background"], change["build"]["background"]);
    assert_eq!(saved["build"]["choices"], json!({}));
    assert!(
        saved["evaluation"]["choices"]
            .as_array()
            .unwrap()
            .is_empty()
    );

    change["revision"] = saved["revision"].clone();
    change["build"]["background"] = reference("background.earlier.weaver");
    let (status, rejected) = request(
        &fixture.app,
        &fixture.player,
        Method::PUT,
        &url,
        change.clone(),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{rejected}");
    change["build"]["background"] = reference("background.earlier.private");
    let (status, rejected) =
        request(&fixture.app, &fixture.player, Method::PUT, &url, change).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{rejected}");
    assert!(!rejected.to_string().contains("Unrevealed"));
    assert!(!rejected.to_string().contains("background.earlier.private"));

    let (status, transcribed) = request(
        &fixture.app,
        &fixture.other,
        Method::POST,
        &base,
        json!({"mode":"transcription","name":"Marea"}),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{transcribed}");
    let transcription_url = format!("{base}/{}", transcribed["id"].as_str().unwrap());
    let (status, transcribed) = request(
        &fixture.app,
        &fixture.other,
        Method::PUT,
        &transcription_url,
        json!({"revision":transcribed["revision"],"name":"Marea","transcription":fixture.state,
            "build":{"background":reference("background.earlier.weaver")}}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{transcribed}");
    let (status, sheet) = request(
        &fixture.app,
        &fixture.other,
        Method::POST,
        &format!("{transcription_url}/activate"),
        json!({"revision":transcribed["revision"]}),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{sheet}");
    assert_eq!(
        sheet["build"]["background"],
        reference("background.earlier.weaver")
    );
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn species_grant_diagnostics_respect_the_locked_release_and_revoked_visibility(db: PgPool) {
    let mut updated = Value::Null;
    let fixture = Fixture::with_pack(&db, |pack| {
        pack["manifest"]["sources"].as_array_mut().unwrap().extend([
            json!({"id":"old","name":"Earlier Stories","edition":"2014","family":"phb"}),
            json!({"id":"current","name":"Current Stories","edition":"2024","family":"phb"}),
        ]);
        let entries = pack["entries"].as_array_mut().unwrap();
        for (edition, kind, slug, visibility) in [
            ("old", "proficiency", "secret-tool", "public"),
            ("old", "language", "forgotten-words", "public"),
            ("current", "proficiency", "trade-tool", "dm"),
            ("current", "language", "town-words", "public"),
        ] {
            entries.push(json!({
                "id":format!("{kind}.{edition}.{slug}"),"kind":kind,"source":edition,
                "revision":1,"visibility":visibility,"translations":{"en":{"name":slug,"description":"Fictional origin benefit."}},
                "data":{},"relations":[]
            }));
        }
        entries.push(json!({
            "id":"background.current.maker","kind":"background","source":"current","revision":1,
            "visibility":"public","translations":{"en":{"name":"Maker","description":"Fictional background."}},
            "data":{"originAbilityIncreases":"none"},"relations":[]
        }));
        let species = entries.iter_mut().find(|row| row["id"] == "species.lantern.vellum").unwrap();
        species["data"]["grants"] = json!([
            {"kind":"proficiency","entry":{"target":"proficiency.old.secret-tool"}},
            {"kind":"proficiency","entry":{"target":"language.old.forgotten-words"}},
        ]);
        let scribe = entries.iter_mut().find(|row| row["id"] == "class.lantern.scribe").unwrap();
        scribe["data"].as_object_mut().unwrap().remove("spellcasting");
        updated = pack.clone();
        updated["manifest"]["version"] = json!("1.1.0");
        let entries = updated["entries"].as_array_mut().unwrap();
        // All links in this new edition resolve to the new revision of their targets.
        for entry in entries.iter_mut() {
            entry["revision"] = json!(entry["revision"].as_u64().unwrap() + 1);
        }
        let species = entries.iter_mut().find(|row| row["id"] == "species.lantern.vellum").unwrap();
        species["data"]["grants"] = json!([
            {"kind":"proficiency","entry":{"target":"proficiency.current.trade-tool"}},
            {"kind":"proficiency","entry":{"target":"language.current.town-words"}},
        ]);
    }).await;
    let campaign = format!("/api/v1/campaigns/{}", fixture.campaign);
    let base = format!("{campaign}/builder/drafts");
    let (status, draft) = request(
        &fixture.app,
        &fixture.player,
        Method::POST,
        &base,
        json!({"mode":"guided","name":"Riva"}),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{draft}");
    let url = format!("{base}/{}", draft["id"].as_str().unwrap());
    let mut change = json!({"revision":draft["revision"],"name":"Riva","build":{
        "species":reference("species.lantern.vellum"),"background":reference("background.current.maker"),
        "classes":[reference("class.lantern.scribe")],
        "abilities":{"method":"standard-array","scores":{"str":15,"dex":14,"con":13,"int":12,"wis":10,"cha":8}}
    }});
    let (status, before) = request(
        &fixture.app,
        &fixture.player,
        Method::PUT,
        &url,
        change.clone(),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{before}");
    let evaluation = &before["evaluation"];
    assert_eq!(evaluation["complete"], false);
    let issues = evaluation["issues"].as_array().unwrap();
    assert_eq!(issues.len(), 1, "{evaluation}");
    assert_eq!(issues[0]["path"], "species");
    assert_eq!(issues[0]["code"], "grant_unavailable");
    assert_eq!(issues[0]["count"], 2);
    assert!(!before.to_string().contains("secret-tool"));
    assert!(!before.to_string().contains("forgotten-words"));
    let (status, incomplete) = request(
        &fixture.app,
        &fixture.player,
        Method::POST,
        &format!("{url}/activate"),
        json!({"revision":before["revision"]}),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{incomplete}");

    let (status, installed) = request(
        &fixture.app,
        &fixture.dm,
        Method::POST,
        "/api/v1/admin/catalog/install",
        updated,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{installed}");
    let release: Uuid = serde_json::from_value(installed["releaseId"].clone()).unwrap();
    let (status, locked) = request(
        &fixture.app,
        &fixture.dm,
        Method::PUT,
        &format!("{campaign}/catalog/lock"),
        json!({"ruleset":"2024","releaseIds":[release]}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{locked}");
    sqlx::query("INSERT INTO grimoria.catalog_entry_revelations(campaign_id,account_id,release_id,entry_id,membership_joined_at)
        SELECT campaign_id,account_id,$3,'proficiency.current.trade-tool',joined_at FROM grimoria.memberships
        WHERE campaign_id=$1 AND account_id=$2")
        .bind(fixture.campaign).bind(fixture.player.id).bind(release).execute(&db).await.unwrap();

    change["revision"] = before["revision"].clone();
    for selected in ["species", "background"] {
        change["build"][selected]["packVersion"] = json!("1.1.0");
        change["build"][selected]["revision"] = json!(2);
    }
    change["build"]["classes"][0]["packVersion"] = json!("1.1.0");
    change["build"]["classes"][0]["revision"] = json!(2);
    let (status, saved) = request(&fixture.app, &fixture.player, Method::PUT, &url, change).await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(saved["evaluation"]["complete"], true, "{saved}");
    let grants = saved["evaluation"]["grants"].as_array().unwrap();
    for expected in [
        "proficiency.current.trade-tool",
        "language.current.town-words",
    ] {
        assert_eq!(
            grants
                .iter()
                .filter(|grant| grant["benefit"]["entry"]["entryId"] == expected)
                .count(),
            1
        );
    }

    sqlx::query("DELETE FROM grimoria.catalog_entry_revelations WHERE campaign_id=$1 AND account_id=$2 AND release_id=$3")
        .bind(fixture.campaign).bind(fixture.player.id).bind(release).execute(&db).await.unwrap();
    let (status, revoked) = request(
        &fixture.app,
        &fixture.player,
        Method::GET,
        &url,
        Value::Null,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{revoked}");
    assert_eq!(revoked["evaluation"]["complete"], false);
    let issues = revoked["evaluation"]["issues"].as_array().unwrap();
    assert_eq!(issues.len(), 1);
    assert_eq!(issues[0]["count"], 1);
    assert!(!revoked.to_string().contains("trade-tool"));
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn origin_rules_refresh_a_legacy_draft_and_preserve_an_active_snapshot(db: PgPool) {
    let fixture =
        Fixture::with_pack(&db, |pack| {
            pack["manifest"]["sources"].as_array_mut().unwrap().push(json!({
            "id": "earlier", "name": "Earlier Stories", "edition": "2014", "family": "stories"
        }));
            let entries = pack["entries"].as_array_mut().unwrap();
            entries
                .iter_mut()
                .find(|row| row["id"] == "background.lantern.lamplighter")
                .unwrap()["data"]
                .as_object_mut()
                .unwrap()
                .remove("abilityOptions");
            entries.push(json!({
            "id": "species.earlier.willow", "kind": "species", "source": "earlier", "revision": 1,
            "visibility": "public",
            "translations": {"en": {"name": "Willowfolk", "description": "A synthetic species."}},
            "data": {"abilityOptions": [{"choose": 1, "abilities": ["str", "wis"], "increase": 2}]},
            "relations": []
        }));
        })
        .await;
    let species_choice =
        "species.earlier.willow@synthetic.lantern@1.0.0@1/species/ability-increase-1";
    let class_choice = "class.lantern.keeper@synthetic.lantern@1.0.0@1";
    let learn = format!("{class_choice}/levels/{class_choice}/1/learn");
    let remember = format!("{class_choice}/levels/{class_choice}/1/remember");
    let fragment = format!("{class_choice}/{learn}/fan/fragment");
    let original_choices = json!({
        species_choice: ["str"],
        (learn.as_str()): ["fan"],
        fragment: ["memory"],
        remember: ["keepsake"]
    });
    let old_build = json!({
        "classes": [reference("class.lantern.keeper")],
        "species": reference("species.earlier.willow"),
        "background": reference("background.lantern.lamplighter"),
        "abilities": {"method": "standard-array", "scores": {
            "str": 15, "dex": 14, "con": 13, "int": 12, "wis": 10, "cha": 8
        }},
        "choices": original_choices
    });

    let drafts = format!("/api/v1/campaigns/{}/builder/drafts", fixture.campaign);
    let (status, draft) = request(
        &fixture.app,
        &fixture.other,
        Method::POST,
        &drafts,
        json!({"mode": "guided", "name": "Riva"}),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{draft}");
    let draft_id: Uuid = serde_json::from_value(draft["id"].clone()).unwrap();
    sqlx::query("UPDATE grimoria.builder_drafts SET build=$2 WHERE id=$1")
        .bind(draft_id)
        .bind(&old_build)
        .execute(&db)
        .await
        .unwrap();
    let (status, reopened) = request(
        &fixture.app,
        &fixture.other,
        Method::GET,
        &format!("{drafts}/{draft_id}"),
        Value::Null,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{reopened}");
    assert_eq!(reopened["evaluation"]["originRules"], "2024");
    assert_eq!(reopened["evaluation"]["originChoicesNeedReview"], true);
    assert_eq!(reopened["evaluation"]["complete"], true, "{reopened}");
    assert_eq!(
        reopened["evaluation"]["stats"]["values"]["ability.str"]["value"],
        15.0
    );
    assert!(reopened["build"]["choices"].get(species_choice).is_none());
    assert_eq!(reopened["build"]["choices"][&learn], json!(["fan"]));

    let (status, activated) = request(
        &fixture.app,
        &fixture.other,
        Method::POST,
        &format!("{drafts}/{draft_id}/activate"),
        json!({"revision": reopened["revision"]}),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{activated}");
    assert_eq!(activated["evaluation"]["originRules"], "2024");
    assert!(activated["build"]["choices"].get(species_choice).is_none());
    assert_eq!(activated["build"]["choices"][&learn], json!(["fan"]));

    let character = fixture.sheet(&db).await;
    let snapshot = json!({
        "choices": [], "replacements": [],
        "stats": {"values": {"ability.str": {"value": 17.0}}}
    });
    sqlx::query("UPDATE grimoria.character_sheets SET mode='guided',build=$2,evaluation=$3 WHERE character_id=$1")
        .bind(character).bind(&old_build).bind(&snapshot).execute(&db).await.unwrap();
    let active = fixture.read_sheet(character).await;
    assert_eq!(active["evaluation"], snapshot);
    assert_eq!(active["build"]["choices"][species_choice], json!(["str"]));
    let (status, unlocked) = fixture
        .advance(
            &fixture.dm,
            character,
            "unlock",
            json!({
                "revision": active["revision"]
            }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{unlocked}");
    let mut next = old_build;
    next["classes"]
        .as_array_mut()
        .unwrap()
        .push(reference("class.lantern.scribe"));
    let (status, preview) = fixture
        .advance(
            &fixture.player,
            character,
            "preview",
            json!({
                "revision": unlocked["revision"],
                "advancementId": unlocked["lifecycle"]["advancement"]["id"],
                "build": next
            }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{preview}");
    assert_eq!(preview["evaluation"]["complete"], true, "{preview}");
    assert_eq!(preview["evaluation"]["originRules"], "historical");
    assert_eq!(
        preview["evaluation"]["stats"]["values"]["ability.str"]["value"],
        17.0
    );
    assert_eq!(
        preview["evaluation"]["retainedChoices"][species_choice],
        json!(["str"])
    );
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn starting_shop_charges_exactly_once_and_pins_purchased_items(db: PgPool) {
    let fixture = Fixture::new(&db).await;
    let campaign = format!("/api/v1/campaigns/{}", fixture.campaign);
    let reference = |entry_id: &str| {
        json!({
            "packId":"synthetic.shop", "packVersion":"1.0.0", "entryId":entry_id, "revision":1
        })
    };
    let entry = |id: &str, name: &str, visibility: &str, data: Value| {
        json!({
            "id":id, "kind":id.split('.').next().unwrap(), "source":"shop", "revision":1,
            "visibility":visibility, "data":data, "relations":[],
            "translations":{"en":{"name":name,"description":"Synthetic shop fixture."}}
        })
    };
    let decimal = |text| serde_json::from_str::<Value>(text).unwrap();
    let pack = json!({
        "manifest":{"schemaVersion":1,"id":"synthetic.shop","name":"Synthetic Shop","version":"1.0.0",
            "sources":[{"id":"shop","name":"Shop","edition":"system","family":"shop"}],
            "languages":["en"],"dependencies":[]},
        "entries":[
            entry("class.shop.explorer","Explorer","public",json!({"hitDie":"d8","levels":[
                {"level":1,"grants":[{"kind":"entry","entry":{"target":"currency.shop.gold"},"quantity":12}],
                    "choices":[{"id":"language","min":0,"max":1,"options":[
                        {"id":"sealed-tongue","grants":[{"kind":"proficiency","entry":{"target":"language.shop.sealed"}}]}
                    ]}]}
            ]})),
            entry("language.shop.sealed","Sealed Tongue","dm",json!({})),
            entry("species.shop.human","Human","public",json!({"size":["medium"],"movement":[{"mode":"walk","feet":30}]})),
            entry("background.shop.trader","Trader","public",json!({
                "grants":[
                    {"kind":"entry","entry":{"target":"item.shop.rope"}},
                    {"kind":"gamingSet","fromChoice":"gaming-set-proficiency","quantity":2,
                     "options":[
                        {"entry":{"target":"equipment.shop.tile-set"},"proficiency":{"target":"equipment.shop.tile-set"}},
                        {"entry":{"target":"equipment.shop.private-set"},"proficiency":{"target":"equipment.shop.private-set"}}
                     ],"note":"Set to arrange with the Dungeon Master."}
                ],
                "choices":[{"id":"gaming-set-proficiency","step":"proficiencies","min":1,"max":1,"options":[
                    {"id":"tiles","entry":{"target":"equipment.shop.tile-set"},"grants":[{"kind":"proficiency","entry":{"target":"equipment.shop.tile-set"}}]},
                    {"id":"private","entry":{"target":"equipment.shop.private-set"},"grants":[{"kind":"proficiency","entry":{"target":"equipment.shop.private-set"}}]}
                ]}]
            })),
            entry("equipment.shop.tile-set","Tile set","public",json!({"category":"gaming-set"})),
            entry("equipment.shop.private-set","Restricted set","dm",json!({"category":"gaming-set"})),
            entry("background.shop.patron","Patron","public",json!({"grants":[
                {"kind":"entry","entry":{"target":"currency.shop.gold"},"quantity":80000000000000_u64},
                {"kind":"entry","entry":{"target":"currency.shop.copper"},"quantity":1}
            ]})),
            entry("currency.shop.gold","Gold","public",json!({"symbol":"GP"})),
            entry("currency.shop.copper","Copper","dm",json!({"symbol":"CP","exchange":{"amount":0.01,"currency":{"target":"currency.shop.gold"}}})),
            entry("currency.shop.trade-token","Trade token","public",json!({"symbol":"tok"})),
            entry("currency.shop.exchange-hidden","Workshop copper","public",json!({"symbol":"cp","exchange":{"amount":0.1,"currency":{"target":"currency.shop.hidden"}}})),
            entry("currency.shop.rounded-exchange","Nonstandard copper","public",json!({
                "symbol":"cp","exchange":{"amount":decimal("0.01000000000000000001"),"currency":{"target":"currency.shop.gold"}}
            })),
            entry("currency.shop.hidden","Hidden money","dm",json!({"symbol":"SP"})),
            entry("item.shop.rope","Rope","public",json!({"cost":{"amount":3,"currency":{"target":"currency.shop.gold"}}})),
            entry("item.shop.bullet","Bullet","public",json!({"cost":{"amount":0.2,"currency":{"target":"currency.shop.copper"}}})),
            entry("item.shop.airship","Zeppelin","public",json!({"cost":{"amount":4000000,"currency":{"target":"currency.shop.copper"}}})),
            entry("item.shop.token-fare","Token fare","public",json!({"cost":{"amount":3,"currency":{"target":"currency.shop.trade-token"}}})),
            entry("item.shop.exchange-hidden","Known goods","public",json!({"cost":{"amount":7,"currency":{"target":"currency.shop.exchange-hidden"}}})),
            entry("item.shop.precise","Ziggurat","public",json!({"cost":{"amount":decimal("80000000000000.01"),"currency":{"target":"currency.shop.gold"}}})),
            entry("item.shop.maximum","Zodiac","public",json!({"cost":{"amount":decimal("90071992547409.91"),"currency":{"target":"currency.shop.gold"}}})),
            entry("item.shop.overflow","Zoo","public",json!({"cost":{"amount":decimal("90071992547409.92"),"currency":{"target":"currency.shop.gold"}}})),
            entry("item.shop.rounded-exchange","Nonstandard fare","public",json!({
                "cost":{"amount":3,"currency":{"target":"currency.shop.rounded-exchange"}}
            })),
            entry("item.shop.secret","Secret Object","dm",json!({"cost":{"amount":1,"currency":{"target":"currency.shop.gold"}}})),
            entry("item.shop.sealed-price","Sealed Price","public",json!({"cost":{"amount":1,"currency":{"target":"currency.shop.hidden"}}}))
        ]
    });
    let (status, pack) = request(
        &fixture.app,
        &fixture.dm,
        Method::POST,
        "/api/v1/admin/catalog/install",
        pack,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{pack}");
    let (status, lock) = request(
        &fixture.app,
        &fixture.dm,
        Method::PUT,
        &format!("{campaign}/catalog/lock"),
        json!({"ruleset":"2024","releaseIds":[pack["releaseId"]]}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{lock}");
    for item in [
        "item.shop.bullet",
        "item.shop.exchange-hidden",
        "item.shop.rounded-exchange",
    ] {
        let (status, detail) = request(
            &fixture.app,
            &fixture.player,
            Method::GET,
            &format!("{campaign}/catalog/entries/{item}"),
            Value::Null,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{detail}");
        assert!(detail["price"].is_null(), "{detail}");
    }
    let (_, source) = request(
        &fixture.app,
        &fixture.player,
        Method::GET,
        &format!("{campaign}/catalog/entries/background.shop.trader"),
        Value::Null,
    )
    .await;
    assert!(
        !source.to_string().contains("equipment.shop.private-set"),
        "{source}"
    );
    assert_eq!(
        source["data"]["grants"][1]["options"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    let reveal = |entry: &str, method: Method| {
        let url = format!(
            "{campaign}/catalog/entries/{entry}/revelations/{}?releaseId={}",
            fixture.player.id,
            pack["releaseId"].as_str().unwrap(),
        );
        fixture.app.clone().oneshot(
            Request::builder()
                .method(method)
                .uri(url)
                .header(header::COOKIE, &fixture.dm.cookie)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from("{}"))
                .unwrap(),
        )
    };
    for entry in ["currency.shop.copper", "language.shop.sealed"] {
        assert_eq!(
            reveal(entry, Method::PUT).await.unwrap().status(),
            StatusCode::NO_CONTENT
        );
    }
    let (status, entries) = request(
        &fixture.app,
        &fixture.player,
        Method::GET,
        &format!("{campaign}/builder/catalog?purchasable=true&limit=1"),
        Value::Null,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{entries}");
    assert_eq!(
        entries["entries"][0]["reference"],
        reference("item.shop.bullet")
    );
    assert_eq!(
        entries["entries"][0]["price"],
        json!({"amount":0.2,"originalAmount":"0.2","currency":"cp","quantityStep":5,"lotCopper":1})
    );
    assert_eq!(entries["nextOffset"], 1);
    let (status, entries) = request(
        &fixture.app,
        &fixture.player,
        Method::GET,
        &format!("{campaign}/builder/catalog?purchasable=true&offset=1"),
        Value::Null,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{entries}");
    assert_eq!(entries["entries"].as_array().unwrap().len(), 4);
    assert_eq!(
        entries["entries"][0]["reference"],
        reference("item.shop.rope")
    );
    assert_eq!(
        entries["entries"][0]["price"],
        json!({"amount":3,"originalAmount":"3","currency":"gp","lotCopper":300})
    );

    assert_eq!(
        entries["entries"][2]["price"]["originalAmount"],
        "80000000000000.01"
    );
    assert_eq!(
        entries["entries"][2]["price"]["lotCopper"],
        8000000000000001_u64
    );
    assert_eq!(
        entries["entries"][3]["price"]["originalAmount"],
        "90071992547409.91"
    );
    assert_eq!(
        entries["entries"][3]["price"]["lotCopper"],
        9007199254740991_u64
    );
    let (_, detail) = request(
        &fixture.app,
        &fixture.player,
        Method::GET,
        &format!("{campaign}/catalog/entries/item.shop.airship"),
        Value::Null,
    )
    .await;
    assert_eq!(detail["price"], entries["entries"][1]["price"]);
    assert_eq!(
        detail["price"],
        json!({
            "amount":4000000,"originalAmount":"4000000","currency":"cp","lotCopper":4000000
        })
    );
    let (_, custom) = request(
        &fixture.app,
        &fixture.player,
        Method::GET,
        &format!("{campaign}/catalog/entries/item.shop.token-fare"),
        Value::Null,
    )
    .await;
    assert_eq!(
        custom["price"],
        json!({"amount":"3","symbol":"tok","name":"Trade token"})
    );

    let drafts = format!("{campaign}/builder/drafts");
    let (status, draft) = request(
        &fixture.app,
        &fixture.player,
        Method::POST,
        &drafts,
        json!({"mode":"guided"}),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{draft}");
    let draft_path = format!("{drafts}/{}", draft["id"].as_str().unwrap());
    let body = json!({
        "revision":draft["revision"], "name":"Cartografa", "targetLevel":1,
        "build":{
            "species":reference("species.shop.human"), "background":reference("background.shop.trader"),
            "classes":[reference("class.shop.explorer")],
            "choices":{
                "background.shop.trader@synthetic.shop@1.0.0@1/background/gaming-set-proficiency":["tiles"],
                "class.shop.explorer@synthetic.shop@1.0.0@1/levels/class.shop.explorer@synthetic.shop@1.0.0@1/1/language":["sealed-tongue"]
            },
            "abilities":{"method":"standard-array","scores":{"str":15,"dex":14,"con":13,"int":12,"wis":10,"cha":8}},
            "purchases":[{"entry":reference("item.shop.rope"),"quantity":2},{"entry":reference("item.shop.bullet"),"quantity":5}]
        }
    });
    let mut precise = body.clone();
    precise["build"]["background"] = reference("background.shop.patron");
    precise["build"]["choices"] = json!({});
    precise["build"]["purchases"] = json!([{"entry":reference("item.shop.precise"),"quantity":1}]);
    let (status, quote) = request(
        &fixture.app,
        &fixture.player,
        Method::POST,
        &format!("{draft_path}/evaluate"),
        precise,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{quote}");
    assert_eq!(
        quote["evaluation"]["shop"]["purchases"][0]["price"]["amount"].to_string(),
        "80000000000000.01"
    );
    assert_eq!(quote["evaluation"]["complete"], true, "{quote}");
    assert_eq!(
        quote["evaluation"]["shop"]["purchases"][0]["price"]["originalAmount"],
        "80000000000000.01"
    );
    assert_eq!(
        quote["evaluation"]["shop"]["spentCopper"],
        8000000000000001_u64
    );
    assert_eq!(quote["evaluation"]["shop"]["remainingCopper"], 1200);

    let mut invalid = body.clone();
    invalid["build"]["purchases"][0]["quantity"] = json!(10);
    let (status, preview) = request(
        &fixture.app,
        &fixture.player,
        Method::POST,
        &format!("{draft_path}/evaluate"),
        invalid,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{preview}");
    assert_eq!(preview["evaluation"]["complete"], false);
    assert!(
        preview["evaluation"]["issues"]
            .as_array()
            .unwrap()
            .iter()
            .any(|issue| issue["code"] == "purchase_budget")
    );
    let (status, saved) = request(
        &fixture.app,
        &fixture.player,
        Method::PUT,
        &draft_path,
        body.clone(),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(saved["evaluation"]["complete"], true, "{saved}");
    assert_eq!(saved["evaluation"]["shop"]["remainingCopper"], 599);
    let (status, reopened) = request(
        &fixture.app,
        &fixture.player,
        Method::GET,
        &draft_path,
        Value::Null,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{reopened}");
    assert_eq!(reopened["build"]["purchases"], body["build"]["purchases"]);
    assert_eq!(reopened["evaluation"]["shop"], saved["evaluation"]["shop"]);

    let activation = format!("{draft_path}/activate");
    let revision = json!({"revision":saved["revision"]});
    let (status, active) = request(
        &fixture.app,
        &fixture.player,
        Method::POST,
        &activation,
        revision.clone(),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{active}");
    assert_eq!(
        active["state"]["coins"],
        json!({"cp":9,"sp":4,"ep":1,"gp":5,"pp":0})
    );
    let items = active["state"]["items"].as_array().unwrap();
    assert_eq!(items.len(), 3);
    assert_eq!(
        items
            .iter()
            .find(|item| item["reference"] == reference("equipment.shop.tile-set"))
            .unwrap()["quantity"],
        2
    );
    assert_eq!(
        items
            .iter()
            .find(|item| item["reference"] == reference("item.shop.rope"))
            .unwrap()["quantity"],
        3
    );
    assert_eq!(
        items
            .iter()
            .find(|item| item["reference"] == reference("item.shop.bullet"))
            .unwrap()["quantity"],
        5
    );
    assert!(
        active["references"]
            .as_array()
            .unwrap()
            .iter()
            .any(|pin| pin["entryId"] == "item.shop.bullet")
    );
    assert_eq!(
        active["history"][0]["details"]["startingShop"]["spentCopper"],
        601
    );

    let (status, retry) = request(
        &fixture.app,
        &fixture.player,
        Method::POST,
        &activation,
        revision,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{retry}");
    let character = serde_json::from_value::<Uuid>(active["id"].clone()).unwrap();
    let after_retry = fixture.read_sheet(character).await;
    assert_eq!(after_retry["state"], active["state"]);
    assert_eq!(after_retry["history"], active["history"]);

    assert_eq!(
        reveal("currency.shop.copper", Method::DELETE)
            .await
            .unwrap()
            .status(),
        StatusCode::NO_CONTENT
    );
    let restricted = fixture.read_sheet(character).await;
    assert_eq!(restricted["state"], active["state"]);
    assert_eq!(restricted["build"]["choices"], active["build"]["choices"]);
    assert_eq!(
        restricted["evaluation"]["retainedChoices"],
        active["evaluation"]["retainedChoices"]
    );
    assert!(restricted["evaluation"].get("shop").is_none());
    assert!(
        restricted["history"][0]["details"]
            .get("startingShop")
            .is_none()
    );
    assert!(!restricted.to_string().contains("currency.shop.copper"));

    assert_eq!(
        reveal("currency.shop.copper", Method::PUT)
            .await
            .unwrap()
            .status(),
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        reveal("language.shop.sealed", Method::DELETE)
            .await
            .unwrap()
            .status(),
        StatusCode::NO_CONTENT
    );
    let restricted = fixture.read_sheet(character).await;
    assert!(!restricted.to_string().contains("language.shop.sealed"));
    assert!(!restricted.to_string().contains("sealed-tongue"));
    assert_eq!(
        restricted["evaluation"]["shop"],
        active["evaluation"]["shop"]
    );
    assert_eq!(
        restricted["history"][0]["details"]["startingShop"],
        active["history"][0]["details"]["startingShop"]
    );
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn inline_origin_allocation_round_trips_partial_and_legacy_complete_drafts(db: PgPool) {
    let fixture = Fixture::with_pack(&db, |pack| {
        pack["manifest"]["sources"][0]["edition"] = json!("2024");
        let data = &mut pack["entries"].as_array_mut().unwrap().iter_mut()
            .find(|row| row["id"] == "background.lantern.lamplighter").unwrap()["data"];
        data.as_object_mut().unwrap().remove("abilityOptions");
        let options: Vec<_> = [
            ("strong", vec![("str", 2), ("dex", 1)]),
            ("wise-strong", vec![("str", 2), ("wis", 1)]),
            ("quick-strong", vec![("dex", 2), ("str", 1)]),
            ("quick-wise", vec![("dex", 2), ("wis", 1)]),
            ("strong-wise", vec![("wis", 2), ("str", 1)]),
            ("wise-quick", vec![("wis", 2), ("dex", 1)]),
            ("balanced", vec![("str", 1), ("dex", 1), ("wis", 1)]),
        ].into_iter().map(|(id, increases)| {
            let grants: Vec<_> = increases.into_iter().map(|(key, value)| {
                json!({"kind":"modifier","modifier":{"stat":format!("ability.{key}"),"operation":"add","value":value}})
            }).collect();
            json!({"id":id,"grants":grants})
        }).collect();
        data["choices"] = json!([{"id":"training","min":1,"max":1,"options":options}]);
    }).await;
    let drafts = format!("/api/v1/campaigns/{}/builder/drafts", fixture.campaign);
    let (status, draft) = request(
        &fixture.app,
        &fixture.player,
        Method::POST,
        &drafts,
        json!({"mode":"guided","name":"Brina"}),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{draft}");
    let path = format!("{drafts}/{}", draft["id"].as_str().unwrap());
    let activate = format!("{path}/activate");
    let source = reference("background.lantern.lamplighter");
    let partial = json!({"source":source,"increases":{"str":1}});
    let body = json!({"revision":draft["revision"], "name":"Brina", "targetLevel":1, "build":{
        "classes":[reference("class.lantern.keeper")],
        "species":reference("species.lantern.vellum"),
        "background":source,
        "abilities":{"method":"standard-array","scores":{"str":15,"dex":14,"con":13,"int":12,"wis":10,"cha":8}},
        "originAbilityAllocation":partial,
    }});
    let (status, saved) = request(
        &fixture.app,
        &fixture.player,
        Method::PUT,
        &path,
        body.clone(),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(saved["build"]["originAbilityAllocation"], partial);
    assert_eq!(
        saved["evaluation"]["originAbilityPlan"]["eligible"],
        json!(["str", "dex", "wis"])
    );
    assert_eq!(
        saved["evaluation"]["stats"]["values"]["ability.str"]["value"],
        15.0
    );
    let (status, response) = request(
        &fixture.app,
        &fixture.player,
        Method::POST,
        &activate,
        json!({"revision":saved["revision"]}),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{response}");

    let mut invalid = body.clone();
    invalid["revision"] = saved["revision"].clone();
    invalid["build"]["originAbilityAllocation"]["increases"] = json!({"str":3});
    let (status, response) =
        request(&fixture.app, &fixture.player, Method::PUT, &path, invalid).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{response}");
    assert_eq!(
        response["error"]["code"], "invalid_draft_origin_ability_allocation",
        "{response}"
    );

    let mut older = body.clone();
    older["revision"] = saved["revision"].clone();
    older["name"] = json!("Brina del Faro");
    older["build"]
        .as_object_mut()
        .unwrap()
        .remove("originAbilityAllocation");
    older["build"]["originAbilityTokens"] = json!({"C":"str"});
    let (status, saved) = request(
        &fixture.app,
        &fixture.player,
        Method::PUT,
        &path,
        older.clone(),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    let (status, reopened) = request(
        &fixture.app,
        &fixture.player,
        Method::GET,
        &path,
        Value::Null,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{reopened}");
    assert_eq!(reopened["name"], "Brina del Faro");
    assert_eq!(reopened["build"]["originAbilityAllocation"], partial);
    assert_eq!(reopened["build"]["originAbilityTokens"], json!({"C":"str"}));
    let plans = reopened["evaluation"]["originAbilityPlan"]["combinations"]
        .as_array()
        .unwrap();
    let complete = plans
        .iter()
        .find(|row| row["increases"] == json!({"str":2,"dex":1}))
        .unwrap();
    older["revision"] = reopened["revision"].clone();
    older["build"]["choices"] = complete["choices"].clone();
    older["build"]["originAbilityTokens"] = json!({"A":"dex","B":"str","C":"str"});
    let (status, saved) = request(
        &fixture.app,
        &fixture.player,
        Method::PUT,
        &path,
        older.clone(),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert!(saved["build"].get("originAbilityAllocation").is_none());
    assert_eq!(saved["build"]["choices"], complete["choices"]);
    assert_eq!(
        saved["evaluation"]["stats"]["values"]["ability.str"]["value"],
        17.0
    );
    let (status, reopened) = request(
        &fixture.app,
        &fixture.player,
        Method::GET,
        &path,
        Value::Null,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{reopened}");
    assert_eq!(
        reopened["build"]["originAbilityTokens"],
        json!({"A":"dex","B":"str","C":"str"})
    );

    older["revision"] = saved["revision"].clone();
    older["build"]["originAbilityAllocation"] = json!({"source":source,"increases":{}});
    let (status, cleared) = request(&fixture.app, &fixture.player, Method::PUT, &path, older).await;
    assert_eq!(status, StatusCode::OK, "{cleared}");
    assert!(cleared["build"].get("originAbilityAllocation").is_none());
    assert!(cleared["build"].get("originAbilityTokens").is_none());
    assert_eq!(cleared["build"]["choices"], json!({}));
    assert_eq!(
        cleared["evaluation"]["stats"]["values"]["ability.str"]["value"],
        15.0
    );
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn language_and_proficiency_quotas_survive_save_activation_and_advancement(db: PgPool) {
    let fixture = Fixture::with_pack(&db, |pack| {
        pack["manifest"]["sources"].as_array_mut().unwrap().push(json!({
            "id":"current", "name":"Current Stories", "edition":"2024", "family":"current"
        }));
        let entries = pack["entries"].as_array_mut().unwrap();
        let index = |id: &str| entries.iter().position(|row| row["id"] == id).unwrap();
        let keeper = index("class.lantern.keeper");
        let species = index("species.lantern.vellum");
        let background = index("background.lantern.lamplighter");
        let proficiency = |id: &str| json!({"kind":"proficiency","entry":{"target":id}});
        entries[background]["data"] = json!({ "grants":[proficiency("skill.lantern.tracing")] });
        entries[species]["data"]["grants"] = json!([proficiency("language.lantern.dashes")]);
        entries[keeper]["data"]["levels"][0]["choices"] = json!([{
            "id":"skills", "min":1, "max":1, "options":[
                {"id":"tracing", "grants":[proficiency("skill.lantern.tracing")]},
                {"id":"navigation", "entry":{"target":"skill.current.navigation"}}
            ]
        }]);
        entries[keeper]["data"]["levels"][1].as_object_mut().unwrap().remove("replacements");
        let new_entry = |id: &str, kind: &str, name: &str, visibility: &str, data: Value| json!({
            "id":id, "kind":kind, "source":"current", "revision":1, "visibility":visibility,
            "translations":{"en":{"name":name,"description":"Synthetic rules."}}, "data":data, "relations":[]
        });
        for (id, name, visibility) in [
            ("language.current.common", "Common", "public"),
            ("language.current.bright", "Bright", "public"),
            ("language.current.quiet", "Quiet", "public"),
            ("language.current.hidden", "Hidden", "dm"),
        ] {
            entries.push(new_entry(id, "language", name, visibility, json!({})));
        }
        entries.push(new_entry("skill.current.navigation", "skill", "Navigation", "public", json!({"ability":"wis"})));
        entries.push(new_entry("rule.current.character-languages", "rule", "Creation Languages", "public", json!({
            "characterLanguages":"2024", "grants":[proficiency("language.current.common")],
            "choices":[{"id":"standard-languages", "step":"proficiencies", "min":2, "max":2, "options":[
                {"id":"dashes", "grants":[proficiency("language.lantern.dashes")]},
                {"id":"bright", "grants":[proficiency("language.current.bright")]},
                {"id":"quiet", "grants":[proficiency("language.current.quiet")]},
                {"id":"hidden", "grants":[proficiency("language.current.hidden")]}
            ]}]
        })));
    }).await;
    let drafts = format!("/api/v1/campaigns/{}/builder/drafts", fixture.campaign);
    let (status, draft) = request(
        &fixture.app,
        &fixture.player,
        Method::POST,
        &drafts,
        json!({"mode":"guided","name":"Brina"}),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{draft}");
    let draft_path = format!("{drafts}/{}", draft["id"].as_str().unwrap());
    let mut body = json!({"revision":draft["revision"], "name":"Brina", "targetLevel":1, "wizardStep":"proficiencies", "build":{
        "classes":[reference("class.lantern.keeper")],
        "species":reference("species.lantern.vellum"),
        "background":reference("background.lantern.lamplighter"),
        "abilities":{"method":"standard-array","scores":{"str":8,"dex":15,"con":14,"int":13,"wis":12,"cha":10}}
    }});
    let (status, preview) = request(
        &fixture.app,
        &fixture.player,
        Method::POST,
        &format!("{draft_path}/evaluate"),
        body.clone(),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{preview}");
    let choice = |suffix: &str| {
        preview["evaluation"]["choices"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["id"].as_str().unwrap().ends_with(suffix))
            .unwrap()
    };
    let languages = choice("/standard-languages");
    let skills = choice("/skills");
    assert_eq!(languages["step"], "proficiencies");
    assert_eq!(languages["options"].as_array().unwrap().len(), 3);
    assert_eq!(languages["options"][0]["available"], false);
    assert_eq!(skills["options"][0]["available"], false);
    let language_id = languages["id"].as_str().unwrap();
    let skills_id = skills["id"].as_str().unwrap();
    body["build"]["choices"] =
        json!({ (language_id): ["dashes","bright"], (skills_id): ["tracing"] });
    let (status, saved) = request(
        &fixture.app,
        &fixture.player,
        Method::PUT,
        &draft_path,
        body.clone(),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    let (status, reopened) = request(
        &fixture.app,
        &fixture.player,
        Method::GET,
        &draft_path,
        Value::Null,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{reopened}");
    assert_eq!(reopened["build"]["choices"][language_id], json!(["bright"]));
    assert!(reopened["build"]["choices"].get(skills_id).is_none());
    let activate = format!("{draft_path}/activate");
    let (status, problem) = request(
        &fixture.app,
        &fixture.player,
        Method::POST,
        &activate,
        json!({"revision":saved["revision"]}),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{problem}");
    body["revision"] = saved["revision"].clone();
    body["build"]["choices"] =
        json!({ (language_id): ["bright","quiet"], (skills_id): ["navigation"] });
    let (status, saved) = request(
        &fixture.app,
        &fixture.player,
        Method::PUT,
        &draft_path,
        body,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    let (status, sheet) = request(
        &fixture.app,
        &fixture.player,
        Method::POST,
        &activate,
        json!({"revision":saved["revision"]}),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{sheet}");
    let character: Uuid = serde_json::from_value(sheet["id"].clone()).unwrap();
    let stats = &sheet["evaluation"]["stats"]["proficiencies"];
    assert!(
        stats
            .as_array()
            .unwrap()
            .iter()
            .any(|row| row["key"] == "language.current.common"
                && row["sources"][0] == reference("rule.current.character-languages"))
    );
    let (status, unlocked) = fixture
        .advance(
            &fixture.dm,
            character,
            "unlock",
            json!({"revision":sheet["revision"]}),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{unlocked}");
    let mut build = sheet["build"].clone();
    build["classes"]
        .as_array_mut()
        .unwrap()
        .push(reference("class.lantern.keeper"));
    let (status, preview) = fixture.advance(&fixture.player, character, "preview", json!({
        "revision": unlocked["revision"], "advancementId": unlocked["lifecycle"]["advancement"]["id"], "build":build,
    })).await;
    assert_eq!(status, StatusCode::OK, "{preview}");
    assert_eq!(
        preview["evaluation"]["retainedChoices"][language_id],
        json!(["bright", "quiet"])
    );
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn transcription_records_typed_hit_dice_without_guessing_from_custom_names(db: PgPool) {
    let fixture = Fixture::new(&db).await;
    let campaign = format!("/api/v1/campaigns/{}", fixture.campaign);
    let drafts = format!("{campaign}/builder/drafts");
    let (status, draft) = request(
        &fixture.app,
        &fixture.player,
        Method::POST,
        &drafts,
        json!({"mode":"transcription","name":"Marea"}),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{draft}");
    let draft_path = format!("{drafts}/{}", draft["id"].as_str().unwrap());
    let first_id = Uuid::new_v4();
    let custom =
        json!({"id":Uuid::new_v4(),"kind":"custom","name":"Dadi vita d10","current":1,"maximum":2});
    let input = |dice| {
        json!({
            "revision":draft["revision"],"name":"Marea","build":{},
            "transcription":{"level":5,"hitPoints":{"current":18,"maximum":35},
                "resources":[custom.clone(),{"id":first_id,"kind":"hitDie","die":"d8","current":0,"maximum":dice}]}
        })
    };
    let (status, invalid_draft) = request(
        &fixture.app,
        &fixture.player,
        Method::PUT,
        &draft_path,
        input(6),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{invalid_draft}");
    let (status, invalid) = request(
        &fixture.app,
        &fixture.player,
        Method::POST,
        &format!("{draft_path}/activate"),
        json!({"revision":invalid_draft["revision"]}),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{invalid}");
    let mut valid = input(3);
    valid["revision"] = invalid_draft["revision"].clone();
    let (status, saved) = request(
        &fixture.app,
        &fixture.player,
        Method::PUT,
        &draft_path,
        valid,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    let (status, active) = request(
        &fixture.app,
        &fixture.player,
        Method::POST,
        &format!("{draft_path}/activate"),
        json!({"revision":saved["revision"]}),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{active}");
    let character = active["id"].as_str().unwrap();
    let runtime_path = format!("{campaign}/characters/{character}/runtime");
    let write_path = format!("{campaign}/characters/{character}/transcription/hit-dice");
    let (status, runtime) = request(
        &fixture.app,
        &fixture.dm,
        Method::GET,
        &runtime_path,
        Value::Null,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{runtime}");
    assert_eq!(runtime["resources"][1]["kind"], "hitDie");
    assert_eq!(runtime["resources"][1]["key"], "hit-dice.d8");
    assert_eq!(runtime["resources"][1]["name"], "d8");
    assert_eq!(runtime["resources"][1]["current"], 0);
    assert_eq!(runtime["resources"][0]["kind"], "custom");
    let record = |epoch: &Value, counts: Value| {
        json!({
            "protocolVersion":1,"commandId":Uuid::new_v4(),"expectedRevision":runtime["revision"],
            "expectedSessionId":runtime["sessionId"],"expectedMembershipEpoch":epoch,"dice": counts,
        })
    };
    let submitted = json!([{"die":"d10","current":1,"maximum":2}]);
    let (status, own) = request(
        &fixture.app,
        &fixture.player,
        Method::GET,
        &runtime_path,
        Value::Null,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{own}");
    let (status, _) = request(
        &fixture.app,
        &fixture.player,
        Method::POST,
        &write_path,
        record(&own["membershipEpoch"], submitted.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, invalid) = request(
        &fixture.app,
        &fixture.dm,
        Method::POST,
        &write_path,
        record(
            &runtime["membershipEpoch"],
            json!([{"die":"d10","current":2,"maximum":3}]),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{invalid}");

    let command = record(&runtime["membershipEpoch"], submitted);
    let (status, output) = request(
        &fixture.app,
        &fixture.dm,
        Method::POST,
        &write_path,
        command.clone(),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{output}");
    let (status, retry) = request(
        &fixture.app,
        &fixture.dm,
        Method::POST,
        &write_path,
        command,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{retry}");
    assert_eq!(retry, output);
    let character = Uuid::parse_str(character).unwrap();
    let read = fixture.read_sheet(character).await;
    assert_eq!(read["state"]["resources"][0], custom);
    assert_eq!(read["state"]["resources"][1]["id"], json!(first_id));
    assert_eq!(read["state"]["resources"][1]["current"], 0);
    assert_eq!(read["state"]["resources"][2]["die"], "d10");
    assert_eq!(read["state"]["resources"][2]["current"], 1);
    assert_eq!(read["state"]["resources"][2]["maximum"], 2);
    let (status, history) = request(
        &fixture.app,
        &fixture.player,
        Method::GET,
        &format!("{campaign}/history?characterId={character}"),
        Value::Null,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{history}");
    assert_eq!(
        history["events"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|event| event["kind"] == "character.hit_dice.transcribed")
            .count(),
        1
    );
    let (status, _) = request(
        &fixture.app,
        &fixture.other,
        Method::GET,
        &runtime_path,
        Value::Null,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn rest_training_survives_sheet_reconnection_and_is_recorded_only_on_advance(db: PgPool) {
    let fixture = Fixture::with_pack(&db, |pack| {
        let entries = pack["entries"].as_array_mut().unwrap();
        let data = |id: &str| entries.iter().position(|row| row["id"] == id).unwrap();
        let background = data("background.lantern.lamplighter");
        let keeper = data("class.lantern.keeper");
        let provider = data("trait.lantern.corner");
        entries[background]["data"] = json!({"originAbilityIncreases":"none"});
        entries[keeper]["data"]["levels"][0] = json!({"level":1});
        entries[keeper]["data"]["levels"][1] = json!({"level":2, "choices":[
            {"id":"expertise","min":1,"max":1,"selection":{"kind":"skillExpertise"}}
        ]});
        entries[provider]["data"] = json!({
            "choices":[{"id":"training","min":1,"max":1,"selection":{"kind":"skillOrToolProficiency"}}],
            "restProficiencyChoice":{"version":1,"trigger":"longRestCompleted","choiceGroup":"training"}
        });
        entries.push(json!({"id":"skill.lantern.listening","kind":"skill","source":"lantern","revision":1,
            "visibility":"public","translations":{"en":{"name":"Listening","description":"Synthetic example."}},
            "data":{"ability":"wis"},"relations":[]}));
    }).await;
    let drafts = format!("/api/v1/campaigns/{}/builder/drafts", fixture.campaign);
    let (status, created) = request(
        &fixture.app,
        &fixture.player,
        Method::POST,
        &drafts,
        json!({"mode":"guided","name":"Brina"}),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    let draft = format!("{drafts}/{}", created["id"].as_str().unwrap());
    let mut build = json!({
        "classes":[reference("class.lantern.keeper")], "species":reference("species.lantern.vellum"),
        "background":reference("background.lantern.lamplighter"),
        "abilities":{"method":"standard-array","scores":{"str":15,"dex":14,"con":13,"int":12,"wis":10,"cha":8}}
    });
    let upstream = reference("skill.lantern.tracing");
    let selected = reference("skill.lantern.listening");
    let source = reference("trait.lantern.corner");
    let options = |response: &Value, suffix: &str| {
        response["evaluation"]["choices"]
            .as_array()
            .unwrap()
            .iter()
            .find(|group| group["id"].as_str().unwrap().ends_with(suffix))
            .unwrap()
            .clone()
    };
    let (status, offered) = request(
        &fixture.app,
        &fixture.player,
        Method::PUT,
        &draft,
        json!({"revision":created["revision"],"name":"Brina","build":build}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{offered}");
    let training = options(&offered, "/training");
    let training_id = training["id"].as_str().unwrap();
    let option = |group: &Value, entry: &Value| {
        group["options"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["entry"] == *entry)
            .unwrap()
            .clone()
    };
    let first = option(&training, &upstream);
    build["choices"] = json!({(training_id):[first["id"]]});
    let (status, saved) = request(
        &fixture.app,
        &fixture.player,
        Method::PUT,
        &draft,
        json!({"revision":offered["revision"],"name":"Brina","build":build}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    let (status, sheet) = request(
        &fixture.app,
        &fixture.player,
        Method::POST,
        &format!("{draft}/activate"),
        json!({"revision":saved["revision"]}),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{sheet}");
    let character: Uuid = serde_json::from_value(sheet["id"].clone()).unwrap();

    // A committed rest leaves the baseline report intact and records one exact selection and pin.
    sqlx::query("UPDATE grimoria.character_sheets SET state=state || $2 WHERE character_id=$1")
        .bind(character)
        .bind(json!({"restProficiencyChoices":[{"source":source,"group":"training","initial":upstream,"selected":selected}]}))
        .execute(&db).await.unwrap();
    sqlx::query(
        "INSERT INTO grimoria.catalog_references
        (id,campaign_id,account_id,character_id,consumer,release_id,entry_id,revision)
        VALUES ($1,$2,$3,$4,$5,$6,'skill.lantern.listening',1)",
    )
    .bind(Uuid::new_v4())
    .bind(fixture.campaign)
    .bind(fixture.player.id)
    .bind(character)
    .bind(format!("character:{character}"))
    .bind(fixture.release)
    .execute(&db)
    .await
    .unwrap();

    let reconnected = fixture.read_sheet(character).await;
    let training = reconnected["effectiveProficiencies"].as_array().unwrap();
    assert!(
        training
            .iter()
            .any(|row| row["entry"] == selected && row["sources"] == json!([source]))
    );
    assert!(!training.iter().any(|row| row["entry"] == upstream));
    assert_eq!(reconnected["evaluation"]["choices"], json!([]));
    let (status, unlocked) = fixture
        .advance(
            &fixture.dm,
            character,
            "unlock",
            json!({"revision":reconnected["revision"]}),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{unlocked}");
    let mut next = unlocked["build"].clone();
    next["classes"]
        .as_array_mut()
        .unwrap()
        .push(reference("class.lantern.keeper"));
    let command = |build| {
        json!({"revision":unlocked["revision"],
        "advancementId":unlocked["lifecycle"]["advancement"]["id"],"build":build})
    };
    let (status, preview) = fixture
        .advance(&fixture.player, character, "preview", command(next.clone()))
        .await;
    assert_eq!(status, StatusCode::OK, "{preview}");
    let expertise = options(&preview, "/expertise");
    assert_eq!(option(&expertise, &upstream)["available"], false);
    let pick = option(&expertise, &selected);
    assert_eq!(pick["available"], true);
    let stored_state = || {
        sqlx::query_scalar::<_, Value>(
            "SELECT state FROM grimoria.character_sheets WHERE character_id=$1",
        )
        .bind(character)
        .fetch_one(&db)
    };
    assert!(
        stored_state()
            .await
            .unwrap()
            .get("restProficiencyAdvancements")
            .is_none()
    );
    assert_eq!(
        fixture.read_sheet(character).await["revision"],
        unlocked["revision"]
    );

    next["choices"][expertise["id"].as_str().unwrap()] = json!([pick["id"]]);
    let (status, advanced) = fixture
        .advance(&fixture.player, character, "complete", command(next))
        .await;
    assert_eq!(status, StatusCode::OK, "{advanced}");
    let recorded = stored_state().await.unwrap();
    assert_eq!(
        recorded["restProficiencyAdvancements"]["2"],
        json!([{
            "source":source,"choiceId":training_id,"initial":upstream,"selected":selected
        }])
    );
    assert!(
        advanced["state"]
            .get("restProficiencyAdvancements")
            .is_none()
    );
    assert_eq!(advanced["evaluation"]["choices"], json!([]));
    assert!(
        advanced["effectiveProficiencies"]
            .as_array()
            .unwrap()
            .iter()
            .any(|row| row["entry"] == selected
                && row["expertiseSources"] == json!([reference("class.lantern.keeper")]))
    );
}
