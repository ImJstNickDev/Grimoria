use std::collections::{BTreeMap, BTreeSet};

use axum::http::StatusCode;
use grimoria_compendium::{
    builder::EntryRef,
    hit_points::HitPoints,
    rests::{hit_die_healing, long_rest_hit_points},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

use super::{
    InspirationGrant, InspirationOrigin, LockedSheet, PrivateState, resource_conversions,
    resources::{
        self, BalanceChange, Conversion, ConversionId, ConversionTurn, Pool, RESOURCEFUL,
        WILD_RESURGENCE, acquired, active_capability, entry_reference, pack_reference,
        read_reference, rows, same_reference,
    },
};
use crate::platform::{
    Problem, Result,
    builder::{runtime_statistics, storage::SheetReference},
    combat::{AbilityTurn, OwnTurn},
    game::effects::{exhaustion, rest_reduction},
};

pub(super) use grimoria_compendium::rests::{RestEdition, RestKind};

pub(super) mod feature_data;
mod preparation;
pub(in crate::platform::game) mod rest_choice;
pub(super) mod rest_song;
pub(super) mod slot_recovery;
mod sorcery;
pub(super) mod traits;
pub(super) use preparation::{
    PreparedSpells, Spell as StudySpell, prepared_spells, refresh_preparation_choice,
    replace_from_spellbook, study_preparation, study_sources, tracked_spells, validate_preparation,
};
pub(super) use traits::portent_count;

pub(super) async fn prepare_choices(
    tx: &mut super::super::Tx<'_>,
    campaign: Uuid,
    kind: RestKind,
    sheet: &LockedSheet,
    references: &[SheetReference],
    outcome: &mut Outcome,
) -> Result<()> {
    preparation::prepare_choices(tx, campaign, kind, sheet, references, outcome).await?;
    rest_choice::prepare(tx, campaign, kind, sheet, references, outcome).await?;
    super::d20_substitution::rest_choices(tx, kind, sheet, references, &mut outcome.pending).await
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub(super) enum Choice {
    SpendHitDice {
        constitution_modifier: i32,
        dice: Vec<DiePool>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        song_faces: Option<u8>,
    },
    RestSong {
        faces: u8,
    },
    RecoverHitDice {
        limit: u64,
        dice: Vec<DiePool>,
    },
    MeditateForKi {
        resource_id: Uuid,
        amount: u64,
        source: EntryRef,
    },
    ConvertWildShape {
        conversions: Vec<Conversion>,
        deferred: BTreeSet<Uuid>,
    },
    ConvertResources {
        conversions: Vec<Conversion>,
        deferred: BTreeSet<Uuid>,
    },
    RecoverSorceryPoints {
        source: EntryRef,
        resource_id: Uuid,
        limit: u32,
    },
    RecoverSpellSlots {
        plan: slot_recovery::Plan,
    },
    RecordPortent {
        count: usize,
        source: EntryRef,
    },
    RecordD20Substitution {
        count: usize,
        source: EntryRef,
        name: String,
    },
    GrantResourceful {
        source: EntryRef,
    },
    PrepareSpells {
        classes: Vec<preparation::PreparationPlan>,
    },
    AcknowledgePreparation {
        sources: Vec<PreparationSource>,
    },
    RestChoice {
        plan: rest_choice::Plan,
    },
    ReplaceRestProficiency {
        plan: rest_choice::proficiency::Plan,
    },
}

impl Choice {
    pub fn conversion_options(&self) -> Option<&[Conversion]> {
        match self {
            Self::ConvertWildShape { conversions, .. }
            | Self::ConvertResources { conversions, .. } => Some(conversions),
            _ => None,
        }
    }

    pub(super) fn retain_resources(&mut self, resources: &BTreeSet<Uuid>) -> bool {
        match self {
            Self::RecoverSorceryPoints { resource_id, .. }
            | Self::MeditateForKi { resource_id, .. } => resources.contains(resource_id),
            Self::SpendHitDice { dice, .. } | Self::RecoverHitDice { dice, .. } => {
                dice.retain(|die| resources.contains(&die.resource_id));
                !dice.is_empty()
            }
            Self::ConvertWildShape { conversions, .. }
            | Self::ConvertResources { conversions, .. } => {
                conversions.retain(|conversion| {
                    resources.contains(&conversion.from_resource_id)
                        && resources.contains(&conversion.to_resource_id)
                });
                !conversions.is_empty()
            }
            _ => true,
        }
    }

    pub(super) fn blocks_next_rest(&self) -> bool {
        matches!(
            self,
            Self::ConvertWildShape { .. }
                | Self::ConvertResources { .. }
                | Self::RecoverHitDice { .. }
                | Self::SpendHitDice { .. }
                | Self::RestSong { .. }
                | Self::RecoverSorceryPoints { .. }
                | Self::RecoverSpellSlots { .. }
                | Self::MeditateForKi { .. }
        )
    }

    pub(super) fn retain_visible(&mut self, references: &[SheetReference]) -> bool {
        let visible = |source: &EntryRef| {
            references
                .iter()
                .any(|reference| same_reference(reference, source))
        };
        match self {
            Self::ConvertWildShape { conversions, .. }
            | Self::ConvertResources { conversions, .. } => {
                conversions.retain(|conversion| visible(&conversion.source));
                !conversions.is_empty()
            }
            Self::RecordPortent { source, .. }
            | Self::RecordD20Substitution { source, .. }
            | Self::GrantResourceful { source }
            | Self::RecoverSorceryPoints { source, .. }
            | Self::MeditateForKi { source, .. } => visible(source),
            Self::PrepareSpells { classes } => {
                classes.retain(|class| visible(&class.class));
                !classes.is_empty()
            }
            Self::RestChoice { plan } => visible(&plan.source) && visible(&plan.feature),
            Self::ReplaceRestProficiency { plan } => visible(&plan.source),
            Self::RecoverSpellSlots { plan } => visible(&plan.source),
            Self::AcknowledgePreparation { sources } => {
                sources.retain(|source| visible(&source.reference));
                !sources.is_empty()
            }
            _ => true,
        }
    }
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct DiePool {
    pub resource_id: Uuid,
    pub faces: u8,
    pub current: u64,
    pub maximum: u64,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct PreparationSource {
    reference: EntryRef,
    #[serde(skip_serializing_if = "Option::is_none")]
    limit: Option<u8>,
}

#[derive(Deserialize, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub(super) enum Resolution {
    Skip,
    SpendHitDice {
        rolls: Vec<DieRoll>,
    },
    RestSong {
        result: u8,
    },
    RecoverHitDice {
        allocations: Vec<DieAllocation>,
    },
    MeditateForKi,
    ConvertWildShape {
        conversion_id: ConversionId,
        from_resource_id: Uuid,
        #[serde(default)]
        confirm_turn: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        expected_turn: Option<AbilityTurn>,
    },
    ConvertResources {
        conversion: resource_conversions::Request,
    },
    RecoverSorceryPoints {
        amount: u32,
    },
    RecoverSpellSlots {
        allocations: Vec<DieAllocation>,
        #[serde(default)]
        confirmed: bool,
    },
    RecordPortent {
        results: Vec<u8>,
    },
    RecordD20Substitution {
        results: Vec<u8>,
    },
    GrantResourceful,
    PrepareSpells {
        changes: Vec<preparation::PreparedSpells>,
    },
    AcknowledgePreparation,
    RestChoice {
        confirmed: bool,
        option: Option<String>,
        proficiencies: Vec<EntryRef>,
    },
    ReplaceRestProficiency {
        selected: EntryRef,
    },
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct DieRoll {
    resource_id: Uuid,
    result: u8,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct DieAllocation {
    resource_id: Uuid,
    amount: u32,
}

pub(super) struct Outcome {
    pub pending: Vec<Choice>,
    pub before: Value,
    pub after: Value,
}

impl Outcome {
    pub(super) fn revived(&self) -> bool {
        self.before["hitPoints"]["current"] == 0
            && self.after["hitPoints"]["current"]
                .as_u64()
                .is_some_and(|hp| hp > 0)
    }
}

pub(super) fn edition_for_sheet(configured: Option<&str>, sheet: &LockedSheet) -> RestEdition {
    if configured.is_none() {
        let mut classes = rows(&sheet.build["classes"]).peekable();
        if classes.peek().is_some()
            && classes.all(|class| {
                read_reference(class).is_some_and(|reference| {
                    reference.pack_id == "official.phb-2014"
                        && reference.legacy_revision() == Some(3)
                        && reference.entry_id.starts_with("class.phb-2014.")
                })
            })
        {
            return RestEdition::Legacy;
        }
    }
    RestEdition::parse(configured)
}

fn hit_points(state: &Value) -> Result<HitPoints> {
    exhaustion::hit_points(state)
        .map_err(|_| Problem::conflict("I punti ferita della scheda richiedono una verifica."))
}

fn constitution(sheet: &LockedSheet, references: &[SheetReference]) -> Option<i32> {
    let stats = runtime_statistics::project(
        &sheet.mode,
        &sheet.build,
        &sheet.state,
        Some(&sheet.report),
        references,
    );
    let value = stats.values.get("ability.con.modifier")?.value;
    (value.fract() == 0.0 && (i32::MIN as f64..=i32::MAX as f64).contains(&value))
        .then_some(value as i32)
}

pub(super) fn requirements(
    kind: RestKind,
    edition: RestEdition,
    sheet: &LockedSheet,
) -> Result<()> {
    if edition.requires_positive_hp(kind) && hit_points(&sheet.state)?.current == 0 {
        Err(Problem::new(
            StatusCode::CONFLICT,
            "rest_minimum_hp",
            "Per iniziare questo riposo serve almeno 1 punto ferita.",
        ))
    } else {
        Ok(())
    }
}

fn dice(pools: &[Pool]) -> impl Iterator<Item = DiePool> {
    pools.iter().filter_map(|pool| {
        Some(DiePool {
            resource_id: pool.id,
            faces: pool.hit_die_faces()?,
            current: pool.current,
            maximum: pool.maximum,
        })
    })
}

pub(super) fn short_hit_dice_choice(
    sheet: &LockedSheet,
    references: &[SheetReference],
    pools: &[Pool],
) -> Result<Option<Choice>> {
    if !rest_song::can_heal(sheet)? {
        return Ok(None);
    }
    let dice: Vec<_> = dice(pools).filter(|pool| pool.current > 0).collect();
    let Some(constitution_modifier) = constitution(sheet, references) else {
        return Ok(None);
    };
    Ok((!dice.is_empty()).then_some(Choice::SpendHitDice {
        constitution_modifier,
        dice,
        song_faces: None,
    }))
}

fn recover(state: &mut Value, pools: &[Pool], pool: &Pool, amount: u64) -> Result<()> {
    if amount > 0 {
        let amount = u32::try_from(amount).map_err(|_| Problem::internal())?;
        resources::update_balance(pools, state, pool.id, BalanceChange::Recover(amount))?;
    }
    Ok(())
}

fn refresh(
    kind: RestKind,
    sheet: &mut LockedSheet,
    references: &[SheetReference],
    select: impl Fn(Uuid) -> bool,
) -> Result<()> {
    let pools = resources::visible_pools(&sheet.state, &sheet.report, references);
    for pool in pools.iter().filter(|pool| select(pool.id)) {
        recover(&mut sheet.state, &pools, pool, pool.rest_recovery(kind))?;
    }
    Ok(())
}

fn long_rest_dice(
    edition: RestEdition,
    sheet: &mut LockedSheet,
    pools: &[Pool],
) -> Result<Option<Choice>> {
    let dice: Vec<_> = dice(pools)
        .filter(|pool| pool.maximum > pool.current)
        .collect();
    let spent = dice
        .iter()
        .map(|pool| pool.maximum - pool.current)
        .sum::<u64>();
    let level = sheet.state["level"]
        .as_u64()
        .and_then(|level| u32::try_from(level).ok());
    let Some(limit) = edition
        .recovered_hit_dice(level, spent)
        .filter(|&limit| limit > 0)
    else {
        return Ok(None);
    };
    if limit < spent && dice.len() > 1 {
        return Ok(Some(Choice::RecoverHitDice { limit, dice }));
    }
    for pool in pools.iter().filter(|pool| pool.hit_die_faces().is_some()) {
        recover(
            &mut sheet.state,
            pools,
            pool,
            limit.min(pool.maximum.saturating_sub(pool.current)),
        )?;
    }
    Ok(None)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Balance {
    resource_id: Uuid,
    current: u64,
    maximum: u64,
}

struct Snapshot {
    points: HitPoints,
    exhaustion: Option<u8>,
    balances: BTreeMap<Uuid, (u64, u64)>,
    converted: bool,
    inspiration: Value,
    portent: Vec<u8>,
    rest_choices: Vec<rest_choice::Summary>,
    rest_reductions: Vec<rest_reduction::Summary>,
    used_recoveries: BTreeSet<EntryRef>,
}

impl Snapshot {
    fn new(sheet: &LockedSheet, private: &PrivateState, pools: &[Pool]) -> Result<Self> {
        Ok(Self {
            points: hit_points(&sheet.state)?,
            exhaustion: exhaustion::level(&sheet.state)?,
            balances: pools
                .iter()
                .map(|pool| (pool.id, (pool.current, pool.maximum)))
                .collect(),
            converted: private.wild_shape_to_slot_used,
            inspiration: private.inspiration_history(),
            portent: private.portent.clone(),
            rest_choices: rest_choice::summarize(&sheet.state),
            rest_reductions: rest_reduction::summaries(&sheet.state)?,
            used_recoveries: private.resource_recovery_used.clone(),
        })
    }

    fn changes(&self, other: &Self) -> Value {
        let resources: Vec<_> = self
            .balances
            .iter()
            .filter(|(id, balance)| other.balances.get(id) != Some(balance))
            .map(|(&resource_id, &(current, maximum))| Balance {
                resource_id,
                current,
                maximum,
            })
            .collect();
        let mut summary = json!({"resources": resources});
        if self.points != other.points {
            summary["hitPoints"] = json!(self.points);
        }
        if self.exhaustion != other.exhaustion {
            summary["exhaustionLevel"] = json!(self.exhaustion.unwrap_or_default());
        }
        if self.converted != other.converted {
            summary["wildShapeToSlotUsed"] = json!(self.converted);
        }
        if self.inspiration != other.inspiration {
            summary["inspiration"] = self.inspiration.clone();
        }
        if self.portent != other.portent {
            summary["portent"] = json!(self.portent);
        }
        if self.rest_choices != other.rest_choices {
            summary["restChoices"] = json!(self.rest_choices);
        }
        if self.rest_reductions != other.rest_reductions {
            summary["restReductions"] = json!(self.rest_reductions);
        }
        if self.used_recoveries != other.used_recoveries {
            summary["usedResourceRecoveries"] = json!(self.used_recoveries);
        }
        summary
    }

    fn outcome(self, other: Self, pending: Vec<Choice>) -> Outcome {
        Outcome {
            pending,
            before: self.changes(&other),
            after: other.changes(&self),
        }
    }
}

#[cfg(test)]
pub(super) fn begin(
    kind: RestKind,
    edition: RestEdition,
    sheet: &mut LockedSheet,
    private: &mut PrivateState,
    references: &[SheetReference],
) -> Result<Outcome> {
    begin_attested(
        kind,
        edition,
        sheet,
        private,
        references,
        &resource_conversions::Rules::default(),
        false,
        &BTreeSet::new(),
    )
}

pub(super) fn begin_attested(
    kind: RestKind,
    edition: RestEdition,
    sheet: &mut LockedSheet,
    private: &mut PrivateState,
    references: &[SheetReference],
    declared: &resource_conversions::Rules,
    sustenance_confirmed: bool,
    confirmed_reductions: &BTreeSet<Uuid>,
) -> Result<Outcome> {
    let pools = resources::visible_pools(&sheet.state, &sheet.report, references);
    let before = Snapshot::new(sheet, private, &pools)?;
    let mut pending = Vec::new();

    if let Some((pool, source, amount)) = resources::legacy_ki(&sheet.report, references, &pools) {
        pending.push(Choice::MeditateForKi {
            resource_id: pool.id,
            amount,
            source: entry_reference(source),
        });
    }

    let mut conversions = active_capability(&sheet.report, references, WILD_RESURGENCE)
        .filter(|source| !declared.replaces_legacy(source))
        .map(|source| resources::conversions(&pools, source, private.wild_shape_to_slot_used))
        .unwrap_or_default();
    let declared_options = declared.offers(&pools, private, None, true);
    let has_declared = !declared_options.is_empty();
    conversions.extend(declared_options);
    let deferred: BTreeSet<_> = conversions
        .iter()
        .flat_map(|conversion| [conversion.from_resource_id, conversion.to_resource_id])
        .collect();
    if !conversions.is_empty() {
        pending.push(if has_declared {
            Choice::ConvertResources {
                conversions,
                deferred: deferred.clone(),
            }
        } else {
            Choice::ConvertWildShape {
                conversions,
                deferred: deferred.clone(),
            }
        });
    }

    if kind == RestKind::Short
        && let Some(choice) = sorcery::offer(sheet, private, references, &pools)
    {
        pending.push(choice);
    }
    rest_reduction::recover(kind, &mut sheet.state, confirmed_reductions)?;
    private.resource_recovery_used.clear();
    let prevents_healing =
        crate::platform::game::effects::prevents_healing(sheet.state.get("effects"))?;
    match kind {
        RestKind::Short => pending.extend(short_hit_dice_choice(sheet, references, &pools)?),
        RestKind::Long => {
            rest_choice::expire(&mut sheet.state);
            private.sorcerous_restoration_used = false;
            private.slot_recovery_uses.long_rest();
            private.target_cast_uses.clear();
            let recovery = crate::platform::game::effects::recovery_restrictions(&sheet.state)?;
            let healing_blocked = prevents_healing
                || (recovery.no_long_rest_healing_or_exhaustion && before.exhaustion.is_some());
            exhaustion::recover(&mut sheet.state, sustenance_confirmed)?;
            let recovered = long_rest_hit_points(hit_points(&sheet.state)?);
            if !healing_blocked {
                sheet.state["hitPoints"]["current"] = json!(recovered.current);
            }
            sheet.state["hitPoints"]["temporary"] = json!(recovered.temporary);
            crate::platform::game::transformation::reconcile_recovery(&mut sheet.state)?;
            if let Some(choice) = long_rest_dice(edition, sheet, &pools)? {
                pending.push(choice);
            }
            if let Some((count, source)) = traits::portent(sheet, references) {
                pending.push(Choice::RecordPortent {
                    count,
                    source: entry_reference(source),
                });
            }
            private.portent.clear();
            private.d20_substitution.clear();
            if let Some(source) = active_capability(&sheet.report, references, RESOURCEFUL) {
                let source = entry_reference(source);
                if private.inspiration.is_some() && private.excess_inspiration.is_some() {
                    pending.push(Choice::GrantResourceful { source });
                } else {
                    private.grant(InspirationGrant {
                        origin: InspirationOrigin::Resourceful,
                        reference: Some(source),
                    })?;
                }
            }
            if deferred.is_empty() {
                finish_long_conversion(sheet, private);
            }
        }
    }
    private.action_surge_used = 0;
    let sources = traits::preparation_sources(kind, sheet, references);
    if !sources.is_empty() {
        pending.push(Choice::AcknowledgePreparation { sources });
    }
    refresh(kind, sheet, references, |id| !deferred.contains(&id))?;
    let pools = resources::visible_pools(&sheet.state, &sheet.report, references);
    Ok(before.outcome(Snapshot::new(sheet, private, &pools)?, pending))
}

fn finish_long_conversion(sheet: &mut LockedSheet, private: &mut PrivateState) {
    resources::settle_created_slots(&mut sheet.state);
    private.wild_shape_to_slot_used = false;
    private.resource_conversion_uses.finish_long_rest();
}

fn finish_deferred(
    kind: RestKind,
    sheet: &mut LockedSheet,
    private: &mut PrivateState,
    references: &[SheetReference],
    deferred: &BTreeSet<Uuid>,
) -> Result<()> {
    if kind == RestKind::Long {
        finish_long_conversion(sheet, private);
    }
    refresh(kind, sheet, references, |id| deferred.contains(&id))
}

pub(super) fn preview(
    kind: RestKind,
    edition: RestEdition,
    sheet: &LockedSheet,
    private: &PrivateState,
    references: &[SheetReference],
    declared: &resource_conversions::Rules,
) -> Result<Outcome> {
    let sheet = &mut LockedSheet {
        character_id: sheet.character_id,
        account_id: sheet.account_id,
        active: sheet.active,
        mode: sheet.mode.clone(),
        revision: sheet.revision,
        build: sheet.build.clone(),
        state: sheet.state.clone(),
        report: sheet.report.clone(),
    };
    let private = &mut PrivateState {
        inspiration: private.inspiration.clone(),
        excess_inspiration: private.excess_inspiration.clone(),
        wild_shape_to_slot_used: private.wild_shape_to_slot_used,
        slot_to_wild_shape_visit: private.slot_to_wild_shape_visit,
        resource_conversion_uses: private.resource_conversion_uses.clone(),
        sorcerous_restoration_used: private.sorcerous_restoration_used,
        slot_recovery_uses: private.slot_recovery_uses.clone(),
        resource_recovery_used: private.resource_recovery_used.clone(),
        portent: private.portent.clone(),
        d20_substitution: private.d20_substitution.clone(),
        d20_substitution_turns: private.d20_substitution_turns.clone(),
        favorites: Default::default(),
        action_surge_used: private.action_surge_used,
        target_cast_uses: Default::default(),
    };
    let pools = resources::visible_pools(&sheet.state, &sheet.report, references);
    let before = Snapshot::new(sheet, private, &pools)?;
    let Outcome { pending, .. } = begin_attested(
        kind,
        edition,
        sheet,
        private,
        references,
        declared,
        false,
        &BTreeSet::new(),
    )?;
    for choice in pending
        .iter()
        .filter(|choice| choice.conversion_options().is_some())
    {
        resolve(
            kind,
            edition,
            sheet,
            private,
            references,
            choice,
            Resolution::Skip,
            OwnTurn::Physical,
            declared,
        )?;
    }
    let pools = resources::visible_pools(&sheet.state, &sheet.report, references);
    Ok(before.outcome(Snapshot::new(sheet, private, &pools)?, pending))
}

#[allow(clippy::too_many_arguments)]
pub(super) fn resolve(
    kind: RestKind,
    edition: RestEdition,
    sheet: &mut LockedSheet,
    private: &mut PrivateState,
    references: &[SheetReference],
    choice: &Choice,
    resolution: Resolution,
    own_turn: OwnTurn,
    declared: &resource_conversions::Rules,
) -> Result<Outcome> {
    let pools = resources::visible_pools(&sheet.state, &sheet.report, references);
    let before = Snapshot::new(sheet, private, &pools)?;
    let mut pending = Vec::new();
    match (choice, resolution) {
        (
            Choice::ConvertWildShape { deferred, .. } | Choice::ConvertResources { deferred, .. },
            Resolution::Skip,
        ) => {
            finish_deferred(kind, sheet, private, references, deferred)?;
        }
        (
            Choice::ConvertResources {
                conversions,
                deferred,
            },
            Resolution::ConvertResources { conversion },
        ) if conversions.iter().any(|option| conversion.matches(option)) => {
            declared.apply(
                &conversion,
                &pools,
                &mut sheet.state,
                private,
                own_turn,
                true,
            )?;
            finish_deferred(kind, sheet, private, references, deferred)?;
        }
        (
            Choice::ConvertWildShape {
                conversions,
                deferred,
            }
            | Choice::ConvertResources {
                conversions,
                deferred,
            },
            Resolution::ConvertWildShape {
                conversion_id,
                from_resource_id,
                confirm_turn,
                expected_turn,
            },
        ) if conversion_id != ConversionId::Declared => {
            let visit = if conversion_id == ConversionId::SlotToWildShape {
                ConversionTurn::new(own_turn, private.slot_to_wild_shape_visit)
                    .claim(expected_turn, confirm_turn)?
            } else {
                None
            };
            let source = active_capability(&sheet.report, references, WILD_RESURGENCE)
                .filter(|source| !declared.replaces_legacy(source))
                .ok_or_else(Problem::missing)?;
            let allowed = conversions
                .iter()
                .any(|row| row.matches(conversion_id, from_resource_id));
            let current = resources::conversions(&pools, source, private.wild_shape_to_slot_used);
            current
                .iter()
                .find(|row| allowed && row.matches(conversion_id, from_resource_id))
                .ok_or_else(|| {
                    Problem::conflict("La conversione non è disponibile con questi saldi.")
                })?
                .apply(&pools, &mut sheet.state)?;
            if conversion_id == ConversionId::WildShapeToSlot {
                private.wild_shape_to_slot_used = true;
            }
            if visit.is_some() {
                private.slot_to_wild_shape_visit = visit;
            }
            finish_deferred(kind, sheet, private, references, deferred)?;
        }
        (
            Choice::SpendHitDice {
                dice, song_faces, ..
            },
            Resolution::SpendHitDice { rolls },
        ) => {
            spend_dice(
                edition,
                sheet,
                references,
                &pools,
                dice,
                rolls,
                before.points,
            )?;
            if let Some(faces) = song_faces
                && hit_points(&sheet.state)?.current > before.points.current
                && rest_song::can_heal(sheet)?
            {
                pending.push(Choice::RestSong { faces: *faces });
            }
        }
        (Choice::RestSong { faces }, Resolution::RestSong { result })
            if kind == RestKind::Short =>
        {
            rest_song::heal(sheet, *faces, result)?;
        }
        (Choice::RecoverHitDice { limit, dice }, Resolution::RecoverHitDice { allocations }) => {
            allocate_dice(sheet, &pools, dice, *limit, allocations)?;
        }
        (
            Choice::MeditateForKi {
                resource_id,
                amount,
                source,
            },
            Resolution::MeditateForKi,
        ) => {
            let (pool, feature, recoverable) =
                resources::legacy_ki(&sheet.report, references, &pools)
                    .ok_or_else(Problem::missing)?;
            if *resource_id != pool.id || !same_reference(feature, source) {
                return Err(Problem::missing());
            }
            recover(&mut sheet.state, &pools, pool, recoverable.min(*amount))?;
        }
        (
            Choice::RecoverSorceryPoints {
                resource_id, limit, ..
            },
            Resolution::RecoverSorceryPoints { amount },
        ) if kind == RestKind::Short => {
            sorcery::apply(
                sheet,
                private,
                references,
                &pools,
                *resource_id,
                *limit,
                amount,
            )?;
        }
        (
            Choice::RecoverSpellSlots { plan },
            Resolution::RecoverSpellSlots {
                allocations,
                confirmed,
            },
        ) if kind == RestKind::Short => {
            slot_recovery::apply(plan, &allocations, confirmed, sheet, private, &pools)?;
        }
        (Choice::RecordPortent { count, source }, Resolution::RecordPortent { results }) => {
            let qualified =
                traits::portent(sheet, references).is_some_and(|(current_count, pin)| {
                    current_count == *count && same_reference(pin, source)
                });
            if !qualified
                || results.len() != *count
                || !results.iter().all(|result| (1..=20).contains(result))
            {
                return Err(Problem::bad(
                    "Registra tutti i risultati naturali dei d20 di Portento.",
                ));
            }
            private.portent = results;
        }
        (
            Choice::RecordD20Substitution { count, source, .. },
            Resolution::RecordD20Substitution { results },
        ) if kind == RestKind::Long => {
            super::d20_substitution::record(private, source.clone(), *count, results)?;
        }
        (Choice::GrantResourceful { source }, Resolution::GrantResourceful)
            if kind == RestKind::Long =>
        {
            let pin = active_capability(&sheet.report, references, RESOURCEFUL)
                .filter(|pin| same_reference(pin, source))
                .ok_or_else(Problem::missing)?;
            private.grant(InspirationGrant {
                origin: InspirationOrigin::Resourceful,
                reference: Some(entry_reference(pin)),
            })?;
        }
        (Choice::PrepareSpells { classes }, Resolution::PrepareSpells { changes }) => {
            preparation::apply(sheet, classes, changes)?;
        }
        (Choice::AcknowledgePreparation { .. }, Resolution::AcknowledgePreparation)
        | (_, Resolution::Skip) => {}
        _ => {
            return Err(Problem::bad(
                "La risposta non corrisponde alla scelta del riposo.",
            ));
        }
    }
    let pools = resources::visible_pools(&sheet.state, &sheet.report, references);
    Ok(before.outcome(Snapshot::new(sheet, private, &pools)?, pending))
}

fn spend_dice(
    edition: RestEdition,
    sheet: &mut LockedSheet,
    references: &[SheetReference],
    pools: &[Pool],
    offered: &[DiePool],
    rolls: Vec<DieRoll>,
    mut points: HitPoints,
) -> Result<()> {
    let constitution = constitution(sheet, references).ok_or_else(|| {
        Problem::conflict("Il modificatore di Costituzione richiede una verifica.")
    })?;
    if rolls.is_empty() || rolls.len() > 20 {
        return Err(Problem::bad(
            "Registra almeno un tiro dei dadi vita disponibili.",
        ));
    }
    let available: BTreeMap<_, _> = dice(pools).map(|pool| (pool.resource_id, pool)).collect();
    let mut costs = BTreeMap::<Uuid, u32>::new();
    let mut healing_total = 0u32;
    for roll in rolls {
        let pool = available
            .get(&roll.resource_id)
            .filter(|pool| {
                offered
                    .iter()
                    .any(|die| die.resource_id == pool.resource_id && die.faces == pool.faces)
            })
            .ok_or_else(|| Problem::conflict("Il dado vita selezionato non è disponibile."))?;
        let spent = costs.entry(pool.resource_id).or_default();
        *spent += 1;
        if u64::from(*spent) > pool.current {
            return Err(Problem::conflict(
                "I dadi vita disponibili sono insufficienti.",
            ));
        }
        let healing =
            hit_die_healing(edition, pool.faces, roll.result, constitution).ok_or_else(|| {
                Problem::bad("Il risultato fisico non rientra nelle facce del dado vita.")
            })?;
        healing_total = healing_total.saturating_add(healing);
    }
    let recovery = crate::platform::game::effects::recovery_restrictions(&sheet.state)?;
    if recovery.no_long_rest_healing_or_exhaustion && exhaustion::level(&sheet.state)?.is_some() {
        healing_total /= 2;
    }
    if crate::platform::game::effects::prevents_healing(sheet.state.get("effects"))? {
        healing_total = 0;
    }
    points.current = points
        .current
        .saturating_add(healing_total)
        .min(points.maximum);
    for (resource_id, amount) in costs {
        resources::update_balance(
            pools,
            &mut sheet.state,
            resource_id,
            BalanceChange::Spend(amount),
        )?;
    }
    sheet.state["hitPoints"]["current"] = json!(points.current);
    Ok(())
}

fn allocate_dice(
    sheet: &mut LockedSheet,
    pools: &[Pool],
    offered: &[DiePool],
    limit: u64,
    allocations: Vec<DieAllocation>,
) -> Result<()> {
    let mut seen = BTreeSet::new();
    let mut total = 0;
    let amounts: Vec<_> = allocations
        .into_iter()
        .map(|row| {
            let pool = pools
                .iter()
                .find(|pool| {
                    pool.id == row.resource_id
                        && pool.hit_die_faces().is_some()
                        && offered.iter().any(|die| {
                            die.resource_id == pool.id && Some(die.faces) == pool.hit_die_faces()
                        })
                })
                .ok_or_else(|| Problem::conflict("Il dado vita selezionato non è disponibile."))?;
            let amount = u64::from(row.amount);
            total += amount;
            if !seen.insert(pool.id)
                || amount == 0
                || amount > pool.maximum.saturating_sub(pool.current)
                || total > limit
            {
                return Err(Problem::bad(
                    "La distribuzione supera i dadi vita recuperabili.",
                ));
            }
            Ok((pool, amount))
        })
        .collect::<Result<_>>()?;
    if amounts.is_empty() {
        return Err(Problem::bad(
            "Indica i dadi vita da recuperare oppure salta la scelta.",
        ));
    }
    for (pool, amount) in amounts {
        recover(&mut sheet.state, pools, pool, amount)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests;
