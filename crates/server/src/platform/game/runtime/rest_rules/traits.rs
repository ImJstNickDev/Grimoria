use super::*;

const PHB_2014: &str = "official.phb-2014";
const PHB_2024: &str = "official.phb-2024";
const PORTENT: [(&str, &str, &str); 2] = [
    (
        PHB_2014,
        "feature.phb-2014.subclassfeature-wizard-phb-divination-phb-2-portent",
        "feature.phb-2014.subclassfeature-wizard-phb-divination-phb-14-greater-portent",
    ),
    (
        PHB_2024,
        "feature.phb-2024.subclassfeature-wizard-xphb-diviner-xphb-3-portent",
        "feature.phb-2024.subclassfeature-wizard-xphb-diviner-xphb-14-greater-portent",
    ),
];

pub(in super::super) fn historical_portent_identity(pin: &SheetReference) -> bool {
    PORTENT
        .iter()
        .any(|(pack, feature, _)| pin.pack_id == *pack && pin.entry_id == *feature)
}

pub(in super::super) fn portent<'a>(
    sheet: &LockedSheet,
    references: &'a [SheetReference],
) -> Option<(usize, &'a SheetReference)> {
    PORTENT
        .into_iter()
        .rev()
        .filter_map(|(pack, portent, greater)| {
            let standard = acquired(pack_reference(references, pack, portent, 3)?, &sheet.report)?;
            let count = if pack_reference(references, pack, greater, 3)
                .and_then(|pin| acquired(pin, &sheet.report))
                .is_some()
            {
                3
            } else {
                2
            };
            Some((count, standard))
        })
        .max_by_key(|(count, _)| *count)
}

pub(in super::super) fn portent_count(
    sheet: &LockedSheet,
    references: &[SheetReference],
) -> Option<usize> {
    portent(sheet, references).map(|(count, _)| count)
}

pub(super) fn preparation_sources(
    kind: RestKind,
    sheet: &LockedSheet,
    references: &[SheetReference],
) -> Vec<PreparationSource> {
    if kind == RestKind::Short {
        return pack_reference(
            references,
            PHB_2024,
            "feature.phb-2024.classfeature-wizard-xphb-5-memorize-spell",
            3,
        )
        .and_then(|pin| acquired(pin, &sheet.report))
        .map(|pin| PreparationSource {
            reference: entry_reference(pin),
            limit: Some(1),
        })
        .into_iter()
        .collect();
    }

    let classes: BTreeMap<_, usize> = rows(&sheet.build["classes"])
        .filter_map(read_reference)
        .fold(BTreeMap::new(), |mut classes, class| {
            *classes.entry(class).or_default() += 1;
            classes
        });
    classes
        .into_iter()
        .filter_map(|(class, level)| {
            if rows(&sheet.report["formulaPreparationSources"])
                .filter_map(read_reference)
                .any(|s| s == class)
                && references.iter().any(|pin| same_reference(pin, &class))
            {
                return Some(PreparationSource {
                    reference: class,
                    limit: None,
                });
            }
            let (minimum, limit) = match (class.pack_id.as_str(), class.entry_id.as_str()) {
                (
                    PHB_2024,
                    "class.phb-2024.cleric" | "class.phb-2024.druid" | "class.phb-2024.wizard",
                ) => (1, None),
                (PHB_2024, "class.phb-2024.paladin" | "class.phb-2024.ranger") => (1, Some(1)),
                (
                    PHB_2014,
                    "class.phb-2014.cleric" | "class.phb-2014.druid" | "class.phb-2014.wizard",
                ) => (1, None),
                (PHB_2014, "class.phb-2014.paladin") => (2, None),
                _ => return None,
            };
            let revision = if class.pack_id == PHB_2024 { 4 } else { 3 };
            let pin = pack_reference(references, &class.pack_id, &class.entry_id, revision)?;
            (level >= minimum && same_reference(pin, &class)).then_some(PreparationSource {
                reference: class,
                limit,
            })
        })
        .collect()
}
