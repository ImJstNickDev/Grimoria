use axum::{
    Router,
    body::{Body, to_bytes},
    http::{Method, Request, StatusCode, header},
};
use serde_json::{Value, json};
use sqlx::{ConnectOptions, PgPool};
use tower::ServiceExt;
use uuid::Uuid;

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
    (status, serde_json::from_slice(&bytes).unwrap())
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
        "gender":"Non binario","alignment":"Legale neutrale","age":"Cent’anni",
        "height":"168 cm","weight":"55 kg","eyes":"Azzurri","skin":"Bronzea",
        "hair":"Argento","appearance":"Porta un mantello di velluto.",
        "backstory":"**Memoria di Cenerino**\n\n- Una lettera\n- Una lanterna",
        "personalityTraits":"Colleziona lettere.","ideals":"Verità.",
        "bonds":"Registro d’archivio/Lanterna@Rive@1895@1",
        "flaws":"Non sa mantenere un segreto."
    });
    let mut body = json!({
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

    body["build"]["profile"]["age"] = json!("  Cent’anni  ");
    let (status, saved) = request(&fixture.app, &fixture.player, Method::PUT, &path, body).await;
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
    assert_eq!(public["characterName"], "Cenerino");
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
    let profile = json!({"backstory": "Un ricordo del primo livello."});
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
    let pack = json!({
        "manifest":{"schemaVersion":1,"id":"synthetic.shop","name":"Synthetic Shop","version":"1.0.0",
            "sources":[{"id":"shop","name":"Shop","edition":"system","family":"shop"}],
            "languages":["en"],"dependencies":[]},
        "entries":[
            entry("class.shop.explorer","Explorer","public",json!({"hitDie":"d8","levels":[
                {"level":1,"grants":[{"kind":"entry","entry":{"target":"currency.shop.gold"},"quantity":12}]}
            ]})),
            entry("species.shop.human","Human","public",json!({"size":["medium"],"movement":[{"mode":"walk","feet":30}]})),
            entry("background.shop.trader","Trader","public",json!({"grants":[{"kind":"entry","entry":{"target":"item.shop.rope"}}]})),
            entry("currency.shop.gold","Gold","public",json!({"symbol":"GP"})),
            entry("currency.shop.copper","Copper","dm",json!({"symbol":"CP","exchange":{"amount":0.01,"currency":{"target":"currency.shop.gold"}}})),
            entry("currency.shop.hidden","Hidden money","dm",json!({"symbol":"SP"})),
            entry("item.shop.rope","Rope","public",json!({"cost":{"amount":3,"currency":{"target":"currency.shop.gold"}}})),
            entry("item.shop.bullet","Bullet","public",json!({"cost":{"amount":0.2,"currency":{"target":"currency.shop.copper"}}})),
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
    let reveal_currency = format!(
        "{campaign}/catalog/entries/currency.shop.copper/revelations/{}?releaseId={}",
        fixture.player.id,
        pack["releaseId"].as_str().unwrap(),
    );
    let reveal = |method: Method| {
        fixture.app.clone().oneshot(
            Request::builder()
                .method(method)
                .uri(&reveal_currency)
                .header(header::COOKIE, &fixture.dm.cookie)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from("{}"))
                .unwrap(),
        )
    };
    assert_eq!(
        reveal(Method::PUT).await.unwrap().status(),
        StatusCode::NO_CONTENT
    );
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
        json!({"amount":0.2,"currency":"cp","quantityStep":5})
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
    assert_eq!(entries["entries"].as_array().unwrap().len(), 1);
    assert_eq!(
        entries["entries"][0]["reference"],
        reference("item.shop.rope")
    );
    assert_eq!(
        entries["entries"][0]["price"],
        json!({"amount":3,"currency":"gp"})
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
            "abilities":{"method":"standard-array","scores":{"str":15,"dex":14,"con":13,"int":12,"wis":10,"cha":8}},
            "purchases":[{"entry":reference("item.shop.rope"),"quantity":2},{"entry":reference("item.shop.bullet"),"quantity":5}]
        }
    });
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
    assert_eq!(items.len(), 2);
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
        reveal(Method::DELETE).await.unwrap().status(),
        StatusCode::NO_CONTENT
    );
    let restricted = fixture.read_sheet(character).await;
    assert_eq!(restricted["state"], active["state"]);
    assert!(restricted["evaluation"].get("shop").is_none());
    assert!(
        restricted["history"][0]["details"]
            .get("startingShop")
            .is_none()
    );
}
