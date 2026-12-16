//! Individual Expert Sidekicks advance through their existing Combat participation.

use super::{
    model::{self, Phase, Reference, uid},
    *,
};
use game::{BonusActionCapability, BonusActionOption};
use grimoria_compendium::rules::BonusActionOptions;

const EXPERT: &str = "class.tasha.expert-sidekick";
const SIDEKICK: &str = "sidekick";

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct Sidekick {
    class_source: Reference,
    level: u8,
    hit_dice: HitDice,
    spoken_language: String,
    features: Vec<Reference>,
}

#[derive(Deserialize, Serialize)]
struct HitDice {
    count: u32,
    sides: u8,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Adoption {
    participant_id: Uuid,
    class_source: Reference,
    spoken_language: String,
    group_level: u8,
    confirm_friendship: bool,
    confirm_speech: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Advancement {
    participant_id: Uuid,
    expected_level: u8,
    group_level: u8,
    hit_die_roll: u8,
}

pub(super) fn adopted(participant: &Value) -> bool {
    participant
        .get(SIDEKICK)
        .is_some_and(|state| !state.is_null())
}

fn current(participant: &Value) -> Result<Option<Sidekick>> {
    participant
        .get(SIDEKICK)
        .filter(|state| !state.is_null())
        .map(|value| serde_json::from_value(value.clone()).map_err(|_| Problem::internal()))
        .transpose()
}

async fn features(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    source: &Reference,
    level: u8,
) -> Result<Vec<Reference>> {
    let rows: Vec<(Uuid, String, i32)> = sqlx::query_as(
        "SELECT DISTINCT f.release_id,f.entry_id,f.revision
         FROM grimoria.campaign_catalog_entries progress
         JOIN grimoria.catalog_releases pack ON pack.id=progress.release_id
         CROSS JOIN LATERAL jsonb_array_elements(progress.entry#>'{data,levels}') WITH ORDINALITY AS lvl(value, idx)
         CROSS JOIN LATERAL jsonb_array_elements(lvl.value->'features') WITH ORDINALITY AS feat(value, idx)
         JOIN grimoria.catalog_relations edge ON (edge.release_id,edge.entry_id,edge.kind)=
             (progress.release_id,progress.entry_id,format('/levels/%s/features/%s/target',lvl.idx-1,feat.idx-1))
         JOIN grimoria.catalog_entries f ON (f.release_id,f.entry_id)=(edge.target_release_id,edge.target_entry_id)
         WHERE (progress.campaign_id,progress.release_id,progress.entry_id,progress.revision)=($1,$2,$3,$4)
           AND pack.pack_id='official.tasha' AND pack.campaign_id IS NULL AND NOT pack.homebrew
           AND progress.kind='class' AND f.kind='feature' AND (lvl.value->>'level')::integer <= $5
           AND progress.entry#>'{data,levels}' @> jsonb_build_array(jsonb_build_object('level',$5::int))
         ORDER BY f.entry_id,f.revision,f.release_id",
    ).bind(campaign).bind(source.release_id).bind(&source.entry_id).bind(source.revision)
        .bind(i32::from(level)).fetch_all(&mut **tx).await?;
    if rows.is_empty() {
        return Err(Problem::conflict(
            "La progressione Expert autorizzata non è disponibile.",
        ));
    }
    Ok(rows
        .into_iter()
        .map(|(release_id, entry_id, revision)| Reference {
            release_id,
            entry_id,
            revision,
        })
        .collect())
}

fn eligible_participant(row: &Value) -> Result<Reference> {
    if !matches!(row["kind"].as_str(), Some("ally" | "neutral" | "enemy"))
        || uid(row, "summonId").is_some()
        || game::transformation::object::is_effective(row)
        || row["transformation"].is_object() && row["transformation"]["suspended"].is_null()
        || row["dead"] == true
        || row["life"] == "dead"
        || !suppression::present(row)
    {
        return Err(Problem::conflict(
            "Seleziona una creatura ordinaria dell’incontro.",
        ));
    }
    row.get("reference")
        .filter(|value| !value.is_null())
        .map(|value| model::decode(value.clone()))
        .transpose()?
        .ok_or_else(|| {
            Problem::conflict("La creatura deve avere un profilo Compendium verificabile.")
        })
}

fn constitution_modifier(block: &Value) -> Result<i64> {
    block["abilities"]["con"]
        .as_i64()
        .filter(|score| (1..=30).contains(score))
        .map(|constitution| (constitution - 10).div_euclid(2))
        .ok_or_else(|| {
            Problem::conflict("Il profilo base deve indicare la Costituzione del compagno.")
        })
}

pub(super) async fn command(
    tx: &mut Tx<'_>,
    scope: &Scope<'_>,
    stored: &mut Stored,
    kind: &str,
    payload: &Value,
) -> Result<Value> {
    if !scope.actor.is_dm {
        return Err(Problem::forbidden());
    }
    if stored.enc.phase != Phase::Preparation {
        return Err(Problem::conflict(
            "Registra la progressione del compagno durante la preparazione dell’incontro.",
        ));
    }
    let participant = model::required(payload, "participantId")?;
    if bound_creature_calls::has_custody(tx, stored.enc.id, participant).await? {
        return Err(Problem::conflict(
            "Le creature con un richiamo legato seguono il proprio servizio.",
        ));
    }
    let row = stored.enc.participant(participant)?;
    let base = eligible_participant(row)?;
    match kind {
        "adoptSidekick" => adopt(tx, scope, stored, base, model::decode(payload.clone())?).await,
        "advanceSidekick" => {
            advance(tx, scope, stored, base, model::decode(payload.clone())?).await
        }
        _ => Err(Problem::bad(
            "Comando di progressione del compagno non valido.",
        )),
    }
}

async fn adopt(
    tx: &mut Tx<'_>,
    scope: &Scope<'_>,
    stored: &mut Stored,
    base: Reference,
    input: Adoption,
) -> Result<Value> {
    let row = stored.enc.participant(input.participant_id)?;
    if adopted(row) || row["creatureProgression"].is_object() {
        return Err(Problem::conflict(
            "La creatura ha già una progressione registrata.",
        ));
    }
    if input.class_source.entry_id != EXPERT
        || input.group_level != 1
        || !input.confirm_friendship
        || !input.confirm_speech
    {
        return Err(Problem::bad(
            "Per adottare un Expert conferma la lingua parlata, la fiducia e il livello medio 1 del gruppo.",
        ));
    }
    let block = library::stat_block(tx, scope.campaign, scope.actor, &base).await?;
    if !block["challenge"]
        .as_f64()
        .is_some_and(|cr| (0.0..=0.5).contains(&cr))
    {
        return Err(Problem::conflict(
            "Il profilo base del compagno deve avere GS pari a 1/2 o inferiore.",
        ));
    }
    if !block["languages"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|entry| entry["target"] == input.spoken_language)
    {
        return Err(Problem::conflict(
            "Seleziona una lingua parlata riportata nel profilo base.",
        ));
    }
    let hit_dice: HitDice = model::decode(block["hitDice"].clone())?;
    constitution_modifier(&block)?;
    if hit_dice.count == 0
        || hit_dice.sides < 2
        || !block["hitPoints"].as_u64().is_some_and(|hp| hp > 0)
        || !row["maxHp"]
            .as_u64()
            .is_some_and(|hp| (1..=1_000_000).contains(&hp))
    {
        return Err(Problem::conflict(
            "Il profilo base deve indicare PF e Dadi Vita.",
        ));
    }
    let sidekick = Sidekick {
        features: features(tx, scope.campaign, &input.class_source, 1).await?,
        class_source: input.class_source,
        level: 1,
        hit_dice,
        spoken_language: input.spoken_language,
    };
    let row = stored.enc.participant_mut(input.participant_id)?;
    write_progression(row, &sidekick)?;
    Ok(json!({"participantId":input.participant_id,"level":1,"_dmDetails":true}))
}

async fn advance(
    tx: &mut Tx<'_>,
    scope: &Scope<'_>,
    stored: &mut Stored,
    base: Reference,
    input: Advancement,
) -> Result<Value> {
    let row = stored.enc.participant(input.participant_id)?;
    let mut sidekick = current(row)?.ok_or_else(Problem::missing)?;
    if sidekick.level != 1 || input.expected_level != sidekick.level || input.group_level != 2 {
        return Err(Problem::conflict(
            "Conferma il passaggio del livello medio del gruppo da 1 a 2.",
        ));
    }
    if !(1..=sidekick.hit_dice.sides).contains(&input.hit_die_roll) {
        return Err(Problem::bad(
            "Indica un risultato valido del Dado Vita del profilo base.",
        ));
    }
    let block = library::stat_block(tx, scope.campaign, scope.actor, &base).await?;
    let gained = (i64::from(input.hit_die_roll) + constitution_modifier(&block)?).max(1);
    let maximum = row["maxHp"]
        .as_i64()
        .filter(|total| (1..=1_000_000 - gained).contains(total))
        .ok_or_else(|| {
            Problem::conflict("I PF massimi del compagno non possono essere aggiornati.")
        })?
        + gained;
    sidekick.features = features(tx, scope.campaign, &sidekick.class_source, 2).await?;
    sidekick.hit_dice.count = sidekick
        .hit_dice
        .count
        .checked_add(1)
        .ok_or_else(Problem::internal)?;
    sidekick.level = 2;
    let row = stored.enc.participant_mut(input.participant_id)?;
    row["maxHp"] = json!(maximum);
    write_progression(row, &sidekick)?;
    Ok(
        json!({"participantId":input.participant_id,"level":2,"hitDieRoll":input.hit_die_roll,
        "maximumHitPointsIncrease":gained,"_dmDetails":true}),
    )
}

fn write_progression(row: &mut Value, sidekick: &Sidekick) -> Result<()> {
    row[SIDEKICK] = serde_json::to_value(sidekick).map_err(|_| Problem::internal())?;
    row["creatureProgression"] = json!({"source":sidekick.class_source,"level":sidekick.level});
    rules::advance_action_revision(row)
}

pub(super) async fn bonus_options(tx: &mut Tx<'_>, row: &Value) -> Result<Vec<BonusActionOption>> {
    let Some(sidekick) = current(row)? else {
        return Ok(Vec::new());
    };
    let sources: Vec<Value> = sqlx::query_scalar(
        "SELECT e.entry#>'{data,bonusActionOptions}'
         FROM unnest($1::uuid[],$2::text[],$3::int[]) AS pins(release_id,entry_id,revision)
         JOIN grimoria.catalog_entries e USING(release_id,entry_id,revision)
         WHERE e.kind='feature' AND e.entry#>'{data,bonusActionOptions}' IS NOT NULL",
    )
    .bind(
        sidekick
            .features
            .iter()
            .map(|r| r.release_id)
            .collect::<Vec<_>>(),
    )
    .bind(
        sidekick
            .features
            .iter()
            .map(|r| &r.entry_id)
            .collect::<Vec<_>>(),
    )
    .bind(
        sidekick
            .features
            .iter()
            .map(|r| r.revision)
            .collect::<Vec<_>>(),
    )
    .fetch_all(&mut **tx)
    .await?;
    let dash = BonusActionCapability::Dash;
    for value in sources {
        let options: BonusActionOptions =
            serde_json::from_value(value).map_err(|_| Problem::internal())?;
        if options
            .into_actions()
            .map_err(Problem::conflict)?
            .contains(&dash)
        {
            return Ok(vec![BonusActionOption {
                label: "Scatto · Privilegio del compagno".into(),
                capabilities: vec![dash],
            }]);
        }
    }
    Ok(Vec::new())
}
