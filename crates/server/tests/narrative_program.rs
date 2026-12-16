#[path = "narrative_program/ability_activation.rs"]
mod ability_activation;
#[path = "narrative_program/combat.rs"]
mod combat;
#[path = "narrative_program/combat_bonus_options.rs"]
mod combat_bonus_options;
#[path = "narrative_program/combat_bound_calls.rs"]
mod combat_bound_calls;
#[path = "narrative_program/combat_bound_continuity.rs"]
mod combat_bound_continuity;
#[path = "narrative_program/combat_bound_reformation.rs"]
mod combat_bound_reformation;
#[path = "narrative_program/combat_bound_service.rs"]
mod combat_bound_service;
#[path = "narrative_program/combat_journeys.rs"]
mod combat_journeys;
#[path = "narrative_program/combat_scene_branches.rs"]
mod combat_scene_branches;
#[path = "narrative_program/combat_scene_vehicles.rs"]
mod combat_scene_vehicles;
#[path = "narrative_program/combat_sidekick.rs"]
mod combat_sidekick;
#[path = "narrative_program/combat_summons.rs"]
mod combat_summons;
#[path = "narrative_program/combat_visibility.rs"]
mod combat_visibility;
#[path = "narrative_program/creature_focus.rs"]
mod creature_focus;
#[path = "narrative_program/creature_movement.rs"]
mod creature_movement;
#[path = "narrative_program/d20_substitution.rs"]
mod d20_substitution;
#[path = "narrative_program/engine.rs"]
mod engine;
#[path = "narrative_program/grapple_contest.rs"]
mod grapple_contest;
#[path = "narrative_program/hit_reactions.rs"]
mod hit_reactions;
#[path = "narrative_program/interactions.rs"]
mod interactions;
#[path = "narrative_program/permissions.rs"]
mod permissions;
#[path = "narrative_program/physical_attack.rs"]
mod physical_attack;
#[path = "narrative_program/playback.rs"]
mod playback;
#[path = "narrative_program/rest_choice.rs"]
mod rest_choice;
#[path = "narrative_program/survivor_advancement.rs"]
mod survivor_advancement;
#[path = "narrative_program/vehicle_control.rs"]
mod vehicle_control;

use axum::{
    Router,
    body::{Body, to_bytes},
    http::{Method, Request, StatusCode, header},
    response::Response,
};
use grimoria_protocol::ReleaseInfo;
use grimoria_server::{application::StatusService, http::router};
use grimoria_storage::{PgPool, migrate};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::ConnectOptions;
use tower::ServiceExt;
use uuid::Uuid;

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn program_is_individual_and_published_revisions_are_immutable(db: PgPool) {
    let fixture = Fixture::new(&db).await;
    let dm = &fixture.dm;
    let a = &fixture.players[0];
    let b = &fixture.players[1];
    let excluded = &fixture.players[2];
    let sync_path = format!("{}/sync", fixture.base);
    let session = call(
        &fixture.app,
        dm,
        Method::POST,
        &format!("{}/sessions", fixture.base),
        Some(json!({})),
    )
    .await;
    assert_eq!(session.status(), StatusCode::OK);
    let before = body(call(&fixture.app, excluded, Method::GET, &sync_path, None).await).await;
    let initial = fixture.program(dm).await;
    let first = fixture
        .save(dm, None, "Lettera al santuario", json!([]))
        .await;
    let send = publish(&initial, &first, &[a, b], "normal");
    let first_id = fixture.publish(dm, send.clone()).await;
    assert_eq!(first_id, fixture.publish(dm, send).await);
    assert_eq!(fixture.program(a).await["current"]["id"], first_id);
    assert_eq!(fixture.program(b).await["current"]["id"], first_id);
    assert!(fixture.program(excluded).await["current"].is_null());
    let naked = fixture
        .api(
            excluded,
            Method::GET,
            &format!("/inventory/{first_id}"),
            None,
        )
        .await;
    assert_eq!(naked.status(), StatusCode::NOT_FOUND);
    let list = fixture
        .api(excluded, Method::GET, "/inventory?q=Lettera", None)
        .await;
    assert_eq!(body(list).await["items"], json!([]));
    let cursor = before["sync"]["cursor"].as_str().unwrap();
    let after = body(
        call(
            &fixture.app,
            excluded,
            Method::GET,
            &format!("{sync_path}?cursor={cursor}"),
            None,
        )
        .await,
    )
    .await;
    assert_eq!(after["sync"]["mode"], "replay");
    assert_eq!(after["sync"]["events"], json!([]));
    assert_eq!(after["sync"]["notifications"], json!([]));

    let revision = fixture
        .save(dm, Some(&first), "Un lume tra le nebbie", json!([]))
        .await;
    assert_eq!(
        fixture.program(a).await["current"]["content"]["title"],
        "Lettera al santuario"
    );
    let next = publish(&fixture.program(dm).await, &revision, &[a], "forced_live");
    let second_id = fixture.publish(dm, next).await;
    assert_eq!(fixture.program(a).await["current"]["id"], second_id);
    assert_eq!(fixture.program(b).await["current"]["id"], first_id);
    assert!(fixture.program(excluded).await["current"].is_null());
    let inventory = body(fixture.api(a, Method::GET, "/inventory", None).await).await;
    assert_eq!(inventory["items"].as_array().unwrap().len(), 2);

    let action = program_action(&fixture.program(dm).await, "end", &[a]);
    let response = fixture
        .api(
            dm,
            Method::PUT,
            &format!("/program/{second_id}"),
            Some(action),
        )
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert!(fixture.program(a).await["current"].is_null());
    assert_eq!(fixture.program(b).await["current"]["id"], first_id);
    assert_eq!(
        fixture
            .api(a, Method::GET, &format!("/inventory/{second_id}"), None)
            .await
            .status(),
        StatusCode::OK
    );
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn private_assets_receipts_and_revocation_follow_current_recipient_scope(db: PgPool) {
    let fixture = Fixture::new(&db).await;
    let dm = &fixture.dm;
    let a = &fixture.players[0];
    let b = &fixture.players[1];
    let excluded = &fixture.players[2];

    let asset = body(call(
        &fixture.app,
        dm,
        Method::POST,
        &format!("{}/assets", fixture.base),
        Some(json!({
            "name":"istruzioni.txt","mediaType":"text/plain","content":"U2VncmV0byBkZWwgc2FudHVhcmlv"
        })),
    ).await).await;
    assert!(asset["id"].is_string());
    let file = format!(
        "{}/assets/{}/content",
        fixture.base,
        asset["id"].as_str().unwrap()
    );
    let first = fixture
        .save(dm, None, "Istruzioni riservate", json!([asset["id"]]))
        .await;
    let id = fixture
        .publish(
            dm,
            publish(&fixture.program(dm).await, &first, &[a, b], "important"),
        )
        .await;

    let a_current = fixture.program(a).await;
    assert!(a_current["current"]["recipients"].is_null());
    assert!(a_current["current"]["receipt"]["deliveredAt"].is_null());
    assert!(a_current["current"]["receipt"]["readAt"].is_null());
    assert_eq!(
        call(&fixture.app, a, Method::GET, &file, None)
            .await
            .status(),
        StatusCode::OK
    );
    assert_eq!(
        call(&fixture.app, excluded, Method::GET, &file, None)
            .await
            .status(),
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        fixture
            .api(excluded, Method::GET, &format!("/inventory/{id}"), None)
            .await
            .status(),
        StatusCode::NOT_FOUND
    );
    let list = body(
        call(
            &fixture.app,
            excluded,
            Method::GET,
            &format!("{}/assets", fixture.base),
            None,
        )
        .await,
    )
    .await;
    assert_eq!(list["assets"], json!([]));

    let receipt_path = format!("/inventory/{id}/receipt");
    let read = json!({"state":"read","pinned":true});
    let mut first_read = None;
    for _ in 0..2 {
        let response = fixture
            .api(a, Method::PUT, &receipt_path, Some(read.clone()))
            .await;
        assert_eq!(response.status(), StatusCode::OK);
        let receipt = body(response).await;
        if let Some(first) = &first_read {
            assert_eq!(first, &receipt);
        } else {
            first_read = Some(receipt);
        }
    }
    let a_read = fixture.program(a).await;
    assert!(a_read["current"]["receipt"]["readAt"].is_string());
    assert!(a_read["current"]["receipt"]["deliveredAt"].is_string());
    assert_eq!(a_read["current"]["receipt"]["pinned"], true);
    assert!(fixture.program(b).await["current"]["receipt"]["readAt"].is_null());

    let revoke = program_action(&fixture.program(dm).await, "revoke", &[a]);
    assert_eq!(
        fixture
            .api(dm, Method::PUT, &format!("/program/{id}"), Some(revoke))
            .await
            .status(),
        StatusCode::OK
    );
    assert!(fixture.program(a).await["current"].is_null());
    let revoked = body(
        fixture
            .api(a, Method::GET, "/inventory?q=Istruzioni", None)
            .await,
    )
    .await;
    assert_eq!(revoked["items"], json!([]));
    assert_eq!(
        call(&fixture.app, a, Method::GET, &file, None)
            .await
            .status(),
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        call(&fixture.app, b, Method::GET, &file, None)
            .await
            .status(),
        StatusCode::OK
    );
    let module = format!("{}/modules/rtdungeon", fixture.base);
    for (enabled, status) in [(false, StatusCode::NOT_FOUND), (true, StatusCode::OK)] {
        assert_eq!(
            call(
                &fixture.app,
                dm,
                Method::PUT,
                &module,
                Some(json!({"enabled":enabled}))
            )
            .await
            .status(),
            StatusCode::OK
        );
        assert_eq!(
            call(&fixture.app, b, Method::GET, &file, None)
                .await
                .status(),
            status
        );
    }
    assert_eq!(
        fixture
            .api(a, Method::PUT, &receipt_path, Some(read))
            .await
            .status(),
        StatusCode::NOT_FOUND
    );

    let character = fixture.character(&db, b, "Nuovo personaggio").await;
    assert_ne!(character, b.character.unwrap());
    assert!(fixture.program(b).await["current"].is_null());
    assert_eq!(
        call(&fixture.app, b, Method::GET, &file, None)
            .await
            .status(),
        StatusCode::NOT_FOUND
    );
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn concurrent_dungeon_masters_get_explicit_draft_and_program_conflicts(db: PgPool) {
    let fixture = Fixture::new(&db).await;
    let dm = &fixture.dm;
    let codm = &fixture.codm;
    let player = &fixture.players[0];
    let first = fixture
        .save(dm, None, "Contenuto iniziale", json!([]))
        .await;
    let dm_view = fixture.program(dm).await;
    let codm_view = fixture.program(codm).await;
    let updated = fixture
        .save(codm, Some(&first), "Revisione del secondo DM", json!([]))
        .await;
    let stale = draft_body(&dm_view, Some(&first), "Aggiornamento obsoleto", json!([]));
    assert_eq!(
        fixture
            .api(dm, Method::POST, "/library", Some(stale))
            .await
            .status(),
        StatusCode::CONFLICT
    );
    let stale_publish = publish(&dm_view, &first, &[player], "silent");
    assert_eq!(
        fixture
            .api(dm, Method::POST, "/program", Some(stale_publish))
            .await
            .status(),
        StatusCode::CONFLICT
    );
    let b_cast = publish(&codm_view, &updated, &[player], "silent");
    let a_cast = publish(&dm_view, &updated, &[player], "silent");
    let (a, b) = tokio::join!(
        fixture.api(dm, Method::POST, "/program", Some(a_cast)),
        fixture.api(codm, Method::POST, "/program", Some(b_cast))
    );
    let mut statuses = [a.status(), b.status()];
    statuses.sort_by_key(|code| code.as_u16());
    assert_eq!(statuses, [StatusCode::OK, StatusCode::CONFLICT]);
    assert_eq!(
        body(fixture.api(player, Method::GET, "/inventory", None).await).await["items"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn replacing_a_forced_program_keeps_that_player_in_live_until_end(db: PgPool) {
    let fixture = Fixture::new(&db).await;
    let dm = &fixture.dm;
    let a = &fixture.players[0];
    let b = &fixture.players[1];
    let first = fixture
        .save(dm, None, "Invito del borgomastro", json!([]))
        .await;
    let forced = fixture
        .publish(
            dm,
            publish(&fixture.program(dm).await, &first, &[a], "forced_live"),
        )
        .await;
    let second = fixture
        .save(dm, None, "Mappa del sentiero", json!([]))
        .await;
    let normal = fixture
        .publish(
            dm,
            publish(&fixture.program(dm).await, &second, &[a, b], "normal"),
        )
        .await;
    assert_eq!(
        fixture.program(a).await["current"]["notice"]["mode"],
        "forced_live"
    );
    assert_eq!(
        fixture.program(b).await["current"]["notice"]["mode"],
        "normal"
    );
    let notices = body(fixture.api(a, Method::GET, "/notices", None).await).await;
    assert!(
        notices["items"]
            .as_array()
            .unwrap()
            .iter()
            .all(|item| item["targetId"] != forced)
    );
    assert!(
        notices["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item["targetId"] == normal && item["mode"] == "forced_live")
    );
    let end = program_action(&fixture.program(dm).await, "end", &[a]);
    assert_eq!(
        fixture
            .api(dm, Method::PUT, &format!("/program/{normal}"), Some(end))
            .await
            .status(),
        StatusCode::OK
    );
    assert!(fixture.program(a).await["current"].is_null());
    assert_eq!(fixture.program(b).await["current"]["id"], normal);
    let notices = body(fixture.api(a, Method::GET, "/notices", None).await).await;
    assert!(
        notices["items"]
            .as_array()
            .unwrap()
            .iter()
            .all(|item| item["mode"] != "forced_live")
    );
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn whole_group_targets_todays_characters_and_explicit_account_delivery_can_follow_the_player(
    db: PgPool,
) {
    let fixture = Fixture::new(&db).await;
    let dm = &fixture.dm;
    let a = &fixture.players[0];
    let b = &fixture.players[1];
    let all = fixture
        .save(dm, None, "Messaggio della compagnia", json!([]))
        .await;
    let mut group = publish(&fixture.program(dm).await, &all, &[], "silent");
    group["all"] = json!(true);
    let id = fixture.publish(dm, group).await;
    for player in &fixture.players {
        assert_eq!(fixture.program(player).await["current"]["id"], id);
    }

    let mut direct = publish(&fixture.program(dm).await, &all, &[a], "normal");
    direct["recipients"][0]["characterId"] = Value::Null;
    direct["source"] = json!("published");
    let account_publication = fixture.publish(dm, direct).await;
    fixture.character(&db, a, "Viandante successivo").await;
    fixture.character(&db, b, "Altra viandante").await;
    assert_eq!(
        fixture.program(a).await["current"]["id"],
        account_publication
    );
    assert!(fixture.program(b).await["current"].is_null());
    let inventory = body(
        fixture
            .api(a, Method::GET, "/inventory?limit=1&unread=true", None)
            .await,
    )
    .await;
    assert_eq!(inventory["items"][0]["id"], account_publication);
    assert!(inventory["nextCursor"].is_null());
    assert_eq!(
        fixture
            .api(a, Method::GET, &format!("/inventory/{id}"), None)
            .await
            .status(),
        StatusCode::NOT_FOUND
    );
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn references_keep_compendium_and_publication_permissions_independent(db: PgPool) {
    let fixture = Fixture::new(&db).await;
    let dm = &fixture.dm;
    let a = &fixture.players[0];
    let b = &fixture.players[1];
    let release = catalog_fixture(&db, fixture.campaign).await;
    let source = fixture
        .save(dm, None, "Matrice del Sigillo", json!([]))
        .await;
    let source_id = fixture
        .publish(
            dm,
            publish(&fixture.program(dm).await, &source, &[a], "silent"),
        )
        .await;

    let overview = fixture.program(dm).await;
    let mut request = draft_body(&overview, None, "Istruzioni del Cartografo", json!([]));
    request["content"]["references"] = json!([
        {"type":"publication","publicationId":source_id},
        {"type":"compendium","entryId":"codex:shared","releaseId":release,"revision":1},
        {"type":"compendium","entryId":"codex:hidden","releaseId":release,"revision":1}
    ]);
    let saved = fixture
        .api(dm, Method::POST, "/library", Some(request))
        .await;
    let status = saved.status();
    let draft = body(saved).await;
    assert_eq!(status, StatusCode::OK, "{draft}");
    let shared_id = fixture
        .publish(dm, publish(&overview, &draft, &[a, b], "normal"))
        .await;
    let a_program = fixture.program(a).await;
    assert_eq!(
        a_program["current"]["content"]["references"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    assert!(a_program.to_string().contains(&source_id));
    assert!(!a_program.to_string().contains("codex:hidden"));
    let b_program = fixture.program(b).await;
    assert_eq!(
        b_program["current"]["content"]["references"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert!(!b_program.to_string().contains(&source_id));
    assert!(!b_program.to_string().contains("Matrice del Sigillo"));

    for (action, references, source_status) in [
        ("hide", 1, StatusCode::NOT_FOUND),
        ("show", 2, StatusCode::OK),
        ("revoke", 1, StatusCode::NOT_FOUND),
    ] {
        let update = program_action(&fixture.program(dm).await, action, &[a]);
        assert_eq!(
            fixture
                .api(
                    dm,
                    Method::PUT,
                    &format!("/program/{source_id}"),
                    Some(update)
                )
                .await
                .status(),
            StatusCode::OK
        );
        assert_eq!(
            fixture
                .api(a, Method::GET, &format!("/inventory/{source_id}"), None)
                .await
                .status(),
            source_status
        );
        let program = fixture.program(a).await;
        assert_eq!(program["current"]["id"], shared_id);
        assert_eq!(
            program["current"]["content"]["references"]
                .as_array()
                .unwrap()
                .len(),
            references
        );
    }
}

async fn catalog_fixture(db: &PgPool, campaign: Uuid) -> Uuid {
    let pack = Uuid::new_v4();
    let release = Uuid::new_v4();
    sqlx::query("INSERT INTO grimoria.catalog_packs (id,pack_id) VALUES ($1,'synthetic-codex')")
        .bind(pack)
        .execute(db)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO grimoria.catalog_releases (id,pack_key,pack_id,version,name,manifest,digest)
         VALUES ($1,$2,'synthetic-codex','1.0.0','Codice sintetico','{}',repeat('0',64))",
    )
    .bind(release)
    .bind(pack)
    .execute(db)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO grimoria.catalog_sources (release_id,source_id,name,edition,family)
         VALUES ($1,'codex','Codice sintetico','2024','phb')",
    )
    .bind(release)
    .execute(db)
    .await
    .unwrap();
    for (entry, visibility, title) in [
        ("codex:shared", "public", "Simboli raccontati"),
        ("codex:hidden", "dm", "Libro nascosto"),
    ] {
        sqlx::query(
            "INSERT INTO grimoria.catalog_revisions (pack_key,entry_id,revision,fingerprint)
             VALUES ($1,$2,1,'synthetic')",
        )
        .bind(pack)
        .bind(entry)
        .execute(db)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO grimoria.catalog_entries
                 (release_id,pack_key,entry_id,source_id,kind,revision,fingerprint,visibility,entry)
             VALUES ($1,$2,$3,'codex','condition',1,'synthetic',$4,'{}')",
        )
        .bind(release)
        .bind(pack)
        .bind(entry)
        .bind(visibility)
        .execute(db)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO grimoria.catalog_translations(release_id,entry_id,language,name,description,aliases)
             VALUES ($1,$2,'it',$3,'Descrizione sintetica','{}')",
        )
        .bind(release).bind(entry).bind(title).execute(db).await.unwrap();
    }
    sqlx::query(
        "INSERT INTO grimoria.campaign_catalog_locks(campaign_id,ruleset) VALUES ($1,'2024')",
    )
    .bind(campaign)
    .execute(db)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO grimoria.campaign_catalog_packs(campaign_id,pack_id,release_id)
         VALUES ($1,'synthetic-codex',$2)",
    )
    .bind(campaign)
    .bind(release)
    .execute(db)
    .await
    .unwrap();
    release
}

struct Member {
    id: Uuid,
    cookie: String,
    character: Option<Uuid>,
}

struct Fixture {
    _web: tempfile::TempDir,
    app: Router,
    base: String,
    campaign: Uuid,
    dm: Member,
    codm: Member,
    players: [Member; 3],
}

impl Fixture {
    async fn new(db: &PgPool) -> Self {
        migrate(db.connect_options().to_url_lossy().as_str())
            .await
            .unwrap();
        let dm = account(db, "narrative-dm").await;
        let codm = account(db, "narrative-codm").await;
        let mut players = [
            account(db, "narrative-player-a").await,
            account(db, "narrative-player-b").await,
            account(db, "narrative-player-c").await,
        ];
        let web = tempfile::tempdir().unwrap();
        let app = router(
            StatusService::new(ReleaseInfo {
                version: "0.5.3-test".into(),
                revision: "synthetic".into(),
            }),
            db.clone(),
            web.path(),
        );
        let created = body(
            call(
                &app,
                &dm,
                Method::POST,
                "/api/v1/campaigns",
                Some(json!({"name":"La Strada di Mirra"})),
            )
            .await,
        )
        .await;
        let campaign = Uuid::parse_str(created["id"].as_str().unwrap()).unwrap();
        for (member, role) in
            std::iter::once((&codm, "dm")).chain(players.iter().map(|p| (p, "player")))
        {
            sqlx::query("INSERT INTO grimoria.memberships (campaign_id, account_id, role) VALUES ($1, $2, $3)")
                .bind(campaign).bind(member.id).bind(role).execute(db).await.unwrap();
        }
        let base = format!("/api/v1/campaigns/{campaign}");
        for (index, player) in players.iter_mut().enumerate() {
            player.character = Some(
                insert_character(db, campaign, player.id, &format!("Viandante {index}")).await,
            );
        }
        Self {
            _web: web,
            app,
            base,
            campaign,
            dm,
            codm,
            players,
        }
    }

    async fn character(&self, db: &PgPool, member: &Member, name: &str) -> Uuid {
        sqlx::query("UPDATE grimoria.characters SET status = 'archived' WHERE campaign_id = $1 AND account_id = $2")
            .bind(self.campaign).bind(member.id).execute(db).await.unwrap();
        insert_character(db, self.campaign, member.id, name).await
    }

    async fn api(
        &self,
        member: &Member,
        method: Method,
        path: &str,
        data: Option<Value>,
    ) -> Response {
        call(
            &self.app,
            member,
            method,
            &format!("{}/narrative{path}", self.base),
            data,
        )
        .await
    }

    async fn program(&self, member: &Member) -> Value {
        let response = self.api(member, Method::GET, "/program", None).await;
        assert_eq!(response.status(), StatusCode::OK);
        body(response).await
    }

    async fn save(
        &self,
        dm: &Member,
        previous: Option<&Value>,
        title: &str,
        assets: Value,
    ) -> Value {
        let data = draft_body(&self.program(dm).await, previous, title, assets);
        let response = self.api(dm, Method::POST, "/library", Some(data)).await;
        let status = response.status();
        let doc = body(response).await;
        assert_eq!(status, StatusCode::OK, "{doc}");
        doc
    }

    async fn publish(&self, dm: &Member, data: Value) -> String {
        let response = self.api(dm, Method::POST, "/program", Some(data)).await;
        let status = response.status();
        let publication = body(response).await;
        assert_eq!(status, StatusCode::OK, "{publication}");
        publication["id"].as_str().unwrap().into()
    }
}

fn draft_body(overview: &Value, previous: Option<&Value>, title: &str, assets: Value) -> Value {
    json!({
        "protocolVersion":1,"commandId":Uuid::new_v4(),
        "expectedMembershipEpoch":overview["membershipEpoch"],
        "documentId":previous.map(|item| &item["id"]),
        "expectedRevision":previous.map(|item| &item["revision"]),
        "content":{"kind":"markdown","title":title,"markdown":"Quando la luna sarà alta, raggiungi il vecchio santuario.","assetIds":assets}
    })
}

fn publish(overview: &Value, document: &Value, recipients: &[&Member], mode: &str) -> Value {
    json!({
        "protocolVersion":1,"commandId":Uuid::new_v4(),
        "expectedMembershipEpoch":overview["membershipEpoch"],
        "expectedProgramRevision":overview["programRevision"],
        "documentId":document["id"],"revision":document["revision"],"source":"draft",
        "all": false,"recipients":audience(recipients),"notice":{"mode":mode}
    })
}

fn program_action(overview: &Value, action: &str, recipients: &[&Member]) -> Value {
    json!({
        "protocolVersion":1,"commandId":Uuid::new_v4(),
        "expectedMembershipEpoch":overview["membershipEpoch"],
        "expectedProgramRevision":overview["programRevision"],
        "action":action,"recipients":audience(recipients)
    })
}

fn audience(recipients: &[&Member]) -> Vec<Value> {
    recipients
        .iter()
        .map(|member| json!({"accountId":member.id,"characterId":member.character}))
        .collect()
}

async fn insert_character(db: &PgPool, campaign: Uuid, account: Uuid, name: &str) -> Uuid {
    let id = Uuid::new_v4();
    sqlx::query("INSERT INTO grimoria.characters (id,campaign_id,account_id,name,status) VALUES ($1,$2,$3,$4,'active')")
        .bind(id).bind(campaign).bind(account).bind(name).execute(db).await.unwrap();
    id
}

async fn account(db: &PgPool, username: &str) -> Member {
    let id = Uuid::new_v4();
    let token = format!("{}{}", id.simple(), Uuid::new_v4().simple());
    sqlx::query("INSERT INTO grimoria.accounts (id, username, name, role, password_hash) VALUES ($1, $2, $2, 'member', 'test-only')")
        .bind(id).bind(username).execute(db).await.unwrap();
    sqlx::query("INSERT INTO grimoria.sessions (token_hash, account_id, expires_at) VALUES ($1, $2, now() + interval '1 hour')")
        .bind(Sha256::digest(token.as_bytes()).to_vec()).bind(id).execute(db).await.unwrap();
    Member {
        id,
        cookie: format!("__Host-grimoria_session={token}"),
        character: None,
    }
}

async fn call(
    app: &Router,
    actor: &Member,
    method: Method,
    path: &str,
    data: Option<Value>,
) -> Response {
    app.clone()
        .oneshot(
            Request::builder()
                .method(method)
                .uri(path)
                .header(header::HOST, "grimoria.test")
                .header(header::ORIGIN, "https://grimoria.test")
                .header(header::COOKIE, &actor.cookie)
                .header(header::CONTENT_TYPE, "application/json")
                .body(data.map_or_else(Body::empty, |json| Body::from(json.to_string())))
                .unwrap(),
        )
        .await
        .unwrap()
}

async fn body(response: Response) -> Value {
    let bytes = to_bytes(response.into_body(), 512 * 1024).await.unwrap();
    serde_json::from_slice(&bytes).unwrap()
}
