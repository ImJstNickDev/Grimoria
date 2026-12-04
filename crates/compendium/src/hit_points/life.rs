//! Life transitions after resolving a physical death save or a hit point operation.

use super::{HitPoints, Resolution};
use serde::Serialize;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum State {
    Healthy,
    #[default]
    Dying,
    Stable,
    Pending,
    Finalized,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Life {
    pub state: State,
    pub successes: u8,
    pub failures: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    DeathSaveUnavailable,
    InvalidNaturalRoll,
    CorrectionUnavailable,
    InvalidCounters,
}

impl Life {
    pub fn from_status(
        hit_points: HitPoints,
        status: &str,
        stable: bool,
        successes: u8,
        failures: u8,
    ) -> Self {
        match status {
            "finalized" => Self {
                state: State::Finalized,
                successes,
                failures,
            },
            "pending" => Self {
                state: State::Pending,
                successes,
                failures,
            },
            _ if hit_points.current > 0 => Self::healthy(),
            _ if stable => Self::stable(),
            _ => Self {
                state: State::Dying,
                successes,
                failures,
            },
        }
    }

    fn healthy() -> Self {
        Self {
            state: State::Healthy,
            ..Self::default()
        }
    }

    fn stable() -> Self {
        Self {
            state: State::Stable,
            ..Self::default()
        }
    }

    fn add_failures(mut self, count: u8) -> Self {
        self.failures = (self.failures + count).min(3);
        self.state = if self.failures == 3 {
            State::Pending
        } else {
            State::Dying
        };
        self
    }

    pub fn after_hit_points(self, resolution: &Resolution, critical: bool) -> Self {
        if matches!(self.state, State::Pending | State::Finalized) {
            return self;
        }
        if resolution.after.current > 0 {
            return Self::healthy();
        }
        if resolution.excess_damage >= u64::from(resolution.before.maximum) {
            return Self {
                state: State::Pending,
                ..self
            };
        }
        if resolution.before.current > 0 {
            return Self::default();
        }
        if resolution.total_damage > 0 {
            return self.add_failures(if critical { 2 } else { 1 });
        }
        self
    }

    pub fn record(self, natural: u8, total: i32) -> Result<(Self, bool), Error> {
        if self.state != State::Dying {
            return Err(Error::DeathSaveUnavailable);
        }
        match natural {
            1 => Ok((self.add_failures(2), false)),
            20 => Ok((Self::healthy(), true)),
            2..=19 if total < 10 => Ok((self.add_failures(1), false)),
            2..=19 if self.successes == 2 => Ok((Self::stable(), false)),
            2..=19 => Ok((
                Self {
                    successes: self.successes + 1,
                    ..self
                },
                false,
            )),
            _ => Err(Error::InvalidNaturalRoll),
        }
    }

    pub fn correct(self, successes: u8, failures: u8, stable: bool) -> Result<Self, Error> {
        if !matches!(self.state, State::Dying | State::Stable) {
            return Err(Error::CorrectionUnavailable);
        }
        if successes >= 3 || failures >= 3 || (stable && (successes != 0 || failures != 0)) {
            return Err(Error::InvalidCounters);
        }
        Ok(if stable {
            Self::stable()
        } else {
            Self {
                state: State::Dying,
                successes,
                failures,
            }
        })
    }
}
