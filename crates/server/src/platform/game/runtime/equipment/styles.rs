//! Version-qualified numerical fighting styles. Context-dependent choices stay with the attack mode.

use grimoria_compendium::builder::EntryRef;
use serde_json::Value;

use crate::platform::game::runtime::resources::{read_reference, rows};

#[derive(Default)]
pub(in crate::platform::game::runtime) struct Styles {
    pub archery: bool,
    pub dueling: bool,
    pub thrown: bool,
    pub defense: Option<EntryRef>,
}

impl Styles {
    pub fn from_report(report: &Value) -> Self {
        let mut styles = Self::default();
        for entry in rows(&report["grants"])
            .filter(|row| row["benefit"]["kind"] == "entry")
            .filter_map(|row| read_reference(&row["benefit"]["entry"]))
        {
            let Some(legacy_revision) = entry.legacy_revision() else {
                continue;
            };
            match (
                entry.pack_id.as_str(),
                legacy_revision,
                entry.entry_id.as_str(),
            ) {
                ("official.phb-2024", 4, "feat.phb-2024.archery")
                | ("official.phb-2014", 1, "option.phb-2014.archery") => styles.archery = true,
                ("official.phb-2024", 4, "feat.phb-2024.dueling")
                | ("official.phb-2014", 1, "option.phb-2014.dueling") => styles.dueling = true,
                ("official.phb-2024", 4, "feat.phb-2024.thrown-weapon-fighting") => {
                    styles.thrown = true
                }
                ("official.phb-2024", 4, "feat.phb-2024.defense")
                | ("official.phb-2014", 1, "option.phb-2014.defense") => {
                    styles.defense = Some(entry)
                }
                _ => {}
            }
        }
        styles
    }
}
