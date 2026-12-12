use axum::{
    Router,
    body::{Body, to_bytes},
    http::{Method, Request, StatusCode, header},
};
use serde_json::{Value, json};
use sqlx::{ConnectOptions, PgPool};
use tower::ServiceExt;
use uuid::Uuid;

#[path = "game_rest/class_recovery.rs"]
mod class_recovery;
#[path = "game_rest/declared_conversions.rs"]
mod declared_conversions;
#[path = "game_rest/invocation_casting.rs"]
mod invocation_casting;
#[path = "game_rest/proficiency_choice.rs"]
mod proficiency_choice;
#[path = "game_rest/qualified.rs"]
mod qualified;
#[path = "game_rest/resource_recovery.rs"]
mod resource_recovery;
#[path = "game_rest/rest_reduction.rs"]
mod rest_reduction;
#[path = "game_rest/rest_song.rs"]
mod rest_song;
#[path = "game_rest/slot_recovery.rs"]
mod slot_recovery;
#[path = "game_rest/spell_recognition.rs"]
mod spell_recognition;
#[path = "game_rest/spell_saves.rs"]
mod spell_saves;
#[path = "game_rest/wild_resurgence.rs"]
mod wild_resurgence;

#[path = "game_rest/summon_recast.rs"]
mod summon_recast;
#[path = "game_rest/summon_timer.rs"]
mod summon_timer;
#[path = "game_rest/summon_variants.rs"]
mod summon_variants;

struct Actor {
    id: Uuid,
    cookie: String,
}

struct Table {
    app: Router,
    campaign: Uuid,
    session: Uuid,
    dm: Actor,
    player: Actor,
    other: Actor,
    web: tempfile::TempDir,
}

impl Table {
    async fn activate_releases(&self, releases: &[Uuid]) {
        let (status, lock) = self
            .request(
                &self.dm,
                Method::PUT,
                "/catalog/lock",
                Some(&json!({
                    "ruleset":"2024","releaseIds":releases,"expectedReleaseIds":[],
                })),
            )
            .await;
        assert_eq!(status, 200, "{lock}");
    }

    fn router(db: &PgPool, web: &tempfile::TempDir) -> Router {
        grimoria_server::http::router(
            grimoria_server::application::StatusService::new(grimoria_protocol::ReleaseInfo {
                version: "0.5.2".into(),
                revision: "synthetic".into(),
            }),
            db.clone(),
            web.path(),
        )
    }

    async fn new(db: &PgPool) -> Self {
        grimoria_storage::migrate(db.connect_options().to_url_lossy().as_str())
            .await
            .unwrap();
        let dm = actor(db).await;
        let player = actor(db).await;
        let other = actor(db).await;
        let campaign = Uuid::new_v4();
        let session = Uuid::new_v4();
        sqlx::query("INSERT INTO grimoria.campaigns (id, name, owner_id) VALUES ($1,'Tavolo',$2)")
            .bind(campaign)
            .bind(dm.id)
            .execute(db)
            .await
            .unwrap();
        for (actor, role) in [(&dm, "dm"), (&player, "player"), (&other, "player")] {
            sqlx::query(
                "INSERT INTO grimoria.memberships (campaign_id, account_id, role) VALUES ($1,$2,$3)",
            )
            .bind(campaign)
            .bind(actor.id)
            .bind(role)
            .execute(db)
            .await
            .unwrap();
        }
        sqlx::query(
            "INSERT INTO grimoria.game_sessions (id, campaign_id, started_by) VALUES ($1,$2,$3)",
        )
        .bind(session)
        .bind(campaign)
        .bind(dm.id)
        .execute(db)
        .await
        .unwrap();
        let web = tempfile::tempdir().unwrap();
        let app = Self::router(db, &web);
        Self {
            app,
            campaign,
            session,
            dm,
            player,
            other,
            web,
        }
    }

    async fn character(&self, db: &PgPool, actor: &Actor, current: u32) -> Uuid {
        let id = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO grimoria.characters (id,campaign_id,account_id,name,status)
             VALUES ($1,$2,$3,'Personaggio sintetico','active')",
        )
        .bind(id)
        .bind(self.campaign)
        .bind(actor.id)
        .execute(db)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO grimoria.character_sheets
                (character_id,campaign_id,account_id,mode,revision,build,state)
             VALUES ($1,$2,$3,'transcription',1,'{}',$4)",
        )
        .bind(id)
        .bind(self.campaign)
        .bind(actor.id)
        .bind(json!({"level":3, "hitPoints":{"current":current,"maximum":24,"temporary":2}}))
        .execute(db)
        .await
        .unwrap();
        id
    }

    async fn request(
        &self,
        actor: &Actor,
        method: Method,
        path: &str,
        body: Option<&Value>,
    ) -> (StatusCode, Value) {
        let response = self
            .app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/api/v1/campaigns/{}{}", self.campaign, path))
                    .method(method)
                    .header(header::COOKIE, &actor.cookie)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(body.map_or_else(Body::empty, |value| Body::from(value.to_string())))
                    .unwrap(),
            )
            .await
            .unwrap();
        let status = response.status();
        let body = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
        (status, serde_json::from_slice(&body).unwrap_or(Value::Null))
    }

    async fn declaration(&self, ids: &[Uuid], kind: &str) -> Value {
        let (status, view) = self.request(&self.dm, Method::GET, "/rests", None).await;
        assert_eq!(status, StatusCode::OK, "{view}");
        json!({
            "protocolVersion": 1,
            "commandId": Uuid::new_v4(),
            "expectedSessionId": self.session,
            "expectedMembershipEpoch": view["membershipEpoch"],
            "kind": kind,
            "requirementsConfirmed": true,
            "participants": ids.iter().map(|id| {
                let row = view["participants"].as_array().unwrap().iter()
                    .find(|row| row["characterId"] == id.to_string()).unwrap();
                json!({"characterId":id, "expectedRevision":row["revision"]})
            }).collect::<Vec<_>>(),
        })
    }
}

async fn actor(db: &PgPool) -> Actor {
    let id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO grimoria.accounts (id, username, name, role, password_hash)
         VALUES ($1, $2, 'Persona sintetica', 'member', 'unused')",
    )
    .bind(id)
    .bind(id.to_string())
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
    let name = if grimoria_server::platform::secure_cookies() {
        "__Host-grimoria_session"
    } else {
        "grimoria_session"
    };
    Actor {
        id,
        cookie: format!("{name}={token}"),
    }
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn long_rest_is_atomic_private_and_idempotent(db: PgPool) {
    let table = Table::new(&db).await;
    assert!(table.web.path().exists());
    let selected = table.character(&db, &table.player, 10).await;
    let excluded = table.character(&db, &table.other, 5).await;
    let input = table.declaration(&[selected], "long").await;
    assert_eq!(
        table
            .request(&table.player, Method::POST, "/rests", Some(&input))
            .await
            .0,
        StatusCode::FORBIDDEN
    );
    let (a, b) = tokio::join!(
        table.request(&table.dm, Method::POST, "/rests", Some(&input)),
        table.request(&table.dm, Method::POST, "/rests", Some(&input))
    );
    assert_eq!(a.0, StatusCode::OK, "{}", a.1);
    assert_eq!(a, b);
    assert_eq!(a.1["participants"][0]["revision"], 2);
    assert_eq!(a.1["participants"][0]["pendingChoices"], 0);
    let path = format!("/characters/{selected}/rests");
    let (status, view) = table.request(&table.player, Method::GET, &path, None).await;
    assert_eq!(status, StatusCode::OK, "{view}");
    assert_eq!(
        view["pending"][0]["changes"]["after"]["hitPoints"]["current"],
        24
    );
    assert_eq!(
        table
            .request(&table.other, Method::GET, &path, None)
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    let excluded: (i32, Value) = sqlx::query_as(
        "SELECT revision,state FROM grimoria.character_sheets WHERE character_id=$1",
    )
    .bind(excluded)
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(excluded.0, 1);
    assert_eq!(excluded.1["hitPoints"]["current"], 5);
    let events: i64 =
        sqlx::query_scalar("SELECT count(*) FROM grimoria.game_events WHERE character_id=$1")
            .bind(selected)
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!(events, 1);
    let recipients: Vec<Uuid> = sqlx::query_scalar(
        "SELECT recipient_id FROM grimoria.outbox_events WHERE kind = 'character.sheet_changed'
         ORDER BY recipient_id",
    )
    .fetch_all(&db)
    .await
    .unwrap();
    let mut expected = vec![table.dm.id, table.player.id];
    expected.sort_unstable();
    assert_eq!(recipients, expected);
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn validates_attestation_override_and_every_selected_revision(db: PgPool) {
    let table = Table::new(&db).await;
    let first = table.character(&db, &table.player, 10).await;
    let second = table.character(&db, &table.other, 0).await;
    let ids = [first, second];
    let mut input = table.declaration(&ids, "long").await;
    input["requirementsConfirmed"] = json!(false);
    let response = table
        .request(&table.dm, Method::POST, "/rests", Some(&input))
        .await;
    assert_eq!(response.0, StatusCode::CONFLICT, "{}", response.1);
    assert_eq!(response.1["error"]["code"], "rest_requirements_unconfirmed");
    input["requirementsConfirmed"] = json!(true);
    let response = table
        .request(&table.dm, Method::POST, "/rests", Some(&input))
        .await;
    assert_eq!(response.0, StatusCode::CONFLICT, "{}", response.1);
    assert_eq!(response.1["error"]["code"], "rest_minimum_hp");
    input["participants"][1]["overrideReason"] = json!("Decisione concordata al tavolo");
    let last = usize::from(second > first);
    input["participants"][last]["expectedRevision"] = json!(0);
    let response = table
        .request(&table.dm, Method::POST, "/rests", Some(&input))
        .await;
    assert_eq!(response.0, StatusCode::CONFLICT, "{}", response.1);
    assert_eq!(response.1["error"]["code"], "revision_conflict");
    let declaration_count: i64 =
        sqlx::query_scalar("SELECT count(*) FROM grimoria.character_rests")
            .fetch_one(&db)
            .await
            .unwrap();
    let revisions: Vec<i32> = sqlx::query_scalar("SELECT revision FROM grimoria.character_sheets")
        .fetch_all(&db)
        .await
        .unwrap();
    assert_eq!(declaration_count, 0);
    assert_eq!(revisions, vec![1, 1]);
    sqlx::query(
        "INSERT INTO grimoria.character_sheet_lifecycle (character_id, stable) VALUES ($1, true)",
    )
    .bind(second)
    .execute(&db)
    .await
    .unwrap();
    input["participants"][last]["expectedRevision"] = json!(1);
    let response = table
        .request(&table.dm, Method::POST, "/rests", Some(&input))
        .await;
    assert_eq!(response.0, StatusCode::OK, "{}", response.1);
    let path = format!("/characters/{second}/rests");
    let view = table
        .request(&table.other, Method::GET, &path, None)
        .await
        .1;
    assert_eq!(
        view["pending"][0]["overrideReason"],
        "Decisione concordata al tavolo"
    );
    assert_eq!(
        view["pending"][0]["changes"]["after"]["hitPoints"]["current"],
        24
    );
    let stable = sqlx::query_scalar::<_, bool>(
        "SELECT stable FROM grimoria.character_sheet_lifecycle WHERE character_id=$1",
    )
    .bind(second)
    .fetch_one(&db)
    .await
    .unwrap();
    assert!(!stable);

    let mut exception = table.declaration(&[first], "long").await;
    exception["requirementsConfirmed"] = json!(false);
    exception["participants"][0]["overrideReason"] =
        json!("Deroga all’intervallo concordata al tavolo");
    let declared = table
        .request(&table.dm, Method::POST, "/rests", Some(&exception))
        .await;
    assert_eq!(declared.0, StatusCode::OK, "{}", declared.1);
    let history_path = format!("/history?characterId={first}");
    let history = table
        .request(&table.player, Method::GET, &history_path, None)
        .await
        .1;
    assert_eq!(
        history["events"][0]["after"]["requirementsConfirmed"],
        false
    );
    assert_eq!(
        history["events"][0]["after"]["overrideReason"],
        "Deroga all’intervallo concordata al tavolo"
    );
}

async fn add_hit_dice(db: &PgPool, character: Uuid) -> Uuid {
    let die = Uuid::new_v4();
    sqlx::query("UPDATE grimoria.character_sheets SET state = state || $2 WHERE character_id = $1")
        .bind(character)
        .bind(json!({
            "abilityScores": {
                "strength":10,"dexterity":10,"constitution":14,
                "intelligence":10,"wisdom":10,"charisma":10,
            },
            "resources":[{"id":die,"kind":"custom","key":"hit-dice.d8","current":2,"maximum":3}],
        }))
        .execute(db)
        .await
        .unwrap();
    die
}

fn resolution(view: &Value, choice: &Value, selection: Value) -> Value {
    json!({
        "protocolVersion":1,
        "commandId":Uuid::new_v4(),
        "expectedSessionId":view["sessionId"],
        "expectedRevision":view["revision"],
        "expectedMembershipEpoch":view["membershipEpoch"],
        "choiceId":choice["id"],
        "resolution":selection,
    })
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn pending_hit_dice_resume_and_resolve_once_after_a_physical_roll(db: PgPool) {
    let table = Table::new(&db).await;
    let character = table.character(&db, &table.player, 5).await;
    let excluded = table.character(&db, &table.other, 10).await;
    let die = add_hit_dice(&db, character).await;
    let path = format!("/characters/{character}/rests");
    let preview = table
        .request(&table.player, Method::GET, &path, None)
        .await
        .1;
    assert_eq!(preview["short"]["choices"][0]["kind"], "spendHitDice");
    assert_eq!(preview["short"]["choices"][0]["constitutionModifier"], 2);
    assert_eq!(preview["pending"], json!([]));
    let input = table.declaration(&[character], "short").await;
    let declared = table
        .request(&table.dm, Method::POST, "/rests", Some(&input))
        .await;
    assert_eq!(declared.0, StatusCode::OK, "{}", declared.1);
    assert_eq!(declared.1["participants"][0]["pendingChoices"], 1);
    let attempt = table.declaration(&[character], "long").await;
    assert_eq!(
        table
            .request(&table.dm, Method::POST, "/rests", Some(&attempt))
            .await
            .1["error"]["code"],
        "rest_choices_pending"
    );
    let unrelated = table.declaration(&[excluded], "long").await;
    assert_eq!(
        table
            .request(&table.dm, Method::POST, "/rests", Some(&unrelated))
            .await
            .0,
        StatusCode::OK
    );
    let view = table
        .request(&table.player, Method::GET, &path, None)
        .await
        .1;
    let rest = declared.1["restId"].as_str().unwrap();
    let resolve_path = format!("{path}/{rest}/choices");
    let choice = &view["pending"][0]["choices"][0];
    assert_eq!(choice["canResolve"], true);
    let mut roll = resolution(
        &view,
        choice,
        json!({
            "kind":"spendHitDice","rolls":[{"resourceId":die,"result":9}]
        }),
    );
    assert_eq!(
        table
            .request(&table.player, Method::POST, &resolve_path, Some(&roll))
            .await
            .0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        table
            .request(&table.other, Method::POST, &resolve_path, Some(&roll))
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        table
            .request(&table.dm, Method::POST, &resolve_path, Some(&roll))
            .await
            .0,
        StatusCode::FORBIDDEN
    );
    roll["resolution"]["rolls"][0]["result"] = json!(4);
    let mut competing = roll.clone();
    competing["commandId"] = json!(Uuid::new_v4());
    let (a, b) = tokio::join!(
        table.request(&table.player, Method::POST, &resolve_path, Some(&roll)),
        table.request(&table.player, Method::POST, &resolve_path, Some(&competing)),
    );
    let (accepted, winning) = match (a.0, b.0) {
        (StatusCode::OK, StatusCode::CONFLICT) => (a, roll),
        (StatusCode::CONFLICT, StatusCode::OK) => (b, competing),
        _ => panic!("A={a:?}, B={b:?}"),
    };
    assert_eq!(
        table
            .request(&table.player, Method::POST, &resolve_path, Some(&winning))
            .await,
        accepted
    );
    let view = table
        .request(&table.player, Method::GET, &path, None)
        .await
        .1;
    assert_eq!(view["pending"][0]["choices"], json!([]));
    assert_eq!(
        view["pending"][0]["changes"]["after"]["hitPoints"]["current"],
        11
    );
    assert_eq!(
        view["pending"][0]["changes"]["after"]["resources"][0]["current"],
        1
    );
    let direct = table
        .request(
            &table.player,
            Method::GET,
            &format!("/history?characterId={character}"),
            None,
        )
        .await
        .1;
    assert_eq!(direct["events"][0]["kind"], "rest.choice_resolved");
    assert_eq!(
        direct["events"][0]["after"]["resolution"]["rolls"][0]["result"],
        4
    );
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn old_enrollment_cannot_resolve_and_skip_can_finish_after_the_session(db: PgPool) {
    let table = Table::new(&db).await;
    let character = table.character(&db, &table.player, 5).await;
    add_hit_dice(&db, character).await;
    let path = format!("/characters/{character}/rests");
    let input = table.declaration(&[character], "short").await;
    let declared = table
        .request(&table.dm, Method::POST, "/rests", Some(&input))
        .await;
    assert_eq!(declared.0, StatusCode::OK, "{}", declared.1);
    let rest = declared.1["restId"].as_str().unwrap();
    let resolve_path = format!("{path}/{rest}/choices");
    let view = table
        .request(&table.player, Method::GET, &path, None)
        .await
        .1;
    let skip = resolution(
        &view,
        &view["pending"][0]["choices"][0],
        json!({"kind":"skip"}),
    );

    sqlx::query("UPDATE grimoria.characters SET status = 'inactive' WHERE id = $1")
        .bind(character)
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(
        table
            .request(&table.player, Method::POST, &resolve_path, Some(&skip))
            .await
            .0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        table
            .request(&table.player, Method::GET, &path, None)
            .await
            .1["pending"],
        json!([])
    );
    sqlx::query("UPDATE grimoria.characters SET status = 'active' WHERE id = $1")
        .bind(character)
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("UPDATE grimoria.memberships SET revoked_at=clock_timestamp() WHERE campaign_id=$1 AND account_id=$2")
        .bind(table.campaign).bind(table.player.id).execute(&db).await.unwrap();
    assert_eq!(
        table
            .request(&table.player, Method::GET, &path, None)
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    sqlx::query(
        "UPDATE grimoria.memberships SET revoked_at=NULL, joined_at=clock_timestamp()
         WHERE campaign_id=$1 AND account_id=$2",
    )
    .bind(table.campaign)
    .bind(table.player.id)
    .execute(&db)
    .await
    .unwrap();
    let renewed = table
        .request(&table.player, Method::GET, &path, None)
        .await
        .1;
    assert_eq!(renewed["pending"], json!([]));
    assert_ne!(renewed["membershipEpoch"], view["membershipEpoch"]);
    assert_eq!(
        table
            .request(&table.player, Method::POST, &resolve_path, Some(&skip))
            .await
            .1["error"]["code"],
        "membership_changed"
    );
    let input = table.declaration(&[character], "short").await;
    let declared = table
        .request(&table.dm, Method::POST, "/rests", Some(&input))
        .await;
    assert_eq!(declared.0, StatusCode::OK, "{}", declared.1);
    let rest = declared.1["restId"].as_str().unwrap();
    let resolve_path = format!("{path}/{rest}/choices");
    sqlx::query("UPDATE grimoria.game_sessions SET ended_at = clock_timestamp(), ended_by = $2 WHERE id = $1")
        .bind(table.session).bind(table.dm.id).execute(&db).await.unwrap();
    let view = table
        .request(&table.player, Method::GET, &path, None)
        .await
        .1;
    let choice = &view["pending"][0]["choices"][0];
    assert_eq!(view["sessionId"], Value::Null);
    assert_eq!(choice["canResolve"], false);
    assert_eq!(choice["canSkip"], true);
    let skip = resolution(&view, choice, json!({"kind":"skip"}));
    let response = table
        .request(&table.player, Method::POST, &resolve_path, Some(&skip))
        .await;
    assert_eq!(response.0, StatusCode::OK, "{}", response.1);
    assert_eq!(response.1["pendingChoices"], 0);
    let session_id: Uuid = sqlx::query_scalar(
        "SELECT session_id FROM grimoria.game_events WHERE character_id=$1 AND kind='rest.choice_skipped'",
    ).bind(character).fetch_one(&db).await.unwrap();
    assert_eq!(session_id, table.session);
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn deferred_conversion_locks_only_the_pool_waiting_to_recover(db: PgPool) {
    const RESURGENCE: &str = "feature.phb-2024.classfeature-druid-xphb-5-wild-resurgence";
    const WILD_SHAPE: &str = "resource.phb-2024.druid-wild-shape-1-1";
    let table = Table::new(&db).await;
    let character = table.character(&db, &table.player, 24).await;
    let catalog = qualified::Catalog::install(&db, &table).await;
    catalog
        .entry(&db, RESURGENCE, "feature", 3, json!({}), true)
        .await;
    catalog
        .entry(&db, WILD_SHAPE, "resource", 1, json!({}), true)
        .await;
    catalog.pin(&db, &table, character, RESURGENCE, 3).await;
    catalog.pin(&db, &table, character, WILD_SHAPE, 1).await;
    let wild = Uuid::new_v4();
    let slot = Uuid::new_v4();
    let unrelated = Uuid::new_v4();
    let reference = |id, rev| json!({"entryId":id,"revision":rev,"packId":"official.phb-2024","packVersion":"1.3.0"});
    sqlx::query("UPDATE grimoria.character_sheets SET state = state || $2, evaluation = $3 WHERE character_id = $1")
        .bind(character)
        .bind(json!({"resources":[
            {"id":wild,"key":WILD_SHAPE,"kind":"custom","current":2,"maximum":2,"reference":reference(WILD_SHAPE,1)},
            {"id":slot,"kind":"spellSlot","slotLevel":1,"current":1,"maximum":2},
            {"id":unrelated,"kind":"custom","current":2,"maximum":2},
        ]}))
        .bind(json!({"grants":[{"benefit":{"kind":"entry","entry":reference(RESURGENCE,3)}}]}))
        .execute(&db)
        .await
        .unwrap();
    let input = table.declaration(&[character], "short").await;
    let declared = table
        .request(&table.dm, Method::POST, "/rests", Some(&input))
        .await;
    assert_eq!(declared.0, StatusCode::OK, "{}", declared.1);
    let path = format!("/characters/{character}");
    let runtime_path = format!("{path}/runtime");
    let runtime = table
        .request(&table.player, Method::GET, &runtime_path, None)
        .await
        .1;
    assert_eq!(runtime["conversions"], json!([]));
    let spend = |resource, revision: &Value| {
        json!({
            "protocolVersion":1, "commandId":Uuid::new_v4(),
            "expectedSessionId":runtime["sessionId"], "expectedMembershipEpoch":runtime["membershipEpoch"],
            "expectedRevision":revision, "operation":{"kind":"spendResource","resourceId":resource,"amount":1},
        })
    };
    let blocked = table
        .request(
            &table.player,
            Method::POST,
            &runtime_path,
            Some(&spend(wild, &runtime["revision"])),
        )
        .await;
    assert_eq!(blocked.0, StatusCode::CONFLICT, "{}", blocked.1);
    assert!(
        blocked.1["error"]["message"]
            .as_str()
            .unwrap()
            .contains("scelta del riposo")
    );
    let other = table
        .request(
            &table.player,
            Method::POST,
            &runtime_path,
            Some(&spend(unrelated, &runtime["revision"])),
        )
        .await;
    assert_eq!(other.0, StatusCode::OK, "{}", other.1);
    let rests_path = format!("{path}/rests");
    let view = table
        .request(&table.player, Method::GET, &rests_path, None)
        .await
        .1;
    let rest = &view["pending"][0];
    assert_eq!(rest["choices"][0]["choice"]["kind"], "convertWildShape");
    let skip = resolution(&view, &rest["choices"][0], json!({"kind":"skip"}));
    let resolution_path = format!("{rests_path}/{}/choices", rest["restId"].as_str().unwrap());
    assert_eq!(
        table
            .request(&table.player, Method::POST, &resolution_path, Some(&skip))
            .await
            .0,
        StatusCode::OK
    );
    let current = table
        .request(&table.player, Method::GET, &runtime_path, None)
        .await
        .1;
    let resources = current["resources"].as_array().unwrap();
    assert_eq!(
        resources
            .iter()
            .find(|row| row["id"] == json!(wild))
            .unwrap()["current"],
        2
    );
    assert_eq!(
        resources
            .iter()
            .find(|row| row["id"] == json!(unrelated))
            .unwrap()["current"],
        1
    );
    assert_eq!(current["conversions"][0]["id"], "wildShapeToSlot");
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn revoked_catalog_visibility_redacts_rest_history_and_portent_preview(db: PgPool) {
    const PORTENT: &str = "feature.phb-2024.subclassfeature-wizard-xphb-diviner-xphb-3-portent";
    const WILD_SHAPE: &str = "resource.phb-2024.druid-wild-shape-1-1";
    let table = Table::new(&db).await;
    let character = table.character(&db, &table.player, 24).await;
    let catalog = qualified::Catalog::install(&db, &table).await;
    catalog
        .entry(&db, PORTENT, "feature", 3, json!({}), true)
        .await;
    catalog
        .entry(&db, WILD_SHAPE, "resource", 1, json!({}), true)
        .await;
    catalog.pin(&db, &table, character, PORTENT, 3).await;
    catalog.pin(&db, &table, character, WILD_SHAPE, 1).await;
    let wild = Uuid::new_v4();
    let reference = |id, rev| json!({"entryId":id,"revision":rev,"packId":"official.phb-2024","packVersion":"1.3.0"});
    sqlx::query("UPDATE grimoria.character_sheets SET state = state || $2, evaluation = $3 WHERE character_id = $1")
        .bind(character)
        .bind(json!({"resources":[
            {"id":wild,"key":WILD_SHAPE,"kind":"custom","current":1,"maximum":2,"reference":reference(WILD_SHAPE,1)},
        ]}))
        .bind(json!({"grants":[{"benefit":{"kind":"entry","entry":reference(PORTENT,3)}}]}))
        .execute(&db)
        .await
        .unwrap();
    let input = table.declaration(&[character], "long").await;
    let declared = table
        .request(&table.dm, Method::POST, "/rests", Some(&input))
        .await;
    assert_eq!(declared.0, StatusCode::OK, "{}", declared.1);
    let path = format!("/characters/{character}/rests");
    let view = table
        .request(&table.player, Method::GET, &path, None)
        .await
        .1;
    let rest = &view["pending"][0];
    assert_eq!(
        rest["changes"]["after"]["resources"][0]["resourceId"],
        json!(wild)
    );
    assert_eq!(rest["choices"][0]["choice"]["kind"], "recordPortent");
    let roll = resolution(
        &view,
        &rest["choices"][0],
        json!({"kind":"recordPortent","results":[3,17]}),
    );
    let resolution_path = format!("{path}/{}/choices", rest["restId"].as_str().unwrap());
    assert_eq!(
        table
            .request(&table.player, Method::POST, &resolution_path, Some(&roll))
            .await
            .0,
        StatusCode::OK
    );
    sqlx::query("UPDATE grimoria.catalog_entries SET visibility = 'dm' WHERE entry_id = ANY($1)")
        .bind([PORTENT, WILD_SHAPE].as_slice())
        .execute(&db)
        .await
        .unwrap();
    let view = table
        .request(&table.player, Method::GET, &path, None)
        .await
        .1;
    assert_eq!(
        view["pending"][0]["changes"]["after"]["resources"],
        json!([])
    );
    assert_eq!(
        view["pending"][0]["changes"]["after"]["portent"],
        Value::Null
    );
    assert_eq!(view["long"]["changes"]["before"]["portent"], Value::Null);
    let history_path = format!("/history?characterId={character}");
    let history = table
        .request(&table.player, Method::GET, &history_path, None)
        .await
        .1;
    assert_eq!(
        history["events"][0]["after"]["resolution"]["kind"],
        "recordPortent"
    );
    assert_eq!(
        history["events"][0]["after"]["resolution"]["results"],
        Value::Null
    );
    assert_eq!(history["events"][1]["after"]["resources"], json!([]));
    let history = table
        .request(&table.dm, Method::GET, &history_path, None)
        .await
        .1;
    assert_eq!(
        history["events"][0]["after"]["resolution"]["results"],
        json!([3, 17])
    );
    assert_eq!(
        history["events"][1]["after"]["resources"][0]["resourceId"],
        json!(wild)
    );
}

#[path = "game_rest/casting_requirements.rs"]
mod casting_requirements;
#[path = "game_rest/consenting_defenses.rs"]
mod consenting_defenses;
#[path = "game_rest/haste_concentration.rs"]
mod haste_concentration;
#[path = "game_rest/magic_casting.rs"]
mod magic_casting;
#[path = "game_rest/simultaneous_damage.rs"]
mod simultaneous_damage;
#[path = "game_rest/spell_grants.rs"]
mod spell_grants;

#[path = "game_rest/created_objects.rs"]
mod created_objects;
#[path = "game_rest/creature_antimagic.rs"]
mod creature_antimagic;
#[path = "game_rest/environmental_suppression.rs"]
mod environmental_suppression;
#[path = "game_rest/magic_suppression.rs"]
mod magic_suppression;
#[path = "game_rest/reselections.rs"]
mod reselections;
#[path = "game_rest/sentient_casting.rs"]
mod sentient_casting;
#[path = "game_rest/transformations.rs"]
mod transformations;

#[path = "game_rest/object_forms.rs"]
mod object_forms;

#[cfg(feature = "private-corpus-qa")]
#[path = "game_rest/physical_formula_matrix.rs"]
mod physical_formula_matrix;
#[cfg(feature = "private-corpus-qa")]
#[path = "game_rest/simultaneous_damage_matrix.rs"]
mod simultaneous_damage_matrix;
