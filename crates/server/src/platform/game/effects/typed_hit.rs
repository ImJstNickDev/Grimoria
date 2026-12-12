//! Operational effects backed by a resolved typed hit, never by a free effect entry.
use super::{Effect, Modifier, RollScope, combat::declared, timing::Duration};
use crate::platform::Result;
use grimoria_compendium::builder::EntryRef;
use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

#[derive(Clone, Copy, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::platform) enum Consequence {
    ReduceSpeed,
    AttacksAgainstAdvantage,
    AttackDisadvantage,
}

impl Consequence {
    pub(super) fn modifier(self) -> Option<Modifier> {
        match self {
            Self::ReduceSpeed => Some(Modifier::Speed { amount: -10 }),
            Self::AttackDisadvantage => Some(Modifier::Disadvantage {
                scope: RollScope::Attack,
            }),
            Self::AttacksAgainstAdvantage => None,
        }
    }

    fn title(self) -> &'static str {
        match self {
            Self::ReduceSpeed => "Velocità ridotta dal colpo",
            Self::AttacksAgainstAdvantage => "Vantaggio agli attacchi contro il bersaglio",
            Self::AttackDisadvantage => "Svantaggio agli attacchi del bersaglio",
        }
    }
}

pub(super) fn effect(
    source: EntryRef,
    release: Uuid,
    consequence: Consequence,
    duration: Duration,
) -> Result<Effect> {
    let mut effect = declared(
        json!({"name":consequence.title(), "description":"", "reference":source,
        "concentration":false, "modifiers":[]}),
        Uuid::new_v4(),
    )?;
    effect.source_release_id = Some(release);
    effect.duration = Some(duration);
    effect
        .declared_modifiers
        .push(Modifier::TypedHit { consequence });
    Ok(effect)
}
