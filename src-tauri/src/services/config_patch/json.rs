use super::ResolvedOperation;
use crate::db::models::ConfigOperationKind;
use serde_json::{Map, Value};

fn parse_array_selector(segment: &str) -> Option<(&str, &str)> {
    let selector = segment.strip_prefix('@')?;
    let (field, value) = selector.split_once('=')?;
    if field.is_empty() || value.is_empty() {
        return None;
    }
    Some((field, value))
}

fn set_path(
    current: &mut Value,
    path: &[String],
    value: Value,
    operation_id: &str,
) -> Result<(), String> {
    let Some((segment, remaining)) = path.split_first() else {
        return Err(crate::tr!(
            "err.config_patch.operation_path_required",
            operation_id
        ));
    };

    if let Some((field, selector_value)) = parse_array_selector(segment) {
        let items = current
            .as_array_mut()
            .ok_or_else(|| crate::tr!("err.config_patch.path_conflict", operation_id))?;
        let index = match items.iter().position(|item| {
            item.as_object()
                .and_then(|object| object.get(field))
                .and_then(Value::as_str)
                == Some(selector_value)
        }) {
            Some(index) => index,
            None => {
                let mut entry = Map::new();
                entry.insert(field.to_string(), Value::String(selector_value.to_string()));
                items.push(Value::Object(entry));
                items.len() - 1
            }
        };

        if remaining.is_empty() {
            items[index] = value;
            return Ok(());
        }
        return set_path(&mut items[index], remaining, value, operation_id);
    }

    let object = current
        .as_object_mut()
        .ok_or_else(|| crate::tr!("err.config_patch.path_conflict", operation_id))?;
    if remaining.is_empty() {
        object.insert(segment.clone(), value);
        return Ok(());
    }

    if !object.contains_key(segment) {
        let placeholder = if parse_array_selector(&remaining[0]).is_some() {
            Value::Array(Vec::new())
        } else {
            Value::Object(Map::new())
        };
        object.insert(segment.clone(), placeholder);
    }

    let child = object
        .get_mut(segment)
        .ok_or_else(|| crate::tr!("err.config_patch.path_not_found", operation_id))?;
    set_path(child, remaining, value, operation_id)
}

fn set_value(root: &mut Value, operation: &ResolvedOperation, value: Value) -> Result<(), String> {
    set_path(root, &operation.path, value, &operation.id)
}

fn remove_path(current: &mut Value, path: &[String], operation_id: &str) -> Result<(), String> {
    let Some((segment, remaining)) = path.split_first() else {
        return Err(crate::tr!(
            "err.config_patch.operation_path_required",
            operation_id
        ));
    };

    if let Some((field, selector_value)) = parse_array_selector(segment) {
        let items = current
            .as_array_mut()
            .ok_or_else(|| crate::tr!("err.config_patch.path_conflict", operation_id))?;
        let Some(index) = items.iter().position(|item| {
            item.as_object()
                .and_then(|object| object.get(field))
                .and_then(Value::as_str)
                == Some(selector_value)
        }) else {
            return Ok(());
        };

        if remaining.is_empty() {
            items.remove(index);
            return Ok(());
        }

        remove_path(&mut items[index], remaining, operation_id)?;
        let should_prune = items[index]
            .as_object()
            .is_some_and(|object| object.is_empty() || (object.len() == 1 && object.contains_key(field)));
        if should_prune {
            items.remove(index);
        }
        return Ok(());
    }

    let object = current
        .as_object_mut()
        .ok_or_else(|| crate::tr!("err.config_patch.path_conflict", operation_id))?;
    if remaining.is_empty() {
        object.remove(segment);
        return Ok(());
    }
    let Some(child) = object.get_mut(segment) else {
        return Ok(());
    };
    remove_path(child, remaining, operation_id)?;
    let should_prune = child.as_object().is_some_and(Map::is_empty)
        || child.as_array().is_some_and(Vec::is_empty);
    if should_prune {
        object.remove(segment);
    }
    Ok(())
}

fn remove_value(root: &mut Value, operation: &ResolvedOperation) -> Result<(), String> {
    remove_path(root, &operation.path, &operation.id)
}

pub(super) fn patch(content: &str, operations: &[ResolvedOperation]) -> Result<String, String> {
    let mut root = if content.trim().is_empty() {
        Value::Object(Map::new())
    } else {
        serde_json::from_str(content)
            .map_err(|error| crate::tr!("err.config_patch.json_parse_failed", error))?
    };
    if !root.is_object() {
        return Err(crate::tr!("err.config_patch.json_root_must_be_object"));
    }

    for operation in operations {
        match operation.kind {
            ConfigOperationKind::Set => set_value(
                &mut root,
                operation,
                operation.value.clone().expect("resolved set value"),
            )?,
            ConfigOperationKind::Remove => remove_value(&mut root, operation)?,
        }
    }
    serde_json::to_string_pretty(&root).map_err(|error| error.to_string())
}
