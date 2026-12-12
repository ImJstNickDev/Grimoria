use super::{Condition, Effect, QualifiedRule, decode_effects, typed_hit::Consequence};
use crate::platform::Result;
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Copy, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(in crate::platform) enum GrappleSource {
    TargetOnly,
    Another,
}

#[derive(Default)]
pub(in crate::platform) struct Circumstances {
    pub within_five_feet: Option<bool>,
    pub attacker_sees_target: Option<bool>,
    pub target_sees_attacker: Option<bool>,
    pub grapple_source: Option<GrappleSource>,
}

#[derive(Default)]
pub(in crate::platform) struct Conditions {
    rules: Vec<QualifiedRule>,
    restricted: bool,
    attacks_against_advantage: bool,
    attack_disadvantage: bool,
}

impl Conditions {
    pub(in crate::platform) fn typed_attacks_against_advantage(&self) -> bool {
        self.attacks_against_advantage
    }

    pub(in crate::platform) fn typed_attack_disadvantage(&self) -> bool {
        self.attack_disadvantage
    }

    pub(in crate::platform) fn read(value: Option<&Value>) -> Result<Self> {
        Ok(Self::from_effects(&decode_effects(value)?))
    }

    pub(super) fn from_effects(effects: &[Effect]) -> Self {
        Self {
            rules: effects.iter().filter_map(Effect::rule).collect(),
            restricted: effects
                .iter()
                .any(|effect| !effect.suppressed() && effect.restrict_movement_and_actions),
            attacks_against_advantage: effects
                .iter()
                .any(|effect| effect.typed_hit(Consequence::AttacksAgainstAdvantage)),
            attack_disadvantage: effects
                .iter()
                .any(|effect| effect.typed_hit(Consequence::AttackDisadvantage)),
        }
    }

    pub(in crate::platform) fn can_attack(&self) -> bool {
        !self.restricted
            && !self
                .rules
                .iter()
                .filter_map(|rule| rule.condition())
                .any(Condition::prevents_actions)
    }

    fn unseen_contribution(&self, observer_can_see: Option<bool>) -> bool {
        // The 2024 profile follows the confirmed visibility of this observer.
        // The 2014 profile also has an unconditional contribution of its own.
        observer_can_see == Some(false)
            || self
                .rules
                .contains(&QualifiedRule::Condition(Condition::Invisible))
    }

    pub(in crate::platform) fn critical_on_hit(&self, within_five_feet: Option<bool>) -> bool {
        within_five_feet == Some(true)
            && self.rules.iter().any(|rule| {
                matches!(
                    rule.condition(),
                    Some(Condition::Paralyzed | Condition::Unconscious)
                )
            })
    }

    /// Returns the contributions that depend on the target and the circumstances.
    /// The attacker's unconditional effects and any physical bonuses are evaluated separately.
    pub(in crate::platform) fn modes(
        &self,
        target: &Self,
        context: &Circumstances,
    ) -> (bool, bool) {
        let target_conditions = target.rules.iter().filter_map(|rule| rule.condition());
        let prone = target_conditions
            .clone()
            .any(|condition| matches!(condition, Condition::Prone | Condition::Unconscious));
        let advantage = target.attacks_against_advantage
            || target_conditions.clone().any(|condition| {
                matches!(
                    condition,
                    Condition::Blinded
                        | Condition::Paralyzed
                        | Condition::Petrified
                        | Condition::Restrained
                        | Condition::Stunned
                        | Condition::Unconscious
                )
            })
            || (prone && context.within_five_feet == Some(true))
            || self.unseen_contribution(context.target_sees_attacker);
        let disadvantage = self.attack_disadvantage
            || (prone && context.within_five_feet == Some(false))
            || target.unseen_contribution(context.attacker_sees_target)
            || (context.grapple_source == Some(GrappleSource::Another)
                && self.rules.contains(&QualifiedRule::Grappled2024));
        (advantage, disadvantage)
    }
}
