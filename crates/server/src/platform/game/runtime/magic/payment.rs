use super::*;

pub(super) async fn apply(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &GameActor,
    sheet: &mut LockedSheet,
    combat: Option<&mut AbilityCombat>,
    choice: &Selection,
    plan: &preview::Preview,
) -> Result<Value> {
    let character = sheet.character_id;
    let access = sheet.playable(tx).await?;
    let permissions = policy::effective(tx, campaign, actor, &access).await?;
    let mut costs = BTreeMap::<Uuid, u32>::new();
    if plan.option.cost > 0 {
        costs.insert(
            plan.option.resource_id.ok_or_else(Problem::internal)?,
            plan.option.cost,
        );
    }
    for &(id, amount) in &plan.extra_cost {
        *costs.entry(id).or_default() += amount;
    }
    let mut ledger = spend(tx, campaign, actor, sheet, &permissions, &costs).await?;
    let mut quantities = BTreeMap::new();
    if plan.option.consume_item {
        quantities.insert(plan.option.item_id.ok_or_else(Problem::internal)?, 1);
    }
    if let Some((id, count)) = plan.material_cost {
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
    if plan.material_cost.is_some() || plan.option.item_id.is_some() {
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
    Ok(json!(ledger))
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
            equipment::apply_balance(
                tx,
                campaign,
                actor,
                character,
                id,
                BalanceChange::Spend(amount),
            )
            .await?
            .ok_or_else(Problem::missing)?
        };
        ledger.push(json!({"kind":"resource","before":before,"after":after}));
    }
    Ok(ledger)
}
