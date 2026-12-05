use grimoria_compendium::rests::RestKind;
use serde_json::{Value, json};
use uuid::Uuid;

use super::{attunement_required, charge_rule, save_runtime, seed};
use crate::platform::game::runtime::resources::{
    self, BalanceChange, Pool, charge_id, read_reference,
};
use crate::platform::{
    Result,
    game::{
        GameActor, Tx,
        inventory::{self, Field, Item},
    },
};

pub(super) fn authorized_pool(item: &Item, name: &str, reveal_reference: bool) -> Option<Pool> {
    if attunement_required(&item.definition) && item.runtime["attuned"] != true {
        return None;
    }
    pool(item, name, reveal_reference)
}

fn pool(item: &Item, name: &str, reveal_reference: bool) -> Option<Pool> {
    resources::inventory_charge_pool(
        item.id,
        name,
        reveal_reference
            .then(|| read_reference(&item.definition["reference"]))
            .flatten(),
        &charge_rule(&item.definition),
        &item.runtime["charges"],
    )
}

async fn visible_pool(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &GameActor,
    item: &Item,
) -> Result<Option<Pool>> {
    if item.runtime["charges"].is_null()
        || !inventory::definition_visible(tx, campaign, actor, item).await?
        || !inventory::has_property_access(tx, campaign, actor, item, Field::Charges).await?
        || !inventory::has_property_access(tx, campaign, actor, item, Field::Mechanics).await?
    {
        return Ok(None);
    }
    if !super::attunement::meets_stored_requirement(tx, campaign, actor, item).await? {
        return Ok(None);
    }
    let name = if inventory::has_property_access(tx, campaign, actor, item, Field::Name).await? {
        item.definition["name"].as_str().unwrap_or("Oggetto")
    } else {
        "Oggetto"
    };
    let reveal_reference = inventory::view_item(tx, campaign, actor, item)
        .await?
        .get("reference")
        .is_some();
    Ok(authorized_pool(item, name, reveal_reference))
}

pub(in crate::platform::game::runtime) async fn inventory_pools(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &GameActor,
    character: Uuid,
) -> Result<Vec<Pool>> {
    let items = inventory::items(tx, campaign, character).await?;
    pools_from(tx, campaign, actor, &items).await
}

pub(in crate::platform::game::runtime) async fn pools_from(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &GameActor,
    items: &[Item],
) -> Result<Vec<Pool>> {
    let mut pools = Vec::new();
    for item in items {
        if let Some(pool) = visible_pool(tx, campaign, actor, item).await? {
            pools.push(pool);
        }
    }
    Ok(pools)
}

pub(in crate::platform) async fn legacy_pool_state(
    tx: &mut Tx<'_>,
    character: Uuid,
    state: &Value,
) -> Result<Value> {
    let seeded = seed::seeded_ids(tx, character).await?;
    Ok(without_seeded_items(character, state, &seeded))
}

pub(super) fn without_seeded_items(
    character: Uuid,
    state: &Value,
    seeded: &std::collections::BTreeSet<Uuid>,
) -> Value {
    let mut projected = state.clone();
    if !seeded.is_empty() {
        projected["items"] = json!(
            resources::rows(&state["items"])
                .enumerate()
                .filter(|(index, row)| !seeded.contains(&seed::legacy_id(character, *index, row)))
                .map(|(_, row)| row)
                .collect::<Vec<_>>()
        );
    }
    projected
}

pub(super) async fn change_balance(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    item: &Item,
    pool: Pool,
    change: BalanceChange,
) -> Result<(Value, Value)> {
    let id = pool.id;
    let mut temporary = json!({"resources":[]});
    let (before, after) = resources::update_balance(&[pool], &mut temporary, id, change)?;
    let mut runtime = item.runtime.clone();
    runtime["charges"] = json!({"current":after["current"],"maximum":after["maximum"]});
    save_runtime(tx, campaign, item.id, &runtime).await?;
    Ok((before, after))
}

pub(in crate::platform::game::runtime) async fn apply_balance(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &GameActor,
    character: Uuid,
    resource_id: Uuid,
    change: BalanceChange,
) -> Result<Option<(Value, Value)>> {
    for item in inventory::items(tx, campaign, character).await? {
        if charge_id(item.id) != resource_id {
            continue;
        }
        if super::is_pearl(&item.definition) && matches!(change, BalanceChange::Spend(_)) {
            if visible_pool(tx, campaign, actor, &item).await?.is_some() {
                return Err(crate::platform::Problem::conflict(
                    "Usa la Perla del Potere dall’inventario e scegli lo slot da recuperare.",
                ));
            }
        } else if let Some(pool) = visible_pool(tx, campaign, actor, &item).await? {
            return Ok(Some(
                change_balance(tx, campaign, &item, pool, change).await?,
            ));
        }
        break;
    }
    Ok(None)
}

pub(in crate::platform::game::runtime) async fn recharge_at_rest(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &GameActor,
    character: Uuid,
    rest: RestKind,
) -> Result<(Vec<Value>, Vec<Value>)> {
    let mut before = Vec::new();
    let mut after = Vec::new();
    for item in inventory::items(tx, campaign, character).await? {
        let Some(pool) = pool(&item, "", false) else {
            continue;
        };
        let amount = pool.rest_recovery(rest);
        if amount == 0 {
            continue;
        }
        let visible = visible_pool(tx, campaign, actor, &item).await?.is_some();
        let (old, new) = change_balance(
            tx,
            campaign,
            &item,
            pool,
            BalanceChange::Recover(amount as u32),
        )
        .await?;
        if visible {
            before.push(old);
            after.push(new);
        }
    }
    Ok((before, after))
}
