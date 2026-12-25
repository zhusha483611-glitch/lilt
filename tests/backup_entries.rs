use lilt::backup::entries::{normalize_lx_source, normalize_preference_entry};
use lilt::model::backup::BackupPreferenceValue;
use serde_json::json;

#[test]
fn preference_values_keep_javascript_stringlist_boolean_and_number_coercions() {
    let list = normalize_preference_entry(&json!({
        "key": " tags ", "type": "stringList", "value": [null, true, 4, ["a", "b"], {"x":1}]
    }))
    .unwrap();
    assert_eq!(list.key, "tags");
    assert_eq!(
        list.value,
        BackupPreferenceValue::StringList(vec![
            "null".into(),
            "true".into(),
            "4".into(),
            "a,b".into(),
            "[object Object]".into(),
        ])
    );

    assert_eq!(
        normalize_preference_entry(&json!({"key":"flag", "type":"bool", "value":"true"}))
            .unwrap()
            .value,
        BackupPreferenceValue::Bool(true)
    );
    assert_eq!(
        normalize_preference_entry(&json!({"key":"flag", "type":"bool", "value":1}))
            .unwrap()
            .value,
        BackupPreferenceValue::Bool(false)
    );
    assert_eq!(
        normalize_preference_entry(&json!({"key":"count", "type":"int", "value":"0x10"}))
            .unwrap()
            .value,
        BackupPreferenceValue::Number(serde_json::Number::from(16))
    );
    assert_eq!(
        normalize_preference_entry(&json!({"key":"count", "type":"double", "value":"bad"}))
            .unwrap()
            .value,
        BackupPreferenceValue::Number(serde_json::Number::from(0))
    );

    let integer_float = normalize_preference_entry(&json!({
        "key":"labels", "type":"stringList", "value":[1.0]
    }))
    .unwrap();
    assert_eq!(
        integer_float.value,
        BackupPreferenceValue::StringList(vec!["1".into()])
    );

    let unknown_integer_float = normalize_preference_entry(&json!({
        "key":"custom", "type":"future", "value":1.0
    }))
    .unwrap();
    assert_eq!(
        unknown_integer_float.value,
        BackupPreferenceValue::String("1".into())
    );
}

#[test]
fn unknown_types_become_strings_and_blank_keys_are_dropped() {
    let entry = normalize_preference_entry(&json!({
        "key":" raw ", "type":"future", "value":{"x":1}
    }))
    .unwrap();
    assert_eq!(entry.key, "raw");
    assert_eq!(
        entry.value_type,
        lilt::model::backup::BackupPreferenceValueType::String
    );
    assert_eq!(
        entry.value,
        BackupPreferenceValue::String("[object Object]".into())
    );
    assert!(normalize_preference_entry(&json!({"key":"  ", "type":"bool"})).is_none());
    assert!(normalize_preference_entry(&json!("not an object")).is_none());
}

#[test]
fn lx_source_keeps_script_bytes_and_applies_existing_defaults_and_optional_fields() {
    let source = normalize_lx_source(
        &json!({
            "id":" source-1 ", "info": {
                "name":" My source ", "rawScript":"  module.exports = {};\n",
                "description":"  ", "version":"1.2", "author":null, "homepage":" https://x "
            },
            "isActive":"yes", "allowShowUpdateAlert":"false"
        }),
        "2026-12-24T00:00:00.000Z",
    )
    .unwrap();

    assert_eq!(source.id, "source-1");
    assert_eq!(source.info.name, "My source");
    assert_eq!(source.info.raw_script, "  module.exports = {};\n");
    assert_eq!(source.info.description, Some(None));
    assert_eq!(source.info.version, Some(Some("1.2".into())));
    assert_eq!(source.info.author, Some(None));
    assert_eq!(source.info.homepage, Some(Some(" https://x ".into())));
    assert_eq!(source.added_at, "2026-12-24T00:00:00.000Z");
    assert!(source.is_active);
    assert!(source.allow_show_update_alert);
}

#[test]
fn invalid_lx_source_shapes_and_blank_required_fields_are_rejected() {
    assert!(normalize_lx_source(&json!(null), "now").is_none());
    assert!(normalize_lx_source(&json!({"id":"1", "info":[]} ), "now").is_none());
    assert!(
        normalize_lx_source(
            &json!({"id":" ", "info":{"name":"x", "rawScript":"y"}}),
            "now"
        )
        .is_none()
    );
    assert!(
        normalize_lx_source(
            &json!({"id":"1", "info":{"name":"x", "rawScript":"  "}}),
            "now"
        )
        .is_none()
    );
}
