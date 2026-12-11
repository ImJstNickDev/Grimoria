use super::*;

pub(super) async fn apply(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &GameActor,
    sheet: &mut LockedSheet,
    combat: Option<&mut AbilityCombat>,
    choice: &Selection,
    plan: &preview::Preview,
) -> Result<(Value, Option<PrivateState>)> {
    let character = sheet.character_id;
    let access = sheet.playable(tx).await?;
    let permissions = policy::effective(tx, campaign, actor, &access).await?;
    if plan.option.resource_id.is_none() && plan.option.cost > 0 {
        return Err(Problem::internal());
    }
    let costs = totals(plan.option.costs().chain(plan.extra_cost.iter().copied()))?;
    let mut ledger = spend(tx, campaign, actor, sheet, &permissions, &costs).await?;
    if plan.target_check.is_some() && !permissions.runtime[&RuntimeAction::SpendResource] {
        return Err(Problem::forbidden());
    }
    let private = if let Some(debit) = plan
        .target_check
        .as_ref()
        .and_then(|check| check.debit.as_ref())
    {
        Some(target_usage::spend(tx, character, debit).await?)
    } else {
        None
    };
    let mut quantities = BTreeMap::new();
    if plan.option.consume_item {
        quantities.insert(plan.option.item_id.ok_or_else(Problem::internal)?, 1);
    }
    for (&id, &count) in &plan.material_costs {
        *quantities.entry(id).or_default() += count;
    }
    for (id, count) in quantities {
        if !permissions.inventory[&policy::InventoryAction::Use] {
            return Err(Problem::forbidden());
        }
        let (before, after) =
            inventory::consume_for_cast(tx, campaign, character, id, count).await?;
        ledger.push(json!({"kind":"inventory","id":id,"before":before,"after":after}));
    }
    if !plan.material_costs.is_empty() || plan.option.item_id.is_some() {
        changed_for_character(tx, campaign, sheet.account_id, "inventory.changed").await?;
    }
    if let Some(window) = combat
        && let Some(pool) = preview::selected_pool(&plan.option, choice)?
    {
        let payment = window
            .spell_payment(tx, campaign, actor, pool, choice.recorded_action, true)
            .await?;
        ledger.push(json!({"kind":"turn","payment":payment}));
    }
    Ok((json!(ledger), private))
}

pub(super) fn totals(
    payments: impl IntoIterator<Item = (Uuid, u32)>,
) -> Result<BTreeMap<Uuid, u32>> {
    let mut costs = BTreeMap::<Uuid, u32>::new();
    for (id, amount) in payments {
        let cost = costs.entry(id).or_default();
        *cost = cost.checked_add(amount).ok_or_else(|| {
            Problem::conflict("Il costo complessivo supera il limite della riserva.")
        })?;
    }
    Ok(costs)
}

pub(super) async fn spend(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &GameActor,
    sheet: &mut LockedSheet,
    permissions: &policy::Effective,
    costs: &BTreeMap<Uuid, u32>,
) -> Result<Vec<Value>> {
    if costs.is_empty() {
        return Ok(vec![]);
    }
    if !permissions.runtime[&RuntimeAction::SpendResource] {
        return Err(Problem::forbidden());
    }
    let character = sheet.character_id;
    let pins = sheet_references(tx, campaign, actor.account_id, actor.is_dm, character).await?;
    let pools = resources::visible_pools(&sheet.state, &sheet.report, &pins);
    let mut ledger = Vec::new();
    for (&id, &amount) in costs {
        if rest::pending_resource_choice(tx, campaign, sheet, Some(id)).await? {
            return Err(Problem::conflict(
                "Completa la scelta di riposo per questa risorsa.",
            ));
        }
        let (before, after) = if pools.iter().any(|pool| pool.id == id) {
            resources::update_balance(&pools, &mut sheet.state, id, BalanceChange::Spend(amount))?
        } else {
            if !permissions.inventory[&policy::InventoryAction::Use] {
                return Err(Problem::forbidden());
            }
            equipment::apply_balance(tx, campaign, actor, sheet, id, BalanceChange::Spend(amount))
                .await?
                .ok_or_else(Problem::missing)?
        };
        ledger.push(json!({"kind":"resource","before":before,"after":after}));
    }
    Ok(ledger)
}

pub(super) async fn settle_material(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &GameActor,
    sheet: &mut LockedSheet,
    choice: &Selection,
    preview: &mut Value,
    command: Uuid,
) -> Result<()> {
    let character = sheet.character_id;
    if let Some(item_id) = choice.material_id {
        let access = sheet.playable(tx).await?;
        let rights = policy::effective(tx, campaign, actor, &access).await?;
        if !rights.inventory[&policy::InventoryAction::Use] {
            return Err(Problem::forbidden());
        }
        let inventory = equipment::sheet_items(tx, campaign, character).await?;
        let item = inventory
            .owned()
            .iter()
            .find(|i| i.id == item_id)
            .ok_or_else(Problem::missing)?;
        if !inventory::definition_visible(tx, campaign, actor, item).await?
            || !inventory::has_property_access(
                tx,
                campaign,
                actor,
                item,
                inventory::Field::Reference,
            )
            .await?
        {
            return Err(Problem::missing());
        }
        let count = preview["deferredMaterial"]["quantity"]
            .as_i64()
            .ok_or_else(Problem::internal)?;
        let (before, after) =
            inventory::consume_for_cast(tx, campaign, character, item_id, count).await?;
        preview["payments"].as_array_mut().ok_or_else(Problem::internal)?.push(
            json!({"kind":"inventory","id":item_id,"before":before,"after":after,"commandId":command}));
        changed_for_character(tx, campaign, sheet.account_id, "inventory.changed").await?;
    }
    sheet.revision = save(tx, campaign, character, None, None).await?;
    changed_for_character(tx, campaign, sheet.account_id, "character.sheet_changed").await?;
    preview["deferredMaterial"]["status"] = json!("settled");
    Ok(())
}
