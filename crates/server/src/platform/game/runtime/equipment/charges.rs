use grimoria_compendium::rests::RestKind;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

use super::super::{LockedSheet, activation};
use super::{attunement_required, charge_rule, save_runtime, seed};
use crate::platform::game::runtime::resources::{
    self, BalanceChange, Pool, charge_id, read_reference,
};
use crate::platform::{
    Problem, Result,
    game::{
        GameActor, Tx,
        inventory::{self, Field, Item},
        policy,
    },
};

const FACES: [u32; 8] = [3, 4, 6, 8, 10, 12, 20, 100];

#[derive(Clone, Copy, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::platform::game) enum RecoveryEvent {
    Dawn,
    Daily,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct RecoveryRoll {
    count: u32,
    sides: u32,
    bonus: i32,
}

impl RecoveryRoll {
    fn limits(self) -> Option<(u32, u32)> {
        if !(1..=100).contains(&self.count)
            || !FACES.contains(&self.sides)
            || !(-99..=10_000).contains(&self.bonus)
        {
            return None;
        }
        let minimum = self.count.checked_add_signed(self.bonus)?;
        let maximum = (self.count * self.sides).checked_add_signed(self.bonus)?;
        Some((minimum, maximum))
    }

    fn validate(self, total: Option<u32>) -> Result<u32> {
        let (minimum, maximum) = self.limits().ok_or_else(Problem::internal)?;
        total
            .filter(|total| (minimum..=maximum).contains(total))
            .ok_or_else(|| {
                Problem::bad("Il totale del tiro fisico non rientra nell’intervallo della formula.")
            })
    }
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
enum DepletionEffect {
    Destroy,
    DisableCharges,
    Table,
    RecoverCharges,
    ReplaceItem,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct DepletionRoll {
    sides: u32,
    equals: u32,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct LastUse {
    effect: DepletionEffect,
    #[serde(skip_serializing_if = "Option::is_none")]
    roll: Option<DepletionRoll>,
    #[serde(rename = "recoveryRoll", skip_serializing_if = "Option::is_none")]
    recovery: Option<RecoveryRoll>,
    #[serde(skip_serializing_if = "Option::is_none")]
    replacement: Option<super::depletion::Replacement>,
    #[serde(rename = "alternateRecovery", skip_serializing_if = "Option::is_none")]
    alternate_recovery: Option<AlternateRecovery>,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct AlternateRecovery {
    equals: u32,
    roll: RecoveryRoll,
}

impl LastUse {
    fn valid(&self) -> bool {
        let valid_face = self.roll.is_none_or(|roll| {
            FACES.contains(&roll.sides) && (1..=roll.sides).contains(&roll.equals)
        });
        let valid_effect = match self.effect {
            DepletionEffect::RecoverCharges => {
                self.roll.is_some()
                    && self.recovery.and_then(RecoveryRoll::limits).is_some()
                    && self.replacement.is_none()
                    && self.alternate_recovery.is_none()
            }
            DepletionEffect::ReplaceItem => {
                self.roll.is_some()
                    && self.recovery.is_none()
                    && self.replacement.is_some()
                    && self.alternate_recovery.is_none_or(|recovery| {
                        self.roll.is_some_and(|roll| {
                            recovery.equals != roll.equals
                                && (1..=roll.sides).contains(&recovery.equals)
                        }) && recovery.roll.limits().is_some()
                    })
            }
            _ => {
                self.recovery.is_none()
                    && self.replacement.is_none()
                    && self.alternate_recovery.is_none()
            }
        };
        valid_face && valid_effect
    }

    fn requires_resolution(&self) -> bool {
        self.roll.is_some() || matches!(self.effect, DepletionEffect::Table)
    }

    fn recovery_outcome(&self) -> Option<AlternateRecovery> {
        self.recovery
            .zip(self.roll)
            .map(|(roll, trigger)| AlternateRecovery {
                equals: trigger.equals,
                roll,
            })
            .or(self.alternate_recovery)
    }
}

fn recovery_event(rule: &Value) -> Option<RecoveryEvent> {
    serde_json::from_value(rule["recharge"].clone()).ok()
}

enum EventRecovery {
    Rolled(RecoveryRoll),
    Fixed(u32),
}

fn recovery_rule(rule: &Value) -> Option<(RecoveryEvent, EventRecovery)> {
    let event = recovery_event(rule)?;
    let recovery = match (rule.get("amount"), rule.get("recoveryRoll")) {
        (None, Some(value)) => {
            let formula: RecoveryRoll = serde_json::from_value(value.clone()).ok()?;
            formula.limits()?;
            EventRecovery::Rolled(formula)
        }
        (Some(value), None) => {
            let amount = u32::try_from(value.as_u64()?)
                .ok()
                .filter(|amount| *amount > 0)?;
            EventRecovery::Fixed(amount)
        }
        _ => return None,
    };
    Some((event, recovery))
}

fn last_use(value: &Value) -> Option<LastUse> {
    serde_json::from_value::<LastUse>(value.clone())
        .ok()
        .filter(|rule| rule.valid())
}

pub(super) fn recovery_view(item: &Item) -> Option<Value> {
    let (event, recovery) = recovery_rule(&charge_rule(&item.definition))?;
    let latest = last_occurrence(item, event);
    let mut view = json!({
        "event":event,"lastOccurrence":latest,
        "available":!blocked(item) && item.runtime["charges"]["current"].as_u64()
            .zip(item.runtime["charges"]["maximum"].as_u64()).is_some_and(|(current, cap)| current < cap)
    });
    match recovery {
        EventRecovery::Rolled(roll) => {
            let (minimum, maximum) = roll.limits()?;
            view["roll"] = json!(roll);
            view["minimum"] = json!(minimum);
            view["maximum"] = json!(maximum);
        }
        EventRecovery::Fixed(amount) => view["amount"] = json!(amount),
    }
    Some(view)
}

pub(super) fn pending_view(item: &Item) -> Option<Value> {
    let rule = last_use(&item.runtime["lastChargePending"])?;
    let table = matches!(rule.effect, DepletionEffect::Table);
    let recovery = rule.recovery_outcome().and_then(|recovery| {
        let roll = recovery.roll;
        let (minimum, maximum) = roll.limits()?;
        Some(json!({"roll":roll,"trigger":recovery.equals,"minimum":minimum,"maximum":maximum}))
    });
    Some(
        json!({"sides":rule.roll.map(|roll| roll.sides),"table":table,
        "tableRollTrigger":rule.roll.filter(|_| table).map(|roll| roll.equals),"recovery":recovery}),
    )
}

pub(super) fn blocked(item: &Item) -> bool {
    item.runtime["chargeDisabled"] == true || !item.runtime["lastChargePending"].is_null()
}

pub(super) fn authorized_pool(item: &Item, name: &str, reveal_reference: bool) -> Option<Pool> {
    if attunement_required(&item.definition) && item.runtime["attuned"] != true {
        return None;
    }
    pool(item, name, reveal_reference)
}

fn pool(item: &Item, name: &str, reveal_reference: bool) -> Option<Pool> {
    if item.runtime["chargeDisabled"] == true {
        return None;
    }
    let rule = charge_rule(&item.definition);
    let require_attestation =
        rule.get("recoveryRoll").is_some() || recovery_rule(&rule).is_some() || blocked(item);
    resources::inventory_charge_pool(
        item.id,
        name,
        reveal_reference
            .then(|| read_reference(&item.definition["reference"]))
            .flatten(),
        &rule,
        &item.runtime["charges"],
    )
    .map(|pool| {
        if require_attestation {
            pool.without_recovery()
        } else {
            pool
        }
    })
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

pub(super) fn spend_requires_wearing(definition: &Value) -> bool {
    definition
        .pointer("/mechanics/data/charges/spendPresence")
        .and_then(Value::as_str)
        == Some("worn")
}

pub(in crate::platform::game::runtime) fn spend_presence_met(item: &Item) -> bool {
    !spend_requires_wearing(&item.definition) || item.runtime["equipped"] == true
}

pub(super) async fn change_balance(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    item: &Item,
    pool: Pool,
    change: BalanceChange,
) -> Result<(Value, Value)> {
    if blocked(item) {
        return Err(Problem::conflict(
            "Risolvi prima la conseguenza dell’ultima carica.",
        ));
    }
    if matches!(change, BalanceChange::Spend(_)) && !spend_presence_met(item) {
        return Err(Problem::conflict(
            "Indossa l’oggetto prima di spendere le sue cariche.",
        ));
    }
    let rule = charge_rule(&item.definition);
    if let BalanceChange::Correct { maximum, .. } = change
        && !valid_correction(&rule, maximum)
    {
        return Err(Problem::bad(
            "Il massimo supera il limite dichiarato dell’oggetto.",
        ));
    }
    let id = pool.id;
    let mut temporary = json!({"resources":[]});
    let (before, mut after) = resources::update_balance(&[pool], &mut temporary, id, change)?;
    let mut runtime = item.runtime.clone();
    runtime["charges"] = json!({"current":after["current"],"maximum":after["maximum"]});
    let mut destroyed = false;
    if matches!(change, BalanceChange::Spend(_))
        && after["current"] == 0
        && let Some(rule) = last_use(&rule["lastUse"])
    {
        if rule.requires_resolution() {
            runtime["lastChargePending"] = json!(rule);
            after["lastCharge"] = json!("pending");
        } else {
            destroyed = consequence(rule.effect, &mut runtime, &mut after);
        }
    }
    save_charge_state(tx, campaign, item.id, &runtime, destroyed).await?;
    Ok((before, after))
}

pub(super) fn valid_correction(rule: &Value, maximum: u32) -> bool {
    !controls_charges(rule)
        || rule["maximum"]
            .as_u64()
            .is_some_and(|cap| maximum > 0 && u64::from(maximum) <= cap)
}

fn controls_charges(rule: &Value) -> bool {
    rule.get("recoveryRoll").is_some() || rule.get("lastUse").is_some()
}

fn last_occurrence(item: &Item, event: RecoveryEvent) -> u64 {
    let last = &item.runtime["lastChargeRecovery"];
    if last["event"] == json!(event) {
        last["occurrence"].as_u64().unwrap_or_default()
    } else {
        0
    }
}

pub(super) async fn recharge_item(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    item: &Item,
    event: RecoveryEvent,
    occurrence: u32,
    total: Option<u32>,
) -> Result<(Value, Value)> {
    let (declared, recovery) = recovery_rule(&charge_rule(&item.definition)).ok_or_else(|| {
        Problem::bad("Questo esemplare non prevede una ricarica a un evento dichiarato.")
    })?;
    if event != declared || occurrence == 0 {
        return Err(Problem::bad(
            "Indica l’evento previsto e il suo progressivo.",
        ));
    }
    if u64::from(occurrence) <= last_occurrence(item, event) {
        return Err(Problem::conflict(
            "L’evento è già stato registrato per questo esemplare.",
        ));
    }
    let amount = match (recovery, total) {
        (EventRecovery::Rolled(roll), total) => roll.validate(total)?,
        (EventRecovery::Fixed(amount), None) => amount,
        (EventRecovery::Fixed(_), Some(_)) => {
            return Err(Problem::bad(
                "Questa ricarica usa il valore fisso della fonte.",
            ));
        }
    };
    let pool = pool(item, "", false)
        .filter(|pool| pool.current < pool.maximum && !blocked(item))
        .ok_or_else(|| Problem::conflict("L’esemplare non può recuperare cariche."))?;
    let mut runtime = item.runtime.clone();
    let next = pool
        .current
        .saturating_add(u64::from(amount))
        .min(pool.maximum);
    runtime["charges"]["current"] = json!(next);
    runtime["lastChargeRecovery"] = json!({"event":event,"occurrence":occurrence});
    save_runtime(tx, campaign, item.id, &runtime).await?;
    let mut after = json!({"itemId":item.id,"charges":runtime["charges"],"event":event,"occurrence":occurrence});
    if let Some(total) = total {
        after["physicalTotal"] = json!(total);
    } else {
        after["fixedAmount"] = json!(amount);
    }
    Ok((
        json!({"itemId":item.id,"charges":item.runtime["charges"]}),
        after,
    ))
}

pub(super) async fn resolve_last_charge(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    item: &Item,
    total: Option<u32>,
    recovery_total: Option<u32>,
    table_outcome: Option<&str>,
) -> Result<(Value, Value)> {
    let rule = last_use(&item.runtime["lastChargePending"])
        .ok_or_else(|| Problem::conflict("L’esemplare non ha un’ultima carica da risolvere."))?;
    let triggered = match (rule.roll, total) {
        (None, None) => true,
        (Some(roll), Some(total)) if (1..=roll.sides).contains(&total) => total == roll.equals,
        _ => {
            return Err(Problem::bad(
                "Inserisci il risultato del dado fisico previsto.",
            ));
        }
    };
    let mut runtime = item.runtime.clone();
    runtime
        .as_object_mut()
        .ok_or_else(Problem::internal)?
        .remove("lastChargePending");
    let mut after = json!({"itemId":item.id,"lastCharge":"intact","physicalTotal":total});
    if triggered && matches!(rule.effect, DepletionEffect::Table) {
        let outcome = table_outcome
            .map(str::trim)
            .filter(|text| (1..=500).contains(&text.chars().count()))
            .ok_or_else(|| Problem::bad("Registra l’esito deciso al tavolo."))?;
        after["_dmReason"] = json!(outcome);
    } else if table_outcome.is_some() {
        return Err(Problem::bad(
            "Questo risultato del dado non richiede un esito al tavolo.",
        ));
    }
    if let Some(recovery) = rule
        .recovery_outcome()
        .filter(|recovery| Some(recovery.equals) == total)
    {
        let amount = recovery.roll.validate(recovery_total)?;
        let maximum = item.runtime["charges"]["maximum"]
            .as_u64()
            .ok_or_else(Problem::internal)?;
        if item.runtime["charges"]["current"] != 0 {
            return Err(Problem::conflict("Il saldo dell’esemplare è cambiato."));
        }
        runtime["charges"]["current"] = json!(u64::from(amount).min(maximum));
        after["charges"] = runtime["charges"].clone();
        after["recoveryTotal"] = json!(amount);
        after["lastCharge"] = json!(DepletionEffect::RecoverCharges);
    } else if recovery_total.is_some() {
        return Err(Problem::bad(
            "Questo risultato del dado non prevede un tiro di recupero.",
        ));
    }
    if triggered && let Some(replacement) = rule.replacement {
        let new_charges = super::depletion::replace(tx, campaign, item, replacement).await?;
        after["charges"] = new_charges;
        after["lastCharge"] = json!(DepletionEffect::ReplaceItem);
        return Ok((json!({"itemId":item.id,"lastCharge":"pending"}), after));
    }
    let destroyed = triggered && consequence(rule.effect, &mut runtime, &mut after);
    save_charge_state(tx, campaign, item.id, &runtime, destroyed).await?;
    Ok((json!({"itemId":item.id,"lastCharge":"pending"}), after))
}

fn consequence(effect: DepletionEffect, runtime: &mut Value, after: &mut Value) -> bool {
    after["lastCharge"] = json!(effect);
    match effect {
        DepletionEffect::Destroy => {
            runtime["equipped"] = json!(false);
            runtime["attuned"] = json!(false);
            after["quantity"] = json!(0);
            true
        }
        DepletionEffect::DisableCharges => {
            runtime["chargeDisabled"] = json!(true);
            false
        }
        DepletionEffect::Table | DepletionEffect::RecoverCharges | DepletionEffect::ReplaceItem => {
            false
        }
    }
}

async fn save_charge_state(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    item: Uuid,
    runtime: &Value,
    destroyed: bool,
) -> Result<()> {
    if destroyed {
        sqlx::query("UPDATE grimoria.inventory_items SET quantity=0,runtime=$3,revision=revision+1 WHERE campaign_id=$1 AND id=$2")
            .bind(campaign).bind(item).bind(runtime).execute(&mut **tx).await?;
        Ok(())
    } else {
        save_runtime(tx, campaign, item, runtime).await
    }
}

pub(in crate::platform::game::runtime) async fn require_item_charge_use(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &GameActor,
    sheet: &LockedSheet,
) -> Result<()> {
    let access = sheet.playable(tx).await?;
    let permissions = policy::effective(tx, campaign, actor, &access).await?;
    if !permissions.inventory[&policy::InventoryAction::Use] {
        return Err(Problem::forbidden());
    }
    Ok(())
}

pub(in crate::platform::game::runtime) async fn apply_balance(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &GameActor,
    sheet: &mut LockedSheet,
    resource_id: Uuid,
    change: BalanceChange,
) -> Result<Option<(Value, Value)>> {
    for item in inventory::items(tx, campaign, sheet.character_id).await? {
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
            let spending = matches!(change, BalanceChange::Spend(_));
            if spending || controls_charges(&charge_rule(&item.definition)) {
                require_item_charge_use(tx, campaign, actor, sheet).await?;
            }
            if spending {
                if !crate::platform::game::transformation::equipment_available(
                    &sheet.state,
                    Some(item.id),
                )? {
                    return Err(Problem::conflict("L’oggetto è fuso con la forma corrente."));
                }
                if crate::platform::game::effects::suppression::item_suppressed(
                    &sheet.state,
                    item.id,
                    &item.definition,
                )? {
                    return Err(Problem::conflict(
                        "Le proprietà magiche dell’oggetto sono soppresse.",
                    ));
                }
            }
            let (before, mut after) = change_balance(tx, campaign, &item, pool, change).await?;
            if after["quantity"] == 0 {
                let removed = activation::prune_equipment_activations(
                    tx,
                    campaign,
                    actor,
                    sheet.character_id,
                    &sheet.mode,
                    &sheet.build,
                    &mut sheet.state,
                )
                .await?;
                if removed > 0 {
                    after["abilitiesEnded"] = json!(removed);
                }
            }
            return Ok(Some((before, after)));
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
