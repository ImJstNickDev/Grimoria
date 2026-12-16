use grimoria_compendium::builder::Ability;

use super::{model::Reference, *};

pub(super) const STATE: &str = "survivorTalentChoices";
const DECLARATION: &str = "survivorProficiencyTalents";

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
enum Kind {
    SavingThrow,
    Skill,
}

impl Kind {
    fn maximum(self) -> u8 {
        match self {
            Self::SavingThrow => 6,
            Self::Skill => 18,
        }
    }

    fn resolve(self, raw: &str) -> Option<(String, &'static str)> {
        match self {
            Self::SavingThrow => {
                let ability: Ability = serde_json::from_value(json!(raw)).ok()?;
                Some((ability.key().to_owned(), ability.key()))
            }
            Self::Skill => {
                let ability = game::transformation::skill_ability(raw)?;
                Some((raw.replace('-', " "), ability))
            }
        }
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
struct Alternative {
    label: String,
    kind: Kind,
    count: u8,
}

#[derive(Debug, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Profile {
    version: u8,
    proficiency_bonus: u8,
    alternatives: BTreeMap<String, Alternative>,
}

impl Profile {
    fn read(block: &Value) -> Result<Option<Self>> {
        let Some(declaration) = block.get(DECLARATION) else {
            return Ok(None);
        };
        let profile: Self =
            serde_json::from_value(declaration.clone()).map_err(|_| Problem::internal())?;
        if profile.version != 1
            || !(2..=6).contains(&profile.proficiency_bonus)
            || !(1..=8).contains(&profile.alternatives.len())
            || profile.alternatives.values().any(|option| {
                option.label.is_empty()
                    || option.label.chars().count() > 80
                    || !(1..=option.kind.maximum()).contains(&option.count)
            })
        {
            return Err(Problem::internal());
        }
        Ok(Some(profile))
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Selection {
    level: u8,
    choice_id: String,
    proficiencies: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Input {
    participant_id: Uuid,
    reference: Reference,
    expected_level: u8,
    level: u8,
    choice_id: String,
    proficiencies: Vec<String>,
}

fn selections(participant: &Value) -> Result<Vec<Selection>> {
    participant
        .get(STATE)
        .map(|value| serde_json::from_value(value.clone()).map_err(|_| Problem::internal()))
        .transpose()
        .map(Option::unwrap_or_default)
}

pub(super) fn view(participant: &Value) -> Result<Option<Value>> {
    let Some(profile) = Profile::read(&participant["statBlock"])? else {
        return Ok(None);
    };
    if survivor_advancement::view(participant)?.is_none() {
        return Ok(None);
    }
    let level = survivor_advancement::level(participant)?;
    let choices = selections(participant)?;
    let open: Vec<_> = (2..=level)
        .filter(|level| choices.iter().all(|selection| selection.level != *level))
        .collect();
    let options: Vec<_> = profile
        .alternatives
        .iter()
        .filter(|(id, _)| choices.iter().all(|selection| selection.choice_id.as_str() != id.as_str()))
        .map(|(id, option)| json!({"id":id,"label":option.label,"kind":option.kind,"count":option.count}))
        .collect();
    let previous = choices
        .iter()
        .map(|choice| {
            let option = profile
                .alternatives
                .get(&choice.choice_id)
                .ok_or_else(Problem::internal)?;
            Ok(
                json!({"level":choice.level,"choiceId":choice.choice_id,"label":option.label,
                "kind":option.kind,"proficiencies":choice.proficiencies}),
            )
        })
        .collect::<Result<Vec<_>>>()?;
    Ok(Some(
        json!({"choices":previous,"options":options,"openLevels":open}),
    ))
}

fn grant(
    block: &mut Value,
    kind: Kind,
    value: &str,
    ability: &str,
    proficiency_bonus: u8,
) -> Result<()> {
    let score = block["abilities"][ability]
        .as_i64()
        .filter(|score| (1..=30).contains(score))
        .ok_or_else(Problem::internal)?;
    let bonus = (score - 10).div_euclid(2) + i64::from(proficiency_bonus);
    let (group, key) = match kind {
        Kind::SavingThrow => ("saves", "ability"),
        Kind::Skill => ("skills", "name"),
    };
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
        || survivor_advancement::view(participant)?.is_none()
    {
        return Err(Problem::conflict("Il profilo non ammette questa scelta."));
    }
    let Some(profile) = Profile::read(&participant["statBlock"])? else {
        return Err(Problem::conflict("Il profilo non dichiara questi talenti."));
    };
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
    if choices
        .iter()
        .any(|selection| selection.level == input.level || selection.choice_id == input.choice_id)
    {
        return Err(Problem::conflict(
            "Il livello o il talento è già stato scelto.",
        ));
    }
    let alternative = profile
        .alternatives
        .get(&input.choice_id)
        .ok_or_else(|| Problem::bad("Scegli un talento dichiarato dal profilo."))?;
    let unique: BTreeSet<_> = input.proficiencies.iter().collect();
    if input.proficiencies.len() != usize::from(alternative.count)
        || unique.len() != input.proficiencies.len()
    {
        return Err(Problem::bad(
            "Indica il numero richiesto di competenze distinte.",
        ));
    }
    let values = input
        .proficiencies
        .iter()
        .map(|value| {
            alternative
                .kind
                .resolve(value)
                .ok_or_else(|| Problem::bad("La competenza non appartiene alla scelta dichiarata."))
        })
        .collect::<Result<Vec<_>>>()?;
    let printed = library::stat_block(tx, scope.campaign, scope.actor, &input.reference).await?;
    if Profile::read(&printed)?.as_ref() != Some(&profile) {
        return Err(Problem::conflict(
            "La dichiarazione dei talenti della stampa è cambiata.",
        ));
    }
    let recorded = Selection {
        level: input.level,
        choice_id: input.choice_id,
        proficiencies: input.proficiencies,
    };
    let mut block = participant["statBlock"].clone();
    for (name, ability) in values {
        grant(
            &mut block,
            alternative.kind,
            &name,
            ability,
            profile.proficiency_bonus,
        )?;
    }
    choices.push(recorded.clone());
    choices.sort_by_key(|selection| selection.level);
    let participant = stored.enc.participant_mut(input.participant_id)?;
    participant["statBlock"] = block;
    participant[STATE] = json!(choices);
    rules::advance_action_revision(participant)?;
    Ok(json!({"reference":input.reference,"recorded":recorded,"_dmDetails":true}))
}
