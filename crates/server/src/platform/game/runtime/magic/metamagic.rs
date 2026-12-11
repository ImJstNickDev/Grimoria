use super::*;
use alternatives::Meta;
use grimoria_compendium::magic::{
    Alteration as A, Edition, Formula, alter, duration_at, elemental, target_max,
};

pub(super) fn compatible(meta: &Meta, option: &OptionView) -> bool {
    if meta.kind.after_roll() || !option.meta_profile.permits(meta.kind, meta.edition) {
        return false;
    }
    match meta.kind {
        A::Careful | A::Heightened | A::Transmuted | A::Twinned => true,
        _ => {
            !(option.mode == Mode::Ritual && meta.kind == A::Quickened)
                && alter(
                    meta.kind,
                    meta.edition,
                    &mut option.casting_time.clone(),
                    &mut option.range.clone(),
                    &mut option.duration.clone(),
                    &mut option.components.clone(),
                )
                .is_ok()
        }
    }
}

/// Keep combined costs in their authoritative pools. A cost may use more than
/// one balance, including the dedicated uses granted by a feat.
pub(super) fn allocate(meta: &Meta, primary: Option<(Uuid, u32)>) -> Result<Vec<(Uuid, u32)>> {
    let mut remaining = meta.points;
    let mut payments = Vec::new();
    for &(id, balance) in &meta.balances {
        let reserved = primary
            .filter(|(pool, _)| *pool == id)
            .map_or(0, |(_, n)| u64::from(n));
        let part = balance.saturating_sub(reserved).min(u64::from(remaining)) as u32;
        if part > 0 {
            payments.push((id, part));
            remaining -= part;
        }
        if remaining == 0 {
            return Ok(payments);
        }
    }
    Err(Problem::conflict("Punti insufficienti per la metamagia."))
}

pub(super) fn configure(
    meta: &mut Meta,
    option: &mut OptionView,
    choice: &Selection,
    data: &Value,
    level: u8,
    missing: &mut Vec<&'static str>,
) -> Result<Value> {
    use model::MetaChoices;
    if !compatible(meta, option) {
        return Err(Problem::bad("L’opzione non è compatibile con il lancio."));
    }
    let choices = &choice.meta_choices;
    let mut effect = json!({"kind":meta.kind});
    if !matches!(meta.kind, A::Careful | A::Heightened) && !choices.target_indices.is_empty()
        || meta.kind != A::Transmuted
            && (choices.from_damage.is_some() || choices.to_damage.is_some())
    {
        return Err(Problem::bad(
            "Le scelte non appartengono alla metamagia selezionata.",
        ));
    }
    match meta.kind {
        A::Careful | A::Heightened => {
            let limit = if meta.kind == A::Heightened {
                Some(1)
            } else {
                option.meta_profile.charisma_limit
            };
            if limit.is_none() {
                missing.push("Il modificatore di Carisma richiede una verifica sulla scheda.");
            }
            let indices = &choices.target_indices;
            if limit.is_some_and(|max| indices.len() > usize::from(max))
                || indices.iter().collect::<BTreeSet<_>>().len() != indices.len()
                || indices.iter().any(|i| {
                    choice
                        .targets
                        .get(*i)
                        .is_none_or(|t| matches!(t, Target::Area { .. }))
                })
            {
                return Err(Problem::bad(
                    "Controlla i destinatari selezionati per la metamagia.",
                ));
            }
            if indices.is_empty() {
                missing.push("Indica i destinatari della metamagia.");
            }
            effect["targets"] = json!(indices);
            effect["save"] = json!(if meta.kind == A::Careful {
                "automaticSuccess"
            } else if meta.edition == Edition::Classic {
                "disadvantageFirst"
            } else {
                "disadvantage"
            });
            effect["zeroOnSuccess"] =
                json!(meta.kind == A::Careful && meta.edition == Edition::Revised);
        }
        A::Transmuted => {
            if let Some((from, to)) = choices.from_damage.zip(choices.to_damage) {
                if from == to
                    || !elemental(from)
                    || !elemental(to)
                    || !option.meta_profile.damage_types.contains(&from)
                {
                    return Err(Problem::bad(
                        "Tipi di danno incompatibili con la trasmutazione.",
                    ));
                }
                effect["fromDamage"] = json!(from);
                effect["toDamage"] = json!(to);
                for kind in &mut option.meta_profile.damage_types {
                    if *kind == from {
                        *kind = to;
                    }
                }
                option.meta_profile.damage_types.sort();
                option.meta_profile.damage_types.dedup();
            } else {
                missing.push("Indica il tipo di danno originale e quello risultante.");
            }
        }
        A::Twinned => {
            if meta.edition == Edition::Classic {
                meta.points = u32::from(option.level.max(1));
                option.target_limit = Some(json!({"kind":"recipients","maximum":2}));
                if choice.targets.len() != 2
                    || choice
                        .targets
                        .iter()
                        .any(|t| matches!(t, Target::Area { .. }))
                {
                    missing.push("Indica due creature distinte per il lancio gemellato.");
                }
            } else {
                let rank = option.level + 1;
                option.effective_level = rank;
                let maximum = target_max(data, rank, level).ok_or_else(Problem::internal)?;
                option.target_limit = Some(json!({"kind":"recipients","maximum":maximum}));
                let (duration, requirement) = duration_at(data, rank);
                option.duration = duration.clone();
                // A free casting source can remove the concentration requirement.
                option.concentration &= requirement;
                if let Some(table) = data.get("castFormula") {
                    let formula: Formula =
                        serde_json::from_value(table.clone()).map_err(|_| Problem::internal())?;
                    let modifier = option.formula.and_then(|roll| {
                        let base = formula.resolve(option.level, level, Some(0))?;
                        roll.bonus.checked_sub(base.bonus)
                    });
                    option.formula = formula.resolve(rank, level, modifier);
                }
                if let Some(profile) = data.get("castDamageProfile") {
                    let profile: grimoria_compendium::magic::DamageProfile =
                        serde_json::from_value(profile.clone()).map_err(|_| Problem::internal())?;
                    let base = data["level"]
                        .as_u64()
                        .and_then(|n| u8::try_from(n).ok())
                        .ok_or_else(Problem::internal)?;
                    option.damage_profile = profile.resolve(rank).ok_or_else(Problem::internal)?;
                    option.damage_upcast = profile.upcast(rank, base);
                }
                effect["effectiveLevel"] = json!(rank);
            }
        }
        _ => {
            if *choices != MetaChoices::default() {
                return Err(Problem::bad("Scelta contestuale inattesa."));
            }
            alter(
                meta.kind,
                meta.edition,
                &mut option.casting_time,
                &mut option.range,
                &mut option.duration,
                &mut option.components,
            )
            .map_err(Problem::bad)?;
        }
    }
    Ok(effect)
}
