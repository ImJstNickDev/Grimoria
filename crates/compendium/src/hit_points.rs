//! Deterministic hit point rules for a single damage or healing event.
//!
//! The caller authorizes actions and supplies qualified defenses from the
//! sheet's active rules. It also confirms assisted actions at the table.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

pub mod life;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HitPoints {
    pub current: u32,
    pub maximum: u32,
    #[serde(default)]
    pub temporary: u32,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum DamageType {
    Acid,
    Bludgeoning,
    Cold,
    Fire,
    Force,
    Lightning,
    Necrotic,
    Piercing,
    Poison,
    Psychic,
    Radiant,
    Slashing,
    Thunder,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DamagePart {
    pub amount: u32,
    /// The table can leave the type undisclosed.
    pub damage_type: Option<DamageType>,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum DamageBasis {
    Original,
    Final,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum AttackSource {
    RangedWeapon,
    MeleeWeapon,
    SpellAttack,
    OtherAttack,
    NotAttack,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Mode {
    Manual,
    Assisted,
    #[default]
    Automatic,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum DefenseKind {
    Immunity,
    Resistance,
    Vulnerability,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Applicability {
    Applies,
    DoesNotApply,
    Unknown,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Defense {
    pub kind: DefenseKind,
    /// An absent type represents a defense that applies to all damage types.
    pub damage_type: Option<DamageType>,
    pub applicability: Applicability,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum TemporaryChoice {
    Keep,
    Replace,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum Action {
    CorrectCurrent {
        current: u32,
    },
    CorrectMaximum {
        maximum: u32,
    },
    CorrectTemporary {
        temporary: u32,
    },
    Heal {
        amount: u32,
    },
    GrantTemporary {
        amount: u32,
        choice: TemporaryChoice,
    },
    Damage {
        basis: DamageBasis,
        /// Each part is a type subtotal of a single damage event.
        parts: Vec<DamagePart>,
    },
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResolvedDamagePart {
    pub damage_type: Option<DamageType>,
    pub original_amount: Option<u32>,
    pub final_amount: u64,
    pub applied_defenses: Vec<DefenseKind>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Resolution {
    pub before: HitPoints,
    pub after: HitPoints,
    pub parts: Vec<ResolvedDamagePart>,
    pub total_damage: u64,
    pub absorbed_temporary: u32,
    pub excess_damage: u64,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub healing_prevented: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    InvalidState,
    CurrentAboveMaximum,
    ZeroMaximum,
    EmptyDamage,
    DuplicateDamageType,
    OriginalDamageUnavailable,
    UnresolvedDefense,
    DamageOverflow,
    ZeroTemporaryGrant,
}

pub fn resolve(
    before: HitPoints,
    action: &Action,
    mode: Mode,
    defenses: &[Defense],
) -> Result<Resolution, Error> {
    if before.maximum == 0 || before.current > before.maximum {
        return Err(Error::InvalidState);
    }

    let mut result = Resolution {
        before,
        after: before,
        parts: Vec::new(),
        total_damage: 0,
        absorbed_temporary: 0,
        excess_damage: 0,
        healing_prevented: false,
    };
    match action {
        Action::CorrectCurrent { current } => {
            if *current > before.maximum {
                return Err(Error::CurrentAboveMaximum);
            }
            result.after.current = *current;
        }
        Action::CorrectMaximum { maximum } => {
            if *maximum == 0 {
                return Err(Error::ZeroMaximum);
            }
            result.after.maximum = *maximum;
            result.after.current = before.current.min(*maximum);
        }
        Action::CorrectTemporary { temporary } => {
            result.after.temporary = *temporary;
        }
        Action::Heal { amount } => {
            result.after.current = before.current.saturating_add(*amount).min(before.maximum);
        }
        Action::GrantTemporary { amount, choice } => {
            if *amount == 0 {
                return Err(Error::ZeroTemporaryGrant);
            }
            if before.temporary == 0 || *choice == TemporaryChoice::Replace {
                result.after.temporary = *amount;
            }
        }
        Action::Damage { basis, parts } => {
            add_damage(&mut result, *basis, parts, mode, defenses)?;
        }
    }
    Ok(result)
}

fn add_damage(
    result: &mut Resolution,
    basis: DamageBasis,
    parts: &[DamagePart],
    mode: Mode,
    defenses: &[Defense],
) -> Result<(), Error> {
    if parts.is_empty() {
        return Err(Error::EmptyDamage);
    }
    if basis == DamageBasis::Original && mode == Mode::Manual {
        return Err(Error::OriginalDamageUnavailable);
    }

    let mut types = BTreeSet::new();
    for part in parts {
        if !types.insert(part.damage_type) {
            return Err(Error::DuplicateDamageType);
        }
        let part = match basis {
            DamageBasis::Original => resolve_original(*part, defenses)?,
            DamageBasis::Final => ResolvedDamagePart {
                damage_type: part.damage_type,
                original_amount: None,
                final_amount: u64::from(part.amount),
                applied_defenses: Vec::new(),
            },
        };
        result.total_damage = result
            .total_damage
            .checked_add(part.final_amount)
            .ok_or(Error::DamageOverflow)?;
        result.parts.push(part);
    }
    let absorbed = result.total_damage.min(u64::from(result.before.temporary));
    let remaining = result.total_damage - absorbed;
    let actual = remaining.min(u64::from(result.before.current));
    result.absorbed_temporary = absorbed as u32;
    result.after.temporary -= result.absorbed_temporary;
    result.after.current -= actual as u32;
    result.excess_damage = remaining - actual;
    Ok(())
}

fn resolve_original(part: DamagePart, defenses: &[Defense]) -> Result<ResolvedDamagePart, Error> {
    let matching = defenses
        .iter()
        .filter(|defense| defense.damage_type.is_none() || defense.damage_type == part.damage_type);
    let known: BTreeSet<_> = matching
        .clone()
        .filter(|defense| defense.applicability == Applicability::Applies)
        .map(|defense| defense.kind)
        .collect();
    let amount = u64::from(part.amount);
    let final_amount = defended_amount(amount, |kind| known.contains(&kind));
    if matching
        .filter(|defense| defense.applicability == Applicability::Unknown)
        .any(|defense| {
            defended_amount(amount, |kind| known.contains(&kind) || defense.kind == kind)
                != final_amount
        })
    {
        return Err(Error::UnresolvedDefense);
    }

    let applied_defenses = if known.contains(&DefenseKind::Immunity) {
        vec![DefenseKind::Immunity]
    } else {
        known.into_iter().collect()
    };
    Ok(ResolvedDamagePart {
        damage_type: part.damage_type,
        original_amount: Some(part.amount),
        final_amount,
        applied_defenses,
    })
}

fn defended_amount(mut amount: u64, has: impl Fn(DefenseKind) -> bool) -> u64 {
    if has(DefenseKind::Immunity) {
        return 0;
    }
    if has(DefenseKind::Resistance) {
        amount /= 2;
    }
    if has(DefenseKind::Vulnerability) {
        amount *= 2;
    }
    amount
}
