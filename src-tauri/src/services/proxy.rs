use axum::http::{HeaderMap, HeaderValue};
use regex::Regex;
use serde_json::Value;
use std::collections::HashMap;
use std::time::Duration;

use crate::db::models::{Protocol, Provider, ProviderModelMap};
use crate::services::routing::{parse_gateway_token, ProviderWithMaps, DEFAULT_PROFILE};

pub struct CapturedHeaders {
    pub headers: Vec<(String, String)>,
}

static CAPTURED_HEADERS: std::sync::OnceLock<
    std::sync::RwLock<HashMap<(String, Protocol), CapturedHeaders>>,
> = std::sync::OnceLock::new();

fn extract_safe_headers(headers: &HeaderMap) -> Vec<(String, String)> {
    let mut safe = Vec::new();
    let skip_keys = [
        "host",
        "content-length",
        "content-type",
        "content-encoding",
        "accept",
        "accept-encoding",
        "authorization",
        "x-api-key",
        "x-goog-api-key",
        "connection",
        "keep-alive",
    ];
    for (k, v) in headers.iter() {
        if !skip_keys.iter().any(|h| k.as_str().eq_ignore_ascii_case(h)) {
            if let Ok(val_str) = v.to_str() {
                safe.push((k.as_str().to_owned(), val_str.to_string()));
            }
        }
    }
    safe
}

pub fn get_captured_headers(agent_id: &str, protocol: Protocol) -> Vec<(String, String)> {
    CAPTURED_HEADERS
        .get_or_init(|| std::sync::RwLock::new(HashMap::new()))
        .read()
        .ok()
        .and_then(|headers| {
            headers
                .get(&(agent_id.to_string(), protocol))
                .map(|captured| captured.headers.clone())
        })
        .unwrap_or_default()
}

pub fn update_captured_headers(agent_id: &str, protocol: Protocol, headers: &HeaderMap) {
    if let Ok(mut captured) = CAPTURED_HEADERS
        .get_or_init(|| std::sync::RwLock::new(HashMap::new()))
        .write()
    {
        captured.insert(
            (agent_id.to_string(), protocol),
            CapturedHeaders {
                headers: extract_safe_headers(headers),
            },
        );
    }
}

/// Wildcard pattern matching: * matches any characters, ? matches single character
pub fn wildcard_match(pattern: &str, value: &str) -> bool {
    let pattern_chars: Vec<char> = pattern.chars().collect();
    let value_chars: Vec<char> = value.chars().collect();

    let mut p_idx = 0usize;
    let mut v_idx = 0usize;
    let mut star_idx: Option<usize> = None;
    let mut match_idx = 0usize;

    while v_idx < value_chars.len() {
        if p_idx < pattern_chars.len()
            && (pattern_chars[p_idx] == value_chars[v_idx] || pattern_chars[p_idx] == '?')
        {
            p_idx += 1;
            v_idx += 1;
        } else if p_idx < pattern_chars.len() && pattern_chars[p_idx] == '*' {
            star_idx = Some(p_idx);
            match_idx = v_idx;
            p_idx += 1;
        } else if let Some(si) = star_idx {
            p_idx = si + 1;
            match_idx += 1;
            v_idx = match_idx;
        } else {
            return false;
        }
    }

    while p_idx < pattern_chars.len() && pattern_chars[p_idx] == '*' {
        p_idx += 1;
    }

    p_idx == pattern_chars.len()
}

/// Extract model name from request body (Claude/Codex)
pub fn extract_model_from_body(body: &[u8]) -> Option<String> {
    let json = serde_json::from_slice::<Value>(body).ok()?;
    json.get("model")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
}

/// Extract model name from URL path (Gemini)
pub fn extract_model_from_path(path: &str) -> Option<String> {
    static RE: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
    let re = RE.get_or_init(|| Regex::new(r"/models/([^/:]+)").unwrap());
    let caps = re.captures(path)?;
    caps.get(1).map(|m| m.as_str().to_string())
}

/// Token usage tracking
#[derive(Debug, Default, Clone)]
pub struct TokenUsage {
    pub input_tokens: i64,
    pub cache_read_input_tokens: i64,
    /// 总缓存写入 token（含 5m 与 1h），保持总 token 与命中率口径兼容。
    pub cache_creation_input_tokens: i64,
    /// Anthropic 1 小时 TTL 缓存写入子集（计价为输入 2×，默认 5m 为 1.25×）。
    pub cache_creation_1h_input_tokens: i64,
    pub output_tokens: i64,
    openai_raw_prompt_tokens: i64,
    gemini_prompt_tokens: i64,
    gemini_tool_use_prompt_tokens: i64,
    gemini_candidates_token_count: i64,
    gemini_thoughts_token_count: i64,
}

fn bearer_token(value: &str) -> &str {
    let value = value.trim();
    if let Some((scheme, token)) = value.split_once(' ') {
        if scheme.eq_ignore_ascii_case("bearer") {
            return token.trim();
        }
    }
    value
}

/// Detect agent ID (optional) and provider profile from the gateway token sent by the CLI.
pub fn detect_gateway_identity(headers: &HeaderMap) -> (Option<String>, String) {
    let header_names = ["authorization", "x-goog-api-key", "x-api-key"];

    for name in header_names {
        if let Some(value) = headers.get(name).and_then(|v| v.to_str().ok()) {
            if let Some(identity) = parse_gateway_token(bearer_token(value)) {
                return identity;
            }
        }
    }

    (None, DEFAULT_PROFILE.to_string())
}

/// Detect provider profile from the gateway token sent by the CLI.
pub fn detect_gateway_profile(headers: &HeaderMap) -> String {
    detect_gateway_identity(headers).1
}

/// Normalize auth headers for Anthropic-protocol clients that send `x-api-key`.
///
/// Anthropic's SDK authenticates with `x-api-key`, but this gateway routes
/// profile and upstream auth via `Authorization: Bearer`. To keep a single auth
/// source before forwarding:
/// - only `x-api-key`, no `Authorization`: promote `x-api-key` to `Authorization`.
/// - both present: drop `x-api-key`.
/// - neither: leave as-is; `set_auth_header` will add `Authorization` later.
///
/// Called after protocol detection so it only affects Anthropic requests.
pub fn normalize_anthropic_auth_headers(headers: &mut HeaderMap, protocol: Protocol) {
    if !matches!(protocol, Protocol::AnthropicMessages) {
        return;
    }
    let has_authorization = headers.contains_key("authorization");
    let Some(api_key) = headers.remove("x-api-key") else {
        return;
    };
    if !has_authorization {
        if let Ok(value) = reqwest::header::HeaderValue::from_str(&format!(
            "Bearer {}",
            api_key.to_str().unwrap_or_default()
        )) {
            headers.insert(reqwest::header::AUTHORIZATION, value);
        }
    }
}

/// Check if request is streaming based on body content
pub fn is_streaming(body: &[u8], path: &str, protocol: Protocol) -> bool {
    match protocol {
        Protocol::GeminiGenerateContent => path.contains("streamGenerateContent"),
        Protocol::AnthropicMessages | Protocol::OpenaiChat | Protocol::OpenaiResponses => {
            serde_json::from_slice::<Value>(body)
                .ok()
                .and_then(|json| json.get("stream").and_then(Value::as_bool))
                .unwrap_or(false)
        }
    }
}

/// Model mapping result
pub struct ModelMappingResult {
    pub body: Vec<u8>,
    pub path: String,
    pub source_model: Option<String>,
    pub target_model: Option<String>,
}

/// Apply model mapping for body-based APIs (Claude, Codex)
pub fn apply_body_model_mapping(
    provider: &ProviderWithMaps,
    body: &[u8],
    path: &str,
) -> ModelMappingResult {
    let Some(model) = extract_model_from_body(body) else {
        return ModelMappingResult {
            body: body.to_vec(),
            path: path.to_string(),
            source_model: None,
            target_model: None,
        };
    };

    if provider.model_maps.is_empty() {
        return ModelMappingResult {
            body: body.to_vec(),
            path: path.to_string(),
            source_model: Some(model),
            target_model: None,
        };
    }

    // Find matching model map (supports wildcard: * matches any, ? matches single char)
    for map in &provider.model_maps {
        if wildcard_match(&map.source_model, &model) {
            // Only clone and modify body when a mapping is found
            let mapped_body = if let Ok(mut json) = serde_json::from_slice::<Value>(body) {
                if let Some(obj) = json.as_object_mut() {
                    obj.insert("model".to_string(), Value::String(map.target_model.clone()));
                }
                serde_json::to_vec(&json).unwrap_or_else(|_| body.to_vec())
            } else {
                body.to_vec()
            };

            return ModelMappingResult {
                body: mapped_body,
                path: path.to_string(),
                source_model: Some(model),
                target_model: Some(map.target_model.clone()),
            };
        }
    }

    // No mapping matched
    ModelMappingResult {
        body: body.to_vec(),
        path: path.to_string(),
        source_model: Some(model),
        target_model: None,
    }
}

/// Apply model mapping for URL-based APIs (Gemini)
pub fn apply_url_model_mapping(
    _provider: &ProviderWithMaps,
    path: &str,
    model_maps: &[ProviderModelMap],
) -> ModelMappingResult {
    let mut result = ModelMappingResult {
        body: vec![],
        path: path.to_string(),
        source_model: None,
        target_model: None,
    };

    let Some(source_model) = extract_model_from_path(path) else {
        return result;
    };

    // Always record the source model
    result.source_model = Some(source_model.clone());

    if model_maps.is_empty() {
        return result;
    }

    // Find matching model map (supports wildcard: * matches any, ? matches single char)
    for map in model_maps {
        if wildcard_match(&map.source_model, &source_model) {
            result.target_model = Some(map.target_model.clone());

            // Replace model in path
            result.path = path.replace(
                &format!("/models/{}", source_model),
                &format!("/models/{}", map.target_model),
            );

            break;
        }
    }

    result
}

/// Parse token usage from response data
pub fn parse_token_usage(data: &[u8], protocol: Protocol, usage: &mut TokenUsage) {
    let Ok(json) = serde_json::from_slice::<Value>(data) else {
        return;
    };

    match protocol {
        Protocol::AnthropicMessages => {
            // Claude format: message.usage or usage at root
            if let Some(msg_usage) = json.get("message").and_then(|m| m.get("usage")) {
                apply_claude_usage(msg_usage, usage);
            } else if let Some(root_usage) = json.get("usage") {
                apply_claude_usage(root_usage, usage);
            }
        }
        Protocol::OpenaiChat | Protocol::OpenaiResponses => {
            // Codex format: response.usage in response.completed event
            // Or usage at root for non-streaming
            if let Some(response) = json.get("response") {
                if let Some(resp_usage) = response.get("usage") {
                    apply_openai_usage(resp_usage, usage);
                }
            } else if let Some(root_usage) = json.get("usage") {
                apply_openai_usage(root_usage, usage);
            }
        }
        Protocol::GeminiGenerateContent => {
            // Gemini format: usageMetadata (object or streaming JSON array)
            if let Some(items) = json.as_array() {
                for item in items {
                    if let Some(metadata) = item.get("usageMetadata") {
                        apply_gemini_usage(metadata, usage);
                    }
                }
            } else if let Some(metadata) = json.get("usageMetadata") {
                apply_gemini_usage(metadata, usage);
            }
        }
    }
}

/// 流式用量分散在多个帧里，部分兼容中转会在尾帧填 0，只接受正数覆写以对齐 `ir::Usage::merge`。
fn apply_positive_i64(value: &Value, key: &str, target: &mut i64) -> bool {
    if let Some(next) = value.get(key).and_then(|v| v.as_i64()).filter(|v| *v > 0) {
        *target = next;
        return true;
    }
    false
}

fn apply_claude_usage(value: &Value, usage: &mut TokenUsage) {
    apply_positive_i64(value, "input_tokens", &mut usage.input_tokens);
    apply_positive_i64(
        value,
        "cache_read_input_tokens",
        &mut usage.cache_read_input_tokens,
    );
    apply_positive_i64(
        value,
        "cache_creation_input_tokens",
        &mut usage.cache_creation_input_tokens,
    );
    if let Some(creation) = value.get("cache_creation") {
        let ephemeral_5m = creation
            .get("ephemeral_5m_input_tokens")
            .and_then(|v| v.as_i64())
            .filter(|v| *v > 0);
        let ephemeral_1h = creation
            .get("ephemeral_1h_input_tokens")
            .and_then(|v| v.as_i64())
            .filter(|v| *v > 0);
        if let Some(tokens_1h) = ephemeral_1h {
            usage.cache_creation_1h_input_tokens = tokens_1h;
        }
        let inferred_total = ephemeral_5m.unwrap_or(0) + ephemeral_1h.unwrap_or(0);
        if inferred_total > 0 {
            usage.cache_creation_input_tokens =
                usage.cache_creation_input_tokens.max(inferred_total);
        }
    }
    usage.cache_creation_input_tokens = usage
        .cache_creation_input_tokens
        .max(usage.cache_creation_1h_input_tokens);
    apply_positive_i64(value, "output_tokens", &mut usage.output_tokens);
}

fn apply_openai_usage(value: &Value, usage: &mut TokenUsage) {
    let details = value
        .get("input_tokens_details")
        .or_else(|| value.get("prompt_tokens_details"));
    let detail = |key: &str| {
        details
            .and_then(|details| details.get(key))
            .and_then(|v| v.as_i64())
            .filter(|v| *v > 0)
    };
    let mut prompt_side_updated = false;
    // DeepSeek 等兼容端点把缓存命中放在根字段 `prompt_cache_hit_tokens`。
    if let Some(cached) = detail("cached_tokens").or_else(|| {
        value
            .get("prompt_cache_hit_tokens")
            .and_then(|v| v.as_i64())
            .filter(|v| *v > 0)
    }) {
        usage.cache_read_input_tokens = cached;
        prompt_side_updated = true;
    }
    // 缓存写入：OpenAI 官方用量里没有这一格，但 Responses 兼容端点普遍会给，实测两种
    // 写法都有。和 cached_tokens 一样已经算在 input_tokens 里，所以下面要一起减掉，
    // 漏读会让这部分按普通输入计价（Anthropic 的缓存写入贵 25%）。
    if let Some(written) = detail("cache_write_tokens").or_else(|| detail("cached_creation_tokens"))
    {
        usage.cache_creation_input_tokens = written;
        prompt_side_updated = true;
    }

    if let Some(input) = value
        .get("input_tokens")
        .or_else(|| value.get("prompt_tokens"))
        .and_then(|v| v.as_i64())
        .filter(|v| *v > 0)
    {
        usage.openai_raw_prompt_tokens = input;
        prompt_side_updated = true;
    } else if usage.openai_raw_prompt_tokens == 0 {
        if let Some(miss) = value
            .get("prompt_cache_miss_tokens")
            .and_then(|v| v.as_i64())
            .filter(|v| *v > 0)
        {
            usage.openai_raw_prompt_tokens = miss + usage.cache_read_input_tokens;
            prompt_side_updated = true;
        }
    }

    if prompt_side_updated && usage.openai_raw_prompt_tokens > 0 {
        usage.input_tokens = (usage.openai_raw_prompt_tokens
            - usage.cache_read_input_tokens
            - usage.cache_creation_input_tokens)
            .max(0);
    }

    if let Some(output) = value
        .get("output_tokens")
        .or_else(|| value.get("completion_tokens"))
        .and_then(|v| v.as_i64())
        .filter(|v| *v > 0)
    {
        usage.output_tokens = output;
    }
}

fn apply_gemini_usage(value: &Value, usage: &mut TokenUsage) {
    let prompt_updated =
        apply_positive_i64(value, "promptTokenCount", &mut usage.gemini_prompt_tokens);
    let cached_updated = apply_positive_i64(
        value,
        "cachedContentTokenCount",
        &mut usage.cache_read_input_tokens,
    );
    let tool_updated = apply_positive_i64(
        value,
        "toolUsePromptTokenCount",
        &mut usage.gemini_tool_use_prompt_tokens,
    );

    if prompt_updated || cached_updated || tool_updated {
        usage.input_tokens = (usage.gemini_prompt_tokens - usage.cache_read_input_tokens
            + usage.gemini_tool_use_prompt_tokens)
            .max(0);
    }

    let candidates_updated = apply_positive_i64(
        value,
        "candidatesTokenCount",
        &mut usage.gemini_candidates_token_count,
    );
    let thoughts_updated = apply_positive_i64(
        value,
        "thoughtsTokenCount",
        &mut usage.gemini_thoughts_token_count,
    );

    if candidates_updated || thoughts_updated {
        usage.output_tokens =
            usage.gemini_candidates_token_count + usage.gemini_thoughts_token_count;
    }
}

/// Parse token usage from SSE streaming data
pub fn parse_streaming_token_usage(line: &str, protocol: Protocol, usage: &mut TokenUsage) {
    // SSE format: data: {...}
    let Some(data) = sse_data(line) else { return };

    if data.trim() == "[DONE]" {
        return;
    }

    parse_token_usage(data.as_bytes(), protocol, usage);
}

fn sse_data(line: &str) -> Option<&str> {
    line.strip_prefix("data: ")
        .or_else(|| line.strip_prefix("data:"))
}

/// Return whether an SSE data line contains a protocol-level terminal event.
pub fn is_stream_completion_line(line: &str, protocol: Protocol) -> bool {
    let Some(data) = sse_data(line) else {
        return false;
    };
    let data = data.trim();

    if data == "[DONE]" {
        return matches!(protocol, Protocol::OpenaiChat);
    }

    let Ok(json) = serde_json::from_str::<Value>(data) else {
        return false;
    };

    match protocol {
        Protocol::OpenaiResponses => matches!(
            json.get("type").and_then(Value::as_str),
            Some("response.completed" | "response.incomplete" | "response.failed")
        ),
        Protocol::OpenaiChat => {
            json.get("choices")
                .and_then(Value::as_array)
                .is_some_and(|choices| {
                    choices.iter().any(|choice| {
                        choice
                            .get("finish_reason")
                            .and_then(Value::as_str)
                            .is_some_and(|reason| !reason.is_empty())
                    })
                })
        }
        Protocol::AnthropicMessages => {
            json.get("type").and_then(Value::as_str) == Some("message_stop")
        }
        Protocol::GeminiGenerateContent => json
            .get("candidates")
            .and_then(Value::as_array)
            .is_some_and(|candidates| {
                candidates.iter().any(|candidate| {
                    candidate
                        .get("finishReason")
                        .and_then(Value::as_str)
                        .is_some_and(|reason| !reason.is_empty())
                })
            }),
    }
}

/// Return whether an SSE body contains a protocol-level terminal event.
pub fn stream_body_has_completion(body: &[u8], protocol: Protocol) -> bool {
    String::from_utf8_lossy(body)
        .lines()
        .any(|line| is_stream_completion_line(line, protocol))
}

/// Headers to filter out when forwarding requests
const FILTERED_HEADERS: &[&str] = &[
    "host",
    "connection",
    "keep-alive",
    "transfer-encoding",
    "te",
    "trailer",
    "upgrade",
    "content-length",
    "proxy-connection",
    "proxy-authenticate",
    "proxy-authorization",
];

/// Filter headers for forwarding
pub fn filter_headers(headers: &HeaderMap) -> reqwest::header::HeaderMap {
    let mut filtered = reqwest::header::HeaderMap::new();

    for (name, value) in headers.iter() {
        if !FILTERED_HEADERS
            .iter()
            .any(|h| name.as_str().eq_ignore_ascii_case(h))
        {
            if let Ok(header_name) =
                reqwest::header::HeaderName::from_bytes(name.as_str().as_bytes())
            {
                if let Ok(header_value) = reqwest::header::HeaderValue::from_bytes(value.as_bytes())
                {
                    filtered.append(header_name, header_value);
                }
            }
        }
    }

    filtered
}

/// 协议专属请求头，转换时全部丢掉：认证头由 set_auth_header 按上游协议重新补，
/// 内容协商头在下面按上游协议重建。
const PROTOCOL_HEADERS: &[&str] = &[
    "anthropic-version",
    "anthropic-beta",
    "anthropic-dangerous-direct-browser-access",
    "x-api-key",
    "x-goog-api-key",
    "authorization",
    "openai-beta",
    "openai-organization",
    "openai-project",
    "x-app",
    "content-type",
    "accept",
    "accept-encoding",
];

/// 转换协议时改写客户端请求头，使其符合上游协议。
pub fn adapt_headers_for_protocol(headers: &HeaderMap, to: Protocol, streaming: bool) -> HeaderMap {
    let mut adapted = HeaderMap::new();
    for (name, value) in headers.iter() {
        if !PROTOCOL_HEADERS
            .iter()
            .any(|h| name.as_str().eq_ignore_ascii_case(h))
        {
            adapted.append(name.clone(), value.clone());
        }
    }

    adapted.insert("content-type", HeaderValue::from_static("application/json"));
    adapted.insert(
        "accept",
        HeaderValue::from_static(if streaming {
            "text/event-stream"
        } else {
            "application/json"
        }),
    );
    // reqwest 没开解压 feature，转换必须拿到明文响应体。
    adapted.insert("accept-encoding", HeaderValue::from_static("identity"));
    if to == Protocol::AnthropicMessages {
        adapted.insert("anthropic-version", HeaderValue::from_static("2023-06-01"));
    }

    adapted
}

/// Set authentication header based on CLI type
pub fn set_auth_header(
    headers: &mut reqwest::header::HeaderMap,
    api_key: &str,
    protocol: Protocol,
) {
    // 服务商没配密钥（本地端点，或有意让客户端自带凭证）时什么都不写：写一个空的
    // `Bearer ` 会把客户端原本带上来的 authorization / x-api-key 顶掉。
    if api_key.is_empty() {
        return;
    }
    match protocol {
        Protocol::AnthropicMessages | Protocol::OpenaiChat | Protocol::OpenaiResponses => {
            headers.remove("x-api-key");
            headers.remove("x-goog-api-key");
            if let Ok(value) =
                reqwest::header::HeaderValue::from_str(&format!("Bearer {}", api_key))
            {
                headers.insert(reqwest::header::AUTHORIZATION, value);
            }
        }
        Protocol::GeminiGenerateContent => {
            headers.remove(reqwest::header::AUTHORIZATION);
            headers.remove("x-api-key");
            if let Ok(value) = reqwest::header::HeaderValue::from_str(api_key) {
                headers.insert("x-goog-api-key", value);
            }
        }
    }
}

/// Apply User-Agent override to headers
/// If custom_ua is provided, replaces the User-Agent header with it.
pub fn apply_useragent_override(headers: &mut reqwest::header::HeaderMap, custom_ua: Option<&str>) {
    let Some(target_ua) = custom_ua.filter(|s| !s.is_empty()) else {
        return;
    };

    if let Ok(new_value) = reqwest::header::HeaderValue::from_str(target_ua) {
        headers.insert(reqwest::header::USER_AGENT, new_value);
    }
}

pub fn join_upstream_url(base_url: &str, request_path: &str) -> String {
    let base = base_url.trim_end_matches('/');
    if request_path.is_empty() || request_path == "/" {
        return base.to_string();
    }
    for prefix in ["/v1beta", "/v1"] {
        if base.to_ascii_lowercase().ends_with(prefix)
            && request_path
                .get(..prefix.len())
                .is_some_and(|value| value.eq_ignore_ascii_case(prefix))
            && request_path.as_bytes().get(prefix.len()) == Some(&b'/')
        {
            return format!("{}{}", base, &request_path[prefix.len()..]);
        }
    }
    format!("{}{}", base, request_path)
}

// ---------------------------------------------------------------------------
// Agent probe templates
//
// Used by the "test provider" flow to emulate a real CLI request when no real
// Agent traffic is available (cold start). These are best-effort defaults: the
// captured-header mechanism (update_captured_*_headers) can override the UA /
// anthropic-beta at runtime to stay closer to the currently installed CLI, but
// these defaults must remain self-sufficient so testing works before any real
// request has passed through the gateway.
//
// Centralized here so version bumps are a single, visible change.
// ---------------------------------------------------------------------------

/// Default User-Agent strings per CLI type.
pub fn default_user_agent(agent_id: &str) -> &'static str {
    match agent_id {
        "claude_code" => "claude-cli/2.1.121 (external, cli)",
        "codex" => "codex-tui/0.125.0 (Windows 10.0.22631; x86_64) unknown (codex-tui; 0.125.0)",
        "gemini" => "GeminiCLI/0.39.1/gemini-3.1-pro-preview (win32; x64; terminal)",
        _ => "ccg-gateway/protocol-probe",
    }
}

/// Default `anthropic-beta` value for Claude Code probes.
pub const DEFAULT_ANTHROPIC_BETA: &str = "claude-code-20250219,context-1m-2025-08-07,interleaved-thinking-2025-05-14,redact-thinking-2026-02-12,context-management-2025-06-27,prompt-caching-scope-2026-01-05,advanced-tool-use-2025-11-20,effort-2025-11-24";

/// Probe request parts emitted by the template for a given CLI type + model.
///
/// `path` is the suffix appended to the provider base_url.
/// `body` is the JSON body bytes.
/// `extra_headers` are Agent-specific headers (UA, anthropic-beta, x-app, ...)
/// the caller should merge into its client header map before invoking
/// [`build_upstream_request`]. UA set here is the default and may be overridden
/// by captured headers; `custom_useragent` is applied later by
/// `build_upstream_request` and always wins.
pub struct ProbeRequest {
    pub path: String,
    pub body: Vec<u8>,
    pub extra_headers: Vec<(&'static str, String)>,
    pub method: reqwest::Method,
    pub streaming: bool,
}

/// Build a probe request emulating the given CLI type.
///
/// `test_text` overrides the default user prompt (`今天天气不错`) when `Some`.
pub fn build_probe_request(
    agent_id: &str,
    protocol: Protocol,
    model: &str,
    test_text: Option<&str>,
) -> ProbeRequest {
    let text = test_text
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| crate::tr!("test.default_probe_text"));
    match protocol {
        Protocol::AnthropicMessages => {
            let body = serde_json::json!({
                "model": model,
                "messages": [{"role": "user", "content": [{"type": "text", "text": text}]}],
                "max_tokens": 32,
                "stream": true
            });
            let mut extra_headers = vec![
                ("user-agent", default_user_agent(agent_id).to_string()),
                ("accept", "text/event-stream".to_string()),
                ("accept-encoding", "identity".to_string()),
            ];
            if agent_id == "claude_code" {
                extra_headers.push(("anthropic-beta", DEFAULT_ANTHROPIC_BETA.to_string()));
                extra_headers.push(("x-app", "cli".to_string()));
            }
            ProbeRequest {
                path: "/v1/messages".to_string(),
                body: serde_json::to_vec(&body).unwrap_or_default(),
                extra_headers,
                method: reqwest::Method::POST,
                streaming: true,
            }
        }
        Protocol::OpenaiChat => {
            let body = serde_json::json!({
                "model": model,
                "messages": [{"role": "user", "content": text}],
                "max_tokens": 32,
                "stream": true
            });
            ProbeRequest {
                path: "/v1/chat/completions".to_string(),
                body: serde_json::to_vec(&body).unwrap_or_default(),
                extra_headers: vec![
                    ("user-agent", default_user_agent(agent_id).to_string()),
                    ("accept", "text/event-stream".to_string()),
                    ("accept-encoding", "identity".to_string()),
                ],
                method: reqwest::Method::POST,
                streaming: true,
            }
        }
        Protocol::OpenaiResponses => {
            let body = serde_json::json!({
                "model": model,
                "input": [{"type": "message", "role": "user", "content": [{"type": "input_text", "text": text}]}],
                "max_output_tokens": 32,
                "stream": true
            });
            ProbeRequest {
                path: "/v1/responses".to_string(),
                body: serde_json::to_vec(&body).unwrap_or_default(),
                extra_headers: vec![
                    ("user-agent", default_user_agent(agent_id).to_string()),
                    ("accept", "text/event-stream".to_string()),
                    ("accept-encoding", "identity".to_string()),
                ],
                method: reqwest::Method::POST,
                streaming: true,
            }
        }
        Protocol::GeminiGenerateContent => {
            let body = serde_json::json!({
                "contents": [{"role": "user", "parts": [{"text": text}]}],
                "systemInstruction": {"parts": [{"text": "You are Gemini CLI, an interactive CLI agent specializing in software engineering tasks."}]},
                "generationConfig": {"temperature": 1.0, "topP": 0.95, "topK": 64, "thinkingConfig": {"includeThoughts": true}}
            });
            ProbeRequest {
                path: format!("/v1beta/models/{}:streamGenerateContent?alt=sse", model),
                body: serde_json::to_vec(&body).unwrap_or_default(),
                extra_headers: vec![
                    ("user-agent", default_user_agent(agent_id).to_string()),
                    ("accept", "*/*".to_string()),
                    ("accept-encoding", "identity".to_string()),
                ],
                method: reqwest::Method::POST,
                streaming: true,
            }
        }
    }
}

/// Build the upstream `reqwest::Request` shared by the real proxy path and the
/// test-provider path.
///
/// Single source of truth for: hop-by-hop filtering, auth injection, and
/// per-provider User-Agent override. Real forwarding passes the Agent's
/// original headers; testing passes a synthetic header map built from the
/// probe template (optionally refined by captured headers).
pub fn build_upstream_request(
    client: &reqwest::Client,
    provider: &Provider,
    protocol: Protocol,
    upstream_url: &str,
    client_headers: &HeaderMap,
    body: Vec<u8>,
    method: reqwest::Method,
) -> Result<reqwest::Request, reqwest::Error> {
    let mut req_headers = filter_headers(client_headers);
    set_auth_header(&mut req_headers, &provider.api_key, protocol);
    apply_useragent_override(&mut req_headers, provider.custom_useragent.as_deref());

    // Content-Length is intentionally not set: filter_headers stripped the
    // original value, and reqwest recomputes it from the body length on build.
    let mut builder = client.request(method, upstream_url);
    builder = builder.headers(req_headers);
    if !body.is_empty() {
        builder = builder.body(body);
    }
    builder.build()
}

/// Timeout configuration
#[derive(Debug, Clone)]
pub struct TimeoutConfig {
    pub first_byte_timeout: Duration,
    pub idle_timeout: Duration,
    pub non_stream_timeout: Duration,
}

impl Default for TimeoutConfig {
    fn default() -> Self {
        Self {
            first_byte_timeout: Duration::from_secs(60),
            idle_timeout: Duration::from_secs(30),
            non_stream_timeout: Duration::from_secs(120),
        }
    }
}

impl TimeoutConfig {
    pub fn from_db(
        stream_first_byte_timeout: i64,
        stream_idle_timeout: i64,
        non_stream_timeout: i64,
    ) -> Self {
        Self {
            first_byte_timeout: Duration::from_secs(stream_first_byte_timeout as u64),
            idle_timeout: Duration::from_secs(stream_idle_timeout as u64),
            non_stream_timeout: Duration::from_secs(non_stream_timeout as u64),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn set_auth_header_strips_cross_protocol_headers_and_preserves_when_empty() {
        for protocol in [
            Protocol::AnthropicMessages,
            Protocol::OpenaiChat,
            Protocol::OpenaiResponses,
        ] {
            let mut headers = reqwest::header::HeaderMap::new();
            headers.insert("x-api-key", "old-key".parse().unwrap());
            headers.insert("x-goog-api-key", "old-goog".parse().unwrap());
            set_auth_header(&mut headers, "real-key", protocol);
            assert_eq!(
                headers.get(reqwest::header::AUTHORIZATION).unwrap(),
                "Bearer real-key"
            );
            assert!(headers.get("x-api-key").is_none());
            assert!(headers.get("x-goog-api-key").is_none());
        }

        let mut gem_headers = reqwest::header::HeaderMap::new();
        gem_headers.insert(
            reqwest::header::AUTHORIZATION,
            "Bearer ccg--gemini".parse().unwrap(),
        );
        gem_headers.insert("x-api-key", "old-key".parse().unwrap());
        set_auth_header(&mut gem_headers, "gem-key", Protocol::GeminiGenerateContent);
        assert_eq!(gem_headers.get("x-goog-api-key").unwrap(), "gem-key");
        assert!(gem_headers.get(reqwest::header::AUTHORIZATION).is_none());
        assert!(gem_headers.get("x-api-key").is_none());

        // api_key 为空时原样保留客户端自带认证头
        let mut passthrough = reqwest::header::HeaderMap::new();
        passthrough.insert(
            reqwest::header::AUTHORIZATION,
            "Bearer client-own".parse().unwrap(),
        );
        set_auth_header(&mut passthrough, "", Protocol::GeminiGenerateContent);
        assert_eq!(
            passthrough.get(reqwest::header::AUTHORIZATION).unwrap(),
            "Bearer client-own"
        );
    }

    #[test]
    fn extract_safe_headers_filters_content_encoding() {
        let mut headers = HeaderMap::new();
        headers.insert("content-encoding", "zstd".parse().unwrap());
        headers.insert("anthropic-beta", "test-beta".parse().unwrap());
        let safe = extract_safe_headers(&headers);
        assert!(safe
            .iter()
            .all(|(k, _)| !k.eq_ignore_ascii_case("content-encoding")));
        assert!(safe
            .iter()
            .any(|(k, v)| k.eq_ignore_ascii_case("anthropic-beta") && v == "test-beta"));
    }

    #[test]
    fn parse_token_usage_handles_gemini_array_root() {
        let raw = br#"[
            {"candidates":[{"content":{"parts":[{"text":"hi"}]}}],"usageMetadata":{"promptTokenCount":10,"candidatesTokenCount":3}},
            {"candidates":[{"finishReason":"STOP"}],"usageMetadata":{"promptTokenCount":10,"cachedContentTokenCount":4,"candidatesTokenCount":7,"thoughtsTokenCount":2}}
        ]"#;
        let mut usage = TokenUsage::default();
        parse_token_usage(raw, Protocol::GeminiGenerateContent, &mut usage);
        assert_eq!(usage.input_tokens, 6);
        assert_eq!(usage.cache_read_input_tokens, 4);
        assert_eq!(usage.output_tokens, 9);
    }

    #[test]
    fn filter_headers_preserves_multiple_values() {
        let mut headers = HeaderMap::new();
        headers.append("x-custom-tag", "alpha".parse().unwrap());
        headers.append("x-custom-tag", "beta".parse().unwrap());
        let filtered = filter_headers(&headers);
        let vals: Vec<&str> = filtered
            .get_all("x-custom-tag")
            .iter()
            .map(|v| v.to_str().unwrap())
            .collect();
        assert_eq!(vals, vec!["alpha", "beta"]);
    }

    #[test]
    fn streaming_usage_ignores_zero_overwrites_for_all_protocols() {
        let mut anth = TokenUsage::default();
        parse_streaming_token_usage(
            r#"data: {"type":"message_start","message":{"usage":{"input_tokens":800,"cache_read_input_tokens":45000,"cache_creation_input_tokens":1200,"output_tokens":1}}}"#,
            Protocol::AnthropicMessages,
            &mut anth,
        );
        parse_streaming_token_usage(
            r#"data: {"type":"message_delta","usage":{"input_tokens":0,"cache_read_input_tokens":0,"cache_creation_input_tokens":0,"output_tokens":350}}"#,
            Protocol::AnthropicMessages,
            &mut anth,
        );
        assert_eq!(anth.input_tokens, 800);
        assert_eq!(anth.cache_read_input_tokens, 45000);
        assert_eq!(anth.cache_creation_input_tokens, 1200);
        assert_eq!(anth.output_tokens, 350);

        let mut openai = TokenUsage::default();
        parse_streaming_token_usage(
            r#"data: {"usage":{"prompt_tokens":1000,"prompt_cache_hit_tokens":600,"completion_tokens":120}}"#,
            Protocol::OpenaiChat,
            &mut openai,
        );
        parse_streaming_token_usage(
            r#"data: {"usage":{"prompt_tokens":0,"prompt_tokens_details":{"cached_tokens":0},"completion_tokens":0}}"#,
            Protocol::OpenaiChat,
            &mut openai,
        );
        assert_eq!(openai.input_tokens, 400);
        assert_eq!(openai.cache_read_input_tokens, 600);
        assert_eq!(openai.output_tokens, 120);

        let mut gem = TokenUsage::default();
        parse_streaming_token_usage(
            r#"data: {"usageMetadata":{"promptTokenCount":500,"cachedContentTokenCount":200,"candidatesTokenCount":80,"thoughtsTokenCount":20}}"#,
            Protocol::GeminiGenerateContent,
            &mut gem,
        );
        parse_streaming_token_usage(
            r#"data: {"usageMetadata":{"promptTokenCount":0,"cachedContentTokenCount":0,"candidatesTokenCount":0,"thoughtsTokenCount":0}}"#,
            Protocol::GeminiGenerateContent,
            &mut gem,
        );
        assert_eq!(gem.input_tokens, 300);
        assert_eq!(gem.cache_read_input_tokens, 200);
        assert_eq!(gem.output_tokens, 100);
    }

    #[test]
    fn claude_usage_extracts_ephemeral_1h_and_infers_total() {
        let mut with_total = TokenUsage::default();
        parse_token_usage(
            br#"{"usage":{"input_tokens":100,"cache_creation_input_tokens":500,"cache_creation":{"ephemeral_5m_input_tokens":200,"ephemeral_1h_input_tokens":300},"output_tokens":50}}"#,
            Protocol::AnthropicMessages,
            &mut with_total,
        );
        assert_eq!(with_total.cache_creation_input_tokens, 500);
        assert_eq!(with_total.cache_creation_1h_input_tokens, 300);

        let mut without_total = TokenUsage::default();
        parse_token_usage(
            br#"{"usage":{"input_tokens":100,"cache_creation":{"ephemeral_5m_input_tokens":150,"ephemeral_1h_input_tokens":450},"output_tokens":50}}"#,
            Protocol::AnthropicMessages,
            &mut without_total,
        );
        assert_eq!(without_total.cache_creation_input_tokens, 600);
        assert_eq!(without_total.cache_creation_1h_input_tokens, 450);
    }

    #[test]
    fn deepseek_prompt_cache_hit_and_miss_fallback_works() {
        let mut usage = TokenUsage::default();
        parse_token_usage(
            br#"{"usage":{"prompt_cache_hit_tokens":1024,"prompt_cache_miss_tokens":256,"completion_tokens":64}}"#,
            Protocol::OpenaiChat,
            &mut usage,
        );
        assert_eq!(usage.cache_read_input_tokens, 1024);
        assert_eq!(usage.input_tokens, 256);
        assert_eq!(usage.output_tokens, 64);
    }
}
