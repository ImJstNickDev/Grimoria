//! Physical saves from a placed sphere supported by a creature's existing concentration.
use super::{creature_action_results as physical, model::*, physical_save_dice, *};

pub(super) const STATE_KEY: &str = "creatureSphereState";

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Effect {
    pub placement_range_feet: u16,
    pub movement_feet: u16,
    pub radius_feet: u16,
    pub physical_save: physical::Save,
}

impl Effect {
    pub(super) fn valid(self, action: &Value) -> bool {
        (1..=52800).contains(&self.placement_range_feet)
            && (1..=52800).contains(&self.movement_feet)
            && (1..=120).contains(&self.radius_feet)
            && self.physical_save.valid(action)
    }

    fn save_view(self, action: &Value) -> Value {
        self.physical_save.view(action)
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Placement {
    pub position: String,
    pub distance_feet: u16,
    pub unoccupied: bool,
    pub verbal: bool,
    #[serde(deserialize_with = "Deserialize::deserialize")]
    pub expected_concentration_id: Option<Uuid>,
    #[serde(default)]
    pub confirm_replacement: bool,
}

impl Placement {
    pub(super) fn verify(&self, range_feet: u16) -> Result<()> {
        position(&self.position)?;
        if self.distance_feet > range_feet || !self.unoccupied {
            return Err(Problem::bad(
                "Scegli uno spazio libero entro la portata del lancio.",
            ));
        }
        if !self.verbal {
            return Err(Problem::bad("Attesta la componente verbale del lancio."));
        }
        Ok(())
    }
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct Sphere {
    concentration: Uuid,
    encounter: Uuid,
    position: String,
    action_id: String,
    action: Value,
    effect: Effect,
    halted_visit: Option<i32>,
}

fn position(value: &str) -> Result<&str> {
    let value = value.trim();
    if value.is_empty() || value.chars().count() > 240 {
        return Err(Problem::bad("Indica la posizione della sfera al tavolo."));
    }
    Ok(value)
}

fn active(member: &Value, encounter: Uuid) -> Result<Option<Sphere>> {
    let Some(value) = member.get(STATE_KEY) else {
        return Ok(None);
    };
    let sphere: Sphere = serde_json::from_value(value.clone()).map_err(|_| Problem::internal())?;
    let focus = &member["creatureConcentration"];
    let active = sphere.encounter == encounter
        && uid(focus, "id") == Some(sphere.concentration)
        && uid(&focus["duration"], "encounterId") == Some(encounter)
        && focus["duration"]["status"] == "counting"
        && suppression::present(member);
    if active {
        use creature_focus::grants::{self, GrantKind};
        grants::active(member, sphere.concentration, GrantKind::FlamingSphere)?;
    }
    Ok(active.then_some(sphere))
}

pub(super) fn place(
    member: &mut Value,
    encounter: Uuid,
    concentration: Uuid,
    action_id: String,
    action: Value,
    effect: Effect,
    placement: Placement,
) -> Result<()> {
    member[STATE_KEY] = json!(Sphere {
        concentration,
        encounter,
        position: position(&placement.position)?.to_owned(),
        action_id,
        action,
        effect,
        halted_visit: None,
    });
    Ok(())
}

pub(super) fn view(enc: &Encounter, member: &Value, economy: &Value) -> Result<Option<Value>> {
    let Some(sphere) = active(member, enc.id)? else {
        return Ok(None);
    };
    let participant = required(member, "id")?;
    let can_move = enc.active_visit()
        && enc.is_acting(participant)
        && enc.legendary_window.is_none()
        && sphere.halted_visit != Some(enc.frontier)
        && economy["pools"].as_array().is_some_and(|pools| {
            pools
                .iter()
                .any(|pool| pool["id"] == "bonusAction" && pool["available"] == true)
        });
    Ok(Some(
        json!({"concentrationId":sphere.concentration,"position":sphere.position,
        "movementFeet":sphere.effect.movement_feet,"canMove":can_move,"visit":enc.frontier,
        "save":sphere.effect.save_view(&sphere.action)}),
    ))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Move {
    participant_id: Uuid,
    concentration_id: Uuid,
    visit: i32,
    position: String,
    distance_feet: u16,
    ram: Option<Ram>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Ram {
    target_id: Uuid,
    total: Option<i32>,
    expected_physical_dice: Option<String>,
    expected_mode: Option<physical_save_dice::Mode>,
    damage: Vec<u32>,
}

fn verify_movement(enc: &Encounter, sphere: &Sphere, participant: Uuid, visit: i32) -> Result<()> {
    if !enc.active_visit()
        || !enc.is_acting(participant)
        || enc.legendary_window.is_some()
        || enc.frontier != visit
        || sphere.halted_visit == Some(visit)
    {
        return Err(Problem::conflict(
            "La sfera non può muoversi in questa visita.",
        ));
    }
    Ok(())
}

pub(super) fn preview_ram(
    enc: &Encounter,
    member: &Value,
    concentration: Uuid,
) -> Result<physical::Save> {
    let sphere = active(member, enc.id)?
        .filter(|sphere| sphere.concentration == concentration)
        .ok_or_else(Problem::missing)?;
    verify_movement(enc, &sphere, required(member, "id")?, enc.frontier)?;
    Ok(sphere.effect.physical_save)
}

pub(super) async fn move_sphere(
    tx: &mut Tx<'_>,
    scope: &Scope<'_>,
    stored: &mut Stored,
    movement: Move,
) -> Result<Value> {
    if !scope.actor.is_dm {
        return Err(Problem::forbidden());
    }
    let participant = movement.participant_id;
    let index = stored
        .enc
        .participants
        .iter()
        .position(|member| uid(member, "id") == Some(participant))
        .ok_or_else(Problem::missing)?;
    let mut sphere = active(&stored.enc.participants[index], stored.enc.id)?
        .filter(|sphere| sphere.concentration == movement.concentration_id)
        .ok_or_else(Problem::missing)?;
    let destination = position(&movement.position)?;
    if !(1..=sphere.effect.movement_feet).contains(&movement.distance_feet) {
        return Err(Problem::bad("La sfera non può percorrere quella distanza."));
    }
    verify_movement(&stored.enc, &sphere, participant, movement.visit)?;
    let context = stored.context(scope);
    rules::payment(
        tx,
        &context,
        &mut stored.enc.participants[index],
        "bonusAction",
        None,
        true,
        rules::PaymentPurpose::Ability,
    )
    .await?;
    let ram = if let Some(ram) = movement.ram {
        let result = physical::saving_throws(
            tx,
            &context,
            stored,
            physical::SaveSource {
                participant,
                action_id: &sphere.action_id,
                action: &sphere.action,
                definition: sphere.effect.physical_save,
                origin: physical_save_dice::Origin::SphereRam {
                    source: participant,
                    concentration: sphere.concentration,
                },
            },
            physical::PhysicalSave::single(
                physical::SavingThrow {
                    target_participant_id: ram.target_id,
                    total: ram.total,
                    expected_physical_dice: ram.expected_physical_dice,
                    expected_mode: ram.expected_mode,
                },
                ram.damage,
            ),
        )
        .await?;
        sphere.halted_visit = Some(movement.visit);
        Some(result)
    } else {
        None
    };
    let previous = std::mem::replace(&mut sphere.position, destination.to_owned());
    let detail = json!({"operation":"moveCreatureSphere","concentrationId":sphere.concentration,
        "from":previous,"to":sphere.position,"distanceFeet":movement.distance_feet,"ram":ram,
        "_dmDetails":true});
    let member = &mut stored.enc.participants[index];
    member[STATE_KEY] = json!(sphere);
    rules::advance_action_revision(member)?;
    Ok(detail)
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct EndOpportunity {
    id: Uuid,
    visit: i32,
    source: Uuid,
    target: Uuid,
    sphere: Sphere,
}

/// Only freshly recorded end boundaries may create an opportunity.
pub(super) fn capture_end(enc: &mut Encounter, members: &[Uuid]) -> Result<()> {
    enc.sphere_ends
        .retain(|pending| pending.visit == enc.frontier);
    let targets: Vec<_> = members
        .iter()
        .copied()
        .filter(|target| {
            enc.participant(*target)
                .is_ok_and(|member| member["dead"] != true && suppression::present(member))
        })
        .collect();
    let mut pending = Vec::new();
    for member in &enc.participants {
        let Some(sphere) = active(member, enc.id)? else {
            continue;
        };
        let source = required(member, "id")?;
        for &target in &targets {
            pending.push(EndOpportunity {
                id: Uuid::new_v4(),
                visit: enc.frontier,
                source,
                target,
                sphere: sphere.clone(),
            });
        }
    }
    enc.sphere_ends.extend(pending);
    Ok(())
}

fn current_opportunity(enc: &Encounter, pending: &EndOpportunity) -> bool {
    pending.visit == enc.frontier || pending.visit.checked_add(1) == Some(enc.frontier)
}

fn opportunity_index(enc: &Encounter, id: Uuid) -> Result<usize> {
    enc.sphere_ends
        .iter()
        .position(|pending| pending.id == id && current_opportunity(enc, pending))
        .ok_or_else(Problem::missing)
}

pub(super) fn preview_end(
    enc: &Encounter,
    opportunity: Uuid,
    target: Uuid,
) -> Result<physical::Save> {
    let pending = &enc.sphere_ends[opportunity_index(enc, opportunity)?];
    let definition = pending.sphere.effect.physical_save;
    if pending.target != target || (target == pending.source && !definition.can_target_source) {
        return Err(Problem::missing());
    }
    Ok(definition)
}

pub(super) fn end_views(enc: &Encounter) -> Vec<Value> {
    enc.sphere_ends
        .iter()
        .filter(|pending| current_opportunity(enc, pending))
        .filter_map(|pending| {
            let target = enc.participant(pending.target).ok()?;
            let source = enc
                .participant(pending.source)
                .ok()
                .and_then(|member| member["name"].as_str())
                .unwrap_or("Creatura uscita dall’incontro");
            Some(
                json!({"id":pending.id,"visit":pending.visit,"source":source,
            "targetId":pending.target,"target":target["name"],"position":pending.sphere.position,
            "radiusFeet":pending.sphere.effect.radius_feet,
            "save":pending.sphere.effect.save_view(&pending.sphere.action)}),
            )
        })
        .collect()
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct ResolveEnd {
    opportunity_id: Uuid,
    distance_feet: u16,
    result: Option<EndRoll>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct EndRoll {
    total: Option<i32>,
    expected_physical_dice: Option<String>,
    expected_mode: Option<physical_save_dice::Mode>,
    damage: Vec<u32>,
}

pub(super) async fn resolve_end(
    tx: &mut Tx<'_>,
    scope: &Scope<'_>,
    stored: &mut Stored,
    input: ResolveEnd,
) -> Result<Value> {
    if !scope.actor.is_dm {
        return Err(Problem::forbidden());
    }
    if !stored.enc.active_visit() {
        return Err(Problem::conflict(
            "Ritorna al turno effettivo dell’incontro.",
        ));
    }
    let index = opportunity_index(&stored.enc, input.opportunity_id)?;
    let opportunity = stored.enc.sphere_ends[index].clone();
    let qualified = opportunity.sphere.effect;
    let result = match (input.distance_feet <= qualified.radius_feet, input.result) {
        (true, Some(roll)) => {
            let context = stored.context(scope);
            Some(
                physical::saving_throws(
                    tx,
                    &context,
                    stored,
                    physical::SaveSource {
                        participant: opportunity.source,
                        action_id: &opportunity.sphere.action_id,
                        action: &opportunity.sphere.action,
                        definition: qualified.physical_save,
                        origin: physical_save_dice::Origin::SphereEnd(opportunity.id),
                    },
                    physical::PhysicalSave::single(
                        physical::SavingThrow {
                            target_participant_id: opportunity.target,
                            total: roll.total,
                            expected_physical_dice: roll.expected_physical_dice,
                            expected_mode: roll.expected_mode,
                        },
                        roll.damage,
                    ),
                )
                .await?,
            )
        }
        (false, None) => None,
        _ => {
            return Err(Problem::bad(
                "Registra l’esito del tiro salvezza solo per il bersaglio entro l’area.",
            ));
        }
    };
    let consumed = stored.enc.sphere_ends.remove(index);
    Ok(
        json!({"operation":"resolveCreatureSphereEnd","opportunityId":consumed.id,"visit":consumed.visit,
        "sourceId":consumed.source,"targetId":consumed.target,"distanceFeet":input.distance_feet,
        "result":result,"_dmDetails":true}),
    )
}
