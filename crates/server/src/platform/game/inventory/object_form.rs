use super::*;

pub(in crate::platform) async fn targets(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &GameActor,
    character: Uuid,
) -> Result<Vec<Value>> {
    let rows: Vec<Uuid> = sqlx::query_scalar(
        "SELECT i.id FROM grimoria.inventory_items i
         JOIN grimoria.inventory_deposits d ON (d.campaign_id,d.id)=(i.campaign_id,i.deposit_id)
         WHERE i.campaign_id=$1 AND i.quantity=1 AND d.available AND NOT d.returned
           AND d.audience<>'hidden' AND ($2 OR EXISTS (
                SELECT FROM grimoria.inventory_deposit_access a
                WHERE a.deposit_id=d.id AND a.character_id=$3 AND a.joined_at=$4))
           AND NOT EXISTS (SELECT FROM grimoria.combat_summons s WHERE s.campaign_id=i.campaign_id
              AND s.transformed_item_id=i.id AND s.ended_at IS NULL)
         ORDER BY i.acquired_at,i.id",
    )
    .bind(campaign)
    .bind(actor.is_dm)
    .bind(character)
    .bind(actor.joined_at)
    .fetch_all(&mut **tx)
    .await?;
    let mut result = Vec::with_capacity(rows.len());
    for id in rows {
        let item = item::load(tx, campaign, id).await?;
        let visible = secret::view_item(tx, campaign, actor, &item).await?;
        result.push(json!({"kind":"object","id":id,"revision":item.revision,
            "name":visible["apparentName"].as_str().or(visible["name"].as_str()).unwrap_or("Oggetto")}));
    }
    Ok(result)
}

pub(in crate::platform) struct GroundObject {
    pub deposit: Uuid,
    pub context: String,
}

/// The caller holds the Inventory campaign write lock until the binding is persisted.
pub(in crate::platform) async fn select(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    object: Uuid,
    revision: i32,
) -> Result<GroundObject> {
    let item = item::load(tx, campaign, object).await?;
    require_available(tx, campaign, object).await?;
    item.matches(revision)?;
    if item.quantity != 1
        || super::super::effects::suppression::magical_item(&item.definition)
        || item
            .definition
            .pointer("/reference/entryId")
            .and_then(Value::as_str)
            .is_some_and(|id| id.starts_with("magic-item."))
    {
        return Err(Problem::conflict(
            "Scegli un esemplare non magico e singolo.",
        ));
    }
    let deposit = item
        .deposit_id
        .ok_or_else(|| Problem::conflict("L’oggetto deve essere a terra."))?;
    let context = sqlx::query_scalar(
        "SELECT context FROM grimoria.inventory_deposits
         WHERE (campaign_id,id)=($1,$2) AND available AND NOT returned AND audience<>'hidden'",
    )
    .bind(campaign)
    .bind(deposit)
    .fetch_optional(&mut **tx)
    .await?
    .ok_or_else(Problem::missing)?;
    sqlx::query(
        "UPDATE grimoria.inventory_items SET revision=revision+1 WHERE (campaign_id,id)=($1,$2)",
    )
    .bind(campaign)
    .bind(object)
    .execute(&mut **tx)
    .await?;
    Ok(GroundObject { deposit, context })
}

pub(super) async fn require_available(tx: &mut Tx<'_>, campaign: Uuid, item: Uuid) -> Result<()> {
    let active: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT FROM grimoria.combat_summons
         WHERE campaign_id=$1 AND transformed_item_id=$2 AND ended_at IS NULL)",
    )
    .bind(campaign)
    .bind(item)
    .fetch_one(&mut **tx)
    .await?;
    if active {
        return Err(Problem::conflict(
            "L’oggetto è ancora nella forma di creatura.",
        ));
    }
    Ok(())
}

pub(super) async fn require_deposit_returnable(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    deposit: Uuid,
) -> Result<()> {
    let active: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT FROM grimoria.combat_summons s
         JOIN grimoria.inventory_items i ON (i.campaign_id,i.id)=(s.campaign_id,s.transformed_item_id)
         WHERE s.campaign_id=$1 AND i.deposit_id=$2 AND s.ended_at IS NULL)",
    ).bind(campaign).bind(deposit).fetch_one(&mut **tx).await?;
    if active {
        return Err(Problem::conflict(
            "Il deposito contiene un oggetto ancora trasformato.",
        ));
    }
    Ok(())
}

pub(in crate::platform) async fn notify_deposit(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    deposit: Uuid,
) -> Result<()> {
    let audience = super::deposit::audience_accounts(tx, campaign, deposit).await?;
    super::deposit::notify(tx, campaign, audience).await
}

pub(in crate::platform) async fn notify_returns(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    forms: &[Uuid],
) -> Result<()> {
    let deposits: Vec<Uuid> = sqlx::query_scalar(
        "SELECT DISTINCT i.deposit_id FROM grimoria.combat_summons s
         JOIN grimoria.inventory_items i ON (i.campaign_id,i.id)=(s.campaign_id,s.transformed_item_id)
         WHERE s.campaign_id=$1 AND s.id=ANY($2) AND s.ended_at IS NOT NULL AND i.deposit_id IS NOT NULL",
    ).bind(campaign).bind(forms).fetch_all(&mut **tx).await?;
    for deposit in deposits {
        notify_deposit(tx, campaign, deposit).await?;
    }
    Ok(())
}
