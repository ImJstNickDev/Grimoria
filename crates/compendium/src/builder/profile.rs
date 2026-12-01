use serde::{Deserialize, Serialize};

/// Optional player-authored details carried alongside the mechanical build.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct CharacterProfile {
    #[serde(skip_serializing_if = "String::is_empty")]
    pub gender: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub alignment: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub age: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub height: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub weight: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub eyes: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub skin: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub hair: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub appearance: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub backstory: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub personality_traits: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub ideals: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub bonds: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub flaws: String,
}
