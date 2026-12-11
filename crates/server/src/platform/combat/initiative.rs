use super::{model::*, *};

pub(super) async fn request(
    tx: &mut Tx<'_>,
    scope: &Scope<'_>,
    s: &mut Stored,
    p: &Value,
) -> Result<()> {
    if s.enc.phase != Phase::Preparation {
        return Err(Problem::conflict("L’iniziativa è già stata richiesta."));
    }
    let viewers = projection::viewers(tx, scope.campaign).await?;
    let chars: Vec<_> = viewers
        .iter()
        .filter(|v| projection::enrolled(s, v))
        .map(|v| v.character)
        .collect();
    if chars.is_empty() {
        return Err(Problem::bad(
            "Seleziona almeno un personaggio attivo per il tiro fisico.",
        ));
    }
    options::require_module_tx(tx, scope.campaign, "rtdungeon").await?;
    let input = decode(json!({
        "protocolVersion": 1,
        "commandId": Uuid::new_v4(),
        "expectedMembershipEpoch": scope.actor.membership_epoch,
        "recipients": chars,
        "kind": "initiative",
        "label": "Tira iniziativa",
        "instructions": "Comunica il totale del tiro fisico, incluso il modificatore.",
        "mode": p.get("mode").cloned().unwrap_or(json!("normal")),
        "adjustment": p.get("adjustment").cloned().unwrap_or(json!(0)),
        "notice": {"mode":"forced_dialog","priority":45,"dismissible":true,"deferrable":true}
    }))?;
    let result = narrative_rolls::create_tx(tx, scope.campaign, scope.actor, input).await?;
    s.roll = Some(required(&result, "id")?);
    s.enc.phase = Phase::Initiative;
    Ok(())
}
pub(super) async fn retire(tx: &mut Tx<'_>, campaign: Uuid, s: &Stored) -> Result<()> {
    if let Some(roll) = s.roll {
        let targets: Vec<(Uuid, Uuid)> = sqlx::query_as(
            "SELECT account_id,character_id FROM grimoria.narrative_roll_targets
             WHERE roll_id=$1 AND status='pending' ORDER BY account_id",
        )
        .bind(roll)
        .fetch_all(&mut **tx)
        .await?;
        for (owner, cid) in targets {
            narrative_rolls::retire_run_rolls(tx, campaign, owner, cid, &[roll]).await?;
        }
    }
    Ok(())
}
// Acquired before locking a roll target. Combat commands use the same order.
pub(in crate::platform) async fn lock_roll(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    roll: Uuid,
) -> Result<Option<Uuid>> {
    Ok(sqlx::query_scalar(
        "SELECT id FROM grimoria.combat_encounters WHERE campaign_id=$1 AND roll_id=$2 FOR UPDATE",
    )
    .bind(campaign)
    .bind(roll)
    .fetch_optional(&mut **tx)
    .await?)
}
pub(in crate::platform) async fn answered(
    tx: &mut Tx<'_>,
    scope: &Scope<'_>,
    id: Uuid,
    roll: Uuid,
    cid: Uuid,
    total: Option<i32>,
) -> Result<()> {
    let mut s = load(tx, scope.campaign, Some(id), true)
        .await?
        .ok_or_else(Problem::missing)?;
    if s.roll != Some(roll) || s.enc.phase != Phase::Initiative {
        return Err(Problem::conflict("La raccolta dell’iniziativa è conclusa."));
    }
    let before = s.clone();
    let row = s
        .enc
        .participants
        .iter()
        .find(|p| uid(p, "characterId") == Some(cid))
        .and_then(|p| uid(p, "rowId"))
        .ok_or_else(Problem::missing)?;
    s.enc.row_mut(row)?.total = total;
    s.enc.sort();
    summons::order_followers(&mut s.enc);
    s.persist(tx).await?;
    scope
        .log(
            tx,
            &s,
            "combat.initiative.result",
            json!({"rowId":row,"total":total}),
        )
        .await?;
    projection::notify(tx, scope.campaign, Some(&before), Some(&s)).await
}
