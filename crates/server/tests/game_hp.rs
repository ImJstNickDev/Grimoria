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
