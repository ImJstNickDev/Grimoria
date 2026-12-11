use super::{
    model::{Reference, decode, uid},
    *,
};
use crate::platform::game::effects::suppression as magic;

const DEFINITION: &str = "magicSuppressionCone";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Profile {
    version: u8,
    distance_feet: u16,
    field: Field,
    trigger: Trigger,
    own_rays: Option<Rays>,
}

#[derive(Deserialize)]
struct Field {
    target: String,
}

#[derive(Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
enum Trigger {
    BonusAction { index: usize },
    SightedTrait { index: usize },
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Rays {
    action_index: usize,
    maximum_targets: usize,
    legendary_index: usize,
}

impl Profile {
    fn read(member: &Value) -> Result<Option<Self>> {
        member["statBlock"]
            .get(DEFINITION)
            .map(|raw| {
                let profile: Self =
                    serde_json::from_value(raw.clone()).map_err(|_| Problem::internal())?;
                if profile.version != 1 || profile.name(member).is_none() {
                    return Err(Problem::internal());
                }
                Ok(profile)
            })
            .transpose()
    }

    fn name<'a>(&self, member: &'a Value) -> Option<&'a str> {
        let (section, index) = match self.trigger {
            Trigger::BonusAction { index } => ("bonusActions", index),
            Trigger::SightedTrait { index } => ("traits", index),
        };
        member["statBlock"][section][index]["name"].as_str()
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Edit {
    participant_id: Uuid,
    #[serde(flatten)]
    operation: Operation,
}

#[derive(Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
enum Operation {
    Orient {
        visit: i32,
        direction: String,
        eye_open: Option<bool>,
    },
    SetEye {
        zone_id: Uuid,
        eye_open: bool,
    },
    AttestRays {
        visit: i32,
        targets: Vec<Uuid>,
    },
}

#[derive(sqlx::FromRow)]
struct Cone {
    id: Uuid,
    participant_id: Uuid,
    creature_release_id: Uuid,
    creature_entry_id: String,
    creature_revision: i32,
    direction: String,
    visit: i32,
    sighted: bool,
    eye_open: bool,
    blinded: bool,
}

impl Cone {
    fn matches(&self, reference: &Reference) -> bool {
        reference.release_id == self.creature_release_id
            && reference.entry_id == self.creature_entry_id
            && reference.revision == self.creature_revision
    }

    fn can_orient(&self, visit: i32) -> bool {
        self.sighted && self.visit != visit
    }
}

async fn cones(tx: &mut Tx<'_>, encounter: Uuid) -> Result<Vec<Cone>> {
    Ok(sqlx::query_as(
        "SELECT id,participant_id,creature_release_id,creature_entry_id,creature_revision,
        direction,visit,sighted,eye_open,blinded FROM grimoria.creature_antimagic_cones
        WHERE encounter_id=$1 AND ended_at IS NULL ORDER BY id",
    )
    .bind(encounter)
    .fetch_all(&mut **tx)
    .await?)
}

fn reference(member: &Value) -> Result<Option<Reference>> {
    if member["kind"] == "character" {
        return Ok(None);
    }
    if member["transformation"].is_object() && member["transformation"]["suspended"].is_null() {
        let form = &member["transformation"];
        return serde_json::from_value(json!({"releaseId":form["release"],
            "entryId":form["form"]["entryId"],"revision":form["form"]["revision"]}))
        .map(Some)
        .map_err(|_| Problem::internal());
    }
    serde_json::from_value(member["reference"].clone()).map_err(|_| Problem::internal())
}

fn blinded(member: &Value) -> Result<bool> {
    Ok(game::effects::combat::Effects::read(member.get("ruleEffects"))?.blinded())
}

fn active_turn(encounter: &model::Encounter, participant: Uuid, visit: i32) -> bool {
    encounter.active_visit()
        && encounter.frontier == visit
        && encounter.is_acting(participant)
        && encounter.legendary_window.is_none()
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
    let Edit {
        participant_id,
        operation,
    } = decode(payload)?;
    let index = stored
        .enc
        .participants
        .iter()
        .position(|row| uid(row, "id") == Some(participant_id))
        .ok_or_else(Problem::missing)?;
    let member = &stored.enc.participants[index];
    let profile = Profile::read(member)?.ok_or_else(Problem::missing)?;
    match operation {
        Operation::Orient {
            visit,
            direction,
            eye_open,
        } => {
            if !active_turn(&stored.enc, participant_id, visit)
                || member["dead"] == true
                || !super::suppression::present(member)
            {
                return Err(Problem::conflict(
                    "Attesta il cono durante il turno corrente della creatura.",
                ));
            }
            let direction = direction.trim();
            if direction.is_empty() || direction.chars().count() > 160 {
                return Err(Problem::bad(
                    "Indica la direzione del cono attestata al tavolo.",
                ));
            }
            let source = reference(member)?.ok_or_else(Problem::missing)?;
            let current = cones(tx, stored.enc.id)
                .await?
                .into_iter()
                .find(|cone| cone.participant_id == participant_id);
            let sighted_trigger = matches!(profile.trigger, Trigger::SightedTrait { .. });
            let blinded = sighted_trigger && blinded(member)?;
            if sighted_trigger != eye_open.is_some() {
                return Err(Problem::bad(
                    "Attesta lo stato dell’occhio per il tratto che lo richiede.",
                ));
            }
            if let Some(cone) = current {
                if !cone.can_orient(visit) || !sighted_trigger || !cone.matches(&source) {
                    return Err(Problem::conflict(
                        "Il cono è già orientato in questo turno.",
                    ));
                }
                let eye_open = eye_open.ok_or_else(Problem::internal)?;
                let changed_area = cone.direction != direction || !eye_open || blinded;
                sqlx::query(
                    "UPDATE grimoria.creature_antimagic_cones
                    SET direction=$2, visit=$3, eye_open=$4, blinded=$5 WHERE id=$1",
                )
                .bind(cone.id)
                .bind(direction)
                .bind(visit)
                .bind(eye_open)
                .bind(blinded)
                .execute(&mut **tx)
                .await?;
                if changed_area {
                    release(tx, scope, stored, cone.id).await?;
                }
                return Ok(
                    json!({"zoneId":cone.id,"direction":direction,"payment":null,"_dmDetails":true}),
                );
            }
            if !sighted_trigger && !creature_actions::can_act(member)? {
                return Err(Problem::conflict(
                    "La creatura non può spendere l’azione bonus.",
                ));
            }
            let name = member["name"]
                .as_str()
                .ok_or_else(Problem::internal)?
                .to_owned();
            let field: (Uuid, String, i32) = sqlx::query_as(
                "SELECT e.release_id,e.entry_id,e.revision FROM grimoria.catalog_relations r
                 JOIN grimoria.catalog_entries u ON (u.release_id,u.entry_id)=(r.release_id,r.entry_id)
                 JOIN grimoria.catalog_entries e ON (e.release_id,e.entry_id)=(r.target_release_id,r.target_entry_id)
                 WHERE (r.release_id,r.entry_id,r.target_entry_id,u.revision)=($1,$2,$3,$4)
                  AND r.kind='/statBlock/magicSuppressionCone/field/target'
                  AND u.entry#>'{data,statBlock,magicSuppressionCone}'=$5
                  AND e.kind='spell' AND e.entry#>'{data,magicSuppression}' IS NOT NULL",
            ).bind(source.release_id).bind(&source.entry_id).bind(&profile.field.target).bind(source.revision)
                .bind(&member["statBlock"][DEFINITION]).fetch_optional(&mut **tx).await?.ok_or_else(Problem::missing)?;
            let context = stored.context(scope);
            let payment = if sighted_trigger {
                None
            } else {
                Some(
                    rules::spend_ability_bonus(tx, &context, &mut stored.enc.participants[index])
                        .await?,
                )
            };
            let zone = Uuid::new_v4();
            sqlx::query("INSERT INTO grimoria.creature_antimagic_cones(id,campaign_id,encounter_id,participant_id,
                creature_release_id,creature_entry_id,creature_revision,field_release_id,field_entry_id,field_revision,
                name,direction,visit,sighted,eye_open,blinded) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16)")
                .bind(zone).bind(scope.campaign).bind(stored.enc.id).bind(participant_id)
                .bind(source.release_id).bind(&source.entry_id).bind(source.revision)
                .bind(field.0).bind(field.1).bind(field.2).bind(name).bind(direction).bind(visit)
                .bind(sighted_trigger).bind(eye_open.unwrap_or(true)).bind(blinded).execute(&mut **tx).await?;
            Ok(json!({"zoneId":zone,"direction":direction,"payment":payment,"_dmDetails":true}))
        }
        Operation::SetEye { zone_id, eye_open } => {
            let previous: bool = sqlx::query_scalar(
                "SELECT eye_open FROM grimoria.creature_antimagic_cones WHERE (id,encounter_id,participant_id)=($1,$2,$3)
                 AND sighted AND ended_at IS NULL FOR UPDATE",
            ).bind(zone_id).bind(stored.enc.id).bind(participant_id).fetch_optional(&mut **tx).await?.ok_or_else(Problem::missing)?;
            if previous == eye_open {
                return Err(Problem::conflict("Lo stato dell’occhio è già attestato."));
            }
            sqlx::query("UPDATE grimoria.creature_antimagic_cones SET eye_open=$2 WHERE id=$1")
                .bind(zone_id)
                .bind(eye_open)
                .execute(&mut **tx)
                .await?;
            if !eye_open {
                release(tx, scope, stored, zone_id).await?;
            }
            Ok(json!({"zoneId":zone_id,"eyeOpen":eye_open,"_dmDetails":true}))
        }
        Operation::AttestRays { visit, targets } => {
            let rays = profile.own_rays.ok_or_else(Problem::missing)?;
            let action = member["statBlock"]["actions"][rays.action_index]["name"]
                .as_str()
                .ok_or_else(Problem::internal)?
                .to_owned();
            if !active_turn(&stored.enc, participant_id, visit)
                || !creature_actions::can_act(member)?
            {
                return Err(Problem::conflict(
                    "Registra i raggi durante il turno corrente della creatura.",
                ));
            }
            if targets.is_empty() || targets.len() > rays.maximum_targets {
                return Err(Problem::bad(
                    "Registra i destinatari dei raggi scelti al tavolo.",
                ));
            }
            check_rays(tx, stored, participant_id, &targets).await?;
            let context = stored.context(scope);
            let payment = rules::payment(
                tx,
                &context,
                &mut stored.enc.participants[index],
                "action",
                None,
                true,
                rules::PaymentPurpose::Ability,
            )
            .await?;
            Ok(json!({"actionName":action,"targets":targets,"payment":payment,"_dmDetails":true}))
        }
    }
}

pub(super) fn legendary_requires_target(member: &Value, index: usize) -> bool {
    Profile::read(member)
        .ok()
        .flatten()
        .and_then(|profile| profile.own_rays)
        .is_some_and(|rays| rays.legendary_index == index)
}

pub(super) async fn check_rays(
    tx: &mut Tx<'_>,
    stored: &Stored,
    source: Uuid,
    targets: &[Uuid],
) -> Result<()> {
    let zone: Option<Uuid> = sqlx::query_scalar(
        "SELECT z.id FROM grimoria.creature_antimagic_cones z
         JOIN grimoria.active_suppression_sources active ON (active.campaign_id,active.id)=(z.campaign_id,z.id)
         WHERE z.encounter_id=$1 AND z.participant_id=$2",
    ).bind(stored.enc.id).bind(source).fetch_optional(&mut **tx).await?;
    for &target in targets {
        let row = stored.enc.participant(target)?;
        if row["dead"] == true || !super::suppression::present(row) {
            return Err(Problem::missing());
        }
        let Some(zone) = zone else { continue };
        let blocked = if let Some(character) = uid(row, "characterId") {
            sqlx::query_scalar::<_, bool>(
                "SELECT COALESCE(state#>'{magicSuppression,character}' ? $2::text,false)
                FROM grimoria.character_sheets WHERE character_id=$1",
            )
            .bind(character)
            .bind(zone)
            .fetch_one(&mut **tx)
            .await?
        } else {
            super::suppression::positions(row)?.contains_key(&zone)
        };
        if blocked {
            return Err(Problem::conflict(
                "Il cono di antimagia blocca i raggi della propria sorgente.",
            ));
        }
    }
    Ok(())
}

pub(super) async fn view(
    tx: &mut Tx<'_>,
    stored: &Stored,
    member: &Value,
) -> Result<Option<Value>> {
    let Some(profile) = Profile::read(member)? else {
        return Ok(None);
    };
    let participant = uid(member, "id").ok_or_else(Problem::internal)?;
    let current = cones(tx, stored.enc.id)
        .await?
        .into_iter()
        .find(|cone| cone.participant_id == participant);
    let sighted = matches!(profile.trigger, Trigger::SightedTrait { .. });
    Ok(Some(
        json!({"name":profile.name(member),"distanceFeet":profile.distance_feet,"sighted":sighted,
        "canOrient":current.as_ref().is_none_or(|cone|cone.can_orient(stored.enc.frontier))
            && active_turn(&stored.enc,participant,stored.enc.frontier),
        "rays":profile.own_rays.map(|rays|rays.maximum_targets),"visit":stored.enc.frontier,
        "current":current.map(|cone|json!({"id":cone.id,"direction":cone.direction,"eyeOpen":cone.eye_open,"blinded":cone.blinded}))}),
    ))
}

pub(super) async fn reconcile(
    tx: &mut Tx<'_>,
    scope: &Scope<'_>,
    stored: &mut Stored,
) -> Result<()> {
    for cone in cones(tx, stored.enc.id).await? {
        let member = stored.enc.participant(cone.participant_id).ok();
        let effective = member.map(reference).transpose()?.flatten();
        if effective
            .as_ref()
            .is_none_or(|reference| !cone.matches(reference))
            || member.is_some_and(|row| row["dead"] == true || !super::suppression::present(row))
        {
            end(tx, scope, stored, cone.id).await?;
        } else if cone.sighted
            && let Some(member) = member
        {
            let blinded = blinded(member)?;
            if blinded != cone.blinded {
                sqlx::query("UPDATE grimoria.creature_antimagic_cones SET blinded=$2 WHERE id=$1")
                    .bind(cone.id)
                    .bind(blinded)
                    .execute(&mut **tx)
                    .await?;
                if blinded {
                    release(tx, scope, stored, cone.id).await?;
                }
            }
        }
    }
    Ok(())
}

pub(super) async fn expire_at_start(
    tx: &mut Tx<'_>,
    scope: &Scope<'_>,
    stored: &mut Stored,
    members: &[Uuid],
) -> Result<()> {
    for cone in cones(tx, stored.enc.id).await? {
        if !cone.sighted && members.contains(&cone.participant_id) {
            end(tx, scope, stored, cone.id).await?;
        }
    }
    Ok(())
}

pub(super) async fn end_encounter(
    tx: &mut Tx<'_>,
    scope: &Scope<'_>,
    stored: &mut Stored,
) -> Result<()> {
    for cone in cones(tx, stored.enc.id).await? {
        end(tx, scope, stored, cone.id).await?;
    }
    Ok(())
}

async fn end(tx: &mut Tx<'_>, scope: &Scope<'_>, stored: &mut Stored, id: Uuid) -> Result<()> {
    sqlx::query(
        "UPDATE grimoria.creature_antimagic_cones SET ended_at=clock_timestamp() WHERE id=$1",
    )
    .bind(id)
    .execute(&mut **tx)
    .await?;
    release(tx, scope, stored, id).await
}

async fn release(tx: &mut Tx<'_>, scope: &Scope<'_>, stored: &mut Stored, id: Uuid) -> Result<()> {
    let command = scope.cmd.ok_or_else(Problem::internal)?;
    magic::release_zone_from_sheets(
        tx,
        scope.actor,
        scope.campaign,
        Some(stored.session),
        command,
        id,
    )
    .await?;
    if super::suppression::release(stored, id)? {
        let context = stored.context(scope);
        creature_focus::end_incapacitated(tx, &context, &mut stored.enc.participants).await?;
    }
    Ok(())
}
