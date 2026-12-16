use std::collections::BTreeSet;

use serde_json::Value;

pub struct RestProficiencyProfile<'a> {
    pub group: &'a str,
    pub options: RestProficiencyOptions<'a>,
}

pub enum RestProficiencyOptions<'a> {
    Catalog,
    Declared(Vec<RestProficiencyOption<'a>>),
}

pub struct RestProficiencyOption<'a> {
    pub id: &'a str,
    pub target: &'a str,
}

fn rows(value: &Value) -> impl Iterator<Item = &Value> {
    value.as_array().into_iter().flatten()
}

/// Resolve the authored slot. The Builder and Rest use the same declaration.
pub fn rest_proficiency_profile(
    data: &Value,
) -> Result<Option<RestProficiencyProfile<'_>>, &'static str> {
    let Some(profile) = data.get("restProficiencyChoice") else {
        return Ok(None);
    };
    let invalid =
        "Indica versione, fine del riposo lungo e identificatore del gruppo di competenza.";
    let group_id = profile["choiceGroup"]
        .as_str()
        .filter(|id| !id.is_empty())
        .ok_or(invalid)?;
    if profile["version"] != 1
        || profile["trigger"] != "longRestCompleted"
        || !profile.as_object().is_some_and(|object| object.len() == 3)
    {
        return Err(invalid);
    }
    let mut groups = rows(&data["choices"]).filter(|group| group["id"] == group_id);
    let Some(group) = groups.next() else {
        return Err("Il gruppo della competenza sostituibile non è dichiarato sul privilegio.");
    };
    if groups.next().is_some() || group["min"] != 1 || group["max"] != 1 {
        return Err("La competenza sostituibile richiede un gruppo univoco con una sola scelta.");
    }
    if (!group["step"].is_null() && group["step"] != "proficiencies")
        || ["selectionTrack", "spellPurpose", "spellSchoolChoice"]
            .iter()
            .any(|key| !group[*key].is_null())
        || group["dynamic"] == true
    {
        return Err(
            "Il gruppo deve appartenere alle competenze e non può dipendere da un percorso di incantesimi.",
        );
    }
    if group["selection"] == serde_json::json!({"kind":"skillOrToolProficiency"})
        && rows(&group["options"]).next().is_none()
    {
        return Ok(Some(RestProficiencyProfile {
            group: group_id,
            options: RestProficiencyOptions::Catalog,
        }));
    }
    if !group["selection"].is_null() {
        return Err(
            "Usa il selettore di abilità e strumenti oppure dichiara le opzioni esatte del gruppo.",
        );
    }
    let invalid_option = "Ogni opzione deve indicare un riferimento distinto e concedere soltanto la competenza in quel riferimento.";
    let declared = group["options"]
        .as_array()
        .filter(|rows| rows.len() >= 2)
        .ok_or(invalid_option)?;
    let mut ids = BTreeSet::new();
    let mut targets = BTreeSet::new();
    let mut options = Vec::new();
    for option in declared {
        let id = option["id"].as_str().ok_or(invalid_option)?;
        let target = option
            .pointer("/entry/target")
            .and_then(Value::as_str)
            .ok_or(invalid_option)?;
        let Some([grant]) = option["grants"].as_array().map(Vec::as_slice) else {
            return Err(invalid_option);
        };
        if !ids.insert(id)
            || !targets.insert(target)
            || grant["kind"] != "proficiency"
            || grant.pointer("/entry/target").and_then(Value::as_str) != Some(target)
            || ["choices", "prerequisites"]
                .iter()
                .any(|key| rows(&option[*key]).next().is_some())
            || ["excludeTrack", "requiresTrack"]
                .iter()
                .any(|key| !option[*key].is_null())
            || option["excludeOwned"] == true
        {
            return Err(invalid_option);
        }
        options.push(RestProficiencyOption { id, target });
    }
    if grants_candidate(&data["grants"], &targets)
        || rows(&data["choices"])
            .filter(|sibling| sibling["id"] != group_id)
            .any(|sibling| grants_candidate(sibling, &targets))
    {
        return Err(
            "La stessa competenza è dichiarata anche in un’altra concessione di questo privilegio.",
        );
    }
    Ok(Some(RestProficiencyProfile {
        group: group_id,
        options: RestProficiencyOptions::Declared(options),
    }))
}

fn grants_candidate(value: &Value, candidates: &BTreeSet<&str>) -> bool {
    match value {
        Value::Object(object) => {
            (value["kind"] == "proficiency"
                && value
                    .pointer("/entry/target")
                    .and_then(Value::as_str)
                    .is_some_and(|target| candidates.contains(target)))
                || object
                    .values()
                    .any(|value| grants_candidate(value, candidates))
        }
        Value::Array(values) => values
            .iter()
            .any(|value| grants_candidate(value, candidates)),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::domain_schema::validate_data;

    fn option(target: &str) -> Value {
        json!({"id":target.rsplit('.').next().unwrap(), "entry":{"target":target},
               "grants":[{"kind":"proficiency","entry":{"target":target}}]})
    }

    fn declared() -> Value {
        json!({
            "restProficiencyChoice":{"version":1,"trigger":"longRestCompleted","choiceGroup":"training"},
            "choices":[
                {"id":"training","min":1,"max":1,"options":[
                    option("skill.demo.perception"),option("equipment.demo.smith-tools")
                ]},
                {"id":"second","min":1,"max":1,"options":[
                    option("skill.demo.athletics"),option("equipment.demo.navigator-tools")
                ]}
            ]
        })
    }

    #[test]
    fn both_authored_and_catalog_slots_accept_independent_groups() {
        let mut data = declared();
        let profile = rest_proficiency_profile(&data).unwrap().unwrap();
        assert_eq!(profile.group, "training");
        assert!(
            matches!(profile.options, RestProficiencyOptions::Declared(options) if options.len()==2)
        );
        assert!(validate_data("trait", &data, "/data").is_empty());
        data["choices"][0] = json!({"id":"training","min":1,"max":1,
            "selection":{"kind":"skillOrToolProficiency"}});
        assert!(matches!(
            rest_proficiency_profile(&data).unwrap().unwrap().options,
            RestProficiencyOptions::Catalog
        ));
        assert!(validate_data("trait", &data, "/data").is_empty());
    }

    #[test]
    fn the_pack_import_rejects_an_invalid_or_ambiguous_owned_slot() {
        for (field, invalid) in [
            ("/restProficiencyChoice/choiceGroup", json!("absent")),
            ("/choices/0/max", json!(2)),
            (
                "/choices/0/options/0/grants/0/entry/target",
                json!("equipment.demo.another"),
            ),
            ("/choices/0/options/1/id", json!("perception")),
            ("/choices/1/options/0", option("skill.demo.perception")),
        ] {
            let mut altered = declared();
            *altered.pointer_mut(field).unwrap() = invalid;
            assert!(
                validate_data("trait", &altered, "/data")
                    .iter()
                    .any(|issue| issue.code == "invalid_rest_proficiency_choice")
            );
        }
    }
}
