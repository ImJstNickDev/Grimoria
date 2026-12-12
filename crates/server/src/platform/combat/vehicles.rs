//! Exact scene vehicles are encounter objects with separate component integrity.
use super::{creature_action_results::Formula, model::*, scene_branches::Origin, *};
use grimoria_compendium::hit_points::DamageType;

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct Hull {
    armor_class: u8,
    hit_points: u32,
    damage_threshold: u32,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct Weapon {
    crew: u16,
    armor_class: u8,
    hit_points: u32,
    action_cycle: ActionCycle,
    attack: Attack,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
enum ActionCycle {
    LoadAimFire,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct Attack {
    modifier: i16,
    normal_range_feet: u32,
    long_range_feet: u32,
    average_damage: u32,
    damage: Vec<Value>,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct Profile {
    crew_complement: u16,
    hull: Hull,
    #[serde(default)]
    siege_weapons: BTreeMap<String, Weapon>,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Vehicle {
    id: Uuid,
    name: String,
    origin: Origin,
    disposition: String,
    profile: Profile,
    hull_hp: u32,
    weapons: BTreeMap<String, WeaponState>,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct WeaponState {
    hp: u32,
    preparation: Preparation,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(tag = "stage", rename_all = "camelCase")]
enum Preparation {
    Empty,
    Loaded,
    Aimed { target: Target },
}

#[derive(Clone, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Target {
    vehicle_id: Uuid,
    component: Component,
}

#[derive(Clone, Deserialize, Eq, PartialEq, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
enum Component {
    Hull,
    SiegeWeapon { weapon_id: String },
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Damage {
    target: Target,
    // One final damage event as resolved at the table, before the hull threshold.
    parts: Vec<game::hp::PartInput>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Operate {
    vehicle_id: Uuid,
    weapon_id: String,
    available_crew: u16,
    action_attested: bool,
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
    Load,
    Aim {
        target: Target,
    },
    Fire {
        distance_feet: u32,
        attack_dice: Vec<u8>,
        damage_total: Option<u32>,
        #[serde(default)]
        other_advantage: bool,
        #[serde(default)]
        other_disadvantage: bool,
    },
}

pub(super) fn introduce(
    encounter: &mut Encounter,
    name: String,
    origin: Origin,
    disposition: &str,
    data: Value,
) -> Result<Uuid> {
    let profile: Profile = serde_json::from_value(data).map_err(|_| Problem::missing())?;
    let id = Uuid::new_v4();
    let weapons = profile
        .siege_weapons
        .iter()
        .map(|(key, weapon)| {
            (
                key.clone(),
                WeaponState {
                    hp: weapon.hit_points,
                    preparation: Preparation::Empty,
                },
            )
        })
        .collect();
    encounter.vehicles.push(Vehicle {
        id,
        name,
        origin,
        disposition: disposition.into(),
        hull_hp: profile.hull.hit_points,
        weapons,
        profile,
    });
    Ok(id)
}

fn find(encounter: &Encounter, id: Uuid) -> Result<usize> {
    encounter
        .vehicles
        .iter()
        .position(|vehicle| vehicle.id == id)
        .ok_or_else(Problem::missing)
}

async fn authorized(
    tx: &mut Tx<'_>,
    scope: &Scope<'_>,
    encounter: &Encounter,
    id: Uuid,
) -> Result<usize> {
    let index = find(encounter, id)?;
    scene_branches::authorize_vehicle(tx, scope, &encounter.vehicles[index].origin).await?;
    Ok(index)
}

impl Vehicle {
    fn condition(&self, component: &Component) -> Result<(u8, u32)> {
        match component {
            Component::Hull => Ok((self.profile.hull.armor_class, self.hull_hp)),
            Component::SiegeWeapon { weapon_id } => Ok((
                self.profile
                    .siege_weapons
                    .get(weapon_id)
                    .ok_or_else(Problem::missing)?
                    .armor_class,
                self.weapons.get(weapon_id).ok_or_else(Problem::missing)?.hp,
            )),
        }
    }

    fn damage(&mut self, component: &Component, parts: Value) -> Result<Value> {
        let (hp, maximum, threshold) = match component {
            Component::Hull => (
                &mut self.hull_hp,
                self.profile.hull.hit_points,
                self.profile.hull.damage_threshold,
            ),
            Component::SiegeWeapon { weapon_id } => (
                &mut self
                    .weapons
                    .get_mut(weapon_id)
                    .ok_or_else(Problem::missing)?
                    .hp,
                self.profile
                    .siege_weapons
                    .get(weapon_id)
                    .ok_or_else(Problem::missing)?
                    .hit_points,
                0,
            ),
        };
        let before = *hp;
        let mut object = json!({"hp":before,"maxHp":maximum,"temporaryHp":0});
        let resolution = rules::object_health(
            &mut object,
            json!({"kind":"damage","basis":"final","parts":parts}),
        )?;
        let incoming = resolution["after"]["totalDamage"]
            .as_u64()
            .ok_or_else(Problem::internal)?;
        let superficial = incoming < u64::from(threshold);
        if !superficial {
            *hp = serde_json::from_value(object["hp"].clone()).map_err(|_| Problem::internal())?;
        }
        Ok(
            json!({"before":before,"after":*hp,"threshold":threshold,"incomingDamage":incoming,
                  "damage":if superficial { 0 } else { incoming },"superficial":superficial,"destroyed":*hp==0}),
        )
    }
}

pub(super) async fn damage(
    tx: &mut Tx<'_>,
    scope: &Scope<'_>,
    encounter: &mut Encounter,
    input: Value,
) -> Result<Value> {
    let input: Damage = decode(input)?;
    if input.parts.is_empty() || input.parts.len() > 14 {
        return Err(Problem::bad("Registra i danni di un solo evento."));
    }
    let index = authorized(tx, scope, encounter, input.target.vehicle_id).await?;
    let vehicle = &mut encounter.vehicles[index];
    let result = vehicle.damage(&input.target.component, json!(input.parts))?;
    Ok(json!({"target":input.target,"parts":input.parts,"result":result}))
}

pub(super) async fn operate(
    tx: &mut Tx<'_>,
    scope: &Scope<'_>,
    encounter: &mut Encounter,
    input: Value,
) -> Result<Value> {
    let input: Operate = decode(input)?;
    let index = authorized(tx, scope, encounter, input.vehicle_id).await?;
    let vehicle = &encounter.vehicles[index];
    let spec = vehicle
        .profile
        .siege_weapons
        .get(&input.weapon_id)
        .ok_or_else(Problem::missing)?;
    let state = vehicle
        .weapons
        .get(&input.weapon_id)
        .ok_or_else(Problem::missing)?;
    if state.hp == 0 {
        return Err(Problem::conflict("Arma d’assedio fuori uso."));
    }
    if input.available_crew < spec.crew || !input.action_attested {
        return Err(Problem::conflict(
            "Attesta l’equipaggio e l’azione fisica richiesta.",
        ));
    }
    let (preparation, detail) = match input.operation {
        Operation::Load => {
            if !matches!(state.preparation, Preparation::Empty) {
                return Err(Problem::conflict("L’arma è già carica."));
            }
            (Preparation::Loaded, json!({"kind":"load"}))
        }
        Operation::Aim { target } => {
            if matches!(state.preparation, Preparation::Empty) {
                return Err(Problem::conflict("Carica l’arma prima di mirare."));
            }
            let target_index = authorized(tx, scope, encounter, target.vehicle_id).await?;
            if encounter.vehicles[target_index]
                .condition(&target.component)?
                .1
                == 0
            {
                return Err(Problem::conflict("La parte bersaglio è già fuori uso."));
            }
            (
                Preparation::Aimed {
                    target: target.clone(),
                },
                json!({"kind":"aim","target":target}),
            )
        }
        Operation::Fire {
            distance_feet,
            attack_dice,
            damage_total,
            other_advantage,
            other_disadvantage,
        } => {
            let Preparation::Aimed { target } = &state.preparation else {
                return Err(Problem::conflict("Carica e mira prima di fare fuoco."));
            };
            let target = target.clone();
            let target_index = authorized(tx, scope, encounter, target.vehicle_id).await?;
            let (armor_class, hp) =
                encounter.vehicles[target_index].condition(&target.component)?;
            if hp == 0 {
                return Err(Problem::conflict("La parte bersaglio è già fuori uso."));
            }
            let shot = physical_shot(
                &spec.attack,
                armor_class,
                distance_feet,
                &attack_dice,
                damage_total,
                other_advantage,
                other_disadvantage,
            )?;
            let mut detail = json!({"kind":"fire","target":target,"armorClass":armor_class,"distanceFeet":distance_feet,
                                    "attackDice":attack_dice,"attackMode":shot.mode,"natural":shot.natural,
                                    "total":shot.total,"hit":shot.hit,"critical":shot.critical});
            if let Some((kind, amount)) = shot.damage {
                detail["damageType"] = json!(kind);
                detail["result"] = encounter.vehicles[target_index]
                    .damage(&target.component, json!([{"type":kind,"amount":amount}]))?;
            }
            (Preparation::Empty, detail)
        }
    };
    let state = encounter.vehicles[index]
        .weapons
        .get_mut(&input.weapon_id)
        .ok_or_else(Problem::internal)?;
    state.preparation = preparation;
    Ok(
        json!({"vehicleId":input.vehicle_id,"weaponId":input.weapon_id,"availableCrew":input.available_crew,
              "actionAttested":input.action_attested,"preparation":state.preparation,"weaponAction":detail}),
    )
}

struct Shot {
    mode: &'static str,
    natural: u8,
    total: i16,
    hit: bool,
    critical: bool,
    damage: Option<(DamageType, u32)>,
}

fn physical_shot(
    attack: &Attack,
    armor_class: u8,
    distance: u32,
    dice: &[u8],
    damage_total: Option<u32>,
    other_advantage: bool,
    other_disadvantage: bool,
) -> Result<Shot> {
    if !(1..=attack.long_range_feet).contains(&distance)
        || dice.iter().any(|d| !(1..=20).contains(d))
    {
        return Err(Problem::bad(
            "Verifica la distanza attestata e i risultati del d20.",
        ));
    }
    let disadvantage = other_disadvantage || distance > attack.normal_range_feet;
    let (mode, natural) = match (other_advantage, disadvantage, dice) {
        (true, false, [a, b]) => ("advantage", (*a).max(*b)),
        (false, true, [a, b]) => ("disadvantage", (*a).min(*b)),
        (advantage, disadvantage, [a]) if advantage == disadvantage => ("normal", *a),
        _ => {
            return Err(Problem::bad(
                "I d20 fisici devono corrispondere al modo del tiro.",
            ));
        }
    };
    let total = i16::from(natural) + attack.modifier;
    let critical = natural == 20;
    let hit = critical || (natural != 1 && total >= i16::from(armor_class));
    let damage = match (hit, damage_total) {
        (false, None) => None,
        (true, Some(amount)) => {
            let [formula]: [Formula; 1] = Formula::parse(&json!({"damage":attack.damage}))
                .and_then(|parts| parts.try_into().ok())
                .ok_or_else(Problem::internal)?;
            if !formula.accepts(amount, critical) {
                return Err(Problem::bad(
                    "Il totale fisico non corrisponde ai dadi dell’arma.",
                ));
            }
            Some((formula.kind, amount))
        }
        _ => {
            return Err(Problem::bad(
                "Registra il totale dei danni soltanto se l’arma colpisce.",
            ));
        }
    };
    Ok(Shot {
        mode,
        natural,
        total,
        hit,
        critical,
        damage,
    })
}
