use grimoria_compendium::{builder::EntryRef, rules::Truth};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

use super::{
    GameActor, LockedSheet, Mutation, PrivateState, Problem, Result, RuntimeAction, Tx, activation,
    policy::Effective,
    resources::{
        self, BalanceChange, Conversion, ConversionId, Pool, acquired, entry_reference,
        same_reference,
    },
    rest,
};
use crate::platform::{
    builder::storage::SheetReference,
    combat::{AbilityCombat, AbilityTurn},
};

#[derive(Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Trigger {
    SpendSpellSlot,
    BonusAction,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
enum Rearm {
    ShortOrLong,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Target {
    target: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Definition {
    version: u8,
    resource: Target,
    trigger: Trigger,
    rearm: Option<Rearm>,
}

#[derive(sqlx::FromRow)]
struct LinkedDeclaration {
    release_id: Uuid,
    entry_id: String,
    target_release_id: Uuid,
    target_entry_id: String,
    declaration: Value,
}

pub(super) struct Recovery<'a> {
    source: &'a SheetReference,
    resource: &'a Pool,
    trigger: Trigger,
}

pub(super) async fn qualified<'a>(
    tx: &mut Tx<'_>,
    sheet: &LockedSheet,
    references: &'a [SheetReference],
    pools: &'a [Pool],
) -> Result<Vec<Recovery<'a>>> {
    let pins: Vec<_> = references
        .iter()
        .filter(|pin| pin.kind == "feature" && acquired(pin, &sheet.report).is_some())
        .collect();
    if pins.is_empty() {
        return Ok(Vec::new());
    }
    let rows: Vec<LinkedDeclaration> = sqlx::query_as(
        "SELECT e.release_id, e.entry_id, link.target_release_id, link.target_entry_id,
                e.entry#>'{data,resourceRecovery}' AS declaration
         FROM unnest($1::uuid[], $2::text[]) AS p(release_id,entry_id)
         JOIN grimoria.catalog_entries e USING(release_id,entry_id)
         JOIN grimoria.catalog_relations link USING(release_id,entry_id)
         WHERE link.kind='/resourceRecovery/resource/target'
         ORDER BY e.entry_id, e.release_id",
    )
    .bind(pins.iter().map(|pin| pin.release_id).collect::<Vec<_>>())
    .bind(pins.iter().map(|pin| &pin.entry_id).collect::<Vec<_>>())
    .fetch_all(&mut **tx)
    .await?;
    Ok(rows
        .into_iter()
        .filter_map(|row| {
            let definition: Definition = serde_json::from_value(row.declaration).ok()?;
            if definition.version != 1
                || definition.resource.target != row.target_entry_id
                || (definition.trigger == Trigger::BonusAction) != definition.rearm.is_some()
            {
                return None;
            }
            let source = pins
                .iter()
                .copied()
                .find(|pin| pin.release_id == row.release_id && pin.entry_id == row.entry_id)?;
            let target = references.iter().find(|pin| {
                pin.release_id == row.target_release_id
                    && pin.entry_id == row.target_entry_id
                    && matches!(pin.kind.as_str(), "resource" | "feature")
            })?;
            let resource = pools
                .iter()
                .find(|pool| pool.kind == "custom" && pool.derives_from(target))?;
            Some(Recovery {
                source,
                resource,
                trigger: definition.trigger,
            })
        })
        .collect())
}

pub(super) fn slot_conversions(recoveries: &[Recovery<'_>], pools: &[Pool]) -> Vec<Conversion> {
    recoveries
        .iter()
        .filter(|row| row.trigger == Trigger::SpendSpellSlot && row.resource.recoverable() > 0)
        .flat_map(|row| {
            pools
                .iter()
                .filter(|pool| pool.slot() && pool.current > 0)
                .map(|pool| Conversion {
                    id: ConversionId::SlotToResource,
                    source: entry_reference(row.source),
                    from_resource_id: pool.id,
                    to_resource_id: row.resource.id,
                    option_id: None,
                    amounts: None,
                    frequency: None,
                    requires_turn_attestation: None,
                    expected_turn: None,
                })
        })
        .collect()
}

fn same_source(first: &EntryRef, second: &EntryRef) -> bool {
    first.pack_id == second.pack_id && first.entry_id == second.entry_id
}

fn used(private: &PrivateState, source: &EntryRef) -> bool {
    private
        .resource_recovery_used
        .iter()
        .any(|entry| same_source(entry, source))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct BonusView {
    source: EntryRef,
    name: String,
    resource_id: Uuid,
    expended: bool,
    can_rearm: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    blocked_reason: Option<&'static str>,
    expected_turn: Option<AbilityTurn>,
    confirm_bonus_action: bool,
}

pub(super) async fn bonus_views(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &GameActor,
    sheet: &LockedSheet,
    private: &PrivateState,
    permissions: &Effective,
    recoveries: &[Recovery<'_>],
) -> Result<Vec<BonusView>> {
    let rows = recoveries
        .iter()
        .filter(|row| row.trigger == Trigger::BonusAction);
    if rows.clone().next().is_none() {
        return Ok(Vec::new());
    }
    let allowed = permissions.runtime[&RuntimeAction::ActivateAbility];
    let requirements = activation::incapacitated(&sheet.state)? != Truth::True;
    let combat = AbilityCombat::read(tx, campaign, sheet.character_id, actor, false).await?;
    let in_turn = if let Some(window) = &combat {
        window.bonus_available(tx, campaign, actor).await?
    } else {
        true
    };
    let mut views = Vec::new();
    for row in rows {
        let source = entry_reference(row.source);
        let expended = used(private, &source);
        let blocked_reason = if expended {
            Some("expended")
        } else if row.resource.recoverable() == 0 {
            Some("full")
        } else if !allowed {
            Some("permission")
        } else if !requirements {
            Some("requirements")
        } else if !in_turn {
            Some("combatTurn")
        } else {
            None
        };
        views.push(BonusView {
            source,
            name: row.source.name.clone(),
            resource_id: row.resource.id,
            expended,
            can_rearm: permissions.runtime[&RuntimeAction::CorrectResource] && expended,
            blocked_reason,
            expected_turn: combat.as_ref().map(AbilityCombat::turn),
            confirm_bonus_action: combat.is_none(),
        });
    }
    Ok(views)
}

pub(super) struct BonusCommand<'a> {
    pub source: &'a EntryRef,
    pub expected_turn: Option<AbilityTurn>,
    pub confirmed: bool,
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn apply_bonus(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &GameActor,
    sheet: &mut LockedSheet,
    private: &mut PrivateState,
    references: &[SheetReference],
    mut combat: Option<AbilityCombat>,
    command: BonusCommand<'_>,
) -> Result<Mutation> {
    if used(private, command.source) {
        return Err(Problem::conflict(
            "Hai già usato questa capacità di recupero.",
        ));
    }
    if combat.as_ref().map(AbilityCombat::turn) != command.expected_turn {
        return Err(Problem::conflict(
            "Il turno è cambiato. Controlla l’incontro prima di riprovare.",
        ));
    }
    if activation::incapacitated(&sheet.state)? == Truth::True {
        return Err(Problem::conflict(
            "Il personaggio non può usare un’azione bonus.",
        ));
    }
    let pools = resources::visible_pools(&sheet.state, &sheet.report, references);
    let rows = qualified(tx, sheet, references, &pools).await?;
    let row = rows
        .iter()
        .find(|row| {
            row.trigger == Trigger::BonusAction && same_reference(row.source, command.source)
        })
        .ok_or_else(Problem::missing)?;
    if row.resource.recoverable() == 0 {
        return Err(Problem::conflict("La risorsa è già al massimo."));
    }
    if rest::pending_resource_choice(tx, campaign, sheet, Some(row.resource.id)).await? {
        return Err(Problem::conflict(
            "Completa prima la relativa scelta del riposo.",
        ));
    }
    let action = if let Some(window) = &mut combat {
        window.spend_bonus(tx, campaign, actor).await?
    } else if command.confirmed {
        json!({"after":{"confirmedAtTable":true}})
    } else {
        return Err(Problem::bad(
            "Conferma l’impiego dell’azione bonus al tavolo.",
        ));
    };
    let (before, after) = resources::update_balance(
        &pools,
        &mut sheet.state,
        row.resource.id,
        BalanceChange::Recover(1),
    )?;
    private
        .resource_recovery_used
        .insert(command.source.clone());
    Ok(Mutation::Resources {
        before: json!({"expended":false,"resources":[before],"bonusAction":action["before"]}),
        after: json!({"expended":true,"resources":[after],"bonusAction":action["after"]}),
        update_private: true,
    })
}

pub(super) async fn rearm(
    tx: &mut Tx<'_>,
    sheet: &LockedSheet,
    private: &mut PrivateState,
    references: &[SheetReference],
    source: &EntryRef,
) -> Result<Mutation> {
    let pools = resources::visible_pools(&sheet.state, &sheet.report, references);
    if !qualified(tx, sheet, references, &pools)
        .await?
        .iter()
        .any(|row| row.trigger == Trigger::BonusAction && same_reference(row.source, source))
    {
        return Err(Problem::missing());
    }
    if !used(private, source) {
        return Err(Problem::conflict(
            "La capacità di recupero è già disponibile.",
        ));
    }
    private
        .resource_recovery_used
        .retain(|entry| !same_source(entry, source));
    Ok(Mutation::Private {
        before: json!({"expended":true}),
        after: json!({"expended":false}),
    })
}
