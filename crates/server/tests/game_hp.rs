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

impl Actor {
    async fn new(db: &PgPool) -> Self {
        let id = Uuid::new_v4();
        let token = format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
        sqlx::query(
            "INSERT INTO grimoria.accounts (id, username, name, role, password_hash)
             VALUES ($1, $2, 'Persona sintetica', 'member', 'unused')",
        )
        .bind(id)
        .bind(id.to_string())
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
        let name = if grimoria_server::platform::secure_cookies() {
            "__Host-grimoria_session"
        } else {
            "grimoria_session"
        };
        Self {
            id,
            cookie: format!("{name}={token}"),
        }
    }
}

struct Fixture {
    app: Router,
    campaign: Uuid,
    character: Uuid,
    dm: Actor,
    second_dm: Actor,
    player: Actor,
    other: Actor,
}

impl Fixture {
    async fn new(db: &PgPool, initial_hp: Value) -> Self {
        grimoria_storage::migrate(db.connect_options().to_url_lossy().as_str())
            .await
            .unwrap();
        let dm = Actor::new(db).await;
        let second_dm = Actor::new(db).await;
        let player = Actor::new(db).await;
        let other = Actor::new(db).await;
        let campaign = Uuid::new_v4();
        let character = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO grimoria.campaigns (id, name, owner_id)
             VALUES ($1, 'Tavolo sintetico', $2)",
        )
        .bind(campaign)
        .bind(dm.id)
        .execute(db)
        .await
        .unwrap();
        for (actor, role) in [
            (&dm, "dm"),
            (&second_dm, "dm"),
            (&player, "player"),
            (&other, "player"),
        ] {
            sqlx::query(
                "INSERT INTO grimoria.memberships (campaign_id, account_id, role) VALUES ($1, $2, $3)",
            )
            .bind(campaign)
            .bind(actor.id)
            .bind(role)
            .execute(db)
            .await
            .unwrap();
        }
        sqlx::query(
            "INSERT INTO grimoria.characters (id, campaign_id, account_id, name, status)
             VALUES ($1, $2, $3, 'Edda del Porto', 'active')",
        )
        .bind(character)
        .bind(campaign)
        .bind(player.id)
        .execute(db)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO grimoria.character_sheets (character_id, campaign_id, account_id, mode, build, state)
             VALUES ($1, $2, $3, 'transcription', '{}'::jsonb, $4)",
        )
        .bind(character)
        .bind(campaign)
        .bind(player.id)
        .bind(json!({"hitPoints": initial_hp, "items": [{"name": "Taccuino sintetico"}]}))
        .execute(db)
        .await
        .unwrap();
        Self {
            app: grimoria_server::platform::router(db.clone()),
            campaign,
            character,
            dm,
            second_dm,
            player,
            other,
        }
    }

    fn hp(&self) -> String {
        format!("/characters/{}/hp", self.character)
    }

    async fn request(
        &self,
        actor: &Actor,
        method: Method,
        path: &str,
        body: Value,
    ) -> (StatusCode, Value) {
        let response = self
            .app
            .clone()
            .oneshot(
                Request::builder()
                    .method(method)
                    .uri(format!("/api/v1/campaigns/{}{}", self.campaign, path))
                    .header(header::COOKIE, &actor.cookie)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(body.to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        let status = response.status();
        assert_eq!(
            response.headers()[header::CACHE_CONTROL],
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

    async fn get(&self, actor: &Actor, path: &str) -> Value {
        let (status, value) = self.request(actor, Method::GET, path, Value::Null).await;
        assert_eq!(status, StatusCode::OK, "{value}");
        value
    }

    async fn post(&self, actor: &Actor, path: &str, body: Value) -> Value {
        let (status, value) = self.request(actor, Method::POST, path, body).await;
        assert_eq!(status, StatusCode::OK, "{value}");
        value
    }
}

fn command(view: &Value, operation: Value) -> Value {
    json!({
        "protocolVersion": 1,
        "commandId": Uuid::new_v4(),
        "expectedRevision": view["revision"],
        "expectedSessionId": view["sessionId"],
        "expectedMembershipEpoch": view["membershipEpoch"],
        "operation": operation,
    })
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn played_sheet_reads_legacy_hp_and_keeps_lifecycle_separate(db: PgPool) {
    let t = Fixture::new(&db, json!({"current":4,"maximum":12})).await;
    let path = t.hp();
    let player = t.get(&t.player, &path).await;
    assert_eq!(
        player["hitPoints"],
        json!({"current":4,"maximum":12,"temporary":0})
    );
    assert_eq!(player["capabilities"]["editCurrent"], false);
    let heal = command(&player, json!({"kind":"heal","amount":4}));
    assert_eq!(
        t.request(&t.player, Method::POST, &path, heal).await.0,
        StatusCode::FORBIDDEN
    );
    let dm = t.get(&t.dm, &path).await;
    assert_eq!(dm["capabilities"]["editCurrent"], true);

    t.post(
        &t.dm,
        &path,
        command(&dm, json!({"kind":"grantTemporary","amount":3})),
    )
    .await;
    let zero = t
        .post(
            &t.dm,
            &path,
            command(
                &t.get(&t.dm, &path).await,
                json!({"kind":"setCurrent","current":0}),
            ),
        )
        .await;
    assert_eq!(
        zero["resolution"]["after"],
        json!({"current":0,"maximum":12,"temporary":3})
    );
    let lifecycle_rows: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM grimoria.character_sheet_lifecycle WHERE character_id = $1",
    )
    .bind(t.character)
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(lifecycle_rows, 0);
    let healed = t
        .post(
            &t.dm,
            &path,
            command(
                &t.get(&t.dm, &path).await,
                json!({"kind":"heal","amount":50}),
            ),
        )
        .await;
    assert_eq!(
        healed["resolution"]["after"],
        json!({"current":12,"maximum":12,"temporary":3})
    );
    let state: Value =
        sqlx::query_scalar("SELECT state FROM grimoria.character_sheets WHERE character_id = $1")
            .bind(t.character)
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!(state["items"], json!([{"name":"Taccuino sintetico"}]));
    let declared = t
        .post(
            &t.dm,
            &format!("/characters/{}/death", t.character),
            json!({
                "revision": healed["revision"], "action": "declare",
            }),
        )
        .await;
    assert_eq!(declared["lifecycle"]["deathState"], "pending");
    let pending = t.get(&t.dm, &path).await;
    assert_eq!(pending["capabilities"]["editCurrent"], false);
    assert_eq!(
        t.request(
            &t.dm,
            Method::POST,
            &path,
            command(&pending, json!({"kind":"heal","amount":1}))
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn game_hp_preview_assistance_and_history_are_private(db: PgPool) {
    let t = Fixture::new(&db, json!({"current":12,"maximum":20,"temporary":2})).await;
    let path = t.hp();
    let session = t.post(&t.dm, "/sessions", json!({})).await;
    let initial = t.get(&t.dm, &path).await;
    let owner_sync = t.get(&t.player, "/sync").await;
    let other_sync = t.get(&t.other, "/sync").await;
    t.post(
        &t.dm,
        &path,
        command(
            &initial,
            json!({
                "kind":"configureRules","mode":"assisted","defenses":[
                    {"type":"fire","kind":"resistance","applicability":"always"},
                    {"type":"cold","kind":"vulnerability","applicability":"always"},
                    {"type":"acid","kind":"immunity","applicability":"always"},
                    {"type":"poison","kind":"immunity","applicability":"table"},
                ],
            }),
        ),
    )
    .await;
    let assisted = t.get(&t.player, &path).await;
    assert_eq!(assisted["sessionId"], session["id"]);
    assert!(assisted.get("defenses").is_none());
    assert_eq!(
        t.request(&t.other, Method::GET, &path, Value::Null).await.0,
        StatusCode::NOT_FOUND
    );
    let maximum = command(&assisted, json!({"kind":"setMaximum","maximum":25}));
    assert_eq!(
        t.request(&t.player, Method::POST, &path, maximum).await.0,
        StatusCode::FORBIDDEN
    );
    let mut damage = json!({"kind":"damage","basis":"original","parts":[
        {"type":"fire","amount":7},{"type":"cold","amount":2},
        {"type":"acid","amount":9},{"type":"generic","amount":4},
    ]});
    let preview = t.post(&t.player, &format!("{path}/preview"), json!({
        "expectedRevision": assisted["revision"], "expectedSessionId": assisted["sessionId"],
        "expectedMembershipEpoch": assisted["membershipEpoch"], "operation": damage,
    })).await;
    assert_eq!(preview["requiresConfirmation"], true);
    assert_eq!(preview["resolution"]["parts"][0]["finalAmount"], 3);
    assert_eq!(preview["resolution"]["parts"][1]["finalAmount"], 4);
    assert_eq!(preview["resolution"]["parts"][2]["finalAmount"], 0);
    assert_eq!(preview["resolution"]["parts"][3]["damageType"], Value::Null);
    assert_eq!(
        preview["resolution"]["after"],
        json!({"current":3,"maximum":20,"temporary":0})
    );
    let (status, rejected) = t
        .request(
            &t.player,
            Method::POST,
            &path,
            command(&assisted, damage.clone()),
        )
        .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(rejected["error"]["code"], "confirmation_required");
    damage["confirmAssisted"] = true.into();
    let applied = t.post(&t.player, &path, command(&assisted, damage)).await;
    assert_eq!(applied["resolution"], preview["resolution"]);

    let latest = t.get(&t.player, &path).await;
    let uncertain =
        json!({"kind":"damage","basis":"original","parts":[{"type":"poison","amount":9}]});
    let (_, problem) = t
        .request(
            &t.player,
            Method::POST,
            &path,
            command(&latest, uncertain.clone()),
        )
        .await;
    assert_eq!(problem["error"]["code"], "manual_damage_required");
    let mut override_damage = uncertain;
    override_damage["overrideFinal"] = json!([1]);
    let override_command = command(&latest, override_damage.clone());
    assert_eq!(
        t.request(&t.player, Method::POST, &path, override_command.clone())
            .await
            .0,
        StatusCode::FORBIDDEN
    );
    let dm_view = t.get(&t.second_dm, &path).await;
    let adjudicated = t
        .post(&t.second_dm, &path, command(&dm_view, override_damage))
        .await;
    assert_eq!(adjudicated["resolution"]["parts"][0]["originalAmount"], 9);
    assert_eq!(adjudicated["resolution"]["parts"][0]["finalAmount"], 1);
    assert_eq!(adjudicated["resolution"]["after"]["current"], 2);

    let timeline = t
        .get(&t.player, &format!("/history?characterId={}", t.character))
        .await;
    let events = timeline["events"].as_array().unwrap();
    assert_eq!(events.len(), 3);
    let damage = events
        .iter()
        .find(|event| event["id"] == adjudicated["eventId"])
        .unwrap();
    assert_eq!(damage["kind"], "hp.damaged");
    assert_eq!(damage["actorId"], json!(t.second_dm.id));
    assert_eq!(damage["sessionId"], session["id"]);
    assert_eq!(damage["before"]["hitPoints"]["current"], 3);
    assert_eq!(damage["after"]["overridden"], true);
    assert!(!timeline.to_string().contains("applicability"));
    assert_eq!(t.get(&t.other, "/history").await["events"], json!([]));

    let own_replay = t
        .get(
            &t.player,
            &format!(
                "/sync?cursor={}",
                owner_sync["sync"]["cursor"].as_str().unwrap()
            ),
        )
        .await;
    let other_replay = t
        .get(
            &t.other,
            &format!(
                "/sync?cursor={}",
                other_sync["sync"]["cursor"].as_str().unwrap()
            ),
        )
        .await;
    assert_eq!(own_replay["sync"]["events"].as_array().unwrap().len(), 3);
    assert_eq!(
        own_replay["sync"]["events"][0]["kind"],
        "character.sheet_changed"
    );
    assert_eq!(other_replay["sync"]["events"], json!([]));
    assert_eq!(other_replay["sync"]["cursor"], other_sync["sync"]["cursor"]);
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn game_hp_serializes_two_writers_and_replays_an_exact_command_once(db: PgPool) {
    let t = Fixture::new(&db, json!({"current":10,"maximum":20,"temporary":2})).await;
    let path = t.hp();
    let initial = t.get(&t.dm, &path).await;
    let first = command(
        &initial,
        json!({"kind":"damage","basis":"final","parts":[{"type":"fire","amount":3}]}),
    );
    let second = command(
        &t.get(&t.second_dm, &path).await,
        json!({"kind":"setCurrent","current":7}),
    );
    let (a, b) = tokio::join!(
        t.request(&t.dm, Method::POST, &path, first.clone()),
        t.request(&t.second_dm, Method::POST, &path, second.clone()),
    );
    let (winner, original, outcome, loser) = if a.0 == StatusCode::OK {
        (&t.dm, first, a.1, b)
    } else {
        assert_eq!(b.0, StatusCode::OK, "{}", b.1);
        (&t.second_dm, second, b.1, a)
    };
    assert_eq!(loser.0, StatusCode::CONFLICT);
    assert_eq!(loser.1["error"]["code"], "revision_conflict");
    let latest = t.get(&t.dm, &path).await;
    assert_eq!(latest["revision"], 2);
    assert_eq!(latest["hitPoints"], outcome["resolution"]["after"]);
    let later = t
        .post(
            &t.dm,
            &path,
            command(&latest, json!({"kind":"heal","amount":1})),
        )
        .await;
    assert_eq!(later["revision"], 3);
    assert_eq!(t.post(winner, &path, original.clone()).await, outcome);
    let mut changed_command = original;
    changed_command["expectedRevision"] = json!(3);
    assert_eq!(
        t.request(winner, Method::POST, &path, changed_command)
            .await
            .0,
        StatusCode::CONFLICT
    );
    assert_eq!(
        t.get(&t.dm, "/history").await["events"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn game_hp_rejects_an_old_session_or_enrollment(db: PgPool) {
    let t = Fixture::new(&db, json!({"current":4,"maximum":12,"temporary":0})).await;
    let path = t.hp();
    let session = t.post(&t.dm, "/sessions", json!({})).await;
    let view = t.get(&t.player, &path).await;
    let stale = command(&view, json!({"kind":"heal","amount":1}));
    let (status, _) = t
        .request(
            &t.dm,
            Method::POST,
            &format!("/sessions/{}/end", session["id"].as_str().unwrap()),
            json!({}),
        )
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    t.post(&t.dm, "/sessions", json!({})).await;
    let (status, problem) = t.request(&t.player, Method::POST, &path, stale).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(problem["error"]["code"], "session_changed");

    let latest = t.get(&t.player, &path).await;
    assert_eq!(latest["hitPoints"]["current"], 4);
    let active = command(&latest, json!({"kind":"heal","amount":2}));
    let mut missing_session = active.clone();
    missing_session
        .as_object_mut()
        .unwrap()
        .remove("expectedSessionId");
    assert_eq!(
        t.request(&t.player, Method::POST, &path, missing_session)
            .await
            .0,
        StatusCode::BAD_REQUEST
    );
    t.post(&t.player, &path, active.clone()).await;
    let accepted = t.get(&t.player, &path).await;
    let queued = command(&accepted, json!({"kind":"heal","amount":1}));
    let (status, _) = t
        .request(
            &t.dm,
            Method::DELETE,
            &format!("/members/{}", t.player.id),
            Value::Null,
        )
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert_eq!(
        t.request(&t.player, Method::POST, &path, active.clone())
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    sqlx::query(
        "UPDATE grimoria.memberships SET joined_at = clock_timestamp(), revoked_at = NULL
                 WHERE campaign_id = $1 AND account_id = $2",
    )
    .bind(t.campaign)
    .bind(t.player.id)
    .execute(&db)
    .await
    .unwrap();
    let renewed = t.get(&t.player, &path).await;
    assert_ne!(renewed["membershipEpoch"], accepted["membershipEpoch"]);
    assert_eq!(renewed["revision"], accepted["revision"]);
    assert_eq!(renewed["sessionId"], accepted["sessionId"]);
    let (status, stale_enrollment) = t.request(&t.player, Method::POST, &path, queued).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(stale_enrollment["error"]["code"], "membership_changed");
    let mut spoofed_retry = active;
    spoofed_retry["expectedMembershipEpoch"] = renewed["membershipEpoch"].clone();
    assert_eq!(
        t.request(&t.player, Method::POST, &path, spoofed_retry)
            .await
            .0,
        StatusCode::CONFLICT
    );
    assert_eq!(t.get(&t.player, &path).await["hitPoints"]["current"], 6);
    assert_eq!(
        t.get(&t.dm, "/history").await["events"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn removing_the_slider_permission_blocks_its_previewed_command_but_allows_healing(
    db: PgPool,
) {
    let t = Fixture::new(&db, json!({"current":4,"maximum":12,"temporary":0})).await;
    let path = t.hp();
    t.post(&t.dm, "/sessions", json!({})).await;
    let before = t.get(&t.player, &path).await;
    let correction = json!({"kind":"setCurrent","current":10});
    t.post(
        &t.player,
        &format!("{path}/preview"),
        json!({
            "expectedRevision": before["revision"], "expectedSessionId": before["sessionId"],
            "expectedMembershipEpoch": before["membershipEpoch"], "operation": correction,
        }),
    )
    .await;
    let previous_policy = t.get(&t.dm, "/game/policy").await;
    let (status, policy) = t
        .request(
            &t.dm,
            Method::PUT,
            "/game/policy",
            json!({
                "protocolVersion":1, "commandId":Uuid::new_v4(), "expectedRevision":0,
                "expectedMembershipEpoch": previous_policy["membershipEpoch"], "outsideSession":false, "actions":{"currentHp":true,"profile":true},
                "details":{"hitPoints":{"setCurrent":false}},
            }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{policy}");
    let (status, _) = t
        .request(&t.player, Method::POST, &path, command(&before, correction))
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let after_policy = t.get(&t.player, &path).await;
    assert_eq!(after_policy["revision"], before["revision"]);
    assert_eq!(after_policy["capabilities"]["editCurrent"], false);
    assert_eq!(after_policy["capabilities"]["applyHealing"], true);
    assert_eq!(after_policy["capabilities"]["applyDamage"], true);
    let healed = t
        .post(
            &t.player,
            &path,
            command(&after_policy, json!({"kind":"heal","amount":1})),
        )
        .await;
    assert_eq!(healed["resolution"]["after"]["current"], 5);
    assert_eq!(
        t.get(&t.dm, &path).await["capabilities"]["editCurrent"],
        true
    );
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn game_death_saves_keep_the_natural_die_retry_and_archival_distinct(db: PgPool) {
    let t = Fixture::new(&db, json!({"current":0,"maximum":12,"temporary":2})).await;
    let path = t.hp();
    let death_path = format!("/characters/{}/death", t.character);
    assert_eq!(
        t.get(&t.player, &path).await["capabilities"]["recordDeathSave"],
        false
    );
    t.post(&t.dm, "/sessions", json!({})).await;
    let view = t.get(&t.player, &path).await;
    assert_eq!(
        view["life"],
        json!({"state":"dying","successes":0,"failures":0})
    );
    let advance = command(&view, json!({"kind":"deathSave","natural":19,"total":20}));
    assert_eq!(
        t.request(&t.other, Method::POST, &path, advance.clone())
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    let success = t.post(&t.player, &path, advance).await;
    assert_eq!(success["life"]["successes"], 1);
    assert!(success["resolution"].is_null());

    let view = t.get(&t.player, &path).await;
    let first = command(&view, json!({"kind":"deathSave","natural":1,"total":21}));
    let two_failures = t.post(&t.player, &path, first).await;
    assert_eq!(two_failures["life"]["failures"], 2);
    let view = t.get(&t.player, &path).await;
    let last = command(&view, json!({"kind":"deathSave","natural":9,"total":9}));
    let pending = t.post(&t.player, &path, last.clone()).await;
    assert_eq!(
        pending["life"],
        json!({"state":"pending","successes":1,"failures":3})
    );
    assert_eq!(t.post(&t.player, &path, last).await, pending);
    let status: String = sqlx::query_scalar("SELECT status FROM grimoria.characters WHERE id=$1")
        .bind(t.character)
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(status, "active");
    assert_eq!(
        t.request(
            &t.player,
            Method::POST,
            &death_path,
            json!({"revision":pending["revision"],"action":"finalize"})
        )
        .await
        .0,
        StatusCode::FORBIDDEN,
    );

    t.post(
        &t.dm,
        &death_path,
        json!({"revision":pending["revision"],"action":"reverse"}),
    )
    .await;
    let revived_dying = t.get(&t.player, &path).await;
    assert_eq!(
        revived_dying["life"],
        json!({"state":"dying","successes":0,"failures":0})
    );
    let nat20 = command(
        &revived_dying,
        json!({"kind":"deathSave","natural":20,"total":25}),
    );
    let regained = t.post(&t.player, &path, nat20).await;
    assert_eq!(regained["life"]["state"], "healthy");
    assert_eq!(
        regained["resolution"]["after"],
        json!({"current":1,"maximum":12,"temporary":2})
    );

    let dm_view = t.get(&t.dm, &path).await;
    let damage = command(
        &dm_view,
        json!({"kind":"damage","basis":"original","parts":[{"type":"generic","amount":15}]}),
    );
    let massive = t.post(&t.dm, &path, damage).await;
    assert_eq!(massive["life"]["state"], "pending");
    let archive = json!({"revision":massive["revision"],"action":"finalize"});
    let finalized = t.post(&t.second_dm, &death_path, archive.clone()).await;
    assert_eq!(finalized["lifecycle"]["deathState"], "finalized");
    assert_eq!(t.post(&t.second_dm, &death_path, archive).await, finalized);
    assert_eq!(t.get(&t.player, &path).await["life"]["state"], "finalized");
    assert_eq!(t.get(&t.other, "/history").await["events"], json!([]));
    let timeline = t
        .get(&t.player, &format!("/history?characterId={}", t.character))
        .await;
    let events = timeline["events"].as_array().unwrap();
    assert_eq!(
        events
            .iter()
            .filter(|event| event["kind"] == "hp.death_save_recorded")
            .count(),
        4
    );
    assert_eq!(
        events
            .iter()
            .filter(|event| event["kind"] == "character.death.finalize")
            .count(),
        1
    );
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn game_stability_and_temporary_hp_resolve_with_compound_type_subtotals(db: PgPool) {
    let t = Fixture::new(&db, json!({"current":0,"maximum":12,"temporary":6})).await;
    let path = t.hp();
    t.post(&t.dm, "/sessions", json!({})).await;
    let view = t.get(&t.dm, &path).await;
    let change = json!({"kind":"correctDeathSaves","successes":2,"failures":1,"stable":false});
    let own = t.get(&t.player, &path).await;
    assert_eq!(
        t.request(
            &t.player,
            Method::POST,
            &path,
            command(&own, change.clone())
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );
    t.post(&t.dm, &path, command(&view, change)).await;
    let own = t.get(&t.player, &path).await;
    let result = t
        .post(
            &t.player,
            &path,
            command(&own, json!({"kind":"deathSave","natural":13,"total":13})),
        )
        .await;
    assert_eq!(
        result["life"],
        json!({"state":"stable","successes":0,"failures":0})
    );

    let view = t.get(&t.dm, &path).await;
    t.post(
        &t.dm,
        &path,
        command(
            &view,
            json!({
                "kind":"configureRules","mode":"automatic","defenses":[
                    {"type":"fire","kind":"resistance","applicability":"always"}
                ],
            }),
        ),
    )
    .await;
    let own = t.get(&t.player, &path).await;
    let attacked = t
        .post(
            &t.player,
            &path,
            command(
                &own,
                json!({
                    "kind":"damage","critical":true,"basis":"original","parts":[
                        {"type":"fire","amount":1},{"type":"generic","amount":1},
                        {"type":"fire","amount":1},{"type":"generic","amount":1}
                    ]
                }),
            ),
        )
        .await;
    assert_eq!(attacked["resolution"]["totalDamage"], 3);
    assert_eq!(attacked["resolution"]["parts"][0]["originalAmount"], 2);
    assert_eq!(attacked["resolution"]["parts"][0]["finalAmount"], 1);
    assert_eq!(
        attacked["resolution"]["parts"][1]["damageType"],
        Value::Null
    );
    assert_eq!(attacked["resolution"]["after"]["temporary"], 3);
    assert_eq!(
        attacked["life"],
        json!({"state":"dying","successes":0,"failures":2})
    );

    let view = t.get(&t.dm, &path).await;
    let kept = t
        .post(
            &t.dm,
            &path,
            command(&view, json!({"kind":"grantTemporary","amount":7})),
        )
        .await;
    assert_eq!(kept["resolution"]["after"]["temporary"], 3);
    assert_eq!(kept["life"], attacked["life"]);
    let view = t.get(&t.dm, &path).await;
    let replaced = t
        .post(
            &t.dm,
            &path,
            command(
                &view,
                json!({"kind":"grantTemporary","amount":7,"replace":true}),
            ),
        )
        .await;
    assert_eq!(replaced["resolution"]["after"]["temporary"], 7);
    assert_eq!(replaced["life"], attacked["life"]);
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn game_hp_pack_resistance_applies_once_and_its_source_follows_visibility(db: PgPool) {
    let t = Fixture::new(&db, json!({"current":20,"maximum":20})).await;
    let path = t.hp();
    let sheet = format!("/characters/{}/sheet", t.character);
    let release = Uuid::new_v4();
    let pack = Uuid::new_v4();
    let entry = "lineage.phb-2024.dragonborn-xphb-dragonborn-red";

    sqlx::query("INSERT INTO grimoria.catalog_packs (id,pack_id) VALUES ($1,'official.phb-2024')")
        .bind(pack)
        .execute(&db)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO grimoria.catalog_releases (id,pack_key,pack_id,version,name,manifest,digest)
         VALUES ($1,$2,'official.phb-2024','1.3.0','Sintetico','{}',repeat('0',64))",
    )
    .bind(release)
    .bind(pack)
    .execute(&db)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO grimoria.catalog_sources (release_id,source_id,name,edition,family)
         VALUES ($1,'synthetic','Fonte sintetica','2024','phb')",
    )
    .bind(release)
    .execute(&db)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO grimoria.catalog_revisions (pack_key,entry_id,revision,fingerprint)
         VALUES ($1,$2,3,'synthetic')",
    )
    .bind(pack)
    .bind(entry)
    .execute(&db)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO grimoria.catalog_entries
         (release_id,pack_key,entry_id,source_id,kind,revision,fingerprint,visibility,entry)
         VALUES ($1,$2,$3,'synthetic','lineage',3,'synthetic','dm','{\"data\":{}}')",
    )
    .bind(release)
    .bind(pack)
    .bind(entry)
    .execute(&db)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO grimoria.catalog_translations (release_id,entry_id,language,name,description,aliases)
         VALUES ($1,$2,'en','Fonte riservata','Contenuto sintetico','{}')",
    ).bind(release).bind(entry).execute(&db).await.unwrap();
    sqlx::query(
        "INSERT INTO grimoria.catalog_references (id,campaign_id,account_id,character_id,consumer,release_id,entry_id,revision)
         VALUES ($1,$2,$3,$4,'character-test',$5,$6,3)",
    ).bind(Uuid::new_v4()).bind(t.campaign).bind(t.player.id).bind(t.character).bind(release)
        .bind(entry).execute(&db).await.unwrap();
    let persisted_grant = json!({
        "source":{"packId":"official.phb-2024","packVersion":"1.3.0","entryId":entry,"revision":3},
        "level":1,"benefit":{"kind":"rule","description":"Contenuto sintetico"}
    });
    sqlx::query("UPDATE grimoria.character_sheets SET evaluation=$2 WHERE character_id=$1")
        .bind(t.character)
        .bind(json!({"grants":[persisted_grant]}))
        .execute(&db)
        .await
        .unwrap();

    t.post(&t.dm, "/sessions", json!({})).await;
    let initial = t.get(&t.dm, &path).await;
    t.post(
        &t.dm,
        &path,
        command(
            &initial,
            json!({
                "kind":"configureRules","mode":"automatic","defenses":[
                    {"type":"fire","kind":"resistance","applicability":"always"}
                ]
            }),
        ),
    )
    .await;
    let damage = json!({"kind":"damage","basis":"original","parts":[{"type":"fire","amount":7}]});
    let view = t.get(&t.player, &path).await;
    let preview = t
        .post(
            &t.player,
            &format!("{path}/preview"),
            json!({
                "expectedRevision":view["revision"],"expectedSessionId":view["sessionId"],
                "expectedMembershipEpoch":view["membershipEpoch"],"operation":damage
            }),
        )
        .await;
    assert_eq!(preview["resolution"]["parts"][0]["finalAmount"], 3);
    assert_eq!(
        preview["resolution"]["parts"][0]["appliedDefenses"],
        json!(["resistance"])
    );
    assert!(!preview.to_string().contains(entry));
    assert_eq!(
        t.get(&t.player, &sheet).await["runtimeStatistics"]["defenses"],
        json!([])
    );
    let privileged = t.get(&t.second_dm, &sheet).await;
    assert_eq!(
        privileged["runtimeStatistics"]["defenses"][0]["source"]["entryId"],
        entry
    );

    sqlx::query(
        "INSERT INTO grimoria.catalog_entry_revelations
         (campaign_id,account_id,release_id,entry_id,membership_joined_at)
         SELECT campaign_id,account_id,$3,$4,joined_at FROM grimoria.memberships
         WHERE campaign_id=$1 AND account_id=$2",
    )
    .bind(t.campaign)
    .bind(t.player.id)
    .bind(release)
    .bind(entry)
    .execute(&db)
    .await
    .unwrap();
    let revealed = t.get(&t.player, &sheet).await;
    assert_eq!(
        revealed["runtimeStatistics"]["defenses"][0]["source"]["entryId"],
        entry
    );
    assert_eq!(
        t.request(&t.other, Method::GET, &sheet, Value::Null)
            .await
            .0,
        StatusCode::NOT_FOUND
    );

    let dm_view = t.get(&t.second_dm, &path).await;
    let mut adjudicated = damage;
    adjudicated["overrideFinal"] = json!([6]);
    let result = t
        .post(&t.second_dm, &path, command(&dm_view, adjudicated))
        .await;
    assert_eq!(result["resolution"]["parts"][0]["finalAmount"], 6);
    assert_eq!(
        result["resolution"]["parts"][0]["appliedDefenses"],
        json!([])
    );

    let latest = t.get(&t.dm, &path).await;
    t.post(
        &t.dm,
        &path,
        command(
            &latest,
            json!({
                "kind":"configureRules","mode":"automatic","defenses":[]
            }),
        ),
    )
    .await;
    let active = t.get(&t.player, &path).await;
    let preview_at = |view: &Value| {
        json!({
            "expectedRevision":view["revision"],"expectedSessionId":view["sessionId"],
            "expectedMembershipEpoch":view["membershipEpoch"],
            "operation":{"kind":"damage","basis":"original","parts":[{"type":"fire","amount":7}]}
        })
    };
    let qualified = t
        .post(&t.player, &format!("{path}/preview"), preview_at(&active))
        .await;
    assert_eq!(qualified["resolution"]["parts"][0]["finalAmount"], 3);

    // Simulate a later qualified replay where the selected source is absent.
    sqlx::query(
        "UPDATE grimoria.character_sheets SET evaluation=$2,
                 revision=revision+1 WHERE character_id=$1",
    )
    .bind(t.character)
    .bind(json!({"grants":[]}))
    .execute(&db)
    .await
    .unwrap();
    let inactive = t.get(&t.player, &path).await;
    assert_ne!(inactive["revision"], active["revision"]);
    let unqualified = t
        .post(&t.player, &format!("{path}/preview"), preview_at(&inactive))
        .await;
    assert_eq!(unqualified["resolution"]["parts"][0]["finalAmount"], 7);
    assert_eq!(
        t.get(&t.player, &sheet).await["runtimeStatistics"]["defenses"],
        json!([])
    );
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn runtime_resource_ledger_is_private_bounded_and_idempotent(db: PgPool) {
    let t = Fixture::new(&db, json!({"current":12,"maximum":12})).await;
    let ordinary = Uuid::new_v4();
    let pact = Uuid::new_v4();
    let dice = Uuid::new_v4();
    sqlx::query("UPDATE grimoria.character_sheets SET state = state || $2 WHERE character_id = $1")
        .bind(t.character)
        .bind(json!({"level":2,"resources":[
            {"id":ordinary,"kind":"spellSlot","slotLevel":1,"current":3,"maximum":3},
            {"id":pact,"kind":"pactSlot","slotLevel":1,"current":1,"maximum":1},
            {"id":dice,"key":"hit-dice.d8","kind":"custom","name":"hit-dice.d8","current":1,"maximum":2}
        ]}))
        .execute(&db)
        .await
        .unwrap();
    let path = format!("/characters/{}/runtime", t.character);
    let initial = t.get(&t.player, &path).await;
    assert_eq!(initial["resources"][1]["kind"], "pactSlot");
    assert_eq!(initial["resources"][2]["kind"], "hitDie");
    assert_eq!(initial["resources"][2]["name"], "d8");
    assert_eq!(initial["inspiration"]["available"], false);
    assert_eq!(
        t.request(&t.other, Method::GET, &path, Value::Null).await.0,
        StatusCode::NOT_FOUND
    );
    let spend = json!({"kind":"spendResource","resourceId":ordinary,"amount":1});
    let outside = command(&initial, spend.clone());
    assert_eq!(
        t.request(&t.player, Method::POST, &path, outside).await.0,
        StatusCode::FORBIDDEN
    );

    sqlx::query("INSERT INTO grimoria.game_sessions (id,campaign_id,started_by) VALUES ($1,$2,$3)")
        .bind(Uuid::new_v4())
        .bind(t.campaign)
        .bind(t.dm.id)
        .execute(&db)
        .await
        .unwrap();
    let live = t.get(&t.player, &path).await;
    assert_eq!(live["capabilities"]["spendResource"], true);
    assert_eq!(live["capabilities"]["correctResource"], false);
    let packet = command(&live, spend.clone());
    let first = t.post(&t.player, &path, packet.clone()).await;
    let replay = t.post(&t.player, &path, packet).await;
    assert_eq!(first, replay);
    let visible = t.get(&t.player, &path).await;
    assert_eq!(visible["resources"][0]["current"], 2);
    assert_eq!(visible["resources"][1]["current"], 1);

    let (a, b) = tokio::join!(
        t.request(
            &t.player,
            Method::POST,
            &path,
            command(&visible, spend.clone())
        ),
        t.request(&t.player, Method::POST, &path, command(&visible, spend))
    );
    let statuses = [a.0, b.0];
    assert!(statuses.contains(&StatusCode::OK) && statuses.contains(&StatusCode::CONFLICT));
    let now = t.get(&t.player, &path).await;
    assert_eq!(now["resources"][0]["current"], 1);
    let correct = json!({"kind":"correctResource","resourceId":ordinary,"current":3,"maximum":4});
    assert_eq!(
        t.request(
            &t.player,
            Method::POST,
            &path,
            command(&now, correct.clone())
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );
    let dm_view = t.get(&t.second_dm, &path).await;
    t.post(&t.second_dm, &path, command(&dm_view, correct))
        .await;
    let dm_view = t.get(&t.second_dm, &path).await;
    let excessive_dice =
        json!({"kind":"correctResource","resourceId":dice,"current":1,"maximum":3});
    assert_eq!(
        t.request(
            &t.second_dm,
            Method::POST,
            &path,
            command(&dm_view, excessive_dice),
        )
        .await
        .0,
        StatusCode::CONFLICT,
    );
    let updated = t.get(&t.player, &path).await;
    let recover = json!({"kind":"recoverResource","resourceId":ordinary,"amount":2});
    assert_eq!(
        t.request(&t.player, Method::POST, &path, command(&updated, recover))
            .await
            .0,
        StatusCode::CONFLICT
    );
    let recover = json!({"kind":"recoverResource","resourceId":ordinary,"amount":1});
    t.post(&t.player, &path, command(&updated, recover)).await;
    let updated = t.get(&t.player, &path).await;
    assert_eq!(updated["resources"][0]["current"], 4);

    let history = t
        .get(&t.player, &format!("/history?characterId={}", t.character))
        .await;
    assert_eq!(history["events"].as_array().unwrap().len(), 4);
    let other_history = t.get(&t.other, "/history").await;
    assert_eq!(other_history["events"], json!([]));
    let notifications: Vec<Uuid> = sqlx::query_scalar(
        "SELECT DISTINCT recipient_id FROM grimoria.outbox_events WHERE campaign_id = $1 AND kind = 'character.sheet_changed'",
    )
    .bind(t.campaign)
    .fetch_all(&db)
    .await
    .unwrap();
    assert_eq!(notifications.len(), 3);
    assert!(notifications.contains(&t.player.id) && !notifications.contains(&t.other.id));
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn runtime_inspiration_excess_is_atomic_and_does_not_disclose_a_private_identity(db: PgPool) {
    let t = Fixture::new(&db, json!({"current":12,"maximum":12})).await;
    let recipient = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO grimoria.characters (id,campaign_id,account_id,name,status)
                 VALUES ($1,$2,$3,'Nome privato da non divulgare','active')",
    )
    .bind(recipient)
    .bind(t.campaign)
    .bind(t.other.id)
    .execute(&db)
    .await
    .unwrap();
    sqlx::query("INSERT INTO grimoria.character_sheets (character_id,campaign_id,account_id,mode,build,state)
                 VALUES ($1,$2,$3,'transcription','{}','{}')")
        .bind(recipient)
        .bind(t.campaign)
        .bind(t.other.id)
        .execute(&db)
        .await
        .unwrap();
    let path = format!("/characters/{}/runtime", t.character);
    let recipient_path = format!("/characters/{}/runtime", recipient);
    let grant = json!({"kind":"grantInspiration"});
    let dm_view = t.get(&t.dm, &path).await;
    t.post(&t.dm, &path, command(&dm_view, grant.clone())).await;

    let dm_view = t.get(&t.dm, &path).await;
    t.post(&t.dm, &path, command(&dm_view, grant.clone())).await;
    let dm_view = t.get(&t.dm, &path).await;
    assert_eq!(dm_view["inspiration"]["available"], true);
    assert_eq!(dm_view["inspiration"]["excess"], true);
    assert_eq!(
        t.request(&t.dm, Method::POST, &path, command(&dm_view, grant.clone()))
            .await
            .0,
        StatusCode::CONFLICT
    );
    let recipient_before = t.get(&t.other, &recipient_path).await;
    assert_eq!(recipient_before["inspiration"]["available"], false);

    sqlx::query("INSERT INTO grimoria.game_sessions (id,campaign_id,started_by) VALUES ($1,$2,$3)")
        .bind(Uuid::new_v4())
        .bind(t.campaign)
        .bind(t.dm.id)
        .execute(&db)
        .await
        .unwrap();
    let player_view = t.get(&t.player, &path).await;
    assert_eq!(
        player_view["inspiration"]["recipients"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        player_view["inspiration"]["recipients"][0]["name"],
        "Persona sintetica"
    );
    assert_ne!(
        player_view["inspiration"]["recipients"][0]["id"],
        recipient.to_string()
    );
    assert_eq!(
        t.request(&t.player, Method::POST, &path, command(&player_view, grant))
            .await
            .0,
        StatusCode::FORBIDDEN
    );
    let hidden = json!({"kind":"assignInspiration","recipientId":recipient});
    assert_eq!(
        t.request(
            &t.player,
            Method::POST,
            &path,
            command(&player_view, hidden)
        )
        .await
        .0,
        StatusCode::CONFLICT
    );

    let packet = command(
        &player_view,
        json!({
            "kind":"assignInspiration","recipientId":player_view["inspiration"]["recipients"][0]["id"],
        }),
    );
    let (first, replay) = tokio::join!(
        t.post(&t.player, &path, packet.clone()),
        t.post(&t.player, &path, packet.clone()),
    );
    assert_eq!(first, replay);
    let player_after = t.get(&t.player, &path).await;
    let recipient_after = t.get(&t.other, &recipient_path).await;
    assert_eq!(player_after["inspiration"]["available"], true);
    assert_eq!(player_after["inspiration"]["excess"], false);
    assert_eq!(recipient_after["inspiration"]["available"], true);
    assert_eq!(recipient_after["inspiration"]["origin"], "assignment");
    assert_eq!(
        recipient_after["revision"],
        recipient_before["revision"].as_i64().unwrap() + 1
    );
    assert_eq!(
        t.get(&t.other, "/history").await["events"]
            .as_array()
            .unwrap()
            .len(),
        1
    );

    t.post(
        &t.player,
        &path,
        command(&player_after, json!({"kind":"spendInspiration"})),
    )
    .await;
    assert_eq!(
        t.get(&t.player, &path).await["inspiration"]["available"],
        false
    );
    assert_eq!(
        t.get(&t.other, &recipient_path).await["inspiration"]["available"],
        true
    );
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn runtime_wild_resurgence_and_catalog_charges_keep_limits_and_sources(db: PgPool) {
    let t = Fixture::new(&db, json!({"current":12,"maximum":12})).await;
    let pack = Uuid::new_v4();
    let release = Uuid::new_v4();
    let content = [
        (
            "feature.phb-2024.classfeature-druid-xphb-5-wild-resurgence",
            "feature",
            3,
            json!({}),
        ),
        (
            "trait.phb-2024.human-xphb-resourceful",
            "trait",
            1,
            json!({}),
        ),
        (
            "magic-item.runtime.ember-lantern",
            "magic-item",
            1,
            json!({"attunement":false,"charges":{"maximum":3,"recharge":"long-rest","amount":2}}),
        ),
    ];
    sqlx::query("INSERT INTO grimoria.catalog_packs (id,pack_id) VALUES ($1,'official.phb-2024')")
        .bind(pack)
        .execute(&db)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO grimoria.catalog_releases (id,pack_key,pack_id,version,name,manifest,digest)
         VALUES ($1,$2,'official.phb-2024','1.3.0','Sintetico','{}',repeat('0',64))",
    )
    .bind(release)
    .bind(pack)
    .execute(&db)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO grimoria.catalog_sources (release_id,source_id,name,edition,family)
         VALUES ($1,'runtime','Fonte sintetica','2024','phb')",
    )
    .bind(release)
    .execute(&db)
    .await
    .unwrap();
    for (entry, kind, revision, data) in &content {
        sqlx::query(
            "INSERT INTO grimoria.catalog_revisions (pack_key,entry_id,revision,fingerprint)
                     VALUES ($1,$2,$3,'synthetic')",
        )
        .bind(pack)
        .bind(entry)
        .bind(revision)
        .execute(&db)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO grimoria.catalog_entries
             (release_id,pack_key,entry_id,source_id,kind,revision,fingerprint,visibility,entry)
             VALUES ($1,$2,$3,'runtime',$4,$5,'synthetic','public',$6)",
        )
        .bind(release)
        .bind(pack)
        .bind(entry)
        .bind(kind)
        .bind(revision)
        .bind(json!({"data":data}))
        .execute(&db)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO grimoria.catalog_translations (release_id,entry_id,language,name,description,aliases)
             VALUES ($1,$2,'en','Fonte sintetica','Contenuto sintetico','{}')",
        ).bind(release).bind(entry).execute(&db).await.unwrap();
        sqlx::query(
            "INSERT INTO grimoria.catalog_references (id,campaign_id,account_id,character_id,consumer,release_id,entry_id,revision)
             VALUES ($1,$2,$3,$4,'character-test',$5,$6,$7)",
        ).bind(Uuid::new_v4()).bind(t.campaign).bind(t.player.id).bind(t.character).bind(release)
            .bind(entry).bind(revision).execute(&db).await.unwrap();
    }
    let reference = |entry, revision| json!({"packId":"official.phb-2024","packVersion":"1.3.0","entryId":entry,"revision":revision});
    let wild_shape = Uuid::new_v4();
    let slot = Uuid::new_v4();
    let item = Uuid::new_v4();
    sqlx::query("UPDATE grimoria.character_sheets SET state = state || $2, evaluation = $3 WHERE character_id = $1")
        .bind(t.character)
        .bind(json!({
            "resources":[
                {"id":wild_shape,"key":"resource.phb-2024.druid-wild-shape-1-1","kind":"custom","current":1,"maximum":2},
                {"id":slot,"kind":"spellSlot","slotLevel":1,"current":3,"maximum":3}
            ],
            "items":[{"id":item,"quantity":1,"reference":reference(content[2].0, content[2].2)}],
        }))
        .bind(json!({"grants":[
            {"benefit":{"kind":"entry","entry":reference(content[0].0, content[0].2)}},
            {"benefit":{"kind":"entry","entry":reference(content[1].0, content[1].2)}}
        ]}))
        .execute(&db)
        .await
        .unwrap();
    t.post(&t.dm, "/sessions", json!({})).await;
    let path = format!("/characters/{}/runtime", t.character);
    let initial = t.get(&t.player, &path).await;
    assert_eq!(initial["resources"][2]["current"], 3);
    assert_eq!(
        initial["resources"][2]["recoveries"][0],
        json!({"rest":"long","amount":2,"kind":"fixed"})
    );
    assert_eq!(initial["conversions"][0]["id"], "wildShapeToSlot");
    let dm = t.get(&t.dm, &path).await;
    assert_eq!(dm["canGrantResourceful"], true);
    t.post(
        &t.dm,
        &path,
        command(
            &dm,
            json!({"kind":"grantInspiration","fromResourceful":true}),
        ),
    )
    .await;
    let current = t.get(&t.player, &path).await;
    assert_eq!(
        current["inspiration"]["source"],
        reference(content[1].0, content[1].2)
    );
    let convert =
        json!({"kind":"convert","conversionId":"wildShapeToSlot","fromResourceId":wild_shape});
    t.post(&t.player, &path, command(&current, convert)).await;
    let current = t.get(&t.player, &path).await;
    assert_eq!(current["resources"][0]["current"], 0);
    assert_eq!(current["resources"][1]["current"], 4);
    assert_eq!(current["resources"][1]["maximum"], 4);
    assert_eq!(current["conversions"][0]["id"], "slotToWildShape");
    let mut convert =
        json!({"kind":"convert","conversionId":"slotToWildShape","fromResourceId":slot});
    assert_eq!(
        t.request(
            &t.player,
            Method::POST,
            &path,
            command(&current, convert.clone())
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    convert["confirmTurn"] = json!(true);
    t.post(&t.player, &path, command(&current, convert)).await;
    let current = t.get(&t.player, &path).await;
    assert_eq!(current["resources"][0]["current"], 1);
    assert_eq!(current["resources"][1]["current"], 3);
    assert_eq!(current["resources"][1]["recoverable"], 0);
    assert_eq!(current["conversions"], json!([]));
    let dm = t.get(&t.dm, &path).await;
    assert_eq!(dm["canResetConversion"], true);
    t.post(
        &t.dm,
        &path,
        command(&dm, json!({"kind":"resetConversion"})),
    )
    .await;
    let current = t.get(&t.player, &path).await;
    assert_eq!(current["resources"][1]["maximum"], 3);
    assert_eq!(current["conversions"][0]["id"], "wildShapeToSlot");

    let charge_id = current["resources"][2]["id"].clone();
    let spend_charge = json!({"kind":"spendResource","resourceId":charge_id,"amount":2});
    t.post(&t.player, &path, command(&current, spend_charge.clone()))
        .await;
    let current = t.get(&t.player, &path).await;
    assert_eq!(current["resources"][2]["id"], charge_id);
    assert_eq!(current["resources"][2]["current"], 1);
    sqlx::query("UPDATE grimoria.catalog_entries SET visibility = 'dm' WHERE release_id = $1 AND entry_id = $2")
        .bind(release)
        .bind(content[2].0)
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(
        t.get(&t.player, &path).await["resources"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    assert_eq!(
        t.request(
            &t.player,
            Method::POST,
            &path,
            command(&current, spend_charge)
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(t.get(&t.dm, &path).await["resources"][2]["current"], 1);
}

#[path = "game_hp/offense.rs"]
mod offense;

#[path = "game_hp/concentration.rs"]
mod concentration;
#[path = "game_hp/effects.rs"]
mod effects;

#[path = "game_hp/equipment.rs"]
mod equipment;
#[path = "game_hp/exhaustion.rs"]
mod exhaustion;
#[path = "game_hp/lifecycle.rs"]
mod lifecycle;
#[path = "game_hp/physical_save_dice.rs"]
mod physical_save_dice;
#[path = "game_hp/reaction.rs"]
mod reaction;
