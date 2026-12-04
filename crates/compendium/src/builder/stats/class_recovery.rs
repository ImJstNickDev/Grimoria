use crate::rests::bardic_inspiration_font;

use super::{AppliedGrant, BTreeMap, Benefit, Catalog, DerivedResource, resource_definition};

pub(super) fn add_bardic_inspiration(
    catalog: &Catalog<'_>,
    resources: &mut BTreeMap<String, DerivedResource>,
    grants: &[AppliedGrant],
    charisma: Option<f64>,
) {
    let Some(charisma) = charisma.filter(|value| {
        value.fract() == 0.0 && (f64::from(i32::MIN)..=f64::from(i32::MAX)).contains(value)
    }) else {
        return;
    };
    let maximum = charisma.max(1.0) as u64;
    for grant in grants {
        if let Benefit::Entry { entry, .. } = &grant.benefit
            && bardic_inspiration_font(entry).is_some()
            && let Some(feature) = catalog.get(entry)
        {
            resources.insert(
                entry.entry_id.clone(),
                resource_definition(
                    entry.entry_id.clone(),
                    Some(feature),
                    maximum,
                    vec![entry.clone()],
                ),
            );
        }
    }
}
