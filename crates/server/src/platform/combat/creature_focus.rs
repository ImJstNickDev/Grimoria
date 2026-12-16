//! Concentration owned by a Combat creature participant and its physical checks.
use super::{
    model::{Reference, required, uid},
    rules::{self, Context},
    *,
};
use game::effects::{
    self, CastEffect, CatalogEffect,
    combat::Effects,
    timing::{Anchor, Boundary, Duration},
};
use grimoria_compendium::{builder::EntryRef, magic::Edition};

pub(super) mod grants;
pub(super) mod lair;
mod physical;
pub(in crate::platform) use physical::change_roll;
pub(super) use physical::{after_damage, restrict_checks, retire_checks};

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Progression {
    source: Reference,
    level: u8,
}

pub(super) async fn validate_progression(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    progression: &Progression,
) -> Result<()> {
    options::require_module_tx(tx, campaign, "compendium").await?;
    let source = &progression.source;
    let valid: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT FROM grimoria.campaign_catalog_entries p
          WHERE (p.campaign_id,p.release_id,p.entry_id,p.revision)=($1,$2,$3,$4)
            AND p.kind='class' AND p.entry#>'{data,levels}' @> jsonb_build_array(jsonb_build_object('level',$5::int)))",
    ).bind(campaign).bind(source.release_id).bind(&source.entry_id).bind(source.revision)
        .bind(i32::from(progression.level)).fetch_one(&mut **tx).await?;
    if !(1..=20).contains(&progression.level) || !valid {
        return Err(Problem::bad(
            "Seleziona un livello disponibile della progressione della creatura.",
        ));
    }
    Ok(())
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct Focus {
    id: Uuid,
    #[serde(flatten)]
    source: Source,
    name: String,
    edition: String,
    duration: Option<Duration>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    effect_requires_consent: bool,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(untagged, rename_all_fields = "camelCase")]
enum Source {
    Spell {
        spell: EntryRef,
        release: Uuid,
        school: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        grant: Option<grants::Origin>,
    },
    Action {
        action: RecordedAction,
    },
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct RecordedAction {
    id: String,
    command_id: Uuid,
    profile: Option<Reference>,
}

fn focus(participant: &Value) -> Result<Option<Focus>> {
    participant
        .get("creatureConcentration")
        .map(|value| serde_json::from_value(value.clone()).map_err(|_| Problem::internal()))
        .transpose()
}

pub(super) fn view(participant: &Value, is_dm: bool) -> Option<Value> {
    let state = participant.get("creatureConcentration")?;
    let granted = state.get("grant").is_some();
    let name = if granted && !is_dm {
        json!("Concentrazione")
    } else {
        state["name"].clone()
    };
    let mut view = json!({"id":state["id"],"name":name,
        "roundsRemaining":state["duration"]["roundsRemaining"],"durationStatus":state["duration"]["status"]});
    if granted || state.get("action").is_some() || state["effectRequiresConsent"] == true {
        view["canApplyEffects"] = json!(false);
    }
    if is_dm
        && let Some(lair_cast) = state["grant"]
            .get("lair")
            .and_then(|value| serde_json::from_value(value.clone()).ok())
    {
        view["lair"] = lair::detail(&lair_cast);
    }
    Some(view)
}

pub(super) fn accepts_player(kind: &str) -> bool {
    matches!(
        kind,
        "startCreatureConcentration" | "endCreatureConcentration"
    )
}

pub(super) fn is_command(kind: &str) -> bool {
    accepts_player(kind)
        || matches!(
            kind,
            "applyCreatureConcentration"
                | "requestCreatureConcentrationCheck"
                | "setCreatureProgression"
                | "resumeCreatureConcentration"
        )
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Start {
    participant_id: Uuid,
    #[serde(deserialize_with = "Deserialize::deserialize")]
    expected_concentration_id: Option<Uuid>,
    spell: EntryRef,
    cast_level: u8,
    #[serde(default)]
    confirm_replacement: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct ActionFocus {
    #[serde(deserialize_with = "Deserialize::deserialize")]
    expected_concentration_id: Option<Uuid>,
    #[serde(default)]
    confirm_replacement: bool,
    rounds: u32,
    edition: Option<Edition>,
}

impl ActionFocus {
    pub(super) async fn begin(
        self,
        tx: &mut Tx<'_>,
        context: &Context<'_>,
        participants: &mut [Value],
        participant: Uuid,
        action: RecordedAction,
        name: &str,
    ) -> Result<Uuid> {
        if !context.actor.is_dm {
            return Err(Problem::forbidden());
        }
        if self.rounds == 0 {
            return Err(Problem::bad(
                "Indica la durata positiva in round della capacità.",
            ));
        }
        let index = creature_index(participants, participant)?;
        let member = &participants[index];
        let previous = replacement(
            member,
            self.expected_concentration_id,
            self.confirm_replacement,
        )?;
        if incapacitated(member)? || !suppression::present(member) {
            return Err(Problem::conflict(
                "La creatura non può iniziare a concentrarsi.",
            ));
        }
        let edition = if let Some(profile) = &action.profile {
            sqlx::query_scalar(
                "SELECT edition FROM grimoria.catalog_entry_details
                 WHERE (release_id,entry_id,revision)=($1,$2,$3) AND edition IN ('2014','2024')",
            )
            .bind(profile.release_id)
            .bind(&profile.entry_id)
            .bind(profile.revision)
            .fetch_optional(&mut **tx)
            .await?
        } else {
            None
        };
        let edition = match edition {
            Some(pinned) => Some(pinned),
            None => sqlx::query_scalar(
                "SELECT CASE WHEN count(DISTINCT source.edition)=1 THEN min(source.edition) END
                 FROM grimoria.campaign_catalog_packs pack
                 JOIN grimoria.catalog_sources source ON source.release_id=pack.release_id
                 WHERE pack.campaign_id=$1 AND source.family='phb' AND source.edition IN ('2014','2024')",
            )
            .bind(context.campaign)
            .fetch_one(&mut **tx)
            .await?,
        };
        let attested = self.edition.map(|edition| match edition {
            Edition::Classic => "2014",
            Edition::Revised => "2024",
        });
        if let (Some(pinned), Some(attested)) = (edition.as_deref(), attested)
            && pinned != attested
        {
            return Err(Problem::conflict(
                "Usa l’edizione della fonte o della campagna.",
            ));
        }
        let edition = edition
            .or_else(|| attested.map(str::to_owned))
            .ok_or_else(|| {
                Problem::bad("Attesta l’edizione dei tiri di concentrazione per questa capacità.")
            })?;
        let state = Focus {
            id: Uuid::new_v4(),
            source: Source::Action { action },
            name: name.to_owned(),
            edition,
            effect_requires_consent: false,
            duration: Some(Duration::new(
                context.encounter,
                participant,
                None,
                Anchor::ActivatorReturn,
                self.rounds,
            )),
        };
        begin(tx, context, participants, participant, previous, state)
            .await?
            .ok_or_else(|| Problem::conflict("La creatura non può iniziare a concentrarsi."))
    }
}

impl RecordedAction {
    pub(super) fn new(member: &Value, id: &str, context: &Context<'_>) -> Result<Self> {
        Ok(Self {
            id: id.to_owned(),
            command_id: context.command_id.ok_or_else(Problem::internal)?,
            profile: action_profile(member)?,
        })
    }
}

fn action_profile(member: &Value) -> Result<Option<Reference>> {
    let active_form = &member["transformation"];
    if !active_form.is_null() && active_form["suspended"].is_null() {
        let form: EntryRef = model::decode(active_form["form"].clone())?;
        let release_id = uid(active_form, "release").ok_or_else(Problem::internal)?;
        return Ok(Some(Reference {
            entry_id: form.entry_id,
            revision: form.revision,
            release_id,
        }));
    }
    member
        .get("reference")
        .filter(|reference| !reference.is_null())
        .map(|reference| model::decode(reference.clone()))
        .transpose()
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct End {
    participant_id: Uuid,
    concentration_id: Uuid,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Apply {
    participant_id: Uuid,
    concentration_id: Uuid,
    target_participant_ids: Vec<Uuid>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Check {
    participant_id: Uuid,
    concentration_id: Uuid,
    dc: i32,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SetProgression {
    participant_id: Uuid,
    progression: Option<Progression>,
}

pub(super) async fn command(
    tx: &mut Tx<'_>,
    scope: &Scope<'_>,
    stored: &mut Stored,
    kind: &str,
    payload: &Value,
) -> Result<Value> {
    let participant = required(payload, "participantId")?;
    let index = creature_index(&stored.enc.participants, participant)?;
    let context = stored.context(scope);
    match kind {
        "setCreatureProgression" => {
            let input: SetProgression = model::decode(payload.clone())?;
            check_id(input.participant_id, participant)?;
            if super::sidekick::adopted(&stored.enc.participants[index]) {
                return Err(Problem::conflict(
                    "Usa la progressione del compagno per cambiare il livello Expert.",
                ));
            }
            if let Some(progression) = &input.progression {
                validate_progression(tx, scope.campaign, progression).await?;
            }
            let row = &mut stored.enc.participants[index];
            row["creatureProgression"] = json!(input.progression);
            rules::advance_action_revision(row)?;
            Ok(json!({"progression":input.progression}))
        }
        "startCreatureConcentration" => {
            let input: Start = model::decode(payload.clone())?;
            check_id(input.participant_id, participant)?;
            let previous = replacement(
                &stored.enc.participants[index],
                input.expected_concentration_id,
                input.confirm_replacement,
            )?;
            if incapacitated(&stored.enc.participants[index])?
                || game::transformation::blocks_casting(&stored.enc.participants[index])?
                || !suppression::present(&stored.enc.participants[index])
            {
                return Err(Problem::conflict(
                    "La creatura non può iniziare a concentrarsi.",
                ));
            }
            options::require_module_tx(tx, scope.campaign, "compendium").await?;
            let (release, name, edition, data): (Uuid, String, String, Value) = sqlx::query_as(
                "SELECT e.release_id,n.summary->>'name',e.edition,e.entry->'data'
                FROM grimoria.catalog_visible_entries($1,$2,$3) e
                CROSS JOIN LATERAL grimoria.catalog_localized_entry(e.release_id,e.entry_id,'it') n
                WHERE (e.pack_id,e.version,e.entry_id,e.revision)=($4,$5,$6,$7) AND e.kind='spell'",
            )
            .bind(scope.campaign)
            .bind(scope.actor.account_id)
            .bind(scope.actor.is_dm)
            .bind(&input.spell.pack_id)
            .bind(&input.spell.pack_version)
            .bind(&input.spell.entry_id)
            .bind(input.spell.revision)
            .fetch_optional(&mut **tx)
            .await?
            .ok_or_else(Problem::missing)?;
            let base = data["level"].as_u64().ok_or_else(Problem::internal)?;
            let (duration, concentration) =
                grimoria_compendium::magic::duration_at(&data, input.cast_level);
            if !concentration
                || !(base..=9).contains(&u64::from(input.cast_level))
                || !matches!(edition.as_str(), "2014" | "2024")
            {
                return Err(Problem::bad(
                    "Seleziona un lancio confermato che richiede concentrazione.",
                ));
            }
            let duration = game::concentration::rounds(duration).map(|rounds| {
                Duration::new(
                    stored.enc.id,
                    participant,
                    None,
                    Anchor::ActivatorReturn,
                    rounds,
                )
            });
            let state = Focus {
                id: Uuid::new_v4(),
                source: Source::Spell {
                    spell: input.spell,
                    release,
                    school: data["school"].as_str().map(str::to_owned),
                    grant: None,
                },
                name,
                edition,
                duration,
                effect_requires_consent: data
                    .pointer("/castEffectWindow/on")
                    .is_some_and(|outcome| outcome == "willing"),
            };
            let concentration = begin(
                tx,
                &context,
                &mut stored.enc.participants,
                participant,
                previous,
                state,
            )
            .await?;
            Ok(json!({"concentrationId":concentration}))
        }
        "resumeCreatureConcentration" => {
            let input: End = model::decode(payload.clone())?;
            check_id(input.participant_id, participant)?;
            let row = &mut stored.enc.participants[index];
            let mut state = active(row, input.concentration_id)?;
            state.duration.as_mut().ok_or_else(stale)?.resume(
                context.encounter,
                participant,
                None,
            )?;
            row["creatureConcentration"] = json!(state);
            rules::advance_action_revision(row)?;
            Ok(json!({"concentrationId":state.id}))
        }
        "endCreatureConcentration" => {
            let input: End = model::decode(payload.clone())?;
            check_id(input.participant_id, participant)?;
            finish(
                tx,
                &context,
                &mut stored.enc.participants,
                participant,
                input.concentration_id,
                "voluntary",
            )
            .await?;
            Ok(json!({"concentrationId":input.concentration_id}))
        }
        "applyCreatureConcentration" => {
            let input: Apply = model::decode(payload.clone())?;
            check_id(input.participant_id, participant)?;
            let state = active(&stored.enc.participants[index], input.concentration_id)?;
            attach(
                tx,
                &context,
                &mut stored.enc.participants,
                &state,
                input.target_participant_ids,
            )
            .await
        }
        "requestCreatureConcentrationCheck" => {
            let input: Check = model::decode(payload.clone())?;
            check_id(input.participant_id, participant)?;
            let state = active(&stored.enc.participants[index], input.concentration_id)?;
            if input.dc <= 0 {
                return Err(Problem::bad(
                    "Indica una CD positiva per il tiro ambientale.",
                ));
            }
            let roll = physical::request(
                tx,
                &context,
                &stored.enc.participants,
                participant,
                &state,
                input.dc,
                "environment",
            )
            .await?;
            Ok(json!({"concentrationId":state.id,"rollId":roll}))
        }
        _ => Err(Problem::bad("Comando della concentrazione sconosciuto.")),
    }
}

fn check_id(input: Uuid, participant: Uuid) -> Result<()> {
    if input != participant {
        return Err(Problem::bad("Partecipante non valido."));
    }
    Ok(())
}

fn replacement(member: &Value, expected: Option<Uuid>, confirmed: bool) -> Result<Option<Uuid>> {
    let previous = focus(member)?.map(|state| state.id);
    if previous != expected {
        return Err(stale());
    }
    if previous.is_some() && !confirmed {
        return Err(Problem::conflict(
            "Conferma la sostituzione della concentrazione.",
        ));
    }
    Ok(previous)
}

async fn begin(
    tx: &mut Tx<'_>,
    context: &Context<'_>,
    participants: &mut [Value],
    participant: Uuid,
    previous: Option<Uuid>,
    state: Focus,
) -> Result<Option<Uuid>> {
    let index = creature_index(participants, participant)?;
    if let Some(previous) = previous {
        finish(tx, context, participants, participant, previous, "replaced").await?;
        if incapacitated(&participants[index])? {
            return Ok(None);
        }
    }
    let row = &mut participants[index];
    row["creatureConcentration"] = json!(state);
    rules::advance_action_revision(row)?;
    Ok(Some(state.id))
}

fn stale() -> Problem {
    Problem::conflict("La concentrazione o la richiesta è cambiata. Aggiorna la vista.")
}

pub(super) async fn disrupt(
    tx: &mut Tx<'_>,
    context: &Context<'_>,
    participants: &mut [Value],
    target: Uuid,
) -> Result<Option<Uuid>> {
    let member = participants
        .iter()
        .find(|row| uid(row, "id") == Some(target))
        .ok_or_else(Problem::missing)?;
    if let Some(character) = uid(member, "characterId") {
        if let Some(id) = game::concentration::current(tx, context.campaign, character).await? {
            game::concentration::finish(
                tx,
                context.actor,
                game::concentration::End {
                    campaign: context.campaign,
                    character,
                    id,
                    session: Some(context.session),
                    command: context.command_id.ok_or_else(Problem::internal)?,
                    reason: "disrupted",
                    bump_caster: true,
                },
            )
            .await?;
            return Ok(Some(id));
        }
    } else if let Some(state) = focus(member)? {
        finish(tx, context, participants, target, state.id, "disrupted").await?;
        return Ok(Some(state.id));
    }
    Ok(None)
}

fn active(participant: &Value, id: Uuid) -> Result<Focus> {
    focus(participant)?
        .filter(|state| state.id == id)
        .ok_or_else(stale)
}

fn creature_index(participants: &[Value], id: Uuid) -> Result<usize> {
    participants
        .iter()
        .position(|row| uid(row, "id") == Some(id) && row["kind"] != "character")
        .ok_or_else(Problem::missing)
}

fn incapacitated(participant: &Value) -> Result<bool> {
    Ok(participant["dead"] == true
        || participant["hp"] == 0
        || Effects::read(participant.get("ruleEffects"))?.breaks_concentration())
}

async fn attach(
    tx: &mut Tx<'_>,
    context: &Context<'_>,
    participants: &mut [Value],
    state: &Focus,
    targets: Vec<Uuid>,
) -> Result<Value> {
    let Source::Spell {
        spell,
        release,
        grant: None,
        ..
    } = &state.source
    else {
        return Err(Problem::conflict(
            "La capacità richiede la risoluzione dei suoi effetti al tavolo.",
        ));
    };
    let unique: std::collections::BTreeSet<_> = targets.iter().copied().collect();
    if targets.is_empty() || targets.len() > 150 || unique.len() != targets.len() {
        return Err(Problem::bad(
            "Seleziona destinatari distinti per l’effetto.",
        ));
    }
    effects::require_effect_without_recipient_consent(tx, *release, spell).await?;
    let linked: Vec<Uuid> = sqlx::query_scalar(
        "SELECT participant_id FROM grimoria.creature_concentration_targets
          WHERE concentration_id=$1",
    )
    .bind(state.id)
    .fetch_all(&mut **tx)
    .await?;
    let mut effects = Vec::new();
    for id in targets {
        if linked.contains(&id) {
            return Err(Problem::conflict(
                "L’effetto è già stato applicato al bersaglio.",
            ));
        }
        let participant = participants
            .iter_mut()
            .find(|row| uid(row, "id") == Some(id))
            .ok_or_else(Problem::missing)?;
        let effect = Uuid::new_v4();
        if let Some(character) = uid(participant, "characterId") {
            let revision: i32 = sqlx::query_scalar(
                "UPDATE grimoria.character_sheets SET revision=revision+1
                 WHERE campaign_id=$1 AND character_id=$2
                   AND NOT COALESCE(state->'effects' @> jsonb_build_array(jsonb_build_object('concentrationId',$3::uuid)),false)
                 RETURNING revision",
            )
            .bind(context.campaign)
            .bind(character)
            .bind(state.id)
            .fetch_optional(&mut **tx)
            .await?
            .ok_or_else(|| Problem::conflict("Il destinatario deve avere una scheda e un solo effetto di questa concentrazione."))?;
            effects::apply_cast_effect_instance(
                tx,
                context.actor,
                CastEffect {
                    campaign: context.campaign,
                    character,
                    source: spell,
                    release: *release,
                    session: context.session,
                    command: context.command_id.ok_or_else(Problem::internal)?,
                    duration: None,
                    concentration: Some(state.id),
                    whole_target_inside: false,
                },
                effect,
            )
            .await?;
            effects.push(json!({"participantId":id,"effectId":effect,"sheetRevision":revision}));
        } else {
            if participant["dead"] == true || !suppression::present(participant) {
                return Err(Problem::conflict(
                    "La creatura non è un bersaglio disponibile.",
                ));
            }
            let mut active = Effects::read(participant.get("ruleEffects"))?;
            active
                .attach_cast(
                    tx,
                    CatalogEffect {
                        source: spell,
                        release: *release,
                        instance: effect,
                        concentration: Some(state.id),
                        duration: None,
                        whole_target_inside: false,
                        willing_attested: false,
                    },
                    false,
                    false,
                )
                .await?;
            if let Some(code) = active.condition_code(effect)
                && rules::immune_to_condition(tx, participant, &code).await?
            {
                return Err(Problem::conflict(
                    "La creatura è immune a questa condizione.",
                ));
            }
            participant["ruleEffects"] = active.value();
            effects.push(json!({"participantId":id,"effectId":effect}));
        }
        rules::advance_action_revision(participant)?;
        sqlx::query("INSERT INTO grimoria.creature_concentration_targets(encounter_id,concentration_id,participant_id,effect_id) VALUES($1,$2,$3,$4)")
            .bind(context.encounter).bind(state.id).bind(id).bind(effect).execute(&mut **tx).await?;
    }
    end_incapacitated(tx, context, participants).await?;
    Ok(json!({"concentrationId":state.id,"targets":effects}))
}

async fn finish(
    tx: &mut Tx<'_>,
    context: &Context<'_>,
    participants: &mut [Value],
    participant: Uuid,
    id: Uuid,
    reason: &'static str,
) -> Result<()> {
    let index = creature_index(participants, participant)?;
    active(&participants[index], id)?;
    let written = sqlx::query(
        "INSERT INTO grimoria.creature_concentration_ends(campaign_id,concentration_id)
        VALUES($1,$2) ON CONFLICT DO NOTHING",
    )
    .bind(context.campaign)
    .bind(id)
    .execute(&mut **tx)
    .await?
    .rows_affected();
    clear(&mut participants[index])?;
    if written == 0 {
        return Ok(());
    }
    retire_checks(
        tx,
        context.campaign,
        context.encounter,
        participant,
        Some(id),
    )
    .await?;
    let links: Vec<(Uuid, Uuid)> = sqlx::query_as(
        "SELECT participant_id,effect_id FROM grimoria.creature_concentration_targets
         WHERE concentration_id=$1 ORDER BY participant_id",
    )
    .bind(id)
    .fetch_all(&mut **tx)
    .await?;
    for (target, effect) in links {
        // A removed creature carrying a dependent effect may return. Its durable
        // end transition is applied when it is loaded back into Combat.
        let Some(row) = participants
            .iter_mut()
            .find(|row| uid(row, "id") == Some(target) && row["kind"] != "character")
        else {
            continue;
        };
        let mut effects = Effects::read(row.get("ruleEffects"))?;
        let duration = consequence_duration(context, target, reason == "expired");
        let consequence = effects.cast_consequence(effect, duration);
        if effects.settle_cast(effect, consequence.clone(), context.encounter, target)? {
            sqlx::query("UPDATE grimoria.creature_concentration_targets SET consequence=$2 WHERE effect_id=$1")
                .bind(effect).bind(consequence).execute(&mut **tx).await?;
            row["ruleEffects"] = effects.value();
            rules::advance_action_revision(row)?;
        }
    }
    sqlx::query("UPDATE grimoria.creature_concentration_targets SET ended_at=clock_timestamp() WHERE concentration_id=$1 AND ended_at IS NULL")
        .bind(id).execute(&mut **tx).await?;
    effects::retire_creature_concentration_dependents(
        tx,
        context.campaign,
        context.session,
        context.actor,
        context.command_id.ok_or_else(Problem::internal)?,
        id,
        reason == "expired",
    )
    .await?;
    game::record_event(tx, context.campaign, context.actor, game::GameEvent {
        kind:"combat.creature_concentration_ended", session_id:Some(context.session), character_id:None,
        command_id:context.command_id, before:Value::Null,
        after:json!({"_dmDetails":true,"encounterId":context.encounter,"participantId":participant,"concentrationId":id,"reason":reason}),
        disclosure:None,
    }).await?;
    Ok(())
}

fn clear(row: &mut Value) -> Result<()> {
    let fields = row.as_object_mut().ok_or_else(Problem::internal)?;
    fields.remove("creatureConcentration");
    fields.remove(creature_sphere::STATE_KEY);
    rules::advance_action_revision(row)
}

/// Reapply committed terminations without acquiring another participant's sheet
/// or updating the encounter row during a read.
pub(super) async fn reconcile(tx: &mut Tx<'_>, campaign: Uuid, stored: &mut Stored) -> Result<()> {
    let mut ids = Vec::new();
    let mut effects = Vec::new();
    for row in &stored.enc.participants {
        if let Some(id) = uid(&row["creatureConcentration"], "id") {
            ids.push(id);
        }
        effects.extend(
            row["ruleEffects"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|effect| uid(effect, "id")),
        );
    }
    let changed = reconcile_rows(
        tx,
        campaign,
        stored.enc.id,
        &mut stored.enc.participants,
        &ids,
        &effects,
    )
    .await?;
    if changed {
        stored.revision = stored
            .revision
            .checked_add(1)
            .ok_or_else(Problem::internal)?;
    }
    Ok(())
}

async fn reconcile_rows(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    encounter: Uuid,
    rows: &mut [Value],
    ids: &[Uuid],
    effect_ids: &[Uuid],
) -> Result<bool> {
    let ended: Vec<Uuid> = if ids.is_empty() {
        Vec::new()
    } else {
        sqlx::query_scalar(
            "SELECT concentration_id FROM grimoria.creature_concentration_ends
            WHERE campaign_id=$1 AND concentration_id=ANY($2)",
        )
        .bind(campaign)
        .bind(ids)
        .fetch_all(&mut **tx)
        .await?
    };
    let linked: Vec<(Uuid, Uuid, Option<Value>)> = if effect_ids.is_empty() {
        Vec::new()
    } else {
        sqlx::query_as(
            "SELECT target.participant_id,target.effect_id,target.consequence
            FROM grimoria.creature_concentration_targets target
            JOIN grimoria.combat_encounters e ON e.id=target.encounter_id
            WHERE e.campaign_id=$1 AND target.effect_id=ANY($2) AND target.ended_at IS NOT NULL
            ORDER BY target.ended_at,target.effect_id",
        )
        .bind(campaign)
        .bind(effect_ids)
        .fetch_all(&mut **tx)
        .await?
    };
    if ended.is_empty() && linked.is_empty() {
        return Ok(false);
    }
    let mut changed = false;
    for row in rows {
        if uid(&row["creatureConcentration"], "id").is_some_and(|id| ended.contains(&id)) {
            clear(row)?;
            changed = true;
        }
        let participant = required(row, "id")?;
        let mut dependencies = linked
            .iter()
            .filter(|(target, _, _)| *target == participant)
            .peekable();
        if dependencies.peek().is_none() {
            continue;
        }
        let mut effects = Effects::read(row.get("ruleEffects"))?;
        let mut settled = false;
        for (_, effect, consequence) in dependencies {
            settled |= effects.settle_cast(*effect, consequence.clone(), encounter, participant)?;
        }
        if settled {
            row["ruleEffects"] = effects.value();
            rules::advance_action_revision(row)?;
            changed = true;
        }
    }
    Ok(changed)
}

fn consequence_duration(context: &Context<'_>, target: Uuid, at_start: bool) -> Duration {
    if !context.running {
        return Duration::unanchored_participant(target, Anchor::TurnEnd, 1);
    }
    let rounds = if !at_start && context.turn_members.contains(&target) {
        2
    } else {
        1
    };
    Duration::new(context.encounter, target, None, Anchor::TurnEnd, rounds)
}

pub(super) async fn reconcile_return(
    tx: &mut Tx<'_>,
    row: &mut Value,
    campaign: Uuid,
    encounter: Uuid,
) -> Result<()> {
    let id = uid(row, "id").ok_or_else(Problem::internal)?;
    if let Some(concentration) = uid(&row["creatureConcentration"], "id") {
        reconcile_rows(
            tx,
            campaign,
            encounter,
            std::slice::from_mut(row),
            &[concentration],
            &[],
        )
        .await?;
    }
    let ended: Vec<Uuid> = sqlx::query_scalar(
        "SELECT effect_id FROM grimoria.creature_concentration_targets
         WHERE participant_id=$1 AND ended_at IS NOT NULL ORDER BY ended_at,effect_id",
    )
    .bind(id)
    .fetch_all(&mut **tx)
    .await?;
    if ended.is_empty() {
        return Ok(());
    }
    let mut effects = Effects::read(row.get("ruleEffects"))?;
    for effect in ended {
        let consequence = effects.cast_consequence(
            effect,
            Duration::unanchored_participant(id, Anchor::TurnEnd, 1),
        );
        effects.settle_cast(effect, consequence, encounter, id)?;
    }
    row["ruleEffects"] = effects.value();
    Ok(())
}

pub(super) async fn end_incapacitated(
    tx: &mut Tx<'_>,
    context: &Context<'_>,
    rows: &mut [Value],
) -> Result<()> {
    // Ending one effect can cause another bearer to become incapacitated.
    loop {
        let mut ended = None;
        for row in rows.iter() {
            if let Some(state) = focus(row)?
                && incapacitated(row)?
            {
                ended = Some((required(row, "id")?, state.id));
                break;
            }
        }
        let Some((participant, id)) = ended else {
            return Ok(());
        };
        finish(tx, context, rows, participant, id, "incapacitated").await?;
    }
}

pub(super) async fn suspend(
    tx: &mut Tx<'_>,
    context: &Context<'_>,
    participants: &mut [Value],
    removed: Option<Uuid>,
) -> Result<()> {
    for row in participants.iter_mut() {
        let participant = required(row, "id")?;
        if removed.is_some_and(|removed| removed != participant) {
            continue;
        }
        let Some(mut state) = focus(row)? else {
            continue;
        };
        if let Some(duration) = state.duration.as_mut() {
            duration.suspend(context.encounter);
        }
        row["creatureConcentration"] = json!(state);
        retire_checks(
            tx,
            context.campaign,
            context.encounter,
            participant,
            Some(state.id),
        )
        .await?;
        if removed.is_some() {
            sqlx::query("INSERT INTO grimoria.combat_creature_suspensions(encounter_id,participant_id,state) VALUES($1,$2,$3)")
                .bind(context.encounter).bind(participant).bind(DbJson(row)).execute(&mut **tx).await?;
        }
    }
    Ok(())
}

pub(super) async fn despawn(
    tx: &mut Tx<'_>,
    context: &Context<'_>,
    participants: &mut [Value],
    participant: Uuid,
) -> Result<()> {
    let index = creature_index(participants, participant)?;
    if let Some(state) = focus(&participants[index])? {
        finish(
            tx,
            context,
            participants,
            participant,
            state.id,
            "despawned",
        )
        .await?;
        end_incapacitated(tx, context, participants).await?;
    }
    Ok(())
}

pub(super) async fn tick(
    tx: &mut Tx<'_>,
    context: &Context<'_>,
    rows: &mut [Value],
    members: &std::collections::BTreeSet<Uuid>,
    boundary: Boundary,
) -> Result<()> {
    let mut expired = Vec::new();
    for row in rows.iter_mut() {
        let Some(mut state) = focus(row)? else {
            continue;
        };
        let id = required(row, "id")?;
        if !members.contains(&id) {
            continue;
        }
        if let Some(duration) = state.duration.as_mut() {
            if duration.tick(context.encounter, id, boundary) {
                expired.push((id, state.id));
            }
            row["creatureConcentration"] = json!(state);
        }
    }
    for (participant, id) in expired {
        finish(tx, context, rows, participant, id, "expired").await?;
    }
    end_incapacitated(tx, context, rows).await
}
