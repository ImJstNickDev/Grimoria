use super::*;
use crate::platform::{combat, events};
use grimoria_compendium::physical_lookup::PhysicalLookup;

const PATH: &str = "/api/v1/campaigns/{campaign}/magic-suppression/zones";

pub(super) fn routes() -> Router<PgPool> {
    Router::new().route(PATH, get(view).post(command))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Definition {
    version: u8,
    field: Field,
    lifetime: Lifetime,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Field {
    target: String,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
enum Lifetime {
    Permanent,
    TableMinutes { minutes: i32 },
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Command {
    protocol_version: u32,
    command_id: Uuid,
    expected_membership_epoch: Uuid,
    expected_session_id: Uuid,
    operation: Operation,
}

#[derive(Deserialize, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
enum Operation {
    Attest {
        source: EntryRef,
        name: String,
        physical_total: Option<i32>,
    },
    End {
        zone_id: Uuid,
        elapsed_minutes: Option<i32>,
    },
}

async fn view(
    State(pool): State<PgPool>,
    Path(campaign): Path<Uuid>,
    headers: HeaderMap,
) -> Result<Json<Value>> {
    let (mut tx, actor) = begin_mechanics(&pool, &headers, campaign).await?;
    if !actor.is_dm {
        return Err(Problem::forbidden());
    }
    let session = live_session(&mut tx, campaign).await?;
    let sources: Vec<Value> = sqlx::query_scalar(
        "SELECT jsonb_build_object('source',jsonb_build_object('packId',e.pack_id,
            'packVersion',e.version,'entryId',e.entry_id,'revision',e.revision),
            'name',n.summary->>'name','requiresTotal',e.kind='table')
         FROM grimoria.campaign_catalog_entries e
         CROSS JOIN LATERAL grimoria.catalog_localized_entry(e.release_id,e.entry_id,'it') n
         WHERE e.campaign_id=$1 AND (
           e.kind='rule' AND e.entry#>'{data,magicSuppressionZone}' IS NOT NULL
           OR e.kind='table' AND jsonb_path_exists(e.entry,'$.data.rows[*].magicSuppressionZone'))
           AND grimoria.catalog_entry_visible($1,$2,true,e.release_id,e.entry_id,e.visibility)
         ORDER BY n.summary->>'name',e.entry_id",
    )
    .bind(campaign)
    .bind(actor.account_id)
    .fetch_all(&mut *tx)
    .await?;
    let active: Vec<Value> = sqlx::query_scalar(
        "SELECT jsonb_build_object('id',z.id,'name',z.name,'durationMinutes',z.duration_minutes,
            'physicalTotal',z.physical_total,'source',jsonb_build_object('packId',e.pack_id,
            'packVersion',e.version,'entryId',e.entry_id,'revision',e.revision))
         FROM grimoria.environment_suppression_zones z
         JOIN grimoria.catalog_entry_details e ON (e.release_id,e.entry_id,e.revision)=
            (z.source_release_id,z.source_entry_id,z.source_revision)
         WHERE z.campaign_id=$1 AND z.ended_at IS NULL ORDER BY z.name,z.id",
    )
    .bind(campaign)
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(Json(
        json!({"sessionId":session,"membershipEpoch":actor.membership_epoch,
        "sources":sources,"active":active}),
    ))
}

async fn command(
    State(pool): State<PgPool>,
    Path(campaign): Path<Uuid>,
    headers: HeaderMap,
    Json(input): Json<Command>,
) -> Result<Json<Value>> {
    let (mut tx, actor) = begin_mechanics(&pool, &headers, campaign).await?;
    if !actor.is_dm {
        return Err(Problem::forbidden());
    }
    require_enrollment(&actor, input.expected_membership_epoch)?;
    let session = Some(input.expected_session_id);
    require_session(&mut tx, campaign, session).await?;
    concentration::lock(&mut tx, campaign).await?;
    let meta = CommandMeta {
        protocol_version: input.protocol_version,
        command_id: input.command_id,
    };
    if let Some(receipt) = reserve(
        &mut tx,
        campaign,
        &actor,
        &meta,
        "effects.environment_zone",
        &input,
    )
    .await?
    {
        tx.commit().await?;
        return Ok(Json(receipt));
    }
    let (event, zone_id, after) = match &input.operation {
        Operation::Attest {
            source,
            name,
            physical_total,
        } => {
            let name = name.trim();
            if name.is_empty() || name.chars().count() > 100 {
                return Err(Problem::bad(
                    "Indica il nome della zona, fino a 100 caratteri.",
                ));
            }
            let zone_id = Uuid::new_v4();
            let minutes = attest(
                &mut tx,
                campaign,
                &actor,
                zone_id,
                source,
                name,
                *physical_total,
            )
            .await?;
            (
                "effects.environment_zone_attested",
                zone_id,
                json!({"name":name,"durationMinutes":minutes,"source":source,"physicalTotal":physical_total}),
            )
        }
        Operation::End {
            zone_id,
            elapsed_minutes,
        } => {
            end(
                &mut tx,
                campaign,
                &actor,
                session,
                meta.command_id,
                *zone_id,
                *elapsed_minutes,
            )
            .await?;
            (
                "effects.environment_zone_ended",
                *zone_id,
                json!({"elapsedMinutes":elapsed_minutes}),
            )
        }
    };
    let mut after = after;
    after["zoneId"] = json!(zone_id);
    after["_dmDetails"] = json!(true);
    let event_id = record_event(
        &mut tx,
        campaign,
        &actor,
        GameEvent {
            kind: event,
            session_id: session,
            character_id: None,
            command_id: Some(meta.command_id),
            before: Value::Null,
            after,
            disclosure: None,
        },
    )
    .await?;
    events::changed_for_dms(&mut tx, campaign, "combat.changed").await?;
    let receipt = json!({"commandId":meta.command_id,"zoneId":zone_id,"eventId":event_id});
    complete(&mut tx, campaign, &actor, &meta, &receipt).await?;
    tx.commit().await?;
    Ok(Json(receipt))
}

async fn attest(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &GameActor,
    id: Uuid,
    source: &EntryRef,
    name: &str,
    physical_total: Option<i32>,
) -> Result<Option<i32>> {
    let (release, kind, data): (Uuid, String, Value) = sqlx::query_as(
        "SELECT e.release_id,e.kind,e.entry->'data' FROM grimoria.campaign_catalog_entries e
         WHERE e.campaign_id=$1 AND (e.pack_id,e.version,e.entry_id,e.revision)=($2,$3,$4,$5)
           AND e.kind IN ('rule','table')
           AND grimoria.catalog_entry_visible($1,$6,true,e.release_id,e.entry_id,e.visibility)",
    )
    .bind(campaign)
    .bind(&source.pack_id)
    .bind(&source.pack_version)
    .bind(&source.entry_id)
    .bind(source.revision)
    .bind(actor.account_id)
    .fetch_optional(&mut **tx)
    .await?
    .ok_or_else(Problem::missing)?;
    let path = match (kind.as_str(), physical_total) {
        ("rule", None) => "/magicSuppressionZone".to_owned(),
        ("table", Some(total)) => {
            let result = PhysicalLookup::from_data(&data, "/data")
                .ok()
                .flatten()
                .and_then(|lookup| lookup.resolve(total))
                .ok_or_else(|| {
                    Problem::bad("Il totale fisico non risolve una riga di questa tabella.")
                })?;
            format!("/rows/{}/magicSuppressionZone", result.row_index)
        }
        _ => {
            return Err(Problem::bad(
                "Il totale fisico è richiesto solo per una tabella.",
            ));
        }
    };
    let raw = data.pointer(&path).ok_or_else(|| {
        Problem::conflict("La fonte non attesta una zona di antimagia per questo esito.")
    })?;
    let definition: Definition =
        serde_json::from_value(raw.clone()).map_err(|_| Problem::internal())?;
    if definition.version != 1 {
        return Err(Problem::internal());
    }
    let duration = match definition.lifetime {
        Lifetime::Permanent => None,
        Lifetime::TableMinutes { minutes } => Some(minutes),
    };
    let field: (Uuid, String, i32) = sqlx::query_as(
        "SELECT e.release_id,e.entry_id,e.revision FROM grimoria.catalog_relations r
         JOIN grimoria.catalog_entry_details e ON (e.release_id,e.entry_id)=(r.target_release_id,r.target_entry_id)
         WHERE (r.release_id,r.entry_id,r.kind,r.target_entry_id)=($1,$2,$3,$4)
           AND e.kind='spell' AND e.entry#>'{data,magicSuppression}' IS NOT NULL
           AND grimoria.catalog_entry_visible($5,$6,true,e.release_id,e.entry_id,e.visibility)",
    ).bind(release).bind(&source.entry_id).bind(format!("{path}/field/target")).bind(&definition.field.target)
        .bind(campaign).bind(actor.account_id).fetch_optional(&mut **tx).await?
        .ok_or_else(|| Problem::conflict("Il profilo di antimagia della fonte non è disponibile."))?;
    sqlx::query("INSERT INTO grimoria.environment_suppression_zones
        (id,campaign_id,source_release_id,source_entry_id,source_revision,field_release_id,field_entry_id,
         field_revision,name,duration_minutes,physical_total) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11)")
        .bind(id).bind(campaign).bind(release).bind(&source.entry_id).bind(source.revision)
        .bind(field.0).bind(field.1).bind(field.2).bind(name).bind(duration).bind(physical_total)
        .execute(&mut **tx).await?;
    Ok(duration)
}

async fn end(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &GameActor,
    session: Option<Uuid>,
    command: Uuid,
    id: Uuid,
    elapsed: Option<i32>,
) -> Result<()> {
    let duration: Option<i32> = sqlx::query_scalar(
        "SELECT duration_minutes FROM grimoria.environment_suppression_zones
         WHERE campaign_id=$1 AND id=$2 AND ended_at IS NULL FOR UPDATE",
    )
    .bind(campaign)
    .bind(id)
    .fetch_optional(&mut **tx)
    .await?
    .ok_or_else(Problem::missing)?;
    if matches!((duration, elapsed), (Some(minutes), Some(elapsed)) if elapsed < minutes)
        || duration.is_some() != elapsed.is_some()
    {
        return Err(Problem::bad(
            "Attesta il tempo di gioco trascorso per una zona temporanea.",
        ));
    }
    sqlx::query(
        "UPDATE grimoria.environment_suppression_zones SET ended_at=clock_timestamp() WHERE id=$1",
    )
    .bind(id)
    .execute(&mut **tx)
    .await?;
    let affected =
        remove_concentration_dependents(tx, campaign, Uuid::nil(), id, true, false, true).await?;
    combat::suppression::retire_source(tx, actor, campaign, id, command).await?;
    for (character, owner, incapacitated) in affected {
        if incapacitated && let Some(id) = concentration::current(tx, campaign, character).await? {
            concentration::finish(
                tx,
                actor,
                concentration::End {
                    campaign,
                    character,
                    id,
                    session,
                    command,
                    reason: "incapacitated",
                    bump_caster: false,
                },
            )
            .await?;
        }
        changed_for_character(tx, campaign, owner, "character.sheet_changed").await?;
    }
    Ok(())
}
