use super::*;
use grimoria_compendium::magic::{Alteration, DamageRoll, PhysicalDie, Roll};

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Replacement {
    index: usize,
    value: u8,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct PhysicalResult {
    pub total: i32,
    pub target_index: Option<usize>,
    pub result_kind: Option<String>,
    #[serde(default)]
    pub dice: Vec<PhysicalDie>,
    #[serde(default)]
    pub damage_components: Vec<damage::ComponentResult>,
    #[serde(default)]
    pub missed: bool,
}

pub(super) fn record(
    snapshot: &Value,
    targets: usize,
    previous: Option<&Value>,
    report: &PhysicalResult,
) -> Result<Value> {
    let total = report.total;
    if report.target_index.is_some_and(|i| i >= targets) || !(-100_000..=100_000).contains(&total) {
        return Err(Problem::bad("Bersaglio o totale del risultato non valido."));
    }
    let formula: Option<Roll> = serde_json::from_value(snapshot["option"]["formula"].clone())
        .map_err(|_| Problem::internal())?;
    let damage_profile: Option<Vec<DamageRoll>> = snapshot["option"]
        .get("damageProfile")
        .map(|value| serde_json::from_value(value.clone()))
        .transpose()
        .map_err(|_| Problem::internal())?;
    let roll_kind = formula
        .map(|formula| match formula.kind {
            grimoria_compendium::magic::RollKind::Healing => "healing",
            grimoria_compendium::magic::RollKind::Damage => "damage",
        })
        .or(damage_profile.as_ref().map(|_| "damage"));
    let kind = report
        .result_kind
        .as_deref()
        .or(roll_kind)
        .unwrap_or("quantity");
    if !matches!(
        kind,
        "damage" | "healing" | "attackTotal" | "saveTotal" | "quantity"
    ) || report.missed && kind != "attackTotal"
        || matches!(kind, "damage" | "healing")
            && roll_kind.is_some_and(|expected| kind != expected)
    {
        return Err(Problem::bad(
            "Il tipo del risultato fisico non corrisponde al lancio.",
        ));
    }
    if report.dice.len() > 1000 || report.dice.iter().any(|d| !d.valid()) {
        return Err(Problem::bad(
            "Controlla i valori naturali e le facce dei dadi fisici.",
        ));
    }
    if let Some(f) = formula.filter(|_| roll_kind == Some(kind)) {
        let low = i32::from(f.count) + f.bonus;
        let high = i32::from(f.count) * i32::from(f.sides) + f.bonus;
        if !(low..=high).contains(&total)
            || !report.dice.is_empty()
                && (report.dice.len() != usize::from(f.count)
                    || report.dice.iter().any(|d| d.sides != f.sides)
                    || report.dice.iter().map(|d| i32::from(d.value)).sum::<i32>() + f.bonus
                        != total)
        {
            return Err(Problem::bad(
                "Il risultato fisico non corrisponde alla formula del lancio.",
            ));
        }
    }
    if kind == "attackTotal"
        && !report.dice.is_empty()
        && (report.dice.len() != 1 || report.dice[0].sides != 20)
    {
        return Err(Problem::bad(
            "Indica il d20 fisico usato per il totale dell’attacco.",
        ));
    }
    let mut entries = previous
        .and_then(|r| r["entries"].as_array())
        .cloned()
        .unwrap_or_default();
    if entries.len() >= 256 {
        return Err(Problem::conflict(
            "Questa risoluzione ha raggiunto il limite dei risultati dichiarati.",
        ));
    }
    let mut entry = json!({"kind":kind,"total":total,"targetIndex":report.target_index,"dice":report.dice,"missed":report.missed});
    let effect = &snapshot["metamagicEffect"];
    if let Some(profile) = &damage_profile
        && kind == "damage"
    {
        if report.target_index.is_some() || !report.dice.is_empty() {
            return Err(Problem::bad(
                "Questo lancio usa un tiro per componenti condiviso fra i destinatari.",
            ));
        }
        if entries.iter().any(|entry| entry["kind"] == "damage") {
            return Err(Problem::conflict(
                "Il tiro di danno condiviso è già stato comunicato.",
            ));
        }
        let (parts, dice) = damage::record(profile, &report.damage_components, total, effect)?;
        entry["damageComponents"] = json!(parts);
        entry["dice"] = json!(dice);
    } else if !report.damage_components.is_empty() {
        return Err(Problem::bad(
            "Le componenti del danno non sono previste per questo risultato.",
        ));
    }
    if kind == "saveTotal"
        && let Some(index) = report.target_index
        && effect["targets"]
            .as_array()
            .is_some_and(|ts| ts.iter().any(|t| t.as_u64() == Some(index as u64)))
    {
        let repeated = entries
            .iter()
            .any(|r| r["targetIndex"] == index && r["kind"] == "saveTotal");
        match effect["save"].as_str() {
            Some("automaticSuccess") => {
                entry["success"] = json!(true);
                entry["noSaveDamage"] = effect["zeroOnSuccess"].clone();
            }
            Some("disadvantage") => entry["rollMode"] = json!("disadvantage"),
            Some("disadvantageFirst") if !repeated => entry["rollMode"] = json!("disadvantage"),
            _ => {}
        }
    }

    if kind == "damage"
        && let Some(to) = effect.get("toDamage")
    {
        entry["damageSubstitution"] = json!({"from":effect["fromDamage"],"to":to});
    }
    entries.push(entry);
    Ok(json!({"total":total,"kind":kind,"entries":entries}))
}

pub(super) async fn reroll(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &GameActor,
    sheet: &mut LockedSheet,
    snapshot: &Value,
    previous: Option<&Value>,
    index: usize,
    source: &EntryRef,
    replacements: &[Replacement],
) -> Result<Value> {
    let offered = snapshot["postRollOptions"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|m| resources::read_reference(&m["reference"]).as_ref() == Some(source))
        .ok_or_else(Problem::missing)?;
    let pins = sheet_references(
        tx,
        campaign,
        actor.account_id,
        actor.is_dm,
        sheet.character_id,
    )
    .await?;
    let pools = resources::visible_pools(&sheet.state, &sheet.report, &pins);
    let meta = alternatives::metamagic(tx, sheet, &pins, &pools)
        .await?
        .into_iter()
        .find(|m| &m.reference == source && m.kind.after_roll())
        .ok_or_else(Problem::missing)?;
    let mut entries = previous
        .and_then(|r| r["entries"].as_array())
        .cloned()
        .ok_or_else(stale)?;
    if entries
        .iter()
        .any(|e| e["reroll"]["kind"] == offered["kind"])
    {
        return Err(Problem::conflict(
            "Questa metamagia è già stata utilizzata per il lancio.",
        ));
    }
    let entry = entries.get_mut(index).ok_or_else(stale)?;
    let original: Vec<PhysicalDie> = serde_json::from_value(entry["dice"].clone())
        .map_err(|_| Problem::bad("Occorrono i dadi fisici originali."))?;
    let limit = match meta.kind {
        Alteration::Seeking
            if entry["kind"] == "attackTotal"
                && entry["missed"] == true
                && original.len() == 1
                && original[0].sides == 20 =>
        {
            1
        }
        Alteration::Empowered if entry["kind"] == "damage" => offered["charismaLimit"]
            .as_u64()
            .ok_or_else(|| Problem::conflict("Modificatore di Carisma non disponibile."))?,
        _ => {
            return Err(Problem::bad(
                "Questo risultato non ammette il ritiro selezionato.",
            ));
        }
    };
    if replacements.is_empty()
        || replacements.len() as u64 > limit
        || replacements
            .iter()
            .map(|r| r.index)
            .collect::<BTreeSet<_>>()
            .len()
            != replacements.len()
    {
        return Err(Problem::bad(
            "Seleziona dadi distinti entro il limite della capacità.",
        ));
    }
    let mut total = entry["total"].as_i64().ok_or_else(stale)?;
    let mut dice = original.clone();
    for change in replacements {
        let die = dice
            .get_mut(change.index)
            .ok_or_else(|| Problem::bad("Dado originale non trovato."))?;
        if !(1..=die.sides).contains(&change.value) {
            return Err(Problem::bad("Il valore supera le facce del dado."));
        }
        total += i64::from(change.value) - i64::from(die.value);
        die.value = change.value;
    }
    let costs = metamagic::allocate(&meta, &BTreeMap::new())?
        .into_iter()
        .collect();
    let access = sheet.playable(tx).await?;
    let rights = policy::effective(tx, campaign, actor, &access).await?;
    payment::spend(tx, campaign, actor, sheet, &rights, &costs).await?;
    entry["reroll"] =
        json!({"kind":meta.kind,"originalTotal":entry["total"],"originalDice":original});
    damage::reroll(entry, &original, &dice)?;
    entry["total"] = json!(total);
    entry["dice"] = json!(dice);
    let kind = entry["kind"].clone();
    Ok(json!({"kind":kind,"total":total,"entries":entries}))
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct SaveReceipt {
    roll_id: Uuid,
    revision: i32,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SaveQuery {
    target_index: usize,
}

#[derive(Serialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
struct RecordedSave {
    roll_id: Uuid,
    revision: i32,
    label: String,
    total: Option<i32>,
    status: String,
    effective_mode: String,
    linked: bool,
    automatic_failure: bool,
}

impl RecordedSave {
    fn available(&self) -> bool {
        self.status == "answered" && self.total.is_some() && !self.linked && !self.automatic_failure
    }
}

pub(super) struct CastSave {
    pub character: Uuid,
    pub stat: String,
    pub dc: i32,
    pub mode: &'static str,
}

pub(super) fn routes() -> Router<PgPool> {
    Router::new().route(
        "/api/v1/campaigns/{campaign}/magic/{cast}/saving-throw-receipts",
        get(save_receipts).post(request_save),
    )
}

async fn save_receipts(
    State(pool): State<PgPool>,
    Path((campaign, cast)): Path<(Uuid, Uuid)>,
    axum::extract::Query(query): axum::extract::Query<SaveQuery>,
    headers: HeaderMap,
) -> Result<Json<Value>> {
    let (mut tx, actor) = context(&pool, &headers, campaign).await?;
    if !actor.is_dm {
        return Err(Problem::forbidden());
    }
    if !crate::platform::options::module_available_tx(&mut tx, campaign, "rtdungeon").await? {
        return Ok(Json(
            json!({"choices":[],"canRequest":false,"pending":false}),
        ));
    }
    let session = live_session(&mut tx, campaign)
        .await?
        .ok_or_else(Problem::missing)?;
    let source = consequences::read(&mut tx, campaign, cast, session).await?;
    let (choice, can_request, pending) = if let Some(context) = source
        .indexed_saving_throw(&mut tx, campaign, cast, query.target_index)
        .await?
    {
        let save = recorded_save(
            &mut tx,
            &context,
            Slot {
                campaign,
                cast,
                session,
                target_index: query.target_index,
            },
        )
        .await?;
        let can_request = save.is_none();
        let pending = save.as_ref().is_some_and(|save| save.status == "pending");
        let choice = save.filter(RecordedSave::available).map(|row| {
            json!({"rollId":row.roll_id,"revision":row.revision,"label":row.label,"total":row.total})
        });
        (choice, can_request, pending)
    } else {
        (None, false, false)
    };
    tx.commit().await?;
    Ok(Json(
        json!({"choices":choice.into_iter().collect::<Vec<_>>(),
        "canRequest":can_request,"pending":pending}),
    ))
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct NewSave {
    protocol_version: u32,
    command_id: Uuid,
    expected_session_id: Uuid,
    expected_membership_epoch: Uuid,
    cast_revision: i32,
    target_index: usize,
}

async fn request_save(
    State(pool): State<PgPool>,
    Path((campaign, cast)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
    Json(input): Json<NewSave>,
) -> Result<Json<Value>> {
    let (mut tx, actor) = context(&pool, &headers, campaign).await?;
    if !actor.is_dm {
        return Err(Problem::forbidden());
    }
    require_module_tx(&mut tx, campaign, "rtdungeon").await?;
    require_enrollment(&actor, input.expected_membership_epoch)?;
    concentration::lock(&mut tx, campaign).await?;
    let session = input.expected_session_id;
    crate::platform::game::require_session(&mut tx, campaign, Some(session)).await?;
    // Other Magic commands lock the caster before the cast. Requesting a
    // save may lock that same character again when the caster is the target.
    let caster: Uuid = sqlx::query_scalar(
        "SELECT character_id FROM grimoria.magic_casts WHERE (id,campaign_id,session_id)=($1,$2,$3)",
    )
    .bind(cast)
    .bind(campaign)
    .bind(session)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(Problem::missing)?;
    lock_sheets(&mut tx, campaign, caster, &actor, None, true).await?;
    let meta = CommandMeta {
        command_id: input.command_id,
        protocol_version: input.protocol_version,
    };
    let kind = "magic.saving_throw_requested";
    if let Some(done) = reserve(&mut tx, campaign, &actor, &meta, kind, &(cast, &input)).await? {
        return Ok(Json(done));
    }
    let revision: i32 = sqlx::query_scalar(
        "SELECT revision FROM grimoria.magic_casts WHERE (id,campaign_id,session_id)=($1,$2,$3) FOR UPDATE",
    ).bind(cast).bind(campaign).bind(session).fetch_optional(&mut *tx).await?.ok_or_else(Problem::missing)?;
    if revision != input.cast_revision {
        return Err(stale());
    }
    let slot = Slot {
        campaign,
        cast,
        session,
        target_index: input.target_index,
    };
    let source = consequences::read(&mut tx, campaign, cast, session).await?;
    let save = source
        .indexed_saving_throw(&mut tx, campaign, cast, input.target_index)
        .await?
        .ok_or_else(stale)?;
    if recorded_save(&mut tx, &save, slot).await?.is_some() {
        return Err(Problem::conflict(
            "Per questo destinatario è già stato richiesto il tiro.",
        ));
    }
    let roll = crate::platform::narrative_rolls::request_fixed_save(
        &mut tx,
        campaign,
        &actor,
        crate::platform::narrative_rolls::FixedSave {
            character: save.character,
            ability: &save.stat,
            dc: save.dc,
            mode: save.mode,
        },
    )
    .await?;
    let live: Option<Uuid> =
        sqlx::query_scalar("SELECT session_id FROM grimoria.narrative_rolls WHERE id=$1")
            .bind(roll)
            .fetch_one(&mut *tx)
            .await?;
    if live != Some(session) {
        return Err(stale());
    }
    record_event(
        &mut tx,
        campaign,
        &actor,
        GameEvent {
            kind,
            session_id: Some(session),
            character_id: None,
            command_id: Some(input.command_id),
            before: Value::Null,
            after: json!({"_dmDetails":true,"intentId":cast,"targetIndex":input.target_index,
            "characterId":save.character,"rollId":roll}),
            disclosure: None,
        },
    )
    .await?;
    let result = json!({"rollId":roll});
    complete(&mut tx, campaign, &actor, &meta, &result).await?;
    tx.commit().await?;
    Ok(Json(result))
}

#[derive(Clone, Copy)]
struct Slot {
    campaign: Uuid,
    cast: Uuid,
    session: Uuid,
    target_index: usize,
}

async fn recorded_save(
    tx: &mut Tx<'_>,
    context: &CastSave,
    slot: Slot,
) -> Result<Option<RecordedSave>> {
    // The creation event binds the exact physical request to this cast slot.
    // Current enrollment is checked again for both listing and committing.
    Ok(sqlx::query_as(
        "SELECT t.roll_id,t.revision,r.label,t.total,t.status,COALESCE(t.effective_mode,r.mode) AS effective_mode,
                (t.automatic_failure OR EXISTS(SELECT FROM grimoria.game_events e WHERE e.campaign_id=$1
                      AND e.kind='narrative.roll.automatic_failure' AND e.character_id=t.character_id
                      AND e.after_state @> jsonb_build_object('rollId',t.roll_id))) AS automatic_failure,
                EXISTS(SELECT FROM grimoria.game_events e WHERE e.campaign_id=$1
                      AND e.kind='magic.saving_throw_linked'
                      AND e.after_state @> jsonb_build_object('rollId',t.roll_id,'characterId',t.character_id)) AS linked
         FROM grimoria.game_events origin
         JOIN grimoria.narrative_roll_targets t ON t.roll_id::text=origin.after_state->>'rollId'
         JOIN grimoria.narrative_rolls r ON r.id=t.roll_id
         JOIN grimoria.characters c ON (c.campaign_id,c.id,c.account_id)=(t.campaign_id,t.character_id,t.account_id)
         JOIN grimoria.memberships m ON (m.campaign_id,m.account_id,m.joined_at)=(t.campaign_id,t.account_id,t.joined_at)
         JOIN grimoria.accounts a ON a.id=t.account_id
         WHERE (origin.campaign_id,origin.session_id,origin.kind)=($1,$2,'magic.saving_throw_requested')
           AND origin.after_state @> jsonb_build_object('intentId',$3::uuid,'targetIndex',$4::integer,'characterId',$5::uuid)
           AND (t.campaign_id,r.session_id,t.character_id,r.kind,r.stat,r.dc,r.mode)=($1,$2,$5,'save',$6,$7,$8)
           AND m.role='player' AND m.revoked_at IS NULL AND NOT a.suspended AND c.status='active'
           AND t.status IN ('pending','answered')
           AND (t.effective_mode IS NULL OR r.mode='normal'
                  OR (t.effective_mode='normal' AND t.base_roll_modes->'advantage' = 'true'::jsonb))
         ORDER BY origin.occurred_at DESC,origin.id DESC LIMIT 1",
    )
    .bind(slot.campaign)
    .bind(slot.session)
    .bind(slot.cast)
    .bind(i32::try_from(slot.target_index).map_err(|_| stale())?)
    .bind(context.character)
    .bind(&context.stat)
    .bind(context.dc)
    .bind(context.mode)
    .fetch_optional(&mut **tx)
    .await?)
}

pub(super) async fn recorded_save_blocks_failed_attestation(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    cast: Uuid,
    session: Uuid,
    context: &CastSave,
) -> Result<bool> {
    let save = recorded_save(
        tx,
        context,
        Slot {
            campaign,
            cast,
            session,
            target_index: 0,
        },
    )
    .await?;
    Ok(save.is_some_and(|save| {
        save.status == "pending"
            || !save.automatic_failure && save.total.is_some_and(|total| total >= context.dc)
    }))
}

pub(super) struct SaveLink<'a> {
    pub campaign: Uuid,
    pub cast: Uuid,
    pub session: Option<Uuid>,
    pub command: Uuid,
    pub target_index: Option<usize>,
    pub receipt: &'a SaveReceipt,
}

pub(super) async fn link_save(
    tx: &mut Tx<'_>,
    actor: &GameActor,
    link: SaveLink<'_>,
    result: &mut Value,
) -> Result<()> {
    if !actor.is_dm {
        return Err(Problem::forbidden());
    }
    let invalid =
        || Problem::conflict("Il tiro salvezza registrato non corrisponde a questo lancio.");
    let session = link.session.ok_or_else(invalid)?;
    let index = link.target_index.ok_or_else(invalid)?;
    let entry = result["entries"]
        .as_array_mut()
        .and_then(|rows| rows.last_mut())
        .ok_or_else(invalid)?;
    if entry["kind"] != "saveTotal" || entry["success"] == true {
        return Err(invalid());
    }
    let source = consequences::read(tx, link.campaign, link.cast, session).await?;
    let context = source
        .indexed_saving_throw(tx, link.campaign, link.cast, index)
        .await?
        .ok_or_else(invalid)?;
    let save = recorded_save(
        tx,
        &context,
        Slot {
            campaign: link.campaign,
            cast: link.cast,
            session,
            target_index: index,
        },
    )
    .await?
    .filter(|save| {
        save.available()
            && save.roll_id == link.receipt.roll_id
            && save.revision == link.receipt.revision
            && entry["total"] == json!(save.total)
    })
    .ok_or_else(invalid)?;
    entry["linkedPhysicalSave"] = json!(true);
    entry["rollMode"] = json!(save.effective_mode);
    record_event(
        tx,
        link.campaign,
        actor,
        GameEvent {
            kind: "magic.saving_throw_linked",
            session_id: Some(session),
            character_id: None,
            command_id: Some(link.command),
            before: Value::Null,
            after: json!({"_dmDetails":true,"intentId":link.cast,"targetIndex":index,
            "characterId":context.character,"rollId":save.roll_id,"rollRevision":save.revision}),
            disclosure: None,
        },
    )
    .await?;
    Ok(())
}
