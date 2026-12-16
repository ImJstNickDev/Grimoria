use axum::{
    Router,
    body::{Body, to_bytes},
    http::{Method, Request, StatusCode, header},
};
use serde_json::{Value, json};
use sqlx::{ConnectOptions, PgPool};
use tower::ServiceExt;
use uuid::Uuid;

const POLICY: &str = "builder/policy/armor-class";

async fn request(
    app: &Router,
    method: Method,
    path: &str,
    cookie: Option<&str>,
    body: Value,
) -> (StatusCode, Value) {
    let mut request = Request::builder()
        .method(method)
        .uri(path)
        .header(header::CONTENT_TYPE, "application/json");
    if let Some(cookie) = cookie {
        request = request.header(header::COOKIE, cookie);
    }
    let response = app
        .clone()
        .oneshot(request.body(Body::from(body.to_string())).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let body = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
    (status, serde_json::from_slice(&body).unwrap_or(Value::Null))
}

async fn account(db: &PgPool, role: &str) -> (Uuid, String) {
    let id = Uuid::new_v4();
    let token = format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
    sqlx::query(
        "INSERT INTO grimoria.accounts (id, username, name, role, password_hash)
         VALUES ($1, $2, 'Persona sintetica', $3, 'placeholder')",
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
    let cookie = if grimoria_server::platform::secure_cookies() {
        "__Host-grimoria_session"
    } else {
        "grimoria_session"
    };
    (id, format!("{cookie}={token}"))
}

async fn campaign(db: &PgPool, dm: Uuid, player: Uuid) -> Uuid {
    let id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO grimoria.campaigns (id, name, owner_id) VALUES ($1, 'Tavolo sintetico', $2)",
    )
    .bind(id)
    .bind(dm)
    .execute(db)
    .await
    .unwrap();
    for (account, role) in [(dm, "dm"), (player, "player")] {
        sqlx::query(
            "INSERT INTO grimoria.memberships (campaign_id, account_id, role) VALUES ($1,$2,$3)",
        )
        .bind(id)
        .bind(account)
        .bind(role)
        .execute(db)
        .await
        .unwrap();
    }
    id
}

fn path(campaign: Uuid, suffix: &str) -> String {
    format!("/api/v1/campaigns/{campaign}/{suffix}")
}

async fn migrate(db: &PgPool) {
    let url = db.connect_options().to_url_lossy();
    grimoria_storage::migrate(url.as_str()).await.unwrap();
}

async fn expect(
    app: &Router,
    cookie: &str,
    method: Method,
    url: &str,
    input: Value,
    expected: StatusCode,
) -> Value {
    let (status, response) = request(app, method.clone(), url, Some(cookie), input).await;
    assert_eq!(status, expected, "{method} {url} {response}");
    response
}

const PUBLIC_FEAT: &str = "feat.leggio2024.harbor-sight";
const HIDDEN_FEAT: &str = "feat.leggio2024.quiet-lookout";
const FOREIGN_FEAT: &str = "feat.quartz.foreign-sight";
const BACKGROUND: &str = "background.leggio2024.chartmaker";

fn feat(id: &str, source: &str, visibility: &str) -> Value {
    json!({
        "id":id,"kind":"feat","source":source,"revision":1,"visibility":visibility,
        "translations":{"en":{"name":id,"description":"Synthetic example."}},"relations":[],
        "data":{"prerequisites":[{"kind":"ability","ability":"wis","minimum":15}]}
    })
}

fn reference(pack: &str, entry: &str) -> Value {
    json!({"packId":pack,"packVersion":"1.0.0","entryId":entry,"revision":1})
}

fn handbook(with_feat: bool) -> Value {
    let mut pack: Value = serde_json::from_str(include_str!(
        "../../../tests/builder/fixtures/handbooks.json"
    ))
    .unwrap();
    let entries = pack["entries"].as_array_mut().unwrap();
    let background = entries
        .iter_mut()
        .find(|entry| entry["id"] == BACKGROUND)
        .unwrap();
    background["data"]["originAbilityIncreases"] = json!("none");
    if with_feat {
        let class = entries
            .iter_mut()
            .find(|entry| entry["id"] == "class.leggio2024.sounder")
            .unwrap();
        class["data"]["levels"][0]["choices"] = json!([{
            "id":"watch","min":1,"max":1,"options":[
                {"id":"harbor","entry":{"target":PUBLIC_FEAT}},
                {"id":"quiet","entry":{"target":HIDDEN_FEAT}}
            ]
        }]);
        entries.push(feat(PUBLIC_FEAT, "leggio2024", "public"));
        entries.push(feat(HIDDEN_FEAT, "leggio2024", "dm"));
    }
    pack
}

async fn install_handbook(app: &Router, dm: &str, campaign: Uuid, with_feat: bool) -> Value {
    let release = expect(
        app,
        dm,
        Method::POST,
        "/api/v1/admin/catalog/install",
        handbook(with_feat),
        StatusCode::OK,
    )
    .await;
    let release_id = release["releaseId"].clone();
    lock_release(app, dm, campaign, &release_id).await;
    release_id
}

async fn lock_release(app: &Router, dm: &str, campaign: Uuid, release_id: &Value) {
    expect(
        app,
        dm,
        Method::PUT,
        &path(campaign, "catalog/lock"),
        json!({"ruleset":"2024","releaseIds":[release_id]}),
        StatusCode::OK,
    )
    .await;
}

fn build() -> Value {
    let handbook = "qa.handbooks";
    json!({
        "classes":[reference(handbook,"class.leggio2024.sounder")],
        "species":reference(handbook,"species.leggio2024.saltfolk"),
        "background":reference(handbook,BACKGROUND),
        "abilities":{"method":"standard-array","scores":{
            "str":8,"dex":15,"con":14,"int":13,"wis":12,"cha":10
        }}
    })
}

async fn create_draft(app: &Router, player: &str, campaign: Uuid) -> (String, Value) {
    let drafts = path(campaign, "builder/drafts");
    let response = expect(
        app,
        player,
        Method::POST,
        &drafts,
        json!({"mode":"guided","name":"Brina"}),
        StatusCode::CREATED,
    )
    .await;
    (
        format!("{drafts}/{}", response["id"].as_str().unwrap()),
        response,
    )
}

async fn save_draft(
    app: &Router,
    player: &str,
    draft: &str,
    revision: &Value,
    policy: Value,
    build: Value,
) -> Value {
    expect(
        app,
        player,
        Method::PUT,
        draft,
        json!({"name":"Brina","revision":revision,"policy":policy,"build":build}),
        StatusCode::OK,
    )
    .await
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn campaign_policy_and_draft_overrides_require_authentication(db: PgPool) {
    migrate(&db).await;
    let app = grimoria_server::platform::router(db);
    let campaign = Uuid::new_v4();
    let policy = path(campaign, POLICY);
    let overrides = path(
        campaign,
        &format!("builder/drafts/{}/overrides", Uuid::new_v4()),
    );
    for (method, url) in [
        (Method::GET, &policy),
        (Method::PUT, &policy),
        (Method::GET, &overrides),
        (Method::POST, &overrides),
    ] {
        let (status, body) = request(&app, method, url, None, json!({})).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{url} {body}");
    }
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn armor_policy_is_campaign_scoped_and_only_the_dm_can_configure_it(db: PgPool) {
    migrate(&db).await;
    let (dm, dm_cookie) = account(&db, "owner").await;
    let (player, player_cookie) = account(&db, "member").await;
    let (_, outsider_cookie) = account(&db, "admin").await;
    let first = path(campaign(&db, dm, player).await, POLICY);
    let second = path(campaign(&db, dm, player).await, POLICY);
    let app = grimoria_server::platform::router(db);

    for cookie in [&player_cookie, &outsider_cookie] {
        let (status, _) = request(
            &app,
            Method::PUT,
            &first,
            Some(cookie),
            json!({"mode":"manual"}),
        )
        .await;
        assert_eq!(
            status,
            if cookie == &player_cookie {
                StatusCode::FORBIDDEN
            } else {
                StatusCode::NOT_FOUND
            }
        );
    }
    for mode in ["manual", "assisted", "automatic"] {
        let (status, body) = request(
            &app,
            Method::PUT,
            &first,
            Some(&dm_cookie),
            json!({"mode":mode}),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body, json!({"mode":mode}));
        for (url, expected) in [(&first, mode), (&second, "automatic")] {
            let (status, body) =
                request(&app, Method::GET, url, Some(&dm_cookie), Value::Null).await;
            assert_eq!(status, StatusCode::OK, "{body}");
            assert_eq!(body, json!({"mode":expected}));
        }
    }
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn armor_policy_controls_preview_and_activation_using_the_same_build(db: PgPool) {
    migrate(&db).await;
    let (dm, dm_cookie) = account(&db, "owner").await;
    let (player, player_cookie) = account(&db, "member").await;
    let campaign = campaign(&db, dm, player).await;
    let app = grimoria_server::platform::router(db);
    install_handbook(&app, &dm_cookie, campaign, false).await;
    let (draft, created) = create_draft(&app, &player_cookie, campaign).await;
    let policy = path(campaign, POLICY);
    let first = save_draft(
        &app,
        &player_cookie,
        &draft,
        &created["revision"],
        json!({}),
        build(),
    )
    .await;
    let applied = |details: &Value| details["evaluation"]["armorClassPolicy"].clone();
    let stat = |details: &Value| details["evaluation"]["stats"]["values"]["armor.class"].clone();
    assert_eq!(applied(&first)["appliedValue"], 12.0);
    assert_eq!(stat(&first)["value"], 12.0);

    expect(
        &app,
        &dm_cookie,
        Method::PUT,
        &policy,
        json!({"mode":"manual"}),
        StatusCode::OK,
    )
    .await;
    let manual = expect(
        &app,
        &player_cookie,
        Method::GET,
        &draft,
        Value::Null,
        StatusCode::OK,
    )
    .await;
    assert!(!applied(&manual)["rule"].as_str().unwrap().is_empty());
    assert!(applied(&manual)["suggestedValue"].is_null());
    assert!(applied(&manual)["appliedValue"].is_null());
    assert!(stat(&manual).is_null());
    let manual = save_draft(
        &app,
        &player_cookie,
        &draft,
        &manual["revision"],
        json!({"armorClass":17}),
        build(),
    )
    .await;
    assert_eq!(applied(&manual)["appliedValue"], 17.0);
    assert_eq!(stat(&manual)["value"], 17.0);

    expect(
        &app,
        &dm_cookie,
        Method::PUT,
        &policy,
        json!({"mode":"assisted"}),
        StatusCode::OK,
    )
    .await;
    let assisted = expect(
        &app,
        &player_cookie,
        Method::GET,
        &draft,
        Value::Null,
        StatusCode::OK,
    )
    .await;
    assert_eq!(applied(&assisted)["suggestedValue"], 12.0);
    assert!(applied(&assisted)["appliedValue"].is_null());
    assert!(stat(&assisted).is_null());
    let assisted = save_draft(
        &app,
        &player_cookie,
        &draft,
        &assisted["revision"],
        json!({"acceptArmorClassSuggestion":true}),
        build(),
    )
    .await;
    assert_eq!(applied(&assisted)["appliedValue"], 12.0);
    assert_eq!(stat(&assisted)["value"], 12.0);

    expect(
        &app,
        &dm_cookie,
        Method::PUT,
        &policy,
        json!({"mode":"automatic"}),
        StatusCode::OK,
    )
    .await;
    let overrides = format!("{draft}/overrides");
    let correction = json!({"revision":assisted["revision"],"kind":"armor-class","value":16,"reason":"  Correzione approvata.  "});
    expect(
        &app,
        &player_cookie,
        Method::POST,
        &overrides,
        correction.clone(),
        StatusCode::FORBIDDEN,
    )
    .await;
    let mut forged = build();
    forged["overrides"] = json!({"armor.class":21});
    let (status, body) = request(
        &app,
        Method::PUT,
        &draft,
        Some(&player_cookie),
        json!({"name":"Brina","revision":assisted["revision"],"build":forged}),
    )
    .await;
    assert!(status.is_client_error(), "{body}");
    let corrected = expect(
        &app,
        &dm_cookie,
        Method::POST,
        &overrides,
        correction.clone(),
        StatusCode::CREATED,
    )
    .await;
    assert_eq!(corrected["actorId"], json!(dm));
    assert_eq!(corrected["reason"], "Correzione approvata.");
    let audit = expect(
        &app,
        &dm_cookie,
        Method::GET,
        &path(campaign, "audit"),
        Value::Null,
        StatusCode::OK,
    )
    .await;
    assert!(audit["entries"].as_array().unwrap().iter().any(|entry| {
        entry["action"] == "builder.override.recorded"
            && entry["subjectId"] == corrected["id"]
            && entry["actorId"] == json!(dm)
    }));
    expect(
        &app,
        &dm_cookie,
        Method::POST,
        &overrides,
        correction,
        StatusCode::CONFLICT,
    )
    .await;
    let published = expect(
        &app,
        &player_cookie,
        Method::POST,
        &format!("{draft}/activate"),
        json!({"revision":corrected["revision"]}),
        StatusCode::CREATED,
    )
    .await;
    assert_eq!(applied(&published)["appliedValue"], 16.0);
    assert_eq!(applied(&published)["corrected"], true);
    assert_eq!(stat(&published)["value"], 16.0);
}

async fn publish_homebrew(
    app: &Router,
    dm: &str,
    campaign: Uuid,
    manifest: &Value,
    entries: &[Value],
) -> Value {
    let drafts_path = path(campaign, "catalog/drafts");
    let mut drafts = Vec::new();
    for entry in entries {
        let draft = expect(
            app,
            dm,
            Method::POST,
            &drafts_path,
            json!({"entry":entry}),
            StatusCode::CREATED,
        )
        .await;
        drafts.push(json!({"id":draft["id"],"version":draft["version"]}));
    }
    let release = expect(
        app,
        dm,
        Method::POST,
        &path(campaign, "catalog/publish"),
        json!({"drafts":drafts,"scope":"campaign","manifest":manifest}),
        StatusCode::OK,
    )
    .await;
    release["releaseId"].clone()
}

async fn publish_foreign_feat(app: &Router, dm: &str, campaign: Uuid) {
    let manifest = json!({"id":"fixture.foreign","version":"1.0.0","name":"Foreign synthetic pack",
        "schemaVersion":1,"sources":[{"id":"quartz","name":"Quartz","edition":"system","family":"quartz"}],
        "languages":["en"],"dependencies":[]});
    let entries = [feat(FOREIGN_FEAT, "quartz", "public")];
    let release_id = publish_homebrew(app, dm, campaign, &manifest, &entries).await;
    lock_release(app, dm, campaign, &release_id).await;
}

fn option(draft: &Value, option_id: &str) -> Option<Value> {
    draft["evaluation"]["choices"]
        .as_array()?
        .iter()
        .flat_map(|group| group["options"].as_array().into_iter().flatten())
        .find(|option| option["id"] == option_id)
        .cloned()
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn feat_waiver_relaxes_one_prerequisite_for_one_draft_and_preserves_authorization(
    db: PgPool,
) {
    migrate(&db).await;
    let (dm, dm_cookie) = account(&db, "owner").await;
    let (player, player_cookie) = account(&db, "member").await;
    let current = campaign(&db, dm, player).await;
    let foreign = campaign(&db, dm, player).await;
    let app = grimoria_server::platform::router(db);
    let copy = handbook(true);
    let replacement_release = publish_homebrew(
        &app,
        &dm_cookie,
        current,
        &copy["manifest"],
        copy["entries"].as_array().unwrap(),
    )
    .await;
    let original_release = install_handbook(&app, &dm_cookie, current, true).await;
    publish_foreign_feat(&app, &dm_cookie, foreign).await;
    let (draft, created) = create_draft(&app, &player_cookie, current).await;
    let (second, other) = create_draft(&app, &player_cookie, current).await;
    let first = save_draft(
        &app,
        &player_cookie,
        &draft,
        &created["revision"],
        json!({}),
        build(),
    )
    .await;
    save_draft(
        &app,
        &player_cookie,
        &second,
        &other["revision"],
        json!({}),
        build(),
    )
    .await;
    assert_eq!(option(&first, "harbor").unwrap()["available"], false);

    let overrides = format!("{draft}/overrides");
    let public = reference("qa.handbooks", PUBLIC_FEAT);
    let grant = |feat_ref| json!({"revision":first["revision"],"kind":"feat-prerequisite","featRef":feat_ref,"reason":"Exception approuvée"});
    expect(
        &app,
        &player_cookie,
        Method::GET,
        &overrides,
        Value::Null,
        StatusCode::FORBIDDEN,
    )
    .await;
    expect(
        &app,
        &player_cookie,
        Method::POST,
        &overrides,
        grant(public.clone()),
        StatusCode::FORBIDDEN,
    )
    .await;
    let mut forged = build();
    forged["prerequisiteWaivers"] = json!([public.clone()]);
    let (status, body) = request(
        &app,
        Method::PUT,
        &draft,
        Some(&player_cookie),
        json!({"name":"Brina","revision":first["revision"],"build":forged}),
    )
    .await;
    assert!(status.is_client_error(), "{body}");
    for unauthorized in [
        reference("fixture.foreign", FOREIGN_FEAT),
        reference("qa.handbooks", HIDDEN_FEAT),
        json!({"packId":"qa.handbooks","packVersion":"1.0.0","entryId":PUBLIC_FEAT,"revision":2}),
    ] {
        expect(
            &app,
            &dm_cookie,
            Method::POST,
            &overrides,
            grant(unauthorized),
            StatusCode::NOT_FOUND,
        )
        .await;
    }
    let grant = expect(
        &app,
        &dm_cookie,
        Method::POST,
        &overrides,
        grant(public),
        StatusCode::CREATED,
    )
    .await;
    let history = expect(
        &app,
        &dm_cookie,
        Method::GET,
        &overrides,
        Value::Null,
        StatusCode::OK,
    )
    .await;
    assert_eq!(history["overrides"], json!([grant]));
    let candidates = history["featOptions"].as_array().unwrap();
    assert!(
        candidates
            .iter()
            .any(|feat| feat["reference"]["entryId"] == PUBLIC_FEAT)
    );
    assert!(
        candidates
            .iter()
            .all(|feat| feat["reference"]["entryId"] != HIDDEN_FEAT)
    );
    assert_eq!(grant["actorId"], json!(dm));
    assert_eq!(grant["reason"], "Exception approuvée");
    let other = expect(
        &app,
        &player_cookie,
        Method::GET,
        &second,
        Value::Null,
        StatusCode::OK,
    )
    .await;
    assert_eq!(option(&other, "harbor").unwrap()["available"], false);

    let after = expect(
        &app,
        &player_cookie,
        Method::GET,
        &draft,
        Value::Null,
        StatusCode::OK,
    )
    .await;
    assert_eq!(option(&after, "harbor").unwrap()["available"], true);
    assert!(option(&after, "quiet").is_none_or(|hidden| hidden["available"] == false));

    // A campaign pack can reuse an instance pack's textual keys. A waiver
    // stays tied to the release on which the Dungeon Master authorized it.
    assert_ne!(replacement_release, original_release);
    lock_release(&app, &dm_cookie, current, &replacement_release).await;
    let replacement = expect(
        &app,
        &player_cookie,
        Method::GET,
        &draft,
        Value::Null,
        StatusCode::OK,
    )
    .await;
    assert_eq!(option(&replacement, "harbor").unwrap()["available"], false);
    lock_release(&app, &dm_cookie, current, &original_release).await;

    let watch = after["evaluation"]["choices"]
        .as_array()
        .unwrap()
        .iter()
        .find(|group| group["label"] == "watch")
        .unwrap();
    let mut selected = build();
    selected["choices"] = json!({watch["id"].as_str().unwrap():["harbor"]});
    let selected = save_draft(
        &app,
        &player_cookie,
        &draft,
        &after["revision"],
        json!({}),
        selected,
    )
    .await;
    let sheet = expect(
        &app,
        &player_cookie,
        Method::POST,
        &format!("{draft}/activate"),
        json!({"revision":selected["revision"]}),
        StatusCode::CREATED,
    )
    .await;
    assert!(
        sheet["references"]
            .as_array()
            .unwrap()
            .iter()
            .any(|entry| entry["entryId"] == PUBLIC_FEAT)
    );
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn wizard_step_survives_unnamed_draft_and_older_clients(db: PgPool) {
    migrate(&db).await;
    let (dm, dm_cookie) = account(&db, "owner").await;
    let (player, cookie) = account(&db, "member").await;
    let campaign = campaign(&db, dm, player).await;
    let app = grimoria_server::platform::router(db);
    install_handbook(&app, &dm_cookie, campaign, false).await;
    let (url, draft) = create_draft(&app, &cookie, campaign).await;
    let mut body = json!({"revision":draft["revision"],"name":"","build":{},"wizardStep":"species","multiclass":true});
    let first = expect(
        &app,
        &cookie,
        Method::PUT,
        &url,
        body.clone(),
        StatusCode::OK,
    )
    .await;
    assert_eq!(first["wizardStep"], "species");
    assert_eq!(first["multiclass"], true);
    assert_eq!(first["name"], "");
    body["revision"] = first["revision"].clone();
    body["wizardStep"] = json!("features");
    let preview = format!("{url}/evaluate");
    expect(
        &app,
        &cookie,
        Method::POST,
        &preview,
        body.clone(),
        StatusCode::OK,
    )
    .await;
    let read = expect(
        &app,
        &cookie,
        Method::GET,
        &url,
        Value::Null,
        StatusCode::OK,
    )
    .await;
    assert_eq!(read["wizardStep"], "species");
    let second = expect(
        &app,
        &cookie,
        Method::PUT,
        &url,
        body.clone(),
        StatusCode::OK,
    )
    .await;
    assert_eq!(second["wizardStep"], "features");
    expect(
        &app,
        &cookie,
        Method::PUT,
        &url,
        body.clone(),
        StatusCode::CONFLICT,
    )
    .await;
    body["revision"] = second["revision"].clone();
    body.as_object_mut().unwrap().remove("wizardStep");
    body.as_object_mut().unwrap().remove("multiclass");
    let legacy = expect(&app, &cookie, Method::PUT, &url, body, StatusCode::OK).await;
    assert_eq!(legacy["wizardStep"], "features");
    assert_eq!(legacy["multiclass"], true);

    let mut revision = legacy["revision"].clone();
    for step in ["lineage", "level"] {
        let saved = expect(
            &app,
            &cookie,
            Method::PUT,
            &url,
            json!({"revision":revision,"name":"","build":{},"wizardStep":step}),
            StatusCode::OK,
        )
        .await;
        let resumed = expect(
            &app,
            &cookie,
            Method::GET,
            &url,
            Value::Null,
            StatusCode::OK,
        )
        .await;
        assert_eq!(resumed["wizardStep"], step);
        assert_eq!(resumed["revision"], saved["revision"]);
        assert_eq!(resumed["multiclass"], true);
        revision = saved["revision"].clone();
    }
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn older_clients_preserve_reached_steps_except_replaced_conditional_branches(db: PgPool) {
    migrate(&db).await;
    let (dm, dm_cookie) = account(&db, "owner").await;
    let (player, cookie) = account(&db, "member").await;
    let campaign = campaign(&db, dm, player).await;
    let app = grimoria_server::platform::router(db);
    let mut releases = vec![];
    for pack in [
        handbook(false),
        serde_json::from_str(include_str!("../../../tests/builder/fixtures/atlas.json")).unwrap(),
        serde_json::from_str(include_str!("../../../tests/builder/fixtures/estuary.json")).unwrap(),
    ] {
        let release = expect(
            &app,
            &dm_cookie,
            Method::POST,
            "/api/v1/admin/catalog/install",
            pack,
            StatusCode::OK,
        )
        .await;
        releases.push(release["releaseId"].clone());
    }
    expect(
        &app,
        &dm_cookie,
        Method::PUT,
        &path(campaign, "catalog/lock"),
        json!({"ruleset":"2024","releaseIds":releases}),
        StatusCode::OK,
    )
    .await;
    let (url, draft) = create_draft(&app, &cookie, campaign).await;
    let inkstitcher = reference("qa.atlas", "class.atlante.inkstitcher");
    let reached = json!([
        "species",
        "lineage",
        "level",
        "class",
        "subclass",
        "background"
    ]);
    let mut body = json!({
        "revision":draft["revision"], "name":"Brina", "wizardStep":"class", "wizardReached":reached,
        "build":{
            "species":reference("qa.atlas", "species.atlante.veilfolk"),
            "classes":[inkstitcher, inkstitcher]
        }
    });
    let modern = expect(
        &app,
        &cookie,
        Method::PUT,
        &url,
        body.clone(),
        StatusCode::OK,
    )
    .await;
    assert_eq!(modern["wizardReached"], reached);

    body.as_object_mut().unwrap().remove("wizardReached");
    body.as_object_mut().unwrap().remove("wizardStep");
    body["revision"] = modern["revision"].clone();
    let unchanged = expect(
        &app,
        &cookie,
        Method::PUT,
        &url,
        body.clone(),
        StatusCode::OK,
    )
    .await;
    assert_eq!(unchanged["wizardReached"], reached);

    body["revision"] = unchanged["revision"].clone();
    body["build"]["species"] = reference("qa.handbooks", "species.leggio2024.saltfolk");
    let species = expect(
        &app,
        &cookie,
        Method::PUT,
        &url,
        body.clone(),
        StatusCode::OK,
    )
    .await;
    assert_eq!(
        species["wizardReached"],
        json!(["species", "level", "class", "subclass", "background"])
    );

    let reader = reference("qa.estuary", "class.estuario.reader");
    body["revision"] = species["revision"].clone();
    body["build"]["classes"] = json!([reader, reader]);
    let class = expect(&app, &cookie, Method::PUT, &url, body, StatusCode::OK).await;
    assert!(
        class["evaluation"]["choices"]
            .as_array()
            .unwrap()
            .iter()
            .any(|choice| choice["subclass"] == true)
    );
    let resumed = expect(
        &app,
        &cookie,
        Method::GET,
        &url,
        Value::Null,
        StatusCode::OK,
    )
    .await;
    assert_eq!(resumed["wizardStep"], "class");
    assert_eq!(
        resumed["wizardReached"],
        json!(["species", "level", "class", "background"])
    );
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn skill_or_tool_choice_uses_locked_official_and_published_homebrew_pins(db: PgPool) {
    migrate(&db).await;
    let (dm, dm_cookie) = account(&db, "owner").await;
    let (player, cookie) = account(&db, "member").await;
    let current = campaign(&db, dm, player).await;
    let foreign = campaign(&db, dm, player).await;
    let app = grimoria_server::platform::router(db);
    let mut pack = handbook(false);
    pack["manifest"]["sources"]
        .as_array_mut()
        .unwrap()
        .push(json!({
            "id":"atlas2014","name":"Synthetic Atlas 2014","edition":"2014","family":"atlas"
        }));
    let entry = |id: &str, name: &str, visibility: &str, data: Value| {
        let segments: Vec<_> = id.split('.').collect();
        json!({"id":id,"kind":segments[0],"source":segments[1],"revision":1,"visibility":visibility,
            "translations":{"en":{"name":name,"description":"Synthetic example."}},"relations":[],"data":data})
    };
    let entries = pack["entries"].as_array_mut().unwrap();
    let species = entries
        .iter_mut()
        .find(|row| row["id"] == "species.leggio2024.saltfolk")
        .unwrap();
    species["data"]["traits"] = json!([{"target":"trait.leggio2024.field-training"}]);
    let owner = reference("qa.handbooks", "trait.leggio2024.field-training");
    entries.extend([
        entry("trait.leggio2024.field-training", "Field training", "public", json!({
            "choices":[{"id":"field-training","min":1,"max":1,"selection":{"kind":"skillOrToolProficiency"}}]
        })),
        entry("skill.atlas2014.soundings", "Soundings", "public", json!({"ability":"wis"})),
        entry("skill.leggio2014.soundings", "Soundings", "public", json!({"ability":"wis"})),
        entry("equipment.leggio2024.dyes", "Dye tools", "public", json!({"semanticTags":["grimoria:focus/artisan-tool"]})),
        entry("equipment.leggio2024.instruments", "Instruments", "public", json!({"tags":["ins"]})),
        entry("equipment.leggio2024.secret-kit", "Secret kit", "dm", json!({"category":"tool"})),
        entry("language.leggio2024.tidal", "Tidal", "public", json!({})),
    ]);
    let official = expect(
        &app,
        &dm_cookie,
        Method::POST,
        "/api/v1/admin/catalog/install",
        pack,
        StatusCode::OK,
    )
    .await;
    let manifest = json!({
        "id":"fixture.foam-tools","version":"1.0.0","name":"Tool notes",
        "schemaVersion":1,"sources":[{"id":"foam","name":"Foam studio","edition":"system","family":"foam"}],
        "languages":["en"],"dependencies":[]
    });
    let candidate = entry(
        "equipment.foam.chime-kit",
        "Chime kit",
        "public",
        json!({"category":"tool"}),
    );
    let homebrew = publish_homebrew(
        &app,
        &dm_cookie,
        current,
        &manifest,
        std::slice::from_ref(&candidate),
    )
    .await;
    let mut foreign_manifest = manifest.clone();
    foreign_manifest["id"] = json!("fixture.foreign-tools");
    let foreign_release = publish_homebrew(
        &app,
        &dm_cookie,
        foreign,
        &foreign_manifest,
        &[entry(
            "equipment.foam.foreign-kit",
            "Foreign kit",
            "public",
            json!({"category":"tool"}),
        )],
    )
    .await;
    lock_release(&app, &dm_cookie, foreign, &foreign_release).await;

    lock_release(&app, &dm_cookie, current, &official["releaseId"]).await;
    let (draft, created) = create_draft(&app, &cookie, current).await;
    let viewed = save_draft(
        &app,
        &cookie,
        &draft,
        &created["revision"],
        json!({}),
        build(),
    )
    .await;
    let key = |target: &str, publisher: &str| format!("{target}@{publisher}@1.0.0@1");
    let private_pick = key("equipment.foam.chime-kit", "fixture.foam-tools");
    assert!(option(&viewed, &private_pick).is_none());
    expect(&app, &dm_cookie, Method::PUT, &path(current,"catalog/lock"), json!({
        "ruleset":"2024","releaseIds":[official["releaseId"],homebrew],"expectedReleaseIds":[official["releaseId"]]
    }), StatusCode::OK).await;

    let available = save_draft(
        &app,
        &cookie,
        &draft,
        &viewed["revision"],
        json!({}),
        build(),
    )
    .await;
    let group = available["evaluation"]["choices"]
        .as_array()
        .unwrap()
        .iter()
        .find(|group| {
            group["source"] == owner && group["id"].as_str().unwrap().ends_with("/field-training")
        })
        .unwrap();
    let group_id = group["id"].as_str().unwrap();
    assert_eq!(
        (
            group["step"].as_str(),
            group["min"].as_u64(),
            group["max"].as_u64()
        ),
        (Some("proficiencies"), Some(1), Some(1))
    );
    for (target, publisher, edition, source_name) in [
        (
            "skill.leggio2024.soundings",
            "qa.handbooks",
            "2024",
            "Synthetic Handbook 2024",
        ),
        (
            "skill.atlas2014.soundings",
            "qa.handbooks",
            "2014",
            "Synthetic Atlas 2014",
        ),
        (
            "equipment.leggio2024.dyes",
            "qa.handbooks",
            "2024",
            "Synthetic Handbook 2024",
        ),
        (
            "equipment.foam.chime-kit",
            "fixture.foam-tools",
            "system",
            "Foam studio",
        ),
    ] {
        let allowed = option(&available, &key(target, publisher)).unwrap();
        assert_eq!(allowed["available"], true);
        assert_eq!(allowed["entry"], reference(publisher, target));
        assert_eq!(allowed["edition"], edition);
        assert_eq!(allowed["sourceName"], source_name);
        assert_eq!(allowed["benefits"][0]["kind"], "proficiency");
        assert_eq!(
            allowed["benefits"][0]["entry"],
            reference(publisher, target)
        );
    }
    let mut rejected = available.clone();
    for (target, publisher) in [
        ("skill.leggio2014.soundings", "qa.handbooks"),
        ("equipment.leggio2024.instruments", "qa.handbooks"),
        ("equipment.leggio2024.secret-kit", "qa.handbooks"),
        ("language.leggio2024.tidal", "qa.handbooks"),
        ("equipment.foam.foreign-kit", "fixture.foreign-tools"),
    ] {
        let forbidden = key(target, publisher);
        assert!(option(&available, &forbidden).is_none());
        let mut selected = build();
        selected["choices"] = json!({(group_id):[forbidden]});
        rejected = save_draft(
            &app,
            &cookie,
            &draft,
            &rejected["revision"],
            json!({}),
            selected,
        )
        .await;
        // Draft saves discard unavailable options and evaluate the retained build again.
        assert!(rejected["build"]["choices"].get(group_id).is_none());
        assert!(
            rejected["evaluation"]["retainedChoices"]
                .get(group_id)
                .is_none()
        );
        assert!(
            rejected["evaluation"]["issues"]
                .as_array()
                .unwrap()
                .iter()
                .any(|issue| issue["path"] == group_id && issue["code"] == "required_choices"),
            "{target} should leave the exact proficiency slot unfilled: {}",
            rejected["evaluation"]["issues"]
        );
        assert_eq!(rejected["evaluation"]["complete"], false);
    }
    expect(
        &app,
        &cookie,
        Method::POST,
        &format!("{draft}/activate"),
        json!({"revision":rejected["revision"]}),
        StatusCode::UNPROCESSABLE_ENTITY,
    )
    .await;

    let mut selected = build();
    selected["choices"] = json!({(group_id):[private_pick]});
    let confirmed = save_draft(
        &app,
        &cookie,
        &draft,
        &rejected["revision"],
        json!({}),
        selected,
    )
    .await;
    let sheet = expect(
        &app,
        &cookie,
        Method::POST,
        &format!("{draft}/activate"),
        json!({"revision":confirmed["revision"]}),
        StatusCode::CREATED,
    )
    .await;
    let granted = reference("fixture.foam-tools", "equipment.foam.chime-kit");
    assert!(
        sheet["evaluation"]["grants"]
            .as_array()
            .unwrap()
            .iter()
            .any(|grant| grant["source"] == owner
                && grant["benefit"] == json!({"kind":"proficiency", "entry":granted}))
    );
    assert!(
        sheet["references"]
            .as_array()
            .unwrap()
            .iter()
            .any(|row| row["entryId"] == granted["entryId"]
                && row["releaseId"] == homebrew
                && row["revision"] == 1)
    );
    assert!(
        sheet["state"]["items"]
            .as_array()
            .unwrap()
            .iter()
            .all(|row| row["reference"] != granted)
    );
}

#[path = "builder_policy/legacy_asi.rs"]
mod legacy_asi;

#[path = "builder_policy/legacy_printing.rs"]
mod legacy_printing;

#[path = "builder_policy/language_permission.rs"]
mod language_permission;
