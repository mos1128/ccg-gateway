use serde_json::Value;

use crate::db::models::Protocol;

use super::engine::{RedactionEngine, RedactionMap, UnmaskResolver};

/// 按协议遍历请求 JSON 的业务内容字段做脱敏，跳过思考块签名等上游私有校验字段。
/// 若历史思考块正文命中敏感规则，直接整块移除（绝不原地修改以免破坏签名）。
pub fn mask_request_json(
    protocol: Protocol,
    body: &mut Value,
    engine: &RedactionEngine,
    map: &mut RedactionMap,
) -> bool {
    match protocol {
        Protocol::AnthropicMessages => mask_anthropic_request(body, engine, map),
        Protocol::OpenaiChat => mask_openai_chat_request(body, engine, map),
        Protocol::OpenaiResponses => mask_openai_responses_request(body, engine, map),
        Protocol::GeminiGenerateContent => mask_gemini_request(body, engine, map),
    }
}

/// 按协议遍历非流式响应 JSON 的业务内容字段做还原。
pub fn unmask_response_json(
    protocol: Protocol,
    body: &mut Value,
    resolver: &UnmaskResolver,
) -> bool {
    match protocol {
        Protocol::AnthropicMessages => unmask_anthropic_response(body, resolver),
        Protocol::OpenaiChat => unmask_openai_chat_response(body, resolver),
        Protocol::OpenaiResponses => unmask_openai_responses_response(body, resolver),
        Protocol::GeminiGenerateContent => unmask_gemini_response(body, resolver),
    }
}

/// 供 OpenAI Responses 流式 `response.output_item.done` 单项还原使用。
pub fn unmask_responses_output_item(item: &mut Value, resolver: &UnmaskResolver) -> bool {
    unmask_responses_item(item, resolver)
}

fn mask_string_value(value: &mut Value, engine: &RedactionEngine, map: &mut RedactionMap) -> bool {
    let Some(s) = value.as_str() else {
        return false;
    };
    let masked = engine.mask_text(s, map, None);
    if let std::borrow::Cow::Owned(new_str) = masked {
        *value = Value::String(new_str);
        return true;
    }
    false
}

fn unmask_string_value(value: &mut Value, resolver: &UnmaskResolver) -> bool {
    let Some(s) = value.as_str() else {
        return false;
    };
    let (replaced, changed) = resolver.replace_complete(s, false);
    if changed {
        *value = Value::String(replaced);
    }
    changed
}

fn mask_json_recursive(
    value: &mut Value,
    engine: &RedactionEngine,
    map: &mut RedactionMap,
) -> bool {
    match value {
        Value::String(_) => mask_string_value(value, engine, map),
        Value::Array(items) => {
            let mut changed = false;
            for item in items {
                changed |= mask_json_recursive(item, engine, map);
            }
            changed
        }
        Value::Object(obj) => {
            let mut changed = false;
            for (_, v) in obj.iter_mut() {
                changed |= mask_json_recursive(v, engine, map);
            }
            changed
        }
        _ => false,
    }
}

fn unmask_json_recursive(value: &mut Value, resolver: &UnmaskResolver) -> bool {
    match value {
        Value::String(_) => unmask_string_value(value, resolver),
        Value::Array(items) => {
            let mut changed = false;
            for item in items {
                changed |= unmask_json_recursive(item, resolver);
            }
            changed
        }
        Value::Object(obj) => {
            let mut changed = false;
            for (_, v) in obj.iter_mut() {
                changed |= unmask_json_recursive(v, resolver);
            }
            changed
        }
        _ => false,
    }
}

/// 脱敏 JSON 字符串形式的工具参数（优先解析 JSON 递归处理，失败则按 JSON 转义文本处理）。
fn mask_json_arguments_string(
    value: &mut Value,
    engine: &RedactionEngine,
    map: &mut RedactionMap,
) -> bool {
    let Some(raw) = value.as_str() else {
        return false;
    };
    if let Ok(mut parsed) = serde_json::from_str::<Value>(raw) {
        if mask_json_recursive(&mut parsed, engine, map) {
            if let Ok(serialized) = serde_json::to_string(&parsed) {
                *value = Value::String(serialized);
                return true;
            }
        }
        return false;
    }
    mask_string_value(value, engine, map)
}

/// 还原 JSON 字符串形式的工具参数（优先解析 JSON 递归处理，失败则按 JSON 内部转义还原）。
pub fn unmask_json_arguments_string(value: &mut Value, resolver: &UnmaskResolver) -> bool {
    let Some(raw) = value.as_str() else {
        return false;
    };
    if let Ok(mut parsed) = serde_json::from_str::<Value>(raw) {
        if unmask_json_recursive(&mut parsed, resolver) {
            if let Ok(serialized) = serde_json::to_string(&parsed) {
                *value = Value::String(serialized);
                return true;
            }
        }
        return false;
    }
    let (replaced, changed) = resolver.replace_complete(raw, true);
    if changed {
        *value = Value::String(replaced);
    }
    changed
}

// ==================== Anthropic Messages ====================

fn mask_anthropic_request(
    body: &mut Value,
    engine: &RedactionEngine,
    map: &mut RedactionMap,
) -> bool {
    let mut changed = false;

    if let Some(system) = body.get_mut("system") {
        changed |= mask_anthropic_content(system, engine, map);
    }
    if let Some(messages) = body.get_mut("messages").and_then(Value::as_array_mut) {
        for msg in messages {
            if let Some(content) = msg.get_mut("content") {
                changed |= mask_anthropic_content(content, engine, map);
            }
        }
    }
    changed
}

fn mask_anthropic_content(
    content: &mut Value,
    engine: &RedactionEngine,
    map: &mut RedactionMap,
) -> bool {
    if content.is_string() {
        return mask_string_value(content, engine, map);
    }
    let Some(blocks) = content.as_array_mut() else {
        return false;
    };
    let mut changed = false;
    let mut kept = Vec::with_capacity(blocks.len());
    for mut block in blocks.drain(..) {
        let block_type = block.get("type").and_then(Value::as_str).unwrap_or("");
        match block_type {
            "thinking" | "redacted_thinking" => {
                let text = block.get("thinking").and_then(Value::as_str).unwrap_or("");
                if engine.contains_secret(text) {
                    changed = true;
                    continue;
                }
            }
            "text" => {
                if let Some(text) = block.get_mut("text") {
                    changed |= mask_string_value(text, engine, map);
                }
            }
            "tool_use" => {
                if let Some(input) = block.get_mut("input") {
                    changed |= mask_json_recursive(input, engine, map);
                }
            }
            "tool_result" => {
                if let Some(inner) = block.get_mut("content") {
                    changed |= mask_anthropic_content(inner, engine, map);
                }
            }
            _ => {}
        }
        kept.push(block);
    }
    *blocks = kept;
    changed
}

fn unmask_anthropic_response(body: &mut Value, resolver: &UnmaskResolver) -> bool {
    let Some(blocks) = body.get_mut("content").and_then(Value::as_array_mut) else {
        return false;
    };
    let mut changed = false;
    for block in blocks {
        match block.get("type").and_then(Value::as_str).unwrap_or("") {
            "text" => {
                if let Some(text) = block.get_mut("text") {
                    changed |= unmask_string_value(text, resolver);
                }
            }
            "tool_use" => {
                if let Some(input) = block.get_mut("input") {
                    changed |= unmask_json_recursive(input, resolver);
                }
            }
            _ => {}
        }
    }
    changed
}

// ==================== OpenAI Chat Completions ====================

fn mask_openai_chat_request(
    body: &mut Value,
    engine: &RedactionEngine,
    map: &mut RedactionMap,
) -> bool {
    let Some(messages) = body.get_mut("messages").and_then(Value::as_array_mut) else {
        return false;
    };
    let mut changed = false;
    for msg in messages {
        if let Some(content) = msg.get_mut("content") {
            changed |= mask_openai_content_parts(content, engine, map);
        }
        if let Some(tool_calls) = msg.get_mut("tool_calls").and_then(Value::as_array_mut) {
            for tc in tool_calls {
                if let Some(args) = tc.get_mut("function").and_then(|f| f.get_mut("arguments")) {
                    changed |= mask_json_arguments_string(args, engine, map);
                }
            }
        }
        if let Some(args) = msg
            .get_mut("function_call")
            .and_then(|f| f.get_mut("arguments"))
        {
            changed |= mask_json_arguments_string(args, engine, map);
        }
        if let Some(obj) = msg.as_object_mut() {
            for key in ["reasoning_content", "reasoning"] {
                let has_secret = obj
                    .get(key)
                    .and_then(Value::as_str)
                    .is_some_and(|text| engine.contains_secret(text));
                if has_secret {
                    obj.remove(key);
                    changed = true;
                }
            }
        }
    }
    changed
}

fn mask_openai_content_parts(
    content: &mut Value,
    engine: &RedactionEngine,
    map: &mut RedactionMap,
) -> bool {
    if content.is_string() {
        return mask_string_value(content, engine, map);
    }
    let Some(parts) = content.as_array_mut() else {
        return false;
    };
    let mut changed = false;
    for part in parts {
        let part_type = part.get("type").and_then(Value::as_str).unwrap_or("");
        if matches!(part_type, "text" | "input_text" | "output_text" | "") {
            if let Some(text) = part.get_mut("text") {
                changed |= mask_string_value(text, engine, map);
            }
        }
    }
    changed
}

fn unmask_openai_chat_response(body: &mut Value, resolver: &UnmaskResolver) -> bool {
    let Some(choices) = body.get_mut("choices").and_then(Value::as_array_mut) else {
        return false;
    };
    let mut changed = false;
    for choice in choices {
        if let Some(msg) = choice.get_mut("message") {
            if let Some(content) = msg.get_mut("content") {
                changed |= unmask_string_value(content, resolver);
            }
            if let Some(tool_calls) = msg.get_mut("tool_calls").and_then(Value::as_array_mut) {
                for tc in tool_calls {
                    if let Some(args) =
                        tc.get_mut("function").and_then(|f| f.get_mut("arguments"))
                    {
                        changed |= unmask_json_arguments_string(args, resolver);
                    }
                }
            }
            if let Some(args) = msg
                .get_mut("function_call")
                .and_then(|f| f.get_mut("arguments"))
            {
                changed |= unmask_json_arguments_string(args, resolver);
            }
        }
    }
    changed
}

// ==================== OpenAI Responses ====================

fn mask_openai_responses_request(
    body: &mut Value,
    engine: &RedactionEngine,
    map: &mut RedactionMap,
) -> bool {
    let mut changed = false;
    if let Some(instructions) = body.get_mut("instructions") {
        changed |= mask_string_value(instructions, engine, map);
    }
    if let Some(input) = body.get_mut("input") {
        if input.is_string() {
            changed |= mask_string_value(input, engine, map);
        } else if let Some(items) = input.as_array_mut() {
            let mut kept = Vec::with_capacity(items.len());
            for mut item in items.drain(..) {
                let item_type = item.get("type").and_then(Value::as_str).unwrap_or("");
                if item_type == "reasoning" {
                    if responses_reasoning_contains_secret(&item, engine) {
                        changed = true;
                        continue;
                    }
                    kept.push(item);
                    continue;
                }
                match item_type {
                    "message" | "" => {
                        if let Some(content) = item.get_mut("content") {
                            changed |= mask_openai_content_parts(content, engine, map);
                        }
                    }
                    "function_call" => {
                        if let Some(args) = item.get_mut("arguments") {
                            changed |= mask_json_arguments_string(args, engine, map);
                        }
                    }
                    "custom_tool_call" => {
                        if let Some(input_val) = item.get_mut("input") {
                            changed |= mask_string_value(input_val, engine, map);
                        }
                    }
                    "function_call_output" | "custom_tool_call_output" => {
                        if let Some(output) = item.get_mut("output") {
                            changed |= mask_openai_content_parts(output, engine, map);
                        }
                    }
                    _ => {}
                }
                kept.push(item);
            }
            *items = kept;
        }
    }
    changed
}

fn responses_reasoning_contains_secret(item: &Value, engine: &RedactionEngine) -> bool {
    for field in ["summary", "content"] {
        if let Some(arr) = item.get(field).and_then(Value::as_array) {
            for part in arr {
                if let Some(text) = part.get("text").and_then(Value::as_str) {
                    if engine.contains_secret(text) {
                        return true;
                    }
                }
            }
        }
    }
    false
}

fn unmask_openai_responses_response(body: &mut Value, resolver: &UnmaskResolver) -> bool {
    let Some(output) = body.get_mut("output").and_then(Value::as_array_mut) else {
        return false;
    };
    let mut changed = false;
    for item in output {
        changed |= unmask_responses_item(item, resolver);
    }
    changed
}

fn unmask_responses_item(item: &mut Value, resolver: &UnmaskResolver) -> bool {
    let item_type = item.get("type").and_then(Value::as_str).unwrap_or("");
    let mut changed = false;
    match item_type {
        "message" => {
            if let Some(content) = item.get_mut("content") {
                if content.is_string() {
                    changed |= unmask_string_value(content, resolver);
                } else if let Some(parts) = content.as_array_mut() {
                    for part in parts {
                        let pt = part.get("type").and_then(Value::as_str).unwrap_or("");
                        if matches!(pt, "output_text" | "text" | "input_text") {
                            if let Some(text) = part.get_mut("text") {
                                changed |= unmask_string_value(text, resolver);
                            }
                        }
                    }
                }
            }
        }
        "function_call" => {
            if let Some(args) = item.get_mut("arguments") {
                changed |= unmask_json_arguments_string(args, resolver);
            }
        }
        "custom_tool_call" => {
            if let Some(input_val) = item.get_mut("input") {
                changed |= unmask_string_value(input_val, resolver);
            }
        }
        "function_call_output" | "custom_tool_call_output" => {
            if let Some(output) = item.get_mut("output") {
                if output.is_string() {
                    changed |= unmask_string_value(output, resolver);
                } else if let Some(parts) = output.as_array_mut() {
                    for part in parts {
                        let pt = part.get("type").and_then(Value::as_str).unwrap_or("");
                        if matches!(pt, "text" | "input_text" | "output_text" | "") {
                            if let Some(text) = part.get_mut("text") {
                                changed |= unmask_string_value(text, resolver);
                            }
                        }
                    }
                }
            }
        }
        _ => {}
    }
    changed
}

// ==================== Gemini GenerateContent ====================

fn mask_gemini_request(
    body: &mut Value,
    engine: &RedactionEngine,
    map: &mut RedactionMap,
) -> bool {
    let mut changed = false;
    if let Some(parts) = body
        .get_mut("systemInstruction")
        .and_then(|s| s.get_mut("parts"))
        .and_then(Value::as_array_mut)
    {
        for part in parts {
            if let Some(text) = part.get_mut("text") {
                changed |= mask_string_value(text, engine, map);
            }
        }
    }
    if let Some(contents) = body.get_mut("contents").and_then(Value::as_array_mut) {
        for content in contents {
            let Some(parts) = content.get_mut("parts").and_then(Value::as_array_mut) else {
                continue;
            };
            let mut kept = Vec::with_capacity(parts.len());
            for mut part in parts.drain(..) {
                if part.get("thought").and_then(Value::as_bool) == Some(true) {
                    let has_secret = part
                        .get("text")
                        .and_then(Value::as_str)
                        .is_some_and(|t| engine.contains_secret(t));
                    if has_secret {
                        changed = true;
                        continue;
                    }
                    kept.push(part);
                    continue;
                }
                if let Some(text) = part.get_mut("text") {
                    changed |= mask_string_value(text, engine, map);
                }
                if let Some(args) = part
                    .get_mut("functionCall")
                    .and_then(|f| f.get_mut("args"))
                {
                    changed |= mask_json_recursive(args, engine, map);
                }
                if let Some(resp) = part
                    .get_mut("functionResponse")
                    .and_then(|f| f.get_mut("response"))
                {
                    changed |= mask_json_recursive(resp, engine, map);
                }
                kept.push(part);
            }
            *parts = kept;
        }
    }
    changed
}

fn unmask_gemini_response(body: &mut Value, resolver: &UnmaskResolver) -> bool {
    match body {
        Value::Array(items) => {
            let mut changed = false;
            for item in items {
                changed |= unmask_gemini_object(item, resolver);
            }
            changed
        }
        _ => unmask_gemini_object(body, resolver),
    }
}

fn unmask_gemini_object(body: &mut Value, resolver: &UnmaskResolver) -> bool {
    let Some(candidates) = body.get_mut("candidates").and_then(Value::as_array_mut) else {
        return false;
    };
    let mut changed = false;
    for candidate in candidates {
        let Some(parts) = candidate
            .get_mut("content")
            .and_then(|c| c.get_mut("parts"))
            .and_then(Value::as_array_mut)
        else {
            continue;
        };
        for part in parts {
            if part.get("thought").and_then(Value::as_bool) == Some(true) {
                continue;
            }
            if let Some(text) = part.get_mut("text") {
                changed |= unmask_string_value(text, resolver);
            }
            if let Some(args) = part
                .get_mut("functionCall")
                .and_then(|f| f.get_mut("args"))
            {
                changed |= unmask_json_recursive(args, resolver);
            }
        }
    }
    changed
}
