use super::{model::*, *};
use std::collections::{BTreeMap, BTreeSet};

pub(super) async fn list(tx: &mut Tx<'_>, campaign: Uuid) -> Result<Vec<Value>> {
    Ok(sqlx::query_scalar("SELECT r.body || jsonb_build_object('id',d.id,'revision',d.revision) FROM grimoria.combat_definitions d JOIN grimoria.combat_definition_revisions r ON (r.definition_id,r.revision)=(d.id,d.revision) WHERE d.campaign_id=$1 ORDER BY lower(r.body->>'title'),d.id")
        .bind(campaign).fetch_all(&mut **tx).await?)
}

pub(super) async fn stat_block(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &game::GameActor,
    r: &Reference,
) -> Result<Value> {
    options::require_module_tx(tx, campaign, "compendium").await?;
    Ok(sqlx::query_scalar("SELECT COALESCE(e.entry->'data'->'statBlock', '{}'::jsonb)
         FROM grimoria.catalog_visible_entries($1,$2,true) v
         JOIN grimoria.catalog_entries e USING(release_id,entry_id)
         WHERE e.release_id=$3 AND e.entry_id=$4 AND e.revision=$5 AND e.kind IN ('creature','npc')")
        .bind(campaign).bind(actor.account_id).bind(r.release_id).bind(&r.entry_id).bind(r.revision).fetch_one(&mut **tx).await?)
}
async fn load(tx: &mut Tx<'_>, campaign: Uuid, id: Uuid) -> Result<(i32, Definition)> {
    let (rev,sqlx::types::Json(d))=sqlx::query_as("SELECT d.revision,r.body FROM grimoria.combat_definitions d JOIN grimoria.combat_definition_revisions r ON (r.definition_id,r.revision)=(d.id,d.revision) WHERE d.campaign_id=$1 AND d.id=$2 FOR UPDATE OF d")
        .bind(campaign).bind(id).fetch_one(&mut **tx).await?;
    Ok((rev, d))
}
pub(super) async fn save(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &game::GameActor,
    c: &Command,
) -> Result<Value> {
    let id = uid(&c.payload, "id");
    let (dst, rev, d) = if c.kind == "duplicateDefinition" {
        let (rev, mut d) = load(tx, campaign, required(&c.payload, "id")?).await?;
        check_revision(rev, c.expected_revision)?;
        d.title = format!("{} · copia", d.title.chars().take(150).collect::<String>());
        (Uuid::new_v4(), 1, d)
    } else {
        let rev = if let Some(id) = id {
            let (rev, _) = load(tx, campaign, id).await?;
            check_revision(rev, c.expected_revision)?;
            rev + 1
        } else {
            check_revision(0, c.expected_revision)?;
            1
        };
        (
            id.unwrap_or_else(Uuid::new_v4),
            rev,
            decode(c.payload.clone())?,
        )
    };
    d.check()?;
    for seed in &d.creatures {
        if let Some(r) = &seed.reference {
            stat_block(tx, campaign, actor, r).await?;
        }
        if let Some(progression) = &seed.creature_progression {
            super::creature_focus::validate_progression(tx, campaign, progression).await?;
        }
    }
    if rev == 1 {
        sqlx::query(
            "INSERT INTO grimoria.combat_definitions(id,campaign_id,revision) VALUES($1,$2,1)",
        )
        .bind(dst)
        .bind(campaign)
        .execute(&mut **tx)
        .await?;
    } else {
        sqlx::query("UPDATE grimoria.combat_definitions SET revision=$2 WHERE id=$1")
            .bind(dst)
            .bind(rev)
            .execute(&mut **tx)
            .await?;
    }
    sqlx::query("INSERT INTO grimoria.combat_definition_revisions(definition_id,revision,body) VALUES($1,$2,$3)").bind(dst).bind(rev).bind(sqlx::types::Json(d)).execute(&mut **tx).await?;
    Ok(json!({"id":dst,"revision":rev}))
}
pub(super) async fn start(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    session: Uuid,
    actor: &game::GameActor,
    c: &Command,
) -> Result<Stored> {
    if sqlx::query_scalar::<_,bool>("SELECT EXISTS(SELECT FROM grimoria.combat_encounters WHERE campaign_id=$1 AND ended_at IS NULL)").bind(campaign).fetch_one(&mut **tx).await? {return Err(Problem::conflict("È già in corso un incontro."));}
    let id = uid(&c.payload, "definitionId");
    let (rev, d) = if let Some(id) = id {
        let (rev, d) = load(tx, campaign, id).await?;
        let expected = c
            .payload
            .get("definitionRevision")
            .map(|v| decode::<i32>(v.clone()))
            .transpose()?
            .unwrap_or(c.expected_revision);
        check_revision(rev, expected)?;
        (Some(rev), d)
    } else {
        (None, decode(c.payload.clone())?)
    };
    d.check()?;
    let mut enc = Encounter::new(d.title, d.mode);
    enc.revised_movement = sqlx::query_scalar::<_, bool>(
        "SELECT ruleset = '2024' FROM grimoria.campaign_catalog_locks WHERE campaign_id = $1",
    )
    .bind(campaign)
    .fetch_optional(&mut **tx)
    .await?
    .unwrap_or_default();
    enc.notes = d.notes;
    let chars: Vec<Uuid> = decode(c.payload.get("characters").cloned().unwrap_or(json!([])))?;
    if chars.len() > 100 || chars.iter().collect::<BTreeSet<_>>().len() != chars.len() {
        return Err(Problem::bad("Verifica i personaggi selezionati."));
    }
    for cid in chars {
        add_character(tx, campaign, &mut enc, cid).await?;
    }
    add_creatures(tx, campaign, actor, &mut enc, d.creatures).await?;
    if enc.rows.is_empty() {
        return Err(Problem::bad(
            "Aggiungi almeno un partecipante all’incontro.",
        ));
    }
    sqlx::query("INSERT INTO grimoria.combat_encounters(id,campaign_id,session_id,definition_id,definition_revision,state) VALUES($1,$2,$3,$4,$5,$6)")
        .bind(enc.id).bind(campaign).bind(session).bind(id).bind(rev).bind(sqlx::types::Json(&enc)).execute(&mut **tx).await?;
    record_character_entries(tx, enc.id, &enc.participants).await?;
    Ok(Stored {
        revision: 1,
        session,
        definition: id,
        definition_revision: rev,
        roll: None,
        enc,
        object_characters: Default::default(),
        bound_creature_controllers: Default::default(),
        settled_cast_effects: Vec::new(),
    })
}
pub(super) async fn record_character_entries(
    tx: &mut Tx<'_>,
    encounter: Uuid,
    participants: &[Value],
) -> Result<()> {
    if participants
        .iter()
        .any(|participant| uid(participant, "characterId").is_some())
    {
        sqlx::query(
            r#"INSERT INTO grimoria.combat_character_participations
                 (encounter_id, participant_id, character_id, name)
               SELECT $1, p.id, p."characterId", p.name
               FROM jsonb_to_recordset($2::jsonb) AS p(id uuid, "characterId" uuid, name text)
               WHERE p."characterId" IS NOT NULL"#,
        )
        .bind(encounter)
        .bind(DbJson(participants))
        .execute(&mut **tx)
        .await?;
    }
    Ok(())
}

pub(super) async fn add_character(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    enc: &mut Encounter,
    cid: Uuid,
) -> Result<()> {
    if enc.participants.len() >= 150
        || enc
            .participants
            .iter()
            .any(|p| uid(p, "characterId") == Some(cid))
    {
        return Err(Problem::bad(
            "Il personaggio è già presente o l’incontro è pieno.",
        ));
    }
    let (name,owner,joined):(String,Uuid,time::OffsetDateTime)=sqlx::query_as("SELECT c.name,c.account_id,m.joined_at FROM grimoria.characters c JOIN grimoria.memberships m ON (m.campaign_id,m.account_id)=(c.campaign_id,c.account_id) JOIN grimoria.accounts a ON a.id=m.account_id WHERE c.campaign_id=$1 AND c.id=$2 AND c.status='active' AND m.role='player' AND m.revoked_at IS NULL AND NOT a.suspended FOR SHARE OF c,m,a").bind(campaign).bind(cid).fetch_one(&mut **tx).await?;
    let pid = Uuid::new_v4();
    let row = Uuid::new_v4();
    enc.rows.push(Row {
        id: row,
        name: name.clone(),
        total: None,
        members: vec![pid],
    });
    enc.participants.push(json!({"id":pid,"presentationId":Uuid::new_v4(),"name":name,"kind":"character","characterId":cid,"account":owner,"epoch":game::membership_epoch(campaign,owner,joined),"rowId":row,"visibility":{"identity":true,"initiative":true}}));
    Ok(())
}
pub(super) async fn add_creatures(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &game::GameActor,
    enc: &mut Encounter,
    seeds: Vec<Seed>,
) -> Result<()> {
    add_creatures_with_provider(tx, campaign, actor, enc, seeds, None, None).await
}

pub(super) fn ensure_capacity(enc: &Encounter, quantity: usize) -> Result<()> {
    if enc
        .participants
        .len()
        .checked_add(quantity)
        .is_none_or(|total| total > 150)
    {
        return Err(Problem::bad("Limite di 150 partecipanti raggiunto."));
    }
    Ok(())
}

pub(super) async fn add_creatures_with_provider(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &game::GameActor,
    enc: &mut Encounter,
    seeds: Vec<Seed>,
    cast_level: Option<u8>,
    mut pinned_block: Option<Value>,
) -> Result<()> {
    if pinned_block.is_some() && seeds.len() != 1 {
        return Err(Problem::internal());
    }
    let mut groups = BTreeMap::new();
    if seeds.len() > 150 {
        return Err(Problem::bad("Troppi partecipanti."));
    }
    for seed in seeds {
        seed.validate()?;
        if let Some(progression) = &seed.creature_progression {
            super::creature_focus::validate_progression(tx, campaign, progression).await?;
        }
        ensure_capacity(enc, seed.quantity)?;
        let mut joined_row = None;
        if let Some(cid) = seed.controller {
            let controller = enc
                .participants
                .iter()
                .find(|p| uid(p, "characterId") == Some(cid))
                .ok_or_else(|| Problem::bad("Aggiungi il controllore all’incontro."))?;
            if seed.shared_turn {
                joined_row = uid(controller, "rowId");
            }
        }
        let block = if let Some(block) = pinned_block.take() {
            block
        } else if let Some(r) = &seed.reference {
            stat_block(tx, campaign, actor, r).await?
        } else {
            json!({})
        };
        let hp = seed
            .max_hp
            .or(block["hitPoints"].as_i64())
            .or(creature_stats::cast_hit_points(&block, cast_level)?)
            .filter(|v| *v > 0)
            .ok_or_else(|| Problem::bad("Indica i PF massimi della creatura."))?;
        let ac = if let Some(value) = seed.armor_class {
            Some(value)
        } else {
            let source = creature_stats::Source {
                campaign,
                actor,
                reference: seed.reference.as_ref(),
                creator: seed
                    .controller
                    .filter(|_| cast_level.is_some() || seed.creator_binding == Some(true)),
                cast_level,
            };
            creature_stats::armor(tx, source, &block).await?
        };
        let speed = seed.speed_feet.or_else(|| {
            block["movement"]
                .as_array()?
                .iter()
                .find(|m| m["mode"] == "walk")?["feet"]
                .as_i64()
        });
        for i in 0..seed.quantity {
            let name = if seed.quantity == 1 {
                seed.name.clone()
            } else {
                format!("{} {}", seed.name, i + 1)
            };
            let group = seed.group.as_deref().filter(|s| !s.trim().is_empty());
            let row = joined_row.unwrap_or_else(|| {
                group
                    .map(|g| *groups.entry(g.to_owned()).or_insert_with(Uuid::new_v4))
                    .unwrap_or_else(Uuid::new_v4)
            });
            let pid = Uuid::new_v4();
            if let Some(r) = enc.rows.iter_mut().find(|r| r.id == row) {
                r.members.push(pid);
            } else {
                enc.rows.push(Row {
                    id: row,
                    name: group.unwrap_or(&name).to_owned(),
                    total: None,
                    members: vec![pid],
                });
            }
            let mut member = json!({"id":pid,"presentationId":Uuid::new_v4(),"rowId":row,"kind":seed.kind,"name":name,"controller":seed.controller,"visibility":seed.visibility,"hp":hp,"maxHp":hp,"temporaryHp":0,"armorClass":ac,"speedFeet":speed,"reference":seed.reference,"statBlock":block,"notes":seed.notes,"creatureProgression":seed.creature_progression});
            member[super::creature_movement::WALK_OVERRIDE] = json!(seed.speed_feet.is_some());
            creature_actions::validate(&member)?;
            enc.participants.push(member);
        }
    }
    Ok(())
}

pub(super) async fn return_creature(
    tx: &mut Tx<'_>,
    scope: &Scope<'_>,
    current: &mut Stored,
    source: Uuid,
    participant: Uuid,
) -> Result<()> {
    if current.enc.participants.len() >= 150 {
        return Err(Problem::bad("Limite di 150 partecipanti raggiunto."));
    }
    let previous = super::load(tx, scope.campaign, Some(source), false)
        .await?
        .filter(|s| s.enc.phase == Phase::Concluded)
        .ok_or_else(Problem::missing)?;
    if super::bound_creature_calls::has_custody(tx, source, participant).await? {
        return Err(Problem::conflict(
            "Riprendi l’individuo dal pannello dei richiami legati.",
        ));
    }
    let mut creature = if let Ok(row) = previous.enc.participant(participant) {
        row.clone()
    } else {
        sqlx::query_scalar("SELECT state FROM grimoria.combat_creature_suspensions WHERE encounter_id=$1 AND participant_id=$2")
            .bind(source).bind(participant).fetch_optional(&mut **tx).await?.ok_or_else(Problem::missing)?
    };
    if creature["kind"] == "character" {
        return Err(Problem::bad("Aggiungi il personaggio dalla campagna."));
    }
    if uid(&creature, "summonId").is_some() {
        return Err(Problem::conflict(
            "Riprendi una creatura evocata dal pannello Evocazioni.",
        ));
    }
    super::scene_branches::authorize_return(tx, scope, &creature).await?;
    crate::platform::catalog::provenance::ensure_snapshot(tx, scope.campaign, &creature).await?;
    claim_creature_return(tx, source, participant, current.enc.id).await?;
    let row = Uuid::new_v4();
    let name = creature["name"]
        .as_str()
        .ok_or_else(Problem::missing)?
        .to_owned();
    reset_returning_creature(&mut creature, row, None)?;
    current.enc.rows.push(Row {
        id: row,
        name,
        total: None,
        members: vec![participant],
    });
    super::creature_focus::reconcile_return(tx, &mut creature, scope.campaign, current.enc.id)
        .await?;
    current.enc.participants.push(creature);
    super::spell_effects::reconcile(tx, scope.campaign, current).await?;
    Ok(())
}

pub(super) async fn claim_creature_return(
    tx: &mut Tx<'_>,
    source: Uuid,
    participant: Uuid,
    encounter: Uuid,
) -> Result<()> {
    let claimed = sqlx::query("INSERT INTO grimoria.combat_creature_returns(source_encounter_id,participant_id,encounter_id)
        VALUES($1,$2,$3) ON CONFLICT DO NOTHING").bind(source).bind(participant)
        .bind(encounter).execute(&mut **tx).await?.rows_affected();
    if claimed != 1 {
        return Err(Problem::conflict(
            "Questa partecipazione è già stata ripresa. Seleziona l’ultimo incontro della creatura.",
        ));
    }
    Ok(())
}

pub(super) fn reset_returning_creature(
    creature: &mut Value,
    row: Uuid,
    controller: Option<Uuid>,
) -> Result<()> {
    rules::new_encounter(creature)?;
    creature["rowId"] = json!(row);
    creature["visibility"] = json!(Visibility::default());
    creature["presentationId"] = json!(Uuid::new_v4());
    creature["controller"] = json!(controller);
    creature
        .as_object_mut()
        .ok_or_else(Problem::missing)?
        .remove("lastObservedHealth");
    Ok(())
}

#[derive(sqlx::FromRow)]
pub(in crate::platform) struct TrackedCastingTarget {
    pub id: Uuid,
    pub presentation_id: Uuid,
    pub creature_type: String,
    name: String,
    encounter_name: String,
}

impl TrackedCastingTarget {
    pub(in crate::platform) fn projection(&self) -> Value {
        json!({"kind":"creature","id":self.presentation_id,"name":self.name,
            "tracked":true,"encounterName":self.encounter_name})
    }
}

/// The Dungeon Master may identify a previously recorded creature outside initiative.
/// Prefer the last recorded state for individuals returned to successive encounters.
pub(in crate::platform) async fn tracked_casting_targets(
    tx: &mut Tx<'_>,
    campaign: Uuid,
) -> Result<Vec<TrackedCastingTarget>> {
    Ok(sqlx::query_as(
        "WITH individuals AS (
           SELECT e.ended_at, e.state->>'title' AS encounter_name, p.value AS individual
           FROM grimoria.combat_encounters e
           CROSS JOIN LATERAL jsonb_array_elements(e.state->'participants') p
           WHERE e.campaign_id=$1 AND e.ended_at IS NOT NULL
           UNION ALL
           SELECT e.ended_at, e.state->>'title', s.state
           FROM grimoria.combat_encounters e
           JOIN grimoria.combat_creature_suspensions s ON s.encounter_id=e.id
           WHERE e.campaign_id=$1 AND e.ended_at IS NOT NULL
         ), last_seen AS (
           SELECT DISTINCT ON (individual->>'id') individual, encounter_name
           FROM individuals WHERE individual->>'kind' <> 'character'
           ORDER BY individual->>'id', ended_at DESC
         )
         SELECT (individual->>'id')::uuid AS id,
           (individual->>'presentationId')::uuid AS presentation_id,
           individual #>> '{statBlock,type}' AS creature_type,
           individual->>'name' AS name, encounter_name
         FROM last_seen WHERE individual ? 'presentationId'
           AND individual #>> '{statBlock,type}' IS NOT NULL
           AND individual->'dead' IS DISTINCT FROM 'true'::jsonb
           AND (individual->>'summonId' IS NULL OR EXISTS (
               SELECT 1 FROM grimoria.combat_summons s
               WHERE s.id=(individual->>'summonId')::uuid AND s.campaign_id=$1 AND s.ended_at IS NULL
           ))
         ORDER BY lower(individual->>'name'), encounter_name, id",
    )
    .bind(campaign)
    .fetch_all(&mut **tx)
    .await?)
}
