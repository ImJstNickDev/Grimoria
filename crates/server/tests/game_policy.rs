use axum::{
    Router,
    body::{Body, to_bytes},
    http::{Method, Request, StatusCode, header},
};
use serde_json::{Value, json};
use sqlx::{ConnectOptions, PgPool};
use tower::ServiceExt;
use uuid::Uuid;

#[derive(Clone)]
struct Member {
    id: Uuid,
    cookie: String,
}

struct Scenario {
    db: PgPool,
    router: Router,
    campaign: Uuid,
    dm: Member,
    other_dm: Member,
    player: Member,
    other_player: Member,
    guided: Uuid,
    transcribed: Uuid,
}

impl Scenario {
    async fn new(db: PgPool) -> Self {
        grimoria_storage::migrate(db.connect_options().to_url_lossy().as_str())
            .await
            .unwrap();
        let dm = account(&db, "owner").await;
        let other_dm = account(&db, "member").await;
        let player = account(&db, "member").await;
        let other_player = account(&db, "member").await;
        let campaign = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO grimoria.campaigns (id, name, owner_id)
             VALUES ($1, 'Policy test', $2)",
        )
        .bind(campaign)
        .bind(dm.id)
        .execute(&db)
        .await
        .unwrap();
        for (member, role) in [
            (&dm, "dm"),
            (&other_dm, "dm"),
            (&player, "player"),
            (&other_player, "player"),
        ] {
            sqlx::query(
                "INSERT INTO grimoria.memberships (campaign_id, account_id, role)
                 VALUES ($1,$2,$3)",
            )
            .bind(campaign)
            .bind(member.id)
            .bind(role)
            .execute(&db)
            .await
            .unwrap();
        }
        let guided = character(&db, campaign, player.id, "guided", "active").await;
        let transcribed = character(&db, campaign, player.id, "transcription", "inactive").await;
        Self {
            router: grimoria_server::platform::router(db.clone()),
            db,
            campaign,
            dm,
            other_dm,
            player,
            other_player,
            guided,
            transcribed,
        }
    }

    async fn request(
        &self,
        member: &Member,
        method: Method,
        suffix: &str,
        body: Value,
        expected: StatusCode,
    ) -> Value {
        let path = format!("/api/v1/campaigns/{}/{suffix}", self.campaign);
        let response = self
            .router
            .clone()
            .oneshot(
                Request::builder()
                    .method(method.clone())
                    .uri(path.clone())
                    .header(header::CONTENT_TYPE, "application/json")
                    .header(header::COOKIE, &member.cookie)
                    .body(Body::from(body.to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        let status = response.status();
        let body = to_bytes(response.into_body(), 64 * 1024).await.unwrap();
        let body = serde_json::from_slice::<Value>(&body).unwrap_or(Value::Null);
        assert_eq!(status, expected, "{method} {path}: {body}");
        body
    }

    async fn get(&self, member: &Member, suffix: &str, expected: StatusCode) -> Value {
        self.request(member, Method::GET, suffix, Value::Null, expected)
            .await
    }

    async fn put(
        &self,
        member: &Member,
        suffix: &str,
        mut body: Value,
        expected: StatusCode,
    ) -> Value {
        if body.get("expectedMembershipEpoch").is_none() {
            let allowed_to_read = member.id == self.dm.id
                || member.id == self.other_dm.id
                || (member.id == self.player.id && suffix.ends_with("/profile"));
            body["expectedMembershipEpoch"] = if allowed_to_read {
                self.get(member, suffix, StatusCode::OK).await["membershipEpoch"].clone()
            } else {
                json!(Uuid::new_v4())
            };
        }
        self.request(member, Method::PUT, suffix, body, expected)
            .await
    }

    async fn start_session(&self) -> Value {
        self.request(
            &self.dm,
            Method::POST,
            "sessions",
            json!({}),
            StatusCode::OK,
        )
        .await["id"]
            .clone()
    }

    async fn end_session(&self, session: &Value) {
        self.request(
            &self.other_dm,
            Method::POST,
            &format!("sessions/{}/end", session.as_str().unwrap()),
            json!({}),
            StatusCode::NO_CONTENT,
        )
        .await;
    }
}

async fn account(db: &PgPool, role: &str) -> Member {
    let id = Uuid::new_v4();
    let token = format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
    sqlx::query(
        "INSERT INTO grimoria.accounts (id, username, name, role, password_hash)
         VALUES ($1, $2, 'Fixture', $3, 'placeholder')",
    )
    .bind(id)
    .bind(id.simple().to_string())
    .bind(role)
    .execute(db)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO grimoria.sessions (account_id, token_hash, expires_at)
         VALUES ($1, sha256(convert_to($2, 'UTF8')), now() + interval '1 hour')",
    )
    .bind(id)
    .bind(&token)
    .execute(db)
    .await
    .unwrap();
    let key = if grimoria_server::platform::secure_cookies() {
        "__Host-grimoria_session"
    } else {
        "grimoria_session"
    };
    Member {
        id,
        cookie: format!("{key}={token}"),
    }
}

async fn character(db: &PgPool, campaign: Uuid, owner: Uuid, mode: &str, status: &str) -> Uuid {
    let id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO grimoria.characters (id, campaign_id, account_id, name, status)
         VALUES ($1, $2, $3, 'Fixture', $4)",
    )
    .bind(id)
    .bind(campaign)
    .bind(owner)
    .bind(status)
    .execute(db)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO grimoria.character_sheets
             (character_id, campaign_id, account_id, mode, build, state)
         VALUES ($1, $2, $3, $4, $5, $6)",
    )
    .bind(id)
    .bind(campaign)
    .bind(owner)
    .bind(mode)
    .bind(json!({"profile":{"backstory":"Brina segreta","age":"anziana"},"other":{"value":7}}))
    .bind(json!({"legacy":"preserved"}))
    .execute(db)
    .await
    .unwrap();
    id
}

fn policy_body(revision: i32, outside: bool, current_hp: bool, profile: bool) -> Value {
    json!({
        "protocolVersion":1,"commandId":Uuid::new_v4(),"expectedRevision":revision,
        "outsideSession":outside,"actions":{"currentHp":current_hp,"profile":profile}
    })
}

fn override_body(revision: i32, current_hp: Option<bool>, profile: Option<bool>) -> Value {
    json!({
        "protocolVersion":1,"commandId":Uuid::new_v4(),"expectedRevision":revision,
        "actions":{"currentHp":current_hp,"profile":profile}
    })
}

fn profile_body(revision: i32, session: &Value, profile: Value) -> Value {
    json!({
        "protocolVersion":1,"commandId":Uuid::new_v4(),"expectedRevision":revision,
        "expectedSessionId":session,"profile":profile
    })
}

fn without_epoch(mut view: Value) -> Value {
    let epoch = view
        .as_object_mut()
        .unwrap()
        .remove("membershipEpoch")
        .unwrap();
    assert!(epoch.as_str().unwrap().parse::<Uuid>().is_ok());
    view
}

const POLICY: &str = "game/policy";

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn commands_prepared_under_old_enrollments_cannot_apply_after_rejoining(db: PgPool) {
    let test = Scenario::new(db).await;
    let profile = format!("game/characters/{}/profile", test.guided);
    let session = test.start_session().await;
    for (member, path, mut input) in [
        (
            &test.player,
            profile.as_str(),
            profile_body(1, &session, json!({"eyes":"Verdi"})),
        ),
        (&test.other_dm, POLICY, policy_body(0, true, true, true)),
    ] {
        let before = test.get(member, path, StatusCode::OK).await;
        input["expectedMembershipEpoch"] = before["membershipEpoch"].clone();
        sqlx::query(
            "UPDATE grimoria.memberships SET joined_at = clock_timestamp()
             WHERE campaign_id = $1 AND account_id = $2",
        )
        .bind(test.campaign)
        .bind(member.id)
        .execute(&test.db)
        .await
        .unwrap();
        let stale = test
            .put(member, path, input.clone(), StatusCode::CONFLICT)
            .await;
        assert_eq!(stale["error"]["code"], "membership_changed");
        let current = test.get(member, path, StatusCode::OK).await;
        assert_ne!(current["membershipEpoch"], before["membershipEpoch"]);
        assert_eq!(current["revision"], before["revision"]);
        input["expectedMembershipEpoch"] = current["membershipEpoch"].clone();
        let saved = test.put(member, path, input, StatusCode::OK).await;
        assert_ne!(saved["revision"], before["revision"]);
    }
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn field_permissions_reject_updates_to_one_field_and_allow_the_others(db: PgPool) {
    let test = Scenario::new(db).await;
    let profile = format!("game/characters/{}/profile", test.guided);
    let overrides = format!("game/characters/{}/policy", test.guided);
    let mut defaults = policy_body(0, true, true, true);
    defaults["details"] = json!({"profileFields":{"backstory":false}});
    let saved = test.put(&test.dm, POLICY, defaults, StatusCode::OK).await;
    assert_eq!(
        saved["details"],
        json!({"profileFields":{"backstory":false}})
    );
    let view = test.get(&test.player, &profile, StatusCode::OK).await;
    assert_eq!(view["profileFields"]["backstory"], false);
    assert_eq!(view["profileFields"]["appearance"], true);
    assert_eq!(view["canEdit"], true);

    let mut changed = view["profile"].clone();
    changed["backstory"] = json!("Modifica vietata");
    test.put(
        &test.player,
        &profile,
        profile_body(1, &Value::Null, changed),
        StatusCode::FORBIDDEN,
    )
    .await;

    let mut changed = view["profile"].clone();
    changed["appearance"] = json!("Mantello da viaggio");
    let saved = test
        .put(
            &test.player,
            &profile,
            profile_body(1, &Value::Null, changed),
            StatusCode::OK,
        )
        .await;
    assert_eq!(saved["revision"], 2);
    assert_eq!(saved["profile"]["backstory"], "Brina segreta");
    assert_eq!(saved["profile"]["appearance"], "Mantello da viaggio");

    for (field, key) in [("profileFields", "maximumHp"), ("hitPoints", "setMaximum")] {
        let mut invalid = override_body(0, None, None);
        invalid["details"] = json!({(field):{(key):true}});
        test.put(&test.other_dm, &overrides, invalid, StatusCode::BAD_REQUEST)
            .await;
    }

    let mut tailored = override_body(0, None, None);
    tailored["details"] = json!({"profileFields":{"backstory":true,"appearance":false}});
    test.put(&test.other_dm, &overrides, tailored, StatusCode::OK)
        .await;
    let view = test.get(&test.player, &profile, StatusCode::OK).await;
    assert_eq!(view["profileFields"]["backstory"], true);
    assert_eq!(view["profileFields"]["appearance"], false);

    let old_client = override_body(1, None, Some(false));
    let retained = test
        .put(&test.dm, &overrides, old_client, StatusCode::OK)
        .await;
    assert_eq!(retained["details"]["profileFields"]["backstory"], true);
    assert_eq!(
        test.get(&test.player, &profile, StatusCode::OK).await["canEdit"],
        false
    );
    let mut reset = override_body(2, None, None);
    reset["details"] = json!({});
    let cleared = test.put(&test.dm, &overrides, reset, StatusCode::OK).await;
    assert!(cleared.get("details").is_none());
    let inherited = test.get(&test.player, &profile, StatusCode::OK).await;
    assert_eq!(inherited["profileFields"]["backstory"], false);
    assert_eq!(inherited["profileFields"]["appearance"], true);
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn legacy_asi_policy_survives_old_clients_and_only_changes_for_the_campaign(db: PgPool) {
    let test = Scenario::new(db).await;
    let mut enable = policy_body(0, false, true, true);
    enable["legacyAsiFeats"] = json!(true);
    test.put(&test.player, POLICY, enable.clone(), StatusCode::FORBIDDEN)
        .await;
    let configured = test
        .put(&test.dm, POLICY, enable.clone(), StatusCode::OK)
        .await;
    assert_eq!(configured["legacyAsiFeats"], true);
    assert_eq!(configured["revision"], 1);
    let unchanged = test.put(&test.dm, POLICY, enable, StatusCode::OK).await;
    assert_eq!(unchanged, configured);

    let old = test
        .put(
            &test.other_dm,
            POLICY,
            policy_body(1, true, true, true),
            StatusCode::OK,
        )
        .await;
    assert_eq!(old["legacyAsiFeats"], true);
    let mut disable = policy_body(2, true, true, true);
    disable["legacyAsiFeats"] = json!(false);
    let mut stale = disable.clone();
    stale["expectedRevision"] = json!(1);
    test.put(&test.dm, POLICY, stale, StatusCode::CONFLICT)
        .await;

    let character_policy = format!("game/characters/{}/policy", test.guided);
    let mut individual = override_body(0, None, None);
    individual["legacyAsiFeats"] = json!(true);
    test.put(
        &test.other_dm,
        &character_policy,
        individual,
        StatusCode::BAD_REQUEST,
    )
    .await;

    let disabled = test
        .put(&test.other_dm, POLICY, disable, StatusCode::OK)
        .await;
    assert_eq!(disabled["revision"], 3);
    assert!(disabled.get("legacyAsiFeats").is_none());
    assert_eq!(
        test.get(&test.dm, POLICY, StatusCode::OK).await["revision"],
        3
    );
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn campaign_defaults_and_character_overrides_are_revisioned_and_dm_only(db: PgPool) {
    let test = Scenario::new(db).await;
    let overrides = format!("game/characters/{}/policy", test.guided);
    assert_eq!(
        without_epoch(test.get(&test.other_dm, POLICY, StatusCode::OK).await),
        json!({"revision":0,"outsideSession":false,"actions":{"currentHp":true,"profile":true}})
    );
    assert_eq!(
        without_epoch(test.get(&test.dm, &overrides, StatusCode::OK).await),
        json!({"revision":0,"actions":{"currentHp":null,"profile":null}})
    );
    test.get(&test.player, POLICY, StatusCode::FORBIDDEN).await;
    test.put(
        &test.player,
        &overrides,
        override_body(0, Some(true), Some(true)),
        StatusCode::FORBIDDEN,
    )
    .await;
    for action in ["maximumHp", "consumeSlot", "grantItem", "unknown"] {
        let mut input = policy_body(0, false, false, false);
        input["actions"][action] = json!(true);
        test.put(&test.dm, POLICY, input, StatusCode::BAD_REQUEST)
            .await;
    }
    let input = policy_body(0, true, false, false);
    let response = test
        .put(&test.dm, POLICY, input.clone(), StatusCode::OK)
        .await;
    assert_eq!(
        without_epoch(response.clone()),
        json!({"revision":1,"outsideSession":true,"actions":{"currentHp":false,"profile":false}})
    );
    assert_eq!(
        test.put(&test.dm, POLICY, input, StatusCode::OK).await,
        response,
    );
    let conflict = test
        .put(
            &test.other_dm,
            POLICY,
            policy_body(0, false, true, true),
            StatusCode::CONFLICT,
        )
        .await;
    assert_eq!(conflict["error"]["code"], "stale_revision");
    let tailored = test
        .put(
            &test.other_dm,
            &overrides,
            override_body(0, Some(true), Some(true)),
            StatusCode::OK,
        )
        .await;
    assert_eq!(
        without_epoch(tailored),
        json!({"revision":1,"actions":{"currentHp":true,"profile":true}})
    );
    let profile = format!("game/characters/{}/profile", test.guided);
    assert_eq!(
        test.get(&test.player, &profile, StatusCode::OK).await["canEdit"],
        true
    );
    test.put(
        &test.dm,
        &overrides,
        override_body(1, None, None),
        StatusCode::OK,
    )
    .await;
    assert_eq!(
        test.get(&test.player, &profile, StatusCode::OK).await["canEdit"],
        false
    );
    assert_eq!(
        test.get(&test.other_dm, &profile, StatusCode::OK).await["canEdit"],
        true
    );
    assert_eq!(
        without_epoch(test.get(&test.other_dm, &overrides, StatusCode::OK).await),
        json!({"revision":2,"actions":{"currentHp":null,"profile":null}})
    );
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn a_revoked_or_late_profile_command_is_rejected_without_writing(db: PgPool) {
    let test = Scenario::new(db).await;
    let profile = format!("game/characters/{}/profile", test.guided);
    let overrides = format!("game/characters/{}/policy", test.guided);
    let defaults = test.get(&test.player, &profile, StatusCode::OK).await;
    assert_eq!(defaults["canEdit"], false);
    assert!(defaults["expectedSessionId"].is_null());
    let mut command = profile_body(1, &Value::Null, json!({"backstory":"new"}));
    test.put(
        &test.player,
        &profile,
        command.clone(),
        StatusCode::FORBIDDEN,
    )
    .await;
    let session = test.start_session().await;
    let open = test.get(&test.player, &profile, StatusCode::OK).await;
    assert_eq!(open["canEdit"], true);
    assert_eq!(open["expectedSessionId"], session);
    let started = test
        .put(
            &test.player,
            &profile,
            command.clone(),
            StatusCode::CONFLICT,
        )
        .await;
    assert_eq!(started["error"]["code"], "session_changed");
    command["expectedSessionId"] = session.clone();
    test.put(
        &test.dm,
        &overrides,
        override_body(0, None, Some(false)),
        StatusCode::OK,
    )
    .await;
    test.put(
        &test.player,
        &profile,
        command.clone(),
        StatusCode::FORBIDDEN,
    )
    .await;
    test.put(
        &test.other_dm,
        &overrides,
        override_body(1, None, None),
        StatusCode::OK,
    )
    .await;
    test.put(
        &test.dm,
        POLICY,
        policy_body(0, true, true, true),
        StatusCode::OK,
    )
    .await;
    test.end_session(&session).await;
    let outside = test.get(&test.player, &profile, StatusCode::OK).await;
    assert_eq!(outside["canEdit"], true);
    let ended = test
        .put(&test.player, &profile, command, StatusCode::CONFLICT)
        .await;
    assert_eq!(ended["error"]["code"], "session_changed");
    let reread = test.get(&test.player, &profile, StatusCode::OK).await;
    assert_eq!(reread["revision"], 1);
    assert_eq!(reread["profile"]["backstory"], "Brina segreta");
    let saved = test
        .put(
            &test.player,
            &profile,
            profile_body(1, &Value::Null, json!({"backstory":"Un nuovo capitolo"})),
            StatusCode::OK,
        )
        .await;
    assert_eq!(
        without_epoch(saved),
        json!({"revision":2,"profile":{"backstory":"Un nuovo capitolo"}})
    );
    sqlx::query(
        "INSERT INTO grimoria.character_sheet_lifecycle (character_id, death_state)
         VALUES ($1,'pending')",
    )
    .bind(test.guided)
    .execute(&test.db)
    .await
    .unwrap();
    let pending = test.get(&test.player, &profile, StatusCode::OK).await;
    assert_eq!(pending["canEdit"], false);
    assert_eq!(pending["blockedReason"], "unavailable");
    test.put(
        &test.player,
        &profile,
        profile_body(2, &Value::Null, Value::Null),
        StatusCode::FORBIDDEN,
    )
    .await;
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn profile_uses_the_private_sheet_revision_and_builder_validation(db: PgPool) {
    let test = Scenario::new(db).await;
    let profile = format!("game/characters/{}/profile", test.transcribed);
    test.get(&test.other_player, &profile, StatusCode::NOT_FOUND)
        .await;
    test.put(
        &test.other_player,
        &profile,
        profile_body(1, &Value::Null, json!({"gender":"vario"})),
        StatusCode::NOT_FOUND,
    )
    .await;
    assert_eq!(
        test.get(&test.dm, &profile, StatusCode::OK).await["profile"]["age"],
        "anziana"
    );
    assert_eq!(
        test.get(&test.player, &profile, StatusCode::OK).await["canEdit"],
        false
    );
    test.put(
        &test.player,
        &profile,
        profile_body(1, &Value::Null, json!({"backstory":"Unavailable"})),
        StatusCode::FORBIDDEN,
    )
    .await;
    let invalid = test
        .put(
            &test.dm,
            &profile,
            profile_body(1, &Value::Null, json!({"age":{"value":2.5,"unit":"year"}})),
            StatusCode::BAD_REQUEST,
        )
        .await;
    assert_eq!(invalid["error"]["code"], "invalid_profile_age");
    let mut missing_session = profile_body(1, &Value::Null, json!({"gender":"vario"}));
    missing_session
        .as_object_mut()
        .unwrap()
        .remove("expectedSessionId");
    test.put(&test.dm, &profile, missing_session, StatusCode::BAD_REQUEST)
        .await;
    let forged = profile_body(1, &Value::Null, json!({"maximumHp":99}));
    test.put(&test.dm, &profile, forged, StatusCode::BAD_REQUEST)
        .await;
    let input = profile_body(
        1,
        &Value::Null,
        json!({"gender":"  vario  ","age":"anziana"}),
    );
    let response = test
        .put(&test.dm, &profile, input.clone(), StatusCode::OK)
        .await;
    assert_eq!(
        without_epoch(response.clone()),
        json!({"revision":2,"profile":{"age":"anziana","gender":"vario"}})
    );
    assert_eq!(
        test.put(&test.dm, &profile, input, StatusCode::OK).await,
        response
    );
    let stale = test
        .put(
            &test.other_dm,
            &profile,
            profile_body(1, &Value::Null, Value::Null),
            StatusCode::CONFLICT,
        )
        .await;
    assert_eq!(stale["error"]["code"], "stale_revision");
    let (build, state, revision): (Value, Value, i32) = sqlx::query_as(
        "SELECT build, state, revision FROM grimoria.character_sheets WHERE character_id=$1",
    )
    .bind(test.transcribed)
    .fetch_one(&test.db)
    .await
    .unwrap();
    assert_eq!(
        build,
        json!({"profile":response["profile"],"other":{"value":7}})
    );
    assert_eq!(state, json!({"legacy":"preserved"}));
    assert_eq!(revision, 2);
    let cleared = test
        .put(
            &test.dm,
            &profile,
            profile_body(2, &Value::Null, Value::Null),
            StatusCode::OK,
        )
        .await;
    assert_eq!(without_epoch(cleared), json!({"revision":3,"profile":null}));
    let history = test
        .get(
            &test.player,
            &format!("history?characterId={}", test.transcribed),
            StatusCode::OK,
        )
        .await;
    let changes = history["events"].as_array().unwrap();
    assert_eq!(changes.len(), 2);
    assert_eq!(changes[0]["kind"], "character.profile_changed");
    assert_eq!(changes[0]["before"]["revision"], 2);
    assert_eq!(changes[0]["after"]["revision"], 3);
    assert_eq!(changes[0]["after"]["fields"], json!(["age", "gender"]));
    assert!(!history.to_string().contains("Brina segreta"));
    let other_history = test
        .get(&test.other_player, "history", StatusCode::OK)
        .await;
    assert_eq!(other_history["events"], json!([]));
    let cursor_kinds: Vec<String> = sqlx::query_scalar(
        "SELECT kind FROM grimoria.outbox_events
         WHERE campaign_id=$1 AND recipient_id=$2 ORDER BY sequence",
    )
    .bind(test.campaign)
    .bind(test.other_player.id)
    .fetch_all(&test.db)
    .await
    .unwrap();
    assert!(cursor_kinds.is_empty());
}
