use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum Mode {
    Normal,
    Advantage,
    Disadvantage,
}

impl Mode {
    pub(super) fn from_facts(advantage: bool, disadvantage: bool) -> Self {
        match (advantage, disadvantage) {
            (true, false) => Self::Advantage,
            (false, true) => Self::Disadvantage,
            _ => Self::Normal,
        }
    }

    pub(super) fn as_str(self) -> &'static str {
        match self {
            Self::Normal => "normal",
            Self::Advantage => "advantage",
            Self::Disadvantage => "disadvantage",
        }
    }

    pub(super) fn dice(self) -> u8 {
        if self == Self::Normal { 1 } else { 2 }
    }

    pub(super) fn choose(self, dice: &[u8]) -> Option<u8> {
        if dice.iter().any(|face| !(1..=20).contains(face)) {
            return None;
        }
        match (self, dice) {
            (Self::Normal, [a]) => Some(*a),
            (Self::Advantage, [a, b]) => Some(*a.max(b)),
            (Self::Disadvantage, [a, b]) => Some(*a.min(b)),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Mode;

    #[test]
    fn previews_and_physical_results_agree_for_every_effect_combination() {
        for (advantage, disadvantage, expected, dice) in [
            (false, false, "normal", 1),
            (true, false, "advantage", 2),
            (false, true, "disadvantage", 2),
            (true, true, "normal", 1),
        ] {
            let mode = Mode::from_facts(advantage, disadvantage);
            assert_eq!(mode.as_str(), expected);
            assert_eq!(serde_json::json!(mode), expected);
            assert_eq!(mode.dice(), dice);
            assert_eq!(mode.choose(&[20; 2][..usize::from(dice)]), Some(20));
            for invalid in [&[][..], &[1, 2, 3], &[21], &[20, 0], &[21, 1]] {
                assert_eq!(mode.choose(invalid), None);
            }
        }
    }

    #[test]
    fn mode_requires_every_physical_die_and_uses_the_recorded_face() {
        assert_eq!(Mode::Advantage.choose(&[3, 19]), Some(19));
        assert_eq!(Mode::Disadvantage.choose(&[3, 19]), Some(3));
        assert_eq!(Mode::Normal.choose(&[13]), Some(13));
        assert_eq!(Mode::Advantage.choose(&[19]), None);
        assert_eq!(Mode::Normal.choose(&[3, 19]), None);
        assert_eq!(Mode::Disadvantage.choose(&[0, 7]), None);
    }
}
