//! Materialized spell results with a campaign lifetime and optional encounter custody.
use super::{model::*, *};
use crate::platform::game::effects::suppression::{self as magic, Origin};
use grimoria_compendium::{
    builder::EntryRef,
    magic::creation::{Material, MaterialUse, Profile},
};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
enum Interference {
    Absent,
    Suppressed,
}

#[derive(Clone, Copy, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
enum End {
    Expired,
    Dispelled,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Object {
    id: Uuid,
    cast_id: Uuid,
    source: Reference,
    origin: Origin,
    name: String,
    position: String,
    extent_feet: u16,
    materials: Vec<Material>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    material_use: Option<MaterialUse>,
    duration_minutes: u32,
    elapsed_minutes: u32,
    ended: Option<End>,
    contacts: BTreeMap<Uuid, Interference>,
}

impl Object {
    fn release(&mut self, source: Uuid) -> bool {
        self.contacts.remove(&source).is_some()
    }

    fn active(&self) -> Result<()> {
        if self.ended.is_some() {
            return Err(Problem::conflict("L’oggetto creato è già cessato."));
        }
        Ok(())
    }

    fn elapse(&mut self, elapsed_minutes: u32) -> Result<()> {
        self.active()?;
        if elapsed_minutes <= self.elapsed_minutes {
            return Err(Problem::bad("Indica il tempo totale trascorso dal lancio."));
        }
        self.elapsed_minutes = elapsed_minutes;
        if elapsed_minutes >= self.duration_minutes {
            self.end(End::Expired);
        }
        Ok(())
    }

    fn end(&mut self, reason: End) {
        self.ended = Some(reason);
        self.contacts.clear();
    }

    fn state(&self) -> &'static str {
        match self.ended {
            Some(End::Expired) => "expired",
            Some(End::Dispelled) => "dispelled",
            None if self
                .contacts
                .values()
                .any(|mode| *mode == Interference::Absent) =>
            {
                "absent"
            }
            None if !self.contacts.is_empty() => "suppressed",
            None => "available",
        }
    }

    fn view(&self) -> Value {
        let mut view = json!({
            "id":self.id,"source":self.source,"name":self.name,"position":self.position,
            "extentFeet":self.extent_feet,"materials":self.materials,"state":self.state(),
            "durationMinutes":self.duration_minutes,"elapsedMinutes":self.elapsed_minutes,
            "remainingMinutes":self.duration_minutes.saturating_sub(self.elapsed_minutes),
            "suppressionSources":self.contacts,
        });
        if let Some(material_use) = self.material_use {
            view["materialUse"] = json!(material_use);
        }
        view
    }
}

#[derive(Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
enum Operation {
    Materialize(Materialize),
    Presence {
        object_id: Uuid,
        source_id: Uuid,
        inside: bool,
    },
    Elapse {
        object_id: Uuid,
        elapsed_minutes: u32,
    },
    Dispel {
        object_id: Uuid,
    },
    Move {
        object_id: Uuid,
        encounter_id: Option<Uuid>,
        position: String,
        contact_source_ids: Vec<Uuid>,
    },
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Materialize {
    cast_id: Uuid,
    cast_revision: i32,
    name: String,
    position: String,
    extent_feet: u16,
    distance_feet: u16,
    seen_shape_and_materials: bool,
    outside_antimagic: bool,
    materials: Vec<Material>,
    elapsed_minutes: u32,
}

#[derive(sqlx::FromRow)]
struct StoredObject {
    encounter_id: Option<Uuid>,
    revision: i32,
    record: DbJson<Object>,
}

impl StoredObject {
    fn view(&self) -> Value {
        let mut view = self.record.0.view();
        view["encounterId"] = json!(self.encounter_id);
        view["revision"] = json!(self.revision);
        view
    }
}

#[derive(sqlx::FromRow)]
struct Cast {
    id: Uuid,
    revision: i32,
    character_id: Uuid,
    account_id: Uuid,
    joined_at: time::OffsetDateTime,
    membership_epoch: Uuid,
    rank: i32,
    release_id: Uuid,
    reference: DbJson<EntryRef>,
    origin: DbJson<Origin>,
    data: Value,
    name: String,
}

async fn casts(
    tx: &mut Tx<'_>,
    scope: &Scope<'_>,
    session: Uuid,
    encounter: Option<&Stored>,
    id: Option<Uuid>,
) -> Result<Vec<Cast>> {
    if !scope.actor.is_dm {
        return Err(Problem::forbidden());
    }
    let rows = sqlx::query_as::<_, Cast>(
        "SELECT v.id,v.revision,v.character_id,c.account_id,m.joined_at,v.membership_epoch,
                (v.preview#>>'{option,effectiveLevel}')::integer AS rank,
                e.release_id,v.selection->'spell' AS reference,
                v.suppression_contacts->'origin' AS origin,e.entry->'data' AS data,
                tr.summary->>'name' AS name
         FROM grimoria.magic_casts v
         JOIN grimoria.catalog_entries e ON e.release_id=v.spell_release_id
           AND e.entry_id=v.selection#>>'{spell,entryId}'
           AND e.revision=(v.selection#>>'{spell,revision}')::integer
         JOIN grimoria.characters c ON c.campaign_id=v.campaign_id AND c.id=v.character_id
         JOIN grimoria.memberships m ON m.campaign_id=c.campaign_id AND m.account_id=c.account_id
         JOIN grimoria.accounts a ON a.id=m.account_id
         CROSS JOIN LATERAL grimoria.catalog_localized_entry(e.release_id,e.entry_id,
             COALESCE((SELECT language FROM grimoria.catalog_language_preferences WHERE account_id=$5),'it')) tr
         WHERE v.campaign_id=$1 AND v.session_id=$2 AND ($3::uuid IS NULL OR v.encounter_id=$3)
           AND ($4::uuid IS NULL OR v.id=$4) AND v.status IN ('confirmed','resolved')
           AND NOT EXISTS (SELECT FROM grimoria.campaign_created_objects o WHERE o.cast_id=v.id)
           AND (v.target_use_outcome IS NULL OR v.target_use_outcome='eligible')
           AND NOT v.preview ? 'sentientCasting' AND e.kind='spell'
           AND e.entry#>'{data,createdObject}' IS NOT NULL
           AND v.preview#>>'{option,effectiveLevel}' IS NOT NULL
           AND v.preview#>>'{option,mode}' <> 'dmException'
           AND v.suppression_contacts->'origin' IS NOT NULL
           AND c.status='active' AND m.revoked_at IS NULL AND NOT a.suspended
         ORDER BY v.created_at DESC,v.id DESC
         LIMIT CASE WHEN $3::uuid IS NULL THEN NULL ELSE 100 END",
    )
    .bind(scope.campaign)
    .bind(session)
    .bind(encounter.map(|stored| stored.enc.id))
    .bind(id)
    .bind(scope.actor.account_id)
    .fetch_all(&mut **tx)
    .await?;
    Ok(rows
        .into_iter()
        .filter(|row| {
            row.membership_epoch
                == game::membership_epoch(scope.campaign, row.account_id, row.joined_at)
                && encounter.is_none_or(|stored| {
                    stored.enc.participants.iter().any(|participant| {
                        uid(participant, "characterId") == Some(row.character_id)
                            && uid(participant, "epoch") == Some(row.membership_epoch)
                    })
                })
        })
        .collect())
}

fn unavailable() -> Problem {
    Problem::conflict("La creazione non è disponibile in questo incontro.")
}

fn text(value: String, maximum: usize) -> Result<String> {
    let value = value.trim();
    if !(1..=maximum).contains(&value.chars().count()) || value.chars().any(char::is_control) {
        return Err(Problem::bad("Indica nome e posizione dell’oggetto creato."));
    }
    Ok(value.to_owned())
}

async fn materialize(
    tx: &mut Tx<'_>,
    scope: &Scope<'_>,
    session: Uuid,
    encounter: Option<&Stored>,
    input: Materialize,
) -> Result<StoredObject> {
    let cast = casts(tx, scope, session, encounter, Some(input.cast_id))
        .await?
        .pop()
        .ok_or_else(unavailable)?;
    check_revision(cast.revision, input.cast_revision)?;
    let profile = Profile::read(&cast.data).ok_or_else(Problem::internal)?;
    let rank = u8::try_from(cast.rank).ok().ok_or_else(unavailable)?;
    let cube = profile.cube_feet(rank).ok_or_else(unavailable)?;
    let duration = profile.duration(&input.materials).ok_or_else(|| {
        Problem::bad("Scegli una o più categorie di materiale distinte previste dal lancio.")
    })?;
    if !input.seen_shape_and_materials
        || !input.outside_antimagic
        || !(1..=cube).contains(&input.extent_feet)
        || input.distance_feet > profile.range_feet
        || input.elapsed_minutes >= duration
    {
        return Err(Problem::conflict(
            "Attesta forma e materiali già visti, dimensioni, gittata, durata e posizione fuori dall’antimagia.",
        ));
    }
    let object = Object {
        id: Uuid::new_v4(),
        cast_id: input.cast_id,
        source: Reference {
            entry_id: cast.reference.0.entry_id,
            release_id: cast.release_id,
            revision: cast.reference.0.revision,
        },
        origin: cast.origin.0,
        name: text(input.name, 140)?,
        position: text(input.position, 240)?,
        extent_feet: input.extent_feet,
        materials: input.materials,
        material_use: profile.declaration.material_use,
        duration_minutes: duration,
        elapsed_minutes: input.elapsed_minutes,
        ended: None,
        contacts: BTreeMap::new(),
    };
    sqlx::query_as(
        "INSERT INTO grimoria.campaign_created_objects(id,campaign_id,cast_id,encounter_id,record)
         VALUES($1,$2,$3,$4,$5) ON CONFLICT(cast_id) DO NOTHING
         RETURNING encounter_id,revision,record",
    )
    .bind(object.id)
    .bind(scope.campaign)
    .bind(object.cast_id)
    .bind(encounter.map(|stored| stored.enc.id))
    .bind(DbJson(object))
    .fetch_optional(&mut **tx)
    .await?
    .ok_or_else(unavailable)
}

async fn lookup(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    id: Uuid,
    encounter: Option<Uuid>,
) -> Result<StoredObject> {
    sqlx::query_as(
        "SELECT encounter_id,revision,record FROM grimoria.campaign_created_objects
         WHERE campaign_id=$1 AND id=$2 AND ($3::uuid IS NULL OR encounter_id=$3) FOR UPDATE",
    )
    .bind(campaign)
    .bind(id)
    .bind(encounter)
    .fetch_optional(&mut **tx)
    .await?
    .ok_or_else(Problem::missing)
}

pub(in crate::platform) async fn validate_created_spell_material(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &game::GameActor,
    id: Uuid,
    revision: i32,
) -> Result<()> {
    if !actor.is_dm {
        return Err(Problem::forbidden());
    }
    let row = lookup(tx, campaign, id, None).await?;
    check_revision(row.revision, revision)?;
    if row.record.0.state() != "available"
        || row.record.0.material_use != Some(MaterialUse::FailsSpell)
    {
        return Err(Problem::conflict(
            "L’oggetto non è disponibile come materiale creato da questa fonte.",
        ));
    }
    Ok(())
}

async fn contact(
    tx: &mut Tx<'_>,
    scope: &Scope<'_>,
    id: Uuid,
    origin: Origin,
) -> Result<Option<Interference>> {
    let source = magic::source(tx, scope.campaign, scope.actor, id).await?;
    let profile = source.profile.0;
    Ok(profile
        .suppresses_ongoing_spell(origin)
        .then_some(if profile.suppresses_summons {
            Interference::Absent
        } else {
            Interference::Suppressed
        }))
}

async fn update(
    tx: &mut Tx<'_>,
    scope: &Scope<'_>,
    session: Uuid,
    encounter: Option<&Stored>,
    object_revision: Option<i32>,
    operation: Operation,
) -> Result<StoredObject> {
    if !scope.actor.is_dm {
        return Err(Problem::forbidden());
    }
    let object_id = match &operation {
        Operation::Materialize(_) => None,
        Operation::Presence { object_id, .. }
        | Operation::Elapse { object_id, .. }
        | Operation::Dispel { object_id }
        | Operation::Move { object_id, .. } => Some(*object_id),
    };
    if let Operation::Materialize(input) = operation {
        return materialize(tx, scope, session, encounter, input).await;
    }
    let mut row = lookup(
        tx,
        scope.campaign,
        object_id.ok_or_else(Problem::internal)?,
        encounter.map(|stored| stored.enc.id),
    )
    .await?;
    if encounter.is_none() {
        check_revision(
            row.revision,
            object_revision.ok_or_else(|| Problem::bad("Indica la revisione dell’oggetto."))?,
        )?;
    }
    let old_encounter = row.encounter_id;
    let object = &mut row.record.0;
    object.active()?;
    match operation {
        Operation::Materialize(_) => return Err(Problem::internal()),
        Operation::Presence {
            source_id, inside, ..
        } => {
            let changed = if inside {
                let effect = contact(tx, scope, source_id, object.origin)
                    .await?
                    .ok_or_else(|| Problem::conflict("Questa fonte non sopprime la creazione."))?;
                object.contacts.insert(source_id, effect).is_none()
            } else {
                object.release(source_id)
            };
            if !changed {
                return Err(Problem::conflict(
                    "La posizione coincide con quella già attestata.",
                ));
            }
        }
        Operation::Elapse {
            elapsed_minutes, ..
        } => object.elapse(elapsed_minutes)?,
        Operation::Dispel { .. } => object.end(End::Dispelled),
        Operation::Move {
            encounter_id,
            position,
            contact_source_ids,
            ..
        } => {
            if encounter.is_some() {
                return Err(Problem::bad("Lo spostamento appartiene alla campagna."));
            }
            let position = text(position, 240)?;
            if object.state() == "absent" && object.position != position {
                return Err(Problem::conflict(
                    "L’oggetto assente non può essere spostato.",
                ));
            }
            if let Some(destination) = encounter_id {
                let available: bool = sqlx::query_scalar(
                    "SELECT EXISTS(SELECT FROM grimoria.combat_encounters
                     WHERE campaign_id=$1 AND id=$2 AND session_id=$3 AND ended_at IS NULL)",
                )
                .bind(scope.campaign)
                .bind(destination)
                .bind(session)
                .fetch_one(&mut **tx)
                .await?;
                if !available {
                    return Err(Problem::missing());
                }
            }
            let ids: BTreeSet<_> = contact_source_ids.iter().copied().collect();
            if ids.len() != contact_source_ids.len() {
                return Err(Problem::bad("Indica ogni fonte una sola volta."));
            }
            let mut contacts = BTreeMap::new();
            for id in ids {
                if let Some(effect) = contact(tx, scope, id, object.origin).await? {
                    contacts.insert(id, effect);
                }
            }
            object.position = position;
            object.contacts = contacts;
            row.encounter_id = encounter_id;
        }
    }
    let updated = sqlx::query_as(
        "UPDATE grimoria.campaign_created_objects SET encounter_id=$2,record=$3,revision=revision+1
         WHERE id=$1 RETURNING encounter_id,revision,record",
    )
    .bind(object.id)
    .bind(row.encounter_id)
    .bind(row.record)
    .fetch_one(&mut **tx)
    .await?;
    if encounter.is_none() {
        touch_encounters(
            tx,
            scope.campaign,
            [old_encounter, row.encounter_id]
                .into_iter()
                .flatten()
                .collect(),
        )
        .await?;
    }
    Ok(updated)
}

async fn touch_encounters(tx: &mut Tx<'_>, campaign: Uuid, ids: Vec<Uuid>) -> Result<()> {
    if !ids.is_empty() {
        sqlx::query(
            "UPDATE grimoria.combat_encounters SET revision=revision+1
            WHERE campaign_id=$1 AND id=ANY($2) AND ended_at IS NULL",
        )
        .bind(campaign)
        .bind(ids)
        .execute(&mut **tx)
        .await?;
    }
    Ok(())
}

pub(super) async fn release_source(tx: &mut Tx<'_>, campaign: Uuid, id: Uuid) -> Result<()> {
    let affected: Vec<Option<Uuid>> = sqlx::query_scalar(
        "UPDATE grimoria.campaign_created_objects
         SET record=jsonb_set(record,'{contacts}',(record->'contacts') - $2::text),revision=revision+1
         WHERE campaign_id=$1 AND (record->'contacts') ? $2 RETURNING encounter_id",
    ).bind(campaign).bind(id.to_string()).fetch_all(&mut **tx).await?;
    if !affected.is_empty() {
        touch_encounters(tx, campaign, affected.into_iter().flatten().collect()).await?;
        events::changed_for_dms(tx, campaign, "combat.changed").await?;
    }
    Ok(())
}

pub(super) async fn archive(tx: &mut Tx<'_>, campaign: Uuid, stored: &mut Stored) -> Result<()> {
    let objects: Vec<DbJson<Object>> = sqlx::query_scalar(
        "WITH detached AS (
            UPDATE grimoria.campaign_created_objects SET encounter_id=NULL,revision=revision+1
            WHERE campaign_id=$1 AND encounter_id=$2 RETURNING record,created_at,id
         ) SELECT record FROM detached ORDER BY created_at,id",
    )
    .bind(campaign)
    .bind(stored.enc.id)
    .fetch_all(&mut **tx)
    .await?;
    stored.enc.created_objects = objects.into_iter().map(|record| record.0).collect();
    Ok(())
}

async fn records(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    encounter: Option<Uuid>,
) -> Result<Vec<StoredObject>> {
    Ok(sqlx::query_as(
        "SELECT encounter_id,revision,record FROM grimoria.campaign_created_objects
        WHERE campaign_id=$1 AND ($2::uuid IS NULL OR encounter_id=$2) ORDER BY created_at,id",
    )
    .bind(campaign)
    .bind(encounter)
    .fetch_all(&mut **tx)
    .await?)
}

async fn available_casts(
    tx: &mut Tx<'_>,
    scope: &Scope<'_>,
    session: Uuid,
    encounter: Option<&Stored>,
) -> Result<Vec<Value>> {
    let mut available = Vec::new();
    for cast in casts(tx, scope, session, encounter, None).await? {
        let profile = Profile::read(&cast.data).ok_or_else(Problem::internal)?;
        let Some(cube) = u8::try_from(cast.rank)
            .ok()
            .and_then(|rank| profile.cube_feet(rank))
        else {
            continue;
        };
        available.push(json!({
            "castId":cast.id,"castRevision":cast.revision,"name":cast.name,
            "cubeFeet":cube,"rangeFeet":profile.range_feet,"profile":profile.declaration,
        }));
    }
    Ok(available)
}

pub(super) async fn command(
    tx: &mut Tx<'_>,
    scope: &Scope<'_>,
    stored: &Stored,
    payload: Value,
) -> Result<Value> {
    Ok(update(
        tx,
        scope,
        stored.session,
        Some(stored),
        None,
        decode(payload)?,
    )
    .await?
    .view())
}

pub(super) async fn projection(
    tx: &mut Tx<'_>,
    scope: &Scope<'_>,
    stored: &Stored,
    include_mechanics: bool,
) -> Result<Value> {
    if !scope.actor.is_dm {
        return Err(Problem::forbidden());
    }
    let available = if include_mechanics && stored.enc.phase != Phase::Concluded {
        available_casts(tx, scope, stored.session, Some(stored)).await?
    } else {
        Vec::new()
    };
    let objects: Vec<_> = if stored.enc.phase == Phase::Concluded {
        stored
            .enc
            .created_objects
            .iter()
            .map(Object::view)
            .collect()
    } else {
        records(tx, scope.campaign, Some(stored.enc.id))
            .await?
            .into_iter()
            .map(|row| row.record.0.view())
            .collect()
    };
    Ok(json!({"casts":available,"objects":objects}))
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct CampaignCommand {
    protocol_version: u32,
    command_id: Uuid,
    expected_membership_epoch: Uuid,
    expected_session_id: Uuid,
    expected_object_revision: Option<i32>,
    operation: Value,
}

pub(super) async fn campaign_view(
    State(pool): State<PgPool>,
    Path(campaign): Path<Uuid>,
    headers: HeaderMap,
) -> Result<Json<Value>> {
    let (mut tx, actor) = game::begin_mechanics(&pool, &headers, campaign).await?;
    if !actor.is_dm {
        return Err(Problem::forbidden());
    }
    let scope = Scope {
        campaign,
        actor: &actor,
        cmd: None,
    };
    let session = game::live_session(&mut tx, campaign).await?;
    let available = if let Some(session) = session {
        available_casts(&mut tx, &scope, session, None).await?
    } else {
        Vec::new()
    };
    let objects: Vec<_> = records(&mut tx, campaign, None)
        .await?
        .iter()
        .map(StoredObject::view)
        .collect();
    let sources = magic::source_views(&mut tx, campaign, &actor).await?;
    tx.commit().await?;
    Ok(Json(
        json!({"sessionId":session,"membershipEpoch":actor.membership_epoch,
        "casts":available,"objects":objects,"suppressionSources":sources}),
    ))
}

pub(super) async fn campaign_command(
    State(pool): State<PgPool>,
    Path(campaign): Path<Uuid>,
    headers: HeaderMap,
    Json(input): Json<CampaignCommand>,
) -> Result<Json<Value>> {
    let (mut tx, actor) = game::begin_mechanics(&pool, &headers, campaign).await?;
    if !actor.is_dm {
        return Err(Problem::forbidden());
    }
    game::require_enrollment(&actor, input.expected_membership_epoch)?;
    let session = input.expected_session_id;
    game::require_session(&mut tx, campaign, Some(session)).await?;
    game::concentration::lock(&mut tx, campaign).await?;
    let meta = game::CommandMeta {
        protocol_version: input.protocol_version,
        command_id: input.command_id,
    };
    if let Some(done) = game::reserve(
        &mut tx,
        campaign,
        &actor,
        &meta,
        "combat.created_object",
        &input,
    )
    .await?
    {
        tx.commit().await?;
        return Ok(Json(done));
    }
    let scope = Scope {
        campaign,
        actor: &actor,
        cmd: Some(input.command_id),
    };
    let operation = decode(input.operation)?;
    let object = update(
        &mut tx,
        &scope,
        session,
        None,
        input.expected_object_revision,
        operation,
    )
    .await?;
    let mut result = object.view();
    result["_dmDetails"] = json!(true);
    game::record_event(
        &mut tx,
        campaign,
        &actor,
        game::GameEvent {
            kind: "combat.created_object",
            session_id: Some(session),
            character_id: None,
            command_id: scope.cmd,
            before: Value::Null,
            after: result.clone(),
            disclosure: None,
        },
    )
    .await?;
    events::changed_for_dms(&mut tx, campaign, "combat.changed").await?;
    game::complete(&mut tx, campaign, &actor, &meta, &result).await?;
    tx.commit().await?;
    Ok(Json(result))
}
