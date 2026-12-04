use super::machine::ReferenceKind;
use super::*;
use crate::platform::narrative::content::{Content, Kind};

pub(super) async fn revision(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    doc: Uuid,
    rev: Uuid,
    source: Option<&str>,
    pin: bool,
) -> Result<Content> {
    if source != Some("draft") {
        let saved: Option<DbJson<Content>> = sqlx::query_scalar(
            "SELECT content FROM grimoria.narrative_revisions WHERE campaign_id=$1 AND document_id=$2 AND id=$3 AND NOT engine_output"
        ).bind(campaign).bind(doc).bind(rev).fetch_optional(&mut **tx).await?;
        if let Some(content) = saved {
            return Ok(content.0);
        }
        if source == Some("published") {
            return Err(Problem::missing());
        }
    }
    let (version,content):(Uuid,DbJson<Content>)=sqlx::query_as(
        "SELECT draft_revision,content FROM grimoria.narrative_documents WHERE campaign_id=$1 AND id=$2 FOR SHARE"
    ).bind(campaign).bind(doc).fetch_one(&mut **tx).await?;
    super::super::library::require_revision(version, rev)?;
    if pin {
        sqlx::query("INSERT INTO grimoria.narrative_revisions(id,campaign_id,document_id,content) VALUES ($1,$2,$3,$4) ON CONFLICT(id) DO NOTHING")
        .bind(rev).bind(campaign).bind(doc).bind(&content).execute(&mut **tx).await?;
    }
    Ok(content.0)
}

pub(super) async fn validated(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &Actor,
    raw: &Value,
    pin: bool,
) -> Result<std::result::Result<CompiledGraph, Vec<Value>>> {
    let graph = match CompiledGraph::compile(raw.clone()) {
        Ok(graph) => graph,
        Err(errors) => {
            return Ok(Err(errors
                .iter()
                .map(|error| {
                    let mut value = json!(error);
                    value["severity"] = json!("error");
                    value
                })
                .collect()));
        }
    };
    let mut issues = Vec::new();
    for (node_id, doc) in graph.inline_publications() {
        let content: Content =
            serde_json::from_value(doc.clone()).map_err(|_| Problem::internal())?;
        let result = async {
            content.validate_assets(tx, campaign, true).await?;
            content.validate_references(tx, campaign, actor).await
        }
        .await;
        if let Err(error) = result {
            if error.status.is_server_error() {
                return Err(error);
            }
            issues.push(json!({"nodeId":node_id,"severity":"error","code":"invalid_content","message":error.message}));
        }
    }
    for (node_id, members) in graph.audience_filters() {
        let ids = members.iter().copied().collect::<Vec<_>>();
        let count:i64=sqlx::query_scalar("SELECT count(*) FROM grimoria.characters c JOIN grimoria.memberships m
            ON (m.campaign_id,m.account_id)=(c.campaign_id,c.account_id) JOIN grimoria.accounts a ON a.id=m.account_id
            WHERE c.campaign_id=$1 AND c.id=ANY($2) AND c.status='active' AND m.role='player' AND m.revoked_at IS NULL AND NOT a.suspended")
            .bind(campaign).bind(&ids).fetch_one(&mut **tx).await?;
        if count as usize != ids.len() {
            issues.push(json!({"nodeId":node_id,"field":"characters","severity":"error","code":"invalid_audience","message":"Uno dei personaggi scelti non è più disponibile in campagna."}));
        }
    }
    for (node_id, reward) in graph.material_rewards() {
        if let Err(problem) =
            game::inventory::validate_reward_references(tx, campaign, actor, reward).await
        {
            if problem.status.is_server_error() {
                return Err(problem);
            }
            issues.push(json!({"nodeId":node_id,"field":"reward","severity":"error","code":"invalid_reward","message":problem.message}));
        }
    }
    for reference in graph.references() {
        let result = match reference.kind {
            ReferenceKind::Document {
                document_id,
                version_id,
            } => match revision(tx, campaign, document_id, version_id, None, pin).await {
                Ok(content) if content.kind != Kind::Experience => {
                    let node = raw["nodes"]
                        .as_array()
                        .and_then(|nodes| nodes.iter().find(|n| n["id"] == reference.node_id));
                    if node.is_some_and(|n| n["params"]["waitForCompletion"] == true)
                        && content.kind != Kind::Sequence
                    {
                        Err(Problem::bad(
                            "Scegli una sequenza per attendere la fine della riproduzione.",
                        ))
                    } else if node
                        .is_some_and(|n| n["op"] == "reveal" && n["params"]["kind"] == "image")
                        && !matches!(content.kind, Kind::Image | Kind::Gallery)
                    {
                        Err(Problem::bad("Scegli un’immagine dalla Libreria."))
                    } else {
                        async {
                            content.validate_assets(tx, campaign, true).await?;
                            content.validate_references(tx, campaign, actor).await
                        }
                        .await
                    }
                }
                Ok(_) => Err(Problem::bad("Scegli un documento o una sequenza.")),
                Err(error) => Err(error),
            },
            ReferenceKind::Asset { asset_id } => {
                let found:bool=sqlx::query_scalar("SELECT EXISTS(SELECT FROM grimoria.assets a WHERE campaign_id=$1 AND id=$2 AND audience='private' AND NOT EXISTS(SELECT FROM grimoria.narrative_chat_uploads u WHERE u.asset_id=a.id))")
                .bind(campaign).bind(asset_id).fetch_one(&mut **tx).await?;
                if found {
                    Ok(())
                } else {
                    Err(Problem::missing())
                }
            }
            ReferenceKind::Compendium {
                entry_id,
                release_id,
                revision,
            } => {
                super::super::compendium_title(tx, campaign, actor, &entry_id, release_id, revision)
                    .await?
                    .ok_or_else(Problem::missing)
                    .map(drop)
            }
            ReferenceKind::Publication { publication_id } => {
                super::super::publication_title(tx, campaign, actor, publication_id)
                    .await?
                    .ok_or_else(Problem::missing)
                    .map(drop)
            }
        };
        if let Err(error) = result {
            if error.status.is_server_error() {
                return Err(error);
            }
            issues.push(json!({"nodeId":reference.node_id,"severity":"error","code":"invalid_reference","message":"Il riferimento o la sua revisione non è disponibile per questo blocco."}));
        }
    }
    if issues.is_empty() {
        Ok(Ok(graph))
    } else {
        Ok(Err(issues))
    }
}
