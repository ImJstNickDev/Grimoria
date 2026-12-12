//! Release-pinned spellcasting policy and tables for physical dice.
use crate::hit_points::DamageType;
use serde::{Deserialize, Serialize};
pub mod creation;
mod metamagic;
pub use metamagic::{PhysicalDie, SpellTraits, elemental, target_max};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GrantScaling {
    pub cost_per_level: u32,
    pub limits: Vec<GrantLimit>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GrantLimit {
    pub class_level: u8,
    pub maximum_cost: u32,
}

impl GrantScaling {
    pub fn valid(&self) -> bool {
        self.cost_per_level > 0
            && !self.limits.is_empty()
            && self
                .limits
                .iter()
                .all(|step| (1..=20).contains(&step.class_level) && step.maximum_cost > 0)
            && self.limits.windows(2).all(|pair| {
                pair[0].class_level < pair[1].class_level
                    && pair[0].maximum_cost < pair[1].maximum_cost
            })
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
pub enum Edition {
    #[serde(rename = "2014")]
    Classic,
    #[serde(rename = "2024")]
    Revised,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Ritual {
    None,
    Prepared,
    Known,
    Book,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CastPolicy {
    pub version: u8,
    pub edition: Edition,
    pub ritual: Ritual,
    pub focus_tags: Vec<String>,
    pub required_focus: Option<RequiredFocus>,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RequiredFocus {
    pub proficient_tool: bool,
    pub alternative: Option<String>,
    #[serde(skip_serializing)]
    pub alternative_feature: Option<serde_json::Value>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum RollKind {
    Damage,
    Healing,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Scale {
    CastLevel,
    CharacterLevel,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Formula {
    pub version: u8,
    pub kind: RollKind,
    pub scale: Scale,
    pub steps: Vec<Step>,
    pub add_casting_modifier: bool,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Step {
    pub at: u8,
    pub count: u16,
    pub sides: u8,
    #[serde(default)]
    pub bonus: i16,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Roll {
    pub kind: RollKind,
    pub count: u16,
    pub sides: u8,
    pub bonus: i32,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DamageProfile {
    version: u8,
    components: Vec<DamageComponent>,
    upcast_choice: Option<DamageUpcastChoice>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DamageComponent {
    types: Vec<DamageType>,
    steps: Vec<Step>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct DamageRoll {
    pub types: Vec<DamageType>,
    pub count: u16,
    pub sides: u8,
    pub bonus: i16,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct DamageUpcastChoice {
    components: Vec<usize>,
    count_per_level: u16,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DamageUpcast {
    pub components: Vec<usize>,
    pub additional_dice: u16,
}

impl DamageProfile {
    pub fn valid(&self, base: u8) -> bool {
        self.version == 1
            && (2..=13).contains(&self.components.len())
            && self.upcast_choice.as_ref().is_none_or(|choice| {
                (1..9).contains(&base)
                    && (1..=1000).contains(&choice.count_per_level)
                    && choice.components.len() >= 2
                    && choice
                        .components
                        .iter()
                        .enumerate()
                        .all(|(index, component)| {
                            *component < self.components.len()
                                && !choice.components[..index].contains(component)
                        })
            })
            && self.components.iter().all(|component| {
                (1..=13).contains(&component.types.len())
                    && component
                        .types
                        .iter()
                        .enumerate()
                        .all(|(index, damage)| !component.types[..index].contains(damage))
                    && valid_steps(&component.steps, base, 9)
                    && component
                        .steps
                        .iter()
                        .all(|step| i32::from(step.count) + i32::from(step.bonus) > 0)
            })
            && (base..=9).all(|rank| {
                self.resolve(rank).is_some_and(|rolls| {
                    let (extra_dice, extra_total) =
                        self.upcast(rank, base).map_or((0, 0), |choice| {
                            let sides = choice
                                .components
                                .iter()
                                .map(|index| rolls[*index].sides)
                                .max()
                                .unwrap_or(0);
                            (
                                u32::from(choice.additional_dice),
                                i32::from(choice.additional_dice) * i32::from(sides),
                            )
                        });
                    rolls.iter().map(|roll| u32::from(roll.count)).sum::<u32>() + extra_dice <= 1000
                        && rolls
                            .iter()
                            .map(|roll| {
                                i32::from(roll.count) * i32::from(roll.sides)
                                    + i32::from(roll.bonus)
                            })
                            .sum::<i32>()
                            + extra_total
                            <= 100_000
                })
            })
    }

    pub fn resolve(&self, rank: u8) -> Option<Vec<DamageRoll>> {
        self.components
            .iter()
            .map(|component| {
                let step = component.steps.iter().rev().find(|step| step.at <= rank)?;
                Some(DamageRoll {
                    types: component.types.clone(),
                    count: step.count,
                    sides: step.sides,
                    bonus: step.bonus,
                })
            })
            .collect()
    }

    pub fn upcast(&self, rank: u8, base: u8) -> Option<DamageUpcast> {
        let choice = self.upcast_choice.as_ref()?;
        if rank <= base {
            return None;
        }
        Some(DamageUpcast {
            components: choice.components.clone(),
            additional_dice: choice.count_per_level.checked_mul(u16::from(rank - base))?,
        })
    }
}

fn valid_steps(steps: &[Step], first: u8, last: u8) -> bool {
    steps.first().is_some_and(|step| step.at == first)
        && steps.windows(2).all(|pair| pair[0].at < pair[1].at)
        && steps.iter().all(|step| {
            step.at <= last
                && (1..=1000).contains(&step.count)
                && matches!(step.sides, 4 | 6 | 8 | 10 | 12 | 20 | 100)
        })
}

impl Formula {
    pub fn validate(&self, base: u8) -> Result<(), &'static str> {
        let (first, last) = match self.scale {
            Scale::CastLevel => (base, 9),
            Scale::CharacterLevel => (1, 20),
        };
        if self.version != 1 || !valid_steps(&self.steps, first, last) {
            return Err(
                "Controlla versione, dadi, livello iniziale e soglie crescenti della formula.",
            );
        }
        Ok(())
    }

    pub fn resolve(
        &self,
        cast_level: u8,
        character_level: u8,
        modifier: Option<i32>,
    ) -> Option<Roll> {
        let level = match self.scale {
            Scale::CastLevel => cast_level,
            Scale::CharacterLevel => character_level,
        };
        let step = self.steps.iter().rev().find(|step| step.at <= level)?;
        let modifier = if self.add_casting_modifier {
            modifier?
        } else {
            0
        };
        Some(Roll {
            kind: self.kind,
            count: step.count,
            sides: step.sides,
            bonus: i32::from(step.bonus).checked_add(modifier)?,
        })
    }
}

/// The pack declares only the thresholds at which duration changes.
pub fn duration_at(data: &serde_json::Value, level: u8) -> (&serde_json::Value, bool) {
    let source = data["castDurationSteps"]
        .as_array()
        .and_then(|steps| {
            steps
                .iter()
                .rev()
                .find(|step| step["at"].as_u64().is_some_and(|at| at <= u64::from(level)))
        })
        .unwrap_or(data);
    (&source["duration"], source["concentration"] == true)
}

/// Convert a finite spell duration to combat rounds.
pub fn timed_duration_rounds(duration: &serde_json::Value) -> Option<u32> {
    if duration["kind"] != "timed" {
        return None;
    }
    let count = u32::try_from(duration["amount"].as_u64()?).ok()?;
    let unit = match duration["unit"].as_str()? {
        "round" => 1,
        "minute" => 10,
        "hour" => 600,
        "day" => 14_400,
        "week" => 100_800,
        // A turn is a boundary-relative duration, and calendar years vary.
        _ => return None,
    };
    (count > 0).then(|| count.checked_mul(unit)).flatten()
}

pub(crate) fn timed_concentration_rounds(duration: &serde_json::Value) -> Option<u32> {
    let ends = duration["endsOn"].as_array()?;
    if ends.iter().any(|cause| cause == "elapsed")
        && ends.iter().any(|cause| cause == "concentration-lost")
    {
        timed_duration_rounds(duration)
    } else {
        None
    }
}

/// Records only the facts relevant to the edition's limit on a single turn.
/// Reactions taken on someone else's turn use that turn's separate history.
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TurnCast {
    pub slot: bool,
    pub bonus_action: bool,
    pub action_cantrip: bool,
    pub leveled: bool,
    pub quickened_revised: bool,
}

impl TurnCast {
    pub fn permitted(self, edition: Edition, previous: &[Self]) -> bool {
        previous.iter().all(|other| {
            !((self.quickened_revised && other.leveled)
                || (other.quickened_revised && self.leveled))
                && match edition {
                    Edition::Classic => {
                        (!self.bonus_action || other.action_cantrip)
                            && (!other.bonus_action || self.action_cantrip)
                    }
                    Edition::Revised => !(self.slot && other.slot),
                }
        })
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Alteration {
    Subtle,
    Quickened,
    Extended,
    Distant,
    Careful,
    Heightened,
    Transmuted,
    Twinned,
    Empowered,
    Seeking,
}

impl Alteration {
    pub fn after_roll(self) -> bool {
        matches!(self, Self::Empowered | Self::Seeking)
    }
}

/// The altered fields are returned to the domain for costing and enforcement.
pub fn alter(
    kind: Alteration,
    edition: Edition,
    time: &mut serde_json::Value,
    range: &mut serde_json::Value,
    duration: &mut serde_json::Value,
    components: &mut serde_json::Value,
) -> Result<(), &'static str> {
    use serde_json::json;
    match kind {
        Alteration::Careful
        | Alteration::Heightened
        | Alteration::Transmuted
        | Alteration::Twinned
        | Alteration::Empowered
        | Alteration::Seeking => {
            return Err("Questa opzione richiede i dati del bersaglio o del tiro.");
        }
        Alteration::Subtle => {
            let Some(fields) = components.as_object_mut() else {
                return Err("Componenti non disponibili.");
            };
            let verbal = fields.remove("verbal").is_some_and(|v| v == true);
            let somatic = fields.remove("somatic").is_some_and(|v| v == true);
            let material = edition == Edition::Revised
                && fields
                    .get("material")
                    .is_some_and(|m| m.get("cost").is_none() && m["consumed"] != true);
            if material {
                fields.remove("material");
            }
            if !verbal && !somatic && !material {
                return Err("Nessuna componente eliminabile.");
            }
        }
        Alteration::Quickened => {
            if time["unit"] != "action" || time["amount"] != 1 {
                return Err("Occorre un incantesimo da un’azione.");
            }
            time["unit"] = json!("bonus-action");
        }
        Alteration::Distant => {
            if range["kind"] == "touch" {
                *range = json!({"kind":"distance","feet":30});
            } else if range["kind"] == "distance"
                && let Some(n) = range["feet"]
                    .as_f64()
                    .filter(|n| *n >= 5.0 && *n <= f64::MAX / 2.0)
            {
                range["feet"] = json!(2.0 * n);
            } else {
                return Err("La portata non è estendibile.");
            }
        }
        Alteration::Extended => {
            let factor = match duration["unit"].as_str() {
                Some("minute") => 1,
                Some("hour") => 60,
                Some("day") => 1440,
                Some("week") => 10080,
                Some("year") => 525600,
                _ => return Err("Occorre una durata di almeno un minuto."),
            };
            let Some(n) = duration["amount"].as_u64().filter(|n| *n > 0) else {
                return Err("Durata indeterminata.");
            };
            if duration["kind"] != "timed" {
                return Err("La durata non è estendibile.");
            }
            let minutes = n.saturating_mul(factor);
            if minutes >= 1440 {
                return Err("L’estensione ha già raggiunto il limite di 24 ore.");
            }
            let extended = (minutes * 2).min(1440);
            let (amount, unit) = if extended % 60 == 0 {
                (extended / 60, "hour")
            } else {
                (extended, "minute")
            };
            duration["amount"] = json!(amount);
            duration["unit"] = json!(unit);
        }
    }
    Ok(())
}
