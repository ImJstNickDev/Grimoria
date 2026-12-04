use super::*;
use std::time::Duration;

pub async fn work_engine(pool: PgPool) {
    let mut tick = tokio::time::interval(Duration::from_millis(250));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        tick.tick().await;
        if let Err(error) = dispatch(&pool).await {
            eprintln!("Narrative Engine worker ({})", error.code);
        }
    }
}

async fn dispatch(pool: &PgPool) -> Result<()> {
    let ids:Vec<(Uuid,Uuid)>=sqlx::query_as(
        "WITH pending AS ((SELECT run_id AS id FROM grimoria.narrative_run_signals ORDER BY id LIMIT 128)
            UNION (SELECT id FROM grimoria.narrative_runs WHERE NOT finished AND next_wake_ms <= floor(extract(epoch FROM clock_timestamp())*1000)::bigint ORDER BY next_wake_ms LIMIT 32))
         SELECT r.campaign_id,r.id FROM pending JOIN grimoria.narrative_runs r ON r.id=pending.id ORDER BY r.id")
        .fetch_all(pool).await?;
    for (campaign, id) in ids {
        if let Err(error) = refresh(pool, campaign, id).await {
            eprintln!("Narrative execution could not resume ({})", error.code);
        }
    }
    Ok(())
}

async fn refresh(pool: &PgPool, campaign: Uuid, id: Uuid) -> Result<()> {
    let mut tx = pool.begin().await?;
    sqlx::query("SELECT id FROM grimoria.campaigns WHERE id=$1 FOR SHARE")
        .bind(campaign)
        .fetch_one(&mut *tx)
        .await?;
    persistence::lock_real_program(&mut tx, campaign, id).await?;
    let mut run = Run::load(&mut tx, campaign, id).await?;
    let signalled = sqlx::query("DELETE FROM grimoria.narrative_run_signals WHERE run_id=$1")
        .bind(id)
        .execute(&mut *tx)
        .await?
        .rows_affected()
        > 0;
    let now = now_ms(&mut tx).await?;
    if !signalled
        && !run.state.next_wake_ms().is_some_and(|due| due <= now)
        && run.state.pending_effects().is_empty()
    {
        return Ok(());
    }
    let graph = CompiledGraph::compile(run.graph.clone()).map_err(|_| Problem::internal())?;
    run.verify_authority(&mut tx, now).await?;
    run.reconcile_audience(&mut tx, &graph, now).await?;
    if !run.simulation() && !run.state.authority_suspended() {
        consume(&mut tx, &mut run, &graph, now).await?;
    }
    run.advance(&mut tx, &graph, now).await?;
    save_run(&mut tx, &mut run, None, None).await?;
    tx.commit().await?;
    Ok(())
}

pub(super) async fn consume(
    tx: &mut Tx<'_>,
    run: &mut Run,
    graph: &CompiledGraph,
    now: i64,
) -> Result<()> {
    let rows: Vec<(String,Uuid,String,String,Option<i32>,i32,Option<String>)>=sqlx::query_as(
        "SELECT e.activation_id,e.character_id,e.effect_id,e.kind,t.total,coalesce(t.revision,0),
         CASE WHEN e.kind='roll' THEN CASE WHEN t.status<>'pending' THEN t.status END
              WHEN b.completion='finished' THEN 'finished'
              WHEN b.completion='interrupted' OR NOT p.is_current OR p.revoked_at IS NOT NULL THEN 'interrupted' END AS result
         FROM grimoria.narrative_run_effects e
         LEFT JOIN grimoria.narrative_roll_targets t ON e.kind='roll' AND (t.roll_id,t.character_id)=(e.output_id,e.character_id)
         LEFT JOIN grimoria.narrative_targets p ON e.kind='publish' AND (p.publication_id,p.character_id)=(e.output_id,e.character_id)
         LEFT JOIN grimoria.narrative_playbacks b ON b.id=p.playback_id
         JOIN grimoria.narrative_run_audience a ON (a.run_id,a.character_id)=(e.run_id,e.character_id)
         WHERE e.run_id=$1 AND (e.waiting OR (e.kind='roll' AND t.status='answered' AND t.revision>e.domain_revision)) ORDER BY e.activation_id,e.character_id").bind(run.id).fetch_all(&mut **tx).await?;
    for (activation, character, effect, kind, total, domain_revision, outcome) in rows {
        let Some(outcome) = outcome else { continue };
        let action = match (kind.as_str(), outcome.as_str()) {
            ("roll", "answered") => {
                json!({"action":"rollResult","activationId":activation,"participantId":character,"value":total})
            }
            ("roll", "cancelled") => {
                json!({"action":"rollCancelled","activationId":activation,"participantId":character})
            }
            ("publish", "finished" | "interrupted") => {
                json!({"action":"sequenceResult","activationId":activation,"value":outcome,"participantId":character})
            }
            _ => continue,
        };
        let action = serde_json::from_value(action).map_err(|_| Problem::internal())?;
        if let Err(error) = run.state.apply(graph, machine::Actor::Staff, action, now)
            && error.code != "stale_activation"
            && error.code != "run_not_active"
        {
            return Err(machine_error(error));
        }
        sqlx::query("UPDATE grimoria.narrative_run_effects SET waiting=false,domain_revision=$4 WHERE run_id=$1 AND effect_id=$2 AND character_id=$3").bind(run.id).bind(effect).bind(character).bind(domain_revision).execute(&mut **tx).await?;
    }
    Ok(())
}
