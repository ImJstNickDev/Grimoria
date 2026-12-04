use super::super::content::Content;
use super::machine::{Effect, EffectKind};
use super::*;
use crate::platform::narrative_rolls;
use sha2::{Digest, Sha256};

fn command_id(run: Uuid, effect: &str, recipient: Option<Uuid>, op: &str) -> Uuid {
    let digest =
        Sha256::digest(format!("grimoria.engine.v1/{run}/{effect}/{recipient:?}/{op}").as_bytes());
    let mut id = [0; 16];
    id.copy_from_slice(&digest[..16]);
    Uuid::from_bytes(id)
}
fn request<T: serde::de::DeserializeOwned>(data: Value) -> Result<T> {
    serde_json::from_value(data).map_err(|_| {
        Problem::bad("I parametri del blocco non sono compatibili con il servizio richiesto.")
    })
}

async fn content(
    tx: &mut Tx<'_>,
    run: &Run,
    document: &Option<Value>,
    doc: Option<Uuid>,
    rev: Option<Uuid>,
) -> Result<Content> {
    let mut content = if let Some(value) = document {
        request(value.clone())?
    } else {
        references::revision(
            tx,
            run.campaign_id,
            doc.ok_or_else(Problem::missing)?,
            rev.ok_or_else(Problem::missing)?,
            if run.simulation() {
                None
            } else {
                Some("published")
            },
            false,
        )
        .await?
    };
    content.clean()?;
    if content.experience.is_some() {
        return Err(Problem::bad("Seleziona un documento o una sequenza."));
    }
    Ok(content)
}
pub(super) async fn simulate(tx: &mut Tx<'_>, run: &Run, effect: &Effect) -> Result<Option<Uuid>> {
    let mut detail = json!({"activationId":effect.activation_id,"nodeId":effect.node_id,"recipients":effect.recipients});
    let kind = match &effect.kind {
        EffectKind::Publish {
            document,
            document_id,
            version_id,
            ..
        } => {
            let actor = run.delegated(tx).await?;
            let content = content(tx, run, document, *document_id, *version_id).await?;
            content.validate_assets(tx, run.campaign_id, true).await?;
            content
                .validate_references(tx, run.campaign_id, &actor)
                .await?;
            detail["content"] = json!(content.project(tx, run.campaign_id, &actor, true).await?);
            "publish"
        }
        EffectKind::Roll { .. } => "roll",
        EffectKind::GameAction { operation, reward } => {
            detail["operation"] = json!(operation);
            if let Some(reward) = reward {
                let actor = run.delegated(tx).await?;
                detail["allocations"] = reward
                    .staff_allocations(tx, run.campaign_id, &actor, &effect.recipients)
                    .await?;
            }
            "gameAction"
        }
        EffectKind::EndProgram => "endProgram",
    };
    detail["kind"] = json!(kind);
    sqlx::query("INSERT INTO grimoria.narrative_simulation_effects(run_id,effect_id,detail) VALUES($1,$2,$3) ON CONFLICT DO NOTHING")
        .bind(run.id).bind(&effect.id).bind(detail).execute(&mut **tx).await?;
    Ok(None)
}

pub(super) async fn execute(tx: &mut Tx<'_>, run: &Run, effect: &Effect) -> Result<Option<Uuid>> {
    let actor = run.delegated(tx).await?;
    let campaign = run.campaign_id;
    let members:Vec<(Uuid,Uuid,Option<Uuid>,Option<Uuid>)>=sqlx::query_as("SELECT m.character_id,m.account_id,m.expected_publication,t.publication_id
        FROM grimoria.narrative_run_audience m LEFT JOIN grimoria.narrative_targets t ON t.campaign_id=m.campaign_id AND t.account_id=m.account_id AND t.is_current
        WHERE m.run_id=$1 AND m.character_id=ANY($2) ORDER BY m.character_id").bind(run.id).bind(&effect.recipients).fetch_all(&mut **tx).await?;
    if members.len() != effect.recipients.len() || members.is_empty() {
        return Err(Problem::conflict("Il pubblico del blocco è cambiato."));
    }
    let recipients: Vec<Value> = members
        .iter()
        .map(|(c, a, _, _)| json!({"characterId":c,"accountId":a}))
        .collect();
    let id = command_id(run.id, &effect.id, None, "apply");
    let (kind, output, waiting) = match &effect.kind {
        EffectKind::Publish {
            document,
            document_id,
            version_id,
            forced,
            persist,
            reveal,
            wait_for_completion,
        } => {
            for (_, _, expected, current) in &members {
                if expected != current
                    && (current.is_some() || !ended_naturally(tx, *expected).await?)
                {
                    return Err(Problem::new(
                        axum::http::StatusCode::CONFLICT,
                        "program_conflict",
                        "Il Program è stato sostituito. Il Dungeon Master può riprendere la Diretta dal monitor.",
                    ));
                }
            }
            let content = content(tx, run, document, *document_id, *version_id).await?;
            let sequence = content.sequence.is_some();
            let (doc, rev) = if let (Some(d), Some(r)) = (*document_id, *version_id) {
                (d, r)
            } else {
                let doc: Uuid = sqlx::query_scalar(
                    "SELECT document_id FROM grimoria.narrative_revisions WHERE id=$1",
                )
                .bind(run.revision_id)
                .fetch_one(&mut **tx)
                .await?;
                let rev = Uuid::new_v4();
                sqlx::query("INSERT INTO grimoria.narrative_revisions(id,campaign_id,document_id,content,engine_output) VALUES($1,$2,$3,$4,true)")
                .bind(rev).bind(campaign).bind(doc).bind(DbJson(content)).execute(&mut **tx).await?;
                (doc, rev)
            };
            let mode = if *forced && sequence {
                "cinematic"
            } else if *forced {
                "forced_live"
            } else if reveal.is_some() {
                "silent"
            } else {
                "normal"
            };
            let revision = begin_command(tx, campaign).await?;
            let publish = request(
                json!({"commandId":id,"protocolVersion":1,"expectedMembershipEpoch":actor.membership_epoch,
                "expectedProgramRevision":revision,"documentId":doc,"revision":rev,"source":"published","recipients":recipients,
                "notice":{"mode":mode,"dismissible":mode!="cinematic","deferrable":false}}),
            )?;
            let publication = program::publish_tx(tx, campaign, &actor, publish).await?;
            sqlx::query(
                "UPDATE grimoria.narrative_publications SET archived_by_default=$2 WHERE id=$1",
            )
            .bind(publication.id)
            .bind(persist)
            .execute(&mut **tx)
            .await?;
            if reveal.is_some() {
                sqlx::query("UPDATE grimoria.narrative_targets SET revealed_at=clock_timestamp() WHERE publication_id=$1").bind(publication.id).execute(&mut **tx).await?;
            }
            sqlx::query("UPDATE grimoria.narrative_run_members SET expected_publication=$3 WHERE run_id=$1 AND character_id=ANY($2)")
                .bind(run.id).bind(&effect.recipients).bind(publication.id).execute(&mut **tx).await?;
            if sequence {
                let instance: Uuid = sqlx::query_scalar(
                    "SELECT id FROM grimoria.narrative_playbacks WHERE publication_id=$1",
                )
                .bind(publication.id)
                .fetch_one(&mut **tx)
                .await?;
                let play = request(
                    json!({"protocolVersion":1,"commandId":command_id(run.id,&effect.id,None,"play"),"expectedMembershipEpoch":actor.membership_epoch,
                    "expectedProgramRevision":publication.program_revision,"expectedPlaybackRevision":1,"action":"play"}),
                )?;
                program::playback::control_tx(tx, campaign, publication.id, instance, &actor, play)
                    .await?;
            }
            ("publish", Some(publication.id), *wait_for_completion)
        }
        EffectKind::Roll {
            roll_kind,
            title,
            description,
            stat,
            modifier,
            advantage,
            dc,
            dc_visibility,
            ..
        } => {
            let roll = request(
                json!({"commandId":id,"protocolVersion":1,"expectedMembershipEpoch":actor.membership_epoch,"recipients":effect.recipients,
                "kind":roll_kind,"stat":stat,"label":title,"instructions":description,"mode":advantage,"dc":dc,"publicDc":dc_visibility=="public","adjustment":modifier,"notice":run.notice}),
            )?;
            let result = narrative_rolls::create_tx(tx, campaign, &actor, roll).await?;
            ("roll", Some(request(result["id"].clone())?), true)
        }
        EffectKind::GameAction {
            operation,
            reward: None,
        } if operation == "grantHeroicInspiration" => {
            for (character, _, _, _) in &members {
                game::grant_narrative_inspiration(
                    tx,
                    campaign,
                    *character,
                    &actor,
                    command_id(run.id, &effect.id, Some(*character), "inspiration"),
                )
                .await?;
            }
            ("gameAction", None, false)
        }
        EffectKind::GameAction {
            reward: Some(reward),
            ..
        } => {
            game::inventory::grant_narrative_reward(
                tx,
                campaign,
                &actor,
                id,
                &effect.recipients,
                reward,
            )
            .await?;
            ("gameAction", None, false)
        }
        EffectKind::GameAction { .. } => {
            return Err(Problem::bad("Operazione di gioco non disponibile."));
        }
        EffectKind::EndProgram => {
            for (character, account, expected, current) in &members {
                if let Some(publication) = current
                    && Some(*publication) == *expected
                {
                    let ours:bool=sqlx::query_scalar("SELECT EXISTS(SELECT FROM grimoria.narrative_run_effects WHERE run_id=$1 AND character_id=$2 AND kind='publish' AND output_id=$3)")
                        .bind(run.id).bind(character).bind(publication).fetch_one(&mut **tx).await?;
                    if ours {
                        let revision = begin_command(tx, campaign).await?;
                        let end = request(
                            json!({"commandId":command_id(run.id,&effect.id,Some(*character),"end"),"protocolVersion":1,"expectedMembershipEpoch":actor.membership_epoch,
                            "action":"end","expectedProgramRevision":revision,"recipients":[{"accountId":account,"characterId":character}]}),
                        )?;
                        program::change_tx(tx, campaign, *publication, &actor, end).await?;
                        sqlx::query("UPDATE grimoria.narrative_run_members SET expected_publication=NULL WHERE run_id=$1 AND character_id=$2")
                        .bind(run.id).bind(character).execute(&mut **tx).await?;
                    }
                }
            }
            ("endProgram", None, false)
        }
    };
    let detail = match &effect.kind {
        EffectKind::GameAction { operation, reward } => json!({
            "operation":operation,
            "allocations": match reward { Some(reward)=>reward.staff_allocations(tx,campaign,&actor,&effect.recipients).await?,None=>Value::Null }
        }),
        _ => Value::Null,
    };
    sqlx::query("INSERT INTO grimoria.narrative_run_effects(run_id,effect_id,activation_id,character_id,kind,output_id,waiting,staff_detail)
        SELECT $1,$2,$3,recipient,$5,$6,$7,CASE WHEN n=1 THEN $8::jsonb END
        FROM unnest($4::uuid[]) WITH ORDINALITY AS targets(recipient,n)")
        .bind(run.id).bind(&effect.id).bind(&effect.activation_id).bind(&effect.recipients).bind(kind).bind(output).bind(waiting).bind(detail).execute(&mut **tx).await?;
    Ok(output)
}

async fn ended_naturally(tx: &mut Tx<'_>, publication: Option<Uuid>) -> Result<bool> {
    Ok(sqlx::query_scalar("SELECT EXISTS(SELECT FROM grimoria.narrative_playbacks WHERE publication_id=$1 AND completion='finished')")
        .bind(publication).fetch_one(&mut **tx).await?)
}

pub(super) async fn reclaim(
    tx: &mut Tx<'_>,
    run: &Run,
    character: Option<Uuid>,
    activation: Option<&str>,
) -> Result<()> {
    let mut recipients = run.state.conflicted_recipients(activation);
    if let Some(selected) = character {
        recipients.retain(|p| *p == selected);
    }
    if recipients.is_empty() {
        return Err(Problem::conflict(
            "Nessuna sostituzione del Program da risolvere per questo pubblico.",
        ));
    }
    sqlx::query("UPDATE grimoria.narrative_run_members m SET expected_publication=(SELECT t.publication_id FROM grimoria.narrative_targets t
        WHERE t.campaign_id=m.campaign_id AND t.account_id=m.account_id AND t.is_current) WHERE m.run_id=$1 AND m.character_id=ANY($2) AND NOT revoked")
        .bind(run.id).bind(recipients).execute(&mut **tx).await?;
    Ok(())
}

pub(super) async fn retire_recipient(
    tx: &mut Tx<'_>,
    run: &Run,
    account: Uuid,
    character: Uuid,
) -> Result<()> {
    let pubs:Vec<Uuid>=sqlx::query_scalar("SELECT output_id FROM grimoria.narrative_run_effects WHERE run_id=$1 AND character_id=$2 AND kind='publish'")
        .bind(run.id).bind(character).fetch_all(&mut **tx).await?;
    if !pubs.is_empty() {
        program::revoke_run_publications(tx, run.campaign_id, account, &pubs).await?;
    }
    let rolls:Vec<Uuid>=sqlx::query_scalar("SELECT output_id FROM grimoria.narrative_run_effects WHERE run_id=$1 AND character_id=$2 AND kind='roll'").bind(run.id).bind(character).fetch_all(&mut **tx).await?;
    narrative_rolls::retire_run_rolls(tx, run.campaign_id, account, character, &rolls).await?;
    sqlx::query("UPDATE grimoria.narrative_run_effects SET waiting=false WHERE run_id=$1 AND character_id=$2 AND waiting")
        .bind(run.id).bind(character).execute(&mut **tx).await?;
    Ok(())
}
