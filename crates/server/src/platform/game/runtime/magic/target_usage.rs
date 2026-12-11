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

pub(super) async fn preview(
    tx: &mut Tx<'_>,
    sheet: &LockedSheet,
    combat: Option<&AbilityCombat>,
    option: &OptionView,
    selection: &Selection,
    tracked: &[crate::platform::combat::TrackedCastingTarget],
    missing: &mut Vec<&'static str>,
) -> Result<Option<Debit>> {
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
                .map(|row| (row.id, row.creature_type.as_str()))
        });
    let Some((creature, creature_type)) = target else {
        missing.push("La creatura non ha un’identità disponibile per questa fonte.");
        return Ok(None);
    };
    if !creature_type
        .split(" or ")
        .all(|raw| rule.creature_types.iter().any(|kind| same_type(raw, kind)))
    {
        missing.push("La creatura non soddisfa i requisiti della fonte.");
        return Ok(None);
    }
    let source = format!(
        "{}/{}/{}",
        option.source.pack_id, option.source.entry_id, option.spell.entry_id
    );
    let debit = Debit { source, creature };
    if read_private(tx, sheet.character_id)
        .await?
        .target_cast_uses
        .get(&debit.source)
        .is_some_and(|targets| targets.contains(&creature))
    {
        missing.push("L’uso su questa creatura si recupera con un riposo lungo.");
    }
    if combat.is_none() && !selection.attestations.tracked_creature_present {
        missing.push("Conferma la presenza della creatura nella scena attuale.");
    }
    Ok(Some(debit))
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
