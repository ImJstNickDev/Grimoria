use super::*;

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Rule {
    creature_types: Vec<String>,
}

pub(super) struct Debit {
    source: String,
    creature: Uuid,
}

#[derive(Clone, Copy)]
pub(super) enum Outcome {
    Eligible,
    Invalid,
    Spent,
}

impl Outcome {
    fn name(self) -> &'static str {
        match self {
            Self::Eligible => "eligible",
            Self::Invalid => "invalid",
            Self::Spent => "spent",
        }
    }
}

pub(super) struct Check {
    pub outcome: Outcome,
    pub debit: Option<Debit>,
}

pub(super) async fn record(tx: &mut Tx<'_>, intent: Uuid, check: Option<&Check>) -> Result<()> {
    if let Some(check) = check {
        sqlx::query("UPDATE grimoria.magic_casts SET target_use_outcome=$2 WHERE id=$1")
            .bind(intent)
            .bind(check.outcome.name())
            .execute(&mut **tx)
            .await?;
    }
    Ok(())
}

pub(super) async fn can_affect(tx: &mut Tx<'_>, intent: Uuid) -> Result<bool> {
    Ok(sqlx::query_scalar(
        "SELECT COALESCE(target_use_outcome='eligible',true) FROM grimoria.magic_casts WHERE id=$1",
    )
    .bind(intent)
    .fetch_one(&mut **tx)
    .await?)
}

pub(super) async fn preview(
    tx: &mut Tx<'_>,
    sheet: &LockedSheet,
    actor: &GameActor,
    combat: Option<&AbilityCombat>,
    option: &OptionView,
    selection: &Selection,
    tracked: &[crate::platform::combat::TrackedCastingTarget],
    missing: &mut Vec<&'static str>,
) -> Result<Option<Check>> {
    let Some(rule) = &option.target_usage else {
        return Ok(None);
    };
    let [Target::Creature { id }] = selection.targets.as_slice() else {
        missing.push("Scegli una sola creatura registrata per questa fonte.");
        return Ok(None);
    };
    let target = combat
        .and_then(|window| window.casting_creature_identity(*id))
        .or_else(|| {
            tracked
                .iter()
                .find(|row| row.presentation_id == *id)
                .map(|row| (row.id, row.creature_type.as_str(), true))
        });
    if combat.is_none() && !selection.attestations.tracked_creature_present {
        missing.push("Conferma la presenza della creatura nella scena attuale.");
    }
    let Some((creature, creature_type, disclosed)) = target else {
        if actor.is_dm {
            missing.push("La creatura non ha un’identità disponibile per questa fonte.");
        }
        return Ok(Some(Check {
            outcome: Outcome::Invalid,
            debit: None,
        }));
    };
    let type_observable = actor.is_dm || disclosed;
    if !creature_type
        .split(" or ")
        .all(|raw| rule.creature_types.iter().any(|kind| same_type(raw, kind)))
    {
        if type_observable {
            missing.push("La creatura non soddisfa i requisiti della fonte.");
        }
        return Ok(Some(Check {
            outcome: Outcome::Invalid,
            debit: None,
        }));
    }
    let source = format!(
        "{}/{}/{}",
        option.source.pack_id, option.source.entry_id, option.spell.entry_id
    );
    if read_private(tx, sheet.character_id)
        .await?
        .target_cast_uses
        .get(&source)
        .is_some_and(|targets| targets.contains(&creature))
    {
        if type_observable {
            missing.push("L’uso su questa creatura si recupera con un riposo lungo.");
        }
        return Ok(Some(Check {
            outcome: Outcome::Spent,
            debit: None,
        }));
    }
    Ok(Some(Check {
        outcome: Outcome::Eligible,
        debit: Some(Debit { source, creature }),
    }))
}

pub(super) async fn spend(tx: &mut Tx<'_>, character: Uuid, debit: &Debit) -> Result<PrivateState> {
    let mut private = read_private(tx, character).await?;
    if !private
        .target_cast_uses
        .entry(debit.source.clone())
        .or_default()
        .insert(debit.creature)
    {
        return Err(Problem::conflict(
            "L’uso su questa creatura si recupera con un riposo lungo.",
        ));
    }
    Ok(private)
}

fn same_type(raw: &str, expected: &str) -> bool {
    // A subcategory in parentheses preserves the leading creature type.
    raw.split_once('(')
        .map_or(raw, |(kind, _)| kind)
        .trim()
        .eq_ignore_ascii_case(expected)
}
