use serde::Deserialize;
use serde_json::Value;

use crate::ValidationError;

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Bounds {
    min: Option<i32>,
    max: Option<i32>,
    #[serde(default)]
    min_exclusive: bool,
    #[serde(default)]
    max_exclusive: bool,
}

impl Bounds {
    fn closed(self) -> Option<(i32, i32)> {
        if self.min.is_none() && self.max.is_none()
            || self.min_exclusive && self.min.is_none()
            || self.max_exclusive && self.max.is_none()
        {
            return None;
        }
        let min = self
            .min
            .unwrap_or(i32::MIN)
            .checked_add(i32::from(self.min_exclusive))?;
        let max = self
            .max
            .unwrap_or(i32::MAX)
            .checked_sub(i32::from(self.max_exclusive))?;
        (min <= max).then_some((min, max))
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Profile {
    version: u8,
}

struct Row {
    index: usize,
    field: &'static str,
    min: i32,
    max: i32,
}

pub struct PhysicalOutcome {
    pub row_index: usize,
    pub house_rule: bool,
}

pub struct PhysicalLookup {
    rows: Vec<Row>,
}

impl PhysicalLookup {
    /// Reads the declared lookup from either source data or its authorized projection.
    /// The projected table can contain no rows when all linked outcomes are restricted.
    pub fn from_data(data: &Value, path: &str) -> Result<Option<Self>, ValidationError> {
        let Some(profile) = data.get("physicalLookup") else {
            return Ok(None);
        };
        let profile = serde_json::from_value::<Profile>(profile.clone())
            .ok()
            .filter(|profile| profile.version == 1);
        let (Some(_), Some(rows)) = (profile, data["rows"].as_array()) else {
            return Err(ValidationError::new(
                format!("{path}/physicalLookup"),
                "invalid_physical_lookup",
                "Il profilo di consultazione fisica non è valido.",
            ));
        };
        let mut intervals = Vec::new();
        for (index, row) in rows.iter().enumerate() {
            for (field, value) in [
                ("bounds", Some(&row["bounds"])),
                ("houseRuleBounds", row.get("houseRuleBounds")),
            ] {
                let Some(value) = value else { continue };
                let (min, max) = serde_json::from_value::<Bounds>(value.clone())
                    .ok()
                    .and_then(Bounds::closed)
                    .ok_or_else(|| {
                        ValidationError::new(
                            format!("{path}/rows/{index}/{field}"),
                            "empty_physical_interval",
                            "L’intervallo deve contenere almeno un totale fisico intero.",
                        )
                    })?;
                intervals.push(Row {
                    index,
                    min,
                    max,
                    field,
                });
            }
        }
        intervals.sort_unstable_by_key(|row| (row.min, row.max, row.index));
        if let Some(pair) = intervals.windows(2).find(|pair| pair[0].max >= pair[1].min) {
            return Err(ValidationError::new(
                format!("{path}/rows/{}/{}", pair[1].index, pair[1].field),
                "overlapping_physical_intervals",
                format!(
                    "L’intervallo si sovrappone alla riga {}.",
                    pair[0].index + 1
                ),
            ));
        }
        Ok(Some(Self { rows: intervals }))
    }

    pub fn locate(&self, total: i32) -> Option<usize> {
        self.resolve(total).map(|result| result.row_index)
    }

    pub fn resolve(&self, total: i32) -> Option<PhysicalOutcome> {
        let end = self.rows.partition_point(|row| row.min <= total);
        let row = self.rows.get(end.checked_sub(1)?)?;
        (total <= row.max).then_some(PhysicalOutcome {
            row_index: row.index,
            house_rule: row.field == "houseRuleBounds",
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn lookup(bounds: &[Value]) -> Result<Option<PhysicalLookup>, ValidationError> {
        let rows: Vec<_> = bounds
            .iter()
            .map(|bounds| json!({"bounds": bounds}))
            .collect();
        PhysicalLookup::from_data(
            &json!({"physicalLookup":{"version":1},"rows":rows}),
            "/data",
        )
    }

    #[test]
    fn integer_thresholds_keep_gaps_and_source_row_order() {
        let lookup = lookup(&[
            json!({"min":10,"minExclusive":true}),
            json!({"max":0}),
            json!({"min":1,"max":5,"maxExclusive":true}),
            json!({"min":9,"max":10}),
        ])
        .unwrap()
        .unwrap();
        for (total, row) in [
            (i32::MIN, Some(1)),
            (0, Some(1)),
            (1, Some(2)),
            (4, Some(2)),
            (5, None),
            (8, None),
            (9, Some(3)),
            (10, Some(3)),
            (11, Some(0)),
            (i32::MAX, Some(0)),
        ] {
            assert_eq!(lookup.locate(total), row, "total {total}");
        }
    }

    #[test]
    fn agreed_gap_points_to_the_printed_row_only_within_its_own_bounds() {
        let mut data = json!({"physicalLookup":{"version":1},"rows":[
            {"bounds":{"max":1},"houseRuleBounds":{"min":2,"max":5}},
            {"bounds":{"min":6,"max":8}}
        ]});
        let table = PhysicalLookup::from_data(&data, "/data").unwrap().unwrap();
        for n in 2..=5 {
            let result = table.resolve(n).unwrap();
            assert!(result.house_rule);
            assert_eq!(result.row_index, 0);
        }
        assert!(!table.resolve(1).unwrap().house_rule);
        assert!(!table.resolve(6).unwrap().house_rule);
        assert!(table.resolve(9).is_none());
        data["rows"][0]["houseRuleBounds"]["max"] = json!(6);
        assert!(PhysicalLookup::from_data(&data, "/data").is_err());
    }

    #[test]
    fn rejects_empty_and_overlapping_integer_ranges() {
        for invalid in [
            json!({}),
            json!({"min":5,"max":4}),
            json!({"min":3,"max":3,"minExclusive":true}),
            json!({"min":5,"max":6,"minExclusive":true,"maxExclusive":true}),
            json!({"min":i32::MAX,"minExclusive":true}),
            json!({"max":i32::MIN,"maxExclusive":true}),
            json!({"minExclusive":true,"max":0}),
        ] {
            assert_eq!(
                lookup(&[invalid]).err().unwrap().code,
                "empty_physical_interval"
            );
        }
        let error = lookup(&[json!({"max":0}), json!({"min":0})]).err().unwrap();
        assert_eq!(error.code, "overlapping_physical_intervals");
        assert_eq!(error.path, "/data/rows/1/bounds");
        let empty_projection = lookup(&[]).unwrap().unwrap();
        assert_eq!(empty_projection.locate(0), None);
        assert!(
            PhysicalLookup::from_data(&json!({"rows":[{"roll":{"min":1,"max":20}}]}), "/data")
                .unwrap()
                .is_none()
        );
    }
}
