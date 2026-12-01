use serde::{Deserialize, Serialize};
use serde_json::Number;

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(untagged)]
pub enum ProfileValue<T> {
    Legacy(String),
    Structured(T),
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ProfileMeasure {
    pub value: Number,
    pub unit: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ProfileAlignment {
    pub code: String,
}

/// Optional player-authored details carried alongside the mechanical build.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct CharacterProfile {
    #[serde(skip_serializing_if = "String::is_empty")]
    pub gender: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub alignment: Option<ProfileValue<ProfileAlignment>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub age: Option<ProfileValue<ProfileMeasure>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub height: Option<ProfileValue<ProfileMeasure>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub weight: Option<ProfileValue<ProfileMeasure>>,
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
