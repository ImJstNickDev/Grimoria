use std::collections::{BTreeMap, BTreeSet};

use super::{BonusDie, CheckScope, DbJson, Result, Tx, Uuid, Value, game, json};
use game::effects::{consume_next_physical_dice, next_physical_dice};

pub(super) fn eligible(
    kind: &str,
    pending: bool,
    automatic_failure: bool,
    concentration: bool,
) -> Option<CheckScope> {
    (kind == "save" && pending && !automatic_failure).then_some(if concentration {
        CheckScope::Concentration
    } else {
        CheckScope::Save
    })
}

pub(super) async fn target_save(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    roll: Uuid,
    character: Uuid,
) -> Result<bool> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS(SELECT FROM grimoria.narrative_roll_targets t
         JOIN grimoria.narrative_rolls r ON r.id=t.roll_id
         WHERE (t.campaign_id,t.roll_id,t.character_id)=($1,$2,$3)
           AND r.kind='save')",
    )
    .bind(campaign)
    .bind(roll)
    .bind(character)
    .fetch_one(&mut **tx)
    .await?)
}

pub(super) async fn linked_magic_save(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    roll: Uuid,
    character: Uuid,
) -> Result<bool> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS(SELECT FROM grimoria.game_events
         WHERE campaign_id=$1 AND kind='magic.saving_throw_linked'
           AND after_state @> jsonb_build_object('rollId',$2::uuid,'characterId',$3::uuid))",
    )
    .bind(campaign)
    .bind(roll)
    .bind(character)
    .fetch_one(&mut **tx)
    .await?)
}

pub(super) async fn project(tx: &mut Tx<'_>, campaign: Uuid, rolls: &mut [Value]) -> Result<()> {
    let mut recipients = Vec::new();
    let mut characters = BTreeSet::new();
    for roll in rolls {
        let kind = roll["kind"].as_str().unwrap_or_default().to_owned();
        let concentration = roll["reason"] == "concentration";
        let Some(id) = uuid(&roll["id"]) else {
            continue;
        };
        for person in roll["recipients"].as_array_mut().into_iter().flatten() {
            if let Some(effects) = person
                .as_object_mut()
                .and_then(|row| row.remove("_physicalDiceEffects"))
                && let Some(offer) =
                    next_physical_dice(Some(&effects), CheckScope::Concentration, id)?
            {
                person["physicalDice"] = json!(offer);
            }

            if let Some(scope) = eligible(
                &kind,
                person["status"] == "pending",
                person["automaticFailure"] == true,
                concentration,
            ) && let Some(character) = uuid(&person["characterId"])
            {
                characters.insert(character);
                recipients.push((id, character, scope, person));
            }
        }
    }
    if recipients.is_empty() {
        return Ok(());
    }
    // Only read effects for recipients already authorized by the roll projection.
    let states: BTreeMap<Uuid, Option<Value>> = sqlx::query_as(
        "SELECT character_id,state->'effects' FROM grimoria.character_sheets
         WHERE campaign_id=$1 AND character_id=ANY($2)",
    )
    .bind(campaign)
    .bind(characters.into_iter().collect::<Vec<_>>())
    .fetch_all(&mut **tx)
    .await?
    .into_iter()
    .collect();
    for (roll, character, scope, person) in recipients {
        let effects = states.get(&character).and_then(Option::as_ref);
        if let Some(offer) = next_physical_dice(effects, scope, roll)? {
            person["physicalDice"] = json!(offer);
        }
    }
    Ok(())
}

fn uuid(value: &Value) -> Option<Uuid> {
    value.as_str()?.parse().ok()
}

pub(super) struct Roll {
    pub campaign: Uuid,
    pub roll: Uuid,
    pub character: Uuid,
    pub owner: Uuid,
    pub scope: CheckScope,
}

pub(super) async fn confirm(
    tx: &mut Tx<'_>,
    roll: Roll,
    expected_token: Option<&str>,
) -> Result<Vec<BonusDie>> {
    let state: Option<Value> = sqlx::query_scalar(
        "SELECT state FROM grimoria.character_sheets
         WHERE campaign_id=$1 AND character_id=$2 FOR UPDATE",
    )
    .bind(roll.campaign)
    .bind(roll.character)
    .fetch_optional(&mut **tx)
    .await?;
    let mut state = state.unwrap_or_default();
    let dice = consume_next_physical_dice(&mut state, roll.scope, roll.roll, expected_token)?;
    if !dice.is_empty() {
        sqlx::query(
            "UPDATE grimoria.character_sheets SET state=$3,revision=revision+1,updated_at=clock_timestamp()
             WHERE campaign_id=$1 AND character_id=$2",
        )
        .bind(roll.campaign)
        .bind(roll.character)
        .bind(DbJson(state))
        .execute(&mut **tx)
        .await?;
        game::changed_for_character(tx, roll.campaign, roll.owner, "character.sheet_changed")
            .await?;
    }
    Ok(dice)
}

pub(super) async fn record(
    tx: &mut Tx<'_>,
    roll: Uuid,
    character: Uuid,
    dice: &[BonusDie],
) -> Result<()> {
    // The total already includes these dice, just as it includes repeatable bonus dice.
    sqlx::query(
        "UPDATE grimoria.narrative_roll_targets SET bonus_dice=bonus_dice || $3::jsonb
         WHERE (roll_id,character_id)=($1,$2)",
    )
    .bind(roll)
    .bind(character)
    .bind(DbJson(dice))
    .execute(&mut **tx)
    .await?;
    Ok(())
}
