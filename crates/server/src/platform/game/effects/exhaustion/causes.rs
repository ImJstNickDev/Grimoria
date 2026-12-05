use super::{Deserialize, Problem, RestEdition, Result, Serialize, Value, json};

#[derive(Clone, Copy, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(in super::super) enum Cause {
    Dehydration,
    Malnutrition,
    Suffocation,
}

impl Cause {
    pub(super) const ALL: [Self; 3] = [Self::Dehydration, Self::Malnutrition, Self::Suffocation];

    fn key(self) -> &'static str {
        match self {
            Self::Dehydration => "dehydration",
            Self::Malnutrition => "malnutrition",
            Self::Suffocation => "suffocation",
        }
    }
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(in super::super) enum Exposure {
    Dehydration,
    HalfWater,
    Malnutrition,
    LimitedFood,
    Suffocation,
}

impl Exposure {
    pub(in super::super) fn cause(self) -> Cause {
        match self {
            Self::Dehydration | Self::HalfWater => Cause::Dehydration,
            Self::Malnutrition | Self::LimitedFood => Cause::Malnutrition,
            Self::Suffocation => Cause::Suffocation,
        }
    }

    pub(in super::super) fn gain(
        self,
        edition: RestEdition,
        current: u8,
        total: Option<i32>,
    ) -> Result<(Cause, u8)> {
        use Exposure::*;
        let water_gain = if edition == RestEdition::Legacy && current > 0 {
            2
        } else {
            1
        };
        let (difficulty, gain) = match (self, edition) {
            (Dehydration, _) => (None, water_gain),
            (HalfWater, RestEdition::Legacy) => (Some(15), water_gain),
            (Malnutrition, _) => (None, 1),
            (LimitedFood, RestEdition::Revised) => (Some(10), 1),
            (Suffocation, RestEdition::Revised) => (None, 1),
            _ => {
                return Err(Problem::bad(
                    "Questa causa non assegna Esaurimento con la fonte selezionata.",
                ));
            }
        };
        match (difficulty, total) {
            (Some(difficulty), Some(total)) => {
                Ok((self.cause(), if total < difficulty { gain } else { 0 }))
            }
            (None, None) => Ok((self.cause(), gain)),
            _ => Err(Problem::bad(
                "Registra il totale fisico nei soli casi che richiedono un tiro salvezza.",
            )),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Attribution {
    pub(super) levels: u8,
    pub(super) locked_levels: u8,
}

#[derive(Clone, Copy, Default, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Causes {
    #[serde(skip_serializing_if = "Option::is_none")]
    dehydration: Option<Attribution>,
    #[serde(skip_serializing_if = "Option::is_none")]
    malnutrition: Option<Attribution>,
    #[serde(skip_serializing_if = "Option::is_none")]
    suffocation: Option<Attribution>,
}

impl Causes {
    pub(super) fn is_empty(&self) -> bool {
        self.levels() == 0
    }

    pub(super) fn levels(&self) -> u8 {
        [self.dehydration, self.malnutrition, self.suffocation]
            .into_iter()
            .flatten()
            .fold(0u8, |sum, cause| sum.saturating_add(cause.levels))
    }

    pub(super) fn has_locked(&self) -> bool {
        self.locked_levels() > 0
    }

    pub(super) fn locked_levels(&self) -> u8 {
        [self.dehydration, self.malnutrition, self.suffocation]
            .into_iter()
            .flatten()
            .fold(0u8, |sum, cause| sum.saturating_add(cause.locked_levels))
    }

    pub(super) fn view(self) -> Value {
        Value::Object(
            Cause::ALL
                .into_iter()
                .zip([self.dehydration, self.malnutrition, self.suffocation])
                .filter_map(|(cause, attribution)| {
                    let entry = attribution?;
                    let mut view = json!({"levels":entry.levels,"locked":entry.locked_levels>0});
                    if 0 < entry.locked_levels && entry.locked_levels < entry.levels {
                        view["lockedLevels"] = json!(entry.locked_levels);
                    }
                    Some((cause.key().into(), view))
                })
                .collect(),
        )
    }

    pub(super) fn slot(&mut self, cause: Cause) -> &mut Option<Attribution> {
        match cause {
            Cause::Dehydration => &mut self.dehydration,
            Cause::Malnutrition => &mut self.malnutrition,
            Cause::Suffocation => &mut self.suffocation,
        }
    }
}
