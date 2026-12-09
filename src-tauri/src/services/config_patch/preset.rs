use super::jsonc;
use crate::db::models::ConfigFormat;
use edikt_core::{Document, Value as EdiktValue};
use serde_json::{Map, Value};
use toml_edit::{DocumentMut, Item, Table};

fn parse_json(content: &str, label: &str) -> Result<Value, String> {
    if content.trim().is_empty() {
        return Ok(Value::Object(Map::new()));
    }
    let value = serde_json::from_str::<Value>(content)
        .map_err(|error| crate::tr!("err.patch.json_parse_failed", label, error))?;
    value
        .is_object()
        .then_some(value)
        .ok_or_else(|| crate::tr!("err.patch.json_object_required", label))
}

fn merge_json(base: &mut Value, incoming: &Value) {
    let (Some(base), Some(incoming)) = (base.as_object_mut(), incoming.as_object()) else {
        return;
    };
    for (key, value) in incoming {
        match base.get_mut(key) {
            Some(current) if current.is_object() && value.is_object() => merge_json(current, value),
            Some(current) => *current = value.clone(),
            None => {
                base.insert(key.clone(), value.clone());
            }
        }
    }
}

fn remove_matching_json(base: &mut Value, owned: &Value) {
    let (Some(base), Some(owned)) = (base.as_object_mut(), owned.as_object()) else {
        return;
    };
    for (key, value) in owned {
        let remove = match base.get_mut(key) {
            Some(current) if current.is_object() && value.is_object() => {
                remove_matching_json(current, value);
                current.as_object().is_some_and(Map::is_empty)
            }
            Some(current) => current == value,
            None => false,
        };
        if remove {
            base.remove(key);
        }
    }
}

fn parse_toml(content: &str, label: &str) -> Result<DocumentMut, String> {
    if content.trim().is_empty() {
        Ok(DocumentMut::new())
    } else {
        content
            .parse::<DocumentMut>()
            .map_err(|error| crate::tr!("err.patch.toml_parse_failed", label, error))
    }
}

fn merge_toml(base: &mut Table, incoming: &Table) {
    for (key, value) in incoming.iter() {
        match (base.get_mut(key), value.as_table()) {
            (Some(current), Some(incoming_table)) if current.is_table() => {
                merge_toml(
                    current.as_table_mut().expect("checked TOML table"),
                    incoming_table,
                );
            }
            _ => {
                base.insert(key, value.clone());
            }
        }
    }
}

fn remove_matching_toml(base: &mut Table, owned: &Table) {
    for (key, value) in owned.iter() {
        let remove = match (base.get_mut(key), value.as_table()) {
            (Some(current), Some(owned_table)) if current.is_table() => {
                let current = current.as_table_mut().expect("checked TOML table");
                remove_matching_toml(current, owned_table);
                current.is_empty()
            }
            (Some(current), None) => items_equal(current, value),
            _ => false,
        };
        if remove {
            base.remove(key);
        }
    }
}

fn items_equal(left: &Item, right: &Item) -> bool {
    fn semantic_value(item: &Item) -> Option<::toml::Value> {
        let mut document = DocumentMut::new();
        document.insert("value", item.clone());
        ::toml::from_str::<::toml::Value>(&document.to_string())
            .ok()?
            .get("value")
            .cloned()
    }

    semantic_value(left)
        .zip(semantic_value(right))
        .is_some_and(|(left, right)| left == right)
}

fn apply_jsonc_object(
    doc: &mut edikt_jsonc::Jsonc,
    prefix: &[String],
    entries: &[(String, EdiktValue)],
) -> Result<(), String> {
    for (key, value) in entries {
        let mut path = prefix.to_vec();
        path.push(key.clone());
        let path_steps = jsonc::steps(&path);
        match value {
            EdiktValue::Object(sub_entries)
                if matches!(doc.value_at(&path_steps), Some(EdiktValue::Object(_))) =>
            {
                apply_jsonc_object(doc, &path, sub_entries)?;
            }
            _ => {
                doc.set(&path_steps, value)
                    .map_err(|error| error.to_string())?;
            }
        }
    }
    Ok(())
}

fn remove_jsonc_object(
    doc: &mut edikt_jsonc::Jsonc,
    prefix: &[String],
    entries: &[(String, EdiktValue)],
) -> Result<(), String> {
    for (key, value) in entries {
        let mut path = prefix.to_vec();
        path.push(key.clone());
        let path_steps = jsonc::steps(&path);
        match (doc.value_at(&path_steps), value) {
            (Some(EdiktValue::Object(cur_entries)), EdiktValue::Object(sub_entries)) => {
                if sub_entries.is_empty() && cur_entries.is_empty() {
                    doc.delete(&path_steps).map_err(|error| error.to_string())?;
                } else if !sub_entries.is_empty() {
                    remove_jsonc_object(doc, &path, sub_entries)?;
                    if matches!(
                        doc.value_at(&path_steps),
                        Some(EdiktValue::Object(ref remaining)) if remaining.is_empty()
                    ) {
                        doc.delete(&path_steps).map_err(|error| error.to_string())?;
                    }
                }
            }
            (Some(current), expected) if current.value_eq(expected) => {
                doc.delete(&path_steps).map_err(|error| error.to_string())?;
            }
            _ => {}
        }
    }
    Ok(())
}

pub(super) fn apply(
    format: ConfigFormat,
    content: &str,
    preset_content: &str,
) -> Result<String, String> {
    match format {
        ConfigFormat::Json => {
            let mut current = parse_json(content, &crate::tr!("patch.label.target"))?;
            let preset = parse_json(preset_content, &crate::tr!("patch.label.preset"))?;
            merge_json(&mut current, &preset);
            serde_json::to_string_pretty(&current).map_err(|error| error.to_string())
        }
        ConfigFormat::Jsonc => {
            let mut current = jsonc::parse_object_doc(content, &crate::tr!("patch.label.target"))?;
            let preset =
                jsonc::parse_object_doc(preset_content, &crate::tr!("patch.label.preset"))?;
            if let EdiktValue::Object(entries) = preset.to_value() {
                apply_jsonc_object(&mut current, &[], &entries)?;
            }
            Ok(current.to_source())
        }
        ConfigFormat::Yaml => {
            let mut current =
                super::yaml::parse_object(content, &crate::tr!("patch.label.target"))?;
            let preset =
                super::yaml::parse_object(preset_content, &crate::tr!("patch.label.preset"))?;
            merge_json(&mut current, &preset);
            super::yaml::to_string(&current)
        }
        ConfigFormat::Toml => {
            let mut current = parse_toml(content, &crate::tr!("patch.label.target"))?;
            let preset = parse_toml(preset_content, &crate::tr!("patch.label.preset"))?;
            merge_toml(current.as_table_mut(), preset.as_table());
            Ok(current.to_string())
        }
        ConfigFormat::Env | ConfigFormat::CordisYaml => {
            Err(crate::tr!("err.patch.preset_format_unsupported"))
        }
    }
}

pub(super) fn remove(
    format: ConfigFormat,
    content: &str,
    preset_content: &str,
) -> Result<String, String> {
    if preset_content.trim().is_empty() || content.trim().is_empty() {
        return Ok(content.to_string());
    }
    match format {
        ConfigFormat::Json => {
            let mut current = parse_json(content, &crate::tr!("patch.label.target"))?;
            let preset = parse_json(preset_content, &crate::tr!("patch.label.preset"))?;
            remove_matching_json(&mut current, &preset);
            serde_json::to_string_pretty(&current).map_err(|error| error.to_string())
        }
        ConfigFormat::Jsonc => {
            let mut current = jsonc::parse_object_doc(content, &crate::tr!("patch.label.target"))?;
            let preset =
                jsonc::parse_object_doc(preset_content, &crate::tr!("patch.label.preset"))?;
            if let EdiktValue::Object(entries) = preset.to_value() {
                remove_jsonc_object(&mut current, &[], &entries)?;
            }
            Ok(current.to_source())
        }
        ConfigFormat::Yaml => {
            let mut current =
                super::yaml::parse_object(content, &crate::tr!("patch.label.target"))?;
            let preset =
                super::yaml::parse_object(preset_content, &crate::tr!("patch.label.preset"))?;
            remove_matching_json(&mut current, &preset);
            super::yaml::to_string(&current)
        }
        ConfigFormat::Toml => {
            let mut current = parse_toml(content, &crate::tr!("patch.label.target"))?;
            let preset = parse_toml(preset_content, &crate::tr!("patch.label.preset"))?;
            remove_matching_toml(current.as_table_mut(), preset.as_table());
            Ok(current.to_string())
        }
        ConfigFormat::Env | ConfigFormat::CordisYaml => {
            Err(crate::tr!("err.patch.preset_format_unsupported"))
        }
    }
}
