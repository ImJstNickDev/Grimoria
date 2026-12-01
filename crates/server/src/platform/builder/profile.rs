use grimoria_compendium::builder::{BuilderInput, CharacterProfile};
use serde_json::Value;

use crate::platform::{Problem, Result};

pub(super) fn normalize(build: &mut BuilderInput) -> Result<()> {
    let Some(profile) = &mut build.profile else {
        return Ok(());
    };
    for field in [
        &mut profile.gender,
        &mut profile.alignment,
        &mut profile.age,
        &mut profile.height,
        &mut profile.weight,
        &mut profile.eyes,
        &mut profile.skin,
        &mut profile.hair,
    ] {
        normalize_field(field, 100, false)?;
    }
    for field in [
        &mut profile.appearance,
        &mut profile.personality_traits,
        &mut profile.ideals,
        &mut profile.bonds,
        &mut profile.flaws,
    ] {
        normalize_field(field, 2000, true)?;
    }
    normalize_field(&mut profile.backstory, 12000, true)?;
    if *profile == CharacterProfile::default() {
        build.profile = None;
    }
    Ok(())
}

fn normalize_field(field: &mut String, limit: usize, multiline: bool) -> Result<()> {
    let text = if multiline {
        field.as_str()
    } else {
        field.trim()
    };
    if text.chars().count() > limit {
        return Err(Problem::bad(&format!(
            "Il campo del profilo può contenere al massimo {limit} caratteri."
        )));
    }
    if text.chars().any(|character| {
        character.is_control() && !(multiline && matches!(character, '\t' | '\r' | '\n'))
    }) {
        return Err(Problem::bad("Il profilo contiene un carattere non valido."));
    }
    if text.trim().is_empty() {
        field.clear();
    } else if !multiline && text.len() != field.len() {
        *field = text.to_owned();
    }
    Ok(())
}

// Narrative text follows the permissions of its draft or sheet.
pub(super) fn take_from_build(build: &mut Value) -> Option<Value> {
    build.as_object_mut()?.remove("profile")
}
