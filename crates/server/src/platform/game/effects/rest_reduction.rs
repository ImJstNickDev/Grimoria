use grimoria_compendium::{
    builder::{Contribution, DerivedValue, EntryRef, ModifierOperation},
    rests::RestKind,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use uuid::Uuid;

use super::{Effect, Modifier, Problem, Result, SheetReference, Tx, decode_effects};
use super::{QualifiedRule, conditions::Condition};

#[derive(Clone, Copy, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
enum Target {
    HpMaximum,
    Str,
    Dex,
    Con,
    Int,
    Wis,
    Cha,
}

impl Target {
    fn ability(self) -> Option<&'static str> {
        Some(match self {
            Self::HpMaximum => return None,
            Self::Str => "str",
            Self::Dex => "dex",
            Self::Con => "con",
            Self::Int => "int",
            Self::Wis => "wis",
            Self::Cha => "cha",
        })
    }
}

#[derive(Clone, Copy, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
enum Restoration {
    ShortOrLong,
    Long,
    LongOutsideSource,
    LongAfterSourceCondition,
    SourceConditionEnds,
    Manual,
}

impl Restoration {
    fn has_cause(self) -> bool {
        matches!(
            self,
            Self::LongAfterSourceCondition | Self::SourceConditionEnds
        )
    }
}
#[derive(Clone, Copy, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Profile {
    version: u8,
    #[serde(rename = "stat")]
    target: Target,
    restoration: Restoration,
    #[serde(default, skip_serializing_if = "is_zero")]
    minimum: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    minimum_amount: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    maximum_amount: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    blocking_condition: Option<Condition>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    magic_restorable: bool,
}

fn is_zero(number: &u32) -> bool {
    *number == 0
}

impl Profile {
    fn valid(self, amount: u32) -> bool {
        self.version == 1
            && amount > 0
            && self
                .minimum_amount
                .is_none_or(|minimum| (1..=amount).contains(&minimum))
            && self.maximum_amount.is_none_or(|max| amount <= max)
            && (self.target == Target::HpMaximum || (self.minimum <= 30 && amount <= 30))
            && self.restoration.has_cause() == self.blocking_condition.is_some()
            && (!self.magic_restorable || !self.restoration.has_cause())
    }

    fn reduce(self, base: u32, amount: u32) -> u32 {
        base.saturating_sub(amount).max(self.minimum.min(base))
    }
}

#[derive(Clone, Copy)]
struct Applied {
    profile: Profile,
    amount: u32,
    cause_effect_id: Option<Uuid>,
    cause_source: Option<Uuid>,
}

fn attached(effect: &Effect) -> Option<Applied> {
    let [
        Modifier::RestReduction {
            amount,
            profile: Some(profile),
            cause_effect_id,
            cause_source,
        },
    ] = effect.declared_modifiers.as_slice()
    else {
        return None;
    };
    (effect.operational && profile.valid(*amount)).then_some(Applied {
        profile: *profile,
        amount: *amount,
        cause_effect_id: *cause_effect_id,
        cause_source: *cause_source,
    })
}

fn applied(effect: &Effect) -> Option<Applied> {
    if effect.suppressed() {
        return None;
    }
    attached(effect)
}

pub(super) async fn hydrate(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    character: Uuid,
    existing: &[Effect],
    prior: Option<&Effect>,
    next: &mut Effect,
) -> Result<bool> {
    let [
        Modifier::RestReduction {
            amount,
            profile,
            cause_effect_id,
            cause_source,
        },
    ] = next.declared_modifiers.as_mut_slice()
    else {
        return Ok(false);
    };
    let invalid = || Problem::bad("Seleziona una fonte e un importo validi per la riduzione.");
    let reference = next.reference.as_ref().ok_or_else(invalid)?;
    let previous = prior
        .filter(|old| old.reference.as_ref() == Some(reference))
        .and_then(attached);
    if let Some(old) = previous
        && old.cause_effect_id == *cause_effect_id
    {
        if !old.profile.valid(*amount) {
            return Err(invalid());
        }
        *profile = Some(old.profile);
        *cause_source = old.cause_source;
        if old.profile.magic_restorable {
            next.source_release_id = prior.and_then(|effect| effect.source_release_id);
        }
        return Ok(true);
    }
    let (release, mut declaration): (Uuid, Value) = sqlx::query_as(
        "WITH candidates AS (
             SELECT release_id, 1 AS priority FROM grimoria.campaign_catalog_entries
             WHERE campaign_id=$1 AND (pack_id,version,entry_id,revision)=($2,$3,$4,$5)
             UNION ALL
             SELECT p.release_id, 0 FROM grimoria.catalog_references p
             JOIN grimoria.catalog_releases r ON p.release_id=r.id
             WHERE p.campaign_id=$1 AND p.character_id=$6
               AND (r.pack_id,r.version,p.entry_id,p.revision)=($2,$3,$4,$5)
         )
         SELECT e.release_id, e.entry#>'{data,restReduction}'
         FROM candidates c JOIN grimoria.catalog_entries e
           ON e.release_id=c.release_id AND e.entry_id=$4 AND e.revision=$5
         WHERE e.kind = 'effect' AND e.entry#>'{data,restReduction}' IS NOT NULL
         ORDER BY c.priority LIMIT 1",
    )
    .bind(campaign)
    .bind(&reference.pack_id)
    .bind(&reference.pack_version)
    .bind(&reference.entry_id)
    .bind(reference.revision)
    .bind(character)
    .fetch_optional(&mut **tx)
    .await?
    .ok_or_else(invalid)?;
    let target = declaration
        .as_object_mut()
        .ok_or_else(invalid)?
        .remove("blockingEffect");
    let remedies = declaration
        .as_object_mut()
        .ok_or_else(invalid)?
        .remove("restorableByMagic");
    let mut declared: Profile = serde_json::from_value(declaration).map_err(|_| invalid())?;
    declared.magic_restorable = remedies.is_some();
    if !declared.valid(*amount) {
        return Err(invalid());
    }
    if declared.magic_restorable {
        next.source_release_id = Some(release);
    }
    if let Some(condition) = declared.blocking_condition {
        let invalid_cause =
            || Problem::bad("Seleziona la condizione ancora attiva di questa riduzione.");
        let blocker = cause_effect_id
            .and_then(|id| existing.iter().find(|row| row.id == id))
            .filter(|row| {
                row.id != next.id
                    && row.rule().and_then(QualifiedRule::condition) == Some(condition)
            })
            .and_then(|effect| effect.reference.as_ref())
            .ok_or_else(invalid_cause)?;
        let target = target
            .as_ref()
            .and_then(|row| row["target"].as_str())
            .ok_or_else(invalid_cause)?;
        let exact: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT FROM grimoria.catalog_relations link
             JOIN grimoria.catalog_entry_details e
               ON (e.release_id,e.entry_id)=(link.target_release_id,link.target_entry_id)
             WHERE link.release_id=$1 AND link.entry_id=$2 AND link.kind='/restReduction/blockingEffect/target'
               AND link.target_entry_id=$3 AND (e.pack_id,e.version,e.entry_id,e.revision)=($4,$5,$6,$7))",
        )
        .bind(release).bind(&reference.entry_id).bind(target).bind(&blocker.pack_id)
        .bind(&blocker.pack_version).bind(&blocker.entry_id).bind(blocker.revision)
        .fetch_one(&mut **tx).await?;
        if !exact {
            return Err(invalid_cause());
        }
        *cause_source = Some(source_identity(blocker));
    } else if cause_effect_id.is_some() || target.is_some() {
        return Err(invalid());
    } else {
        *cause_source = None;
    }
    *profile = Some(declared);
    Ok(true)
}

fn source_identity(source: &EntryRef) -> Uuid {
    let digest = Sha256::digest(source.key().as_bytes());
    let mut id = [0; 16];
    id.copy_from_slice(&digest[..16]);
    Uuid::from_bytes(id)
}

impl Applied {
    fn cause_remains(self, effects: &[Effect]) -> bool {
        effects.iter().any(|cause| {
            Some(cause.id) == self.cause_effect_id
                && cause.operational
                && (cause.condition == self.profile.blocking_condition
                    || cause
                        .lifecycle
                        .as_ref()
                        .and_then(|rule| rule.condition)
                        .is_some_and(|grant| Some(grant.kind) == self.profile.blocking_condition))
                && cause.reference.as_ref().map(source_identity) == self.cause_source
        })
    }
}

pub(super) fn remove_without_cause(effects: &mut Vec<Effect>) -> Vec<Uuid> {
    let ended: BTreeSet<_> = effects
        .iter()
        .filter_map(|effect| {
            let entry = attached(effect)?;
            (entry.profile.restoration == Restoration::SourceConditionEnds
                && !entry.cause_remains(effects))
            .then_some(effect.id)
        })
        .collect();
    effects.retain(|effect| !ended.contains(&effect.id));
    ended.into_iter().collect()
}

pub(in crate::platform) fn migration_locked_instances(state: &Value) -> Result<BTreeSet<Uuid>> {
    let effects = decode_effects(state.get("effects"))?;
    let mut locked = BTreeSet::new();
    for (effect, reduction) in effects.iter().filter_map(|row| Some((row, attached(row)?))) {
        if reduction.profile.magic_restorable || reduction.profile.restoration.has_cause() {
            locked.insert(effect.id);
            if reduction.cause_remains(&effects) {
                locked.extend(reduction.cause_effect_id);
            }
        }
    }
    Ok(locked)
}

pub(super) fn affects_maximum(effect: &Effect) -> bool {
    applied(effect).is_some_and(|entry| entry.profile.target == Target::HpMaximum)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::platform) struct MagicRemedy {
    pub(in crate::platform) effect_id: Uuid,
    name: String,
    stat: Target,
    amount: u32,
    pub(in crate::platform) attest_equivalent: bool,
}

pub(in crate::platform) async fn magic_remedies(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    character: Uuid,
    state: &Value,
    spell: &EntryRef,
    spell_release: Uuid,
) -> Result<Vec<MagicRemedy>> {
    let effects = decode_effects(state.get("effects"))?;
    let sources: Vec<_> = effects
        .iter()
        .filter_map(|effect| {
            let reduction = attached(effect)?;
            reduction.profile.magic_restorable.then_some((
                effect,
                reduction,
                effect.reference.as_ref()?,
            ))
        })
        .collect();
    if sources.is_empty() {
        return Ok(Vec::new());
    }
    let bindings: Vec<(Uuid, String, String, String, i32, bool)> = sqlx::query_as(
        "SELECT r.id,r.pack_id,r.version,e.entry_id,p.revision,
                bool_or(coalesce(remedy.value->'attestEquivalent' = 'true'::jsonb,false))
         FROM grimoria.catalog_references p
         JOIN grimoria.catalog_releases r ON p.release_id=r.id
         JOIN grimoria.catalog_entries e USING(release_id,entry_id,revision)
         CROSS JOIN LATERAL jsonb_array_elements(coalesce(e.entry#>'{data,restReduction,restorableByMagic}','[]'))
              WITH ORDINALITY AS remedy(value,number)
         JOIN grimoria.catalog_relations link ON (link.release_id,link.entry_id)=(e.release_id,e.entry_id)
              AND link.kind='/restReduction/restorableByMagic/'||(remedy.number-1)||'/spell/target'
         JOIN grimoria.catalog_entry_details spell ON (spell.release_id,spell.entry_id)=(link.target_release_id,link.target_entry_id)
         WHERE (p.campaign_id,p.character_id)=($1,$2)
              AND (spell.release_id,spell.pack_id,spell.version,spell.entry_id,spell.revision)=($3,$4,$5,$6,$7)
              AND remedy.value#>>'{spell,target}'=spell.entry_id
         GROUP BY r.id,r.pack_id,r.version,e.entry_id,p.revision",
    )
    .bind(campaign)
    .bind(character)
    .bind(spell_release)
    .bind(&spell.pack_id)
    .bind(&spell.pack_version)
    .bind(&spell.entry_id)
    .bind(spell.revision)
    .fetch_all(&mut **tx)
    .await?;
    Ok(sources
        .into_iter()
        .filter_map(|(effect, reduction, reference)| {
            let (_, _, _, _, _, attest_equivalent) = bindings.iter().find(|row| {
                effect.source_release_id == Some(row.0)
                    && (&row.1, &row.2, &row.3, row.4)
                        == (
                            &reference.pack_id,
                            &reference.pack_version,
                            &reference.entry_id,
                            reference.revision,
                        )
            })?;
            Some(MagicRemedy {
                effect_id: effect.id,
                name: effect.name.clone(),
                stat: reduction.profile.target,
                amount: reduction.amount,
                attest_equivalent: *attest_equivalent,
            })
        })
        .collect())
}

pub(in crate::platform) fn end_magic_reduction(
    state: &mut Value,
    remedy: &MagicRemedy,
) -> Result<()> {
    let mut effects = decode_effects(state.get("effects"))?;
    effects.retain(|effect| effect.id != remedy.effect_id);
    state["effects"] = json!(effects);
    Ok(())
}

pub(super) fn maximum(base: u32, effects: &[Effect]) -> u32 {
    effects
        .iter()
        .filter_map(applied)
        .filter(|entry| entry.profile.target == Target::HpMaximum)
        .fold(base, |base, entry| entry.profile.reduce(base, entry.amount))
}

pub(super) fn adjust_maximum(
    stat: &mut DerivedValue,
    effects: &[Effect],
    references: &[SheetReference],
) {
    for (effect, entry) in effects.iter().filter_map(|row| Some((row, applied(row)?))) {
        if entry.profile.target != Target::HpMaximum {
            continue;
        }
        let base = stat.value as u32;
        let reduced = entry.profile.reduce(base, entry.amount);
        let source = effect
            .visible_reference(references)
            .and(effect.reference.as_ref());
        stat.apply_runtime_contribution(contribution(
            effect,
            source,
            f64::from(reduced) - f64::from(base),
        ));
    }
}

fn contribution(effect: &Effect, source: Option<&EntryRef>, amount: f64) -> Contribution {
    Contribution {
        source: source.cloned(),
        level: None,
        operation: ModifierOperation::Add,
        amount,
        description: source.map_or_else(|| "Riduzione temporanea".into(), |_| effect.name.clone()),
        applied: true,
    }
}

pub(super) async fn validate_ability(
    tx: &mut Tx<'_>,
    character: Uuid,
    state: &Value,
    effects: &[Effect],
    next: &Effect,
) -> Result<()> {
    let Some(ability) = applied(next).and_then(|entry| entry.profile.target.ability()) else {
        return Ok(());
    };
    let (mode, build, evaluation): (String, Value, Option<Value>) = sqlx::query_as(
        "SELECT mode, build, evaluation FROM grimoria.character_sheets WHERE character_id=$1",
    )
    .bind(character)
    .fetch_one(&mut **tx)
    .await?;
    let mut baseline = state.clone();
    baseline["effects"] = json!([]);
    let stats = crate::platform::builder::runtime_statistics::project(
        &mode,
        &build,
        &baseline,
        evaluation.as_ref(),
        &[],
    );
    let base = stats
        .values
        .get(&format!("ability.{ability}"))
        .filter(|value| (1.0..=30.0).contains(&value.value))
        .ok_or_else(|| {
            Problem::conflict(
                "Verifica il punteggio di caratteristica prima di registrare la riduzione.",
            )
        })?;
    let reduced = effects
        .iter()
        .filter_map(applied)
        .filter(|entry| entry.profile.target.ability() == Some(ability))
        .fold(base.value as u32, |base, entry| {
            entry.profile.reduce(base, entry.amount)
        });
    if reduced == 0 {
        return Err(Problem::conflict(
            "Risolvi al tavolo l’esito di un punteggio di caratteristica pari a zero.",
        ));
    }
    Ok(())
}

pub(in crate::platform) fn adjust_abilities(
    state: &Value,
    snapshot: &mut BTreeMap<String, DerivedValue>,
    transcribed_scores: &BTreeMap<String, i32>,
    references: &[SheetReference],
) {
    let Ok(effects) = decode_effects(state.get("effects")) else {
        return;
    };
    for (effect, entry) in effects
        .iter()
        .filter_map(|effect| Some((effect, applied(effect)?)))
    {
        let Some(ability) = entry.profile.target.ability() else {
            continue;
        };
        let key = format!("ability.{ability}");
        let score = if let Some(value) = snapshot.get_mut(&key) {
            value
        } else if let Some(&value) = transcribed_scores.get(ability) {
            snapshot.entry(key.clone()).or_insert_with(|| DerivedValue {
                base: f64::from(value),
                value: f64::from(value),
                unit: None,
                contributions: vec![Contribution {
                    source: None,
                    level: None,
                    operation: ModifierOperation::Set,
                    amount: f64::from(value),
                    description: "Trascrizione".into(),
                    applied: true,
                }],
                override_value: None,
            })
        } else {
            continue;
        };
        if score.override_value.is_some() || !(1.0..=30.0).contains(&score.value) {
            continue;
        }
        let base = score.value as u32;
        let reduced = entry.profile.reduce(base, entry.amount).max(1);
        let source = effect
            .visible_reference(references)
            .and(effect.reference.as_ref());
        score.apply_runtime_contribution(contribution(
            effect,
            source,
            f64::from(reduced) - f64::from(base),
        ));
        if let Some(modifier) = snapshot.get_mut(&format!("{key}.modifier")) {
            let delta = (reduced as i32 - 10).div_euclid(2) - (base as i32 - 10).div_euclid(2);
            modifier.apply_runtime_contribution(contribution(effect, source, f64::from(delta)));
        }
    }
}

#[derive(PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::platform) struct Summary {
    effect_id: Uuid,
    source: Option<EntryRef>,
    target: Target,
    amount: u32,
}

pub(in crate::platform) fn summaries(state: &Value) -> Result<Vec<Summary>> {
    Ok(decode_effects(state.get("effects"))?
        .into_iter()
        .filter_map(|effect| {
            let entry = attached(&effect)?;
            Some(Summary {
                effect_id: effect.id,
                source: effect.reference,
                target: entry.profile.target,
                amount: entry.amount,
            })
        })
        .collect())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::platform) struct OutsideConfirmation {
    effect_id: Uuid,
    name: String,
}

pub(in crate::platform) fn outside_confirmations(
    state: &Value,
) -> Result<Vec<OutsideConfirmation>> {
    Ok(decode_effects(state.get("effects"))?
        .into_iter()
        .filter_map(|effect| {
            let entry = attached(&effect)?;
            (entry.profile.restoration == Restoration::LongOutsideSource).then_some(
                OutsideConfirmation {
                    effect_id: effect.id,
                    name: effect.name,
                },
            )
        })
        .collect())
}

pub(in crate::platform) fn recover(
    kind: RestKind,
    state: &mut Value,
    confirmed: &BTreeSet<Uuid>,
) -> Result<()> {
    let mut effects = decode_effects(state.get("effects"))?;
    if confirmed.iter().any(|id| {
        kind != RestKind::Long
            || !effects.iter().any(|effect| {
                effect.id == *id
                    && attached(effect).is_some_and(|entry| {
                        entry.profile.restoration == Restoration::LongOutsideSource
                    })
            })
    }) {
        return Err(Problem::bad(
            "Conferma soltanto le riduzioni che dipendono dal luogo del riposo lungo.",
        ));
    }
    let ended: BTreeSet<_> = effects
        .iter()
        .filter_map(|effect| {
            if super::lifecycle::ends_at_rest(effect, kind) {
                return Some(effect.id);
            }
            let entry = attached(effect)?;
            let eligible = match entry.profile.restoration {
                Restoration::ShortOrLong => true,
                Restoration::Long => kind == RestKind::Long,
                Restoration::LongOutsideSource => {
                    kind == RestKind::Long && confirmed.contains(&effect.id)
                }
                Restoration::LongAfterSourceCondition => {
                    kind == RestKind::Long && !entry.cause_remains(&effects)
                }
                Restoration::SourceConditionEnds | Restoration::Manual => false,
            };
            eligible.then_some(effect.id)
        })
        .collect();
    if !ended.is_empty() {
        effects.retain(|effect| !ended.contains(&effect.id));
        remove_without_cause(&mut effects);
        state["effects"] = json!(effects);
    }
    Ok(())
}
