//! Materialized spell results that are tracked within their original encounter.
use super::{model::*, *};
use crate::platform::game::effects::suppression::{self as magic, Origin};
use grimoria_compendium::{
    builder::EntryRef,
    magic::creation::{Material, Profile},
};
use std::collections::BTreeMap;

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
    duration_minutes: u32,
    elapsed_minutes: u32,
    ended: Option<End>,
    contacts: BTreeMap<Uuid, Interference>,
}

impl Object {
    pub(super) fn suppressor_ids(&self) -> impl Iterator<Item = Uuid> + '_ {
        self.contacts.keys().copied()
    }

    pub(super) fn release(&mut self, source: Uuid) -> bool {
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
        json!({
            "id":self.id,"source":self.source,"name":self.name,"position":self.position,
            "extentFeet":self.extent_feet,"materials":self.materials,"state":self.state(),
            "durationMinutes":self.duration_minutes,"elapsedMinutes":self.elapsed_minutes,
            "remainingMinutes":self.duration_minutes.saturating_sub(self.elapsed_minutes),
            "suppressionSources":self.contacts,
        })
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
    Materialize {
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
    },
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
    stored: &Stored,
    id: Option<Uuid>,
) -> Result<Vec<Cast>> {
    if !scope.actor.is_dm {
        return Err(Problem::forbidden());
    }
    let placed: Vec<_> = stored
        .enc
        .created_objects
        .iter()
        .map(|object| object.cast_id)
        .collect();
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
         WHERE v.campaign_id=$1 AND v.session_id=$2 AND v.encounter_id=$3
           AND ($4::uuid IS NULL OR v.id=$4) AND v.status IN ('confirmed','resolved')
           AND NOT (v.id=ANY($6::uuid[]))
           AND (v.target_use_outcome IS NULL OR v.target_use_outcome='eligible')
           AND NOT v.preview ? 'sentientCasting' AND e.kind='spell'
           AND e.entry#>'{data,createdObject}' IS NOT NULL
           AND v.preview#>>'{option,effectiveLevel}' IS NOT NULL
           AND v.preview#>>'{option,mode}' <> 'dmException'
           AND v.suppression_contacts->'origin' IS NOT NULL
           AND c.status='active' AND m.revoked_at IS NULL AND NOT a.suspended
         ORDER BY v.created_at DESC LIMIT 100",
    )
    .bind(scope.campaign)
    .bind(stored.session)
    .bind(stored.enc.id)
    .bind(id)
    .bind(scope.actor.account_id)
    .bind(placed)
    .fetch_all(&mut **tx)
    .await?;
    Ok(rows
        .into_iter()
        .filter(|row| {
            row.membership_epoch
                == game::membership_epoch(scope.campaign, row.account_id, row.joined_at)
                && stored.enc.participants.iter().any(|participant| {
                    uid(participant, "characterId") == Some(row.character_id)
                        && uid(participant, "epoch") == Some(row.membership_epoch)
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

fn find(stored: &mut Stored, id: Uuid) -> Result<&mut Object> {
    stored
        .enc
        .created_objects
        .iter_mut()
        .find(|row| row.id == id)
        .ok_or_else(Problem::missing)
}

pub(super) async fn command(
    tx: &mut Tx<'_>,
    scope: &Scope<'_>,
    stored: &mut Stored,
    payload: Value,
) -> Result<Value> {
    if !scope.actor.is_dm {
        return Err(Problem::forbidden());
    }
    let operation: Operation = decode(payload)?;
    let object = match operation {
        Operation::Materialize {
            cast_id,
            cast_revision,
            name,
            position,
            extent_feet,
            distance_feet,
            seen_shape_and_materials,
            outside_antimagic,
            materials,
            elapsed_minutes,
        } => {
            let cast = casts(tx, scope, stored, Some(cast_id))
                .await?
                .pop()
                .ok_or_else(unavailable)?;
            check_revision(cast.revision, cast_revision)?;
            let profile = Profile::read(&cast.data).ok_or_else(Problem::internal)?;
            let rank = u8::try_from(cast.rank).ok().ok_or_else(unavailable)?;
            let cube = profile.cube_feet(rank).ok_or_else(unavailable)?;
            let duration = profile.duration(&materials).ok_or_else(|| {
                Problem::bad(
                    "Scegli una o più categorie di materiale distinte previste dal lancio.",
                )
            })?;
            if !seen_shape_and_materials
                || !outside_antimagic
                || !(1..=cube).contains(&extent_feet)
                || distance_feet > profile.range_feet
                || elapsed_minutes >= duration
            {
                return Err(Problem::conflict(
                    "Attesta forma e materiali già visti, dimensioni, gittata, durata e posizione fuori dall’antimagia.",
                ));
            }
            let object = Object {
                id: Uuid::new_v4(),
                cast_id,
                source: Reference {
                    entry_id: cast.reference.0.entry_id,
                    release_id: cast.release_id,
                    revision: cast.reference.0.revision,
                },
                origin: cast.origin.0,
                name: text(name, 140)?,
                position: text(position, 240)?,
                extent_feet,
                materials,
                duration_minutes: duration,
                elapsed_minutes,
                ended: None,
                contacts: BTreeMap::new(),
            };
            let view = object.view();
            stored.enc.created_objects.push(object);
            return Ok(view);
        }
        Operation::Presence {
            object_id,
            source_id,
            inside,
        } => {
            let object = find(stored, object_id)?;
            object.active()?;
            if inside {
                let source = magic::source(tx, scope.campaign, scope.actor, source_id).await?;
                let profile = source.profile.0;
                let interference = if !profile.suppresses_ongoing_spell(object.origin) {
                    return Err(Problem::conflict("Questa fonte non sopprime la creazione."));
                } else if profile.suppresses_summons {
                    Interference::Absent
                } else {
                    Interference::Suppressed
                };
                if object.contacts.insert(source_id, interference).is_some() {
                    return Err(Problem::conflict(
                        "La posizione coincide con quella già attestata.",
                    ));
                }
            } else if !object.release(source_id) {
                return Err(Problem::conflict(
                    "La posizione coincide con quella già attestata.",
                ));
            }
            object
        }
        Operation::Elapse {
            object_id,
            elapsed_minutes,
        } => {
            let object = find(stored, object_id)?;
            object.elapse(elapsed_minutes)?;
            object
        }
        Operation::Dispel { object_id } => {
            let object = find(stored, object_id)?;
            object.active()?;
            object.end(End::Dispelled);
            object
        }
    };
    Ok(object.view())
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
    let mut available = Vec::new();
    if include_mechanics && stored.enc.phase != Phase::Concluded {
        for cast in casts(tx, scope, stored, None).await? {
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
    }
    let objects: Vec<_> = stored
        .enc
        .created_objects
        .iter()
        .map(Object::view)
        .collect();
    Ok(json!({"casts":available,"objects":objects}))
}
