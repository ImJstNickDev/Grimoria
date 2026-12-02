use axum::http::StatusCode;
use grimoria_compendium::builder::{BuilderInput, CharacterProfile, ProfileMeasure, ProfileValue};
use serde_json::{Number, Value, json};
use sqlx::{AssertSqlSafe, Postgres, Transaction, types::Json};
use uuid::Uuid;

use super::{lifecycle, storage};
use crate::platform::{Problem, Result};

pub(super) fn normalize(build: &mut BuilderInput) -> Result<()> {
    normalize_profile(&mut build.profile)
}

pub(in crate::platform) fn normalize_profile(value: &mut Option<CharacterProfile>) -> Result<()> {
    let Some(profile) = value.as_mut() else {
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
    normalize_optional(
        &mut profile.age,
        "invalid_profile_age",
        "L’età deve essere un numero intero di anni da 0 in su.",
        normalize_age,
    )?;
    normalize_optional(
        &mut profile.height,
        "invalid_profile_height",
        "L’altezza deve essere maggiore di zero e indicata in centimetri o pollici.",
        |measure| matches!(measure.unit.as_str(), "cm" | "in") && normalize_positive(measure),
    )?;
    normalize_optional(
        &mut profile.weight,
        "invalid_profile_weight",
        "Il peso deve essere maggiore di zero e indicato in chilogrammi o libbre.",
        |measure| matches!(measure.unit.as_str(), "kg" | "lb") && normalize_positive(measure),
    )?;
    normalize_optional(
        &mut profile.alignment,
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
        *value = None;
    }
    Ok(())
}

fn normalize_optional<T>(
    field: &mut Option<ProfileValue<T>>,
    code: &'static str,
    message: &str,
    normalize: impl FnOnce(&mut T) -> bool,
) -> Result<()> {
    match field {
        Some(ProfileValue::Legacy(text)) => validate_text(text, 100, false)
            .map_err(|problem| Problem::new(StatusCode::BAD_REQUEST, code, &problem.message)),
        Some(ProfileValue::Structured(value)) => {
            if normalize(value) {
                Ok(())
            } else {
                Err(Problem::new(StatusCode::BAD_REQUEST, code, message))
            }
        }
        None => Ok(()),
    }
}

fn normalize_age(measure: &mut ProfileMeasure) -> bool {
    let Some(years) = whole_years(&measure.value)
        .filter(|&years| measure.unit == "year" && years <= 9_007_199_254_740_991)
    else {
        return false;
    };
    measure.value = Number::from(years);
    true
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

fn normalize_positive(measure: &mut ProfileMeasure) -> bool {
    if let Some(value) = measure.value.as_u64() {
        return value > 0;
    }

    // Store the supported client number in a spelling that also fits JSONB.
    let Some(value) = measure
        .value
        .as_f64()
        .filter(|&value| value > 0.0)
        .and_then(Number::from_f64)
    else {
        return false;
    };
    measure.value = value;
    true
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

pub(in crate::platform) struct SheetProfile {
    pub account_id: Uuid,
    pub active: bool,
    pub alive: bool,
    pub revision: i32,
    pub profile: Option<CharacterProfile>,
}

pub(in crate::platform) async fn sheet_profile(
    tx: &mut Transaction<'_, Postgres>,
    campaign: Uuid,
    character: Uuid,
    account: Uuid,
    is_dm: bool,
    write: bool,
) -> Result<SheetProfile> {
    const SELECT: &str = "SELECT c.account_id, c.status = 'active', s.revision,
                                 NULLIF(s.build->'profile', 'null'::jsonb)
        FROM grimoria.characters c JOIN grimoria.character_sheets s
            ON (s.campaign_id, s.character_id) = (c.campaign_id, c.id)
        WHERE c.campaign_id = $1 AND c.id = $2 AND ($4 OR c.account_id = $3)";
    let lock = if write {
        "FOR UPDATE OF c, s"
    } else {
        "FOR SHARE OF c, s"
    };
    let (account_id, active, revision, profile): (Uuid, bool, i32, Option<Json<CharacterProfile>>) =
        sqlx::query_as(AssertSqlSafe(format!("{SELECT} {lock}")))
            .bind(campaign)
            .bind(character)
            .bind(account)
            .bind(is_dm)
            .fetch_one(&mut **tx)
            .await?;
    // The lifecycle can have changed while waiting for the character/sheet lock.
    let alive = lifecycle::view(tx, character).await?.death_state == lifecycle::DeathState::Alive;
    Ok(SheetProfile {
        account_id,
        active,
        alive,
        revision,
        profile: profile.map(|Json(profile)| profile),
    })
}

pub(in crate::platform) async fn save_sheet_profile(
    tx: &mut Transaction<'_, Postgres>,
    campaign: Uuid,
    character: Uuid,
    actor: Uuid,
    profile: Option<&CharacterProfile>,
) -> Result<i32> {
    let revision: i32 = sqlx::query_scalar(
        "UPDATE grimoria.character_sheets
         SET build = CASE WHEN $3::jsonb IS NULL THEN build - 'profile'
                          ELSE jsonb_set(build, '{profile}', $3) END,
             revision = revision + 1, updated_at = clock_timestamp()
         WHERE campaign_id = $1 AND character_id = $2 RETURNING revision",
    )
    .bind(campaign)
    .bind(character)
    .bind(profile.map(Json))
    .fetch_one(&mut **tx)
    .await?;
    storage::append_history(
        tx,
        campaign,
        character,
        revision,
        actor,
        "character.profile_changed",
        json!({}),
    )
    .await?;
    Ok(revision)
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
            for (value, supported) in [
                ("1.725e2".to_owned(), 172.5),
                ("172.5000".to_owned(), 172.5),
                ("5e-324".to_owned(), f64::from_bits(1)),
                ("1.7976931348623157e308".to_owned(), f64::MAX),
                (format!("1.{}", "0".repeat(16_400)), 1.0),
            ] {
                let body =
                    format!(r#"{{"profile":{{"{field}":{{"value":{value},"unit":"{unit}"}}}}}}"#);
                let mut build: BuilderInput = serde_json::from_str(&body).unwrap();
                normalize(&mut build).unwrap();
                let saved = serde_json::to_value(build).unwrap();
                let number = saved["profile"][field]["value"].as_number().unwrap();
                assert_eq!(number.as_f64(), Some(supported));
                assert!(number.as_str().len() <= 24);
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
