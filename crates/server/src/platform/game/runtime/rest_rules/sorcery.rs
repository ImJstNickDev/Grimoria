use super::*;

const PACK: &str = "official.phb-2024";
const CLASS: &str = "class.phb-2024.sorcerer";
const FEATURE: &str = "feature.phb-2024.classfeature-sorcerer-xphb-5-sorcerous-restoration";
const POINTS: &str = "resource.phb-2024.sorcerer-sorcery-points-1-1";

pub(super) fn offer(
    sheet: &LockedSheet,
    private: &PrivateState,
    references: &[SheetReference],
    pools: &[Pool],
) -> Option<Choice> {
    if private.sorcerous_restoration_used {
        return None;
    }
    let feature = acquired(pack_reference(references, PACK, FEATURE, 3)?, &sheet.report)?;
    let class = pack_reference(references, PACK, CLASS, 4)?;
    let level = rows(&sheet.build["classes"])
        .filter_map(read_reference)
        .filter(|entry| same_reference(class, entry))
        .count();
    if level < 5 {
        return None;
    }
    let source = pack_reference(references, PACK, POINTS, 1)?;
    let pool = pools.iter().find(|pool| pool.derives_from(source))?;
    let limit = pool
        .maximum
        .saturating_sub(pool.current)
        .min((level / 2) as u64);
    (limit > 0).then(|| Choice::RecoverSorceryPoints {
        source: entry_reference(feature),
        resource_id: pool.id,
        limit: limit as u32,
    })
}

pub(super) fn apply(
    sheet: &mut LockedSheet,
    private: &mut PrivateState,
    references: &[SheetReference],
    pools: &[Pool],
    offered_id: Uuid,
    offered_limit: u32,
    amount: u32,
) -> Result<()> {
    let Some(Choice::RecoverSorceryPoints {
        resource_id, limit, ..
    }) = offer(sheet, private, references, pools)
    else {
        return Err(Problem::conflict(
            "Il recupero dei punti stregoneria non è disponibile.",
        ));
    };
    if resource_id != offered_id || amount == 0 || amount > limit.min(offered_limit) {
        return Err(Problem::bad(
            "Scegli una quantità fra 1 e il limite recuperabile.",
        ));
    }
    resources::update_balance(
        pools,
        &mut sheet.state,
        resource_id,
        BalanceChange::Recover(amount),
    )?;
    private.sorcerous_restoration_used = true;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reference(id: &str, rev: i32) -> SheetReference {
        SheetReference {
            pack_id: PACK.into(),
            pack_version: "1.3.0".into(),
            entry_id: id.into(),
            release_id: Uuid::nil(),
            revision: rev,
            name: String::new(),
            source_name: String::new(),
            kind: String::new(),
            proficiency_category: None,
            equipment_data: None,
            spell_level: None,
            casting_ability: None,
            casting_pact: false,
            species_movement: None,
            species_sizes: None,
            class_saves: None,
            unattuned_item_charges: None,
            resource_full_recovery: None,
        }
    }

    #[test]
    fn sorcerous_restoration_is_optional_class_limited_and_refreshes_once_per_long_rest() {
        let references = [
            reference(CLASS, 4),
            reference(FEATURE, 3),
            reference(POINTS, 1),
        ];
        let pool_id = Uuid::new_v4();
        let other_class = reference("class.phb-2024.bard", 4);
        let mut classes = vec![entry_reference(&references[0]); 5];
        classes.extend(vec![entry_reference(&other_class); 5]);
        let mut sheet = LockedSheet {
            character_id: Uuid::nil(),
            account_id: Uuid::nil(),
            active: true,
            mode: "guided".into(),
            revision: 1,
            build: json!({"classes": classes}),
            state: json!({"level":10,"hitPoints":{"current":25,"maximum":25,"temporary":0},
                "resources":[{"id":pool_id,"key":POINTS,"kind":"custom",
                    "reference":entry_reference(&references[2]),"current":0,"maximum":5}]}),
            report: json!({"grants":[{"benefit":{"kind":"entry","entry":entry_reference(&references[1])}}]}),
        };
        let mut private = PrivateState::default();
        let option = |sheet: &LockedSheet, private: &PrivateState, refs: &[SheetReference]| {
            let pools = resources::visible_pools(&sheet.state, &sheet.report, refs);
            offer(sheet, private, refs, &pools)
        };
        assert!(option(&sheet, &private, &references[..2]).is_none());
        let outcome = begin(
            RestKind::Short,
            RestEdition::Revised,
            &mut sheet,
            &mut private,
            &references,
        )
        .unwrap();
        let choice = outcome
            .pending
            .iter()
            .find(|c| matches!(c, Choice::RecoverSorceryPoints { limit: 2, .. }))
            .unwrap();
        let resolve_choice = |private: &mut PrivateState, sheet: &mut LockedSheet, resolution| {
            resolve(
                RestKind::Short,
                RestEdition::Revised,
                sheet,
                private,
                &references,
                choice,
                resolution,
                OwnTurn::Physical,
                &resource_conversions::Rules::default(),
            )
        };
        resolve_choice(&mut private, &mut sheet, Resolution::Skip).unwrap();
        assert!(!private.sorcerous_restoration_used);
        assert!(
            resolve_choice(
                &mut private,
                &mut sheet,
                Resolution::RecoverSorceryPoints { amount: 3 }
            )
            .is_err()
        );
        assert_eq!(sheet.state["resources"][0]["current"], 0);
        resolve_choice(
            &mut private,
            &mut sheet,
            Resolution::RecoverSorceryPoints { amount: 1 },
        )
        .unwrap();
        assert_eq!(sheet.state["resources"][0]["current"], 1);
        assert!(option(&sheet, &private, &references).is_none());
        assert!(
            resolve_choice(
                &mut private,
                &mut sheet,
                Resolution::RecoverSorceryPoints { amount: 1 }
            )
            .is_err()
        );
        begin(
            RestKind::Long,
            RestEdition::Revised,
            &mut sheet,
            &mut private,
            &references,
        )
        .unwrap();
        assert!(!private.sorcerous_restoration_used);
        assert_eq!(sheet.state["resources"][0]["current"], 5);
        assert!(option(&sheet, &private, &references).is_none());
        sheet.state["resources"][0]["current"] = json!(4);
        assert!(matches!(
            option(&sheet, &private, &references),
            Some(Choice::RecoverSorceryPoints { limit: 1, .. })
        ));
        sheet.report["grants"] = json!([]);
        assert!(option(&sheet, &private, &references).is_none());
    }
}
