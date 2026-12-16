use super::*;

#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Profile {
    pub within_minutes: u32,
    pub destination_label: String,
}

#[derive(Clone, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct Seal {
    item_release_digest: String,
    item_entry_fingerprint: String,
    creature_release_digest: String,
    creature_entry_fingerprint: String,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Episode {
    id: Uuid,
    creature_id: Uuid,
    creature_reference: Reference,
    death_encounter_id: Uuid,
    death_visit: Option<i32>,
    death_command_id: Option<Uuid>,
    seal: Seal,
    confirmation: Option<Confirmation>,
    reversed_by: Option<Uuid>,
}

impl Episode {
    fn pending(&self) -> bool {
        self.confirmation.is_none() && self.reversed_by.is_none()
    }
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct Confirmation {
    command_id: Uuid,
    reformed_at_minutes: u32,
    observed_at_minutes: u32,
    hit_points: u32,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Attestation {
    item_id: Uuid,
    episode_id: Uuid,
    destination_confirmed: bool,
    destination_label: String,
    reformed_at_minutes: u32,
    observed_at_minutes: u32,
    hit_points: u32,
}

async fn seal(tx: &mut Tx<'_>, pins: &Pins) -> Result<Seal> {
    let (item_release_digest, item_entry_fingerprint, creature_release_digest, creature_entry_fingerprint) =
        sqlx::query_as(
            "SELECT ir.digest,i.fingerprint,cr.digest,c.fingerprint
             FROM grimoria.catalog_entries i JOIN grimoria.catalog_releases ir ON ir.id=i.release_id
             CROSS JOIN grimoria.catalog_entries c JOIN grimoria.catalog_releases cr ON cr.id=c.release_id
             WHERE (i.release_id,i.entry_id,i.revision)=($1,$2,$3)
               AND (c.release_id,c.entry_id,c.revision)=($4,$5,$6)",
        )
        .bind(pins.item_release).bind(&pins.item.entry_id).bind(pins.item.revision)
        .bind(pins.creature.release_id).bind(&pins.creature.entry_id).bind(pins.creature.revision)
        .fetch_optional(&mut **tx).await?.ok_or_else(unavailable)?;
    Ok(Seal {
        item_release_digest,
        item_entry_fingerprint,
        creature_release_digest,
        creature_entry_fingerprint,
    })
}

fn profile(pins: &Pins) -> Option<&Profile> {
    pins.service.as_ref()?.reformation.as_ref()
}

async fn save(tx: &mut Tx<'_>, s: &Stored, item: Uuid, episode: &Episode) -> Result<()> {
    sqlx::query(
        "UPDATE grimoria.combat_bound_creature_calls SET life_state=$3
         WHERE encounter_id=$1 AND item_id=$2",
    )
    .bind(s.enc.id)
    .bind(item)
    .bind(DbJson(episode))
    .execute(&mut **tx)
    .await?;
    Ok(())
}

pub(super) async fn observe(
    tx: &mut Tx<'_>,
    scope: &Scope<'_>,
    s: &Stored,
    creature_id: Uuid,
    dead: bool,
) -> Result<()> {
    let binding: Option<Binding> = sqlx::query_as(
        "SELECT item_id,creature_id,bearer_id,pins,attached,absence,call_state,life_state
         FROM grimoria.combat_bound_creature_calls WHERE campaign_id=$1 AND encounter_id=$2 AND creature_id=$3",
    )
    .bind(scope.campaign).bind(s.enc.id).bind(creature_id).fetch_optional(&mut **tx).await?;
    let Some(binding) = binding else {
        return Ok(());
    };
    if profile(&binding.pins).is_none() {
        return Ok(());
    }
    let member = s.enc.participant(creature_id)?;
    if member["reference"] != json!(binding.pins.creature) {
        return Err(unavailable());
    }
    if dead && binding.attached {
        if binding
            .life_state
            .as_ref()
            .is_some_and(|episode| episode.pending())
        {
            return Ok(());
        }
        let episode = Episode {
            id: Uuid::new_v4(),
            creature_id,
            creature_reference: binding.pins.creature.clone(),
            death_encounter_id: s.enc.id,
            death_visit: (s.enc.phase == Phase::Running).then_some(s.enc.frontier),
            death_command_id: scope.cmd,
            seal: seal(tx, &binding.pins).await?,
            confirmation: None,
            reversed_by: None,
        };
        save(tx, s, binding.item_id, &episode).await?;
        scope.log(tx, s, "combat.boundCreature.reformationPending", json!({
            "itemId":binding.item_id,"creatureId":creature_id,"episodeId":episode.id,
            "deathEncounterId":episode.death_encounter_id,"deathVisit":episode.death_visit,"seal":episode.seal
        })).await?;
    } else if !dead && let Some(previous) = binding.life_state.filter(|episode| episode.pending()) {
        let mut episode = previous.0;
        episode.reversed_by = Some(scope.cmd.ok_or_else(Problem::internal)?);
        save(tx, s, binding.item_id, &episode).await?;
        scope
            .log(
                tx,
                s,
                "combat.boundCreature.deathReversed",
                json!({
                    "itemId":binding.item_id,"creatureId":creature_id,"episodeId":episode.id
                }),
            )
            .await?;
    }
    Ok(())
}

pub(super) async fn attest(
    tx: &mut Tx<'_>,
    scope: &Scope<'_>,
    s: &Stored,
    input: Attestation,
) -> Result<Value> {
    let binding = binding(tx, scope, s, input.item_id).await?;
    let profile = profile(&binding.pins).ok_or_else(unavailable)?;
    let episode = binding
        .life_state
        .as_ref()
        .filter(|episode| {
            episode.id == input.episode_id
                && episode.pending()
                && episode.creature_id == binding.creature_id
                && json!(episode.creature_reference) == json!(binding.pins.creature)
        })
        .ok_or_else(unavailable)?;
    let mut member = binding.absence.clone().ok_or_else(|| {
        Problem::conflict("Registra l’assenza della creatura prima di attestare la riformazione.")
    })?;
    if s.enc.participant(binding.creature_id).is_ok()
        || uid(&member, "id") != Some(episode.creature_id)
        || member["reference"] != json!(episode.creature_reference)
        || (member["dead"] != true && member["life"] != "dead")
        || seal(tx, &binding.pins).await? != episode.seal
    {
        return Err(unavailable());
    }
    crate::platform::catalog::provenance::ensure_snapshot(tx, scope.campaign, &member).await?;
    if !input.destination_confirmed || input.destination_label != profile.destination_label {
        return Err(Problem::bad(
            "Attesta il luogo di riformazione previsto dal profilo.",
        ));
    }
    if input.reformed_at_minutes > profile.within_minutes
        || input.observed_at_minutes < input.reformed_at_minutes
    {
        return Err(Problem::bad(
            "Verifica il momento della riformazione e il momento dell’osservazione.",
        ));
    }
    let max = member["maxHp"].as_u64().ok_or_else(unavailable)?;
    if input.hit_points == 0 || u64::from(input.hit_points) > max {
        return Err(Problem::bad(
            "Indica i punti ferita correnti entro il massimo della creatura.",
        ));
    }
    member["dead"] = json!(false);
    member["hp"] = json!(input.hit_points);
    if member["life"] == "dead" {
        member
            .as_object_mut()
            .ok_or_else(Problem::internal)?
            .remove("life");
    }
    member
        .as_object_mut()
        .ok_or_else(Problem::internal)?
        .remove("lastObservedHealth");
    let mut episode = episode.0.clone();
    episode.confirmation = Some(Confirmation {
        command_id: scope.cmd.ok_or_else(Problem::internal)?,
        reformed_at_minutes: input.reformed_at_minutes,
        observed_at_minutes: input.observed_at_minutes,
        hit_points: input.hit_points,
    });
    sqlx::query(
        "UPDATE grimoria.combat_bound_creature_calls SET absence=$3,life_state=$4
         WHERE encounter_id=$1 AND item_id=$2",
    )
    .bind(s.enc.id)
    .bind(binding.item_id)
    .bind(&member)
    .bind(DbJson(&episode))
    .execute(&mut **tx)
    .await?;
    sqlx::query(
        "INSERT INTO grimoria.combat_creature_suspensions(encounter_id,participant_id,state)
         VALUES($1,$2,$3) ON CONFLICT (encounter_id,participant_id) DO UPDATE SET state=EXCLUDED.state",
    )
    .bind(s.enc.id).bind(binding.creature_id).bind(&member).execute(&mut **tx).await?;
    if binding.attached {
        notify_bearer(tx, scope, s, &binding).await?;
    }
    Ok(json!({
        "itemId":binding.item_id,"creatureId":binding.creature_id,"episodeId":episode.id,
        "destinationLabel":profile.destination_label,"confirmation":episode.confirmation,"seal":episode.seal
    }))
}

pub(super) fn project(binding: &Binding, s: &Stored) -> Option<Value> {
    let profile = profile(&binding.pins)?;
    let episode = binding.life_state.as_ref()?;
    Some(json!({
        "episodeId":episode.id,"pending":episode.pending(),
        "canAttest":episode.pending() && binding.absence.is_some() && s.enc.participant(binding.creature_id).is_err(),
        "destinationLabel":profile.destination_label,"withinMinutes":profile.within_minutes,
        "maximumHitPoints":binding.absence.as_ref().and_then(|row| row["maxHp"].as_u64()),
        "confirmation":episode.confirmation,"reversedBy":episode.reversed_by
    }))
}
