use super::ResolvedOperation;
use crate::db::models::ConfigOperationKind;
use edikt_core::{Document, Step, Value as EdiktValue};
use serde_json::Value;

pub(crate) fn convert(value: &Value) -> Result<EdiktValue, String> {
    match value {
        Value::Null => Ok(EdiktValue::Null),
        Value::Bool(value) => Ok(EdiktValue::Bool(*value)),
        Value::Number(value) => value
            .as_i64()
            .map(EdiktValue::Int)
            .or_else(|| value.as_f64().map(EdiktValue::Float))
            .ok_or_else(|| crate::tr!("err.patch.json_number_out_of_range")),
        Value::String(value) => Ok(EdiktValue::Str(value.clone())),
        Value::Array(values) => values
            .iter()
            .map(convert)
            .collect::<Result<Vec<_>, _>>()
            .map(EdiktValue::Array),
        Value::Object(values) => values
            .iter()
            .map(|(key, value)| Ok((key.clone(), convert(value)?)))
            .collect::<Result<Vec<_>, String>>()
            .map(EdiktValue::Object),
    }
}

pub(crate) fn steps(path: &[String]) -> Vec<Step> {
    path.iter().cloned().map(Step::Field).collect()
}

pub(crate) fn parse_object_doc(content: &str, label: &str) -> Result<edikt_jsonc::Jsonc, String> {
    let source = if content.trim().is_empty() {
        "{}"
    } else {
        content
    };
    let doc = edikt_jsonc::parse(source)
        .map_err(|error| crate::tr!("err.patch.json_parse_failed", label, error))?;
    if !matches!(doc.to_value(), EdiktValue::Object(_)) {
        return Err(crate::tr!("err.patch.json_object_required", label));
    }
    Ok(doc)
}

pub(super) fn patch(content: &str, operations: &[ResolvedOperation]) -> Result<String, String> {
    let source = if content.trim().is_empty() {
        "{}"
    } else {
        content
    };
    let mut document = edikt_jsonc::parse(source).map_err(|error| error.to_string())?;
    for operation in operations {
        match operation.kind {
            ConfigOperationKind::Set => document
                .set(
                    &steps(&operation.path),
                    &convert(operation.value.as_ref().expect("resolved set value"))?,
                )
                .map_err(|error| format!("operation `{}`: {}", operation.id, error))?,
            ConfigOperationKind::Remove => document
                .delete(&steps(&operation.path))
                .map_err(|error| format!("operation `{}`: {}", operation.id, error))?,
        }
    }
    Ok(document.to_source())
}

pub(super) fn equivalent(left: &str, right: &str) -> Result<bool, String> {
    let left = edikt_jsonc::parse(left).map_err(|error| error.to_string())?;
    let right = edikt_jsonc::parse(right).map_err(|error| error.to_string())?;
    Ok(left.to_value() == right.to_value())
}

pub(crate) fn mcp_contains(content: &str, servers_path: &[String], mcp_name: &str) -> bool {
    let Ok(doc) = edikt_jsonc::parse(content) else {
        return false;
    };
    matches!(
        doc.value_at(&steps(servers_path)),
        Some(EdiktValue::Object(entries)) if entries.iter().any(|(key, _)| key == mcp_name)
    )
}

pub(crate) fn mcp_sync(
    content: &str,
    servers_path: &[String],
    mcp_name: &str,
    mcp_config: Option<&Value>,
) -> Result<Option<String>, String> {
    let mut doc = parse_object_doc(content, "MCP")?;
    let mut full_path = servers_path.to_vec();
    full_path.push(mcp_name.to_string());
    let path_steps = steps(&full_path);

    if let Some(mcp_config) = mcp_config {
        let value = convert(mcp_config)?;
        doc.set(&path_steps, &value)
            .map_err(|error| error.to_string())?;
    } else if doc.value_at(&path_steps).is_some() {
        doc.delete(&path_steps).map_err(|error| error.to_string())?;
    } else {
        return Ok(None);
    }

    Ok(Some(doc.to_source()))
}
