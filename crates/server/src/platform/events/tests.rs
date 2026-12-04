use std::time::Duration;

use sqlx::{ConnectOptions, PgPool};
use uuid::Uuid;

use super::{audit, audit::read_audit, changed, command_in, invalidate_for, sync};
use crate::platform::events::CommandEnvelope;

struct Fixture {
    campaign: Uuid,
    session: Uuid,
    dm: Uuid,
    co_dm: Uuid,
    player: Uuid,
    other: Uuid,
}

async fn setup(db: &PgPool) -> Fixture {
    let url = db.connect_options().to_url_lossy();
    grimoria_storage::migrate(url.as_str()).await.unwrap();
    let fixture = Fixture {
        campaign: Uuid::new_v4(),
        session: Uuid::new_v4(),
        dm: Uuid::new_v4(),
        co_dm: Uuid::new_v4(),
        player: Uuid::new_v4(),
        other: Uuid::new_v4(),
    };
    for (account, username, name) in [
        (fixture.dm, "synthetic-dm", "Ada Sintetica"),
        (fixture.co_dm, "synthetic-co-dm", "Lia Sintetica"),
        (fixture.player, "synthetic-player", "Personaggio A"),
        (fixture.other, "synthetic-other", "Personaggio B"),
    ] {
        sqlx::query("INSERT INTO grimoria.accounts (id, username, name, password_hash, role) VALUES ($1, $2, $3, 'unused', 'member')")
            .bind(account)
            .bind(username)
            .bind(name)
            .execute(db)
            .await
            .unwrap();
    }
    sqlx::query(
        "INSERT INTO grimoria.campaigns (id, name, owner_id) VALUES ($1, 'Synthetic campaign', $2)",
    )
    .bind(fixture.campaign)
    .bind(fixture.dm)
    .execute(db)
    .await
    .unwrap();
    for (account, role) in [
        (fixture.dm, "dm"),
        (fixture.co_dm, "dm"),
        (fixture.player, "player"),
        (fixture.other, "player"),
    ] {
        sqlx::query(
            "INSERT INTO grimoria.memberships (campaign_id, account_id, role) VALUES ($1, $2, $3)",
        )
        .bind(fixture.campaign)
        .bind(account)
        .bind(role)
        .execute(db)
        .await
        .unwrap();
    }
    sqlx::query(
        "INSERT INTO grimoria.game_sessions (id, campaign_id, started_by) VALUES ($1, $2, $3)",
    )
    .bind(fixture.session)
    .bind(fixture.campaign)
    .bind(fixture.dm)
    .execute(db)
    .await
    .unwrap();
    let mut tx = db.begin().await.unwrap();
    changed(&mut tx, fixture.campaign, "session.started")
        .await
        .unwrap();
    tx.commit().await.unwrap();
    fixture
}

fn envelope(recipient: Uuid, revision: Option<Uuid>, message: &str) -> CommandEnvelope {
    serde_json::from_value(serde_json::json!({
        "protocolVersion": 1,
        "commandId": Uuid::new_v4(),
        "type": "notification.send",
        "expectedRevision": revision,
        "payload": {"recipientId": recipient, "message": message}
    }))
    .unwrap()
}

async fn submit(db: &PgPool, fixture: &Fixture, command: CommandEnvelope) -> super::CommandResult {
    let mut tx = db.begin().await.unwrap();
    let result = command_in(
        &mut tx,
        fixture.campaign,
        fixture.session,
        fixture.dm,
        command,
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    result
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn outbox_wake_uses_the_committed_recipient_scope(db: PgPool) {
    use sqlx::postgres::PgListener;

    let fixture = setup(&db).await;
    let mut listener = PgListener::connect_with(&db).await.unwrap();
    listener.listen(super::WAKE_CHANNEL).await.unwrap();

    let mut rolled_back = db.begin().await.unwrap();
    super::changed_for(
        &mut rolled_back,
        fixture.campaign,
        fixture.other,
        "private.changed",
    )
    .await
    .unwrap();
    rolled_back.rollback().await.unwrap();

    let mut tx = db.begin().await.unwrap();
    for _ in 0..2 {
        super::changed_for(&mut tx, fixture.campaign, fixture.player, "private.changed")
            .await
            .unwrap();
    }
    tx.commit().await.unwrap();
    // Only the committed recipient is signalled, once per transaction even
    // when several invalidations for that recipient were written.
    let wake = tokio::time::timeout(Duration::from_secs(2), listener.recv())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        wake.payload(),
        format!("{}:{}", fixture.campaign, fixture.player)
    );

    let mut tx = db.begin().await.unwrap();
    changed(&mut tx, fixture.campaign, "public.changed")
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let wake = tokio::time::timeout(Duration::from_secs(2), listener.recv())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(wake.payload(), format!("{}:", fixture.campaign));
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn concurrent_commands_have_stable_results_and_private_delivery(db: PgPool) {
    let fixture = setup(&db).await;
    let base = sync(
        &db,
        fixture.campaign,
        Some(fixture.session),
        fixture.player,
        None,
    )
    .await
    .unwrap()
    .cursor;
    let other_base = sync(
        &db,
        fixture.campaign,
        Some(fixture.session),
        fixture.other,
        None,
    )
    .await
    .unwrap()
    .cursor;
    assert!(base.is_some());

    let first = envelope(fixture.player, None, "Messaggio sintetico riservato A");
    let second = envelope(fixture.player, None, "Messaggio sintetico riservato B");
    let (a, b) = tokio::join!(
        submit(&db, &fixture, first.clone()),
        submit(&db, &fixture, second.clone())
    );
    assert_ne!(a.status, b.status);
    assert_eq!(a.revision, b.revision);
    assert!(a.revision.is_some());
    assert_eq!(submit(&db, &fixture, first.clone()).await, a);
    assert_eq!(submit(&db, &fixture, second.clone()).await, b);

    let recipient = sync(
        &db,
        fixture.campaign,
        Some(fixture.session),
        fixture.player,
        base,
    )
    .await
    .unwrap();
    assert_eq!(recipient.mode, "replay");
    assert_eq!(recipient.events.len(), 1);
    assert_eq!(recipient.events[0].kind, "notifications.changed");
    assert_eq!(recipient.notifications.len(), 1);
    assert_eq!(
        Some(recipient.notifications[0].id),
        a.notification_id.or(b.notification_id)
    );

    let other = sync(
        &db,
        fixture.campaign,
        Some(fixture.session),
        fixture.other,
        other_base,
    )
    .await
    .unwrap();
    assert_eq!(other.mode, "replay");
    assert_eq!(other.cursor, other_base);
    assert!(other.notifications.is_empty());
    assert!(other.events.is_empty());

    let third = envelope(fixture.player, a.revision, "Secondo messaggio sintetico");
    let mut tx = db.begin().await.unwrap();
    let co_dm_result = command_in(
        &mut tx,
        fixture.campaign,
        fixture.session,
        fixture.co_dm,
        third,
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(co_dm_result.status, "applied");
    let synchronization = sync(
        &db,
        fixture.campaign,
        Some(fixture.session),
        fixture.player,
        recipient.cursor,
    )
    .await
    .unwrap();
    let senders: Vec<_> = synchronization
        .notifications
        .iter()
        .map(|message| message.sender_name.as_str())
        .collect();
    assert_eq!(senders, ["Ada Sintetica", "Lia Sintetica"]);
    assert_eq!(submit(&db, &fixture, first).await, a);
    assert_eq!(submit(&db, &fixture, second).await, b);
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn sync_keeps_commit_order_and_drops_rolled_back_events(db: PgPool) {
    let fixture = setup(&db).await;
    let read = || {
        sync(
            &db,
            fixture.campaign,
            Some(fixture.session),
            fixture.player,
            None,
        )
    };
    let baseline = read().await.unwrap().cursor;
    let mut first = db.begin().await.unwrap();
    changed(&mut first, fixture.campaign, "first.changed")
        .await
        .unwrap();
    let mut second = db.begin().await.unwrap();
    {
        let waiting = changed(&mut second, fixture.campaign, "second.changed");
        tokio::pin!(waiting);
        assert!(
            tokio::time::timeout(Duration::from_millis(100), &mut waiting)
                .await
                .is_err()
        );
        assert_eq!(read().await.unwrap().cursor, baseline);
        first.commit().await.unwrap();
        waiting.await.unwrap();
    }

    let middle = sync(
        &db,
        fixture.campaign,
        Some(fixture.session),
        fixture.player,
        baseline,
    )
    .await
    .unwrap();
    assert_eq!(middle.events.len(), 1);
    assert_eq!(middle.events[0].kind, "first.changed");
    second.commit().await.unwrap();
    let mut aborted = db.begin().await.unwrap();
    changed(&mut aborted, fixture.campaign, "rolled_back")
        .await
        .unwrap();
    aborted.rollback().await.unwrap();
    let later = sync(
        &db,
        fixture.campaign,
        Some(fixture.session),
        fixture.player,
        middle.cursor,
    )
    .await
    .unwrap();
    assert_eq!(later.events.len(), 1);
    assert_eq!(later.events[0].kind, "second.changed");
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn projection_snapshot_and_audit_follow_current_authority(db: PgPool) {
    let fixture = setup(&db).await;
    let read = |account, cursor| {
        sync(
            &db,
            fixture.campaign,
            Some(fixture.session),
            account,
            cursor,
        )
    };
    let player_base = read(fixture.player, None).await.unwrap().cursor;
    let other_base = read(fixture.other, None).await.unwrap().cursor;
    let mut tx = db.begin().await.unwrap();
    invalidate_for(&mut tx, fixture.campaign, fixture.player)
        .await
        .unwrap();
    audit(
        &mut tx,
        fixture.dm,
        Some(fixture.campaign),
        "character.name.reveal",
        fixture.player,
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let player = read(fixture.player, player_base).await.unwrap();
    assert_eq!(player.mode, "snapshot");
    assert!(player.events.is_empty());
    assert_eq!(
        read(fixture.other, other_base).await.unwrap().cursor,
        other_base
    );
    assert_eq!(
        read(fixture.other, other_base).await.unwrap().mode,
        "replay"
    );

    let entries = read_audit(&db, fixture.dm, Some(fixture.campaign), None)
        .await
        .unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].action, "character.name.reveal");
    assert!(
        read_audit(&db, fixture.player, Some(fixture.campaign), None)
            .await
            .is_err()
    );
    assert!(read_audit(&db, fixture.dm, None, None).await.is_err());

    let sent = submit(
        &db,
        &fixture,
        envelope(fixture.player, None, "Messaggio della vecchia adesione"),
    )
    .await;
    assert_eq!(sent.status, "applied");
    let mut tx = db.begin().await.unwrap();
    sqlx::query("UPDATE grimoria.memberships SET revoked_at = clock_timestamp() WHERE campaign_id = $1 AND account_id = $2")
        .bind(fixture.campaign).bind(fixture.player).execute(&mut *tx).await.unwrap();
    audit(
        &mut tx,
        fixture.dm,
        Some(fixture.campaign),
        "membership.revoked",
        fixture.player,
    )
    .await
    .unwrap();
    invalidate_for(&mut tx, fixture.campaign, fixture.player)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert!(read(fixture.player, player.cursor).await.is_err());
    assert_eq!(
        read_audit(&db, fixture.dm, Some(fixture.campaign), None)
            .await
            .unwrap()[0]
            .action,
        "membership.revoked"
    );
    let mut tx = db.begin().await.unwrap();
    sqlx::query("UPDATE grimoria.memberships SET revoked_at = NULL, joined_at = clock_timestamp() WHERE campaign_id = $1 AND account_id = $2")
        .bind(fixture.campaign).bind(fixture.player).execute(&mut *tx).await.unwrap();
    invalidate_for(&mut tx, fixture.campaign, fixture.player)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let restored = read(fixture.player, player.cursor).await.unwrap();
    assert_eq!(restored.mode, "snapshot");
    assert!(restored.notifications.is_empty());
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn expired_cursor_uses_snapshot_and_private_bursts_leave_other_cursors_unchanged(db: PgPool) {
    let fixture = setup(&db).await;
    let read = |account, cursor| {
        sync(
            &db,
            fixture.campaign,
            Some(fixture.session),
            account,
            cursor,
        )
    };
    let baseline = read(fixture.other, None).await.unwrap().cursor;
    let mut tx = db.begin().await.unwrap();
    for _ in 0..129 {
        super::outbox::notification_changed(&mut tx, fixture.campaign, fixture.player)
            .await
            .unwrap();
    }
    tx.commit().await.unwrap();
    let unaffected = read(fixture.other, baseline).await.unwrap();
    assert_eq!(unaffected.mode, "replay");
    assert_eq!(unaffected.cursor, baseline);
    assert!(unaffected.events.is_empty());
    let overflow = read(fixture.player, baseline).await.unwrap();
    assert_eq!(overflow.mode, "snapshot");
    assert_ne!(overflow.cursor, baseline);

    let mut tx = db.begin().await.unwrap();
    sqlx::query("UPDATE grimoria.memberships SET joined_at = now() - interval '3 days' WHERE campaign_id = $1")
        .bind(fixture.campaign).execute(&mut *tx).await.unwrap();
    sqlx::query("UPDATE grimoria.outbox_events SET created_at = now() - interval '2 days' WHERE cursor = $1")
        .bind(baseline).execute(&mut *tx).await.unwrap();
    changed(&mut tx, fixture.campaign, "settings.changed")
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let expired = read(fixture.other, baseline).await.unwrap();
    assert_eq!(expired.mode, "snapshot");
    assert_ne!(expired.cursor, baseline);
    assert!(expired.events.is_empty());
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn http_uses_current_access_for_command_retry_and_notification_dismiss(db: PgPool) {
    use axum::{
        body::{Body, to_bytes},
        http::{Method, Request, StatusCode, header},
    };
    use grimoria_protocol::ReleaseInfo;
    use serde_json::{Value, json};
    use sha2::{Digest, Sha256};
    use tower::ServiceExt;

    let fixture = setup(&db).await;
    let dm_token = "d1".repeat(32);
    let player_token = "a2".repeat(32);
    let other_token = "b3".repeat(32);
    for (account, token) in [
        (fixture.dm, &dm_token),
        (fixture.player, &player_token),
        (fixture.other, &other_token),
    ] {
        sqlx::query("INSERT INTO grimoria.sessions (token_hash, account_id, expires_at) VALUES ($1, $2, now() + interval '1 hour')")
            .bind(Sha256::digest(token.as_bytes()).as_slice())
            .bind(account)
            .execute(&db)
            .await
            .unwrap();
    }
    let web = tempfile::tempdir().unwrap();
    let app = crate::http::router(
        crate::application::StatusService::new(ReleaseInfo {
            version: "0.2.0".into(),
            revision: "test".into(),
        }),
        db.clone(),
        web.path(),
    );
    let session_path = format!(
        "/api/v1/campaigns/{}/sessions/{}",
        fixture.campaign, fixture.session
    );
    let request = |method: Method, path: String, token: &str, body: Value| {
        let cookie = format!("__Host-grimoria_session={token}; grimoria_session={token}");
        app.clone().oneshot(
            Request::builder()
                .method(method)
                .uri(format!("{session_path}{path}"))
                .header(header::COOKIE, cookie)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(body.to_string()))
                .unwrap(),
        )
    };
    let body = json!({
        "protocolVersion": 1,
        "commandId": Uuid::new_v4(),
        "type": "notification.send",
        "expectedRevision": null,
        "payload": {"recipientId": fixture.player, "message": "Messaggio HTTP sintetico"}
    });
    let (a, b) = tokio::join!(
        request(Method::POST, "/commands".into(), &dm_token, body.clone()),
        request(Method::POST, "/commands".into(), &dm_token, body.clone()),
    );
    let a = a.unwrap();
    let b = b.unwrap();
    assert_eq!(a.status(), StatusCode::OK);
    assert_eq!(b.status(), StatusCode::OK);
    let a = to_bytes(a.into_body(), 4096).await.unwrap();
    let b = to_bytes(b.into_body(), 4096).await.unwrap();
    assert_eq!(a, b);
    let result: Value = serde_json::from_slice(&a).unwrap();
    let id = result["notificationId"].as_str().unwrap();
    let path = format!("/notifications/{id}/dismiss");
    let mut altered = body.clone();
    altered["payload"]["message"] = json!("Un messaggio diverso");
    let reused_id = request(Method::POST, "/commands".into(), &dm_token, altered)
        .await
        .unwrap();
    assert_eq!(reused_id.status(), StatusCode::CONFLICT);

    let list = request(
        Method::GET,
        "/notifications".into(),
        &player_token,
        Value::Null,
    )
    .await
    .unwrap();
    let list: Value =
        serde_json::from_slice(&to_bytes(list.into_body(), 4096).await.unwrap()).unwrap();
    assert_eq!(list["notifications"].as_array().unwrap().len(), 1);
    assert_eq!(list["notifications"][0]["senderName"], "Ada Sintetica");
    let rejected = request(Method::POST, path.clone(), &other_token, json!({}))
        .await
        .unwrap();
    assert_eq!(rejected.status(), StatusCode::NOT_FOUND);
    for _ in 0..2 {
        let dismissed = request(Method::POST, path.clone(), &player_token, json!({}))
            .await
            .unwrap();
        assert_eq!(dismissed.status(), StatusCode::NO_CONTENT);
    }
    let list = request(
        Method::GET,
        "/notifications".into(),
        &player_token,
        Value::Null,
    )
    .await
    .unwrap();
    let list: Value =
        serde_json::from_slice(&to_bytes(list.into_body(), 4096).await.unwrap()).unwrap();
    assert_eq!(list, json!({"notifications": []}));

    sqlx::query("DELETE FROM grimoria.sessions WHERE account_id = $1")
        .bind(fixture.dm)
        .execute(&db)
        .await
        .unwrap();
    let revoked = request(Method::POST, "/commands".into(), &dm_token, body)
        .await
        .unwrap();
    assert_eq!(revoked.status(), StatusCode::UNAUTHORIZED);
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn instance_invalidation_cannot_block_a_campaign_writer_already_holding_the_campaign_lock(
    db: PgPool,
) {
    let fixture = setup(&db).await;
    let mut campaign_write = db.begin().await.unwrap();
    sqlx::query("SELECT id FROM grimoria.campaigns WHERE id = $1 FOR UPDATE")
        .bind(fixture.campaign)
        .execute(&mut *campaign_write)
        .await
        .unwrap();
    let mut instance_write = db.begin().await.unwrap();
    {
        let pending = super::invalidate(&mut instance_write, fixture.campaign);
        tokio::pin!(pending);
        assert!(
            tokio::time::timeout(Duration::from_millis(100), &mut pending)
                .await
                .is_err()
        );
        tokio::time::timeout(
            Duration::from_millis(300),
            changed(&mut campaign_write, fixture.campaign, "settings.changed"),
        )
        .await
        .expect("instance writer must wait for campaign lock before acquiring the clock")
        .unwrap();
        campaign_write.commit().await.unwrap();
        pending.await.unwrap();
    }
    instance_write.commit().await.unwrap();
}
