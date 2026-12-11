use super::*;
use grimoria_compendium::{magic::RequiredFocus, semantic};

pub(super) async fn acquired(
    tx: &mut Tx<'_>,
    pins: &[SheetReference],
    report: &Value,
) -> Result<Vec<(Option<EntryRef>, String)>> {
    let grants: Vec<_> = pins
        .iter()
        .filter(|p| resources::acquired(p, report).is_some())
        .collect();
    let raw:Vec<(String,Option<Uuid>,Option<String>)>=sqlx::query_as(
        "SELECT e.entry#>>'{data,castingException,kind}',r.target_release_id,r.target_entry_id
         FROM unnest($1::uuid[],$2::text[]) p(release_id,entry_id) JOIN grimoria.catalog_entry_details e USING(release_id,entry_id)
         LEFT JOIN grimoria.catalog_relations r ON (r.release_id,r.entry_id)=(e.release_id,e.entry_id) AND r.kind='/castingException/class/target'
         WHERE e.entry#>'{data,castingException}' IS NOT NULL ORDER BY e.entry_id,e.release_id")
        .bind(grants.iter().map(|p|p.release_id).collect::<Vec<_>>()).bind(grants.iter().map(|p|&p.entry_id).collect::<Vec<_>>())
        .fetch_all(&mut **tx).await?;
    Ok(raw
        .into_iter()
        .filter_map(|(kind, release, entry)| {
            let class = if let Some((id, entry)) = release.zip(entry) {
                Some(resources::entry_reference(
                    pins.iter()
                        .find(|p| p.release_id == id && p.entry_id == entry)?,
                ))
            } else {
                None
            };
            Some((class, kind))
        })
        .collect())
}

pub(super) fn focuses(
    gear: &[equipment::CombatItem],
    tags: &[String],
    required: Option<&RequiredFocus>,
    trained: &BTreeSet<EntryRef>,
) -> Vec<Value> {
    gear.iter()
        .filter(|i| i.visible && i.equipped && !i.magically_suppressed)
        .filter_map(|i| {
            let mechanics = &i.definition["mechanics"];
            let ordinary = tags
                .iter()
                .any(|tag| semantic::equipment_has_tag(mechanics, tag));
            if let Some(required) = required {
                let proof = if ordinary {
                    if resources::read_reference(&i.definition["reference"])
                        .is_some_and(|r| trained.contains(&r))
                    {
                        "trained"
                    } else {
                        "toolProficiency"
                    }
                } else if required.alternative.as_deref() == Some("infusedItem")
                    || required.alternative.as_deref() == Some("replicatedWandOrWeapon")
                        && (semantic::equipment_has_tag(mechanics, "grimoria:implement/wand")
                            || semantic::equipment_has_tag(mechanics, semantic::WEAPON))
                {
                    "ownFocusWork"
                } else {
                    return None;
                };
                Some(json!({"id":i.id,"name":i.name,"proof":proof}))
            } else if ordinary
                || semantic::equipment_has_tag(mechanics, "grimoria:equipment/component-pouch")
            {
                Some(json!({"id":i.id,"name":i.name}))
            } else {
                None
            }
        })
        .collect()
}

pub(super) fn apply_exceptions(
    option: &mut OptionView,
    selection: &Selection,
    missing: &mut Vec<&'static str>,
) {
    let has = |kind: &str| option.component_exceptions.iter().any(|e| e == kind);
    let beast = selection.attestations.wild_shape;
    let arch = has("ignoreOrdinaryComponents");
    let classic = has("beastCasting2014");
    let revised = has("beastCasting2024");
    let material = &option.components["material"];
    let ordinary = material.get("cost").is_none()
        && material["consumed"] != true
        && !selection.consume_optional_material;
    if arch {
        if let Some(fields) = option.components.as_object_mut() {
            fields.remove("verbal");
            fields.remove("somatic");
            if ordinary {
                fields.remove("material");
            }
        }
    }
    if beast {
        let material = &option.components["material"];
        if !classic && !revised && !arch {
            missing.push("La fonte acquisita non permette questo lancio in forma selvatica.");
        } else if !material.is_null() && (!revised || !ordinary) {
            missing.push("Questa componente materiale impedisce il lancio in forma selvatica.");
        } else if revised && let Some(fields) = option.components.as_object_mut() {
            fields.remove("material");
        }
    }
}
