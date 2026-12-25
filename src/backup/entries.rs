use crate::model::backup::{
    BackupLxScriptInfo, BackupLxSource, BackupPreferenceEntry, BackupPreferenceValue,
    BackupPreferenceValueType,
};
use serde_json::{Number, Value};

fn array_string(items: &[Value]) -> String {
    items
        .iter()
        .map(|item| match item {
            Value::Null => String::new(),
            Value::Array(nested) => array_string(nested),
            _ => js_string(item),
        })
        .collect::<Vec<_>>()
        .join(",")
}

fn js_string(value: &Value) -> String {
    match value {
        Value::Null => "null".to_owned(),
        Value::Bool(value) => value.to_string(),
        Value::Number(value) => value.as_f64().map_or_else(
            || value.to_string(),
            |number| {
                if number.fract() == 0.0 && number.abs() < 1e21 {
                    format!("{number:.0}")
                } else {
                    value.to_string()
                }
            },
        ),
        Value::String(value) => value.clone(),
        Value::Array(items) => array_string(items),
        Value::Object(_) => "[object Object]".to_owned(),
    }
}

fn js_number(value: Option<&Value>) -> f64 {
    match value {
        None | Some(Value::Null) => 0.0,
        Some(Value::Bool(value)) => f64::from(u8::from(*value)),
        Some(Value::Number(value)) => value.as_f64().unwrap_or(f64::NAN),
        Some(value) => {
            let text = match value {
                Value::String(text) => text.trim().to_owned(),
                Value::Array(items) => array_string(items).trim().to_owned(),
                Value::Object(_) => return f64::NAN,
                _ => unreachable!(),
            };
            if text.is_empty() {
                return 0.0;
            }
            for (prefix, radix) in [
                ("0x", 16),
                ("0X", 16),
                ("0b", 2),
                ("0B", 2),
                ("0o", 8),
                ("0O", 8),
            ] {
                if let Some(digits) = text.strip_prefix(prefix) {
                    return u64::from_str_radix(digits, radix)
                        .map(|number| number as f64)
                        .unwrap_or(f64::NAN);
                }
            }
            text.parse::<f64>().unwrap_or(f64::NAN)
        }
    }
}

fn js_optional_string(value: Option<&Value>) -> Option<Option<String>> {
    Some(
        value
            .and_then(Value::as_str)
            .filter(|text| !text.trim().is_empty())
            .map(str::to_owned),
    )
}

fn js_truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(value) => *value,
        Value::Number(value) => value
            .as_f64()
            .is_some_and(|number| number != 0.0 && !number.is_nan()),
        Value::String(value) => !value.is_empty(),
        Value::Array(_) | Value::Object(_) => true,
    }
}

fn json_number(value: f64) -> Number {
    if value.fract() == 0.0 && value >= i64::MIN as f64 && value <= i64::MAX as f64 {
        return Number::from(value as i64);
    }
    Number::from_f64(value).unwrap()
}

pub fn normalize_preference_entry(value: &Value) -> Option<BackupPreferenceEntry> {
    let record = value.as_object()?;
    let key = record.get("key").and_then(Value::as_str)?.trim();
    if key.is_empty() {
        return None;
    }
    let value_type = record
        .get("type")
        .and_then(Value::as_str)
        .unwrap_or("string");
    let raw_value = record.get("value");
    let (value_type, value) = match value_type {
        "stringList" => (
            BackupPreferenceValueType::StringList,
            BackupPreferenceValue::StringList(
                raw_value
                    .and_then(Value::as_array)
                    .map(|items| items.iter().map(js_string).collect())
                    .unwrap_or_default(),
            ),
        ),
        "bool" => (
            BackupPreferenceValueType::Bool,
            BackupPreferenceValue::Bool(
                raw_value == Some(&Value::Bool(true))
                    || raw_value.is_some_and(|value| js_string(value) == "true"),
            ),
        ),
        "int" | "double" => {
            let number = js_number(raw_value);
            let number = if number.is_finite() { number } else { 0.0 };
            (
                if value_type == "int" {
                    BackupPreferenceValueType::Int
                } else {
                    BackupPreferenceValueType::Double
                },
                BackupPreferenceValue::Number(json_number(number)),
            )
        }
        _ => (
            BackupPreferenceValueType::String,
            BackupPreferenceValue::String(
                raw_value
                    .filter(|value| !value.is_null())
                    .map(js_string)
                    .unwrap_or_default(),
            ),
        ),
    };
    Some(BackupPreferenceEntry {
        key: key.to_owned(),
        value_type,
        value,
    })
}

pub fn normalize_lx_source(value: &Value, now_iso: &str) -> Option<BackupLxSource> {
    let record = value.as_object()?;
    let info = record.get("info")?.as_object()?;
    let id = record.get("id").and_then(Value::as_str)?.trim();
    let name = info.get("name").and_then(Value::as_str)?.trim();
    let raw_script = info.get("rawScript").and_then(Value::as_str)?;
    if id.is_empty() || name.is_empty() || raw_script.trim().is_empty() {
        return None;
    }
    Some(BackupLxSource {
        id: id.to_owned(),
        info: BackupLxScriptInfo {
            name: name.to_owned(),
            description: js_optional_string(info.get("description")),
            version: js_optional_string(info.get("version")),
            author: js_optional_string(info.get("author")),
            homepage: js_optional_string(info.get("homepage")),
            raw_script: raw_script.to_owned(),
        },
        added_at: record
            .get("addedAt")
            .and_then(Value::as_str)
            .unwrap_or(now_iso)
            .to_owned(),
        is_active: record.get("isActive").is_some_and(js_truthy),
        allow_show_update_alert: record
            .get("allowShowUpdateAlert")
            .and_then(Value::as_bool)
            .unwrap_or(true),
    })
}
