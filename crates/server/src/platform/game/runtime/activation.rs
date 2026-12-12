use grimoria_compendium::{
    builder::{Ability, RuntimeStatistics},
    rules::{
        Action, Context, Definition, Operation as RuleOperation, Stat, TableEvent, Trigger, Truth,
    },
    semantic::equipment_has_tag,
};

use super::*;
use crate::platform::{
    builder::storage::statistics_with_gear,
    combat::{AbilityCombat, AbilityTurn},
    game::{effects, effects::timing::Duration},
};

#[derive(sqlx::FromRow)]
struct CatalogRule {
    release_id: Uuid,
    entry_id: String,
    definition: Value,
    resource_release_id: Option<Uuid>,
    resource_entry_id: Option<String>,
}

struct AbilityRule<'a> {
    source: &'a SheetReference,
    definition: Definition,
    resource: Option<&'a SheetReference>,
}

impl AbilityRule<'_> {
    fn bonus_action(&self) -> bool {
        self.definition.cost.as_ref().and_then(|cost| cost.action) == Some(Action::BonusAction)
    }

    fn pool<'a>(&self, pools: &'a [Pool]) -> Option<&'a Pool> {
        let resource = self.resource?;
        pools.iter().find(|pool| pool.derives_from(resource))
    }
}

async fn declared<'a>(
    tx: &mut Tx<'_>,
    sheet: &LockedSheet,
    references: &'a [SheetReference],
) -> Result<Vec<AbilityRule<'a>>> {
    let acquired: Vec<_> = references
        .iter()
        .filter_map(|pin| resources::acquired(pin, &sheet.report))
        .collect();
    if acquired.is_empty() {
        return Ok(Vec::new());
    }
    let release_ids: Vec<_> = acquired.iter().map(|pin| pin.release_id).collect();
    let entry_ids: Vec<_> = acquired.iter().map(|pin| pin.entry_id.as_str()).collect();
    // The pinned source and the pinned resource must both pass current
    // visibility checks. The embedded target edge fixes the resource release.
    let definitions: Vec<CatalogRule> = sqlx::query_as(
        "SELECT e.release_id, e.entry_id, e.entry #> '{data,rules}' AS definition,
                edge.target_release_id AS resource_release_id,
                edge.target_entry_id AS resource_entry_id
         FROM (SELECT DISTINCT * FROM unnest($1::uuid[], $2::text[]) AS acquired(release_id, entry_id)) p
         JOIN grimoria.catalog_entry_details e USING (release_id, entry_id)
         LEFT JOIN grimoria.catalog_relations edge
           ON (edge.release_id,edge.entry_id)=(e.release_id,e.entry_id)
           AND edge.kind='/rules/cost/resource/target'
         WHERE e.entry #>> '{data,rules,trigger}'='activate'",
    )
    .bind(release_ids)
    .bind(entry_ids)
    .fetch_all(&mut **tx)
    .await?;
    let mut result = Vec::new();
    for row in definitions {
        let source = acquired
            .iter()
            .copied()
            .find(|pin| pin.release_id == row.release_id && pin.entry_id == row.entry_id)
            .ok_or_else(Problem::internal)?;
        let unsupported =
            || Problem::conflict("La revisione acquisita della capacità non è interpretabile.");
        let definition: Definition =
            serde_json::from_value(row.definition).map_err(|_| unsupported())?;
        if definition.trigger != Trigger::Activate {
            return Err(unsupported());
        }
        definition.validate().map_err(|_| unsupported())?;
        let resource = references.iter().find(|pin| {
            Some(pin.release_id) == row.resource_release_id
                && Some(pin.entry_id.as_str()) == row.resource_entry_id.as_deref()
                && pin.kind == "resource"
        });
        result.push(AbilityRule {
            source,
            definition,
            resource,
        });
    }
    result.sort_by(|a, b| {
        a.source
            .name
            .cmp(&b.source.name)
            .then(a.source.entry_id.cmp(&b.source.entry_id))
    });
    Ok(result)
}

struct Facts<'a> {
    gear: Option<&'a [equipment::CombatItem]>,
    equipment_complete: bool,
    incapacitated: Truth,
    statistics: Option<&'a RuntimeStatistics>,
}

impl Context for Facts<'_> {
    fn equipped_tag(&self, tag: &str) -> Truth {
        let Some(gear) = self.gear else {
            return Truth::Unknown;
        };
        if gear
            .iter()
            .any(|item| item.equipped && equipment_has_tag(&item.definition["mechanics"], tag))
        {
            Truth::True
        } else if self.equipment_complete {
            Truth::False
        } else {
            Truth::Unknown
        }
    }

    fn incapacitated(&self) -> Truth {
        self.incapacitated
    }

    fn ability_modifier(&self, ability: Ability) -> Option<i32> {
        self.statistics?
            .values
            .get(&format!("ability.{}.modifier", ability.key()))
            .map(|value| value.value)
            .filter(|value| value.fract() == 0.0 && (-5.0..=10.0).contains(value))
            .map(|value| value as i32)
    }
}

pub(super) fn incapacitated(state: &Value) -> Result<Truth> {
    if effects::activation_incapacitated(state)? {
        return Ok(Truth::True);
    }
    Ok(state
        .pointer("/hitPoints/current")
        .and_then(Value::as_u64)
        .map_or(Truth::Unknown, |hp| Truth::from(hp == 0)))
}

fn requirements(rule: &Definition, facts: &Facts<'_>) -> Truth {
    rule.requires
        .as_ref()
        .map_or(Truth::True, |predicate| predicate.evaluate(facts))
}

fn valid_contributions(rule: &Definition, facts: &Facts<'_>) -> bool {
    rule.contributions.iter().all(|contribution| {
        contribution
            .value
            .as_ref()
            .is_none_or(|value| value.evaluate(facts).is_ok())
    })
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct View {
    reference: EntryRef,
    name: String,
    active: bool,
    can_activate: bool,
    can_end: bool,
    bonus_action: bool,
    confirm_bonus_action: bool,
    confirm_requirements: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    blocked_reason: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    cost: Option<CostView>,
    expected_turn: Option<AbilityTurn>,
    duration_rounds: Option<u32>,
    contributions: Vec<ContributionView>,
    #[serde(skip_serializing_if = "Option::is_none")]
    ends_on_table_event: Option<TableEvent>,
    #[serde(skip_serializing_if = "Option::is_none")]
    current_option: Option<rest_rules::rest_choice::OptionView>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct CostView {
    resource_id: Uuid,
    amount: u32,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ContributionView {
    stat: Stat,
    operation: RuleOperation,
    value: Option<i32>,
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn view(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &GameActor,
    sheet: &LockedSheet,
    references: &[SheetReference],
    inventory: &equipment::SheetItems,
    pools: &[Pool],
    permissions: &BTreeMap<RuntimeAction, bool>,
) -> Result<Vec<View>> {
    let rules = declared(tx, sheet, references).await?;
    if rules.is_empty() {
        return Ok(Vec::new());
    }
    let (inventory_active, gear) = equipment::combat_items(
        tx,
        campaign,
        actor,
        sheet.character_id,
        &sheet.state,
        &sheet.build,
        references,
        inventory,
    )
    .await?;
    let statistics = statistics_with_gear(
        &sheet.mode,
        &sheet.build,
        &sheet.state,
        Some(&sheet.report),
        references,
        inventory_active,
        &gear,
    )?;
    let facts = Facts {
        gear: Some(&gear),
        equipment_complete: sheet.mode != "transcription",
        incapacitated: incapacitated(&sheet.state)?,
        statistics: Some(&statistics),
    };
    let active = effects::active_activations(&sheet.state)?;
    let combat = AbilityCombat::read(tx, campaign, sheet.character_id, actor, false).await?;
    let bonus_available = if let Some(window) = &combat
        && rules.iter().any(AbilityRule::bonus_action)
    {
        window.bonus_available(tx, campaign, actor).await?
    } else {
        true
    };
    let mut views = Vec::with_capacity(rules.len());
    for rule in rules {
        let reference = resources::entry_reference(rule.source);
        let active = active.iter().any(|(source, _)| source == &reference);
        let equipment_requirements = requirements(&rule.definition, &facts);
        let cost = rule.definition.cost.as_ref();
        let pool = rule.pool(pools);
        let pending = if let Some(pool) = pool
            && !active
            && permissions[&RuntimeAction::ActivateAbility]
        {
            rest::pending_resource_choice(tx, campaign, sheet, Some(pool.id)).await?
        } else {
            false
        };
        let mut blocked_reason = None;
        if !active && permissions[&RuntimeAction::ActivateAbility] {
            blocked_reason = if cost.is_some() && !permissions[&RuntimeAction::SpendResource] {
                Some("permission")
            } else if equipment_requirements == Truth::False
                || (rule.bonus_action() && facts.incapacitated == Truth::True)
            {
                Some("requirements")
            } else if !valid_contributions(&rule.definition, &facts) {
                Some("missingStatistic")
            } else if cost.is_some_and(|cost| {
                pending || pool.is_none_or(|pool| pool.current < u64::from(cost.amount))
            }) {
                Some("resource")
            } else if rule.bonus_action() && !bonus_available {
                Some("combatTurn")
            } else {
                None
            };
        }
        let bonus_action = rule.bonus_action();
        let current_option = if rule.source.kind == "trait" {
            rest_rules::rest_choice::current_for_feature(
                tx, campaign, sheet, references, &reference,
            )
            .await?
        } else {
            None
        };
        views.push(View {
            reference,
            name: rule.source.name.clone(),
            active,
            can_activate: !active
                && permissions[&RuntimeAction::ActivateAbility]
                && blocked_reason.is_none(),
            can_end: active && permissions[&RuntimeAction::EndAbility],
            bonus_action,
            confirm_bonus_action: bonus_action && combat.is_none(),
            confirm_requirements: equipment_requirements == Truth::Unknown,
            blocked_reason,
            cost: cost.zip(pool).map(|(cost, pool)| CostView {
                resource_id: pool.id,
                amount: cost.amount,
            }),
            expected_turn: combat.as_ref().map(AbilityCombat::turn),
            duration_rounds: rule.definition.duration_rounds,
            contributions: rule
                .definition
                .contributions
                .iter()
                .map(|contribution| ContributionView {
                    stat: contribution.stat,
                    operation: contribution.operation,
                    value: contribution
                        .value
                        .as_ref()
                        .and_then(|value| value.evaluate(&facts).ok()),
                })
                .collect(),
            ends_on_table_event: rule.definition.ends_on_table_event,
            current_option,
        });
    }
    Ok(views)
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn activate(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &GameActor,
    sheet: &mut LockedSheet,
    access: &CharacterAccess,
    references: &[SheetReference],
    reference: &EntryRef,
    mut combat: Option<AbilityCombat>,
    expected_turn: Option<AbilityTurn>,
    confirm_requirements: bool,
    confirm_bonus_action: bool,
) -> Result<Mutation> {
    let rule = declared(tx, sheet, references)
        .await?
        .into_iter()
        .find(|row| same_reference(row.source, reference))
        .ok_or_else(Problem::missing)?;
    if combat.as_ref().map(AbilityCombat::turn) != expected_turn {
        return Err(Problem::conflict(
            "Il turno è cambiato. Controlla l’incontro prima di riprovare.",
        ));
    }
    if effects::active_activations(&sheet.state)?
        .iter()
        .any(|(source, _)| source == reference)
    {
        return Err(Problem::conflict("Il privilegio è già attivo."));
    }
    let inventory = equipment::sheet_items(tx, campaign, sheet.character_id).await?;
    let (inventory_active, gear) = equipment::combat_items(
        tx,
        campaign,
        actor,
        sheet.character_id,
        &sheet.state,
        &sheet.build,
        references,
        &inventory,
    )
    .await?;
    let statistics = statistics_with_gear(
        &sheet.mode,
        &sheet.build,
        &sheet.state,
        Some(&sheet.report),
        references,
        inventory_active,
        &gear,
    )?;
    let facts = Facts {
        gear: Some(&gear),
        equipment_complete: sheet.mode != "transcription",
        incapacitated: incapacitated(&sheet.state)?,
        statistics: Some(&statistics),
    };
    if requirements(&rule.definition, &facts) == Truth::False
        || (rule.bonus_action() && facts.incapacitated == Truth::True)
    {
        return Err(Problem::conflict(
            "I requisiti del privilegio non sono soddisfatti.",
        ));
    }
    let attest_requirements = requirements(&rule.definition, &facts) == Truth::Unknown;
    if attest_requirements && !confirm_requirements {
        return Err(Problem::bad(
            "Conferma i requisiti del privilegio al tavolo.",
        ));
    }
    if !valid_contributions(&rule.definition, &facts) {
        return Err(Problem::conflict(
            "Completa le statistiche richieste dal privilegio.",
        ));
    }
    let mut before = json!({"active":false});
    let mut after = json!({"active":false});
    if let Some(cost) = &rule.definition.cost {
        if !policy::effective(tx, campaign, actor, access)
            .await?
            .runtime[&RuntimeAction::SpendResource]
        {
            return Err(Problem::forbidden());
        }
        let pools = resources::visible_pools(&sheet.state, &sheet.report, references);
        let pool = rule
            .pool(&pools)
            .ok_or_else(|| Problem::conflict("La risorsa richiesta non è disponibile."))?;
        if rest::pending_resource_choice(tx, campaign, sheet, Some(pool.id)).await? {
            return Err(Problem::conflict(
                "Completa prima la relativa scelta del riposo.",
            ));
        }
        let (previous, next) = resources::update_balance(
            &pools,
            &mut sheet.state,
            pool.id,
            BalanceChange::Spend(cost.amount),
        )?;
        before["resource"] = previous;
        after["resource"] = next;
    }
    if rule.bonus_action() {
        if let Some(window) = &mut combat {
            let detail = window.spend_bonus(tx, campaign, actor).await?;
            before["bonusAction"] = detail["before"].clone();
            after["bonusAction"] = detail["after"].clone();
        } else if !confirm_bonus_action {
            return Err(Problem::bad(
                "Conferma l’impiego dell’azione bonus al tavolo.",
            ));
        } else {
            after["bonusActionConfirmedAtTable"] = json!(true);
        }
    }
    if attest_requirements {
        after["requirementsConfirmedAtTable"] = json!(true);
    }
    if rule.definition.duration_rounds.is_some() || !rule.definition.contributions.is_empty() {
        let duration = rule.definition.duration_rounds.map(|rounds| {
            combat.as_ref().map_or_else(
                || Duration::unanchored(sheet.character_id, rounds),
                |window| window.duration(sheet.character_id, rounds),
            )
        });
        let id =
            effects::attach_activation(&mut sheet.state, reference, &rule.definition, duration)?;
        after["effectId"] = json!(id);
        after["active"] = json!(true);
    }
    Ok(Mutation::Resources {
        before,
        after,
        update_private: false,
    })
}

pub(super) fn end(
    sheet: &mut LockedSheet,
    references: &[SheetReference],
    reference: &EntryRef,
    event: Option<TableEvent>,
) -> Result<Mutation> {
    references
        .iter()
        .find(|pin| same_reference(pin, reference))
        .ok_or_else(Problem::missing)?;
    if let Some(event) = event {
        let (_, definition) = effects::active_activations(&sheet.state)?
            .into_iter()
            .find(|(source, _)| source == reference)
            .ok_or_else(Problem::missing)?;
        if definition.ends_on_table_event != Some(event) {
            return Err(Problem::bad(
                "L’evento indicato non termina questa capacità.",
            ));
        }
    }
    effects::end_activation(&mut sheet.state, reference)?;
    Ok(Mutation::Resources {
        before: json!({"active":true}),
        after: json!({"active":false,"tableEvent":event}),
        update_private: false,
    })
}

fn end_invalid(state: &mut Value, facts: &Facts<'_>) -> Result<usize> {
    let mut ended = 0;
    for (reference, definition) in effects::active_activations(state)? {
        if requirements(&definition, facts) == Truth::False {
            effects::end_activation(state, &reference)?;
            ended += 1;
        }
    }
    Ok(ended)
}

pub(in crate::platform::game) fn end_on_incapacitation(state: &mut Value) -> Result<usize> {
    let ended = end_invalid(
        state,
        &Facts {
            gear: None,
            equipment_complete: false,
            incapacitated: Truth::True,
            statistics: None,
        },
    )?;
    Ok(ended + effects::timed_items::end_incapacitated(state)?)
}

pub(in crate::platform::game) async fn end_on_equipment_change(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &GameActor,
    sheet: &mut super::super::inventory::Sheet,
) -> Result<usize> {
    prune_equipment_activations(
        tx,
        campaign,
        actor,
        sheet.id,
        &sheet.mode,
        &sheet.build,
        &mut sheet.state,
    )
    .await
}

pub(super) async fn prune_equipment_activations(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &GameActor,
    character: Uuid,
    mode: &str,
    build: &Value,
    state: &mut Value,
) -> Result<usize> {
    let formulas = effects::armor_formulas(state);
    if formulas.is_empty() && effects::active_activations(state)?.is_empty() {
        return Ok(0);
    }
    let inventory = equipment::sheet_items(tx, campaign, character).await?;
    // Inventory authority can read each item's classification regardless of
    // its presentation grants. Legacy entries get their pinned mechanics too.
    let (_, gear) = equipment::combat_items(
        tx,
        campaign,
        actor,
        character,
        state,
        build,
        &[],
        &inventory,
    )
    .await?;
    let incapacity = incapacitated(state)?;
    let removed = if !formulas.is_empty()
        && gear.iter().any(|i| {
            i.equipped
                && grimoria_compendium::semantic::equipment_has_tag(
                    &i.definition["mechanics"],
                    grimoria_compendium::semantic::ARMOR,
                )
        }) {
        effects::remove_unarmored_formulas(state)?.len()
    } else {
        0
    };
    let activations = end_invalid(
        state,
        &Facts {
            gear: Some(&gear),
            equipment_complete: mode != "transcription",
            incapacitated: incapacity,
            statistics: None,
        },
    )?;
    Ok(removed + activations)
}
