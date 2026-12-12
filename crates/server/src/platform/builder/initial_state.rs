use std::collections::BTreeMap;

use grimoria_compendium::builder::{
    AppliedGrant, Benefit, BuilderResult, DerivedResource, EntryRef,
};
use serde_json::{Value, json};
use uuid::Uuid;

use super::catalog::{ResolvedCatalog, ResolvedEntry};
use crate::platform::{Problem, Result};

pub(super) fn resource_kind(resource: &DerivedResource) -> &'static str {
    match resource.spell_level {
        None => "custom",
        Some(_) if resource.key.starts_with("pact-magic.") => "pactSlot",
        Some(_) => "spellSlot",
    }
}

pub(super) fn resource_row(
    catalog: &ResolvedCatalog,
    resource: &DerivedResource,
    id: Uuid,
    current: u64,
) -> Value {
    let name = resource
        .entry
        .as_ref()
        .and_then(|reference| catalog.find(reference))
        .map_or_else(
            || resource.key.as_str(),
            |entry| entry.metadata.name.as_str(),
        );
    json!({
        "id": id, "key": resource.key, "kind": resource_kind(resource), "name": name,
        "slotLevel": resource.spell_level, "current": current, "maximum": resource.maximum,
        "reference": resource.entry,
    })
}

pub(super) fn inventory_row(entry: &ResolvedEntry, quantity: u64) -> Value {
    json!({
        "id": Uuid::new_v4(), "name": entry.metadata.name, "description": "",
        "quantity": quantity, "reference": entry.metadata.reference,
    })
}

pub(super) fn granted_inventory_row(
    catalog: &ResolvedCatalog,
    entry: &ResolvedEntry,
    quantity: u64,
    grant: &AppliedGrant,
) -> Result<Value> {
    let mut row = inventory_row(entry, quantity);
    if entry.engine.operational.provider
        && let Some(path) = &grant.grant_path
    {
        let source = catalog.find(&grant.source).ok_or_else(Problem::internal)?;
        row["grantCustody"] = json!({
            "sourceReleaseId":source.release_id,"sourceEntryId":grant.source.entry_id,"path":path,
        });
    }
    Ok(row)
}

pub(super) fn guided(
    level: i16,
    result: &BuilderResult,
    catalog: &ResolvedCatalog,
) -> Result<Value> {
    let hp = result
        .stats
        .values
        .get("hp.maximum")
        .and_then(|statistic| {
            let value = statistic.value;
            (value.fract() == 0.0 && (1.0..=f64::from(u32::MAX)).contains(&value))
                .then_some(value as u32)
        })
        .ok_or_else(|| Problem::bad("I PF iniziali non risultano dalle scelte di costruzione."))?;

    let resources: Vec<_> = result
        .stats
        .resources
        .iter()
        .map(|resource| resource_row(catalog, resource, Uuid::new_v4(), resource.maximum))
        .collect();
    let mut quantities = BTreeMap::<&EntryRef, u64>::new();
    let mut items = Vec::new();
    for grant in &result.grants {
        if let Benefit::Entry { entry, quantity } = &grant.benefit {
            // The starter part of the wallet has already been charged. Keep
            // coins granted at later starting levels in their denominations.
            if grant.level == 1
                && result
                    .shop
                    .as_ref()
                    .is_some_and(|shop| shop.granted_coins.contains(entry))
            {
                continue;
            }
            if grant.grant_path.is_some()
                && let Some(resolved) = catalog.find(entry)
                && resolved.engine.operational.provider
                && matches!(
                    resolved.metadata.kind.as_str(),
                    "item" | "equipment" | "weapon" | "armor" | "shield" | "magic-item"
                )
            {
                items.push(granted_inventory_row(catalog, resolved, *quantity, grant)?);
                continue;
            }
            let count = quantities.entry(entry).or_default();
            *count = count.checked_add(*quantity).ok_or_else(Problem::internal)?;
        }
    }
    let mut coins = BTreeMap::from([("cp", 0u64), ("sp", 0), ("ep", 0), ("gp", 0), ("pp", 0)]);
    if let Some(shop) = &result.shop {
        for (coin, quantity) in &shop.coins {
            coins.insert(coin.symbol(), *quantity);
        }
        for purchase in &shop.purchases {
            let count = quantities.entry(&purchase.entry).or_default();
            *count = count
                .checked_add(purchase.quantity)
                .ok_or_else(Problem::internal)?;
        }
    }
    for (reference, quantity) in quantities {
        let entry = catalog.find(reference).ok_or_else(Problem::internal)?;
        match entry.metadata.kind.as_str() {
            "item" | "equipment" | "weapon" | "armor" | "shield" | "magic-item" => {
                items.push(inventory_row(entry, quantity))
            }
            "currency" => {
                if let Some(balance) = result
                    .standard_coins
                    .get(reference)
                    .and_then(|coin| coins.get_mut(coin.symbol()))
                {
                    *balance = balance
                        .checked_add(quantity)
                        .ok_or_else(Problem::internal)?;
                } else {
                    items.push(inventory_row(entry, quantity));
                }
            }
            _ => {}
        }
    }
    Ok(json!({
        "level": level, "hitPoints":{"current":hp,"maximum":hp,"temporary":0},
        "resources":resources, "coins":coins, "items":items, "effects":[], "corrections":[],
    }))
}
