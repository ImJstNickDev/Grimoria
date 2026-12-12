//! Qualified turn options derived from acquired character features.

use grimoria_compendium::builder::EntryRef;

use super::*;

const FIGHTER: [(&str, &str, &str); 2] = [
    (
        "official.phb-2024",
        "feature.phb-2024.classfeature-fighter-xphb-2-action-surge",
        "feature.phb-2024.classfeature-fighter-xphb-17-action-surge",
    ),
    (
        "official.phb-2014",
        "feature.phb-2014.classfeature-fighter-phb-2-action-surge",
        "feature.phb-2014.classfeature-fighter-phb-17-action-surge-two-uses",
    ),
];

#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::platform) enum BonusActionCapability {
    Attack,
    Dash,
    Disengage,
    Hide,
}

pub(in crate::platform) struct BonusActionOption {
    pub label: String,
    pub capabilities: &'static [BonusActionCapability],
}

pub(in crate::platform) fn combat_action_sources(
    report: Option<&Value>,
    pins: &[SheetReference],
) -> (Option<(String, bool)>, u32, Vec<BonusActionOption>) {
    let Some(report) = report else {
        return (None, 0, Vec::new());
    };
    let acquired: Vec<_> = resources::rows(&report["grants"])
        .filter_map(|row| {
            let benefit = &row["benefit"];
            (benefit["kind"] == "entry")
                .then(|| resources::read_reference(&benefit["entry"]))
                .flatten()
        })
        .collect();
    let qualified = |pack: &str, entry: &str| -> Option<&EntryRef> {
        acquired.iter().find(|reference| {
            reference.pack_id == pack
                && reference.entry_id == entry
                && reference.legacy_revision() == Some(3)
        })
    };
    let label = |source: &EntryRef| {
        pins.iter()
            .find(|pin| resources::same_reference(pin, source))
            .map(|pin| pin.name.clone())
    };
    let surge = FIGHTER.into_iter().find_map(|(pack, base, extra)| {
        let source = qualified(pack, base)?;
        let maximum = 1 + u32::from(qualified(pack, extra).is_some());
        Some((
            (
                label(source).unwrap_or_else(|| "Privilegio riservato".into()),
                pack == "official.phb-2024",
            ),
            maximum,
        ))
    });
    let mut bonus_options = Vec::new();
    for (pack, id) in [
        (
            "official.phb-2024",
            "feature.phb-2024.classfeature-rogue-xphb-2-cunning-action",
        ),
        (
            "official.phb-2014",
            "feature.phb-2014.classfeature-rogue-phb-2-cunning-action",
        ),
    ] {
        if let Some(source) = qualified(pack, id) {
            let name = label(source).unwrap_or_else(|| "Privilegio riservato".into());
            bonus_options.push(BonusActionOption {
                label: format!("Scatto, Disimpegno o Nascondersi · {name}"),
                capabilities: &[
                    BonusActionCapability::Dash,
                    BonusActionCapability::Disengage,
                    BonusActionCapability::Hide,
                ],
            });
            break;
        }
    }
    let (feature, maximum) = surge.map_or((None, 0), |(feature, maximum)| (Some(feature), maximum));
    (feature, maximum, bonus_options)
}

pub(in crate::platform) async fn action_surge_used(
    tx: &mut Tx<'_>,
    character: Uuid,
) -> Result<u32> {
    Ok(read_private(tx, character).await?.action_surge_used)
}

pub(in crate::platform) async fn save_action_surge(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    character: Uuid,
    used: u32,
) -> Result<()> {
    // The caller holds the sheet lock used by normal runtime and rest commands.
    let mut private = read_private(tx, character).await?;
    if private.action_surge_used != used {
        private.action_surge_used = used;
        save(tx, campaign, character, None, Some(&private)).await?;
        let owner: Uuid = sqlx::query_scalar("SELECT account_id FROM grimoria.character_sheets WHERE campaign_id=$1 AND character_id=$2")
            .bind(campaign).bind(character).fetch_one(&mut **tx).await?;
        changed_for_character(tx, campaign, owner, "character.sheet_changed").await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grant(id: &str, revision: i32) -> Value {
        json!({"benefit":{"kind":"entry","entry":{"packId":"official.phb-2024","packVersion":"1.3.0",
            "entryId":id,"revision":revision}}})
    }

    #[test]
    fn action_surge_requires_acquired_versioned_feature_and_preserves_its_rest_limit() {
        let (_, base, extra) = FIGHTER[0];
        let wrong_revision = json!({"grants":[grant(base,4),grant(extra,3)]});
        assert!(
            combat_action_sources(Some(&wrong_revision), &[])
                .0
                .is_none()
        );
        let acquired = json!({"grants":[grant(base,3),grant(extra,3)]});
        let (source, maximum, _) = combat_action_sources(Some(&acquired), &[]);
        assert_eq!(source, Some(("Privilegio riservato".to_owned(), true)));
        assert_eq!(maximum, 2);
    }
}
