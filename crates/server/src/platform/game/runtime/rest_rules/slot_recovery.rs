use super::{Choice, DieAllocation, LockedSheet, RestKind};
use crate::platform::{
    Problem, Result,
    builder::storage::SheetReference,
    game::{
        Tx,
        runtime::{
            PrivateState,
            resources::{
                BalanceChange, Pool, acquired, entry_reference, read_reference, rows,
                same_reference, update_balance, visible_pools,
            },
        },
    },
};
use grimoria_compendium::builder::EntryRef;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use uuid::Uuid;

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
enum Cadence {
    GameDay,
    LongRest,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
enum Attestation {
    StudiedSpellbook,
    Meditated,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Definition {
    version: u8,
    class: ClassTarget,
    max_slot_level: u8,
    cadence: Cadence,
    attestation: Option<Attestation>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ClassTarget {
    target: String,
}

type SourceKey = (String, String);

#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub(in crate::platform::game::runtime) struct Uses {
    game_day: BTreeSet<SourceKey>,
    long_rest: BTreeSet<SourceKey>,
}

impl Uses {
    pub(in crate::platform::game::runtime) fn daily_used(&self) -> bool {
        !self.game_day.is_empty()
    }

    pub(in crate::platform::game::runtime) fn new_game_day(&mut self) {
        self.game_day.clear();
    }

    pub(super) fn long_rest(&mut self) {
        self.long_rest.clear();
    }

    fn for_cadence(&self, cadence: Cadence) -> &BTreeSet<SourceKey> {
        match cadence {
            Cadence::GameDay => &self.game_day,
            Cadence::LongRest => &self.long_rest,
        }
    }

    fn record(&mut self, plan: &Plan) {
        let uses = match plan.cadence {
            Cadence::GameDay => &mut self.game_day,
            Cadence::LongRest => &mut self.long_rest,
        };
        uses.insert(source_key(&plan.source));
    }
}

fn source_key(source: &EntryRef) -> SourceKey {
    // Keep an expended use when a sheet adopts a newer revision of the same feature.
    (source.pack_id.clone(), source.entry_id.clone())
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::platform::game::runtime) struct Plan {
    pub(in crate::platform::game::runtime) source: EntryRef,
    name: String,
    cadence: Cadence,
    #[serde(skip_serializing_if = "Option::is_none")]
    attestation: Option<Attestation>,
    budget: u32,
    slots: Vec<Slot>,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct Slot {
    resource_id: Uuid,
    level: u8,
    recoverable: u64,
}

#[derive(sqlx::FromRow)]
struct LinkedDeclaration {
    release_id: Uuid,
    entry_id: String,
    target_release_id: Uuid,
    target_entry_id: String,
    definition: serde_json::Value,
}

pub(in crate::platform::game::runtime) async fn plans(
    tx: &mut Tx<'_>,
    kind: RestKind,
    sheet: &LockedSheet,
    references: &[SheetReference],
    private: &PrivateState,
) -> Result<Vec<Plan>> {
    if kind != RestKind::Short {
        return Ok(Vec::new());
    }
    let pins: Vec<_> = references
        .iter()
        .filter(|pin| pin.kind == "feature" && acquired(pin, &sheet.report).is_some())
        .collect();
    if pins.is_empty() {
        return Ok(Vec::new());
    }
    let declarations: Vec<LinkedDeclaration> = sqlx::query_as(
        "SELECT e.release_id, e.entry_id, link.target_release_id, link.target_entry_id,
                e.entry#>'{data,slotRecovery}' AS definition
         FROM unnest($1::uuid[], $2::text[]) AS p(release_id,entry_id)
         JOIN grimoria.catalog_entries e USING(release_id,entry_id)
         JOIN grimoria.catalog_relations link USING(release_id,entry_id)
         WHERE link.kind = '/slotRecovery/class/target'
         ORDER BY e.entry_id, e.release_id",
    )
    .bind(pins.iter().map(|pin| pin.release_id).collect::<Vec<_>>())
    .bind(pins.iter().map(|pin| &pin.entry_id).collect::<Vec<_>>())
    .fetch_all(&mut **tx)
    .await?;
    let pools = visible_pools(&sheet.state, &sheet.report, references);
    let classes: Vec<_> = rows(&sheet.build["classes"])
        .filter_map(read_reference)
        .collect();
    let mut plans = Vec::new();
    for row in declarations {
        let Some(pin) = pins
            .iter()
            .find(|pin| pin.release_id == row.release_id && pin.entry_id == row.entry_id)
        else {
            continue;
        };
        let Ok(definition) = serde_json::from_value::<Definition>(row.definition) else {
            continue;
        };
        if definition.version != 1
            || !(1..=9).contains(&definition.max_slot_level)
            || definition.class.target != row.target_entry_id
        {
            continue;
        }
        let source = entry_reference(pin);
        if private
            .slot_recovery_uses
            .for_cadence(definition.cadence)
            .contains(&source_key(&source))
        {
            continue;
        }
        let Some(class) = references.iter().find(|class| {
            class.kind == "class"
                && class.release_id == row.target_release_id
                && class.entry_id == row.target_entry_id
        }) else {
            continue;
        };
        let level = classes
            .iter()
            .filter(|entry| same_reference(class, entry))
            .count();
        let Ok(budget) = u32::try_from(level.div_ceil(2)) else {
            continue;
        };
        let slots = available_slots(&pools, budget, definition.max_slot_level);
        if !slots.is_empty() {
            plans.push(Plan {
                source,
                name: pin.name.clone(),
                cadence: definition.cadence,
                attestation: definition.attestation,
                budget,
                slots,
            });
        }
    }
    Ok(plans)
}

fn available_slots(pools: &[Pool], budget: u32, max_slot_level: u8) -> Vec<Slot> {
    let highest = max_slot_level.min(budget.try_into().unwrap_or(u8::MAX));
    let mut slots: Vec<_> = pools
        .iter()
        .filter(|pool| pool.is_standard_spell_slot(highest))
        .filter_map(|pool| {
            let level = pool.slot_level?;
            let recoverable = pool
                .recoverable()
                .saturating_sub(pool.rest_recovery(RestKind::Short));
            (recoverable > 0).then_some(Slot {
                resource_id: pool.id,
                level,
                recoverable,
            })
        })
        .collect();
    slots.sort_by_key(|slot| (slot.level, slot.resource_id));
    slots
}

pub(in crate::platform::game::runtime) fn refresh(choice: &mut Choice, plans: &[Plan]) -> bool {
    let Choice::RecoverSpellSlots { plan } = choice else {
        return true;
    };
    let Some(current) = plans.iter().find(|current| current.source == plan.source) else {
        return false;
    };
    plan.budget = plan.budget.min(current.budget);
    plan.slots.retain_mut(|offered| {
        let Some(slot) = current
            .slots
            .iter()
            .find(|slot| slot.resource_id == offered.resource_id && slot.level == offered.level)
        else {
            return false;
        };
        offered.recoverable = offered.recoverable.min(slot.recoverable);
        true
    });
    !plan.slots.is_empty()
}

pub(super) fn apply(
    plan: &Plan,
    allocations: &[DieAllocation],
    confirmed: bool,
    sheet: &mut LockedSheet,
    private: &mut PrivateState,
    pools: &[Pool],
) -> Result<()> {
    if plan.attestation.is_some() && !confirmed {
        return Err(Problem::bad(
            "Conferma l’attività richiesta dal privilegio.",
        ));
    }
    if private
        .slot_recovery_uses
        .for_cadence(plan.cadence)
        .contains(&source_key(&plan.source))
    {
        return Err(Problem::conflict("Hai già usato questo privilegio."));
    }
    let invalid = || Problem::bad("Scegli slot spesi entro il budget di recupero.");
    if allocations.is_empty() || allocations.len() > plan.slots.len() {
        return Err(invalid());
    }
    let mut seen = BTreeSet::new();
    let mut remaining = plan.budget;
    for allocation in allocations {
        let slot = plan
            .slots
            .iter()
            .find(|slot| slot.resource_id == allocation.resource_id)
            .ok_or_else(invalid)?;
        if !seen.insert(slot.resource_id)
            || allocation.amount == 0
            || u64::from(allocation.amount) > slot.recoverable
        {
            return Err(invalid());
        }
        remaining = allocation
            .amount
            .checked_mul(u32::from(slot.level))
            .and_then(|spent| remaining.checked_sub(spent))
            .ok_or_else(invalid)?;
    }
    for allocation in allocations {
        update_balance(
            pools,
            &mut sheet.state,
            allocation.resource_id,
            BalanceChange::Recover(allocation.amount),
        )?;
    }
    private.slot_recovery_uses.record(plan);
    Ok(())
}
