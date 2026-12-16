use std::collections::{BTreeMap, BTreeSet};

use grimoria_compendium::builder::EntryRef;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

use super::{
    LockedSheet, Mutation, PrivateState, Problem, Result, Tx,
    resources::{
        self, BalanceChange, Conversion, ConversionAmounts, ConversionId, ConversionTurn, Pool,
    },
};
use crate::platform::{
    builder::storage::SheetReference,
    combat::{AbilityTurn, OwnTurn},
};

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub(super) struct Uses {
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    turns: BTreeMap<String, (Uuid, i32)>,
    #[serde(skip_serializing_if = "BTreeSet::is_empty")]
    long_rest: BTreeSet<String>,
}

impl Uses {
    pub fn is_empty(&self) -> bool {
        self.turns.is_empty() && self.long_rest.is_empty()
    }

    pub fn finish_long_rest(&mut self) {
        self.long_rest.clear();
    }
}

#[derive(Deserialize)]
struct Definition {
    version: u8,
    options: Vec<OptionDefinition>,
}

#[derive(Deserialize)]
struct OptionDefinition {
    id: String,
    spend: Cost,
    grant: Grant,
    requires: Option<Requirements>,
    frequency: Frequency,
    rest: RestWindow,
}

#[derive(Deserialize)]
struct Cost {
    pool: PoolSelector,
    amount: u32,
}

#[derive(Deserialize)]
struct Grant {
    pool: PoolSelector,
    amount: u32,
    capacity: Capacity,
    expires: Option<Expiry>,
}

#[derive(Deserialize)]
struct Requirements {
    destination: Destination,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
enum Destination {
    Empty,
}

#[derive(Clone, Copy, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum Frequency {
    Unlimited,
    OnceOnOwnTurn,
    OncePerLongRest,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
enum RestWindow {
    Unavailable,
    BeforeRecovery,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
enum Capacity {
    Recover,
    ExtraSlot,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
enum Expiry {
    WhenSpent,
}

#[derive(Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
enum PoolSelector {
    AcquiredResource {
        target: String,
    },
    SpellSlot {
        kind_filter: SlotKind,
        level: Option<u8>,
    },
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
enum SlotKind {
    Standard,
    Pact,
    Either,
}

enum Selector {
    Acquired(EntryRef),
    SpellSlot(SlotKind, Option<u8>),
}

impl Selector {
    fn matches(&self, pool: &Pool) -> bool {
        match self {
            Self::Acquired(pin) => pool.has_exact_resource(pin),
            Self::SpellSlot(kind, level) => {
                pool.slot()
                    && level.is_none_or(|exact| pool.slot_level == Some(exact))
                    && match kind {
                        SlotKind::Standard => pool.kind == "spellSlot",
                        SlotKind::Pact => pool.kind == "pactSlot",
                        SlotKind::Either => true,
                    }
            }
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Link {
    release_id: Uuid,
    entry_id: String,
}

#[derive(sqlx::FromRow)]
struct Row {
    release_id: Uuid,
    entry_id: String,
    revision: i32,
    declaration: Value,
    links: Value,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Request {
    pub source: EntryRef,
    pub option_id: String,
    pub from_resource_id: Uuid,
    pub to_resource_id: Uuid,
    #[serde(default)]
    pub confirm_turn: bool,
    pub expected_turn: Option<AbilityTurn>,
}

impl Request {
    pub fn matches(&self, option: &Conversion) -> bool {
        option.id == ConversionId::Declared
            && option.source == self.source
            && option.option_id.as_deref() == Some(self.option_id.as_str())
            && option.from_resource_id == self.from_resource_id
            && option.to_resource_id == self.to_resource_id
    }
}

struct Rule {
    source: EntryRef,
    option_id: String,
    spend: Selector,
    spend_amount: u32,
    grant: Selector,
    grant_amount: u32,
    gain: BalanceChange,
    empty_destination: bool,
    frequency: Frequency,
    rest: RestWindow,
}

impl Rule {
    fn selector(
        selector: PoolSelector,
        path: &str,
        links: &Value,
        references: &[SheetReference],
    ) -> Option<Selector> {
        match selector {
            PoolSelector::AcquiredResource { target } => {
                let link: Link = serde_json::from_value(links[path].clone()).ok()?;
                let pin = references.iter().find(|pin| {
                    pin.release_id == link.release_id
                        && pin.entry_id == target
                        && link.entry_id == pin.entry_id
                        && matches!(pin.kind.as_str(), "feature" | "resource")
                })?;
                Some(Selector::Acquired(resources::entry_reference(pin)))
            }
            PoolSelector::SpellSlot { kind_filter, level } => {
                Some(Selector::SpellSlot(kind_filter, level))
            }
        }
    }

    fn from_option(
        source: EntryRef,
        index: usize,
        row: OptionDefinition,
        links: &Value,
        references: &[SheetReference],
    ) -> Option<Self> {
        let endpoint = |side| format!("/resourceConversions/options/{index}/{side}/pool/target");
        let spend = Self::selector(row.spend.pool, &endpoint("spend"), links, references)?;
        let grant = Self::selector(row.grant.pool, &endpoint("grant"), links, references)?;
        let gain = match (&row.grant.capacity, row.grant.expires, &grant) {
            (Capacity::Recover, None, _) => BalanceChange::Recover(row.grant.amount),
            (
                Capacity::ExtraSlot,
                Some(Expiry::WhenSpent),
                Selector::SpellSlot(SlotKind::Standard, Some(level)),
            ) => BalanceChange::CreateExtraSlots {
                level: *level,
                amount: row.grant.amount,
            },
            _ => return None,
        };
        Some(Self {
            source,
            option_id: row.id,
            spend,
            spend_amount: row.spend.amount,
            grant,
            grant_amount: row.grant.amount,
            gain,
            empty_destination: row
                .requires
                .is_some_and(|rule| matches!(rule.destination, Destination::Empty)),
            frequency: row.frequency,
            rest: row.rest,
        })
    }

    fn key(&self) -> String {
        format!(
            "{}/{}/{}",
            self.source.pack_id, self.source.entry_id, self.option_id
        )
    }

    fn historical(&self) -> Option<ConversionId> {
        resources::historical_conversion(&self.source, &self.option_id)
    }

    fn turn(&self, own_turn: OwnTurn, private: &PrivateState) -> ConversionTurn {
        let historical = (self.historical() == Some(ConversionId::SlotToWildShape))
            .then_some(private.slot_to_wild_shape_visit)
            .flatten();
        let used = match own_turn {
            OwnTurn::Observed { visit, .. }
                if historical == Some(visit)
                    || private.resource_conversion_uses.turns.get(&self.key()) == Some(&visit) =>
            {
                Some(visit)
            }
            _ => None,
        };
        ConversionTurn::new(own_turn, used)
    }

    fn exhausted(&self, private: &PrivateState) -> bool {
        self.frequency == Frequency::OncePerLongRest
            && (private
                .resource_conversion_uses
                .long_rest
                .contains(&self.key())
                || self.historical() == Some(ConversionId::WildShapeToSlot)
                    && private.wild_shape_to_slot_used)
    }

    fn affordable(&self, pool: &Pool) -> bool {
        self.spend.matches(pool) && pool.current >= u64::from(self.spend_amount)
    }

    fn fits(&self, pool: &Pool) -> bool {
        self.grant.matches(pool)
            && (!self.empty_destination || pool.current == 0)
            && match self.gain {
                BalanceChange::Recover(amount) => pool.recoverable() >= u64::from(amount),
                BalanceChange::CreateExtraSlots { amount, .. } => {
                    pool.maximum <= u64::from(u32::MAX - amount)
                }
                _ => false,
            }
    }
}

#[derive(Default)]
pub(super) struct Rules {
    sources: BTreeSet<EntryRef>,
    options: Vec<Rule>,
}

impl Rules {
    pub fn replaces_legacy(&self, source: &SheetReference) -> bool {
        self.sources.contains(&resources::entry_reference(source))
    }

    pub fn reads_turns(&self) -> bool {
        self.options
            .iter()
            .any(|option| option.frequency == Frequency::OnceOnOwnTurn)
    }

    pub fn refresh_pending(
        &self,
        pending: &mut Vec<Conversion>,
        pools: &[Pool],
        private: &PrivateState,
        turn: OwnTurn,
    ) {
        let current = self.offers(pools, private, Some(turn), true);
        pending.retain_mut(|stored| {
            if stored.id != ConversionId::Declared {
                return true;
            }
            if let Some(available) = current.iter().find(|row| {
                row.source == stored.source
                    && row.option_id == stored.option_id
                    && row.from_resource_id == stored.from_resource_id
                    && row.to_resource_id == stored.to_resource_id
            }) {
                *stored = available.clone();
                return true;
            }
            false
        });
    }

    pub fn offers(
        &self,
        pools: &[Pool],
        private: &PrivateState,
        own_turn: Option<OwnTurn>,
        during_rest: bool,
    ) -> Vec<Conversion> {
        let mut conversions = Vec::new();
        for rule in &self.options {
            if rule.exhausted(private)
                || during_rest && !matches!(rule.rest, RestWindow::BeforeRecovery)
            {
                continue;
            }
            let mut expected_turn = None;
            if let Some(turn) = own_turn
                && rule.frequency == Frequency::OnceOnOwnTurn
            {
                match rule.turn(turn, private) {
                    ConversionTurn::Blocked => continue,
                    ConversionTurn::Observed { token, .. } => expected_turn = Some(token),
                    ConversionTurn::Physical => {}
                }
            }
            for from in pools.iter().filter(|pool| rule.affordable(pool)) {
                for to in pools
                    .iter()
                    .filter(|pool| pool.id != from.id && rule.fits(pool))
                {
                    conversions.push(Conversion {
                        id: ConversionId::Declared,
                        source: rule.source.clone(),
                        from_resource_id: from.id,
                        to_resource_id: to.id,
                        option_id: Some(rule.option_id.clone()),
                        amounts: Some(ConversionAmounts {
                            spend: rule.spend_amount,
                            grant: rule.grant_amount,
                            increases_capacity: matches!(
                                rule.gain,
                                BalanceChange::CreateExtraSlots { .. }
                            ),
                        }),
                        frequency: Some(rule.frequency),
                        requires_turn_attestation: (own_turn.is_some()
                            && rule.frequency == Frequency::OnceOnOwnTurn
                            && expected_turn.is_none())
                        .then_some(true),
                        expected_turn,
                    });
                }
            }
        }
        conversions
    }

    pub fn apply(
        &self,
        input: &Request,
        pools: &[Pool],
        state: &mut Value,
        private: &mut PrivateState,
        own_turn: OwnTurn,
        during_rest: bool,
    ) -> Result<Mutation> {
        let unavailable =
            || Problem::conflict("La conversione non è disponibile con questi saldi.");
        let rule = self
            .options
            .iter()
            .find(|rule| rule.source == input.source && rule.option_id == input.option_id)
            .ok_or_else(unavailable)?;
        if rule.exhausted(private)
            || during_rest && !matches!(rule.rest, RestWindow::BeforeRecovery)
            || input.from_resource_id == input.to_resource_id
            || !pools
                .iter()
                .any(|pool| pool.id == input.from_resource_id && rule.affordable(pool))
            || !pools
                .iter()
                .any(|pool| pool.id == input.to_resource_id && rule.fits(pool))
        {
            return Err(unavailable());
        }
        let visit = match rule.frequency {
            Frequency::OnceOnOwnTurn => rule
                .turn(own_turn, private)
                .claim(input.expected_turn, input.confirm_turn)?,
            _ if input.expected_turn.is_some() => return Err(unavailable()),
            _ => None,
        };
        let (old_cost, new_cost) = resources::update_balance(
            pools,
            state,
            input.from_resource_id,
            BalanceChange::Spend(rule.spend_amount),
        )?;
        let (old_gain, new_gain) =
            resources::update_balance(pools, state, input.to_resource_id, rule.gain)?;
        if let Some(visit) = visit {
            private
                .resource_conversion_uses
                .turns
                .insert(rule.key(), visit);
            if rule.historical() == Some(ConversionId::SlotToWildShape) {
                private.slot_to_wild_shape_visit = Some(visit);
            }
        }
        if rule.frequency == Frequency::OncePerLongRest {
            private
                .resource_conversion_uses
                .long_rest
                .insert(rule.key());
            if rule.historical() == Some(ConversionId::WildShapeToSlot) {
                private.wild_shape_to_slot_used = true;
            }
        }
        Ok(Mutation::Resources {
            before: json!({"conversion":ConversionId::Declared,"resources":[old_cost,old_gain]}),
            after: json!({"conversion":ConversionId::Declared,"resources":[new_cost,new_gain]}),
            update_private: visit.is_some() || rule.frequency == Frequency::OncePerLongRest,
        })
    }
}

pub(super) async fn qualified(
    tx: &mut Tx<'_>,
    sheet: &LockedSheet,
    references: &[SheetReference],
) -> Result<Rules> {
    let pins: Vec<_> = references
        .iter()
        .filter(|pin| pin.kind == "feature" && resources::acquired(pin, &sheet.report).is_some())
        .collect();
    if pins.is_empty() {
        return Ok(Rules::default());
    }
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT e.release_id, e.entry_id, e.revision, e.entry#>'{data,resourceConversions}' AS declaration,
           coalesce((SELECT jsonb_object_agg(link.kind, jsonb_build_object('releaseId',link.target_release_id,'entryId',link.target_entry_id))
                     FROM grimoria.catalog_relations link
                     WHERE link.release_id=e.release_id AND link.entry_id=e.entry_id
                        AND link.kind LIKE '/resourceConversions/options/%/pool/target'), '{}'::jsonb) AS links
         FROM unnest($1::uuid[], $2::text[], $3::integer[]) AS pin(release_id,entry_id,revision)
         JOIN grimoria.catalog_entries e USING (release_id,entry_id,revision)
         WHERE e.kind='feature' AND e.entry#>'{data,resourceConversions}' IS NOT NULL
         ORDER BY e.entry_id,e.release_id",
    )
    .bind(pins.iter().map(|pin| pin.release_id).collect::<Vec<_>>())
    .bind(pins.iter().map(|pin| pin.entry_id.as_str()).collect::<Vec<_>>())
    .bind(pins.iter().map(|pin| pin.revision).collect::<Vec<_>>())
    .fetch_all(&mut **tx).await?;
    let mut result = Rules::default();
    for row in rows {
        let Some(pin) = pins.iter().find(|pin| {
            pin.release_id == row.release_id
                && pin.entry_id == row.entry_id
                && pin.revision == row.revision
        }) else {
            continue;
        };
        let source = resources::entry_reference(pin);
        if !result.sources.insert(source.clone()) {
            continue;
        }
        let definition: Definition =
            serde_json::from_value(row.declaration).map_err(|_| Problem::internal())?;
        if definition.version != 1 {
            return Err(Problem::internal());
        }
        result
            .options
            .extend(
                definition
                    .options
                    .into_iter()
                    .enumerate()
                    .filter_map(|(index, option)| {
                        Rule::from_option(source.clone(), index, option, &row.links, references)
                    }),
            );
    }
    Ok(result)
}
