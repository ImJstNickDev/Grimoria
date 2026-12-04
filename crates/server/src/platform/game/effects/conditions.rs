use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Eq, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Condition {
    Blinded,
    Charmed,
    Deafened,
    Frightened,
    Grappled,
    Incapacitated,
    Invisible,
    Paralyzed,
    Petrified,
    Poisoned,
    Prone,
    Restrained,
    Stunned,
    Unconscious,
}

impl Condition {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Blinded => "Accecato",
            Self::Charmed => "Affascinato",
            Self::Deafened => "Assordato",
            Self::Frightened => "Spaventato",
            Self::Grappled => "Afferrato",
            Self::Incapacitated => "Incapacitato",
            Self::Invisible => "Invisibile",
            Self::Paralyzed => "Paralizzato",
            Self::Petrified => "Pietrificato",
            Self::Poisoned => "Avvelenato",
            Self::Prone => "Prono",
            Self::Restrained => "Trattenuto",
            Self::Stunned => "Stordito",
            Self::Unconscious => "Privo di sensi",
        }
    }

    pub(crate) fn prevents_actions(self) -> bool {
        matches!(
            self,
            Self::Incapacitated
                | Self::Paralyzed
                | Self::Petrified
                | Self::Stunned
                | Self::Unconscious
        )
    }

    pub(crate) fn blocks_movement(self) -> bool {
        matches!(
            self,
            Self::Grappled
                | Self::Paralyzed
                | Self::Petrified
                | Self::Restrained
                | Self::Unconscious
        )
    }
}
