use std::collections::BTreeMap;

use grimoria_compendium::builder::EntryRef;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

use super::{
    attunement, attunement_required, charge_rule, charges, healing_formula, is_pearl, mechanics,
    save_runtime, spellbooks, timed_items,
};
use crate::platform::game::runtime::resources::{self, BalanceChange};
use crate::platform::{
    Problem, Result,
    builder::storage::sheet_references,
    combat::{AbilityCombat, AbilityTurn},
    game::{
        GameActor, Tx,
        effects::item_curse,
        hp,
        inventory::{self, Field, Item, Sheet},
        policy::InventoryAction,
    },
};

#[derive(Deserialize, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub(in crate::platform::game) enum Operation {
    Equip {
        item_id: Uuid,
        equipped: bool,
        override_reason: Option<String>,
    },
    HoldAllocatedWeapon {
        item_id: Uuid,
        held: bool,
    },
    Attune {
        item_id: Uuid,
        attuned: bool,
        rest_id: Option<Uuid>,
        #[serde(default)]
        confirm_requirement: bool,
        override_reason: Option<String>,
    },
    AttestItemCurse {
        item_id: Uuid,
        item_revision: i32,
        reason: String,
    },
    UseItem {
        item_id: Uuid,
        amount: Option<u32>,
        healing_roll: Option<u32>,
        resource_id: Option<Uuid>,
    },
    InvokeItemEffect {
        item_id: Uuid,
        selection: timed_items::Selection,
    },
    DismissItemEffect {
        item_id: Uuid,
    },
    AttestItemEffectDawn {
        item_id: Uuid,
        occurrence: u32,
    },
    CorrectCharges {
        item_id: Uuid,
        current: u32,
        maximum: u32,
        reason: String,
    },
    RechargeItem {
        item_id: Uuid,
        event: charges::RecoveryEvent,
        occurrence: u32,
        physical_total: Option<u32>,
    },
    ResolveLastCharge {
        item_id: Uuid,
        physical_total: Option<u32>,
        recovery_total: Option<u32>,
        table_outcome: Option<String>,
    },
    StudySpellbook {
        item_id: Uuid,
        class: EntryRef,
        removed: EntryRef,
        prepared: EntryRef,
        study_confirmed: bool,
    },
}

impl Operation {
    pub(in crate::platform::game) fn event_kind(&self) -> &'static str {
        match self {
            Self::Equip { .. } => "inventory.equipment_changed",
            Self::HoldAllocatedWeapon { .. } => "inventory.weapon_holding_changed",
            Self::Attune { .. } => "inventory.attunement_changed",
            Self::AttestItemCurse { .. } => "inventory.item_curse_attested",
            Self::UseItem { .. } => "inventory.item_used",
            Self::InvokeItemEffect { .. } => "inventory.item_effect_invoked",
            Self::DismissItemEffect { .. } => "inventory.item_effect_dismissed",
            Self::AttestItemEffectDawn { .. } => "inventory.item_effect_dawn_attested",
            Self::CorrectCharges { .. } => "inventory.item_charges_corrected",
            Self::RechargeItem { .. } => "inventory.item_recharged",
            Self::ResolveLastCharge { .. } => "inventory.item_last_charge_resolved",
            Self::StudySpellbook { .. } => "inventory.spellbook_studied",
        }
    }

    pub(in crate::platform::game) fn action(&self) -> InventoryAction {
        match self {
            Self::Equip { .. } | Self::HoldAllocatedWeapon { .. } => InventoryAction::Equip,
            Self::Attune { .. } | Self::AttestItemCurse { .. } => InventoryAction::Attune,
            Self::UseItem { .. }
            | Self::InvokeItemEffect { .. }
            | Self::DismissItemEffect { .. }
            | Self::AttestItemEffectDawn { .. }
            | Self::CorrectCharges { .. }
            | Self::RechargeItem { .. }
            | Self::ResolveLastCharge { .. }
            | Self::StudySpellbook { .. } => InventoryAction::Use,
        }
    }

    fn item_id(&self) -> Uuid {
        match self {
            Self::Equip { item_id, .. }
            | Self::HoldAllocatedWeapon { item_id, .. }
            | Self::Attune { item_id, .. }
            | Self::AttestItemCurse { item_id, .. }
            | Self::UseItem { item_id, .. }
            | Self::InvokeItemEffect { item_id, .. }
            | Self::DismissItemEffect { item_id, .. }
            | Self::AttestItemEffectDawn { item_id, .. }
            | Self::CorrectCharges { item_id, .. }
            | Self::RechargeItem { item_id, .. }
            | Self::ResolveLastCharge { item_id, .. }
            | Self::StudySpellbook { item_id, .. } => *item_id,
        }
    }
}

async fn latest_short_rest(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    sheet: &Sheet,
    item: &Item,
) -> Result<Option<(Uuid, Option<Uuid>)>> {
    Ok(sqlx::query_as(
        "WITH last_rest AS (
            SELECT r.id,r.session_id,r.kind,r.declared_at,
                r.requirements_confirmed OR p.override_reason IS NOT NULL AS qualified,
                EXISTS (SELECT FROM grimoria.inventory_attunement_rests a
                        WHERE (a.rest_id,a.character_id)=(r.id,p.character_id)) AS used
            FROM grimoria.character_rests r
            JOIN grimoria.character_rest_progress p ON (p.campaign_id,p.rest_id)=(r.campaign_id,r.id)
            JOIN grimoria.memberships m ON (m.campaign_id,m.account_id)=($1,$2)
            WHERE r.campaign_id=$1 AND p.character_id=$3 AND p.owner_joined_at=m.joined_at AND m.revoked_at IS NULL
            ORDER BY r.declared_at DESC,r.id DESC LIMIT 1
         ) SELECT id,session_id FROM last_rest WHERE kind='short' AND qualified AND NOT used AND declared_at >= $4
               AND session_id IS NOT DISTINCT FROM (SELECT id FROM grimoria.game_sessions WHERE campaign_id=$1 AND ended_at IS NULL)",
    ).bind(campaign).bind(sheet.account_id).bind(sheet.id).bind(item.acquired_at).fetch_optional(&mut **tx).await?)
}

fn is_consumable(definition: &Value) -> bool {
    healing_formula(definition).is_some()
        || resources::rows(&definition["mechanics"]["data"]["tags"]).any(|tag| {
            matches!(
                tag.as_str(),
                Some("p" | "sc" | "cns" | "CNS" | "consumable" | "poison")
            )
        })
}

async fn visible(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &GameActor,
    item: &Item,
    field: Field,
) -> Result<bool> {
    Ok(
        inventory::definition_visible(tx, campaign, actor, item).await?
            && inventory::has_property_access(tx, campaign, actor, item, field).await?,
    )
}

pub(in crate::platform::game) async fn item_views(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &GameActor,
    sheet: &Sheet,
    items: Vec<Item>,
    can_record_spellbook: bool,
) -> Result<Vec<Value>> {
    let context = if items
        .iter()
        .any(|item| mechanics::kind(&item.definition) == Some("weapon"))
    {
        Some(
            super::super::offense::inventory_weapon_context(tx, campaign, actor, sheet, &items)
                .await?,
        )
    } else {
        None
    };
    let active_turn = if items
        .iter()
        .any(|item| timed_items::definition(item).is_some())
    {
        AbilityCombat::read(tx, campaign, sheet.id, actor, false)
            .await?
            .as_ref()
            .map(AbilityCombat::turn)
    } else {
        None
    };
    let mut recordings =
        super::spellbook_recording::views(tx, campaign, actor, sheet, &items, can_record_spellbook)
            .await?;
    let mut study = spellbooks::StudyView::new(campaign, actor, sheet);
    let mut projected = Vec::with_capacity(items.len());
    for item in &items {
        let mut view = inventory::view_item(tx, campaign, actor, item).await?;
        let mut gear = item_view(
            tx,
            campaign,
            actor,
            sheet,
            item,
            context.as_ref(),
            active_turn,
            &mut study,
        )
        .await?;
        if !gear.is_null() {
            if let Some(recording) = recordings.remove(&item.id) {
                gear["spellbookRecording"] = json!(recording);
            }
            view["gear"] = gear;
        }
        projected.push(view);
    }
    let pins:Vec<_>=items.iter().zip(&projected).filter_map(|(item,view)| {
        Some(json!({"itemId":item.id,"pin":view.get("reference")?,"releaseId":item.definition.pointer("/mechanics/releaseId")}))
    }).collect();
    let source_rows: Vec<(Uuid, String, String, String)> = if pins.is_empty() {
        Vec::new()
    } else {
        sqlx::query_as(include_str!("inventory_captions.sql"))
            .bind(campaign)
            .bind(actor.account_id)
            .bind(json!(pins))
            .fetch_all(&mut **tx)
            .await?
    };
    let captions: BTreeMap<_, _> = source_rows
        .into_iter()
        .map(|(id, source, name, description)| (id, (source, name, description)))
        .collect();
    for (item, view) in items.iter().zip(&mut projected) {
        let caption = captions.get(&item.id);
        if let Some((_, name, description)) = caption {
            if view["name"]
                .as_str()
                .is_none_or(|value| value.trim().is_empty())
                && inventory::has_property_access(tx, campaign, actor, item, Field::Name).await?
            {
                view["name"] = json!(name);
            }
            if item.definition.get("customDescription").is_none()
                && view["description"]
                    .as_str()
                    .is_none_or(|value| value.trim().is_empty())
                && inventory::has_property_access(tx, campaign, actor, item, Field::Description)
                    .await?
            {
                view["description"] = json!(description);
            }
        }
        view["details"] = item_details(item, view, caption.map(|row| row.0.as_str()));
    }
    Ok(projected)
}

fn item_details(item: &Item, view: &Value, source: Option<&str>) -> Value {
    let origin = if view.get("reference").is_some() {
        json!({"kind":"compendium","label":source.unwrap_or("Compendium")})
    } else if item.definition.get("reference").is_some() {
        json!({"kind":"unknown","label":"Provenienza sconosciuta"})
    } else {
        match item.definition["seedMode"].as_str() {
            Some("transcription") => json!({"kind":"transcribed","label":"Scheda trascritta"}),
            Some("guided") => json!({"kind":"guided","label":"Creazione guidata"}),
            _ => json!({"kind":"custom","label":"Oggetto personalizzato"}),
        }
    };
    let mut details = json!({"origin":origin});
    if view.get("gear").is_none() {
        return details;
    }
    let data = &item.definition["mechanics"]["data"];
    if let Some(weight) = data["weightLb"]
        .as_f64()
        .or_else(|| mechanics::base_data(&item.definition)["weightLb"].as_f64())
    {
        details["weightLb"] = json!(weight);
    }
    let denomination = data
        .pointer("/cost/currency/target")
        .and_then(Value::as_str)
        .and_then(inventory::catalog_denomination);
    if let Some((amount, denomination)) = data
        .pointer("/cost/amount")
        .and_then(Value::as_f64)
        .zip(denomination)
    {
        details["value"] = json!({"amount":amount,"denomination":denomination});
    }
    details
}

async fn item_view(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &GameActor,
    sheet: &Sheet,
    item: &Item,
    context: Option<&super::super::offense::WeaponContext>,
    active_turn: Option<AbilityTurn>,
    study: &mut spellbooks::StudyView<'_>,
) -> Result<Value> {
    if !visible(tx, campaign, actor, item, Field::Mechanics).await? {
        return Ok(Value::Null);
    }
    let attunes = attunement_required(&item.definition);
    let magically_suppressed = crate::platform::game::effects::suppression::item_suppressed(
        &sheet.state,
        item.id,
        &item.definition,
    )?;
    let charges = !item.runtime["charges"].is_null()
        && visible(tx, campaign, actor, item, Field::Charges).await?;
    let rest = if attunes {
        latest_short_rest(tx, campaign, sheet, item)
            .await?
            .map(|(id, _)| id)
    } else {
        None
    };
    let requirement = item
        .definition
        .pointer("/mechanics/data/attunementRequirement");
    let eligible = attunement::meets_requirement(tx, campaign, actor, sheet, item).await?;
    let confirmation = attunement::gate(item).is_none()
        && requirement.is_some()
        && !attunement::ignores_requirement(&item.definition, &attunement::capacity(&sheet.report));
    let reconciliation = charges && item.runtime["chargeReconciliationRequired"] == true;
    let melded =
        !crate::platform::game::transformation::equipment_available(&sheet.state, Some(item.id))?;
    let rule = charge_rule(&item.definition);
    let blocked = charges::blocked(item);
    let study = if !melded && charges && eligible {
        study.plans(tx, item).await?
    } else {
        Vec::new()
    };
    let armor = match mechanics::kind(&item.definition) {
        Some("armor" | "shield") => {
            let data = mechanics::base_data(&item.definition);
            Some(
                json!({"category":data["category"],"armorClass":data["armorClass"],"armorBonus":data["armorBonus"],
                "dexterityCap":data["dexterityCap"],"strengthRequired":data["strengthRequired"],"stealthDisadvantage":data["stealthDisadvantage"],
                "trained":mechanics::armor_training(&item.definition,&sheet.report,&sheet.build)}),
            )
        }
        _ => None,
    };
    let weapon = context
        .filter(|_| mechanics::kind(&item.definition) == Some("weapon"))
        .map(|context| super::super::offense::inventory_weapon_details(sheet, item, context));
    let timed_effect = timed_items::view(
        sheet,
        item,
        active_turn,
        !melded
            && !magically_suppressed
            && eligible
            && (!attunes || item.runtime["attuned"] == true),
    )?;
    Ok(json!({
        "weapon":weapon,"armor":armor,
        "timedItemEffect":timed_effect,
        "attackRedirection":super::attack_redirection::definition(&item.definition).is_some(),
        "heldRangedWeaponResistance":matches!(super::damage_defense::definition(&item.definition),
            Some(grimoria_compendium::rules::ItemDamageDefense::HeldRangedWeaponResistance { .. })),
        "kind":mechanics::kind(&item.definition),
        "canEquip":!melded && can_equip(item),
        "equipped":item.runtime["equipped"] == true, "melded":melded,
        "requiresAttunement":attunes, "attuned":item.runtime["attuned"] == true,
        "canAttestItemCurse":actor.is_dm && item_curse::can_attest(sheet, item)?,
        "requiresConfirmation":confirmation, "attunementRequirement":requirement,
        "attunementEligible":eligible,
        "attunementRestId":rest,
        "charges":if charges { item.runtime["charges"].clone() } else { Value::Null },
        "recharge":if charges { rule["recharge"].clone() } else { Value::Null },
        "rechargeEvent":if charges { charges::recovery_view(item) } else { None },
        "lastChargeResolution":if charges { charges::pending_view(item) } else { None },
        "spellbookStudy":study,
        "chargesDisabled":charges && item.runtime["chargeDisabled"] == true,
        "chargeReconciliationRequired":reconciliation,
        "magicallySuppressed":magically_suppressed,
        "canUse":!melded && !magically_suppressed && eligible && !blocked && !reconciliation && (!attunes || item.runtime["attuned"] == true)
            && charges::spend_presence_met(item)
            && (charges && item.runtime["charges"]["current"].as_u64().unwrap_or_default()>0
                || item.runtime["charges"].is_null() && is_consumable(&item.definition)),
        "healingRoll":healing_formula(&item.definition),
        "restoresSpellSlot":is_pearl(&item.definition) && charges,
    }))
}

fn can_equip(item: &Item) -> bool {
    mechanics::can_equip(&item.definition)
        || spellbooks::declared(&item.definition)
        || timed_items::definition(item).is_some_and(|definition| {
            definition.presence != grimoria_compendium::rules::timed_items::Presence::Touch
        })
}

pub(in crate::platform::game) async fn apply(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &GameActor,
    sheet: &mut Sheet,
    operation: &Operation,
    session_id: Option<Uuid>,
    combat: Option<&mut AbilityCombat>,
) -> Result<(Value, Value)> {
    let items = inventory::items(tx, campaign, sheet.id).await?;
    let item = items
        .iter()
        .find(|item| item.id == operation.item_id())
        .ok_or_else(Problem::missing)?;
    if !visible(tx, campaign, actor, item, Field::Mechanics).await? {
        return Err(Problem::missing());
    }
    if !matches!(
        operation,
        Operation::CorrectCharges { .. }
            | Operation::DismissItemEffect { .. }
            | Operation::AttestItemEffectDawn { .. }
    ) {
        if !crate::platform::game::transformation::equipment_available(&sheet.state, Some(item.id))?
        {
            return Err(Problem::conflict("L’oggetto è fuso con la forma corrente."));
        }
    }
    let change = match *operation {
        Operation::HoldAllocatedWeapon { held, .. } => {
            let before =
                super::weapon_allocation::change_holding(tx, campaign, actor, item, held).await?;
            Ok((
                json!({"itemId":item.id,"held":before}),
                json!({"itemId":item.id,"held":held}),
            ))
        }
        Operation::Equip {
            equipped,
            ref override_reason,
            ..
        } => {
            let exception = authorized_reason(actor, override_reason.as_deref())?;
            if equipped && exception.is_none() && !can_equip(item) {
                return Err(Problem::bad(
                    "Questo oggetto non dispone di una modalità di equipaggiamento.",
                ));
            }
            let mut runtime = item.runtime.clone();
            let before = runtime["equipped"] == true;
            if before == equipped {
                return Err(Problem::conflict(
                    "Lo stato di equipaggiamento è già quello richiesto.",
                ));
            }
            if equipped && exception.is_none() {
                let selected = mechanics::kind(&item.definition);
                let conflict = items.iter().any(|other| {
                    other.id != item.id
                        && other.runtime["equipped"] == true
                        && (selected == Some("shield") && two_handed(&other.definition)
                            || two_handed(&item.definition)
                                && mechanics::kind(&other.definition) == Some("shield"))
                });
                if conflict {
                    return Err(Problem::conflict(
                        "Libera la mano occupata prima di equipaggiare lo scudo o l’arma a due mani.",
                    ));
                }
            }
            if equipped && let Some(kind @ ("armor" | "shield")) = mechanics::kind(&item.definition)
            {
                // The old instance is removed within the same revision. Report only the explicit selection.
                for other in items.iter().filter(|other| {
                    other.id != item.id
                        && other.runtime["equipped"] == true
                        && mechanics::kind(&other.definition) == Some(kind)
                }) {
                    let mut old = other.runtime.clone();
                    old["equipped"] = json!(false);
                    save_runtime(tx, campaign, other.id, &old).await?;
                }
            }
            runtime["equipped"] = json!(equipped);
            save_runtime(tx, campaign, item.id, &runtime).await?;
            Ok((
                json!({"itemId":item.id,"equipped":before}),
                json!({"itemId":item.id,"equipped":equipped,"_dmReason":exception}),
            ))
        }
        Operation::Attune {
            attuned,
            rest_id,
            confirm_requirement,
            ref override_reason,
            ..
        } => {
            let exception = authorized_reason(actor, override_reason.as_deref())?;
            let capacity = attunement::capacity(&sheet.report);
            if (exception.is_none() && !attunement_required(&item.definition)) || item.quantity != 1
            {
                return Err(Problem::bad("Scegli un’istanza che richiede sintonia."));
            }
            let before = item.runtime["attuned"] == true;
            if before
                && !attuned
                && !actor.is_dm
                && super::super::magic::sentient::prevents_voluntary_detuning(item, sheet.id)
            {
                return Err(Problem::conflict(
                    "Il personaggio non può terminare volontariamente questa sintonia.",
                ));
            }
            let reconciling = before
                && attuned
                && exception.is_some()
                && attunement::gate(item).is_some()
                && !attunement::meets_requirement(tx, campaign, actor, sheet, item).await?;
            if before == attuned && !reconciling {
                return Err(Problem::conflict(
                    "Lo stato di sintonia è già quello richiesto.",
                ));
            }
            if attuned
                && exception.is_none()
                && !attunement::meets_requirement(tx, campaign, actor, sheet, item).await?
            {
                return Err(Problem::conflict(
                    "Il personaggio non soddisfa il requisito di sintonia.",
                ));
            }
            if attuned
                && exception.is_none()
                && attunement::gate(item).is_none()
                && item
                    .definition
                    .pointer("/mechanics/data/attunementRequirement")
                    .is_some()
                && !confirm_requirement
                && !attunement::ignores_requirement(&item.definition, &capacity)
            {
                return Err(Problem::bad(
                    "Conferma al tavolo il requisito di sintonia indicato.",
                ));
            }
            if attuned {
                let other: Vec<_> = items
                    .iter()
                    .filter(|other| other.runtime["attuned"] == true)
                    .collect();
                let repeated = other.iter().any(|other| {
                    let identity = "/reference/entryId";
                    match (
                        item.definition.pointer(identity).and_then(Value::as_str),
                        other.definition.pointer(identity).and_then(Value::as_str),
                    ) {
                        (Some(first), Some(second)) => first == second,
                        _ => item.definition["name"]
                            .as_str()
                            .filter(|name| !name.trim().is_empty())
                            .is_some_and(|name| other.definition["name"].as_str() == Some(name)),
                    }
                });
                if exception.is_none() && (other.len() >= capacity.maximum || repeated) {
                    return Err(Problem::conflict(
                        "La sintonia non è disponibile con gli oggetti già sintonizzati.",
                    ));
                }
            }
            if exception.is_none() || rest_id.is_some() {
                let selected = rest_id
                    .ok_or_else(|| Problem::bad("Seleziona un riposo breve disponibile."))?;
                if latest_short_rest(tx, campaign, sheet, item).await?
                    != Some((selected, session_id))
                {
                    return Err(Problem::conflict(
                        "Questo riposo breve non è disponibile per la sintonia.",
                    ));
                }
                sqlx::query("INSERT INTO grimoria.inventory_attunement_rests (rest_id,character_id) VALUES ($1,$2)")
                    .bind(selected).bind(sheet.id).execute(&mut **tx).await?;
            }
            let mut runtime = item.runtime.clone();
            runtime["attuned"] = json!(attuned);
            if !attuned && let Some(runtime) = runtime.as_object_mut() {
                runtime.remove("sentientControl");
            }
            let override_gate = attuned
                .then_some(exception)
                .flatten()
                .and_then(|_| attunement::gate(item));
            if let Some(gate) = override_gate {
                runtime["attunementGateOverride"] = json!({"gate":gate,"characterId":sheet.id});
            } else if let Some(runtime) = runtime.as_object_mut() {
                runtime.remove("attunementGateOverride");
            }
            save_runtime(tx, campaign, item.id, &runtime).await?;
            let curse = if attuned && !before {
                item_curse::attach_on_attunement(tx, campaign, sheet, item).await?
            } else {
                None
            };
            let mut after =
                json!({"itemId":item.id,"attuned":attuned,"restId":rest_id,"_dmReason":exception});
            if let Some(curse) = curse {
                after["itemCurseEffectId"] = json!(curse);
            }
            Ok((json!({"itemId":item.id,"attuned":before}), after))
        }
        Operation::AttestItemCurse {
            item_revision,
            ref reason,
            ..
        } => {
            let reason = authorized_reason(actor, Some(reason))?.ok_or_else(Problem::forbidden)?;
            if item.revision != item_revision
                || !item_curse::can_attest(sheet, item)?
                || !attunement::meets_stored_requirement(tx, campaign, actor, item).await?
            {
                return Err(Problem::conflict(
                    "Aggiorna l’oggetto e verifica la maledizione ancora attiva al tavolo.",
                ));
            }
            let curse = item_curse::attach_on_attunement(tx, campaign, sheet, item)
                .await?
                .ok_or_else(Problem::internal)?;
            Ok((
                json!({"itemId":item.id}),
                json!({"itemId":item.id,"itemCurseEffectId":curse,"_dmReason":reason}),
            ))
        }
        Operation::CorrectCharges {
            current,
            maximum,
            ref reason,
            ..
        } => {
            let reason = authorized_reason(actor, Some(reason))?.ok_or_else(Problem::forbidden)?;
            if item.runtime["charges"].is_null()
                || current > maximum
                || charges::blocked(item)
                || !charges::valid_correction(&charge_rule(&item.definition), maximum)
            {
                return Err(Problem::bad("Indica un saldo di cariche valido."));
            }
            let mut runtime = item.runtime.clone();
            let before = runtime["charges"].clone();
            runtime["charges"] = json!({"current":current,"maximum":maximum});
            runtime
                .as_object_mut()
                .ok_or_else(Problem::internal)?
                .remove("chargeReconciliationRequired");
            save_runtime(tx, campaign, item.id, &runtime).await?;
            Ok((
                json!({"itemId":item.id,"charges":before}),
                json!({"itemId":item.id,"charges":runtime["charges"],"_dmReason":reason,"corrected":true}),
            ))
        }
        Operation::RechargeItem {
            event,
            occurrence,
            physical_total,
            ..
        } => {
            if !actor.is_dm {
                return Err(Problem::forbidden());
            }
            charges::recharge_item(tx, campaign, item, event, occurrence, physical_total).await
        }
        Operation::ResolveLastCharge {
            physical_total,
            recovery_total,
            ref table_outcome,
            ..
        } => {
            if !visible(tx, campaign, actor, item, Field::Charges).await? {
                return Err(Problem::missing());
            }
            if !actor.is_dm
                && (table_outcome.is_some()
                    || charges::pending_view(item).is_some_and(|view| view["table"] == true))
            {
                return Err(Problem::forbidden());
            }
            charges::resolve_last_charge(
                tx,
                campaign,
                item,
                physical_total,
                recovery_total,
                table_outcome.as_deref(),
            )
            .await
        }
        Operation::StudySpellbook {
            ref class,
            ref removed,
            ref prepared,
            study_confirmed,
            ..
        } => {
            spellbooks::study(
                tx,
                campaign,
                actor,
                sheet,
                item,
                spellbooks::StudySelection {
                    class,
                    removed,
                    prepared,
                    confirmed: study_confirmed,
                },
            )
            .await
        }
        Operation::UseItem {
            amount,
            healing_roll,
            resource_id,
            ..
        } => {
            use_item(
                tx,
                campaign,
                actor,
                sheet,
                item,
                amount.unwrap_or(1),
                healing_roll,
                resource_id,
            )
            .await
        }
        Operation::InvokeItemEffect { selection, .. } => {
            timed_items::invoke(tx, campaign, actor, sheet, item, selection, combat).await
        }
        Operation::DismissItemEffect { .. } => {
            let effect =
                crate::platform::game::effects::timed_items::dismiss(&mut sheet.state, item.id)?;
            Ok((
                json!({"itemId":item.id,"effectId":effect}),
                json!({"itemId":item.id,"effectEnded":true}),
            ))
        }
        Operation::AttestItemEffectDawn { occurrence, .. } => {
            timed_items::recover(tx, campaign, actor, item, occurrence).await
        }
    }?;
    if actor.is_dm {
        let owner = crate::platform::game::enroll(tx, campaign, sheet.account_id, false).await?;
        let hidden = !visible(tx, campaign, &owner, item, Field::Mechanics).await?
            || (matches!(
                operation,
                Operation::CorrectCharges { .. }
                    | Operation::UseItem { .. }
                    | Operation::RechargeItem { .. }
                    | Operation::ResolveLastCharge { .. }
                    | Operation::StudySpellbook { .. }
            ) && !visible(tx, campaign, &owner, item, Field::Charges).await?);
        if hidden {
            return Ok((
                json!({"_dmDetails":change.0}),
                json!({"_dmDetails":change.1}),
            ));
        }
    }
    Ok(change)
}

#[allow(clippy::too_many_arguments)]
async fn use_item(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &GameActor,
    sheet: &mut Sheet,
    item: &Item,
    amount: u32,
    healing_roll: Option<u32>,
    resource_id: Option<Uuid>,
) -> Result<(Value, Value)> {
    if crate::platform::game::effects::suppression::item_suppressed(
        &sheet.state,
        item.id,
        &item.definition,
    )? {
        return Err(Problem::conflict(
            "Le proprietà magiche dell’oggetto sono soppresse.",
        ));
    }
    if attunement_required(&item.definition) && item.runtime["attuned"] != true {
        return Err(Problem::conflict(
            "Il personaggio deve essere in sintonia con questo oggetto.",
        ));
    }
    if !attunement::meets_requirement(tx, campaign, actor, sheet, item).await? {
        return Err(Problem::conflict(
            "Il personaggio non soddisfa il requisito di sintonia.",
        ));
    }
    if !item.runtime["charges"].is_null() {
        if !visible(tx, campaign, actor, item, Field::Charges).await? {
            return Err(Problem::missing());
        }
        if item.runtime["chargeReconciliationRequired"] == true {
            return Err(Problem::conflict(
                "Il Dungeon Master deve registrare il saldo di cariche iniziale.",
            ));
        }
        if healing_roll.is_some() {
            return Err(Problem::bad(
                "Questo utilizzo non richiede un tiro di guarigione.",
            ));
        }
        let pool = charges::authorized_pool(item, "", false).ok_or_else(Problem::missing)?;
        let recovered = if is_pearl(&item.definition) {
            if amount != 1 {
                return Err(Problem::bad(
                    "La Perla del Potere usa una carica per recuperare uno slot.",
                ));
            }
            let id = resource_id
                .ok_or_else(|| Problem::bad("Seleziona uno slot incantesimo di livello 1–3."))?;
            let snapshot = super::super::LockedSheet {
                character_id: sheet.id,
                account_id: sheet.account_id,
                active: sheet.active,
                mode: sheet.mode.clone(),
                revision: sheet.revision,
                build: sheet.build.clone(),
                state: sheet.state.clone(),
                report: sheet.report.clone(),
            };
            if super::super::rest::pending_resource_choice(tx, campaign, &snapshot, Some(id))
                .await?
            {
                return Err(Problem::conflict(
                    "Completa la scelta di riposo prima di recuperare questo slot.",
                ));
            }
            let pins =
                sheet_references(tx, campaign, actor.account_id, actor.is_dm, sheet.id).await?;
            let pools = resources::visible_pools(&sheet.state, &sheet.report, &pins);
            if !pools
                .iter()
                .any(|pool| pool.id == id && pool.is_recoverable_spell_slot(3))
            {
                return Err(Problem::conflict(
                    "Lo slot scelto non può essere recuperato.",
                ));
            }
            Some(resources::update_balance(
                &pools,
                &mut sheet.state,
                id,
                BalanceChange::Recover(1),
            )?)
        } else {
            if resource_id.is_some() {
                return Err(Problem::bad(
                    "Questo utilizzo non recupera risorse della scheda.",
                ));
            }
            None
        };
        let (old, new) =
            charges::change_balance(tx, campaign, item, pool, BalanceChange::Spend(amount)).await?;
        return Ok((
            json!({"itemId":item.id,"charges":old,"resource":recovered.as_ref().map(|(old,_)|old)}),
            json!({"itemId":item.id,"charges":new,"resource":recovered.as_ref().map(|(_,new)|new)}),
        ));
    }
    if resource_id.is_some()
        || !is_consumable(&item.definition)
        || amount == 0
        || i64::from(amount) > item.quantity
    {
        return Err(Problem::bad(
            "Scegli un utilizzo valido e una quantità disponibile.",
        ));
    }
    let healed = if let Some(formula) = healing_formula(&item.definition) {
        if amount != 1 {
            return Err(Problem::bad(
                "Registra il tiro fisico di una pozione per volta.",
            ));
        }
        let roll = formula.validate(healing_roll.ok_or_else(|| {
            Problem::bad("Inserisci il totale del tiro fisico, incluso il bonus.")
        })?)?;
        Some(hp::apply_item_healing(tx, campaign, sheet.id, &mut sheet.state, roll).await?)
    } else {
        if healing_roll.is_some() {
            return Err(Problem::bad("Questo utilizzo si risolve al tavolo."));
        }
        None
    };
    let next = item.quantity - i64::from(amount);
    sqlx::query("UPDATE grimoria.inventory_items SET quantity=$3, revision=revision+1 WHERE campaign_id=$1 AND id=$2")
        .bind(campaign).bind(item.id).bind(next).execute(&mut **tx).await?;
    let before = json!({"itemId":item.id,"quantity":item.quantity,
        "hitPoints":healed.as_ref().map(|(old, _, _)|old)});
    let mut after = json!({"itemId":item.id,"quantity":next,
        "hitPoints":healed.as_ref().map(|(_, new, _)|new)});
    if healed.is_some_and(|(_, _, prevented)| prevented) {
        after["healingPrevented"] = json!(true);
    }
    Ok((before, after))
}

fn authorized_reason<'a>(actor: &GameActor, reason: Option<&'a str>) -> Result<Option<&'a str>> {
    let Some(reason) = reason else {
        return Ok(None);
    };
    if !actor.is_dm {
        return Err(Problem::forbidden());
    }
    let reason = reason.trim();
    if !(1..=500).contains(&reason.chars().count()) {
        return Err(Problem::bad(
            "Motiva l’eccezione con al massimo 500 caratteri.",
        ));
    }
    Ok(Some(reason))
}

fn two_handed(definition: &Value) -> bool {
    let data = mechanics::base_data(definition);
    mechanics::kind(definition) == Some("weapon")
        && !super::grip::profiled(data)
        && resources::rows(&data["properties"]).any(|property| {
            matches!(
                property["target"].as_str(),
                Some(
                    "rule.phb-2024.itemproperty-two-handed"
                        | "rule.phb-2014.itemproperty-two-handed"
                )
            )
        })
}
