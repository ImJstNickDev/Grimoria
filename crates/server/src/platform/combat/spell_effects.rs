use super::{model::uid, *};
use crate::platform::game::effects::{
    CatalogEffect,
    combat::Effects,
    suppression::Origin,
    timing::{Anchor, Duration},
};
use crate::platform::game::transformation;
use grimoria_compendium::builder::EntryRef;
use std::collections::BTreeMap;

pub(in crate::platform) struct CastCreatureEffect<'a> {
    pub campaign: Uuid,
    pub encounter: Uuid,
    pub participant: Uuid,
    pub session: Uuid,
    pub expected_revision: i32,
    pub cast_id: Uuid,
    pub command: Uuid,
    pub source: &'a EntryRef,
    pub release: Uuid,
    pub concentration: Option<Uuid>,
    pub duration: Option<Duration>,
    pub whole_target_inside: bool,
    pub willing_attested: bool,
    pub cast_outcome_attested: bool,
    pub origin: Option<Origin>,
}

pub(in crate::platform) struct CastAttackCreature {
    pub id: Uuid,
    pub name: String,
    participant: Uuid,
}

impl CastAttackCreature {
    pub(in crate::platform) fn matches_declared(&self, id: Uuid) -> bool {
        self.id == id || self.participant == id
    }
}

pub(in crate::platform) async fn visible_cast_attack_creatures(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    session: Uuid,
    caster: Uuid,
    owner: &game::GameActor,
) -> Result<Vec<CastAttackCreature>> {
    let Some(stored) = load(tx, campaign, None, false)
        .await?
        .filter(|stored| stored.session == session && stored.enc.phase != Phase::Concluded)
    else {
        return Ok(Vec::new());
    };
    let viewer = projection::Viewer {
        account: owner.account_id,
        epoch: owner.membership_epoch,
        character: caster,
    };
    let projected = projection::player(&stored, &viewer, &Default::default());
    Ok(stored
        .enc
        .participants
        .iter()
        .filter_map(|row| {
            if row["kind"] == "character"
                || row["dead"] == true
                || transformation::object::is_effective(row)
            {
                return None;
            }
            let participant = uid(row, "id")?;
            let presentation = uid(row, "presentationId").unwrap_or(participant);
            let visible = projected["participants"]
                .as_array()?
                .iter()
                .find(|visible| {
                    uid(visible, "id").is_some_and(|id| id == participant || id == presentation)
                })?;
            if row["visibility"]["identity"] != true && visible["own"] != true {
                return None;
            }
            Some(CastAttackCreature {
                participant,
                id: uid(visible, "id")?,
                name: visible["name"].as_str()?.to_owned(),
            })
        })
        .collect())
}

pub(in crate::platform) async fn cast_creature_effect_targets(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &game::GameActor,
    caster: Uuid,
    cast_id: Uuid,
    origin: Option<Origin>,
) -> Result<Vec<Value>> {
    let Some(stored) = load(tx, campaign, None, false).await? else {
        return Ok(Vec::new());
    };
    let allowed = if actor.is_dm {
        None
    } else {
        let viewer = projection::Viewer {
            account: actor.account_id,
            epoch: actor.membership_epoch,
            character: caster,
        };
        Some(
            projection::player(&stored, &viewer, &Default::default())["participants"]
                .as_array()
                .cloned()
                .unwrap_or_default(),
        )
    };
    let used: BTreeMap<Uuid, Uuid> = sqlx::query_as(
        "SELECT participant_id,effect_id FROM grimoria.magic_cast_creature_effects WHERE cast_id=$1 AND encounter_id=$2",
    ).bind(cast_id).bind(stored.enc.id).fetch_all(&mut **tx).await?.into_iter().collect();
    let mut recipients = Vec::new();
    for row in &stored.enc.participants {
        let Some(id) = uid(row, "id")
            .filter(|_| row["kind"] != "character" && super::suppression::present(row))
        else {
            continue;
        };
        if transformation::object::is_effective(row) && !used.contains_key(&id) {
            continue;
        }
        let presentation = uid(row, "presentationId").unwrap_or(id);
        if let Some(allowed) = &allowed {
            if let Some(item) = allowed.iter().find(|row| {
                uid(row, "id").is_some_and(|alias| alias == id || alias == presentation)
            }) {
                recipients.push(json!({"encounterId":stored.enc.id,"participantId":item["id"],"name":item["name"]}));
            }
            continue;
        }
        let mut active = used.get(&id).filter(|effect| {
            uid(&row["transformation"], "effectId") == Some(**effect)
                && row["transformation"].get("suspended").is_none()
        });
        if active.is_some()
            && let Some(origin) = origin
            && super::suppression::suppresses_ongoing_spell(row, origin)?
        {
            active = None;
        }
        recipients.push(
            json!({"encounterId":stored.enc.id,"participantId":id,"presentationId":presentation,
            "name":row["name"],"expectedRevision":stored.revision,"applied":used.contains_key(&id),
            "manualDamage":row.pointer("/hpRules/mode").and_then(Value::as_str)==Some("manual"),
            "activeForm":active.map(|effect| {
                let body = &row["transformation"];
                if let Some(object) = body.get("object") {
                    json!({"effectId":effect,"object":object})
                } else {
                    json!({"effectId":effect,"form":body["form"]})
                }
            })}),
        );
    }
    Ok(recipients)
}

pub(in crate::platform) async fn transformation_challenge(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    session: Uuid,
    encounter: Uuid,
    participant: Uuid,
) -> Result<f64> {
    let active = load(tx, campaign, Some(encounter), false)
        .await?
        .filter(|stored| stored.session == session && stored.enc.phase != Phase::Concluded)
        .ok_or_else(Problem::missing)?;
    transformation::creature::challenge(active.enc.participant(participant)?)
}

pub(in crate::platform) struct CreatureFormChoice<'a> {
    pub encounter: Uuid,
    pub participant: Uuid,
    pub expected_revision: i32,
    pub choice: transformation::reselection::Choice<'a>,
}

pub(in crate::platform) async fn reselect_creature_forms(
    tx: &mut Tx<'_>,
    actor: &game::GameActor,
    campaign: Uuid,
    session: Uuid,
    cast: Uuid,
    command: Uuid,
    before_payment: Option<(Uuid, i32)>,
    origin: Origin,
    choices: &[CreatureFormChoice<'_>],
) -> Result<Vec<Value>> {
    let Some(initial) = choices.first() else {
        return Ok(Vec::new());
    };
    let mut stored = load(tx, campaign, Some(initial.encounter), true)
        .await?
        .filter(|stored| stored.session == session && stored.enc.phase != Phase::Concluded)
        .ok_or_else(Problem::missing)?;
    let before = stored.clone();
    let required_revision = before_payment
        .filter(|(encounter, _)| *encounter == stored.enc.id)
        .map_or(stored.revision, |(_, revision)| revision);
    for selected in choices {
        if selected.encounter != stored.enc.id {
            return Err(Problem::conflict(
                "Le creature devono appartenere allo stesso incontro.",
            ));
        }
        check_revision(required_revision, selected.expected_revision)?;
        let linked: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM grimoria.magic_cast_creature_effects
             WHERE cast_id=$1 AND encounter_id=$2 AND participant_id=$3 AND effect_id=$4 AND ended_at IS NULL)",
        ).bind(cast).bind(selected.encounter).bind(selected.participant).bind(selected.choice.effect)
            .fetch_one(&mut **tx).await?;
        if !linked {
            return Err(Problem::missing());
        }
        let target = stored
            .enc
            .participants
            .iter_mut()
            .find(|row| {
                uid(row, "id") == Some(selected.participant)
                    && row["kind"] != "character"
                    && row["dead"] != true
                    && super::suppression::present(row)
            })
            .ok_or_else(Problem::missing)?;
        if super::suppression::suppresses_ongoing_spell(target, origin)? {
            return Err(Problem::conflict(
                "L’antimagia sospende la trasformazione di questo destinatario.",
            ));
        }
        transformation::creature::replace(tx, campaign, target, &selected.choice).await?;
        rules::advance_action_revision(target)?;
    }
    let scope = Scope {
        campaign,
        actor,
        cmd: Some(command),
    };
    let context = stored.context(&scope);
    creature_focus::end_incapacitated(tx, &context, &mut stored.enc.participants).await?;
    super::creature_cones::reconcile(tx, &scope, &mut stored).await?;
    stored.revision = stored
        .revision
        .checked_add(1)
        .ok_or_else(Problem::internal)?;
    stored.persist(tx).await?;
    let changed = choices
        .iter()
        .map(|selected| {
            json!({"participantId":selected.participant,
        "effectId":selected.choice.effect,"encounterId":stored.enc.id,"revision":stored.revision})
        })
        .collect::<Vec<_>>();
    scope
        .log(
            tx,
            &stored,
            "combat.effect.transition",
            json!({"intentId":cast,"forms":changed,"_dmDetails":true}),
        )
        .await?;
    projection::notify(tx, campaign, Some(&before), Some(&stored)).await?;
    Ok(changed)
}

pub(in crate::platform) async fn apply_cast_creature_effect(
    tx: &mut Tx<'_>,
    actor: &game::GameActor,
    effect: CastCreatureEffect<'_>,
    form: Option<(transformation::Definition, &transformation::Selection)>,
    object: Option<transformation::object::Form<'_>>,
) -> Result<Value> {
    if !actor.is_dm {
        return Err(Problem::forbidden());
    }
    game::concentration::lock(tx, effect.campaign).await?;
    let Some(mut stored) = load(tx, effect.campaign, Some(effect.encounter), true)
        .await?
        .filter(|stored| stored.enc.phase != Phase::Concluded && stored.session == effect.session)
    else {
        return Err(Problem::missing());
    };
    check_revision(stored.revision, effect.expected_revision)?;
    let previous = stored.clone();
    let target = stored
        .enc
        .participants
        .iter_mut()
        .find(|row| uid(row, "id") == Some(effect.participant) && row["kind"] != "character")
        .ok_or_else(Problem::missing)?;
    if target["dead"] == true
        || !super::suppression::present(target)
        || transformation::object::is_effective(target)
    {
        return Err(Problem::conflict(
            "La creatura non è un bersaglio disponibile.",
        ));
    }
    let duration = if effect.concentration.is_none() {
        effect.duration
    } else {
        let active: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT FROM grimoria.character_concentrations
             WHERE campaign_id=$1 AND id=$2 AND ended_at IS NULL)",
        )
        .bind(effect.campaign)
        .bind(effect.concentration)
        .fetch_one(&mut **tx)
        .await?;
        if !active {
            return Err(Problem::conflict(
                "La concentrazione del lancio è terminata.",
            ));
        }
        // The caster owns the count. The dependency ends with that instance.
        None
    };
    let mut effects = Effects::read(target.get("ruleEffects"))?;
    effects
        .attach_cast(
            tx,
            CatalogEffect {
                source: effect.source,
                release: effect.release,
                instance: effect.command,
                concentration: effect.concentration,
                duration,
                whole_target_inside: effect.whole_target_inside,
                willing_attested: effect.willing_attested,
            },
            form.is_some() || object.is_some(),
            effect.cast_outcome_attested,
        )
        .await?;
    if let Some(code) = effects.condition_code(effect.command)
        && rules::immune_to_condition(tx, target, &code).await?
    {
        return Err(Problem::conflict(
            "La creatura è immune a questa condizione.",
        ));
    }
    effects.record_spell_origin(
        effect.command,
        effect.origin,
        super::suppression::positions(target)?,
    )?;
    let potential = effects.cast_consequence(
        effect.command,
        Duration::unanchored_participant(effect.participant, Anchor::TurnEnd, 1),
    );
    let linked = sqlx::query(
        "INSERT INTO grimoria.magic_cast_creature_effects
         (cast_id,campaign_id,encounter_id,participant_id,effect_id,concentration_id,potential_consequence)
         VALUES($1,$2,$3,$4,$5,$6,$7) ON CONFLICT(cast_id,encounter_id,participant_id) DO NOTHING",
    )
    .bind(effect.cast_id)
    .bind(effect.campaign)
    .bind(effect.encounter)
    .bind(effect.participant)
    .bind(effect.command)
    .bind(effect.concentration)
    .bind(potential)
    .execute(&mut **tx)
    .await?;
    if linked.rows_affected() != 1 {
        return Err(Problem::conflict(
            "L’effetto del lancio è già stato applicato alla creatura.",
        ));
    }
    target["ruleEffects"] = effects.value();
    if let Some((definition, selected)) = form {
        transformation::creature::start(
            tx,
            effect.campaign,
            target,
            effect.command,
            definition,
            selected,
        )
        .await?;
        transformation::creature::reconcile(target, false)?;
    } else if let Some(object) = &object {
        transformation::object::start_creature(target, effect.command, object)?;
        transformation::creature::reconcile(target, false)?;
    }
    rules::advance_action_revision(target)?;
    stored.refresh_object_turns(tx, effect.campaign).await?;
    let scope = Scope {
        campaign: effect.campaign,
        actor,
        cmd: Some(effect.command),
    };
    let context = stored.context(&scope);
    creature_focus::end_incapacitated(tx, &context, &mut stored.enc.participants).await?;
    super::creature_cones::reconcile(tx, &scope, &mut stored).await?;
    stored.revision = stored
        .revision
        .checked_add(1)
        .ok_or_else(Problem::internal)?;
    stored.persist(tx).await?;
    scope.log(
        tx,&stored,"combat.effect.transition",
        json!({"effectId":effect.command,"participantId":effect.participant,"intentId":effect.cast_id,"_dmDetails":true}),
    ).await?;
    projection::notify(tx, effect.campaign, Some(&previous), Some(&stored)).await?;
    Ok(
        json!({"effectId":effect.command,"encounterId":effect.encounter,
        "participantId":effect.participant,"revision":stored.revision,"intentId":effect.cast_id}),
    )
}

/// The attestation command takes encounter locks before locking any sheets.
pub(in crate::platform) async fn lock_concentration_forms(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    concentration: Uuid,
) -> Result<()> {
    sqlx::query(
        "SELECT id FROM grimoria.combat_encounters e
         WHERE e.campaign_id=$1 AND (e.ended_at IS NULL OR EXISTS (
            SELECT FROM grimoria.magic_cast_creature_effects l
            WHERE l.campaign_id=$1 AND l.concentration_id=$2 AND l.encounter_id=e.id AND l.ended_at IS NULL))
         ORDER BY e.id FOR UPDATE",
    )
    .bind(campaign)
    .bind(concentration)
    .fetch_all(&mut **tx)
    .await?;
    Ok(())
}

pub(in crate::platform) async fn stabilize_concentration_forms(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    concentration: Uuid,
) -> Result<Vec<Uuid>> {
    let links: Vec<(Uuid, Uuid, Uuid)> = sqlx::query_as(
        "SELECT encounter_id,participant_id,effect_id FROM grimoria.magic_cast_creature_effects
         WHERE campaign_id=$1 AND concentration_id=$2 AND ended_at IS NULL ORDER BY effect_id",
    )
    .bind(campaign)
    .bind(concentration)
    .fetch_all(&mut **tx)
    .await?;
    let mut stabilized = Vec::new();
    for (encounter, participant, effect) in links {
        let current = load(tx, campaign, None, false).await?;
        let candidate = current.filter(|stored| {
            stored
                .enc
                .participants
                .iter()
                .any(|row| uid(row, "id") == Some(participant))
        });
        let Some(mut stored) = (match candidate {
            Some(active) => Some(active),
            None => load(tx, campaign, Some(encounter), false).await?,
        }) else {
            continue;
        };
        let previous = stored.clone();
        let Some(target) = stored
            .enc
            .participants
            .iter_mut()
            .find(|row| uid(row, "id") == Some(participant))
        else {
            continue;
        };
        if !game::effects::stabilize_form(target, "ruleEffects", concentration, effect)? {
            continue;
        }
        rules::advance_action_revision(target)?;
        stored.persist(tx).await?;
        sqlx::query("UPDATE grimoria.magic_cast_creature_effects SET concentration_id=NULL WHERE effect_id=$1")
            .bind(effect).execute(&mut **tx).await?;
        if stored.enc.phase != Phase::Concluded {
            projection::notify(tx, campaign, Some(&previous), Some(&stored)).await?;
        }
        stabilized.push(effect);
    }
    Ok(stabilized)
}

/// A PF command can end a concentration while it owns a sheet lock. The
/// durable transition is stored separately so the command never needs to
/// acquire an encounter write lock after that sheet lock.
pub(in crate::platform) async fn retire_concentration(
    tx: &mut Tx<'_>,
    actor: &game::GameActor,
    end: &game::concentration::End,
) -> Result<()> {
    let campaign = end.campaign;
    let concentration = end.id;
    let at_start = end.reason == "expired";
    summons::concentration_ended(tx, actor, end).await?;
    let links: Vec<(Uuid, Uuid, Option<Value>)> = sqlx::query_as(
        "SELECT effect_id,participant_id,potential_consequence FROM grimoria.magic_cast_creature_effects
         WHERE campaign_id=$1 AND concentration_id=$2 AND ended_at IS NULL",
    )
    .bind(campaign)
    .bind(concentration)
    .fetch_all(&mut **tx)
    .await?;
    if links.is_empty() {
        return Ok(());
    }

    let active = load(tx, campaign, None, false).await?;
    let before = active.clone();
    let mut after = active;
    for (instance, participant, mut consequence) in links {
        if let Some(stored) = after.as_mut()
            && let Some(index) = stored
                .enc
                .participants
                .iter()
                .position(|row| uid(row, "id") == Some(participant))
        {
            let duration = if stored.enc.phase == Phase::Running {
                let current = stored.is_acting(participant);
                Duration::new(
                    stored.enc.id,
                    participant,
                    None,
                    Anchor::TurnEnd,
                    if current && !at_start { 2 } else { 1 },
                )
            } else {
                Duration::unanchored_participant(participant, Anchor::TurnEnd, 1)
            };
            let target = &mut stored.enc.participants[index];
            let effects = Effects::read(target.get("ruleEffects"))?;
            consequence = effects.cast_consequence(instance, duration);
        }
        sqlx::query(
            "UPDATE grimoria.magic_cast_creature_effects
             SET ended_at=clock_timestamp(),consequence=$3
             WHERE campaign_id=$1 AND effect_id=$2 AND ended_at IS NULL",
        )
        .bind(campaign)
        .bind(instance)
        .bind(consequence)
        .execute(&mut **tx)
        .await?;
    }
    if let Some(stored) = after.as_mut() {
        reconcile(tx, campaign, stored).await?;
    }
    projection::notify(tx, campaign, before.as_ref(), after.as_ref()).await
}

pub(super) async fn reconcile(tx: &mut Tx<'_>, campaign: Uuid, stored: &mut Stored) -> Result<()> {
    let subjects: Vec<_> = stored
        .enc
        .participants
        .iter()
        .filter(|row| row["kind"] != "character")
        .filter_map(|row| uid(row, "id"))
        .collect();
    if subjects.is_empty() {
        return Ok(());
    }
    let ended: Vec<(Uuid, Uuid, Option<Value>)> = sqlx::query_as(
        "SELECT effect_id,participant_id,consequence FROM grimoria.magic_cast_creature_effects
         WHERE campaign_id=$1 AND participant_id=ANY($2) AND ended_at IS NOT NULL AND NOT settled
         ORDER BY ended_at,effect_id",
    )
    .bind(campaign)
    .bind(subjects)
    .fetch_all(&mut **tx)
    .await?;
    for (instance, participant, consequence) in ended {
        if stored.settled_cast_effects.contains(&instance) {
            continue;
        }
        let target = stored
            .enc
            .participants
            .iter_mut()
            .find(|row| uid(row, "id") == Some(participant))
            .ok_or_else(Problem::internal)?;
        let mut effects = Effects::read(target.get("ruleEffects"))?;
        if effects.settle_cast(instance, consequence, stored.enc.id, participant)? {
            target["ruleEffects"] = effects.value();
            transformation::creature::reconcile(target, false)?;
            rules::advance_action_revision(target)?;
            stored.revision = stored
                .revision
                .checked_add(1)
                .ok_or_else(Problem::internal)?;
        }
        stored.settled_cast_effects.push(instance);
    }
    Ok(())
}
