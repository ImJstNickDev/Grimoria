use std::collections::BTreeSet;

use axum::http::HeaderMap;
use grimoria_compendium::builder::{EntryRef, RuntimeStatistics};
use serde::Serialize;
use serde_json::Value;
use sqlx::{PgPool, Postgres, Transaction};
use time::OffsetDateTime;
use uuid::Uuid;

use super::{catalog::ResolvedEntry, lifecycle, projection};
use crate::platform::{
    Problem, Result, auth::authenticate_in, campaigns::role_in, game::BonusActionOption,
    options::require_module_tx,
};

pub(super) struct Viewer {
    pub account: Uuid,
    pub is_dm: bool,
}

pub(super) async fn context<'a>(
    pool: &'a PgPool,
    headers: &HeaderMap,
    campaign: Uuid,
) -> Result<(Transaction<'a, Postgres>, Viewer)> {
    let pool_phase = super::performance::phase("pool");
    let mut tx = pool.begin().await?;
    drop(pool_phase);
    let _access = super::performance::phase("access");
    let actor = authenticate_in(&mut tx, headers).await?;
    let is_dm = role_in(&mut tx, campaign, actor.id).await? == "dm";
    require_module_tx(&mut tx, campaign, "character-builder").await?;
    Ok((
        tx,
        Viewer {
            account: actor.id,
            is_dm,
        },
    ))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Sheet {
    pub id: Uuid,
    pub account_id: Uuid,
    pub name: String,
    pub status: String,
    pub mode: String,
    pub revision: i32,
    pub build: Value,
    pub state: Value,
    pub evaluation: Option<Value>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub mechanics_suspended: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub can_archive_for_catalog_review: bool,
    pub runtime_statistics: RuntimeStatistics,
    #[serde(skip_serializing_if = "Option::is_none")]
    effective_proficiencies: Option<Value>,
    spellcasting: Vec<Spellcasting>,
    pub references: Vec<SheetReference>,
    history: Vec<History>,
    pub lifecycle: lifecycle::Lifecycle,
}

#[derive(Serialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub(in crate::platform) struct SheetReference {
    pub pack_id: String,
    pub pack_version: String,
    pub entry_id: String,
    pub release_id: Uuid,
    pub revision: i32,
    pub name: String,
    pub source_name: String,
    pub kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub proficiency_category: Option<String>,
    #[serde(skip)]
    pub equipment_data: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spell_level: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub casting_ability: Option<String>,
    pub casting_pact: bool,
    #[serde(skip)]
    pub species_movement: Option<Value>,
    #[serde(skip)]
    pub species_sizes: Option<Vec<String>>,
    #[serde(skip)]
    pub class_saves: Option<Vec<String>>,
    #[serde(skip)]
    pub unattuned_item_charges: Option<Value>,
    #[serde(skip)]
    pub resource_full_recovery: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Spellcasting {
    reference: EntryRef,
    name: String,
    ability: String,
    ability_name: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    attack_bonus: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    save_dc: Option<f64>,
}

fn spellcasting(
    build: &Value,
    mode: &str,
    evaluation: Option<&Value>,
    statistics: &RuntimeStatistics,
    references: &[SheetReference],
) -> Vec<Spellcasting> {
    let class_references: BTreeSet<EntryRef> = build["classes"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|row| serde_json::from_value(row.clone()).ok())
        .collect();
    let granted_entries: BTreeSet<EntryRef> = evaluation
        .and_then(|report| report["grants"].as_array())
        .into_iter()
        .flatten()
        .filter_map(|row| serde_json::from_value(row["benefit"]["entry"].clone()).ok())
        .collect();
    let proficiency = statistics
        .values
        .get("proficiency.bonus")
        .map(|stat| stat.value);
    references
        .iter()
        .filter_map(|pin| {
            let ability = pin.casting_ability.as_deref()?;
            let ability_name = match ability {
                "str" => "Forza",
                "dex" => "Destrezza",
                "con" => "Costituzione",
                "int" => "Intelligenza",
                "wis" => "Saggezza",
                "cha" => "Carisma",
                _ => return None,
            };
            let reference = EntryRef {
                pack_id: pin.pack_id.clone(),
                pack_version: pin.pack_version.clone(),
                entry_id: pin.entry_id.clone(),
                revision: pin.revision,
            };
            if !(mode == "transcription"
                || class_references.contains(&reference)
                || (pin.kind == "subclass" && granted_entries.contains(&reference)))
            {
                return None;
            }
            let attack_bonus = statistics
                .values
                .get(&format!("ability.{ability}.modifier"))
                .zip(proficiency)
                .map(|(modifier, proficiency)| modifier.value + proficiency);
            Some(Spellcasting {
                reference,
                name: pin.name.clone(),
                ability: ability.to_owned(),
                ability_name,
                attack_bonus,
                save_dc: attack_bonus.map(|bonus| 8.0 + bonus),
            })
        })
        .collect()
}

#[derive(Serialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
struct History {
    revision: i32,
    actor_id: Uuid,
    action: String,
    details: Value,
    #[serde(with = "time::serde::rfc3339")]
    created_at: OffsetDateTime,
}

pub(super) async fn sheet(
    tx: &mut Transaction<'_, Postgres>,
    campaign: Uuid,
    account: Uuid,
    is_dm: bool,
    character: Uuid,
) -> Result<Sheet> {
    let (id, name, status, account_id, mode, revision, mut build, mut state, mut evaluation, scoped): (
        Uuid,
        String,
        String,
        Uuid,
        String,
        i32,
        Value,
        Value,
        Option<Value>,
        bool,
    ) = sqlx::query_as(
        "SELECT c.id,c.name,c.status,s.account_id,s.mode,s.revision,s.build,s.state,s.evaluation,
           EXISTS (SELECT FROM grimoria.catalog_references p JOIN grimoria.catalog_entries e USING(release_id,entry_id,revision)
                   WHERE p.campaign_id=s.campaign_id AND p.character_id=s.character_id AND e.operational)
        FROM grimoria.characters c
        JOIN grimoria.character_sheets s ON c.campaign_id=s.campaign_id AND c.id=s.character_id
        WHERE s.campaign_id=$1 AND s.character_id=$2 AND ($4 OR s.account_id=$3)
        FOR SHARE OF c,s",
    )
    .bind(campaign)
    .bind(character)
    .bind(account)
    .bind(is_dm)
    .fetch_one(&mut **tx)
    .await?;
    let references = sheet_references(tx, campaign, account, is_dm, character).await?;
    let mut history: Vec<History> = sqlx::query_as(
        "SELECT revision,actor_id,action,details,created_at FROM grimoria.character_sheet_history
        WHERE campaign_id=$1 AND character_id=$2 ORDER BY revision",
    )
    .bind(campaign)
    .bind(character)
    .fetch_all(&mut **tx)
    .await?;
    if let Some(report) = &mut evaluation
        && scoped
    {
        let access = projection::acquired_grants(tx, campaign, account, is_dm, character).await?;
        access.redact(report);
        for event in &mut history {
            access.redact(&mut event.details);
        }
    }
    let lifecycle = lifecycle::view(tx, character).await?;
    let profile = super::profile::take_from_build(&mut build);
    let viewer = crate::platform::game::enroll(tx, campaign, account, is_dm).await?;
    let conflicts = crate::platform::catalog::provenance::conflicts(tx, campaign).await?;
    let mechanics_suspended = !conflicts.is_empty();
    let inventory = crate::platform::game::equipment::sheet_items(tx, campaign, character).await?;
    let (inventory_active, gear) = if mechanics_suspended {
        (false, Vec::new())
    } else {
        crate::platform::game::equipment::combat_items(
            tx,
            campaign,
            &viewer,
            character,
            &state,
            &build,
            &references,
            &inventory,
        )
        .await?
    };
    crate::platform::game::equipment::project_owned_items(
        tx, campaign, &viewer, character, &mut state, &inventory,
    )
    .await?;
    let mut runtime_statistics = RuntimeStatistics::default();
    if !mechanics_suspended {
        crate::platform::game::transformation::hydrate_defenses_for_projection(
            tx, campaign, character, &mut state,
        )
        .await?;
        runtime_statistics = statistics_with_gear(
            &mode,
            &build,
            &state,
            evaluation.as_ref(),
            &references,
            inventory_active,
            &gear,
        )?;
        crate::platform::game::effects::apply_statistics(
            &mut runtime_statistics,
            &state,
            &references,
        )?;
    }
    if let Some(applied) = evaluation
        .as_mut()
        .and_then(|report| report.pointer_mut("/armorClassPolicy/appliedValue"))
        && applied.is_number()
        && let Some(armor) = runtime_statistics.values.get("armor.class")
        && applied.as_f64() != Some(armor.value)
    {
        *applied = serialize(armor.value)?;
    }
    let training = if !mechanics_suspended && state.get("restProficiencyChoices").is_some() {
        evaluation
            .as_ref()
            .map(|report| crate::platform::game::effective_training(&state, report, &references))
    } else {
        None
    };
    if let Some(report) = &mut evaluation {
        // The acquired selection is needed for runtime training. Candidate lists
        // remain private, including during reference visibility resolution.
        for field in ["choices", "replacements"] {
            report[field] = Value::Array(Vec::new());
        }
    }
    omit_advancement_training(&mut state);
    let projection = projection::visible(
        tx,
        campaign,
        account,
        is_dm,
        Some(character),
        [&build, &state]
            .into_iter()
            .chain(evaluation.iter())
            .chain(history.iter().map(|event| &event.details)),
        &references,
    )
    .await?;
    projection.redact_runtime_statistics(&mut runtime_statistics);
    let effective_proficiencies = training.map(|training| {
        let mut projected = serde_json::json!({"stats":{"proficiencies":training}});
        projection.redact_report(&mut projected);
        std::mem::take(&mut projected["stats"]["proficiencies"])
    });
    // Price and currency dependencies are projected on the quote itself.
    let mechanics = evaluation
        .as_ref()
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
        .filter_map(|(key, value)| (key != "shop").then_some(value));
    let restricts_build = projection.restricts_any(std::iter::once(&build).chain(mechanics));
    projection.redact(&mut build);
    if let Some(profile) = profile {
        build["profile"] = profile;
    }
    if !mechanics_suspended {
        crate::platform::game::effects::exhaustion::project_hit_points(&mut state)?;
    }
    crate::platform::game::transformation::project(&mut state, &references)?;
    projection.redact(&mut state);
    crate::platform::game::effects::redact_turn_anchors(&mut state);
    if let Some(report) = &mut evaluation {
        if restricts_build {
            report["retainedChoices"] = Value::Object(Default::default());
            report["retainedReplacements"] = Value::Object(Default::default());
            build["choices"] = Value::Object(Default::default());
            build["replacements"] = Value::Object(Default::default());
        }
        projection.redact_report(report);
    }
    for event in &mut history {
        if let Some(shop) = event.details.get("startingShop")
            && projection.restricts_any([shop])
            && let Some(details) = event.details.as_object_mut()
        {
            details.remove("startingShop");
        }
        projection.redact(&mut event.details);
        if event.action.starts_with("character.effect_") {
            for field in ["before", "after"] {
                if let Some(effect) = event.details.get_mut(field) {
                    crate::platform::game::effects::redact_turn_anchor(effect);
                }
            }
        }
    }
    let spellcasting = spellcasting(
        &build,
        &mode,
        evaluation.as_ref(),
        &runtime_statistics,
        &references,
    );
    Ok(Sheet {
        id,
        name,
        status,
        account_id,
        mode,
        revision,
        build,
        state,
        evaluation,
        mechanics_suspended,
        can_archive_for_catalog_review: is_dm
            && conflicts
                .iter()
                .any(|row| row.character_id == Some(character)),
        runtime_statistics,
        effective_proficiencies,
        spellcasting,
        references,
        history,
        lifecycle,
    })
}

pub(in crate::platform) fn statistics_with_gear(
    mode: &str,
    build: &Value,
    state: &Value,
    evaluation: Option<&Value>,
    references: &[SheetReference],
    inventory_active: bool,
    gear: &[crate::platform::game::equipment::CombatItem],
) -> Result<RuntimeStatistics> {
    use crate::platform::game::equipment;
    let operational_build = inventory_active.then(|| equipment::effective_build(build, gear));
    let mut statistics = super::runtime_statistics::project(
        mode,
        operational_build.as_ref().unwrap_or(build),
        state,
        evaluation,
        references,
    );
    crate::platform::game::transformation::apply_statistics(&mut statistics, state)?;
    if inventory_active
        || (build["equipped"].as_array().is_none_or(Vec::is_empty)
            && !crate::platform::game::effects::armor_formulas(state).is_empty())
    {
        equipment::apply_statistics(&mut statistics, gear, evaluation, build, state, references);
    }
    Ok(statistics)
}

pub(in crate::platform) struct CombatRuntime {
    pub statistics: RuntimeStatistics,
    pub state: Value,
    pub report: Option<Value>,
    pub references: Vec<SheetReference>,
    pub bonus_options: Vec<BonusActionOption>,
    pub movement_without_effects: Option<f64>,
    pub revision: i32,
    pub playable: bool,
    contextual_armor_bonus: Option<i32>,
}

pub(in crate::platform) async fn combat_runtime(
    tx: &mut Transaction<'_, Postgres>,
    campaign: Uuid,
    actor: &crate::platform::game::GameActor,
    character: Uuid,
    write: bool,
) -> Result<Option<CombatRuntime>> {
    load_combat_runtime(tx, campaign, actor, character, write, None).await
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::platform) struct ContextualArmorClass {
    value: f64,
    bonus: i32,
}

pub(in crate::platform) async fn attack_armor_context(
    tx: &mut Transaction<'_, Postgres>,
    campaign: Uuid,
    actor: &crate::platform::game::GameActor,
    character: Uuid,
    mode: grimoria_compendium::rules::AttackMode,
    shield_held: Option<bool>,
) -> Result<Option<ContextualArmorClass>> {
    match require_module_tx(tx, campaign, "character-builder").await {
        Ok(()) => (),
        Err(problem) if problem.status.as_u16() == 404 => return Ok(None),
        Err(problem) => return Err(problem),
    }
    let runtime = load_combat_runtime(
        tx,
        campaign,
        actor,
        character,
        false,
        Some((mode, shield_held)),
    )
    .await?;
    Ok(runtime.and_then(|runtime| {
        Some(ContextualArmorClass {
            value: runtime.statistics.values.get("armor.class")?.value,
            bonus: runtime.contextual_armor_bonus?,
        })
    }))
}

async fn load_combat_runtime(
    tx: &mut Transaction<'_, Postgres>,
    campaign: Uuid,
    actor: &crate::platform::game::GameActor,
    character: Uuid,
    write: bool,
    attack: Option<(grimoria_compendium::rules::AttackMode, Option<bool>)>,
) -> Result<Option<CombatRuntime>> {
    use crate::platform::game::equipment;
    let lock = if write {
        "FOR UPDATE OF c, s"
    } else {
        "FOR SHARE OF c, s"
    };
    let record: Option<(String, Value, Value, Option<Value>, i32, bool, bool)> =
        sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "SELECT s.mode,s.build,s.state,s.evaluation,s.revision,
            c.status='active' AND COALESCE(l.death_state='alive',true),
            EXISTS (SELECT FROM grimoria.catalog_references p JOIN grimoria.catalog_entries e USING(release_id,entry_id,revision)
                    WHERE p.campaign_id=s.campaign_id AND p.character_id=s.character_id AND e.operational)
         FROM grimoria.character_sheets s
         JOIN grimoria.characters c ON (c.campaign_id,c.id)=(s.campaign_id,s.character_id)
         LEFT JOIN grimoria.character_sheet_lifecycle l ON l.character_id=c.id
         WHERE s.campaign_id=$1 AND c.id=$2 AND ($3 OR s.account_id=$4) {lock}"
        )))
        .bind(campaign)
        .bind(character)
        .bind(actor.is_dm)
        .bind(actor.account_id)
        .fetch_optional(&mut **tx)
        .await?;
    let Some((mode, build, state, mut report, revision, playable, scoped)) = record else {
        return Ok(None);
    };
    if let Some(report) = &mut report
        && scoped
    {
        redact_operational_grants(
            tx,
            campaign,
            actor.account_id,
            actor.is_dm,
            character,
            report,
        )
        .await?;
    }
    let references =
        sheet_references(tx, campaign, actor.account_id, actor.is_dm, character).await?;
    let inventory = equipment::sheet_items(tx, campaign, character).await?;
    let (active, gear) = equipment::combat_items(
        tx,
        campaign,
        actor,
        character,
        &state,
        &build,
        &references,
        &inventory,
    )
    .await?;
    let mut statistics = statistics_with_gear(
        &mode,
        &build,
        &state,
        report.as_ref(),
        &references,
        active,
        &gear,
    )?;
    let contextual_armor_bonus = attack.and_then(|(mode, shield_held)| {
        equipment::apply_attack_defense(
            &mut statistics,
            &gear,
            mode,
            shield_held,
            report.as_ref(),
            &build,
            &state,
        )
    });
    let movement_without_effects = statistics
        .values
        .get("movement.walk")
        .map(|stat| stat.value);
    crate::platform::game::effects::apply_statistics(&mut statistics, &state, &references)?;
    let bonus_options = equipment::bonus_action_options(&gear);
    Ok(Some(CombatRuntime {
        statistics,
        state,
        report,
        references,
        bonus_options,
        movement_without_effects,
        revision,
        playable,
        contextual_armor_bonus,
    }))
}

pub(in crate::platform) async fn sheet_references(
    tx: &mut Transaction<'_, Postgres>,
    campaign: Uuid,
    account: Uuid,
    is_dm: bool,
    character: Uuid,
) -> Result<Vec<SheetReference>> {
    let mut references: Vec<SheetReference> = sqlx::query_as(include_str!("sheet_references.sql"))
        .bind(campaign)
        .bind(account)
        .bind(is_dm)
        .bind(character)
        .fetch_all(&mut **tx)
        .await?;
    for row in &mut references {
        if row.equipment_data.as_ref().is_some_and(|data| {
            grimoria_compendium::builder::is_skill_or_tool_proficiency(&row.kind, data)
        }) {
            row.proficiency_category = Some("tool".to_owned());
        }
    }
    Ok(references)
}

pub(in crate::platform) async fn redact_operational_grants(
    tx: &mut Transaction<'_, Postgres>,
    campaign: Uuid,
    account: Uuid,
    is_dm: bool,
    character: Uuid,
    report: &mut Value,
) -> Result<()> {
    projection::acquired_grants(tx, campaign, account, is_dm, character)
        .await?
        .redact(report);
    Ok(())
}

fn omit_advancement_training(state: &mut Value) {
    if let Some(data) = state.as_object_mut() {
        data.remove(super::REST_PROFICIENCY_ADVANCEMENTS);
    }
}

pub(super) async fn project_state(
    tx: &mut Transaction<'_, Postgres>,
    campaign: Uuid,
    account: Uuid,
    is_dm: bool,
    character: Uuid,
    state: &mut Value,
) -> Result<()> {
    omit_advancement_training(state);
    if let Some(items) = state["items"].as_array_mut() {
        for item in items.iter_mut().filter_map(Value::as_object_mut) {
            item.remove("grantCustody");
        }
    }
    let viewer = crate::platform::game::enroll(tx, campaign, account, is_dm).await?;
    crate::platform::game::equipment::project_sheet_items(tx, campaign, &viewer, character, state)
        .await?;
    let references = sheet_references(tx, campaign, account, is_dm, character).await?;
    crate::platform::game::transformation::project(state, &references)?;
    projection::visible(
        tx,
        campaign,
        account,
        is_dm,
        Some(character),
        [&*state],
        &references,
    )
    .await?
    .redact(state);
    crate::platform::game::effects::redact_turn_anchors(state);
    Ok(())
}

pub(super) async fn pin(
    tx: &mut Transaction<'_, Postgres>,
    campaign: Uuid,
    account: Uuid,
    character: Uuid,
    entry: &ResolvedEntry,
) -> Result<()> {
    pin_reference(
        tx,
        campaign,
        account,
        character,
        entry.release_id,
        &entry.metadata.reference,
    )
    .await
}

pub(in crate::platform) async fn pin_reference(
    tx: &mut Transaction<'_, Postgres>,
    campaign: Uuid,
    account: Uuid,
    character: Uuid,
    release_id: Uuid,
    reference: &EntryRef,
) -> Result<()> {
    sqlx::query(
        "INSERT INTO grimoria.catalog_references
            (id,campaign_id,account_id,character_id,consumer,release_id,entry_id,revision)
        VALUES ($1,$2,$3,$4,$5,$6,$7,$8)
        ON CONFLICT (character_id,release_id,entry_id,revision) DO NOTHING",
    )
    .bind(Uuid::new_v4())
    .bind(campaign)
    .bind(account)
    .bind(character)
    .bind(format!("character:{character}"))
    .bind(release_id)
    .bind(&reference.entry_id)
    .bind(reference.revision)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

pub(in crate::platform) async fn append_history(
    tx: &mut Transaction<'_, Postgres>,
    campaign: Uuid,
    character: Uuid,
    revision: i32,
    actor: Uuid,
    action: &str,
    details: Value,
) -> Result<()> {
    sqlx::query(
        "INSERT INTO grimoria.character_sheet_history
            (campaign_id,character_id,revision,actor_id,action,details)
        VALUES ($1,$2,$3,$4,$5,$6)",
    )
    .bind(campaign)
    .bind(character)
    .bind(revision)
    .bind(actor)
    .bind(action)
    .bind(details)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

pub(super) fn serialize(value: impl Serialize) -> Result<Value> {
    serde_json::to_value(value).map_err(|_| Problem::internal())
}
