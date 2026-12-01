use serde_json::{Number, Value};

// PostgreSQL stores the entry as JSONB, whose decimals must fit numeric.
const MAX_NUMERIC_FRACTIONAL_DIGITS: i64 = 16_383;

#[derive(Clone, Copy)]
enum Field {
    Data,
    Quote,
    Amount,
    Other,
}

/// Keep the v1 serializer's numeric spelling for equivalent values so installed
/// releases and unchanged revisions retain their digests. Cost and exchange
/// amounts bypass float rounding only when it would change the decimal value.
pub(crate) fn normalize(data: &mut Value) -> Result<(), ()> {
    normalize_field(data, Field::Data)
}

fn normalize_field(value: &mut Value, field: Field) -> Result<(), ()> {
    match value {
        Value::Array(values) => {
            for child in values {
                normalize_field(child, Field::Other)?;
            }
        }
        Value::Object(values) => {
            for (key, child) in values {
                let field = match (field, key.as_str()) {
                    (Field::Data, "cost" | "exchange") => Field::Quote,
                    (Field::Quote, "amount") => Field::Amount,
                    _ => Field::Other,
                };
                normalize_field(child, field)?;
            }
        }
        Value::Number(number) => {
            if number.as_str() != "-0" && (number.is_i64() || number.is_u64()) {
                return Ok(());
            }
            // The typed parser follows the original float parser even with
            // arbitrary precision enabled for deserializing JSON values.
            let parsed = serde_json::from_str::<f64>(number.as_str()).map_err(|_| ())?;
            let legacy = Number::from_f64(parsed).ok_or(())?;
            if matches!(field, Field::Amount) && number.as_str() != legacy.as_str() {
                let exact = Decimal::parse(number.as_str()).ok_or(())?;
                if Some(&exact) != Decimal::parse(legacy.as_str()).as_ref() {
                    if exact.exponent < -MAX_NUMERIC_FRACTIONAL_DIGITS {
                        return Err(());
                    }
                    *number = exact.canonical().parse().map_err(|_| ())?;
                    return Ok(());
                }
            }
            *number = legacy;
        }
        _ => {}
    }
    Ok(())
}

#[derive(Eq, PartialEq)]
struct Decimal {
    negative: bool,
    digits: String,
    exponent: i64,
}

impl Decimal {
    fn parse(value: &str) -> Option<Self> {
        let negative = value.starts_with('-');
        let value = value.strip_prefix('-').unwrap_or(value);
        let (mantissa, exponent) = value.split_once(['e', 'E']).unwrap_or((value, "0"));
        let scale = mantissa
            .split_once('.')
            .map_or(0, |(_, fraction)| fraction.len());
        let digits = mantissa.replace('.', "");
        let significant = digits.trim_start_matches('0').trim_end_matches('0');
        if significant.is_empty() {
            return Some(Self {
                negative: false,
                digits: "0".into(),
                exponent: 0,
            });
        }
        let trailing = digits.len() - digits.trim_end_matches('0').len();
        let exponent = exponent
            .parse::<i64>()
            .ok()?
            .checked_sub(scale as i64)?
            .checked_add(trailing as i64)?;
        Some(Self {
            negative,
            digits: significant.to_owned(),
            exponent,
        })
    }

    fn canonical(self) -> String {
        let sign = if self.negative { "-" } else { "" };
        if self.exponent == 0 {
            return format!("{sign}{}", self.digits);
        }
        let point = self.exponent.saturating_add(self.digits.len() as i64);
        if (1..self.digits.len() as i64).contains(&point) {
            let (whole, fraction) = self.digits.split_at(point as usize);
            return format!("{sign}{whole}.{fraction}");
        }
        // Exponent notation keeps a very small amount compact.
        format!("{sign}{}e{}", self.digits, self.exponent)
    }
}
