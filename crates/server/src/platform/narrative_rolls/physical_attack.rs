use super::{Problem, Result, Tx};
use crate::platform::{
    builder::storage::{ContextualArmorClass, attack_armor_context},
    combat,
    game::{
        self,
        effects::attacks::{Circumstances, Conditions, GrappleSource},
        effects::item_curse,
        equipment::attack_redirection,
        equipment::grip::{self, PhysicalGrip, ResolvedGrip},
        equipment::weapon_allocation::{self, AttackBonus, AttackUse},
    },
};
use grimoria_compendium::{hit_points::AttackSource, rules::AttackMode};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

#[derive(Clone, Copy, Deserialize, PartialEq, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
enum Target {
    Character {
        character_id: Uuid,
    },
    Creature {
        encounter_id: Uuid,
        participant_id: Uuid,
    },
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Context {
    target: Target,
    #[serde(skip_serializing_if = "Option::is_none")]
    redirect: Option<attack_redirection::Declaration>,
    #[serde(skip_serializing_if = "Option::is_none")]
    attack_source: Option<AttackSource>,
    #[serde(skip_serializing_if = "Option::is_none")]
    missile_attraction: Option<item_curse::Attraction>,
    #[serde(skip_serializing_if = "Option::is_none")]
    weapon_use: Option<AttackUse>,
    #[serde(skip_serializing_if = "Option::is_none")]
    weapon_grip: Option<PhysicalGrip>,
    #[serde(skip_serializing_if = "Option::is_none")]
    attack_mode: Option<AttackMode>,
    #[serde(skip_serializing_if = "Option::is_none")]
    target_shield_held: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    within_five_feet: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    attacker_sees_target: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    target_sees_attacker: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    grapple_source: Option<GrappleSource>,
}

pub(super) struct Prepared {
    effective_target: Target,
    target_name: String,
    target: Conditions,
    circumstances: Circumstances,
    armor: Option<ContextualArmorClass>,
    weapon_bonus: Option<AttackBonus>,
    grip: Option<ResolvedGrip>,
}

impl Prepared {
    pub(super) fn weapon_attack_bonus(&self) -> u8 {
        self.weapon_bonus
            .as_ref()
            .map_or(0, |bonus| bonus.remaining)
    }

    pub(super) fn critical_on_hit(&self) -> bool {
        self.target
            .critical_on_hit(self.circumstances.within_five_feet)
    }

    pub(super) fn modes(&self, attacker_state: Option<&Value>) -> Result<(bool, bool)> {
        let attacker = Conditions::read(attacker_state.and_then(|state| state.get("effects")))?;
        if !attacker.can_attack() {
            return Err(Problem::conflict(
                "Le condizioni del personaggio impediscono l’attacco.",
            ));
        }
        Ok(attacker.modes(&self.target, &self.circumstances))
    }
}

async fn require_character_target(tx: &mut Tx<'_>, campaign: Uuid, character: Uuid) -> Result<()> {
    if game::transformation::object::character_effective(tx, campaign, character).await? {
        return Err(Problem::conflict(
            "L’attacco richiede un bersaglio creatura.",
        ));
    }
    Ok(())
}

pub(super) async fn require_character_target_from_snapshot(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    context: Option<&Value>,
) -> Result<()> {
    if let Some(Target::Character { character_id }) = context
        .and_then(|value| value.get("target"))
        .and_then(|target| serde_json::from_value::<Target>(target.clone()).ok())
    {
        require_character_target(tx, campaign, character_id).await?;
    }
    Ok(())
}

impl Context {
    pub(super) fn snapshot(&self, attack: &Prepared) -> Value {
        let mut context = json!(self);
        context["targetName"] = json!(attack.target_name);
        if self.target != attack.effective_target {
            context["redirectedFrom"] = json!(self.target);
            context["target"] = json!(attack.effective_target);
        }
        if let Some(armor) = &attack.armor {
            context["contextualArmorClass"] = json!(armor);
        }
        if let Some(bonus) = &attack.weapon_bonus {
            context["weaponBonus"] = json!(bonus);
        }
        if let Some(grip) = &attack.grip {
            context["verifiedGrip"] = json!(grip);
        }
        context
    }

    pub(super) async fn prepare(
        &self,
        tx: &mut Tx<'_>,
        campaign: Uuid,
        session: Uuid,
        attacker: Uuid,
        actor: &game::GameActor,
        command: Uuid,
    ) -> Result<Prepared> {
        crate::platform::catalog::provenance::ensure_safe(tx, campaign).await?;
        game::concentration::lock(tx, campaign).await?;
        let grip = if let Some(physical) = &self.weapon_grip {
            let Some(source @ (AttackSource::MeleeWeapon | AttackSource::RangedWeapon)) =
                self.attack_source
            else {
                return Err(Problem::bad(
                    "Attesta il tipo di attacco con l’arma impugnata.",
                ));
            };
            if self.weapon_use.is_some() {
                return Err(Problem::bad(
                    "Attesta un solo uso fisico della stessa arma.",
                ));
            }
            if !matches!(
                (source, self.attack_mode),
                (AttackSource::MeleeWeapon, Some(AttackMode::Melee))
                    | (AttackSource::RangedWeapon, Some(AttackMode::Ranged))
            ) {
                return Err(Problem::bad(
                    "La modalità del tiro deve corrispondere all’arma impugnata.",
                ));
            }
            Some(grip::attest(tx, campaign, session, attacker, actor, physical, source).await?)
        } else {
            None
        };
        if self.weapon_use.is_some()
            && self
                .attack_source
                .is_some_and(|source| source != AttackSource::MeleeWeapon)
        {
            return Err(Problem::bad(
                "La ripartizione dichiarata richiede l’attacco con la sua arma da mischia.",
            ));
        }
        if self.attack_source == Some(AttackSource::NotAttack)
            || self.attack_source == Some(AttackSource::RangedWeapon)
                && self.attack_mode != Some(AttackMode::Ranged)
            || self.missile_attraction.is_some()
                && self.attack_source != Some(AttackSource::RangedWeapon)
        {
            return Err(Problem::bad("Attesta un attacco con un’arma a distanza."));
        }
        let attraction = if self.attack_mode != Some(AttackMode::Melee)
            && matches!(self.attack_source, Some(AttackSource::RangedWeapon) | None)
        {
            let candidates = item_curse::bearers(tx, campaign, Some(attacker)).await?;
            if !candidates.is_empty() && self.attack_source.is_none() {
                return Err(Problem::conflict(
                    "Attesta la fonte dell’attacco per valutare la maledizione.",
                ));
            }
            item_curse::resolve_attraction(&candidates, self.missile_attraction.as_ref())?
        } else {
            None
        };
        if attraction.is_some() && self.redirect.is_some() {
            return Err(Problem::conflict(
                "Risolvi al tavolo l’ordine delle due deviazioni.",
            ));
        }
        let original_character_id = if self.redirect.is_some() || attraction.is_some() {
            match self.target {
                Target::Character { character_id } => {
                    if character_id == attacker
                        || !sqlx::query_scalar("SELECT EXISTS(SELECT FROM grimoria.characters WHERE (campaign_id,id)=($1,$2) AND status='active')")
                            .bind(campaign).bind(character_id).fetch_one(&mut **tx).await?
                    {
                        return Err(Problem::missing());
                    }
                    Some(character_id)
                }
                Target::Creature {
                    encounter_id,
                    participant_id,
                } => {
                    if attraction.is_some() {
                        let owner: Uuid = sqlx::query_scalar(
                            "SELECT account_id FROM grimoria.characters WHERE (campaign_id,id)=($1,$2) AND status='active'",
                        )
                        .bind(campaign)
                        .bind(attacker)
                        .fetch_one(&mut **tx)
                        .await?;
                        let attacker_actor = game::enroll(tx, campaign, owner, false).await?;
                        if !combat::visible_cast_attack_creatures(
                            tx,
                            campaign,
                            session,
                            attacker,
                            &attacker_actor,
                        )
                        .await?
                        .iter()
                        .any(|row| row.matches_declared(participant_id))
                        {
                            return Err(Problem::missing());
                        }
                    }
                    combat::attack_conditions(tx, campaign, session, encounter_id, participant_id)
                        .await?;
                    None
                }
            }
        } else {
            None
        };
        let effective_target = if let Some(redirect) = &self.redirect {
            attack_redirection::apply(
                tx,
                campaign,
                session,
                actor,
                attack_redirection::Attack {
                    mode: self.attack_mode,
                    attacker_id: attacker,
                    original_character_id,
                    original_target: json!(self.target),
                    command_id: command,
                },
                redirect,
            )
            .await?;
            Target::Character {
                character_id: redirect.character_id,
            }
        } else if let Some((character_id, effect_id, distance_feet)) = attraction {
            game::record_event(
                tx,
                campaign,
                actor,
                game::GameEvent {
                    kind: "combat.attack_attracted",
                    session_id: Some(session),
                    character_id: Some(character_id),
                    command_id: Some(command),
                    before: json!({"target":self.target,"_dmDetails":true}),
                    after: json!({"target":{"kind":"character","characterId":character_id},
                    "effectId":effect_id,"distanceFeet":distance_feet,"_dmDetails":true}),
                    disclosure: None,
                },
            )
            .await?;
            Target::Character { character_id }
        } else {
            self.target
        };
        let weapon_bonus = if let Some(usage) = &self.weapon_use {
            Some(
                weapon_allocation::attack(tx, campaign, session, attacker, actor, usage, command)
                    .await?,
            )
        } else {
            None
        };
        let (target_name, target, armor) = match effective_target {
            Target::Character { character_id } if character_id != attacker => {
                require_character_target(tx, campaign, character_id).await?;
                let (name, effects): (String, Option<Value>) = sqlx::query_as(
                    "SELECT c.name,s.state->'effects' FROM grimoria.characters c
                     LEFT JOIN grimoria.character_sheets s ON (s.campaign_id,s.character_id)=(c.campaign_id,c.id)
                     WHERE c.campaign_id=$1 AND c.id=$2 AND c.status='active' FOR SHARE OF c",
                )
                .bind(campaign)
                .bind(character_id)
                .fetch_one(&mut **tx)
                .await?;
                let armor = if let Some(mode) = self.attack_mode {
                    attack_armor_context(
                        tx,
                        campaign,
                        actor,
                        character_id,
                        mode,
                        self.redirect
                            .as_ref()
                            .map(|_| true)
                            .or(self.target_shield_held),
                    )
                    .await?
                } else {
                    None
                };
                (name, Conditions::read(effects.as_ref())?, armor)
            }
            Target::Character { .. } => {
                return Err(Problem::bad(
                    "Seleziona un altro personaggio come bersaglio.",
                ));
            }
            Target::Creature {
                encounter_id,
                participant_id,
            } => {
                let (name, target) =
                    combat::attack_conditions(tx, campaign, session, encounter_id, participant_id)
                        .await?;
                (name, target, None)
            }
        };
        Ok(Prepared {
            effective_target,
            target_name,
            target,
            armor,
            weapon_bonus,
            grip,
            circumstances: Circumstances {
                within_five_feet: self.within_five_feet,
                attacker_sees_target: self.attacker_sees_target,
                target_sees_attacker: self.target_sees_attacker,
                grapple_source: self.grapple_source,
            },
        })
    }
}

pub(super) fn outcome(
    hit: bool,
    critical_on_hit: bool,
    declared_critical: bool,
) -> (&'static str, Option<&'static str>) {
    match (hit, critical_on_hit, declared_critical) {
        (false, _, _) => ("miss", None),
        (true, true, _) => ("critical", Some("condition")),
        (true, false, true) => ("critical", Some("declared")),
        (true, false, false) => ("hit", None),
    }
}

pub(super) fn stale() -> Problem {
    Problem::conflict("Il tiro di attacco è cambiato o la sessione è terminata. Aggiorna la vista.")
}
