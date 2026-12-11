use super::{Problem, Result, Tx};
use crate::platform::{
    builder::storage::{ContextualArmorClass, attack_armor_context},
    combat,
    game::{
        self,
        effects::attacks::{Circumstances, Conditions, GrappleSource},
        equipment::attack_redirection,
        equipment::weapon_allocation::{self, AttackBonus, AttackUse},
    },
};
use grimoria_compendium::rules::AttackMode;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

#[derive(Clone, Copy, Deserialize, Serialize)]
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
    weapon_use: Option<AttackUse>,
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

impl Context {
    pub(super) fn snapshot(&self, attack: &Prepared) -> Value {
        let mut context = json!(self);
        context["targetName"] = json!(attack.target_name);
        if self.redirect.is_some() {
            context["redirectedFrom"] = json!(self.target);
            context["target"] = json!(attack.effective_target);
        }
        if let Some(armor) = &attack.armor {
            context["contextualArmorClass"] = json!(armor);
        }
        if let Some(bonus) = &attack.weapon_bonus {
            context["weaponBonus"] = json!(bonus);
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
        let effective_target = if let Some(redirect) = &self.redirect {
            let original_character_id = match self.target {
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
                    combat::attack_conditions(tx, campaign, session, encounter_id, participant_id)
                        .await?;
                    None
                }
            };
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
