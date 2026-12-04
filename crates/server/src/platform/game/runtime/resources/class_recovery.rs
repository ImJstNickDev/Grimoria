use grimoria_compendium::{builder::EntryRef, rests::bardic_inspiration_font};
use serde_json::Value;

use super::{
    FULL_LONG, FULL_SHORT, ONE_SHORT, Pool, Recovery, RecoveryKind, RestKind, SheetReference,
    WILD_SHAPE, acquired, pack_reference, same_reference,
};

const LEGACY_SORCERY_POINTS: &str = "resource.phb-2014.sorcerer-sorcery-points-1-1";
const LEGACY_SORCEROUS_RESTORATION: &str =
    "feature.phb-2014.classfeature-sorcerer-phb-20-sorcerous-restoration";
const LEGACY_KI_POINTS: &str = "resource.phb-2014.monk-ki-points-1-2";
const LEGACY_KI: &str = "feature.phb-2014.classfeature-monk-phb-2-ki";
const FOUR_SHORT: Recovery = Recovery {
    rest: RestKind::Short,
    kind: RecoveryKind::Fixed { amount: 4 },
};

pub(super) fn qualified_recoveries(
    key: Option<&str>,
    kind: &str,
    reference: Option<&EntryRef>,
    report: &Value,
    references: &[SheetReference],
) -> &'static [Recovery] {
    match kind {
        "pactSlot" => return &[FULL_SHORT, FULL_LONG],
        "spellSlot" | "hitDie" => return &[FULL_LONG],
        "custom" => {}
        _ => return &[],
    }
    let Some(reference) = reference.filter(|reference| {
        Some(reference.entry_id.as_str()) == key && reference.legacy_revision().is_some()
    }) else {
        return &[];
    };
    let pack = reference.pack_id.as_str();
    let has_feature = |entry| {
        pack_reference(references, pack, entry, 3)
            .and_then(|pin| acquired(pin, report))
            .is_some()
    };
    if let Some(font) = bardic_inspiration_font(reference) {
        return if !has_feature(&reference.entry_id) {
            &[]
        } else if has_feature(font) {
            &[FULL_SHORT, FULL_LONG]
        } else {
            &[FULL_LONG]
        };
    }
    if reference.legacy_revision() != Some(1) {
        return &[];
    }
    if pack == "official.phb-2014" && reference.entry_id == LEGACY_SORCERY_POINTS {
        return if has_feature(LEGACY_SORCEROUS_RESTORATION) {
            &[FOUR_SHORT, FULL_LONG]
        } else {
            &[FULL_LONG]
        };
    }
    if pack != "official.phb-2024" {
        return &[];
    }
    match reference.entry_id.as_str() {
        WILD_SHAPE
        | "resource.phb-2024.barbarian-rages-1-1"
        | "resource.phb-2024.fighter-second-wind-1-1"
        | "resource.phb-2024.cleric-channel-divinity-1-1"
        | "resource.phb-2024.paladin-channel-divinity-1-1"
        | "resource.phb-2024.fighter-psi-warrior-number-1-2"
        | "resource.phb-2024.rogue-soulknife-number-1-2" => &[ONE_SHORT, FULL_LONG],
        "resource.phb-2024.monk-focus-points-1-2" => &[FULL_SHORT, FULL_LONG],
        "resource.phb-2024.sorcerer-sorcery-points-1-1"
        | "resource.phb-2024.ranger-favored-enemy-1-1" => &[FULL_LONG],
        // A refresh schedule alone does not establish how much the rest restores.
        _ => &[],
    }
}

pub(in super::super) fn legacy_ki<'a, 'b>(
    report: &Value,
    references: &'a [SheetReference],
    pools: &'b [Pool],
) -> Option<(&'b Pool, &'a SheetReference, u64)> {
    let pack = "official.phb-2014";
    let source = acquired(pack_reference(references, pack, LEGACY_KI, 3)?, report)?;
    let balance = pack_reference(references, pack, LEGACY_KI_POINTS, 1)?;
    let pool = pools.iter().find(|pool| {
        pool.key.as_deref() == Some(LEGACY_KI_POINTS)
            && pool.kind == "custom"
            && pool.recoverable > 0
            && pool
                .reference
                .as_ref()
                .is_some_and(|entry| same_reference(balance, entry))
    })?;
    Some((pool, source, pool.recoverable))
}

#[cfg(test)]
mod tests;
