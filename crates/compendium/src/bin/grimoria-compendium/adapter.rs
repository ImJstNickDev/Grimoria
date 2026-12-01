use grimoria_compendium::ValidationError;
use serde_json::{Map, Value, json};

const RECORD_FIELDS: [(&str, &str); 7] = [
    ("category", "kind"),
    ("sourceId", "source"),
    ("revision", "revision"),
    ("visibility", "visibility"),
    ("texts", "translations"),
    ("attributes", "data"),
    ("links", "relations"),
];

pub fn convert_synthetic(source: Value) -> Result<Value, Vec<ValidationError>> {
    let Value::Object(mut source) = source else {
        return Err(vec![error(
            "",
            "expected_object",
            "Expected a source object",
        )]);
    };

    let release = source.remove("release");
    let records = source.remove("records");
    let mut diagnostics = unmapped_fields(&source, "");
    if release.is_none() {
        diagnostics.push(error(
            "/release",
            "missing_field",
            "Expected release metadata",
        ));
    }
    let Some(Value::Array(records)) = records else {
        diagnostics.push(error(
            "/records",
            "expected_array",
            "Expected an array of records",
        ));
        return Err(diagnostics);
    };

    let entries: Vec<_> = records
        .into_iter()
        .enumerate()
        .filter_map(|(index, record)| convert_record(index, record, &mut diagnostics))
        .collect();
    if diagnostics.is_empty() {
        Ok(json!({ "manifest": release, "entries": entries }))
    } else {
        Err(diagnostics)
    }
}

fn convert_record(
    index: usize,
    record: Value,
    diagnostics: &mut Vec<ValidationError>,
) -> Option<Map<String, Value>> {
    let path = format!("/records/{index}");
    let Value::Object(mut source) = record else {
        diagnostics.push(error(path, "expected_object", "Expected a record object"));
        return None;
    };
    let components: Vec<_> = ["category", "sourceId", "key"]
        .into_iter()
        .filter_map(|field| match source.get(field).and_then(Value::as_str) {
            Some(part) if !part.is_empty() => Some(part),
            _ => {
                diagnostics.push(error(
                    format!("{path}/{field}"),
                    "expected_string",
                    "Expected a non-empty ID component",
                ));
                None
            }
        })
        .collect();
    let mut entry = Map::new();
    if components.len() == 3 {
        entry.insert("id".into(), Value::String(components.join(".")));
    }
    source.remove("key");
    for (from, to) in RECORD_FIELDS {
        if let Some(value) = source.remove(from) {
            entry.insert(to.into(), value);
        }
    }
    diagnostics.extend(unmapped_fields(&source, &path));
    Some(entry)
}

fn unmapped_fields(fields: &Map<String, Value>, parent: &str) -> Vec<ValidationError> {
    fields
        .keys()
        .map(|field| {
            let field = field.replace('~', "~0").replace('/', "~1");
            error(
                format!("{parent}/{field}"),
                "unmapped_field",
                "The source field has no canonical mapping",
            )
        })
        .collect()
}

pub fn source_diagnostic(mut issue: ValidationError) -> ValidationError {
    if let Some(suffix) = issue.path.strip_prefix("/manifest") {
        issue.path = format!("/release{suffix}");
    } else if let Some(suffix) = issue.path.strip_prefix("/entries") {
        issue.path = match suffix
            .strip_prefix('/')
            .and_then(|path| path.split_once('/'))
        {
            Some((index, field_path)) => {
                let (field, subfield) = field_path.split_once('/').unwrap_or((field_path, ""));
                let source = if field == "id" {
                    "key"
                } else {
                    RECORD_FIELDS
                        .iter()
                        .find(|(_, to)| *to == field)
                        .map_or(field, |(from, _)| from)
                };
                if subfield.is_empty() {
                    format!("/records/{index}/{source}")
                } else {
                    format!("/records/{index}/{source}/{subfield}")
                }
            }
            None => format!("/records{suffix}"),
        };
    }
    issue
}

pub fn error(path: impl Into<String>, code: &str, message: impl Into<String>) -> ValidationError {
    ValidationError {
        path: path.into(),
        code: code.into(),
        message: message.into(),
    }
}
