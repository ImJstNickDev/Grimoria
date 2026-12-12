//! Qualified turn options derived from acquired character features.

use grimoria_compendium::{builder::EntryRef, rules::BonusActionOptions};

pub(in crate::platform) use grimoria_compendium::rules::BonusActionCapability;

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

const CUNNING_ACTION: [(&str, &str); 2] = [
    (
        "official.phb-2024",
        "feature.phb-2024.classfeature-rogue-xphb-2-cunning-action",
    ),
    (
        "official.phb-2014",
        "feature.phb-2014.classfeature-rogue-phb-2-cunning-action",
    ),
];

pub(in crate::platform) struct BonusActionOption {
    pub label: String,
    pub capabilities: Vec<BonusActionCapability>,
}

#[derive(sqlx::FromRow)]
struct BonusActionSource {
    release_id: Uuid,
    pack_id: String,
    pack_version: String,
    entry_id: String,
    revision: i32,
    options: Option<Value>,
}

impl BonusActionSource {
    fn reference(&self) -> EntryRef {
        EntryRef {
            pack_id: self.pack_id.clone(),
            pack_version: self.pack_version.clone(),
            entry_id: self.entry_id.clone(),
            revision: self.revision,
        }
    }

    fn label<'a>(&self, pins: &'a [SheetReference], reference: &EntryRef) -> &'a str {
        pins.iter()
            .find(|pin| {
                pin.release_id == self.release_id && resources::same_reference(pin, reference)
            })
            .map_or("Privilegio riservato", |pin| pin.name.as_str())
    }
}

pub(in crate::platform) async fn combat_action_sources(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    character: Uuid,
    report: Option<&Value>,
    pins: &[SheetReference],
) -> Result<(Option<(String, bool)>, u32, Vec<BonusActionOption>)> {
    let Some(report) = report else {
        return Ok((None, 0, Vec::new()));
    };
    let acquired = acquired_entries(report);
    let (feature, maximum) = action_surge(&acquired, pins);
    if acquired.is_empty() {
        return Ok((feature, maximum, Vec::new()));
    }
    let sources: Vec<BonusActionSource> = sqlx::query_as(
        "SELECT e.release_id,e.pack_id,e.version AS pack_version,e.entry_id,e.revision,
                e.entry #> '{data,bonusActionOptions}' AS options
         FROM grimoria.catalog_references p
         JOIN grimoria.catalog_entry_details e
           ON (e.release_id,e.entry_id,e.revision)=(p.release_id,p.entry_id,p.revision)
         JOIN grimoria.catalog_releases r ON r.id=e.release_id
         WHERE (p.campaign_id,p.character_id)=($1,$2)
           AND (r.campaign_id IS NULL OR r.campaign_id=$1)
           AND e.kind='feature' AND e.entry_id=ANY($3)
           AND (e.entry #> '{data,bonusActionOptions}' IS NOT NULL OR e.entry_id=ANY($4))
         ORDER BY e.pack_id,e.entry_id,e.revision,e.version",
    )
    .bind(campaign)
    .bind(character)
    .bind(
        acquired
            .iter()
            .map(|reference| &reference.entry_id)
            .collect::<Vec<_>>(),
    )
    .bind(CUNNING_ACTION.map(|(_, entry)| entry).as_slice())
    .fetch_all(&mut **tx)
    .await?;
    Ok((
        feature,
        maximum,
        bonus_action_options(&acquired, pins, sources)?,
    ))
}

fn acquired_entries(report: &Value) -> BTreeSet<EntryRef> {
    resources::rows(&report["grants"])
        .map(|row| &row["benefit"])
        .filter(|benefit| benefit["kind"] == "entry")
        .filter_map(|benefit| resources::read_reference(&benefit["entry"]))
        .collect()
}

fn action_surge(
    acquired: &BTreeSet<EntryRef>,
    pins: &[SheetReference],
) -> (Option<(String, bool)>, u32) {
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
    surge.map_or((None, 0), |(feature, maximum)| (Some(feature), maximum))
}

fn bonus_action_options(
    acquired: &BTreeSet<EntryRef>,
    pins: &[SheetReference],
    sources: Vec<BonusActionSource>,
) -> Result<Vec<BonusActionOption>> {
    use BonusActionCapability::{Dash, Disengage, Hide};
    let mut typed = Vec::new();
    let mut legacy = BTreeMap::new();
    for mut source in sources {
        let reference = source.reference();
        if !acquired.contains(&reference) {
            continue;
        }
        let name = source.label(pins, &reference);
        if let Some(data) = source.options.take() {
            let options: BonusActionOptions = serde_json::from_value(data).map_err(|_| {
                Problem::conflict("Opzioni di azione bonus non valide nella fonte.")
            })?;
            let capabilities = options.into_actions().map_err(Problem::conflict)?;
            let choices: Vec<_> = capabilities
                .iter()
                .map(|action| match action {
                    Dash => "Scatto",
                    Disengage => "Disimpegno",
                    Hide => "Nascondersi",
                    BonusActionCapability::Attack => "Attacco al tavolo",
                })
                .collect();
            let (last, first) = choices
                .split_last()
                .expect("validated bonus action options");
            let options_label = if first.is_empty() {
                (*last).to_owned()
            } else {
                format!("{} o {last}", first.join(", "))
            };
            typed.push(BonusActionOption {
                label: format!("{options_label} · {name}"),
                capabilities,
            });
        } else if reference.legacy_revision() == Some(3) {
            legacy.insert((reference.pack_id, reference.entry_id), name);
        }
    }
    if let Some(name) = CUNNING_ACTION.into_iter().find_map(|(pack, id)| {
        legacy.iter().find_map(|((source_pack, source_id), name)| {
            (source_pack == pack && source_id == id).then_some(*name)
        })
    }) {
        typed.push(BonusActionOption {
            label: format!("Scatto, Disimpegno o Nascondersi · {name}"),
            capabilities: vec![Dash, Disengage, Hide],
        });
    }
    Ok(typed)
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
            action_surge(&acquired_entries(&wrong_revision), &[])
                .0
                .is_none()
        );
        let acquired = json!({"grants":[grant(base,3),grant(extra,3)]});
        let (source, maximum) = action_surge(&acquired_entries(&acquired), &[]);
        assert_eq!(source, Some(("Privilegio riservato".to_owned(), true)));
        assert_eq!(maximum, 2);
    }

    #[test]
    fn a_versioned_bonus_action_definition_excludes_the_historical_fallback() {
        let (pack, entry) = CUNNING_ACTION[0];
        let report = json!({"grants":[grant(entry, 3)]});
        let acquired = acquired_entries(&report);
        let pinned = |options| BonusActionSource {
            pack_id: pack.into(),
            pack_version: "1.3.0".into(),
            entry_id: entry.into(),
            revision: 3,
            release_id: Uuid::nil(),
            options,
        };
        let old = bonus_action_options(&acquired, &[], vec![pinned(None)]).unwrap();
        assert_eq!(old.len(), 1);
        assert_eq!(
            old[0].label,
            "Scatto, Disimpegno o Nascondersi · Privilegio riservato"
        );
        assert!(old[0].capabilities.contains(&BonusActionCapability::Dash));

        let options = Some(json!({"version":1,"actions":["hide"]}));
        let declared = bonus_action_options(&acquired, &[], vec![pinned(options.clone())]).unwrap();
        assert_eq!(declared.len(), 1);
        assert_eq!(declared[0].capabilities, [BonusActionCapability::Hide]);
        assert!(
            bonus_action_options(
                &acquired_entries(&json!({"grants":[grant(entry, 4)]})),
                &[],
                vec![pinned(options)]
            )
            .unwrap()
            .is_empty()
        );
        assert!(bonus_action_options(&acquired, &[], vec![pinned(Some(Value::Null))]).is_err());
    }
}
