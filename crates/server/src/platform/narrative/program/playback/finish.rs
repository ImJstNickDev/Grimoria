use std::time::Duration;

use sqlx::PgPool;
use uuid::Uuid;

use super::{
    PROGRAM_CHANGED, Result, Status, Tx, changed, locked, narrative_notices, now, record, save,
    targets,
};

pub async fn work_playback(pool: PgPool) {
    let mut tick = tokio::time::interval(Duration::from_millis(500));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut count = 0;
    loop {
        tick.tick().await;
        if let Err(error) = finish_due(&pool).await {
            eprintln!("Live completion worker failed ({})", error.code);
        }
        count += 1;
        if count == 120 {
            count = 0;
            if let Err(error) = super::devices::prune(&pool).await {
                eprintln!("Live report cleanup failed ({})", error.code);
            }
        }
    }
}

async fn finish_due(pool: &PgPool) -> Result<()> {
    let due: Vec<(Uuid, Uuid, Uuid)> = sqlx::query_as(
        "SELECT campaign_id,publication_id,id FROM grimoria.narrative_playbacks
         WHERE status='playing' AND anchor_server_ms + duration_ms - position_ms <=
              (SELECT floor(extract(epoch FROM clock_timestamp()) * 1000)::bigint)
         ORDER BY anchor_server_ms + duration_ms - position_ms LIMIT 32",
    )
    .fetch_all(pool)
    .await?;
    for (campaign, publication, instance) in due {
        finish_instance(pool, campaign, publication, instance).await?;
    }
    Ok(())
}

async fn finish_instance(
    pool: &PgPool,
    campaign: Uuid,
    publication: Uuid,
    instance: Uuid,
) -> Result<()> {
    let mut tx = pool.begin().await?;
    // Keep the lock order shared by Program commands and campaign membership changes.
    let lease: Option<Uuid> =
        sqlx::query_scalar("SELECT id FROM grimoria.campaigns WHERE id=$1 FOR SHARE")
            .bind(campaign)
            .fetch_optional(&mut *tx)
            .await?;
    if lease.is_none() {
        return Ok(());
    }
    let current_revision: i64 = sqlx::query_scalar(
        "SELECT revision FROM grimoria.narrative_program_revisions WHERE campaign_id=$1 FOR UPDATE",
    )
    .bind(campaign)
    .fetch_one(&mut *tx)
    .await?;
    let mut playback = locked(&mut tx, campaign, publication, instance).await?;
    if !playback.due(now(&mut tx).await?) {
        return Ok(());
    }
    let accounts: Vec<_> = targets(&mut tx, instance).await?.into_iter().collect();
    playback.status = Status::Ended;
    playback.revision += 1;
    playback.anchor_server_ms = None;
    playback.position_ms = playback.duration_ms;
    if !accounts.is_empty() {
        playback.program_revision =
            super::advance_program(&mut tx, campaign, current_revision).await?;
    }
    save(&mut tx, &playback).await?;
    sqlx::query("UPDATE grimoria.narrative_playbacks SET completion='finished' WHERE id=$1")
        .bind(instance)
        .execute(&mut *tx)
        .await?;
    release(
        &mut tx,
        campaign,
        publication,
        instance,
        playback.hold,
        &accounts,
    )
    .await?;
    if !accounts.is_empty() {
        record(
            &mut tx,
            campaign,
            publication,
            None,
            None,
            "narrative.playback.finished",
            &playback,
            &accounts,
        )
        .await?;
        changed(&mut tx, campaign, &accounts, PROGRAM_CHANGED).await?;
    }
    tx.commit().await?;
    Ok(())
}

pub(super) async fn release(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    publication: Uuid,
    instance: Uuid,
    hold: bool,
    accounts: &[Uuid],
) -> Result<()> {
    if !hold {
        sqlx::query("UPDATE grimoria.narrative_targets SET is_current=false WHERE playback_id=$1 AND is_current")
            .bind(instance).execute(&mut **tx).await?;
    }
    for account in accounts {
        narrative_notices::retire(tx, campaign, *account, "publication", publication, true).await?;
    }
    // A held frame remains the Program, but is no longer a forced surface.
    if hold {
        sqlx::query(
            "UPDATE grimoria.narrative_targets
             SET notice=jsonb_set(jsonb_set(jsonb_set(notice,'{mode}','\"normal\"'),'{dismissible}','true'),'{deferrable}','false')
             WHERE playback_id=$1 AND is_current AND notice->>'mode' IN ('forced_live','forced_dialog','cinematic')",
        ).bind(instance).execute(&mut **tx).await?;
    }
    Ok(())
}
