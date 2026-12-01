use axum::http::StatusCode;
use grimoria_compendium::builder::{BuilderInput, CharacterProfile, ProfileMeasure, ProfileValue};
use serde_json::{Number, Value};

use crate::platform::{Problem, Result};

pub(super) fn normalize(build: &mut BuilderInput) -> Result<()> {
    let Some(profile) = &mut build.profile else {
        return Ok(());
    };
    for field in [
        &mut profile.gender,
        &mut profile.eyes,
        &mut profile.skin,
        &mut profile.hair,
    ] {
        normalize_field(field, 100, false)?;
    }
    validate_optional(
        &profile.age,
        "invalid_profile_age",
        "L’età deve essere un numero intero di anni da 0 in su.",
        |measure| {
            measure.unit == "year"
                && whole_years(&measure.value).is_some_and(|years| years <= 9_007_199_254_740_991)
        },
    )?;
    validate_optional(
        &profile.height,
        "invalid_profile_height",
        "L’altezza deve essere maggiore di zero e indicata in centimetri o pollici.",
        |measure| matches!(measure.unit.as_str(), "cm" | "in") && positive(measure),
    )?;
    validate_optional(
        &profile.weight,
        "invalid_profile_weight",
        "Il peso deve essere maggiore di zero e indicato in chilogrammi o libbre.",
        |measure| matches!(measure.unit.as_str(), "kg" | "lb") && positive(measure),
    )?;
    validate_optional(
        &profile.alignment,
        "invalid_profile_alignment",
        "Scegli un allineamento valido.",
        |alignment| {
            matches!(
                alignment.code.as_str(),
                "lawful-good"
                    | "neutral-good"
                    | "chaotic-good"
                    | "lawful-neutral"
                    | "neutral"
                    | "chaotic-neutral"
                    | "lawful-evil"
                    | "neutral-evil"
                    | "chaotic-evil"
            )
        },
    )?;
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

fn validate_optional<T>(
    field: &Option<ProfileValue<T>>,
    code: &'static str,
    message: &str,
    validate: impl FnOnce(&T) -> bool,
) -> Result<()> {
    match field {
        Some(ProfileValue::Legacy(text)) => validate_text(text, 100, false)
            .map_err(|problem| Problem::new(StatusCode::BAD_REQUEST, code, &problem.message)),
        Some(ProfileValue::Structured(value)) if !validate(value) => {
            Err(Problem::new(StatusCode::BAD_REQUEST, code, message))
        }
        _ => Ok(()),
    }
}

fn whole_years(number: &Number) -> Option<u64> {
    if let Some(years) = number.as_u64() {
        return Some(years);
    }

    // Decimal and exponent spellings can still represent an integer. Inspect
    // the original JSON digits so a fraction cannot round into a valid age.
    let literal = number.as_str();
    let (mantissa, exponent) = literal.split_once(['e', 'E']).unwrap_or((literal, "0"));
    let unsigned = mantissa.strip_prefix('-').unwrap_or(mantissa);
    let (whole, fraction) = unsigned.split_once('.').unwrap_or((unsigned, ""));
    let digits = format!("{whole}{fraction}");
    let significant = digits.trim_end_matches('0');
    if significant.is_empty() {
        return Some(0);
    }
    if mantissa.starts_with('-') {
        return None;
    }

    let trailing_zeros = digits.len() - significant.len();
    let exponent = exponent.parse::<i64>().ok()?;
    let scale = exponent
        .checked_sub(fraction.len() as i64)?
        .checked_add(trailing_zeros as i64)?;
    let scale = u32::try_from(scale).ok()?;
    let integer = significant.parse::<u64>().ok()?;
    integer.checked_mul(10_u64.checked_pow(scale)?)
}

fn positive(measure: &ProfileMeasure) -> bool {
    // Height and weight accept fractions within the range of client numbers.
    measure
        .value
        .as_f64()
        .is_some_and(|value| value.is_finite() && value > 0.0)
}

fn normalize_field(field: &mut String, limit: usize, multiline: bool) -> Result<()> {
    let text = if multiline {
        field.as_str()
    } else {
        field.trim()
    };
    validate_text(text, limit, multiline)?;
    if text.trim().is_empty() {
        field.clear();
    } else if !multiline && text.len() != field.len() {
        *field = text.to_owned();
    }
    Ok(())
}

fn validate_text(text: &str, limit: usize, multiline: bool) -> Result<()> {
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
    Ok(())
}

// Narrative text follows the permissions of its draft or sheet.
pub(super) fn take_from_build(build: &mut Value) -> Option<Value> {
    build.as_object_mut()?.remove("profile")
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn keeps_optional_measurements_and_narrative_values_in_their_original_shape() {
        let saved = json!({
            "profile": {
                "age":{"value":0,"unit":"year"},
                "height":"  alto come una porta  ",
                "weight":{"value":82.75,"unit":"kg"},
                "alignment":"segue soltanto il suo giuramento"
            }
        });
        let mut build: BuilderInput = serde_json::from_value(saved.clone()).unwrap();
        normalize(&mut build).unwrap();
        assert_eq!(
            serde_json::to_value(build).unwrap()["profile"],
            saved["profile"]
        );
    }

    #[test]
    fn rejects_invalid_measurements_and_alignment_on_the_corresponding_field() {
        for (field, value) in [
            ("age", json!({"value":-1,"unit":"year"})),
            ("age", json!({"value":2.5,"unit":"year"})),
            ("age", json!({"value":9007199254740992_u64,"unit":"year"})),
            ("height", json!({"value":0,"unit":"cm"})),
            ("height", json!({"value":172.4,"unit":"kg"})),
            ("weight", json!({"value":-4.5,"unit":"lb"})),
            ("alignment", json!({"code":"no-alignment"})),
        ] {
            let mut build: BuilderInput =
                serde_json::from_value(json!({"profile":{(field):value}})).unwrap();
            assert_eq!(
                normalize(&mut build).unwrap_err().code,
                format!("invalid_profile_{field}")
            );
        }
    }

    #[test]
    fn normalizes_exact_ages_to_json_integers() {
        for (value, years) in [
            ("0", 0_u64),
            ("-0.0", 0),
            ("0e999999999999999999999999", 0),
            ("1.0", 1),
            ("1e0", 1),
            ("42.0000", 42),
            ("4200e-2", 42),
            ("0.42e2", 42),
            ("9007199254740991", 9_007_199_254_740_991),
            ("9.007199254740991E+15", 9_007_199_254_740_991),
            ("90071992547409910e-1", 9_007_199_254_740_991),
        ] {
            let body = format!(r#"{{"profile":{{"age":{{"value":{value},"unit":"year"}}}}}}"#);
            let mut build: BuilderInput = serde_json::from_str(&body).unwrap();
            normalize(&mut build).unwrap();
            assert_eq!(
                serde_json::to_value(build).unwrap()["profile"]["age"],
                json!({"value":years,"unit":"year"}),
                "{value}"
            );
        }
        for value in [
            "1.00000000000000001",
            "0.99999999999999999",
            "1e-400",
            "-1e-400",
            "9007199254740991.1",
            "9007199254740992e0",
        ] {
            let body = format!(r#"{{"profile":{{"age":{{"value":{value},"unit":"year"}}}}}}"#);
            let mut build: BuilderInput = serde_json::from_str(&body).unwrap();
            assert_eq!(
                normalize(&mut build).unwrap_err().code,
                "invalid_profile_age",
                "{value}"
            );
        }
    }

    #[test]
    fn decimal_measures_stay_positive_and_finite_in_the_client_number_range() {
        for (field, unit) in [("height", "cm"), ("weight", "lb")] {
            for value in ["1.725e2", "172.5000", "5e-324", "1.7976931348623157e308"] {
                let body =
                    format!(r#"{{"profile":{{"{field}":{{"value":{value},"unit":"{unit}"}}}}}}"#);
                let expected: Value = serde_json::from_str(&body).unwrap();
                let mut build: BuilderInput = serde_json::from_str(&body).unwrap();
                normalize(&mut build).unwrap();
                assert_eq!(
                    serde_json::to_value(build).unwrap()["profile"],
                    expected["profile"]
                );
            }
            for value in ["-0.1", "0e1", "1e-400", "1e309"] {
                let body =
                    format!(r#"{{"profile":{{"{field}":{{"value":{value},"unit":"{unit}"}}}}}}"#);
                let mut build: BuilderInput = serde_json::from_str(&body).unwrap();
                assert_eq!(
                    normalize(&mut build).unwrap_err().code,
                    format!("invalid_profile_{field}"),
                    "{value}"
                );
            }
        }
    }
}
