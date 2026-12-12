use grimoria_compendium::builder::Ability;

use super::{model::Reference, *};

pub(super) const STATE: &str = "survivorTalentChoices";
const DECLARATION: &str = "survivorProficiencyTalents";

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(tag = "talent", rename_all = "camelCase", deny_unknown_fields)]
enum Choice {
    Resilience { ability: Ability },
    Skillful { skills: [String; 2] },
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
struct Selection {
    level: u8,
    choice: Choice,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Input {
    participant_id: Uuid,
    reference: Reference,
    expected_level: u8,
    level: u8,
    choice: Choice,
}

fn declared(block: &Value) -> Result<bool> {
    match block.get(DECLARATION) {
        None => Ok(false),
        Some(rule) if *rule == json!({"version":1,"proficiencyBonus":2}) => Ok(true),
        Some(_) => Err(Problem::internal()),
    }
}

fn selections(participant: &Value) -> Result<Vec<Selection>> {
    participant
        .get(STATE)
        .map(|value| serde_json::from_value(value.clone()).map_err(|_| Problem::internal()))
        .transpose()
        .map(Option::unwrap_or_default)
}

pub(super) fn view(participant: &Value) -> Result<Option<Value>> {
    if !declared(&participant["statBlock"])? || survivor_advancement::view(participant)?.is_none() {
        return Ok(None);
    }
    let level = survivor_advancement::level(participant)?;
    let choices = selections(participant)?;
    let open: Vec<_> = (2..=level)
        .filter(|level| choices.iter().all(|selection| selection.level != *level))
        .collect();
    Ok(Some(json!({"choices":choices,"openLevels":open})))
}

fn grant(block: &mut Value, group: &str, key: &str, value: &str, ability: &str) -> Result<()> {
    let score = block["abilities"][ability]
        .as_i64()
        .filter(|score| (1..=30).contains(score))
        .ok_or_else(Problem::internal)?;
    let bonus = (score - 10).div_euclid(2) + 2;
    let known = block
        .as_object_mut()
        .ok_or_else(Problem::internal)?
        .entry(group.to_owned())
        .or_insert_with(|| json!([]))
        .as_array_mut()
        .ok_or_else(Problem::internal)?;
    if !known.iter().any(|entry| entry[key] == value) {
        known.push(json!({(key):value,"bonus":bonus}));
    }
    Ok(())
}

fn apply_choice(block: &mut Value, choice: &Choice) -> Result<()> {
    match choice {
        Choice::Resilience { ability } => {
            grant(block, "saves", "ability", ability.key(), ability.key())?;
        }
        Choice::Skillful { skills } => {
            if skills[0] == skills[1] {
                return Err(Problem::bad("Scegli due abilità distinte."));
            }
            let resolved = [skills[0].as_str(), skills[1].as_str()].map(|name| {
                game::transformation::skill_ability(name)
                    .ok_or_else(|| Problem::bad("Scegli un’abilità riconosciuta."))
                    .map(|ability| (name.replace('-', " "), ability))
            });
            for skill in resolved {
                let (name, ability) = skill?;
                grant(block, "skills", "name", &name, ability)?;
            }
        }
    }
    Ok(())
}

pub(super) async fn command(
    tx: &mut Tx<'_>,
    scope: &Scope<'_>,
    stored: &mut Stored,
    payload: Value,
) -> Result<Value> {
    if !scope.actor.is_dm {
        return Err(Problem::forbidden());
    }
    let input: Input = model::decode(payload)?;
    let participant = stored.enc.participant(input.participant_id)?;
    if model::uid(participant, "characterId").is_some()
        || model::uid(participant, "summonId").is_some()
        || stored.is_object(input.participant_id)
        || participant["dead"] == true
        || !suppression::present(participant)
        || view(participant)?.is_none()
    {
        return Err(Problem::conflict("Il profilo non ammette questa scelta."));
    }
    let current = survivor_advancement::level(participant)?;
    if current != input.expected_level
        || !(2..=current).contains(&input.level)
        || participant["reference"] != json!(input.reference)
    {
        return Err(Problem::conflict(
            "La stampa o il livello del sopravvissuto è cambiato.",
        ));
    }
    let mut choices = selections(participant)?;
    if choices.iter().any(|selection| {
        selection.level == input.level
            || std::mem::discriminant(&selection.choice) == std::mem::discriminant(&input.choice)
    }) {
        return Err(Problem::conflict(
            "Il livello o il talento è già stato scelto.",
        ));
    }
    let printed = library::stat_block(tx, scope.campaign, scope.actor, &input.reference).await?;
    if !declared(&printed)? {
        return Err(Problem::conflict(
            "La stampa corrente non dichiara questi talenti.",
        ));
    }
    let recorded = Selection {
        level: input.level,
        choice: input.choice,
    };
    let mut block = participant["statBlock"].clone();
    apply_choice(&mut block, &recorded.choice)?;
    choices.push(recorded.clone());
    choices.sort_by_key(|selection| selection.level);
    let participant = stored.enc.participant_mut(input.participant_id)?;
    for group in ["saves", "skills"] {
        if let Some(value) = block.get(group) {
            participant["statBlock"][group] = value.clone();
        }
    }
    participant[STATE] = json!(choices);
    rules::advance_action_revision(participant)?;
    Ok(json!({"reference":input.reference,"recorded":recorded,"_dmDetails":true}))
}
