//! Resolve the active creature profile before applying turn and effect mechanics.
use std::collections::{BTreeMap, BTreeSet};

use grimoria_compendium::builder::RuntimeStatistics;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Mode {
    Walk,
    Fly,
    Climb,
    Swim,
    Burrow,
}

impl Mode {
    fn parse(value: &Value) -> Option<Self> {
        Some(match value.as_str()? {
            "walk" => Self::Walk,
            "fly" => Self::Fly,
            "climb" => Self::Climb,
            "swim" => Self::Swim,
            "burrow" => Self::Burrow,
            _ => return None,
        })
    }

    pub(super) const fn stat(self) -> &'static str {
        match self {
            Self::Walk => "movement.walk",
            Self::Fly => "movement.fly",
            Self::Climb => "movement.climb",
            Self::Swim => "movement.swim",
            Self::Burrow => "movement.burrow",
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Rate {
    Feet(f64),
    Linked(Mode),
}

pub(super) const WALK_OVERRIDE: &str = "movementWalkOverride";

const MODE_COUNT: usize = 5;
const MODES: [Mode; MODE_COUNT] = [Mode::Walk, Mode::Fly, Mode::Climb, Mode::Swim, Mode::Burrow];

pub(super) fn character_speeds(
    statistics: &RuntimeStatistics,
    walk_without_effects: f64,
) -> Option<BTreeMap<Mode, Speed>> {
    let speeds: BTreeMap<_, _> = MODES
        .into_iter()
        .filter_map(|mode| {
            let value = statistics.values.get(mode.stat())?;
            (mode == Mode::Walk || value.base > 0.0 || value.value > 0.0).then_some((
                mode,
                Speed {
                    base: if mode == Mode::Walk {
                        walk_without_effects
                    } else {
                        value.base
                    },
                    current: value.value,
                },
            ))
        })
        .collect();
    speeds
        .keys()
        .any(|&mode| mode != Mode::Walk)
        .then_some(speeds)
}

#[derive(Default)]
pub(super) struct Profile {
    base: BTreeMap<Mode, f64>,
    unresolved: BTreeSet<Mode>,
    hover: bool,
}

impl Profile {
    pub(super) fn read(participant: &Value) -> Self {
        let mut rates = BTreeMap::new();
        let mut ambiguous = BTreeSet::new();
        let mut hover = false;
        let printed = participant["statBlock"]["movement"]
            .as_array()
            .into_iter()
            .flatten();
        for row in printed.clone() {
            if row["mode"] == "hover" && row["equals"] == "fly" {
                hover = true;
            }
            let Some(mode) = Mode::parse(&row["mode"]) else {
                continue;
            };
            let rate = feet(&row["feet"])
                .map(Rate::Feet)
                .or_else(|| Mode::parse(&row["equals"]).map(Rate::Linked));
            if let Some(rate) = rate
                && *rates.entry(mode).or_insert(rate) != rate
            {
                ambiguous.insert(mode);
            }
        }
        rates.retain(|mode, _| !ambiguous.contains(mode));
        // Older rows copied only the first stamped walking rate when the seed omitted it.
        // A transformed participant uses only its current block.
        let transformed = participant.get("formOriginalBlock").is_some()
            && participant["transformation"]["suspended"].is_null();
        if !transformed && let Some(walk) = feet(&participant["speedFeet"]) {
            let copied_walk = printed
                .clone()
                .find(|rate| rate["mode"] == "walk")
                .and_then(|rate| rate["feet"].as_i64())
                .map(|feet| feet as f64);
            let chosen = participant[WALK_OVERRIDE]
                .as_bool()
                .unwrap_or(!ambiguous.contains(&Mode::Walk) || Some(walk) != copied_walk);
            if chosen {
                rates.insert(Mode::Walk, Rate::Feet(walk));
                ambiguous.remove(&Mode::Walk);
            }
        }
        let base: BTreeMap<_, _> = MODES
            .into_iter()
            .filter_map(|mode| resolve(mode, &rates).map(|value| (mode, value)))
            .collect();
        ambiguous.extend(
            rates
                .keys()
                .filter(|mode| !base.contains_key(*mode))
                .copied(),
        );
        Self {
            hover: hover && base.contains_key(&Mode::Fly),
            unresolved: ambiguous,
            base,
        }
    }

    pub(super) fn can_hover(&self) -> bool {
        self.hover
    }

    pub(super) fn statistics(&self) -> impl Iterator<Item = (&'static str, f64)> + '_ {
        self.base.iter().map(|(mode, &feet)| (mode.stat(), feet))
    }

    pub(super) fn speeds(&self, statistics: &RuntimeStatistics) -> BTreeMap<Mode, Speed> {
        self.base
            .iter()
            .filter_map(|(&mode, &base)| {
                let current = statistics.values.get(mode.stat())?.value;
                Some((mode, Speed { base, current }))
            })
            .collect()
    }

    pub(super) fn view(
        &self,
        speeds: &BTreeMap<Mode, Speed>,
        participant: &Value,
        blocked: bool,
    ) -> Value {
        let speeds: Vec<_> = speeds
            .iter()
            .map(|(mode, speed)| {
                json!({"mode":mode,"baseFeet":speed.base,"feet":if blocked { 0.0 } else { speed.current }})
            })
            .collect();
        let notes: Vec<_> = table_notes(participant).collect();
        json!({"speeds":speeds,"hover":self.hover,"notes":notes,"unresolvedModes":self.unresolved})
    }
}

pub(super) struct Speed {
    pub base: f64,
    pub current: f64,
}

pub(super) fn table_notes(participant: &Value) -> impl Iterator<Item = &str> {
    participant["statBlock"]["notes"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|note| matches!(note["name"].as_str(), Some("Movement" | "Movimento")))
        .filter_map(|note| note["description"].as_str())
}

fn feet(value: &Value) -> Option<f64> {
    value.as_f64().filter(|feet| *feet >= 0.0)
}

fn resolve(mut mode: Mode, rates: &BTreeMap<Mode, Rate>) -> Option<f64> {
    // Each mode can occur once in an acyclic chain.
    for _ in 0..MODE_COUNT {
        match rates.get(&mode)? {
            Rate::Feet(feet) => return Some(*feet),
            Rate::Linked(dependency) => mode = *dependency,
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_linked_rates_and_keeps_hover_out_of_speed_statistics() {
        let profile = Profile::read(&json!({"speedFeet":25,"statBlock":{"movement":[
            {"mode":"walk","feet":30}, {"mode":"climb","equals":"walk"},
            {"mode":"fly","feet":60}, {"mode":"hover","equals":"fly"},
            {"mode":"swim","equals":"burrow"}, {"mode":"burrow","equals":"swim"}
        ]}}));
        assert_eq!(
            profile.statistics().collect::<Vec<_>>(),
            vec![
                ("movement.walk", 25.0),
                ("movement.fly", 60.0),
                ("movement.climb", 25.0)
            ]
        );
        assert!(profile.hover);
        assert!(profile.unresolved.contains(&Mode::Swim));
        assert!(profile.unresolved.contains(&Mode::Burrow));
    }

    #[test]
    fn uses_the_active_form_and_preserves_a_missing_walking_rate() {
        let profile = Profile::read(&json!({"speedFeet":0,"formOriginalBlock":{},"statBlock":{
            "movement":[{"mode":"fly","feet":60}]
        }}));
        assert_eq!(
            profile.statistics().collect::<Vec<_>>(),
            vec![("movement.fly", 60.0)]
        );
        assert!(!profile.hover);
    }

    #[test]
    fn copied_scalar_does_not_resolve_conflicting_stamped_walk_speeds() {
        let mut participant = json!({"speedFeet":40,"statBlock":{"movement":[
            {"mode":"walk","feet":40}, {"mode":"walk","feet":20}
        ]}});
        let profile = Profile::read(&participant);
        assert_eq!(profile.statistics().count(), 0);
        assert!(profile.unresolved.contains(&Mode::Walk));
        participant["speedFeet"] = json!(20);
        let legacy_override = Profile::read(&participant);
        assert_eq!(
            legacy_override.statistics().collect::<Vec<_>>(),
            vec![("movement.walk", 20.0)]
        );
        assert!(legacy_override.unresolved.is_empty());

        participant["speedFeet"] = json!(40);
        participant[WALK_OVERRIDE] = json!(true);
        let explicit = Profile::read(&participant);
        assert_eq!(
            explicit.statistics().collect::<Vec<_>>(),
            vec![("movement.walk", 40.0)]
        );
        assert!(explicit.unresolved.is_empty());

        participant[WALK_OVERRIDE] = json!(false);
        let inherited = Profile::read(&participant);
        assert_eq!(inherited.statistics().count(), 0);
        assert!(inherited.unresolved.contains(&Mode::Walk));
    }

    #[test]
    fn suspended_form_uses_the_original_walking_override() {
        let profile = Profile::read(
            &json!({"speedFeet":25,"formOriginalBlock":{},"transformation":{"suspended":{}},
                "statBlock":{"movement":[{"mode":"walk","feet":30}]}
            }),
        );
        assert_eq!(
            profile.statistics().collect::<Vec<_>>(),
            vec![("movement.walk", 25.0)]
        );
    }
}
