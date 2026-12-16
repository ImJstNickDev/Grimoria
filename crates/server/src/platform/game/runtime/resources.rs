use grimoria_compendium::{
    builder::{DerivedResource, EntryRef},
    legacy::{rest_feature_revision, revision},
    rests::RestKind,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::platform::{
    Problem, Result,
    builder::storage::SheetReference,
    combat::{AbilityTurn, OwnTurn},
};

mod class_recovery;
pub(super) use class_recovery::legacy_ki;
use class_recovery::qualified_recoveries;

pub(super) const WILD_SHAPE: &str = "resource.phb-2024.druid-wild-shape-1-1";
pub(super) const WILD_RESURGENCE: &str =
    "feature.phb-2024.classfeature-druid-xphb-5-wild-resurgence";
pub(super) const RESOURCEFUL: &str = "trait.phb-2024.human-xphb-resourceful";

#[derive(Clone, Copy, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
enum RecoveryKind {
    Full,
    Fixed { amount: u32 },
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
struct Recovery {
    rest: RestKind,
    #[serde(flatten)]
    kind: RecoveryKind,
}

const FULL_SHORT: Recovery = Recovery {
    rest: RestKind::Short,
    kind: RecoveryKind::Full,
};
const FULL_LONG: Recovery = Recovery {
    rest: RestKind::Long,
    kind: RecoveryKind::Full,
};
const ONE_SHORT: Recovery = Recovery {
    rest: RestKind::Short,
    kind: RecoveryKind::Fixed { amount: 1 },
};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Pool {
    pub id: Uuid,
    #[serde(skip_serializing_if = "Option::is_none")]
    key: Option<String>,
    pub(super) kind: String,
    name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) slot_level: Option<u8>,
    pub current: u64,
    pub maximum: u64,
    recoverable: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    reference: Option<EntryRef>,
    #[serde(skip_serializing_if = "Option::is_none")]
    recovery: Option<String>,
    recoveries: Vec<Recovery>,
    sources: Vec<EntryRef>,
    #[serde(skip)]
    pub(super) charge_item: Option<Uuid>,
}

impl Pool {
    pub(super) fn without_recovery(mut self) -> Self {
        self.recoverable = 0;
        self.recoveries.clear();
        self
    }

    pub(super) fn has_source(&self, source: &EntryRef) -> bool {
        self.sources.contains(source)
    }

    pub(super) fn name(&self) -> &str {
        &self.name
    }

    pub(super) fn derives_from(&self, source: &SheetReference) -> bool {
        self.key.as_deref() == Some(source.entry_id.as_str())
            && self
                .reference
                .as_ref()
                .is_some_and(|entry| same_reference(source, entry))
    }

    pub(super) fn has_exact_resource(&self, source: &EntryRef) -> bool {
        self.kind == "custom"
            && self.charge_item.is_none()
            && self.key.as_deref() == Some(source.entry_id.as_str())
            && self.reference.as_ref() == Some(source)
    }

    pub(super) fn is_recoverable_spell_slot(&self, highest_level: u8) -> bool {
        self.slot()
            && self
                .slot_level
                .is_some_and(|level| (1..=highest_level).contains(&level))
            && self.recoverable > 0
    }

    pub(super) fn is_standard_spell_slot(&self, highest_level: u8) -> bool {
        self.kind == "spellSlot" && self.is_recoverable_spell_slot(highest_level)
    }

    pub(super) fn recoverable(&self) -> u64 {
        self.recoverable
    }

    pub(super) fn slot(&self) -> bool {
        matches!(self.kind.as_str(), "spellSlot" | "pactSlot") && self.slot_level.is_some()
    }

    fn first_level_slot(&self) -> bool {
        self.kind == "spellSlot" && self.slot_level == Some(1)
    }

    pub(super) fn hit_die_faces(&self) -> Option<u8> {
        self.key
            .as_deref()?
            .strip_prefix("hit-dice.d")?
            .parse()
            .ok()
            .filter(|faces| matches!(faces, 6 | 8 | 10 | 12))
    }

    pub(super) fn rest_recovery(&self, rest: RestKind) -> u64 {
        if self.hit_die_faces().is_some() {
            return 0;
        }
        self.recoveries
            .iter()
            .find(|rule| rule.rest == rest)
            .map_or(0, |rule| match rule.kind {
                RecoveryKind::Full => self.recoverable,
                RecoveryKind::Fixed { amount } => self.recoverable.min(u64::from(amount)),
            })
    }
}

pub(super) fn same_reference(known: &SheetReference, reference: &EntryRef) -> bool {
    known.entry_id == reference.entry_id
        && known.pack_id == reference.pack_id
        && known.pack_version == reference.pack_version
        && known.revision == reference.revision
}

pub(super) fn active_capability<'a>(
    report: &Value,
    references: &'a [SheetReference],
    entry_id: &str,
) -> Option<&'a SheetReference> {
    let revision = match entry_id {
        WILD_RESURGENCE => 3,
        RESOURCEFUL => 1,
        _ => return None,
    };
    acquired(
        rest_feature_reference(references, "official.phb-2024", entry_id, revision)?,
        report,
    )
}

pub(super) fn pack_reference<'a>(
    references: &'a [SheetReference],
    pack: &str,
    entry: &str,
    historical_revision: i32,
) -> Option<&'a SheetReference> {
    find_pack_reference(references, pack, entry, historical_revision, revision)
}

fn rest_feature_reference<'a>(
    references: &'a [SheetReference],
    pack: &str,
    entry: &str,
    historical_revision: i32,
) -> Option<&'a SheetReference> {
    find_pack_reference(
        references,
        pack,
        entry,
        historical_revision,
        rest_feature_revision,
    )
}

fn find_pack_reference<'a>(
    references: &'a [SheetReference],
    pack: &str,
    entry: &str,
    historical_revision: i32,
    resolve_revision: fn(&str, &str, &str, i32) -> Option<i32>,
) -> Option<&'a SheetReference> {
    references.iter().find(|reference| {
        reference.entry_id == entry
            && reference.pack_id == pack
            && resolve_revision(pack, &reference.pack_version, entry, reference.revision)
                == Some(historical_revision)
    })
}

pub(super) fn entry_reference(source: &SheetReference) -> EntryRef {
    EntryRef {
        entry_id: source.entry_id.clone(),
        pack_id: source.pack_id.clone(),
        pack_version: source.pack_version.clone(),
        revision: source.revision,
    }
}

pub(in crate::platform) fn acquired<'a>(
    source: &'a SheetReference,
    report: &Value,
) -> Option<&'a SheetReference> {
    // Require the precise acquired grant, not merely a pinned catalog entry.
    rows(&report["grants"]).find_map(|grant| {
        let benefit = &grant["benefit"];
        let entry = read_reference(&benefit["entry"])?;
        (benefit["kind"] == "entry" && same_reference(source, &entry)).then_some(source)
    })
}

pub(super) fn rows(value: &Value) -> impl Iterator<Item = &Value> {
    value.as_array().into_iter().flatten()
}

pub(super) fn read_reference(value: &Value) -> Option<EntryRef> {
    Some(EntryRef {
        entry_id: value["entryId"].as_str()?.to_owned(),
        pack_id: value["packId"].as_str()?.to_owned(),
        pack_version: value["packVersion"].as_str()?.to_owned(),
        revision: i32::try_from(value["revision"].as_i64()?).ok()?,
    })
}

pub(super) fn visible_pools(
    state: &Value,
    report: &Value,
    references: &[SheetReference],
) -> Vec<Pool> {
    let definitions: Vec<DerivedResource> = rows(&report["stats"]["resources"])
        .filter_map(|row| serde_json::from_value(row.clone()).ok())
        .collect();
    let balances: Vec<_> = rows(&state["resources"]).collect();
    let mut pools: Vec<_> = balances
        .iter()
        .filter_map(|row| {
            if !row["itemChargeFor"].is_null() {
                return None;
            }
            let id = Uuid::parse_str(row["id"].as_str()?).ok()?;
            let key = row["key"].as_str().map(str::to_owned);
            let hit_die = key
                .as_deref()
                .and_then(|key| key.strip_prefix("hit-dice."))
                .filter(|die| matches!(*die, "d6" | "d8" | "d10" | "d12"));
            let kind = if hit_die.is_some() {
                "hitDie"
            } else {
                row["kind"].as_str()?
            };
            let slot_level = row["slotLevel"]
                .as_u64()
                .and_then(|value| u8::try_from(value).ok());
            let reference = read_reference(&row["reference"]);
            let definition = definitions
                .iter()
                .find(|entry| Some(&entry.key) == key.as_ref());
            let visible = |reference: &EntryRef| {
                references
                    .iter()
                    .any(|known| same_reference(known, reference))
            };
            if reference.as_ref().is_some_and(|entry| !visible(entry))
                || definition.is_some_and(|definition| {
                    definition
                        .entry
                        .as_ref()
                        .is_some_and(|entry| !visible(entry))
                        || definition.sources.iter().any(|source| !visible(source))
                })
            {
                return None;
            }
            let localized = reference
                .as_ref()
                .and_then(|entry| references.iter().find(|known| same_reference(known, entry)));
            let declared_recovery = definition.and_then(|entry| entry.recovery.clone());
            let mut recoveries =
                qualified_recoveries(key.as_deref(), kind, reference.as_ref(), report, references);
            if recoveries.is_empty()
                && definition.is_some_and(|definition| {
                    definition.entry.is_some() && definition.entry == reference
                })
            {
                recoveries = match localized.and_then(|pin| pin.resource_full_recovery.as_deref()) {
                    Some("short-rest") => &[FULL_SHORT],
                    Some("short-or-long-rest") => &[FULL_SHORT, FULL_LONG],
                    Some("long-rest") => &[FULL_LONG],
                    _ => &[],
                };
            }
            let current = row["current"].as_u64()?;
            let maximum = row["maximum"].as_u64()?;
            let extra_capacity = row["extraCapacity"].as_u64().unwrap_or_default();
            let extra_unspent = row["extraUnspent"].as_u64().unwrap_or_default();
            let name = hit_die
                .or_else(|| localized.map(|row| row.name.as_str()))
                .or_else(|| row["name"].as_str())
                .unwrap_or_default()
                .to_owned();
            Some(Pool {
                id,
                key,
                kind: kind.into(),
                name,
                slot_level,
                current,
                maximum,
                recoverable: maximum
                    .saturating_sub(current)
                    .saturating_sub(extra_capacity.saturating_sub(extra_unspent)),
                reference,
                recovery: declared_recovery.or_else(|| {
                    if recoveries.len() == 1 {
                        Some(
                            match recoveries[0].rest {
                                RestKind::Short => "short-rest",
                                RestKind::Long => "long-rest",
                            }
                            .into(),
                        )
                    } else {
                        None
                    }
                }),
                recoveries: recoveries.to_vec(),
                sources: definition
                    .map(|definition| definition.sources.clone())
                    .unwrap_or_default(),
                charge_item: None,
            })
        })
        .collect();
    pools.extend(
        rows(&state["items"]).filter_map(|item| item_charge_pool(item, &balances, references)),
    );
    pools
}

fn item_charge_pool(
    item: &Value,
    balances: &[&Value],
    references: &[SheetReference],
) -> Option<Pool> {
    // A stack lacks per-instance ownership and attunement has its own lifecycle.
    if item["quantity"].as_u64() != Some(1) {
        return None;
    }
    let item_id = Uuid::parse_str(item["id"].as_str()?).ok()?;
    let reference = read_reference(&item["reference"])?;
    let definition = references
        .iter()
        .find(|row| same_reference(row, &reference))?;
    let charge = definition.unattuned_item_charges.as_ref()?;
    let source_maximum = u64::from(u32::try_from(charge["maximum"].as_u64()?).ok()?);
    if source_maximum == 0 {
        return None;
    }
    let id = charge_id(item_id);
    let existing = balances.iter().find(|row| {
        row["itemChargeFor"]
            .as_str()
            .and_then(|id| Uuid::parse_str(id).ok())
            == Some(item_id)
    });
    if existing.is_none()
        && balances.iter().any(|row| {
            row["id"]
                .as_str()
                .and_then(|value| Uuid::parse_str(value).ok())
                == Some(id)
        })
    {
        return None;
    }
    let maximum = existing
        .and_then(|row| row["maximum"].as_u64())
        .unwrap_or(source_maximum);
    let current = existing
        .and_then(|row| row["current"].as_u64())
        .unwrap_or(maximum);
    let recovery = charge["recharge"].as_str().map(str::to_owned);
    let rest = match recovery.as_deref() {
        Some("short-rest") => Some(RestKind::Short),
        Some("long-rest") => Some(RestKind::Long),
        _ => None,
    };
    let recoveries = rest
        .zip(
            charge["amount"]
                .as_u64()
                .and_then(|amount| u32::try_from(amount).ok()),
        )
        .filter(|&(_, amount)| amount > 0)
        .map(|(rest, amount)| Recovery {
            rest,
            kind: RecoveryKind::Fixed { amount },
        })
        .into_iter()
        .collect();
    Some(Pool {
        id,
        key: Some(format!("item-charge.{item_id}")),
        kind: "custom".into(),
        name: definition.name.clone(),
        slot_level: None,
        current,
        maximum,
        recoverable: if recovery.as_deref() == Some("none") {
            0
        } else {
            maximum.saturating_sub(current)
        },
        reference: Some(reference.clone()),
        recovery,
        recoveries,
        sources: vec![reference],
        charge_item: Some(item_id),
    })
}

pub(super) fn inventory_charge_pool(
    item_id: Uuid,
    name: &str,
    reference: Option<EntryRef>,
    charge: &Value,
    balance: &Value,
) -> Option<Pool> {
    let maximum = balance["maximum"].as_u64()?;
    let current = balance["current"].as_u64()?;
    if current > maximum {
        return None;
    }
    let recovery = charge["recharge"].as_str().map(str::to_owned);
    let rest = match recovery.as_deref() {
        Some("short-rest") => Some(RestKind::Short),
        Some("long-rest") => Some(RestKind::Long),
        _ => None,
    };
    let recoveries = rest
        .zip(
            charge["amount"]
                .as_u64()
                .and_then(|n| u32::try_from(n).ok()),
        )
        .filter(|&(_, amount)| amount > 0)
        .map(|(rest, amount)| Recovery {
            rest,
            kind: RecoveryKind::Fixed { amount },
        })
        .into_iter()
        .collect();
    Some(Pool {
        id: charge_id(item_id),
        key: Some(format!("item-charge.{item_id}")),
        kind: "custom".into(),
        name: name.into(),
        slot_level: None,
        current,
        maximum,
        recoverable: if recovery.as_deref() == Some("none") {
            0
        } else {
            maximum.saturating_sub(current)
        },
        sources: reference.iter().cloned().collect(),
        reference,
        recovery,
        recoveries,
        charge_item: Some(item_id),
    })
}

pub(super) fn charge_id(item: Uuid) -> Uuid {
    let mut hash = Sha256::new();
    hash.update(b"grimoria.item-charge.v1\0");
    hash.update(item.as_bytes());
    let mut output = [0; 16];
    output.copy_from_slice(&hash.finalize()[..16]);
    Uuid::from_bytes(output)
}

pub(super) fn update_balance(
    pools: &[Pool],
    state: &mut Value,
    id: Uuid,
    change: BalanceChange,
) -> Result<(Value, Value)> {
    let pool = pools
        .iter()
        .find(|pool| pool.id == id)
        .ok_or_else(Problem::missing)?;
    if let BalanceChange::Correct { maximum, .. } = change
        && pool.kind == "hitDie"
    {
        validate_hit_dice_limit(state, pool.id, maximum)?;
    }
    let next = match change {
        BalanceChange::Spend(amount) if amount > 0 && u64::from(amount) <= pool.current => {
            (pool.current - u64::from(amount), pool.maximum)
        }
        BalanceChange::Recover(amount) if amount > 0 && u64::from(amount) <= pool.recoverable => {
            (pool.current + u64::from(amount), pool.maximum)
        }
        BalanceChange::Correct { current, maximum } if current <= maximum => {
            (u64::from(current), u64::from(maximum))
        }
        BalanceChange::CreateExtraSlots { level, amount }
            if pool.kind == "spellSlot"
                && pool.slot_level == Some(level)
                && amount > 0
                && pool.maximum <= u64::from(u32::MAX - amount) =>
        {
            (
                pool.current + u64::from(amount),
                pool.maximum + u64::from(amount),
            )
        }
        _ => {
            return Err(Problem::conflict(
                "L’operazione supera il saldo o la capacità della risorsa.",
            ));
        }
    };

    let row = resource_row(state, pool)?;
    row["current"] = json!(next.0);
    row["maximum"] = json!(next.1);
    match change {
        BalanceChange::Spend(amount) if !row["extraUnspent"].is_null() => {
            let unspent = row["extraUnspent"].as_u64().unwrap_or_default();
            row["extraUnspent"] = json!(unspent.saturating_sub(u64::from(amount)));
        }
        BalanceChange::CreateExtraSlots { amount, .. } => {
            let amount = u64::from(amount);
            row["extraCapacity"] =
                json!(row["extraCapacity"].as_u64().unwrap_or_default() + amount);
            row["extraUnspent"] = json!(row["extraUnspent"].as_u64().unwrap_or_default() + amount);
        }
        BalanceChange::Correct { .. } => {
            let row = row.as_object_mut().ok_or_else(Problem::internal)?;
            row.remove("extraCapacity");
            row.remove("extraUnspent");
        }
        _ => {}
    }
    // Keep confidential catalog sources out of persisted generic game history.
    Ok((
        json!({"resourceId":pool.id,"current":pool.current,"maximum":pool.maximum}),
        json!({"resourceId":pool.id,"current":next.0,"maximum":next.1}),
    ))
}

/// A slot retained after an interrupted cast is the original payment, including
/// a temporary slot. A full pool after an intervening recovery stays full.
pub(super) fn retain_cast_slot(
    pools: &[Pool],
    state: &mut Value,
    id: Uuid,
    temporary: bool,
) -> Result<()> {
    let pool = pools
        .iter()
        .find(|p| p.id == id && matches!(p.kind.as_str(), "spellSlot" | "pactSlot"))
        .ok_or_else(Problem::missing)?;
    if pool.current < pool.maximum {
        let row = resource_row(state, pool)?;
        row["current"] = json!(pool.current + 1);
        let capacity = row["extraCapacity"].as_u64().unwrap_or_default();
        let unspent = row["extraUnspent"].as_u64().unwrap_or_default();
        if temporary && unspent < capacity {
            row["extraUnspent"] = json!(unspent + 1);
        }
    }
    Ok(())
}

fn validate_hit_dice_limit(state: &Value, id: Uuid, replacement: u32) -> Result<()> {
    let total = rows(&state["resources"])
        .filter(|row| {
            row["key"]
                .as_str()
                .is_some_and(|key| key.starts_with("hit-dice."))
        })
        .map(|row| {
            if row["id"]
                .as_str()
                .and_then(|value| Uuid::parse_str(value).ok())
                == Some(id)
            {
                u64::from(replacement)
            } else {
                row["maximum"].as_u64().unwrap_or_default()
            }
        })
        .fold(0, u64::saturating_add);
    if state["level"].as_u64().is_some_and(|level| total <= level) {
        Ok(())
    } else {
        Err(Problem::conflict(
            "I dadi vita totali non possono superare il livello del personaggio.",
        ))
    }
}

fn resource_row<'a>(state: &'a mut Value, pool: &Pool) -> Result<&'a mut Value> {
    if state["resources"].is_null() {
        state["resources"] = json!([]);
    }
    let rows = state["resources"]
        .as_array_mut()
        .ok_or_else(Problem::internal)?;
    if let Some(index) = rows
        .iter()
        .position(|row| row["id"].as_str().and_then(|id| Uuid::parse_str(id).ok()) == Some(pool.id))
    {
        return Ok(&mut rows[index]);
    }
    let item = pool.charge_item.ok_or_else(Problem::internal)?;
    rows.push(json!({
        "id":pool.id, "itemChargeFor":item, "key":pool.key, "kind":pool.kind,
        "name":pool.name, "reference":pool.reference,
    }));
    rows.last_mut().ok_or_else(Problem::internal)
}

pub(super) fn settle_created_slots(state: &mut Value) -> Vec<(Value, Value)> {
    state["resources"].as_array_mut().into_iter().flatten().filter_map(|row| {
        let capacity = row["extraCapacity"].as_u64()?;
        let unspent = row["extraUnspent"].as_u64()?;
        let spent = capacity.checked_sub(unspent).filter(|spent| *spent > 0)?;
        let maximum = row["maximum"].as_u64()?.checked_sub(spent)?;
        let balance = |maximum| json!({"resourceId":row["id"],"current":row["current"],"maximum":maximum});
        let before = balance(row["maximum"].clone());
        let after = balance(json!(maximum));
        row["maximum"] = json!(maximum);
        row["extraCapacity"] = json!(unspent);
        Some((before, after))
    }).collect()
}

#[derive(Clone, Copy)]
pub(super) enum BalanceChange {
    Spend(u32),
    Recover(u32),
    Correct { current: u32, maximum: u32 },
    CreateExtraSlots { level: u8, amount: u32 },
}

#[derive(Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum ConversionId {
    SlotToWildShape,
    WildShapeToSlot,
    SlotToResource,
    Declared,
}

pub(super) fn historical_conversion(source: &EntryRef, option: &str) -> Option<ConversionId> {
    if source.pack_id != "official.phb-2024" || source.entry_id != WILD_RESURGENCE {
        return None;
    }
    match option {
        "slot-to-wild-shape" => Some(ConversionId::SlotToWildShape),
        "wild-shape-to-slot" => Some(ConversionId::WildShapeToSlot),
        _ => None,
    }
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Conversion {
    pub id: ConversionId,
    pub source: EntryRef,
    pub from_resource_id: Uuid,
    pub to_resource_id: Uuid,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub option_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub amounts: Option<ConversionAmounts>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frequency: Option<super::resource_conversions::Frequency>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub requires_turn_attestation: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_turn: Option<AbilityTurn>,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct ConversionAmounts {
    pub spend: u32,
    pub grant: u32,
    pub increases_capacity: bool,
}

impl Conversion {
    pub fn matches(&self, id: ConversionId, from_resource_id: Uuid) -> bool {
        self.id == id && self.from_resource_id == from_resource_id
    }

    pub fn apply(&self, pools: &[Pool], state: &mut Value) -> Result<(Value, Value)> {
        let (old_cost, new_cost) =
            update_balance(pools, state, self.from_resource_id, BalanceChange::Spend(1))?;
        let gain = match self.id {
            ConversionId::SlotToWildShape | ConversionId::SlotToResource => {
                BalanceChange::Recover(1)
            }
            ConversionId::WildShapeToSlot => BalanceChange::CreateExtraSlots {
                level: 1,
                amount: 1,
            },
            ConversionId::Declared => return Err(Problem::internal()),
        };
        let (old_gain, new_gain) = update_balance(pools, state, self.to_resource_id, gain)?;
        Ok((
            json!({"conversion":self.id,"resources":[old_cost,old_gain]}),
            json!({"conversion":self.id,"resources":[new_cost,new_gain]}),
        ))
    }
}

#[derive(Clone, Copy)]
pub(super) enum ConversionTurn {
    Physical,
    Blocked,
    Observed {
        visit: (Uuid, i32),
        token: AbilityTurn,
    },
}

impl ConversionTurn {
    pub fn new(turn: OwnTurn, used: Option<(Uuid, i32)>) -> Self {
        match turn {
            OwnTurn::Physical => Self::Physical,
            OwnTurn::Observed { visit, token } if Some(visit) != used => {
                Self::Observed { visit, token }
            }
            _ => Self::Blocked,
        }
    }

    pub fn project(self, conversions: &mut Vec<Conversion>) {
        conversions.retain_mut(|conversion| {
            if conversion.id != ConversionId::SlotToWildShape {
                return true;
            }
            match self {
                Self::Physical => true,
                Self::Blocked => false,
                Self::Observed { token, .. } => {
                    conversion.expected_turn = Some(token);
                    true
                }
            }
        });
    }

    pub fn claim(
        self,
        expected: Option<AbilityTurn>,
        confirmed: bool,
    ) -> Result<Option<(Uuid, i32)>> {
        match (self, expected) {
            (Self::Physical, None) if confirmed => Ok(None),
            (Self::Physical, None) => Err(Problem::bad(
                "Conferma di non aver già effettuato la conversione in questo turno.",
            )),
            (Self::Observed { visit, token }, Some(expected)) if expected == token => {
                Ok(Some(visit))
            }
            _ => Err(Problem::conflict(
                "La conversione è disponibile una volta durante il tuo turno. Aggiorna la scheda prima di riprovare.",
            )),
        }
    }
}

pub(super) fn conversions(
    pools: &[Pool],
    source: &SheetReference,
    wild_shape_to_slot_used: bool,
) -> Vec<Conversion> {
    let Some(wild_shape) = pools
        .iter()
        .find(|pool| pool.key.as_deref() == Some(WILD_SHAPE))
    else {
        return Vec::new();
    };
    let source = entry_reference(source);
    if wild_shape.current == 0 && wild_shape.maximum > 0 {
        return pools
            .iter()
            .filter(|pool| pool.slot() && pool.current > 0)
            .map(|pool| Conversion {
                id: ConversionId::SlotToWildShape,
                source: source.clone(),
                from_resource_id: pool.id,
                to_resource_id: wild_shape.id,
                option_id: None,
                amounts: None,
                frequency: None,
                requires_turn_attestation: None,
                expected_turn: None,
            })
            .collect();
    }
    if wild_shape.current > 0
        && !wild_shape_to_slot_used
        && let Some(slot) = pools
            .iter()
            .find(|pool| pool.first_level_slot() && pool.maximum < u64::from(u32::MAX))
    {
        return vec![Conversion {
            id: ConversionId::WildShapeToSlot,
            source,
            from_resource_id: wild_shape.id,
            to_resource_id: slot.id,
            option_id: None,
            amounts: None,
            frequency: None,
            requires_turn_attestation: None,
            expected_turn: None,
        }];
    }
    Vec::new()
}
