use super::*;
use crate::platform::game::transformation::CastingForm;
use grimoria_compendium::{magic::RequiredFocus, semantic};

pub(super) struct CastingException {
    class: Option<EntryRef>,
    form: Option<EntryRef>,
    pub(super) kind: String,
}

impl CastingException {
    pub(super) fn applicable(&self, cast_source: &EntryRef, cast_form: &CastingForm) -> bool {
        self.class.as_ref().is_none_or(|class| class == cast_source)
            && match cast_form {
                CastingForm::AcquiredBeast(form) if self.kind != "somaticWithOccupiedHands" => {
                    self.form.as_ref() == Some(form)
                }
                _ => true,
            }
    }
}

#[derive(sqlx::FromRow)]
struct ExceptionRow {
    kind: String,
    needs_class: bool,
    class_release: Option<Uuid>,
    class_entry: Option<String>,
    needs_form: bool,
    form_release: Option<Uuid>,
    form_entry: Option<String>,
}

pub(super) async fn acquired(
    tx: &mut Tx<'_>,
    pins: &[SheetReference],
    report: &Value,
) -> Result<Vec<CastingException>> {
    let grants: Vec<_> = pins
        .iter()
        .filter(|p| resources::acquired(p, report).is_some())
        .collect();
    let rows: Vec<ExceptionRow> = sqlx::query_as(
        "SELECT e.entry#>>'{data,castingException,kind}' AS kind,
                e.entry#>'{data,castingException,class}' IS NOT NULL AS needs_class,
                c.target_release_id AS class_release, c.target_entry_id AS class_entry,
                e.entry#>'{data,castingException,form}' IS NOT NULL AS needs_form,
                f.target_release_id AS form_release, f.target_entry_id AS form_entry
         FROM unnest($1::uuid[],$2::text[]) p(release_id,entry_id) JOIN grimoria.catalog_entry_details e USING(release_id,entry_id)
         LEFT JOIN grimoria.catalog_relations c ON (c.release_id,c.entry_id)=(e.release_id,e.entry_id) AND c.kind='/castingException/class/target'
         LEFT JOIN grimoria.catalog_relations f ON (f.release_id,f.entry_id)=(e.release_id,e.entry_id) AND f.kind='/castingException/form/target'
         WHERE e.entry#>'{data,castingException}' IS NOT NULL ORDER BY e.entry_id,e.release_id")
        .bind(grants.iter().map(|p|p.release_id).collect::<Vec<_>>()).bind(grants.iter().map(|p|&p.entry_id).collect::<Vec<_>>())
        .fetch_all(&mut **tx).await?;
    let reference = |release: Option<Uuid>, entry: Option<String>| {
        let (release, entry) = release.zip(entry)?;
        pins.iter()
            .find(|pin| pin.release_id == release && pin.entry_id == entry)
            .map(resources::entry_reference)
    };
    Ok(rows
        .into_iter()
        .filter_map(|row| {
            let class = reference(row.class_release, row.class_entry);
            let form = reference(row.form_release, row.form_entry);
            (!row.needs_class || class.is_some()).then_some(CastingException {
                class,
                form: form.filter(|_| row.needs_form),
                kind: row.kind,
            })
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
    beast: bool,
    missing: &mut Vec<&'static str>,
) {
    let has = |kind: &str| option.component_exceptions.iter().any(|e| e == kind);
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
