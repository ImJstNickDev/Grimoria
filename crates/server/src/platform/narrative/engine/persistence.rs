use super::*;
use sqlx::Acquire;

#[derive(FromRow)]
pub(super) struct Run {
    pub id: Uuid,
    pub campaign_id: Uuid,
    pub author_id: Uuid,
    pub author_epoch: Uuid,
    pub authority_id: Uuid,
    pub authority_epoch: Uuid,
    pub revision_id: Option<Uuid>,
    pub title: String,
    pub revision: i64,
    pub graph: Value,
    pub state: DbJson<Machine>,
    pub notice: DbJson<narrative_notices::NoticePolicy>,
}
impl Run {
    pub fn new(
        campaign_id: Uuid,
        actor: &Actor,
        title: String,
        revision_id: Option<Uuid>,
        graph: Value,
        state: Machine,
        notice: narrative_notices::NoticePolicy,
    ) -> Self {
        Self {
            id: Uuid::new_v4(),
            campaign_id,
            author_id: actor.account_id,
            author_epoch: actor.membership_epoch,
            authority_id: actor.account_id,
            authority_epoch: actor.membership_epoch,
            revision_id,
            title,
            revision: 0,
            graph,
            state: DbJson(state),
            notice: DbJson(notice),
        }
    }
    pub fn simulation(&self) -> bool {
        self.revision_id.is_none()
    }
    pub async fn insert(&self, tx: &mut Tx<'_>) -> Result<()> {
        sqlx::query("INSERT INTO grimoria.narrative_runs(id,campaign_id,author_id,author_epoch,revision_id,title,simulation_graph,state,notice,authority_id,authority_epoch)
            VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$3,$4)").bind(self.id).bind(self.campaign_id).bind(self.author_id).bind(self.author_epoch)
            .bind(self.revision_id).bind(&self.title).bind(self.simulation().then_some(&self.graph)).bind(&self.state).bind(&self.notice).execute(&mut **tx).await?;
        Ok(())
    }
    pub async fn load(tx: &mut Tx<'_>, campaign: Uuid, id: Uuid) -> Result<Self> {
        Ok(sqlx::query_as("SELECT r.id,r.campaign_id,r.author_id,r.author_epoch,r.authority_id,r.authority_epoch,r.revision_id,r.title,r.revision,
            coalesce(r.simulation_graph,v.content->'experience') graph,r.state,r.notice FROM grimoria.narrative_runs r
            LEFT JOIN grimoria.narrative_revisions v ON v.id=r.revision_id WHERE r.campaign_id=$1 AND r.id=$2 FOR UPDATE OF r")
            .bind(campaign).bind(id).fetch_one(&mut **tx).await?)
    }
    pub async fn authorize(&self, tx: &mut Tx<'_>, actor: &Actor) -> Result<Option<(Uuid, i64)>> {
        if actor.is_dm
            && (!self.simulation()
                || (self.author_id, self.author_epoch)
                    == (actor.account_id, actor.membership_epoch))
        {
            return Ok(None);
        }
        let row=sqlx::query_as("SELECT character_id,revision FROM grimoria.narrative_run_audience WHERE run_id=$1 AND account_id=$2").bind(self.id).bind(actor.account_id).fetch_one(&mut **tx).await?;
        Ok(Some(row))
    }
    pub async fn delegated(&self, tx: &mut Tx<'_>) -> Result<Actor> {
        crate::platform::options::require_module_tx(tx, self.campaign_id, "rtdungeon").await?;
        if crate::platform::campaigns::role_in(tx, self.campaign_id, self.authority_id).await?
            != "dm"
        {
            return Err(Problem::forbidden());
        }
        let actor = game::enroll(tx, self.campaign_id, self.authority_id, true).await?;
        game::require_enrollment(&actor, self.authority_epoch)?;
        Ok(actor)
    }
    pub async fn verify_authority(&mut self, tx: &mut Tx<'_>, now: i64) -> Result<()> {
        if matches!(self.state.status(), "running" | "paused")
            && let Err(error) = self.delegated(tx).await
        {
            if !matches!(error.code, "not_found" | "forbidden" | "membership_changed") {
                return Err(error);
            }
            self.state.suspend_authority(now);
        }
        Ok(())
    }
    pub async fn resume_as(&mut self, tx: &mut Tx<'_>, actor: &Actor) -> Result<()> {
        require_dm(actor)?;
        sqlx::query(
            "UPDATE grimoria.narrative_runs SET authority_id=$2,authority_epoch=$3 WHERE id=$1",
        )
        .bind(self.id)
        .bind(actor.account_id)
        .bind(actor.membership_epoch)
        .execute(&mut **tx)
        .await?;
        self.authority_id = actor.account_id;
        self.authority_epoch = actor.membership_epoch;
        Ok(())
    }
    pub async fn revoke(&self, tx: &mut Tx<'_>, character: Uuid) -> Result<()> {
        let account:Uuid=sqlx::query_scalar("UPDATE grimoria.narrative_run_members SET revoked=true,projection=NULL,prompt=NULL WHERE run_id=$1 AND character_id=$2 RETURNING account_id")
            .bind(self.id).bind(character).fetch_one(&mut **tx).await?;
        effects::retire_recipient(tx, self, account, character).await?;
        narrative_notices::retire(tx, self.campaign_id, account, "experience", self.id, false)
            .await?;
        changed(tx, self.campaign_id, &[account], CHANGED).await?;
        Ok(())
    }
    pub async fn reconcile_audience(
        &mut self,
        tx: &mut Tx<'_>,
        graph: &CompiledGraph,
        now: i64,
    ) -> Result<()> {
        if self.simulation() {
            return Ok(());
        }
        let lost:Vec<Uuid>=sqlx::query_scalar("SELECT character_id FROM grimoria.narrative_run_members m WHERE m.run_id=$1 AND NOT m.revoked AND NOT EXISTS
            (SELECT FROM grimoria.narrative_run_audience p WHERE (p.run_id,p.character_id)=(m.run_id,m.character_id))")
            .bind(self.id).fetch_all(&mut **tx).await?;
        for participant_id in lost {
            self.state
                .apply(
                    graph,
                    machine::Actor::Staff,
                    machine::Action::Revoke { participant_id },
                    now,
                )
                .map_err(machine_error)?;
            self.revoke(tx, participant_id).await?;
        }
        Ok(())
    }
    pub async fn advance(
        &mut self,
        tx: &mut Tx<'_>,
        graph: &CompiledGraph,
        now: i64,
    ) -> Result<()> {
        self.state.tick(graph, now);
        for _ in 0..64 {
            let Some(effect) = self.state.pending_effects().into_iter().next() else {
                break;
            };
            // Each activation has a savepoint. A later error preserves earlier domain receipts.
            let mut savepoint = tx.begin().await?;
            let result = if self.simulation() {
                effects::simulate(&mut savepoint, self, &effect).await
            } else {
                effects::execute(&mut savepoint, self, &effect).await
            };
            match result {
                Ok(domain_id) => {
                    self.state
                        .acknowledge_with_result(graph, &effect.id, now, domain_id)
                        .map_err(machine_error)?;
                    savepoint.commit().await?;
                }
                Err(error) => {
                    savepoint.rollback().await?;
                    let code = match error.code {
                        "forbidden" | "unauthorized" => "authorization_revoked",
                        "not_found" => "invalid_reference",
                        "program_conflict" => "program_conflict",
                        "revision_conflict" => "revision_conflict",
                        "invalid_request" => "configuration",
                        _ => "domain_failure",
                    };
                    self.state
                        .fail_effect_with_code(&effect.id, code, &error.message)
                        .map_err(machine_error)?;
                }
            }
        }
        Ok(())
    }
}

pub(super) async fn begin_command(tx: &mut Tx<'_>, campaign: Uuid) -> Result<i64> {
    sqlx::query("INSERT INTO grimoria.narrative_program_revisions(campaign_id,revision) VALUES($1,0) ON CONFLICT DO NOTHING").bind(campaign).execute(&mut **tx).await?;
    Ok(sqlx::query_scalar(
        "SELECT revision FROM grimoria.narrative_program_revisions WHERE campaign_id=$1 FOR UPDATE",
    )
    .bind(campaign)
    .fetch_one(&mut **tx)
    .await?)
}

pub(super) async fn save_run(
    tx: &mut Tx<'_>,
    run: &mut Run,
    by: Option<Uuid>,
    command: Option<Uuid>,
) -> Result<()> {
    let mut events = run.state.take_events();
    events.retain(|e| e.kind != "entered");
    let done = matches!(run.state.status(), "completed" | "cancelled" | "failed");
    let due = if run.state.pending_effects().is_empty() {
        run.state.next_wake_ms()
    } else {
        Some(now_ms(tx).await?)
    };
    run.revision=sqlx::query_scalar("UPDATE grimoria.narrative_runs SET state=$2,revision=revision+1,finished=$3,next_wake_ms=$4,updated_at=clock_timestamp()
        WHERE id=$1 RETURNING revision").bind(run.id).bind(&run.state).bind(done).bind(due).fetch_one(&mut **tx).await?;
    if run.simulation() {
        crate::platform::events::changed_for(tx, run.campaign_id, run.author_id, CHANGED).await?;
        return Ok(());
    }
    if events
        .iter()
        .any(|e| matches!(e.kind.as_str(), "cancelled" | "failed"))
    {
        program::end_run_publications(tx, run.campaign_id, run.id).await?;
    }
    let session = game::live_session(tx, run.campaign_id).await?;
    if !events.is_empty() {
        game::record_event_as(tx,run.campaign_id,by,game::GameEvent{
            kind:"narrative.engine.advanced",session_id:session,character_id:None,command_id:command,before:Value::Null,
            after:json!({"runId":run.id,"sourceRevision":run.revision_id,"revision":run.revision,"events":events}),disclosure:None,
        }).await?;
    }
    let members:Vec<(Uuid,Uuid,Option<String>,Option<Value>)>=sqlx::query_as(
        "SELECT character_id,account_id,prompt,projection FROM grimoria.narrative_run_audience WHERE run_id=$1 ORDER BY character_id"
    ).bind(run.id).fetch_all(&mut **tx).await?;
    let mut affected = Vec::new();
    for (character, account, previous, stored) in members {
        let view = run.state.player_view(character).unwrap_or(Value::Null);
        let interaction = &view["interaction"];
        let prompt = interaction["activationId"].as_str().filter(|_| {
            interaction["type"] != "roll" && interaction.get("rollId").is_none_or(Value::is_null)
        });
        let previous_roll = stored
            .as_ref()
            .and_then(|v| v.pointer("/interaction/rollId"))
            .and_then(Value::as_str);
        if let Some(roll) = previous_roll.and_then(|id| Uuid::parse_str(id).ok())
            && interaction["rollId"].as_str() != previous_roll
        {
            crate::platform::narrative_rolls::retire_run_rolls(
                tx,
                run.campaign_id,
                account,
                character,
                &[roll],
            )
            .await?;
            sqlx::query("UPDATE grimoria.narrative_run_effects SET waiting=false WHERE run_id=$1 AND output_id=$2 AND character_id=$3 AND waiting")
                .bind(run.id).bind(roll).bind(character).execute(&mut **tx).await?;
        }
        if previous.as_deref() != prompt {
            narrative_notices::retire(tx, run.campaign_id, account, "experience", run.id, false)
                .await?;
            if prompt.is_some() {
                narrative_notices::enqueue(
                    tx,
                    run.campaign_id,
                    session,
                    run.authority_id,
                    account,
                    Some(character),
                    "experience",
                    run.id,
                    &run.notice,
                )
                .await?;
            }
        }
        if stored.as_ref() != Some(&view) {
            sqlx::query("UPDATE grimoria.narrative_run_members SET prompt=$3,projection=$4,revision=revision+1 WHERE run_id=$1 AND character_id=$2")
                .bind(run.id).bind(character).bind(prompt).bind(&view).execute(&mut **tx).await?;
            affected.push(account);
        }
    }
    changed(tx, run.campaign_id, &affected, CHANGED).await?;
    Ok(())
}

pub(super) type Cursor = (bool, time::OffsetDateTime, Uuid);

#[derive(FromRow)]
struct StaffRunView {
    id: Uuid,
    title: String,
    revision: i64,
    revision_id: Option<Uuid>,
    state: DbJson<Machine>,
    recipients: Vec<Value>,
    effects: Vec<Value>,
    graph: Option<Value>,
}

pub(super) async fn cursor(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &Actor,
    id: Uuid,
) -> Result<Cursor> {
    Ok(sqlx::query_as("SELECT NOT finished,created_at,id FROM grimoria.narrative_runs r
        WHERE id=$1 AND campaign_id=$2 AND (
           ($3 AND (revision_id IS NOT NULL OR (author_id=$4 AND author_epoch=$5)))
           OR EXISTS(SELECT FROM grimoria.narrative_run_audience a WHERE a.run_id=r.id AND a.account_id=$4))")
        .bind(id).bind(campaign).bind(actor.is_dm).bind(actor.account_id).bind(actor.membership_epoch).fetch_one(&mut **tx).await?)
}

pub(super) async fn views(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &Actor,
    selected: Option<Uuid>,
    cursor: Option<Cursor>,
    limit: i64,
) -> Result<Vec<Value>> {
    if !actor.is_dm {
        let rows:Vec<(Uuid,String,i64,Uuid,Value,Vec<Uuid>)>=sqlx::query_as("SELECT r.id,r.title,m.revision,m.character_id,m.projection,
            ARRAY(SELECT e.output_id FROM grimoria.narrative_run_effects e JOIN grimoria.narrative_visible_targets t
                ON t.publication_id=e.output_id AND t.account_id=m.account_id WHERE e.run_id=r.id AND e.character_id=m.character_id AND e.kind='publish')
            FROM grimoria.narrative_runs r
            JOIN grimoria.narrative_run_audience m ON m.run_id=r.id AND m.account_id=$2 WHERE r.campaign_id=$1 AND ($3::uuid IS NULL OR r.id=$3)
            AND ($4::boolean IS NULL OR (NOT r.finished,r.created_at,r.id)<($4,$5,$6))
            ORDER BY r.finished,r.created_at DESC,r.id DESC LIMIT $7").bind(campaign).bind(actor.account_id).bind(selected)
            .bind(cursor.map(|c|c.0)).bind(cursor.map(|c|c.1)).bind(cursor.map(|c|c.2)).bind(limit).fetch_all(&mut **tx).await?;
        let mut views = Vec::new();
        for (id, title, revision, character, mut view, visible) in rows {
            if let Some(reveals) = view["reveals"].as_array_mut() {
                reveals.retain(|r| {
                    r["publicationId"]
                        .as_str()
                        .and_then(|s| Uuid::parse_str(s).ok())
                        .is_some_and(|id| visible.contains(&id))
                });
            }
            view["id"] = json!(id);
            view["title"] = json!(title);
            view["revision"] = json!(revision);
            view["participantId"] = json!(character);
            view["simulation"] = json!(false);
            views.push(view);
        }
        return Ok(views);
    }
    let rows:Vec<StaffRunView>=sqlx::query_as(
        "SELECT r.id,r.title,r.revision,r.revision_id,
         CASE WHEN $2 IS NULL THEN r.state - 'trace' ELSE r.state END AS state,
         ARRAY(SELECT jsonb_build_object('participantId',m.character_id,'name',c.name,'revoked',m.revoked)
              FROM grimoria.narrative_run_members m JOIN grimoria.characters c ON c.id=m.character_id
              WHERE m.run_id=r.id ORDER BY c.name,m.character_id) AS recipients,
         CASE WHEN r.simulation_graph IS NOT NULL THEN
             ARRAY(SELECT detail FROM grimoria.narrative_simulation_effects WHERE run_id=r.id ORDER BY position DESC LIMIT 100)
         ELSE ARRAY(SELECT jsonb_build_object('activationId',activation_id,'kind',kind,'outputId',output_id,
                    'recipients',jsonb_agg(character_id ORDER BY character_id)) || coalesce((jsonb_agg(staff_detail) FILTER (WHERE staff_detail IS NOT NULL AND staff_detail <> 'null'::jsonb))->0,'{}'::jsonb) FROM grimoria.narrative_run_effects
              WHERE run_id=r.id GROUP BY effect_id,activation_id,kind,output_id ORDER BY max(applied_at) DESC LIMIT 100)
         END AS effects,
         CASE WHEN $2 IS NOT NULL THEN coalesce(r.simulation_graph,v.content->'experience') END AS graph
         FROM grimoria.narrative_runs r
         LEFT JOIN grimoria.narrative_revisions v ON $2 IS NOT NULL AND v.id=r.revision_id
         WHERE r.campaign_id=$1 AND ($2::uuid IS NULL OR r.id=$2) AND (r.simulation_graph IS NULL OR (r.author_id=$3 AND r.author_epoch=$4))
         AND ($5::boolean IS NULL OR (NOT r.finished,r.created_at,r.id)<($5,$6,$7))
         ORDER BY r.finished,r.created_at DESC,r.id DESC LIMIT $8").bind(campaign).bind(selected).bind(actor.account_id).bind(actor.membership_epoch)
         .bind(cursor.map(|c|c.0)).bind(cursor.map(|c|c.1)).bind(cursor.map(|c|c.2)).bind(limit).fetch_all(&mut **tx).await?;
    let mut views = Vec::new();
    for StaffRunView {
        id,
        title,
        revision,
        revision_id: source,
        state,
        mut recipients,
        effects,
        graph,
    } in rows
    {
        let mut view = state.staff_view();
        if selected.is_some() {
            view["trace"] = state.staff_trace();
            view["graph"] = json!(graph);
        }
        if source.is_none() {
            recipients = state
                .participants()
                .iter()
                .enumerate()
                .map(|(i, id)| json!({"participantId":id,"name":format!("Viandante {}",i+1)}))
                .collect();
        }
        view["effects"] = Value::Array(effects);
        view["id"] = json!(id);
        view["title"] = json!(title);
        view["revision"] = json!(revision);
        view["sourceRevision"] = json!(source);
        view["simulation"] = json!(source.is_none());
        view["recipients"] = Value::Array(recipients);
        if source.is_none() {
            view["previews"] = Value::Array(
                state
                    .participants()
                    .into_iter()
                    .filter_map(|p| {
                        state.player_view(p).map(|mut v| {
                            v["participantId"] = json!(p);
                            v
                        })
                    })
                    .collect(),
            );
        }
        views.push(view);
    }
    Ok(views)
}

pub(super) async fn reserve_simulation(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &Actor,
    cmd: &game::CommandMeta,
    intent: impl Serialize,
) -> Result<Option<Value>> {
    use sha2::{Digest, Sha256};
    if cmd.protocol_version != 1 || cmd.command_id.is_nil() {
        return Err(Problem::bad("Comando di simulazione non valido."));
    }
    let fingerprint =
        Sha256::digest(serde_json::to_vec(&intent).map_err(|_| Problem::internal())?).to_vec();
    let inserted=sqlx::query("INSERT INTO grimoria.narrative_simulation_commands(campaign_id,author_id,enrollment,command_id,fingerprint)
        VALUES($1,$2,$3,$4,$5) ON CONFLICT DO NOTHING").bind(campaign).bind(actor.account_id).bind(actor.membership_epoch).bind(cmd.command_id).bind(&fingerprint).execute(&mut **tx).await?;
    if inserted.rows_affected() == 1 {
        return Ok(None);
    }
    let result:Option<Value>=sqlx::query_scalar("SELECT outcome FROM grimoria.narrative_simulation_commands WHERE campaign_id=$1 AND author_id=$2 AND enrollment=$3 AND command_id=$4 AND fingerprint=$5 AND outcome IS NOT NULL")
        .bind(campaign).bind(actor.account_id).bind(actor.membership_epoch).bind(cmd.command_id).bind(fingerprint).fetch_optional(&mut **tx).await?;
    result
        .map(Some)
        .ok_or_else(|| Problem::conflict("Comando di simulazione già utilizzato."))
}
pub(super) async fn complete_simulation(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &Actor,
    cmd: &game::CommandMeta,
    result: &Value,
) -> Result<()> {
    sqlx::query("UPDATE grimoria.narrative_simulation_commands SET outcome=$5 WHERE campaign_id=$1 AND author_id=$2 AND enrollment=$3 AND command_id=$4")
        .bind(campaign).bind(actor.account_id).bind(actor.membership_epoch).bind(cmd.command_id).bind(result).execute(&mut **tx).await?;
    Ok(())
}
pub(super) async fn lock_real_program(tx: &mut Tx<'_>, campaign: Uuid, id: Uuid) -> Result<bool> {
    let real:bool=sqlx::query_scalar("SELECT revision_id IS NOT NULL FROM grimoria.narrative_runs WHERE campaign_id=$1 AND id=$2")
        .bind(campaign).bind(id).fetch_one(&mut **tx).await?;
    if real {
        begin_command(tx, campaign).await?;
        game::inventory::lock_campaign(tx, campaign, true).await?;
    }
    Ok(real)
}
