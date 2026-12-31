use axum::{
    body::Body,
    extract::State,
    http::{HeaderValue, Response, StatusCode},
};
use bytes::Bytes;
use flate2::read::{DeflateDecoder, MultiGzDecoder, ZlibDecoder};
use futures_util::{Stream, StreamExt};
use serde_json::Value;
use std::io::Read;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::Arc;
use std::time::Instant;
use tauri::Emitter;
use tokio::sync::{mpsc, Mutex};

use super::AppState;
use crate::db::models::{Protocol, ProviderHealthEvent, RequestLogInfo, RequestLogItem};
use crate::services::proxy::{
    apply_body_model_mapping, apply_url_model_mapping, detect_gateway_identity,
    extract_model_from_body, extract_model_from_path, is_stream_completion_line, is_streaming,
    parse_streaming_token_usage, parse_token_usage, stream_body_has_completion, TimeoutConfig,
    TokenUsage,
};
use crate::services::routing::get_available_providers;
use crate::services::{
    agent as agent_service, protocol as protocol_service, provider as provider_service,
    redaction, stats as stats_service, translate,
};

const RESPONSE_FILTERED_HEADERS: &[&str] = &[
    "connection",
    "keep-alive",
    "proxy-authenticate",
    "proxy-authorization",
    "te",
    "trailer",
    "transfer-encoding",
    "upgrade",
    "content-length",
];
const CLIENT_CLOSED_REQUEST_STATUS: u16 = 499;
/// 流式响应体收集进日志的上限，10MB。
const MAX_BODY_LOG: usize = 10 * 1024 * 1024;
/// 整流判定要把错误体整个读进内存，4xx 的错误体最多几 KB，1MB 足够。
const MAX_ERROR_BODY: usize = 1024 * 1024;
/// 服务商熔断状态变化的事件名，前端服务商页监听它做增量更新。
const PROVIDER_HEALTH_EVENT: &str = "provider-health-changed";

#[derive(Clone)]
struct RequestIdentity {
    agent_id: String,
    profile: String,
    protocol: Protocol,
    /// 真的走了协议转换时才有值：请求最终发给上游用的协议。
    upstream_protocol: Option<Protocol>,
    provider_id: i64,
    token_usage_enabled: bool,
}

struct RequestLogCancelGuard {
    state: Arc<AppState>,
    log_id: i64,
    start_time: Instant,
    first_byte_ms: Arc<AtomicI64>,
    completed: AtomicBool,
}

impl RequestLogCancelGuard {
    fn new(state: &Arc<AppState>, log_id: Option<i64>, start_time: Instant) -> Option<Self> {
        log_id.map(|log_id| Self {
            state: state.clone(),
            log_id,
            start_time,
            first_byte_ms: Arc::new(AtomicI64::new(0)),
            completed: AtomicBool::new(false),
        })
    }

    fn set_first_byte_ms(&self, first_byte_ms: i64) {
        self.first_byte_ms.store(first_byte_ms, Ordering::Relaxed);
    }

    fn disarm(&self) {
        self.completed.store(true, Ordering::Relaxed);
    }
}

impl Drop for RequestLogCancelGuard {
    fn drop(&mut self) {
        if self.completed.load(Ordering::Relaxed) {
            return;
        }

        let state = self.state.clone();
        let log_id = self.log_id;
        let elapsed_ms = self.start_time.elapsed().as_millis() as i64;
        let recorded_first_byte_ms = self.first_byte_ms.load(Ordering::Relaxed);
        let first_byte_ms = if recorded_first_byte_ms > 0 {
            recorded_first_byte_ms
        } else {
            elapsed_ms
        };

        if let Ok(handle) = tokio::runtime::Handle::try_current() {
            handle.spawn(async move {
                match stats_service::cancel_request_log(
                    &state.log_db,
                    log_id,
                    CLIENT_CLOSED_REQUEST_STATUS,
                    elapsed_ms,
                    first_byte_ms,
                    &crate::tr!("err.proxy.client_closed"),
                    "client_closed",
                )
                .await
                {
                    Ok(true) => emit_request_log_event(&state, "request-log-updated", log_id).await,
                    Ok(false) => {}
                    Err(e) => tracing::error!(error = %e, "Failed to cancel request log"),
                }
            });
        }
    }
}

// Catch-all proxy handler - forwards any non-API request to the appropriate provider
pub async fn proxy_handler_catchall(
    State(state): State<Arc<AppState>>,
    req: axum::http::Request<Body>,
) -> Result<Response<Body>, StatusCode> {
    let method = req.method().clone();
    let mut headers = req.headers().clone();
    let uri = req.uri().clone();

    // Get the full path including query string
    let raw_full_path = if let Some(query) = uri.query() {
        format!("{}?{}", uri.path(), query)
    } else {
        uri.path().to_string()
    };

    let full_path = raw_full_path.clone();

    let (token_agent_id, requested_profile) = detect_gateway_identity(&headers);
    let user_agent = headers
        .get("user-agent")
        .and_then(|value| value.to_str().ok())
        .unwrap_or("")
        .to_string();

    let token_agent = match token_agent_id {
        Some(ref agent_id) => match agent_service::get_agent(&state.db, agent_id).await {
            Ok(agent) => agent,
            Err(error) => {
                tracing::error!(error = %error, "Failed to load Agent definitions");
                return Err(StatusCode::INTERNAL_SERVER_ERROR);
            }
        },
        None => None,
    };

    let agent = if let Some(agent) = token_agent {
        agent
    } else {
        let agent_match = match agent_service::match_user_agent(&state.db, &user_agent).await {
            Ok(Some(agent_match)) => agent_match,
            Ok(None) => {
                let payload = serde_json::json!({
                    "type": "unknown_agent",
                    "user_agent": user_agent,
                });
                let key = user_agent.to_lowercase();
                let _ = agent_service::record_diagnostic(
                    &state.log_db,
                    "unknown_agent",
                    &key,
                    &payload,
                )
                .await;
                let _ = stats_service::record_system_log_event_dedup(
                    &state.log_db,
                    "unknown_agent",
                    "logs.sysLog.unknown_agent",
                    payload.clone(),
                    600,
                )
                .await;
                return Ok(json_error_response(
                    StatusCode::BAD_REQUEST,
                    "unknown_agent",
                    "User-Agent does not match any built-in Agent",
                ));
            }
            Err(error) => {
                tracing::error!(error = %error, "Failed to load Agent definitions");
                return Err(StatusCode::INTERNAL_SERVER_ERROR);
            }
        };
        let agent = agent_match.selected;
        if agent_match.matched_agents.len() > 1 {
            let payload = serde_json::json!({
                "type": "config_conflict",
                "user_agent": user_agent,
                "matched_agents": agent_match.matched_agents,
                "selected_agent": agent.id,
            });
            let key = format!(
                "{}|{}|{}",
                user_agent.to_lowercase(),
                payload["matched_agents"],
                agent.id
            );
            let _ =
                agent_service::record_diagnostic(&state.log_db, "config_conflict", &key, &payload)
                    .await;
            let _ = stats_service::record_system_log_event_dedup(
                &state.log_db,
                "config_conflict",
                "logs.sysLog.config_conflict",
                payload.clone(),
                600,
            )
            .await;
        }
        agent
    };
    let profiles_enabled = agent.features.profiles.enabled;
    let provider_profile = if profiles_enabled {
        requested_profile
    } else {
        crate::services::routing::DEFAULT_PROFILE.to_string()
    };

    let protocol_match = match protocol_service::detect_protocol(&agent, &method, &full_path) {
        Some(protocol_match) => protocol_match,
        None => {
            // 不匹配任何端点类型的路径（count_tokens、/models 这类辅助端点）不再拒绝：
            // 网关本来就是要把流量转给上游的，挑一家原样透传就好。路径归属决定挑哪家，
            // 一家上游都没有时才报错。
            match crate::services::routing::get_passthrough_provider(
                &state.db,
                &agent.id,
                &provider_profile,
                protocol_service::infer_protocol(&full_path),
            )
            .await
            {
                Ok(Some((provider, upstream_protocol))) => {
                    return handle_passthrough_request(
                        &state,
                        &agent.id,
                        provider,
                        upstream_protocol,
                        &method,
                        &headers,
                        req.into_body(),
                        &full_path,
                    )
                    .await;
                }
                // 路径没命中协议不再算错误，唯一的失败是没有上游可转——这和命中协议时
                // 挑不到服务商是同一件事，报同一个错。
                Ok(None) => {
                    let payload = serde_json::json!({
                        "type": "no_provider_available",
                        "agent_id": agent.id,
                        "profile": provider_profile,
                        "method": method.as_str(),
                        "path": full_path,
                    });
                    let _ = stats_service::record_system_log_event_dedup(
                        &state.log_db,
                        "no_provider_available",
                        "logs.sysLog.no_provider_available_passthrough",
                        payload.clone(),
                        600,
                    )
                    .await;
                    return Ok(json_error_response(
                        StatusCode::SERVICE_UNAVAILABLE,
                        "no_provider_available",
                        &crate::tr!("err.proxy.no_provider_passthrough"),
                    ));
                }
                Err(error) => {
                    tracing::error!(error = %error, "Failed to select passthrough provider");
                    return Err(StatusCode::INTERNAL_SERVER_ERROR);
                }
            }
        }
    };
    let protocol = protocol_match.selected;
    if protocol_match.matched_protocols.len() > 1 {
        let matched: Vec<_> = protocol_match
            .matched_protocols
            .iter()
            .map(|protocol| protocol.as_str())
            .collect();
        let payload = serde_json::json!({
            "type": "protocol_conflict",
            "agent_id": agent.id,
            "path": full_path,
            "matched_protocols": matched,
            "selected_protocol": protocol.as_str(),
        });
        let key = format!(
            "{}|{}|{}",
            agent.id, full_path, payload["matched_protocols"]
        );
        let _ =
            agent_service::record_diagnostic(&state.log_db, "protocol_conflict", &key, &payload)
                .await;
        let _ = stats_service::record_system_log_event_dedup(
            &state.log_db,
            "protocol_conflict",
            "logs.sysLog.protocol_conflict",
            payload.clone(),
            600,
        )
        .await;
    }

    // Serialize client headers for logging before normalization, so the log
    // records what the client actually sent (e.g. x-api-key from OpenCode).
    let client_headers_json = serialize_headers(&headers);

    // Normalize x-api-key -> Authorization for Anthropic clients (e.g. OpenCode
    // overriding the built-in anthropic provider) so upstream forwarding sees a
    // single auth source. Profile detection already handles x-api-key directly.
    crate::services::proxy::normalize_anthropic_auth_headers(&mut headers, protocol);

    // Read request body
    let body_bytes = match read_request_body(
        &state.db,
        &state.log_db,
        &agent.id,
        &method,
        &full_path,
        &headers,
        req.into_body(),
        false,
    )
    .await
    {
        Ok(bytes) => bytes,
        Err(resp) => return Ok(resp),
    };
    let body_bytes = match decode_inbound_request_body(body_bytes, &mut headers) {
        Ok(bytes) => bytes,
        Err(resp) => return Ok(resp),
    };

    // Store client body for logging
    let client_body_str = truncate_body(&body_bytes);

    // Check if streaming
    let streaming = is_streaming(&body_bytes, &full_path, protocol);

    // Codex 私有工具在转换时被展平成普通函数，响应还原要照请求里的形状来。
    let tool_shapes = translate::tool_shapes(protocol, &body_bytes);

    // Only learn from streaming requests since our test is streaming
    if streaming {
        crate::services::proxy::update_captured_headers(&agent.id, protocol, &headers);
    }

    // Extract model name before selecting provider (for blacklist filtering)
    let extracted_model = match protocol {
        Protocol::GeminiGenerateContent => extract_model_from_path(&full_path),
        _ => extract_model_from_body(&body_bytes),
    };

    // Load all candidates once. Each attempt below rebuilds the request so a
    // failed upstream can be replaced before anything is committed to the
    // client.
    let providers = match get_available_providers(
        &state.db,
        &agent.id,
        &provider_profile,
        protocol,
        extracted_model.as_deref(),
    )
    .await
    {
        Ok(providers) if !providers.is_empty() => providers,
        Ok(_) => {
            tracing::warn!(
                agent_id = agent.id,
                protocol = %protocol,
                profile = provider_profile,
                "No available provider"
            );
            // Log system event
            let _ = stats_service::record_system_log_event(
                &state.log_db,
                "no_provider_available",
                "logs.sysLog.no_provider_available",
                serde_json::json!({
                    "agent_id": agent.id,
                    "profile": provider_profile,
                    "protocol": protocol.as_str(),
                }),
            )
            .await;
            let body =
                serde_json::json!({ "error": crate::tr!("err.proxy.no_provider") }).to_string();
            return Ok(Response::builder()
                .status(StatusCode::SERVICE_UNAVAILABLE)
                .header("content-type", "application/json")
                .body(Body::from(body))
                .unwrap());
        }
        Err(e) => {
            tracing::error!(error = %e, "Failed to select provider");
            return Err(StatusCode::INTERNAL_SERVER_ERROR);
        }
    };

    // Get timeout settings
    let timeouts = match sqlx::query_as::<_, (i64, i64, i64)>(
        "SELECT stream_first_byte_timeout, stream_idle_timeout, non_stream_timeout FROM timeout_settings WHERE id = 1",
    )
    .fetch_one(&state.db)
    .await
    {
        Ok((first, idle, non_stream)) => TimeoutConfig::from_db(first, idle, non_stream),
        Err(_) => TimeoutConfig::default(),
    };

    let model_mapping_enabled = agent.features.model_mapping.enabled;
    let redaction_engine = state.redaction.snapshot();
    // 故障转移重试多个开启脱敏的渠道时，同一请求体只脱敏一次。
    let mut cached_redaction: Option<(Vec<u8>, redaction::RedactionMap)> = None;
    // 阶梯熔断下的故障转移：渠道失败（超时、5xx、429 等）在网关内重试，
    // 每次失败计入连续失败计数，命中熔断档位即拉黑并切换下一个服务商；
    // 凭证/资源错误（401/403/404）不会自愈，直接按最小档拉黑；
    // 客户端错误（400/413/422）说明请求本身有问题，换渠道也一样，
    // 直接回给客户端。所有渠道一轮走完即止，最后的上游错误交给客户端。
    let mut last_failure: Option<Response<Body>> = None;
    // Channels whose own answer rules out any retry (bad credentials, unknown
    // model): rotating back to them would only repeat the same error.
    let mut skipped: std::collections::HashSet<i64> = std::collections::HashSet::new();
    // 防御性上限：正常配置下第一档远小于该值就会拉黑；档位被清空或
    // 异常时用它兜底，避免单请求内无限重试。
    const MAX_ATTEMPTS_PER_PROVIDER: usize = 50;

    // 按运行时冷却状态分层排序（层内保持 sort_order）：
    // Ready -> 限流降级兜底 -> 模型级冷却兜底（仅前两层全空时启用）。
    let ordered_providers = partition_providers_by_cooldown(
        &providers,
        extracted_model.as_deref(),
        model_mapping_enabled,
    );

    for (provider_idx, provider_with_maps) in ordered_providers.iter().enumerate() {
        let provider = &provider_with_maps.provider;
        let provider_id = provider.id;
        let provider_name = provider.name.clone();
        // 端点类型与客户端协议不同时转换协议；解析失败按同协议处理（路由已经筛过）。
        let upstream_protocol = provider.protocol.parse::<Protocol>().unwrap_or(protocol);
        let translate_path = if translate::can_translate(protocol, upstream_protocol) {
            translate::upstream_path(upstream_protocol)
        } else {
            None
        };
        if skipped.contains(&provider_id) {
            continue;
        }
        // Re-check live state: the snapshot is from request start, so a
        // channel disabled or blacklisted mid-request must be skipped.
        if provider_unavailable(&state.db, provider_id).await {
            continue;
        }
        // 转成 Anthropic 时源请求没给 max_tokens 的兜底值（Anthropic 必填），按上游
        // 模型的上限由服务商自己配；低于 1024 连思考预算都摆不下。
        let translate_max_tokens = provider.translate_max_tokens.max(1024);
        // 事后整流：这一轮已经剥掉过历史里的思考块，不再重复剥。
        let mut rectified = false;
        let provider_redacts = redaction_engine.is_active_for_provider(&provider.redaction_mode)
            && redaction_engine.has_active_rules();
        let (effective_body, unmask_resolver) = if provider_redacts {
            let (masked, map) = cached_redaction.get_or_insert_with(|| {
                let mut map = redaction::RedactionMap::new();
                let next_body = serde_json::from_slice::<Value>(&body_bytes)
                    .ok()
                    .and_then(|mut parsed| {
                        if redaction::mask_request_json(
                            protocol,
                            &mut parsed,
                            &redaction_engine,
                            &mut map,
                        ) {
                            serde_json::to_vec(&parsed).ok()
                        } else {
                            None
                        }
                    })
                    .unwrap_or_else(|| body_bytes.clone());
                state.redaction.record_recent(&map);
                (next_body, map)
            });
            (
                masked.as_slice(),
                state.redaction.build_unmask_resolver(map),
            )
        } else {
            (body_bytes.as_slice(), None)
        };

        let mut attempt = 0usize;
        loop {
            // 命中档位被拉黑（或中途被停用）后，切换下一个服务商。
            if provider_unavailable(&state.db, provider_id).await {
                break;
            }
            if attempt >= MAX_ATTEMPTS_PER_PROVIDER {
                break;
            }

            // Backoff delay after first failure (200ms, 400ms, 800ms, capped at 2s)
            if attempt > 0 {
                let delay_ms = (200u64 * (1 << (attempt - 1))).min(2000);
                tokio::time::sleep(std::time::Duration::from_millis(delay_ms)).await;
            }
            let attempt_start = Instant::now();
            let (final_body, final_path, source_model, target_model) = match protocol {
                Protocol::GeminiGenerateContent if model_mapping_enabled => {
                    let mapping = apply_url_model_mapping(
                        &provider_with_maps,
                        &full_path,
                        &provider_with_maps.model_maps,
                    );
                    (
                        effective_body.to_vec(),
                        mapping.path,
                        mapping.source_model,
                        mapping.target_model,
                    )
                }
                Protocol::GeminiGenerateContent => (
                    effective_body.to_vec(),
                    full_path.clone(),
                    extract_model_from_path(&full_path),
                    None,
                ),
                _ if model_mapping_enabled => {
                    let mapping =
                        apply_body_model_mapping(&provider_with_maps, effective_body, &full_path);
                    (
                        mapping.body,
                        mapping.path,
                        mapping.source_model,
                        mapping.target_model,
                    )
                }
                _ => (
                    effective_body.to_vec(),
                    full_path.clone(),
                    extract_model_from_body(effective_body),
                    None,
                ),
            };
            let model_id = target_model.clone().or(source_model.clone());
            // 整流过的这一轮不再回放客户端带回来的私有载荷。
            let replay_key = if rectified {
                translate::NO_REPLAY.to_string()
            } else {
                provider_id.to_string()
            };
            // 转换在模型映射之后做：映射改的是 model 字段，转换才换协议外壳。
            let converted_body = translate_path.and_then(|_| {
                serde_json::from_slice::<Value>(&final_body)
                    .ok()
                    .and_then(|body| {
                        translate::convert_request(
                            protocol,
                            upstream_protocol,
                            &body,
                            &replay_key,
                            translate_max_tokens,
                        )
                    })
                    .and_then(|body| serde_json::to_vec(&body).ok())
            });
            let (final_body, final_path) = match (translate_path, converted_body) {
                (Some(path), Some(body)) => (body, path.to_string()),
                (Some(_), None) => {
                    tracing::warn!(
                        provider_id,
                        provider = %provider_name,
                        "请求体无法转成上游协议，跳过该服务商"
                    );
                    skipped.insert(provider_id);
                    break;
                }
                (None, _) => {
                    // 直通路径：同协议不必转换，但历史里的思考块可能已经失效——整流
                    // 这一轮要把它们全剥掉重试，平时也得剥掉网关自己写进去的 Opaque
                    // 信封，那是上一轮走过转换留下的，原生上游一律验不过。
                    let stale = rectified || translate::has_envelope(&final_body);
                    let mut parsed = stale
                        .then(|| serde_json::from_slice::<Value>(&final_body).ok())
                        .flatten();
                    let mut stripped = None;
                    if let Some(body) = parsed.as_mut() {
                        if translate::strip_thinking(protocol, body, rectified) {
                            stripped = serde_json::to_vec(body).ok();
                        }
                    }
                    (stripped.unwrap_or(final_body), final_path)
                }
            };
            let adapted_headers = translate_path.map(|_| {
                crate::services::proxy::adapt_headers_for_protocol(
                    &headers,
                    upstream_protocol,
                    streaming,
                )
            });
            // 开启脱敏且不走协议转换时，保留客户端 Accept-Encoding 指纹，但过滤网关不支持解压的编码。
            let redaction_headers = (provider_redacts && translate_path.is_none()).then(|| {
                let mut cloned = headers.clone();
                if let Some(filtered) = cloned
                    .get(axum::http::header::ACCEPT_ENCODING)
                    .and_then(|v| v.to_str().ok())
                    .map(redaction::filter_supported_accept_encoding)
                {
                    if let Ok(val) = HeaderValue::from_str(&filtered) {
                        cloned.insert(axum::http::header::ACCEPT_ENCODING, val);
                    }
                }
                cloned
            });
            let upstream_url =
                crate::services::proxy::join_upstream_url(&provider.base_url, &final_path);
            let request = match crate::services::proxy::build_upstream_request(
                &state.http_client,
                provider,
                upstream_protocol,
                &upstream_url,
                adapted_headers
                    .as_ref()
                    .or(redaction_headers.as_ref())
                    .unwrap_or(&headers),
                final_body,
                reqwest::Method::from_bytes(method.as_str().as_bytes())
                    .unwrap_or(reqwest::Method::GET),
            ) {
                Ok(req) => req,
                Err(e) => {
                    tracing::error!(provider_id, error = %e, "Failed to build request");
                    return Err(StatusCode::INTERNAL_SERVER_ERROR);
                }
            };
            // Streaming requests no longer force identity encoding to allow
            // full pass-through. Compressed streams skip prefix inspection.

            let log_info = RequestLogInfo {
                client_headers: Some(client_headers_json.clone()),
                client_body: Some(client_body_str.clone()),
                forward_url: Some(upstream_url.clone()),
                forward_headers: Some(serialize_reqwest_headers(request.headers())),
                forward_body: Some(
                    request
                        .body()
                        .and_then(|body| body.as_bytes())
                        .map(truncate_body)
                        .unwrap_or_default(),
                ),
                ..Default::default()
            };
            let identity = RequestIdentity {
                agent_id: agent.id.clone(),
                profile: provider_profile.clone(),
                protocol,
                upstream_protocol: translate_path.map(|_| upstream_protocol),
                provider_id,
                token_usage_enabled: agent.features.token_usage.enabled,
            };
            let request_log_id = start_request_log(
                &state,
                &identity,
                &provider_name,
                model_id.as_deref(),
                method.as_ref(),
                &raw_full_path,
                Some(&upstream_url),
                source_model.as_deref(),
                target_model.as_deref(),
            )
            .await;

            let result = if streaming {
                handle_streaming_request(
                    request,
                    &state.http_client,
                    &state,
                    provider_id,
                    &provider_name,
                    identity,
                    upstream_protocol,
                    &tool_shapes,
                    unmask_resolver.clone(),
                    model_id.as_deref(),
                    method.as_ref(),
                    &raw_full_path,
                    attempt_start,
                    timeouts.clone(),
                    source_model.as_deref(),
                    target_model.as_deref(),
                    log_info,
                    request_log_id,
                )
                .await
            } else {
                handle_non_streaming_request(
                    request,
                    &state.http_client,
                    &state,
                    provider_id,
                    &provider_name,
                    identity,
                    upstream_protocol,
                    &tool_shapes,
                    unmask_resolver.clone(),
                    model_id.as_deref(),
                    method.as_ref(),
                    &raw_full_path,
                    attempt_start,
                    timeouts.clone(),
                    source_model.as_deref(),
                    target_model.as_deref(),
                    log_info,
                    request_log_id,
                )
                .await
            };

            let mut response = match result {
                Ok(response) => response,
                Err(status) => json_error_response(
                    status,
                    "upstream_error",
                    &crate::tr!("err.proxy.upstream_no_response"),
                ),
            };

            let status_code = response.status().as_u16();
            let mut buffered_error_body: Option<Bytes> = None;
            // 上游拒了历史里的思考块：这些签名/密文只可能是跨上游回放留下的，剥掉
            // 回放再发一次；429 也需要读错误体以区分账单欠费与瞬时限流。
            if (!rectified && is_client_request_error(status_code)) || status_code == 429 {
                let (bytes, buffered) = buffer_error_body(response).await;
                response = buffered;
                if !rectified
                    && is_client_request_error(status_code)
                    && rejects_thinking(&String::from_utf8_lossy(&bytes).to_lowercase())
                {
                    rectified = true;
                    tracing::warn!(
                        provider_id,
                        provider = %provider_name,
                        "上游拒绝历史思考块，剥掉私有载荷回放后重试"
                    );
                    drain_response_body(response).await;
                    continue;
                }
                buffered_error_body = Some(bytes);
            }

            if status_code < 400 {
                return Ok(response);
            }

            let action = classify_upstream_error(
                status_code,
                response.headers(),
                buffered_error_body.as_deref().unwrap_or(&[]),
            );
            match action {
                UpstreamErrorAction::ClientError => {
                    // 客户端错误（400/413/422）：请求本身的问题，换渠道也会被同样拒绝，
                    // 直接回给客户端，不重试也不计入熔断。
                    return Ok(response);
                }
                UpstreamErrorAction::AccountUnusable => {
                    // 401/402/403 或明确余额/账单耗尽的 429：不会自愈，按最小档熔断并切换下一家。
                    tracing::warn!(
                        provider_id,
                        provider = %provider_name,
                        status = %status_code,
                        "Provider authentication/billing error, blacklisting first tier"
                    );
                    if let Some(previous) = last_failure.replace(response) {
                        drain_response_body(previous).await;
                    }
                    skipped.insert(provider_id);
                    blacklist_provider_first_tier(&state, provider_id).await;
                    break;
                }
                UpstreamErrorAction::ModelUnavailable => {
                    // 404 模型不可用：仅对当前 (provider, model) 做内存短时冷却，不误杀整家服务商。
                    tracing::warn!(
                        provider_id,
                        provider = %provider_name,
                        model = ?model_id,
                        status = %status_code,
                        "Provider returned 404, applying model-level cooldown"
                    );
                    if let Some(ref m) = model_id {
                        provider_service::set_provider_model_cooldown(
                            provider_id,
                            m,
                            provider_service::DEFAULT_MODEL_COOLDOWN_SECS,
                        );
                        let payload = serde_json::json!({
                            "type": "provider_model_cooldown",
                            "provider": provider_name,
                            "model": m,
                        });
                        let _ = stats_service::record_system_log_event_dedup(
                            &state.log_db,
                            "provider_model_cooldown",
                            "logs.sysLog.provider_model_cooldown",
                            payload,
                            600,
                        )
                        .await;
                    }
                    if let Some(previous) = last_failure.replace(response) {
                        drain_response_body(previous).await;
                    }
                    skipped.insert(provider_id);
                    break;
                }
                UpstreamErrorAction::RateLimited { retry_after_secs } => {
                    provider_service::set_provider_rate_limit(provider_id, retry_after_secs);
                    let has_other_candidate = ordered_providers[provider_idx + 1..]
                        .iter()
                        .any(|p| !skipped.contains(&p.provider.id));
                    if has_other_candidate {
                        tracing::warn!(
                            provider_id,
                            provider = %provider_name,
                            retry_after_secs,
                            "Provider rate limited, failing over immediately"
                        );
                        if let Some(previous) = last_failure.replace(response) {
                            drain_response_body(previous).await;
                        }
                        skipped.insert(provider_id);
                        break;
                    }
                    if attempt == 0 && retry_after_secs <= 5 {
                        tracing::warn!(
                            provider_id,
                            provider = %provider_name,
                            retry_after_secs,
                            "Last candidate rate limited with short Retry-After, retrying once"
                        );
                        drain_response_body(response).await;
                        tokio::time::sleep(std::time::Duration::from_secs(
                            retry_after_secs.max(1),
                        ))
                        .await;
                        attempt += 1;
                        continue;
                    }
                    if let Some(previous) = last_failure.replace(response) {
                        drain_response_body(previous).await;
                    }
                    break;
                }
                UpstreamErrorAction::TransientFailure => {
                    tracing::warn!(
                        provider_id,
                        provider = %provider_name,
                        status = %status_code,
                        attempt = attempt + 1,
                        "Provider attempt failed"
                    );
                    if let Some(previous) = last_failure.replace(response) {
                        drain_response_body(previous).await;
                    }
                    // 每次失败计入连续失败计数，命中熔断档位即拉黑。
                    record_provider_failure(&state, provider_id).await;
                    attempt += 1;
                }
            }
        }
    }

    Ok(last_failure.unwrap_or_else(|| {
        json_error_response(
            StatusCode::BAD_GATEWAY,
            "upstream_unavailable",
            &crate::tr!("err.proxy.all_providers_failed"),
        )
    }))
}

/// 透传一个不匹配任何协议的请求。
///
/// 只做凭证替换和地址重写：不转换协议、不做模型映射、不解析 token 用量、不写请求日志
/// 和统计，单次尝试不轮转，成功失败都不计入熔断——辅助端点在三方中转上本来就常常没
/// 实现，它答的 404 说明不了这个渠道跑正经请求时的健康状况。
#[allow(clippy::too_many_arguments)]
async fn handle_passthrough_request(
    state: &Arc<AppState>,
    agent_id: &str,
    provider: crate::db::models::Provider,
    upstream_protocol: Protocol,
    method: &axum::http::Method,
    client_headers: &axum::http::HeaderMap,
    body: Body,
    full_path: &str,
) -> Result<Response<Body>, StatusCode> {
    let body_bytes = match read_request_body(
        &state.db,
        &state.log_db,
        agent_id,
        method,
        full_path,
        client_headers,
        body,
        true,
    )
    .await
    {
        Ok(bytes) => bytes,
        Err(resp) => return Ok(resp),
    };

    // 客户端带上来的网关令牌要先归一，否则 x-api-key 会盖掉下面写进去的真实凭证。
    let mut headers = client_headers.clone();
    let mut body_bytes = match decode_inbound_request_body(body_bytes, &mut headers) {
        Ok(bytes) => bytes,
        Err(resp) => return Ok(resp),
    };

    // 对所有非 multipart/二进制的 POST JSON 透传请求统一脱敏，覆盖 /v1/responses/input_tokens、
    // /v1/responses/compact 等辅助端点；mask_request_json 只改已知业务字段，无关端点零改动。
    let is_json_post = *method == axum::http::Method::POST
        && !body_bytes.is_empty()
        && headers
            .get(axum::http::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .map(|ct| {
                let lower = ct.to_ascii_lowercase();
                !lower.contains("multipart/") && !lower.contains("octet-stream")
            })
            .unwrap_or(true);
    let unmask_resolver = if is_json_post {
        let engine = state.redaction.snapshot();
        if engine.is_active_for_provider(&provider.redaction_mode) && engine.has_active_rules() {
            let mut map = redaction::RedactionMap::new();
            if let Ok(mut parsed) = serde_json::from_slice::<Value>(&body_bytes) {
                if redaction::mask_request_json(upstream_protocol, &mut parsed, &engine, &mut map) {
                    if let Ok(serialized) = serde_json::to_vec(&parsed) {
                        body_bytes = serialized;
                    }
                    state.redaction.record_recent(&map);
                }
            }
            let resolver = state.redaction.build_unmask_resolver(&map);
            if resolver.is_some() {
                if let Some(filtered) = headers
                    .get(axum::http::header::ACCEPT_ENCODING)
                    .and_then(|v| v.to_str().ok())
                    .map(redaction::filter_supported_accept_encoding)
                {
                    if let Ok(val) = HeaderValue::from_str(&filtered) {
                        headers.insert(axum::http::header::ACCEPT_ENCODING, val);
                    }
                }
            }
            resolver
        } else {
            None
        }
    } else {
        None
    };

    crate::services::proxy::normalize_anthropic_auth_headers(&mut headers, upstream_protocol);
    let upstream_url = crate::services::proxy::join_upstream_url(&provider.base_url, full_path);
    let request = match crate::services::proxy::build_upstream_request(
        &state.http_client,
        &provider,
        upstream_protocol,
        &upstream_url,
        &headers,
        body_bytes,
        reqwest::Method::from_bytes(method.as_str().as_bytes()).unwrap_or(reqwest::Method::GET),
    ) {
        Ok(request) => request,
        Err(e) => {
            tracing::error!(error = %e, "Failed to build passthrough request");
            return Err(StatusCode::INTERNAL_SERVER_ERROR);
        }
    };

    let timeout = std::time::Duration::from_secs(
        sqlx::query_scalar::<_, i64>("SELECT non_stream_timeout FROM timeout_settings WHERE id = 1")
            .fetch_one(&state.db)
            .await
            .unwrap_or(120)
            .clamp(1, 600) as u64,
    );
    // 辅助端点答的都是一次性 JSON，整读进来原样带回；真流式的路径走不到这里。
    let response = match tokio::time::timeout(timeout, state.http_client.execute(request)).await {
        Ok(Ok(response)) => response,
        Ok(Err(e)) => {
            let reason = crate::tr!("err.proxy.upstream_request_failed", e);
            record_passthrough_failure(
                state,
                agent_id,
                &provider.name,
                method,
                full_path,
                "upstream_request_failed",
                serde_json::json!({ "error": e.to_string() }),
                &reason,
            )
            .await;
            return Ok(json_error_response(
                StatusCode::BAD_GATEWAY,
                "passthrough_failed",
                &reason,
            ));
        }
        Err(_) => {
            record_passthrough_failure(
                state,
                agent_id,
                &provider.name,
                method,
                full_path,
                "request_timeout",
                serde_json::json!({}),
                &crate::tr!("err.proxy.request_timeout"),
            )
            .await;
            return Ok(json_error_response(
                StatusCode::GATEWAY_TIMEOUT,
                "passthrough_timeout",
                &crate::tr!("err.proxy.passthrough_timeout"),
            ));
        }
    };

    let status =
        StatusCode::from_u16(response.status().as_u16()).unwrap_or(StatusCode::BAD_GATEWAY);
    let resp_headers = response.headers().clone();
    let body_bytes = match response.bytes().await {
        Ok(bytes) => bytes,
        Err(e) => {
            let reason = crate::tr!("err.proxy.read_upstream_body_failed", e);
            record_passthrough_failure(
                state,
                agent_id,
                &provider.name,
                method,
                full_path,
                "read_upstream_body_failed",
                serde_json::json!({ "error": e.to_string() }),
                &reason,
            )
            .await;
            return Ok(json_error_response(
                StatusCode::BAD_GATEWAY,
                "passthrough_failed",
                &reason,
            ));
        }
    };

    if !status.is_success() {
        // 上游明确答了就原样带回客户端，只留一条去重日志，方便看出它没实现这个端点。
        record_passthrough_failure(
            state,
            agent_id,
            &provider.name,
            method,
            full_path,
            "upstream_http_status",
            serde_json::json!({ "status": status.as_u16() }),
            &crate::tr!("err.proxy.upstream_http_status", status.as_u16()),
        )
        .await;
    }

    let mut final_body = body_bytes;
    let mut strip_content_encoding = false;
    if status.is_success() {
        if let Some(ref resolver) = unmask_resolver {
            let content_encoding = resp_headers
                .get("content-encoding")
                .and_then(|v| v.to_str().ok());
            let decompressed = maybe_decompress(&final_body, content_encoding);
            if let Ok(mut parsed) = serde_json::from_slice::<Value>(&decompressed) {
                if redaction::unmask_response_json(upstream_protocol, &mut parsed, resolver) {
                    if let Ok(serialized) = serde_json::to_vec(&parsed) {
                        final_body = Bytes::from(serialized);
                        strip_content_encoding = has_body_encoding(content_encoding);
                    }
                }
            }
        }
    }

    let builder = copy_response_headers_filtered(
        Response::builder().status(status),
        &resp_headers,
        strip_content_encoding,
    );
    Ok(builder.body(Body::from(final_body)).unwrap_or_else(|_| {
        json_error_response(
            StatusCode::BAD_GATEWAY,
            "passthrough_failed",
            &crate::tr!("err.proxy.passthrough_build_failed"),
        )
    }))
}

/// 透传失败留一条 1 小时去重的系统日志：成功的透传完全静默，失败的看得见又不刷屏。
/// 窗口比别的诊断长，因为"这家上游没实现这个端点"是个静态事实，知道一次就够了。
#[allow(clippy::too_many_arguments)]
async fn record_passthrough_failure(
    state: &Arc<AppState>,
    agent_id: &str,
    provider_name: &str,
    method: &axum::http::Method,
    full_path: &str,
    reason_code: &str,
    reason_params: serde_json::Value,
    reason_text: &str,
) {
    let payload = serde_json::json!({
        "type": "passthrough_failed",
        "agent_id": agent_id,
        "provider": provider_name,
        "method": method.as_str(),
        "path": full_path,
        "reason_code": reason_code,
        "reason_params": reason_params,
        "reason": reason_text,
    });
    let _ = stats_service::record_system_log_event_dedup(
        &state.log_db,
        "passthrough_failed",
        "logs.sysLog.passthrough_failed",
        payload,
        3600,
    )
    .await;
}

/// The upstream rejected the request itself. Another channel would reject it
/// the same way, so the error goes straight back to the client and must not
/// count against the channel.
fn is_client_request_error(status: u16) -> bool {
    matches!(status, 400 | 413 | 422)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum UpstreamErrorAction {
    ClientError,
    AccountUnusable,
    ModelUnavailable,
    RateLimited { retry_after_secs: u64 },
    TransientFailure,
}

fn parse_retry_after_secs(headers: &axum::http::HeaderMap) -> Option<u64> {
    let raw = headers
        .get(axum::http::header::RETRY_AFTER)
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty())?;
    if let Ok(secs) = raw.parse::<u64>() {
        return Some(secs);
    }
    let dt = chrono::DateTime::parse_from_rfc2822(raw).ok()?;
    let delta = dt.timestamp() - crate::time::now_timestamp();
    Some(delta.max(1) as u64)
}

fn is_billing_exhausted_429(body: &[u8]) -> bool {
    if body.is_empty() {
        return false;
    }
    let lower = String::from_utf8_lossy(body).to_lowercase();
    // 刻意不匹配裸 "quota"：Gemini 每分钟 RPM 限流文案包含 quota 字样。
    const BILLING_PHRASES: &[&str] = &[
        "insufficient_quota",
        "credit balance is too low",
        "credit_balance",
        "insufficient balance",
        "insufficient_balance",
        "balance is not enough",
        "balance_not_enough",
        "billing_not_active",
        "billing hard limit",
        "payment required",
        "account_deactivated",
        "余额不足",
        "额度已用尽",
        "额度不足",
    ];
    BILLING_PHRASES.iter().any(|phrase| lower.contains(phrase))
}

fn classify_upstream_error(
    status_code: u16,
    headers: &axum::http::HeaderMap,
    body: &[u8],
) -> UpstreamErrorAction {
    match status_code {
        401 | 402 | 403 => UpstreamErrorAction::AccountUnusable,
        404 => UpstreamErrorAction::ModelUnavailable,
        429 => {
            if is_billing_exhausted_429(body) {
                UpstreamErrorAction::AccountUnusable
            } else {
                UpstreamErrorAction::RateLimited {
                    retry_after_secs: parse_retry_after_secs(headers).unwrap_or(30),
                }
            }
        }
        400 | 413 | 422 => UpstreamErrorAction::ClientError,
        _ => UpstreamErrorAction::TransientFailure,
    }
}

fn resolve_provider_effective_model(
    provider_with_maps: &crate::services::routing::ProviderWithMaps,
    extracted_model: Option<&str>,
    model_mapping_enabled: bool,
) -> Option<String> {
    let model = extracted_model?;
    if model_mapping_enabled {
        for map in &provider_with_maps.model_maps {
            if crate::services::proxy::wildcard_match(&map.source_model, model) {
                return Some(map.target_model.clone());
            }
        }
    }
    Some(model.to_string())
}

fn partition_providers_by_cooldown<'a>(
    providers: &'a [crate::services::routing::ProviderWithMaps],
    extracted_model: Option<&str>,
    model_mapping_enabled: bool,
) -> Vec<&'a crate::services::routing::ProviderWithMaps> {
    let mut ready = Vec::new();
    let mut rate_limited = Vec::new();
    let mut model_cooled = Vec::new();

    for pwm in providers {
        let pid = pwm.provider.id;
        let eff_model =
            resolve_provider_effective_model(pwm, extracted_model, model_mapping_enabled);
        let model_until = eff_model
            .as_deref()
            .and_then(|m| provider_service::get_provider_model_cooldown_until(pid, m));
        if let Some(until) = model_until {
            model_cooled.push((until, pwm));
            continue;
        }
        if let Some(until) = provider_service::get_provider_rate_limit_until(pid) {
            rate_limited.push((until, pwm));
            continue;
        }
        ready.push(pwm);
    }

    if ready.is_empty() && rate_limited.is_empty() {
        model_cooled.sort_by_key(|(until, _)| *until);
        return model_cooled.into_iter().map(|(_, p)| p).collect();
    }

    rate_limited.sort_by_key(|(until, _)| *until);
    ready.extend(rate_limited.into_iter().map(|(_, p)| p));
    ready
}

/// Whether this channel should no longer receive retries. Disabled, deleted,
/// or currently blacklisted channels are skipped so the next channel can take
/// over without waiting for the original snapshot to exhaust. A read error is
/// treated as unavailable so a failing request always makes progress.
async fn provider_unavailable(db: &sqlx::SqlitePool, provider_id: i64) -> bool {
    let now = crate::time::now_timestamp();
    sqlx::query_as::<_, (i64,)>(
        r#"
        SELECT COUNT(*) FROM providers
        WHERE id = ?
          AND enabled = 1
          AND (blacklisted_until IS NULL OR blacklisted_until <= ?)
        "#,
    )
    .bind(provider_id)
    .bind(now)
    .fetch_one(db)
    .await
    .map_or(true, |(count,)| count == 0)
}

async fn drain_response_body(response: Response<Body>) {
    let _ = axum::body::to_bytes(response.into_body(), 2 * 1024 * 1024).await;
}

/// 上游是不是在抱怨历史里的思考块。只认签名/思考块本身被拒这几种说法，别的 4xx
/// 交给正常的重试与轮转，免得把普通参数错误也当成整流机会。
fn rejects_thinking(message: &str) -> bool {
    const SCENARIOS: [&[&str]; 9] = [
        &["signature", "thinking"],
        &["thought signature"],
        &["must start with a thinking block"],
        &["expected", "thinking", "found", "tool_use"],
        &["signature", "field required"],
        &["signature", "extra inputs are not permitted"],
        &["thinking", "cannot be modified"],
        &["reasoning", "without its required"],
        &["encrypted_content"],
    ];
    SCENARIOS
        .iter()
        .any(|keywords| keywords.iter().all(|keyword| message.contains(keyword)))
}

/// 4xx / 429 的错误体读取出来供分类与整流判定，再原样装回 Response。
async fn buffer_error_body(response: Response<Body>) -> (Bytes, Response<Body>) {
    let (parts, body) = response.into_parts();
    let bytes = match axum::body::to_bytes(body, MAX_ERROR_BODY).await {
        Ok(bytes) => bytes,
        // 读不出来（超限或连接中断）就没法原样装回去了。补一个同状态码的说明体，
        // 不能把空 body 甩给客户端。
        Err(error) => {
            tracing::warn!(status = %parts.status, %error, "读取上游错误响应体失败");
            return (
                Bytes::new(),
                json_error_response(
                    parts.status,
                    "upstream_error",
                    &crate::tr!("err.proxy.read_upstream_error_body_failed"),
                ),
            );
        }
    };
    (bytes.clone(), Response::from_parts(parts, Body::from(bytes)))
}

fn json_error_response(status: StatusCode, error_type: &str, message: &str) -> Response<Body> {
    let body = serde_json::json!({
        "error": {
            "type": error_type,
            "message": message,
        }
    });
    Response::builder()
        .status(status)
        .header("content-type", "application/json")
        .body(Body::from(body.to_string()))
        .expect("valid JSON error response")
}

/// Pass through upstream error response with original body and headers.
/// Used when we want to preserve the upstream's exact error format for Agent compatibility.
fn build_passthrough_error_response(
    status: StatusCode,
    body: &[u8],
    upstream_headers: &reqwest::header::HeaderMap,
) -> Response<Body> {
    let mut builder = Response::builder().status(status);

    // Copy relevant headers from upstream (content-type, content-language, retry-after)
    for (name, value) in upstream_headers.iter() {
        let name_str = name.as_str();
        if name_str.eq_ignore_ascii_case("content-type")
            || name_str.eq_ignore_ascii_case("content-language")
            || name_str.eq_ignore_ascii_case("retry-after")
        {
            if let Ok(header_name) = axum::http::HeaderName::from_bytes(name.as_str().as_bytes()) {
                if let Ok(header_value) = axum::http::HeaderValue::from_bytes(value.as_bytes()) {
                    builder = builder.header(header_name, header_value);
                }
            }
        }
    }

    builder.body(Body::from(body.to_vec())).unwrap_or_else(|_| {
        Response::builder()
            .status(StatusCode::INTERNAL_SERVER_ERROR)
            .body(Body::empty())
            .unwrap()
    })
}

enum StreamStartFailure {
    Timeout,
    Empty,
    Body(String),
    Protocol(String),
}

/// 流式请求失败：结构化错误码 + 渲染文本兜底 + 参数
#[derive(Clone)]
struct StreamFailure {
    code: &'static str,
    message: String,
    params: serde_json::Value,
}

impl StreamFailure {
    fn new(code: &'static str, message: String, params: serde_json::Value) -> Self {
        Self {
            code,
            message,
            params,
        }
    }
}

impl StreamStartFailure {
    fn status(&self) -> StatusCode {
        match self {
            Self::Timeout => StatusCode::GATEWAY_TIMEOUT,
            Self::Empty | Self::Body(_) | Self::Protocol(_) => StatusCode::BAD_GATEWAY,
        }
    }

    fn log_message(&self) -> String {
        match self {
            Self::Timeout => crate::tr!("err.proxy.first_byte_timeout"),
            Self::Empty => crate::tr!("err.proxy.empty_stream"),
            Self::Body(error) => crate::tr!("err.proxy.stream_error", error),
            Self::Protocol(error) => crate::tr!("err.proxy.stream_protocol_error", error),
        }
    }

    /// 结构化错误码（前端按 logErrors.* 词条渲染）
    fn error_code(&self) -> &'static str {
        match self {
            Self::Timeout => "first_byte_timeout",
            Self::Empty => "empty_stream",
            Self::Body(_) => "stream_error",
            Self::Protocol(_) => "stream_protocol_error",
        }
    }

    fn error_params(&self) -> serde_json::Value {
        match self {
            Self::Body(error) | Self::Protocol(error) => serde_json::json!({ "error": error }),
            _ => serde_json::json!({}),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StreamResponseKind {
    Sse,
    Json,
}

struct StreamPrefix {
    chunks: Vec<Bytes>,
    kind: StreamResponseKind,
}

enum StreamPrefixState {
    NeedMore,
    Ready(StreamResponseKind),
    Error(String),
}

fn inspect_stream_prefix(
    protocol: Protocol,
    prefix: &[u8],
    end_of_stream: bool,
    hinted_kind: Option<StreamResponseKind>,
) -> StreamPrefixState {
    // 使用只读游标扫描，避免反复调用时 drain 丢失前序帧状态或错标 `: PING\n\n{json}`。
    let mut cursor = 0usize;
    let mut saw_sse_data = false;
    let mut saw_sse_meta = false;

    while let Some((event_len, delimiter_len)) = find_sse_boundary(&prefix[cursor..]) {
        let event = &prefix[cursor..cursor + event_len];
        cursor += event_len + delimiter_len;
        if event.iter().all(u8::is_ascii_whitespace) {
            continue;
        }
        if let Some(error) = stream_event_error(protocol, event) {
            return StreamPrefixState::Error(error);
        }
        if stream_event_has_data(event) {
            saw_sse_data = true;
        } else if looks_like_sse(event) {
            saw_sse_meta = true;
        }
    }

    let rest = &prefix[cursor..];
    let trim_start = rest
        .iter()
        .position(|b| !b.is_ascii_whitespace())
        .unwrap_or(rest.len());
    let trimmed = &rest[trim_start..];
    if trimmed.is_empty() {
        return if saw_sse_data || (saw_sse_meta && !end_of_stream) {
            StreamPrefixState::Ready(StreamResponseKind::Sse)
        } else {
            StreamPrefixState::NeedMore
        };
    }

    // Some upstreams return a JSON error despite accepting a streaming request.
    // Detect complete JSON without waiting for an SSE delimiter.
    if !looks_like_sse(trimmed) {
        if let Ok(value) = serde_json::from_slice::<Value>(trimmed) {
            if let Some(error) = json_stream_error(protocol, None, &value) {
                return StreamPrefixState::Error(error);
            }
            return StreamPrefixState::Ready(if saw_sse_data || saw_sse_meta {
                StreamResponseKind::Sse
            } else {
                StreamResponseKind::Json
            });
        }
        // Gemini 不带 ?alt=sse 时返回流式 JSON 数组，闭合 `]` 直到流结束才会到达。
        if protocol == Protocol::GeminiGenerateContent
            && trimmed.starts_with(b"[")
            && trimmed
                .windows(b"\"candidates\"".len())
                .any(|w| w == b"\"candidates\"")
        {
            return StreamPrefixState::Ready(StreamResponseKind::Json);
        }
    }

    if is_sse_comment_only_with_newline(trimmed) {
        return if saw_sse_data || !end_of_stream {
            StreamPrefixState::Ready(StreamResponseKind::Sse)
        } else {
            StreamPrefixState::NeedMore
        };
    }

    if looks_like_sse(trimmed) {
        if end_of_stream {
            if let Some(error) = stream_event_error(protocol, trimmed) {
                return StreamPrefixState::Error(error);
            }
            if saw_sse_data || stream_event_has_data(trimmed) {
                return StreamPrefixState::Ready(StreamResponseKind::Sse);
            }
        } else {
            let data = extract_sse_data(trimmed);
            let data_trimmed = data.trim();
            if !data_trimmed.is_empty()
                && (data_trimmed == "[DONE]"
                    || serde_json::from_str::<Value>(data_trimmed).is_ok())
            {
                if let Some(error) = stream_event_error(protocol, trimmed) {
                    return StreamPrefixState::Error(error);
                }
                return StreamPrefixState::Ready(StreamResponseKind::Sse);
            }
            if saw_sse_data {
                return StreamPrefixState::Ready(StreamResponseKind::Sse);
            }
        }
        return StreamPrefixState::NeedMore;
    }

    if saw_sse_data {
        return StreamPrefixState::Ready(StreamResponseKind::Sse);
    }

    if end_of_stream && hinted_kind == Some(StreamResponseKind::Json) {
        return StreamPrefixState::Error(crate::tr!("err.proxy.invalid_json_response"));
    }

    StreamPrefixState::NeedMore
}

fn is_sse_comment_only_with_newline(bytes: &[u8]) -> bool {
    if !bytes.contains(&b'\n') {
        return false;
    }
    let text = String::from_utf8_lossy(bytes);
    let mut saw_comment = false;
    for line in text.lines() {
        let trimmed = line.trim_start();
        if trimmed.is_empty() {
            continue;
        }
        if !trimmed.starts_with(':') {
            return false;
        }
        saw_comment = true;
    }
    saw_comment
}

fn extract_sse_data(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes)
        .lines()
        .filter_map(|line| line.trim_start().strip_prefix("data:"))
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

fn ensure_sse_frame_boundary(bytes: &mut Vec<u8>) {
    if bytes.is_empty() || bytes.ends_with(b"\n\n") || bytes.ends_with(b"\r\n\r\n") {
        return;
    }
    if bytes.ends_with(b"\n") {
        bytes.push(b'\n');
    } else {
        bytes.extend_from_slice(b"\n\n");
    }
}

fn strip_leading_sse_comments(mut body: &[u8]) -> &[u8] {
    loop {
        let start = body
            .iter()
            .position(|b| !b.is_ascii_whitespace())
            .unwrap_or(body.len());
        body = &body[start..];
        if body.starts_with(b":") {
            match body.iter().position(|&b| b == b'\n') {
                Some(pos) => body = &body[pos + 1..],
                None => return b"",
            }
        } else {
            return body;
        }
    }
}

fn stream_kind_from_content_type(content_type: Option<&str>) -> Option<StreamResponseKind> {
    let content_type = content_type?.to_ascii_lowercase();
    if content_type.contains("text/event-stream") {
        Some(StreamResponseKind::Sse)
    } else if content_type.contains("json") {
        Some(StreamResponseKind::Json)
    } else {
        None
    }
}

fn find_sse_boundary(bytes: &[u8]) -> Option<(usize, usize)> {
    for index in 0..bytes.len().saturating_sub(1) {
        if bytes[index] == b'\n' && bytes[index + 1] == b'\n' {
            return Some((index, 2));
        }
        if index + 3 < bytes.len() && &bytes[index..index + 4] == b"\r\n\r\n" {
            return Some((index, 4));
        }
    }
    None
}

fn looks_like_sse(bytes: &[u8]) -> bool {
    let text = String::from_utf8_lossy(bytes);
    text.lines().any(|line| {
        let line = line.trim_start();
        line.starts_with("data:")
            || line.starts_with("event:")
            || line.starts_with("id:")
            || line.starts_with("retry:")
            || line.starts_with(':')
    })
}

fn stream_event_has_data(event: &[u8]) -> bool {
    String::from_utf8_lossy(event).lines().any(|line| {
        line.trim_start()
            .strip_prefix("data:")
            .is_some_and(|data| !data.trim().is_empty())
    })
}

fn stream_event_error(protocol: Protocol, event: &[u8]) -> Option<String> {
    let text = String::from_utf8_lossy(event);
    let event_name = text.lines().find_map(|line| {
        line.trim_start()
            .strip_prefix("event:")
            .map(str::trim)
            .filter(|name| !name.is_empty())
    });
    let data = text
        .lines()
        .filter_map(|line| line.trim_start().strip_prefix("data:"))
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join("\n");
    if let Ok(value) = serde_json::from_str::<Value>(&data) {
        if let Some(error) = json_stream_error(protocol, event_name, &value) {
            return Some(error);
        }
    }
    if event_name.is_some_and(is_error_event_name) {
        Some(if data.is_empty() {
            event_name.unwrap_or("error").to_string()
        } else {
            truncate_stream_error(&data)
        })
    } else {
        None
    }
}

fn json_stream_error(
    protocol: Protocol,
    event_name: Option<&str>,
    value: &Value,
) -> Option<String> {
    if let Some(items) = value.as_array() {
        return items
            .iter()
            .find_map(|item| json_stream_error(protocol, event_name, item));
    }
    let explicit_event_error = event_name.is_some_and(is_error_event_name);
    let value_type = value
        .get("type")
        .and_then(Value::as_str)
        .map(str::to_ascii_lowercase);
    let value_status = value
        .get("status")
        .and_then(Value::as_str)
        .map(str::to_ascii_lowercase);
    let response_status = value
        .get("response")
        .and_then(|response| response.get("status"))
        .and_then(Value::as_str)
        .map(str::to_ascii_lowercase);
    let structured_error = value.get("error").is_some_and(|error| !error.is_null())
        || value_type.as_deref().is_some_and(|kind| {
            kind == "error"
                || kind.ends_with(".error")
                || kind.ends_with(".failed")
                || kind == "failed"
        })
        || (matches!(protocol, Protocol::OpenaiResponses)
            && (value_status.as_deref() == Some("failed")
                || response_status.as_deref() == Some("failed")));
    if !explicit_event_error && !structured_error {
        return None;
    }

    let message = value
        .get("error")
        .and_then(|error| {
            error
                .get("message")
                .and_then(Value::as_str)
                .or_else(|| error.as_str())
        })
        .or_else(|| {
            value
                .get("response")
                .and_then(|response| response.get("error"))
                .and_then(|error| {
                    error
                        .get("message")
                        .and_then(Value::as_str)
                        .or_else(|| error.as_str())
                })
        })
        .or_else(|| value.get("message").and_then(Value::as_str))
        .or_else(|| {
            value
                .get("response")
                .and_then(|response| response.get("message"))
                .and_then(Value::as_str)
        })
        .or_else(|| value.get("detail").and_then(Value::as_str))
        .or_else(|| event_name.filter(|name| !name.is_empty()))
        .unwrap_or("upstream returned a streaming error");
    Some(truncate_stream_error(message))
}

fn is_error_event_name(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    name == "error" || name.contains("error") || name.ends_with(".failed")
}

fn truncate_stream_error(value: &str) -> String {
    value.chars().take(2048).collect()
}

fn response_body_error(protocol: Protocol, body: &[u8]) -> Option<String> {
    let value = serde_json::from_slice::<Value>(body).ok()?;
    json_stream_error(protocol, None, &value)
}

fn upstream_error_message(protocol: Protocol, body: &[u8]) -> String {
    if let Some(message) = response_body_error(protocol, body) {
        return message;
    }
    if let Ok(value) = serde_json::from_slice::<Value>(body) {
        for key in ["message", "detail", "error", "description"] {
            if let Some(message) = value.get(key).and_then(Value::as_str) {
                if !message.trim().is_empty() {
                    return truncate_stream_error(message);
                }
            }
        }
    }
    let text = String::from_utf8_lossy(body);
    let text = text.trim();
    if text.is_empty() {
        crate::tr!("err.proxy.upstream_http_error")
    } else {
        truncate_stream_error(text)
    }
}

fn stream_error_event(protocol: Protocol) -> Bytes {
    stream_error_event_with_message(protocol, &crate::tr!("err.proxy.stream_interrupted"))
}

fn stream_error_event_with_message(protocol: Protocol, message: &str) -> Bytes {
    let body = match protocol {
        Protocol::AnthropicMessages => {
            let payload = serde_json::json!({
                "type": "error",
                "error": {
                    "type": "upstream_stream_error",
                    "message": message,
                }
            });
            format!("event: error\ndata: {}\n\n", payload)
        }
        Protocol::OpenaiResponses => {
            let payload = serde_json::json!({
                "type": "error",
                "code": "upstream_stream_error",
                "message": message,
                "param": serde_json::Value::Null,
                "error": {
                    "type": "upstream_stream_error",
                    "code": "upstream_stream_error",
                    "message": message,
                }
            });
            format!("event: error\ndata: {}\n\n", payload)
        }
        Protocol::OpenaiChat | Protocol::GeminiGenerateContent => {
            let payload = serde_json::json!({
                "type": "error",
                "error": {
                    "type": "upstream_stream_error",
                    "message": message,
                }
            });
            format!("data: {}\n\n", payload)
        }
    };
    Bytes::from(body)
}

/// 若缓冲区头部是一整行空行或 SSE 注释行（以 `\n` 结尾），返回该行含换行符的字节长度。
fn leading_sse_comment_or_blank_line(buffer: &[u8]) -> Option<usize> {
    let nl = buffer.iter().position(|&b| b == b'\n')?;
    let line = buffer[..nl].strip_suffix(b"\r").unwrap_or(&buffer[..nl]);
    let start = line
        .iter()
        .position(|b| !matches!(*b, b' ' | b'\t'))
        .unwrap_or(line.len());
    let trimmed = &line[start..];
    (trimmed.is_empty() || trimmed.starts_with(b":")).then_some(nl + 1)
}

/// Drain complete SSE events from a rolling buffer. Incomplete events stay in
/// the buffer so an error split across network chunks is still recognized.
fn drain_sse_events(
    buffer: &mut Vec<u8>,
    protocol: Protocol,
    mut unmasker: Option<&mut redaction::SseUnmasker>,
) -> (Bytes, Option<String>) {
    const MAX_PENDING_EVENT_BYTES: usize = 10 * 1024 * 1024;
    let mut output = Vec::new();
    let mut error_message = None;

    while let Some((event_len, delimiter_len)) = find_sse_boundary(buffer) {
        let event_end = event_len + delimiter_len;
        let event: Vec<u8> = buffer.drain(..event_end).collect();
        if let Some(message) = stream_event_error(protocol, &event[..event_len]) {
            error_message = Some(message);
            output.extend_from_slice(&event);
            buffer.clear();
            break;
        }
        if let Some(unmasker) = unmasker.as_deref_mut() {
            output.extend_from_slice(&unmasker.process_event(&event));
        } else {
            output.extend_from_slice(&event);
        }
    }

    // 双换行循环结束后再剥离单换行保活注释/空行，避免破坏 `: ping1\n\n` + `: ping2\n`。
    if error_message.is_none() {
        while let Some(line_len) = leading_sse_comment_or_blank_line(buffer) {
            let line: Vec<u8> = buffer.drain(..line_len).collect();
            output.extend_from_slice(&line);
        }
    }

    // A malformed or unusually large event must not hold the stream forever.
    if error_message.is_none() && buffer.len() > MAX_PENDING_EVENT_BYTES {
        output.extend_from_slice(buffer);
        buffer.clear();
    }

    (Bytes::from(output), error_message)
}

async fn record_provider_failure(state: &Arc<AppState>, provider_id: i64) {
    if let Ok((was_blacklisted, provider_name)) =
        provider_service::record_failure(&state.db, provider_id).await
    {
        if was_blacklisted {
            let _ = stats_service::record_system_log_event(
                &state.log_db,
                "provider_blacklisted",
                "logs.sysLog.provider_blacklisted",
                serde_json::json!({ "provider": provider_name }),
            )
            .await;
        }
        emit_provider_health_event(state, provider_id).await;
    }
}

/// 401/403/404 用：凭证/资源错误直接按最小档熔断。
async fn blacklist_provider_first_tier(state: &Arc<AppState>, provider_id: i64) {
    if let Ok((was_blacklisted, provider_name)) =
        provider_service::blacklist_first_tier(&state.db, provider_id).await
    {
        if was_blacklisted {
            let _ = stats_service::record_system_log_event(
                &state.log_db,
                "provider_blacklisted",
                "logs.sysLog.provider_blacklisted_credentials",
                serde_json::json!({ "provider": provider_name }),
            )
            .await;
        }
        emit_provider_health_event(state, provider_id).await;
    }
}

async fn record_provider_success(state: &Arc<AppState>, provider_id: i64, provider_name: &str) {
    if let Ok(had_failures) = provider_service::record_success(&state.db, provider_id).await {
        if had_failures {
            let _ = stats_service::record_system_log_event(
                &state.log_db,
                "provider_recovered",
                "logs.sysLog.provider_recovered",
                serde_json::json!({ "provider": provider_name }),
            )
            .await;
            emit_provider_health_event(state, provider_id).await;
        }
    }
}

/// 把服务商当前的熔断状态推给前端，让服务商页无需切页就能刷新状态。
async fn emit_provider_health_event(state: &Arc<AppState>, provider_id: i64) {
    let row = sqlx::query_as::<_, (i64, Option<i64>)>(
        "SELECT consecutive_failures, blacklisted_until FROM providers WHERE id = ?",
    )
    .bind(provider_id)
    .fetch_optional(&state.db)
    .await;

    if let Ok(Some((failures, blacklisted_until))) = row {
        let event = ProviderHealthEvent::new(provider_id, failures, blacklisted_until);
        if let Err(e) = state.app_handle.emit(PROVIDER_HEALTH_EVENT, event) {
            tracing::error!(error = %e, "Failed to emit provider health event");
        }
    }
}

async fn read_stream_prefix<S>(
    byte_stream: &mut S,
    protocol: Protocol,
    response_encoded: bool,
    content_type: Option<&str>,
    timeout: std::time::Duration,
) -> Result<StreamPrefix, StreamStartFailure>
where
    S: Stream<Item = std::io::Result<Bytes>> + Unpin,
{
    const MAX_PREFIX_BYTES: usize = 1024 * 1024;
    let deadline = Instant::now() + timeout;
    let mut chunks = Vec::new();
    let mut prefix = Vec::new();
    let hinted_kind = stream_kind_from_content_type(content_type);

    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err(StreamStartFailure::Timeout);
        }
        let chunk = match tokio::time::timeout(remaining, byte_stream.next()).await {
            Ok(Some(Ok(chunk))) => chunk,
            Ok(Some(Err(error))) => {
                return Err(StreamStartFailure::Body(error.to_string()));
            }
            Ok(None) => {
                return match inspect_stream_prefix(protocol, &prefix, true, hinted_kind) {
                    StreamPrefixState::Ready(kind) => Ok(StreamPrefix { chunks, kind }),
                    StreamPrefixState::Error(error) => Err(StreamStartFailure::Protocol(error)),
                    StreamPrefixState::NeedMore if prefix.iter().all(u8::is_ascii_whitespace) => {
                        Err(StreamStartFailure::Empty)
                    }
                    StreamPrefixState::NeedMore => Err(StreamStartFailure::Protocol(crate::tr!(
                        "err.proxy.stream_ended_before_event"
                    ))),
                };
            }
            Err(_) => return Err(StreamStartFailure::Timeout),
        };
        if chunk.is_empty() {
            continue;
        }

        prefix.extend_from_slice(&chunk);
        chunks.push(chunk);
        if response_encoded || prefix.len() >= MAX_PREFIX_BYTES {
            return Ok(StreamPrefix {
                chunks,
                kind: hinted_kind.unwrap_or(StreamResponseKind::Sse),
            });
        }

        match inspect_stream_prefix(protocol, &prefix, false, hinted_kind) {
            StreamPrefixState::Ready(kind) => return Ok(StreamPrefix { chunks, kind }),
            StreamPrefixState::Error(error) => return Err(StreamStartFailure::Protocol(error)),
            StreamPrefixState::NeedMore => {}
        }
    }
}

/// 上游 SSE -> 客户端协议 SSE。原始上游字节顺带收进 `collected`，日志里的「服务商
/// 响应体」记的是上游真正发的内容，不是转换后的。`completed` 记录上游是否正常 EOF，
/// 非正常结束（传输错误/超时）不补完成事件，避免把截断流伪造成完整响应。
fn translated_stream<S>(
    upstream: S,
    upstream_protocol: Protocol,
    mut translator: translate::StreamTranslator,
    collected: Arc<Mutex<Vec<Bytes>>>,
    truncated: Arc<Mutex<bool>>,
    completed: Arc<Mutex<bool>>,
) -> impl Stream<Item = std::io::Result<Bytes>>
where
    S: Stream<Item = std::io::Result<Bytes>> + Send + 'static,
{
    async_stream::stream! {
        let mut upstream = Box::pin(upstream);
        let mut collected_bytes = 0usize;
        while let Some(item) = upstream.next().await {
            let chunk = match item {
                Ok(chunk) => chunk,
                Err(error) => {
                    yield Err(error);
                    return;
                }
            };
            if collected_bytes < MAX_BODY_LOG {
                let to_collect = chunk.len().min(MAX_BODY_LOG - collected_bytes);
                if to_collect > 0 {
                    collected.lock().await.push(chunk.slice(..to_collect));
                    collected_bytes += to_collect;
                }
                if to_collect < chunk.len() {
                    *truncated.lock().await = true;
                }
            } else {
                *truncated.lock().await = true;
            }
            let output = translator.push(&chunk);
            if !output.is_empty() {
                yield Ok(Bytes::from(output));
            }
        }
        // 请求写了 stream，上游却把一整块 JSON 当响应回来（兼容端点很常见）。转换器
        // 会把它摊成流式事件，错误体也一样会被摊成「空内容 + 正常结束」，客户端和
        // 网关双双当成功。所以先按**上游**协议判错，口径与非流式、透传两条路径共用
        // 同一个 response_body_error。判出错误就发错误事件，首包检查会据此判失败并
        // 切下一个服务商。判错只喂还没被当成 SSE 帧吃掉的那一段：上游先发过保活注释
        // 的话，整条流的字节拼起来不是合法 JSON，判错会整个漏掉。
        let pending_error = translator
            .pending_body()
            .and_then(|body| response_body_error(upstream_protocol, body));
        if let Some(message) = pending_error {
            let message = crate::tr!("err.proxy.upstream_response_error", message);
            tracing::warn!(error = %message, "Upstream returned a structured error body on a streaming request");
            let frame = translator.error(&message);
            if !frame.is_empty() {
                yield Ok(Bytes::from(frame));
            }
            return;
        }
        // 上游流干净结束才补完成事件并标记 completed，中途传输错误已经走 Err 分支
        // 提前返回了，不会走到这里。
        let tail = translator.finish();
        if !tail.is_empty() {
            yield Ok(Bytes::from(tail));
        }
        *completed.lock().await = true;
    }
}

fn serialize_headers(headers: &axum::http::HeaderMap) -> String {
    let map: std::collections::HashMap<String, String> = headers
        .iter()
        .filter_map(|(k, v)| {
            let key = k.as_str().to_lowercase();
            v.to_str().ok().map(|v| (key, v.to_string()))
        })
        .collect();
    serde_json::to_string(&map).unwrap_or_default()
}

fn serialize_reqwest_headers(headers: &reqwest::header::HeaderMap) -> String {
    let map: std::collections::HashMap<String, String> = headers
        .iter()
        .filter_map(|(k, v)| {
            let key = k.as_str().to_lowercase();
            v.to_str().ok().map(|v| (key, v.to_string()))
        })
        .collect();
    serde_json::to_string(&map).unwrap_or_default()
}

fn copy_response_headers_filtered(
    mut builder: axum::http::response::Builder,
    headers: &reqwest::header::HeaderMap,
    strip_content_encoding: bool,
) -> axum::http::response::Builder {
    for (name, value) in headers.iter() {
        if RESPONSE_FILTERED_HEADERS
            .iter()
            .any(|h| name.as_str().eq_ignore_ascii_case(h))
        {
            continue;
        }
        if strip_content_encoding && name.as_str().eq_ignore_ascii_case("content-encoding") {
            continue;
        }

        if let Ok(header_name) = axum::http::HeaderName::from_bytes(name.as_str().as_bytes()) {
            if let Ok(header_value) = axum::http::HeaderValue::from_bytes(value.as_bytes()) {
                builder = builder.header(header_name, header_value);
            }
        }
    }

    builder
}

/// 转换模式下上游的 content-type / content-length / content-encoding 都已经不成立，
/// 不能整份照抄；但限流与追踪类的头对客户端有用（Claude Code 靠 retry-after 决定
/// 退避），按前缀挑出来带上。
fn copy_metadata_headers(
    mut builder: axum::http::response::Builder,
    headers: &reqwest::header::HeaderMap,
) -> axum::http::response::Builder {
    const KEPT: [&str; 5] = [
        "retry-after",
        "x-ratelimit-",
        "anthropic-ratelimit-",
        "x-request-id",
        "request-id",
    ];
    for (name, value) in headers.iter() {
        let name = name.as_str();
        if !KEPT
            .iter()
            .any(|kept| name.len() >= kept.len() && name[..kept.len()].eq_ignore_ascii_case(kept))
        {
            continue;
        }
        if let Ok(header_value) = axum::http::HeaderValue::from_bytes(value.as_bytes()) {
            if let Ok(header_name) = axum::http::HeaderName::from_bytes(name.as_bytes()) {
                builder = builder.header(header_name, header_value);
            }
        }
    }
    builder
}

/// Maximum body size to store in logs (2MB)
const MAX_LOG_BODY_SIZE: usize = 2 * 1024 * 1024;

fn truncate_body(body: &[u8]) -> String {
    if body.len() <= MAX_LOG_BODY_SIZE {
        String::from_utf8_lossy(body).into_owned()
    } else {
        let mut s = String::from_utf8_lossy(&body[..MAX_LOG_BODY_SIZE]).into_owned();
        s.push_str("\n\n[body truncated at 2MB]");
        s
    }
}

fn maybe_decompress(body: &[u8], content_encoding: Option<&str>) -> Vec<u8> {
    try_decompress(body, content_encoding).unwrap_or_else(|| body.to_vec())
}

fn try_decompress(body: &[u8], content_encoding: Option<&str>) -> Option<Vec<u8>> {
    let Some(content_encoding) = content_encoding else {
        return Some(body.to_vec());
    };

    let encodings: Vec<String> = content_encoding
        .split(',')
        .map(|encoding| encoding.trim().to_lowercase())
        .filter(|encoding| !encoding.is_empty() && encoding != "identity")
        .collect();
    if encodings.is_empty() {
        return Some(body.to_vec());
    }

    let mut current = body.to_vec();
    for encoding in encodings.iter().rev() {
        current = decode_body(&current, encoding)?;
    }

    Some(current)
}

fn has_body_encoding(content_encoding: Option<&str>) -> bool {
    content_encoding
        .map(|value| {
            value.split(',').any(|encoding| {
                let encoding = encoding.trim();
                !encoding.is_empty() && !encoding.eq_ignore_ascii_case("identity")
            })
        })
        .unwrap_or(false)
}

fn is_supported_body_encoding(encoding: &str) -> bool {
    matches!(encoding, "gzip" | "x-gzip" | "deflate" | "br" | "zstd" | "zst")
}

#[derive(Debug, PartialEq, Eq)]
enum ReadRequestBodyError {
    TooLarge,
    ReadFailed(String),
}

fn is_length_limit_error(err: &(dyn std::error::Error + 'static)) -> bool {
    let mut current: Option<&(dyn std::error::Error + 'static)> = Some(err);
    while let Some(source) = current {
        if source.is::<http_body_util::LengthLimitError>() {
            return true;
        }
        current = source.source();
    }
    false
}

async fn collect_request_body(body: Body, limit_bytes: usize) -> Result<Vec<u8>, ReadRequestBodyError> {
    match axum::body::to_bytes(body, limit_bytes).await {
        Ok(bytes) => Ok(bytes.to_vec()),
        Err(err) if is_length_limit_error(&err) => Err(ReadRequestBodyError::TooLarge),
        Err(err) => Err(ReadRequestBodyError::ReadFailed(err.to_string())),
    }
}

fn request_body_error_response(err: &ReadRequestBodyError, limit_mb: i64) -> Response<Body> {
    match err {
        ReadRequestBodyError::TooLarge => json_error_response(
            StatusCode::PAYLOAD_TOO_LARGE,
            "request_body_too_large",
            &crate::tr!("err.proxy.request_body_too_large", limit_mb),
        ),
        ReadRequestBodyError::ReadFailed(error) => json_error_response(
            StatusCode::BAD_REQUEST,
            "request_body_read_failed",
            &crate::tr!("err.proxy.request_body_read_failed", error),
        ),
    }
}

async fn load_max_request_body_mb(db: &sqlx::SqlitePool) -> i64 {
    let raw = sqlx::query_scalar::<_, i64>(
        "SELECT max_request_body_mb FROM gateway_settings WHERE id = 1",
    )
    .fetch_one(db)
    .await
    .unwrap_or(crate::config::DEFAULT_MAX_REQUEST_BODY_MB);
    crate::config::clamp_max_request_body_mb(raw)
}

#[allow(clippy::too_many_arguments)]
async fn read_request_body(
    db: &sqlx::SqlitePool,
    log_db: &sqlx::SqlitePool,
    agent_id: &str,
    method: &axum::http::Method,
    full_path: &str,
    headers: &axum::http::HeaderMap,
    body: Body,
    passthrough: bool,
) -> Result<Vec<u8>, Response<Body>> {
    let limit_mb = load_max_request_body_mb(db).await;
    let limit_bytes = (limit_mb as usize).saturating_mul(1024 * 1024);
    let content_length = headers
        .get(axum::http::header::CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.trim().parse::<u64>().ok());

    match collect_request_body(body, limit_bytes).await {
        Ok(bytes) => Ok(bytes),
        Err(err @ ReadRequestBodyError::TooLarge) => {
            tracing::warn!(
                agent_id = agent_id,
                method = %method,
                path = full_path,
                passthrough = passthrough,
                limit_mb = limit_mb,
                content_length = ?content_length,
                "Request body exceeded gateway size limit"
            );
            let mut payload = serde_json::json!({
                "agent_id": agent_id,
                "method": method.as_str(),
                "path": full_path,
                "limit_mb": limit_mb,
            });
            if let Some(len) = content_length {
                payload["content_length"] = serde_json::json!(len);
            }
            let _ = stats_service::record_system_log_event(
                log_db,
                "request_body_too_large",
                "logs.sysLog.request_body_too_large",
                payload,
            )
            .await;
            Err(request_body_error_response(&err, limit_mb))
        }
        Err(ref err @ ReadRequestBodyError::ReadFailed(ref reason)) => {
            tracing::error!(
                agent_id = agent_id,
                method = %method,
                path = full_path,
                passthrough = passthrough,
                error = %reason,
                "Failed to read request body"
            );
            Err(request_body_error_response(&err, limit_mb))
        }
    }
}

fn decode_inbound_request_body(
    body_bytes: Vec<u8>,
    headers: &mut axum::http::HeaderMap,
) -> Result<Vec<u8>, Response<Body>> {
    let content_encoding = headers
        .get(axum::http::header::CONTENT_ENCODING)
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);
    if !has_body_encoding(content_encoding.as_deref()) {
        return Ok(body_bytes);
    }

    if let Some(raw) = content_encoding.as_deref() {
        for encoding in raw
            .split(',')
            .map(|s| s.trim().to_ascii_lowercase())
            .filter(|s| !s.is_empty() && s != "identity")
        {
            if !is_supported_body_encoding(&encoding) {
                return Err(json_error_response(
                    StatusCode::UNSUPPORTED_MEDIA_TYPE,
                    "unsupported_content_encoding",
                    &format!("Unsupported Content-Encoding: {}", encoding),
                ));
            }
        }
    }

    let decoded = if body_bytes.is_empty() {
        body_bytes
    } else {
        match try_decompress(&body_bytes, content_encoding.as_deref()) {
            Some(bytes) => bytes,
            None => {
                return Err(json_error_response(
                    StatusCode::BAD_REQUEST,
                    "invalid_compressed_body",
                    "Failed to decompress request body",
                ));
            }
        }
    };
    headers.remove(axum::http::header::CONTENT_ENCODING);
    Ok(decoded)
}

fn decode_body(body: &[u8], encoding: &str) -> Option<Vec<u8>> {
    match encoding {
        "gzip" | "x-gzip" => read_all(MultiGzDecoder::new(body)),
        "deflate" => {
            read_all(ZlibDecoder::new(body)).or_else(|| read_all(DeflateDecoder::new(body)))
        }
        "br" => read_all(brotli::Decompressor::new(body, 4096)),
        "zstd" | "zst" => zstd::decode_all(body).ok(),
        _ => None,
    }
}

fn read_all<R: Read>(mut reader: R) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    reader.read_to_end(&mut out).ok().map(|_| out)
}

fn parse_streaming_usage_chunk(
    buffer: &mut String,
    chunk: &[u8],
    protocol: Protocol,
    usage: &mut TokenUsage,
) -> bool {
    const MAX_SSE_LINE_BUFFER: usize = 10 * 1024 * 1024;
    let mut stream_completed = false;

    buffer.push_str(&String::from_utf8_lossy(chunk));
    while let Some(pos) = buffer.find('\n') {
        let mut line: String = buffer.drain(..=pos).collect();
        if line.ends_with('\n') {
            line.pop();
        }
        if line.ends_with('\r') {
            line.pop();
        }
        stream_completed |= is_stream_completion_line(&line, protocol);
        parse_streaming_token_usage(&line, protocol, usage);
    }

    if buffer.len() > MAX_SSE_LINE_BUFFER {
        tracing::warn!(
            "[{}] SSE line exceeded {} bytes before newline; dropping buffered line, token usage in this event may be missed",
            protocol,
            MAX_SSE_LINE_BUFFER
        );
        buffer.clear();
    }

    stream_completed
}

fn parse_streaming_usage_body(body: &[u8], protocol: Protocol) -> TokenUsage {
    let mut usage = TokenUsage::default();
    let mut buffer = String::new();
    let _ = parse_streaming_usage_chunk(&mut buffer, body, protocol, &mut usage);
    if !buffer.is_empty() {
        let line = buffer.trim_end_matches('\r');
        parse_streaming_token_usage(line, protocol, &mut usage);
    }
    usage
}

fn streaming_body_log_text(body: &[u8], limit: usize, truncated: bool) -> String {
    let log_len = body.len().min(limit);
    let mut body_str = String::from_utf8_lossy(&body[..log_len]).into_owned();
    if truncated || body.len() > limit {
        body_str.push_str("\n\n[response body truncated at 10MB]");
    }
    body_str
}

async fn handle_streaming_request(
    request: reqwest::Request,
    client: &reqwest::Client,
    state: &Arc<AppState>,
    provider_id: i64,
    provider_name: &str,
    identity: RequestIdentity,
    upstream_protocol: Protocol,
    tool_shapes: &translate::ToolShapes,
    unmask_resolver: Option<Arc<redaction::UnmaskResolver>>,
    model_id: Option<&str>,
    client_method: &str,
    client_path: &str,
    start_time: Instant,
    timeouts: TimeoutConfig,
    source_model: Option<&str>,
    target_model: Option<&str>,
    mut log_info: RequestLogInfo,
    request_log_id: Option<i64>,
) -> Result<Response<Body>, StatusCode> {
    let protocol = identity.protocol;
    let translating = translate::can_translate(protocol, upstream_protocol);
    let cancel_guard = RequestLogCancelGuard::new(state, request_log_id, start_time);

    // Send request with timeout for first byte
    let response =
        match tokio::time::timeout(timeouts.first_byte_timeout, client.execute(request)).await {
            Ok(Ok(resp)) => resp,
            Ok(Err(e)) => {
                tracing::error!(error = %e, "Upstream request failed");
                log_info.set_gateway_error(
                    "upstream_request_failed",
                    crate::tr!("err.proxy.upstream_request_failed", e),
                    serde_json::json!({ "error": e.to_string() }),
                );
                let elapsed = start_time.elapsed().as_millis() as i64;
                record_request_stats(
                    state,
                    &identity,
                    provider_name,
                    model_id,
                    None,
                    elapsed,
                    elapsed,
                    TokenUsage::default(),
                    client_method,
                    client_path,
                    source_model,
                    target_model,
                    Some(log_info),
                    request_log_id,
                )
                .await;
                if let Some(guard) = &cancel_guard {
                    guard.disarm();
                }
                return Ok(json_error_response(
                    StatusCode::BAD_GATEWAY,
                    "upstream_error",
                    &crate::tr!("err.proxy.upstream_request_failed", e),
                ));
            }
            Err(_) => {
                tracing::error!("First byte timeout");
                log_info.set_gateway_error(
                    "first_byte_timeout",
                    crate::tr!("err.proxy.first_byte_timeout"),
                    serde_json::json!({}),
                );
                let elapsed = start_time.elapsed().as_millis() as i64;
                record_request_stats(
                    state,
                    &identity,
                    provider_name,
                    model_id,
                    None,
                    elapsed,
                    elapsed,
                    TokenUsage::default(),
                    client_method,
                    client_path,
                    source_model,
                    target_model,
                    Some(log_info),
                    request_log_id,
                )
                .await;
                if let Some(guard) = &cancel_guard {
                    guard.disarm();
                }
                return Ok(json_error_response(
                    StatusCode::GATEWAY_TIMEOUT,
                    "upstream_timeout",
                    &crate::tr!("err.proxy.first_byte_timeout"),
                ));
            }
        };

    let status = response.status();
    let resp_headers = response.headers().clone();

    // Store provider response info
    log_info.provider_headers = Some(serialize_reqwest_headers(&resp_headers));

    if !status.is_success() {
        let error_body =
            match tokio::time::timeout(timeouts.first_byte_timeout, response.bytes()).await {
                Ok(Ok(body)) => maybe_decompress(
                    &body,
                    resp_headers
                        .get("content-encoding")
                        .and_then(|value| value.to_str().ok()),
                ),
                Ok(Err(error)) => {
                    crate::tr!("err.proxy.read_upstream_error_response_failed", error).into_bytes()
                }
                Err(_) => crate::tr!("err.proxy.read_upstream_error_response_timeout").into_bytes(),
            };
        let message = upstream_error_message(upstream_protocol, &error_body);
        tracing::warn!(
            provider_id,
            provider = provider_name,
            status = %status,
            error = %message,
            "Upstream returned an HTTP error before streaming started"
        );
        log_info.provider_body = Some(truncate_body(&error_body));
        log_info.set_upstream_error(message.clone());
        let elapsed = start_time.elapsed().as_millis() as i64;
        record_request_stats(
            state,
            &identity,
            provider_name,
            model_id,
            Some(status.as_u16()),
            elapsed,
            elapsed,
            TokenUsage::default(),
            client_method,
            client_path,
            source_model,
            target_model,
            Some(log_info),
            request_log_id,
        )
        .await;
        if let Some(guard) = &cancel_guard {
            guard.disarm();
        }
        // Pass through real HTTP errors with original status and body
        return Ok(build_passthrough_error_response(
            status,
            &error_body,
            &resp_headers,
        ));
    }

    // 响应体收集缓冲：转换模式下由 translated_stream 填原始上游字节，其余情况在下面
    // 的流循环里填规整后的输出。
    let collected_chunks = Arc::new(Mutex::new(Vec::<Bytes>::new()));
    let body_truncated_flag = Arc::new(Mutex::new(false));

    let content_encoding_header = resp_headers
        .get("content-encoding")
        .and_then(|value| value.to_str().ok());
    let upstream_encoded = has_body_encoding(content_encoding_header);
    let needs_plaintext_stream = translating || unmask_resolver.is_some();
    let (decoded_upstream, decompressed_in_gateway) = if upstream_encoded {
        match redaction::decompress_response_stream(
            response.bytes_stream(),
            content_encoding_header,
        ) {
            Ok(pair) => pair,
            Err((raw_stream, unsupported)) => {
                if needs_plaintext_stream {
                    let message = crate::tr!("err.proxy.compressed_stream");
                    tracing::warn!(
                        provider_id,
                        provider = provider_name,
                        encoding = %unsupported,
                        error = %message,
                        "Unsupported compressed upstream stream"
                    );
                    log_info.set_gateway_error(
                        "compressed_stream",
                        message.clone(),
                        serde_json::json!({ "encoding": unsupported }),
                    );
                    let elapsed = start_time.elapsed().as_millis() as i64;
                    record_request_stats(
                        state,
                        &identity,
                        provider_name,
                        model_id,
                        Some(StatusCode::BAD_GATEWAY.as_u16()),
                        elapsed,
                        elapsed,
                        TokenUsage::default(),
                        client_method,
                        client_path,
                        source_model,
                        target_model,
                        Some(log_info),
                        request_log_id,
                    )
                    .await;
                    if let Some(guard) = &cancel_guard {
                        guard.disarm();
                    }
                    return Ok(json_error_response(
                        StatusCode::BAD_GATEWAY,
                        "compressed_stream",
                        &message,
                    ));
                }
                tracing::debug!(
                    provider_id,
                    provider = provider_name,
                    encoding = %unsupported,
                    "Unsupported streaming encoding on passthrough, forwarding compressed bytes"
                );
                let mapped: std::pin::Pin<Box<dyn Stream<Item = std::io::Result<Bytes>> + Send>> =
                    Box::pin(raw_stream.map(|item| item.map_err(std::io::Error::other)));
                (mapped, false)
            }
        }
    } else {
        let mapped: std::pin::Pin<
            Box<dyn Stream<Item = std::io::Result<Bytes>> + Send>,
        > = Box::pin(
            response
                .bytes_stream()
                .map(|item| item.map_err(std::io::Error::other)),
        );
        (mapped, false)
    };
    let response_encoded = upstream_encoded && !decompressed_in_gateway;
    let content_type = if translating {
        Some("text/event-stream")
    } else {
        resp_headers
            .get("content-type")
            .and_then(|value| value.to_str().ok())
    };
    let translator = if translating {
        // 上游标识：客户端回传的私有载荷只在原路回到同一个服务商时才回放。
        translate::StreamTranslator::new(
            upstream_protocol,
            protocol,
            &provider_id.to_string(),
            tool_shapes,
        )
    } else {
        None
    };
    // 转换流需要跟踪上游是否真正完成，免得截断时伪造完成事件。
    let stream_really_completed = Arc::new(Mutex::new(false));
    let stream_really_completed_for_check = stream_really_completed.clone();
    let mut byte_stream: std::pin::Pin<
        Box<dyn Stream<Item = std::io::Result<Bytes>> + Send>,
    > = match translator {
        Some(translator) => Box::pin(translated_stream(
            decoded_upstream,
            upstream_protocol,
            translator,
            collected_chunks.clone(),
            body_truncated_flag.clone(),
            stream_really_completed.clone(),
        )),
        None => decoded_upstream,
    };
    let prefetched = if status.is_success() {
        match read_stream_prefix(
            &mut byte_stream,
            protocol,
            response_encoded,
            content_type,
            timeouts.first_byte_timeout,
        )
        .await
        {
            Ok(chunks) => chunks,
            Err(failure) => {
                let failure_status = failure.status();
                let message = failure.log_message();
                tracing::warn!(provider_id, provider = provider_name, error = %message, "Upstream stream failed before the client response started");
                log_info.set_gateway_error(
                    failure.error_code(),
                    message.clone(),
                    failure.error_params(),
                );
                let elapsed = start_time.elapsed().as_millis() as i64;
                record_request_stats(
                    state,
                    &identity,
                    provider_name,
                    model_id,
                    Some(failure_status.as_u16()),
                    elapsed,
                    elapsed,
                    TokenUsage::default(),
                    client_method,
                    client_path,
                    source_model,
                    target_model,
                    Some(log_info),
                    request_log_id,
                )
                .await;
                if let Some(guard) = &cancel_guard {
                    guard.disarm();
                }
                // Stream prefix error: gateway-generated JSON with 502/504
                return Ok(json_error_response(
                    failure_status,
                    "upstream_stream_error",
                    &message,
                ));
            }
        }
    } else {
        StreamPrefix {
            chunks: Vec::new(),
            kind: stream_kind_from_content_type(content_type).unwrap_or(StreamResponseKind::Sse),
        }
    };
    let StreamPrefix {
        chunks: prefetched_chunks,
        kind: stream_kind,
    } = prefetched;

    let first_byte_fallback_ms = start_time.elapsed().as_millis() as i64;
    if let Some(guard) = &cancel_guard {
        guard.set_first_byte_ms(first_byte_fallback_ms);
    }

    // Build response headers
    let mut builder =
        Response::builder().status(StatusCode::from_u16(status.as_u16()).unwrap_or(StatusCode::OK));

    // 转换后上游的 content-type / content-length 已经不成立，只给必要的头，另外把
    // 限流与追踪类的头挑出来带上；网关已实时解压时必须去掉 content-encoding。
    builder = if translating {
        copy_metadata_headers(builder, &resp_headers)
            .header("content-type", "text/event-stream")
            .header("cache-control", "no-cache")
    } else {
        copy_response_headers_filtered(builder, &resp_headers, decompressed_in_gateway)
    };

    // Create streaming body
    let is_success = status.is_success();

    let collected_chunks_for_stream = collected_chunks.clone();
    let stream_usage = Arc::new(Mutex::new(TokenUsage::default()));
    let stream_usage_for_stream = stream_usage.clone();
    let body_truncated_flag_for_stream = body_truncated_flag.clone();
    let idle_timeout_flag = Arc::new(Mutex::new(false));
    let idle_timeout_flag_for_stream = idle_timeout_flag.clone();
    let stream_failure = Arc::new(Mutex::new(None::<StreamFailure>));
    let stream_failure_for_stream = stream_failure.clone();
    let stream_completed = Arc::new(AtomicBool::new(false));
    let stream_completed_for_stream = stream_completed.clone();
    let first_chunk_ms = Arc::new(Mutex::new(None::<i64>));
    let first_chunk_ms_for_stream = first_chunk_ms.clone();
    let first_byte_log_state = state.clone();
    let first_byte_log_id = request_log_id;
    // 创建channel用于通知stream结束
    let (stream_end_tx, mut stream_end_rx) = mpsc::channel::<()>(1);

    let stream_unmask_resolver = unmask_resolver.clone();
    let stream = async_stream::stream! {
        let idle_timeout = timeouts.idle_timeout;
        let mut chunk_count = 0usize;
        let mut total_bytes = 0usize;
        let mut collected_bytes = 0usize;
        let mut sse_buffer = String::new();
        let mut pending_sse = Vec::new();
        let mut upstream_error_event = false;
        let mut stream_aborted = false;
        let mut prefetched_chunks = prefetched_chunks.into_iter();
        let collect_raw_redacted = !translating && stream_unmask_resolver.is_some();
        let mut sse_unmasker = stream_unmask_resolver
            .as_ref()
            .filter(|_| !response_encoded && stream_kind == StreamResponseKind::Sse)
            .map(|resolver| redaction::SseUnmasker::new(protocol, resolver.clone()));
        let mut json_chunks_for_unmask: Option<Vec<u8>> = (stream_kind == StreamResponseKind::Json
            && !response_encoded
            && stream_unmask_resolver.is_some())
            .then(Vec::new);

        loop {
            let next = if let Some(chunk) = prefetched_chunks.next() {
                Ok(Some(Ok(chunk)))
            } else {
                tokio::time::timeout(idle_timeout, byte_stream.next()).await
            };
            match next {
                Ok(Some(Ok(chunk))) => {
                    chunk_count += 1;
                    if chunk_count == 1 {
                        let first_byte_ms = start_time.elapsed().as_millis() as i64;
                        *first_chunk_ms_for_stream.lock().await = Some(first_byte_ms);
                        if let Some(log_id) = first_byte_log_id {
                            match stats_service::update_request_log_first_byte(
                                &first_byte_log_state.log_db,
                                log_id,
                                first_byte_ms,
                            )
                            .await
                            {
                                Ok(_) => emit_request_log_event(
                                    &first_byte_log_state,
                                    "request-log-updated",
                                    log_id,
                                )
                                .await,
                                Err(e) => {
                                    tracing::error!(error = %e, "Failed to update request first byte time");
                                }
                            }
                        }
                    }
                    let chunk_size = chunk.len();
                    total_bytes += chunk_size;

                    if collect_raw_redacted {
                        if collected_bytes < MAX_BODY_LOG {
                            let mut chunks = collected_chunks_for_stream.lock().await;
                            let to_collect = chunk.len().min(MAX_BODY_LOG - collected_bytes);
                            if to_collect > 0 {
                                chunks.push(chunk.slice(..to_collect));
                                collected_bytes += to_collect;
                            }
                            if to_collect < chunk.len() {
                                *body_truncated_flag_for_stream.lock().await = true;
                            }
                        } else {
                            *body_truncated_flag_for_stream.lock().await = true;
                        }
                    }

                    if let Some(ref mut json_buf) = json_chunks_for_unmask {
                        json_buf.extend_from_slice(&chunk);
                        continue;
                    }

                    if !response_encoded && stream_kind == StreamResponseKind::Sse {
                        let mut usage = stream_usage_for_stream.lock().await;
                        if parse_streaming_usage_chunk(
                            &mut sse_buffer,
                            chunk.as_ref(),
                            protocol,
                            &mut usage,
                        ) {
                            stream_completed_for_stream.store(true, Ordering::Relaxed);
                        }
                    }

                    let (output_chunk, error_message) =
                        if !response_encoded && stream_kind == StreamResponseKind::Sse {
                            pending_sse.extend_from_slice(&chunk);
                            drain_sse_events(&mut pending_sse, protocol, sse_unmasker.as_mut())
                        } else {
                            (chunk.clone(), None)
                        };
                    if let Some(message) = error_message {
                        upstream_error_event = true;
                        *stream_failure_for_stream.lock().await = Some(StreamFailure::new(
                            "stream_error",
                            crate::tr!("err.proxy.stream_error", &message),
                            serde_json::json!({ "error": &message }),
                        ));
                    }

                    // Collect the normalized chunk for body logging.
                    // 转换模式下日志记的是原始上游响应，已经由 translated_stream 收好；
                    // 脱敏直通模式下已在入口单点收集原始上游 chunk，避免落盘还原后的明文。
                    if !translating && !collect_raw_redacted {
                        if collected_bytes < MAX_BODY_LOG {
                            let mut chunks = collected_chunks_for_stream.lock().await;
                            let to_collect = output_chunk.len().min(MAX_BODY_LOG - collected_bytes);
                            if to_collect > 0 {
                                chunks.push(output_chunk.slice(..to_collect));
                                collected_bytes += to_collect;
                            }
                            if to_collect < output_chunk.len() {
                                *body_truncated_flag_for_stream.lock().await = true;
                            }
                        } else {
                            *body_truncated_flag_for_stream.lock().await = true;
                        }
                    }

                    tracing::debug!(
                        "[{}] Chunk #{}: size={} bytes, total={} bytes",
                        protocol, chunk_count, chunk_size, total_bytes
                    );

                    if !output_chunk.is_empty() {
                        yield Ok::<Bytes, std::io::Error>(output_chunk);
                    }
                    if upstream_error_event {
                        break;
                    }
                }
                Ok(Some(Err(e))) => {
                    stream_aborted = true;
                    tracing::error!(
                        "[{}] Stream error after {} chunks, {} bytes: {}",
                        protocol, chunk_count, total_bytes, e
                    );
                    if !stream_completed_for_stream.load(Ordering::Relaxed) {
                        *stream_failure_for_stream.lock().await = Some(StreamFailure::new(
                            "stream_error",
                            crate::tr!("err.proxy.stream_error", &e),
                            serde_json::json!({ "error": e.to_string() }),
                        ));
                    }
                    break;
                }
                Ok(None) => {
                    tracing::info!(
                        "[{}] Stream completed normally: {} chunks, {} bytes",
                        protocol, chunk_count, total_bytes
                    );
                    if stream_kind == StreamResponseKind::Json {
                        stream_completed_for_stream.store(true, Ordering::Relaxed);
                    }
                    break;
                }
                Err(_) => {
                    stream_aborted = true;
                    tracing::warn!(
                        "[{}] Stream idle timeout after {} chunks, {} bytes",
                        protocol, chunk_count, total_bytes
                    );
                    if !stream_completed_for_stream.load(Ordering::Relaxed) {
                        *idle_timeout_flag_for_stream.lock().await = true;
                        *stream_failure_for_stream.lock().await = Some(StreamFailure::new(
                            "stream_idle_timeout",
                            crate::tr!("err.proxy.stream_idle_timeout"),
                            serde_json::json!({}),
                        ));
                    }
                    break;
                }
            }
        }

        if let Some(mut raw_json) = json_chunks_for_unmask.take() {
            if !stream_aborted {
                if let Some(ref resolver) = stream_unmask_resolver {
                    if let Ok(mut parsed) = serde_json::from_slice::<Value>(&raw_json) {
                        if redaction::unmask_response_json(protocol, &mut parsed, resolver) {
                            if let Ok(serialized) = serde_json::to_vec(&parsed) {
                                raw_json = serialized;
                            }
                        }
                    }
                }
                if !raw_json.is_empty() {
                    yield Ok::<Bytes, std::io::Error>(Bytes::from(raw_json));
                }
            }
        }

        if stream_kind == StreamResponseKind::Sse
            && !response_encoded
            && !pending_sse.is_empty()
            && !upstream_error_event
            && !stream_aborted
        {
            let pending = if let Some(message) = stream_event_error(protocol, &pending_sse) {
                upstream_error_event = true;
                *stream_failure_for_stream.lock().await = Some(StreamFailure::new(
                    "stream_error",
                    crate::tr!("err.proxy.stream_error", &message),
                    serde_json::json!({ "error": &message }),
                ));
                let mut raw = std::mem::take(&mut pending_sse);
                ensure_sse_frame_boundary(&mut raw);
                Bytes::from(raw)
            } else if let Some(message) =
                response_body_error(protocol, strip_leading_sse_comments(&pending_sse))
            {
                upstream_error_event = true;
                pending_sse.clear();
                *stream_failure_for_stream.lock().await = Some(StreamFailure::new(
                    "stream_error",
                    crate::tr!("err.proxy.stream_error", &message),
                    serde_json::json!({ "error": &message }),
                ));
                stream_error_event_with_message(protocol, &message)
            } else {
                let raw = std::mem::take(&mut pending_sse);
                let mut out = if let Some(ref mut unmasker) = sse_unmasker {
                    unmasker.process_event(&raw)
                } else {
                    raw
                };
                ensure_sse_frame_boundary(&mut out);
                Bytes::from(out)
            };
            if !translating && !collect_raw_redacted {
                if collected_bytes < MAX_BODY_LOG {
                    let mut chunks = collected_chunks_for_stream.lock().await;
                    let to_collect = pending.len().min(MAX_BODY_LOG - collected_bytes);
                    if to_collect > 0 {
                        chunks.push(pending.slice(..to_collect));
                        collected_bytes += to_collect;
                    }
                    if to_collect < pending.len() {
                        *body_truncated_flag_for_stream.lock().await = true;
                    }
                } else {
                    *body_truncated_flag_for_stream.lock().await = true;
                }
            }
            if !pending.is_empty() {
                yield Ok::<Bytes, std::io::Error>(pending);
            }
        }

        if !stream_aborted && !upstream_error_event {
            if let Some(mut unmasker) = sse_unmasker.take() {
                let tail = unmasker.finish();
                if !tail.is_empty() {
                    let tail_bytes = Bytes::from(tail);
                    if !translating && !collect_raw_redacted && collected_bytes < MAX_BODY_LOG {
                        let mut chunks = collected_chunks_for_stream.lock().await;
                        let to_collect = tail_bytes.len().min(MAX_BODY_LOG - collected_bytes);
                        if to_collect > 0 {
                            chunks.push(tail_bytes.slice(..to_collect));
                            collected_bytes += to_collect;
                        }
                        if to_collect < tail_bytes.len() {
                            *body_truncated_flag_for_stream.lock().await = true;
                        }
                    }
                    yield Ok::<Bytes, std::io::Error>(tail_bytes);
                }
            }
        }

        if !response_encoded
            && stream_kind == StreamResponseKind::Sse
            && !sse_buffer.is_empty()
            && !stream_aborted
        {
            let line = sse_buffer.trim_end_matches('\r');
            if is_stream_completion_line(line, protocol) {
                stream_completed_for_stream.store(true, Ordering::Relaxed);
            }
            let mut usage = stream_usage_for_stream.lock().await;
            parse_streaming_token_usage(line, protocol, &mut usage);
        }

        if stream_kind == StreamResponseKind::Sse
            && !response_encoded
            && !upstream_error_event
            && !stream_completed_for_stream.load(Ordering::Relaxed)
        {
            // 转换流的完成判定在 translated_stream 里已经记录，这里只补错误事件。
            // 防止截断时 translator.finish() 伪造的完成事件被误判。
            let really_done = if translating {
                *stream_really_completed_for_check.lock().await
            } else {
                false
            };
            if !really_done {
                let mut failure = stream_failure_for_stream.lock().await;
                if failure.is_none() {
                    *failure = Some(StreamFailure::new(
                        "stream_ended_before_completion",
                        crate::tr!("err.proxy.stream_ended_before_completion"),
                        serde_json::json!({}),
                    ));
                }
                drop(failure);

                let event = stream_error_event(protocol);
                if !translating && !collect_raw_redacted && collected_bytes < MAX_BODY_LOG {
                    let mut chunks = collected_chunks_for_stream.lock().await;
                    let to_collect = event.len().min(MAX_BODY_LOG - collected_bytes);
                    if to_collect > 0 {
                        chunks.push(event.slice(..to_collect));
                    }
                    if to_collect < event.len() {
                        *body_truncated_flag_for_stream.lock().await = true;
                    }
                }
                yield Ok::<Bytes, std::io::Error>(event);
            }
        }

        tracing::debug!("[{}] Stream loop ended naturally", protocol);
        let _ = stream_end_tx.send(()).await;
    };

    // Spawn后台任务记录日志
    let log_state = state.clone();
    let log_provider_name = provider_name.to_string();
    let log_model_id = model_id.map(|s| s.to_string());
    let log_client_method = client_method.to_string();
    let log_client_path = client_path.to_string();
    let log_provider_id = provider_id;
    let log_status = status;
    let log_resp_headers = resp_headers.clone();
    let log_is_success = is_success;
    let log_source_model = source_model.map(|s| s.to_string());
    let log_target_model = target_model.map(|s| s.to_string());
    let log_request_log_id = request_log_id;
    let log_identity = identity.clone();
    let stream_completed_for_log = stream_completed.clone();
    let log_stream_kind = stream_kind;

    tokio::spawn(async move {
        let client_disconnected = stream_end_rx.recv().await.is_none();
        tracing::debug!(
            "[{}] Received stream end notification, client_disconnected={}",
            protocol,
            client_disconnected
        );

        // Reconstruct body from collected chunks (up to 10MB)
        let chunks = collected_chunks.lock().await.clone();
        drop(collected_chunks);
        let full_body: Vec<u8> = chunks.iter().flat_map(|c| c.iter()).copied().collect();
        let body_truncated = *body_truncated_flag.lock().await;

        tracing::info!(
            "[{}] Processing stream log: {} bytes collected",
            protocol,
            full_body.len()
        );

        let content_encoding = log_resp_headers
            .get("content-encoding")
            .and_then(|v| v.to_str().ok());
        // 网关已实时解压时 collected_chunks 里已是明文，禁止二次解压。
        let response_encoded = !decompressed_in_gateway && has_body_encoding(content_encoding);
        let mut stream_completed = stream_completed_for_log.load(Ordering::Relaxed);
        let (usage, body_str) = if response_encoded {
            match try_decompress(&full_body, content_encoding) {
                Some(body) => {
                    stream_completed |= stream_body_has_completion(&body, protocol);
                    let usage = if log_identity.token_usage_enabled {
                        if log_stream_kind == StreamResponseKind::Json {
                            let mut usage = TokenUsage::default();
                            parse_token_usage(&body, protocol, &mut usage);
                            usage
                        } else {
                            parse_streaming_usage_body(&body, protocol)
                        }
                    } else {
                        TokenUsage::default()
                    };
                    (
                        usage,
                        streaming_body_log_text(&body, MAX_BODY_LOG, body_truncated),
                    )
                }
                None => {
                    tracing::warn!(
                        "[{}] Failed to decompress streaming response body",
                        protocol
                    );
                    (
                        TokenUsage::default(),
                        streaming_body_log_text(
                            b"[response body decompression failed]",
                            MAX_BODY_LOG,
                            body_truncated,
                        ),
                    )
                }
            }
        } else if log_stream_kind == StreamResponseKind::Json {
            let mut usage = TokenUsage::default();
            if log_identity.token_usage_enabled {
                parse_token_usage(&full_body, protocol, &mut usage);
            }
            (
                usage,
                streaming_body_log_text(&full_body, MAX_BODY_LOG, body_truncated),
            )
        } else {
            // 转换模式下收集的是原始上游响应，完成判定按上游协议来，但用量要从原始
            // 上游字节解析才能保留 cache_creation。
            stream_completed |= stream_body_has_completion(&full_body, upstream_protocol);
            let usage = if log_identity.token_usage_enabled {
                if translating {
                    let mut usage = parse_streaming_usage_body(&full_body, upstream_protocol);
                    if usage.input_tokens == 0
                        && usage.output_tokens == 0
                        && usage.cache_read_input_tokens == 0
                        && usage.cache_creation_input_tokens == 0
                    {
                        let trimmed = strip_leading_sse_comments(&full_body);
                        if trimmed.starts_with(b"{") {
                            parse_token_usage(trimmed, upstream_protocol, &mut usage);
                        }
                    }
                    usage
                } else {
                    stream_usage.lock().await.clone()
                }
            } else {
                TokenUsage::default()
            };
            (
                usage,
                streaming_body_log_text(&full_body, MAX_BODY_LOG, body_truncated),
            )
        };

        let stream_failure = stream_failure.lock().await.clone();
        let client_cancelled = client_disconnected && !stream_completed && stream_failure.is_none();
        tracing::debug!(
            "[{}] Stream completion state: stream_completed={}, client_cancelled={}",
            protocol,
            stream_completed,
            client_cancelled
        );

        tracing::debug!(
            "[{}] Parsed tokens: input={}, cache_read={}, cache_creation={}, output={}",
            protocol,
            usage.input_tokens,
            usage.cache_read_input_tokens,
            usage.cache_creation_input_tokens,
            usage.output_tokens
        );

        let mut final_log_info = log_info;
        final_log_info.provider_body = Some(body_str);

        // Check idle timeout flag
        let is_idle_timeout = *idle_timeout_flag.lock().await;
        if client_cancelled {
            final_log_info.set_gateway_error(
                "client_closed",
                crate::tr!("err.proxy.client_closed"),
                serde_json::json!({}),
            );
        } else if let Some(failure) = stream_failure.as_ref() {
            final_log_info.set_gateway_error(
                failure.code,
                failure.message.clone(),
                failure.params.clone(),
            );
        } else if is_idle_timeout {
            final_log_info.set_gateway_error(
                "stream_idle_timeout",
                crate::tr!("err.proxy.stream_idle_timeout"),
                serde_json::json!({}),
            );
        }

        // Record stats
        let elapsed = start_time.elapsed().as_millis() as i64;
        let first_byte_ms = (*first_chunk_ms.lock().await).unwrap_or(first_byte_fallback_ms);
        if !client_cancelled && stream_failure.is_none() && log_is_success {
            if let Some(ref m) = log_model_id {
                provider_service::clear_provider_model_cooldown(log_provider_id, m);
            }
            record_provider_success(&log_state, log_provider_id, &log_provider_name).await;
        } else if !client_cancelled {
            record_provider_failure(&log_state, log_provider_id).await;
        }

        record_request_stats(
            &log_state,
            &log_identity,
            &log_provider_name,
            log_model_id.as_deref(),
            Some(if client_cancelled {
                CLIENT_CLOSED_REQUEST_STATUS
            } else if stream_failure.is_some() {
                StatusCode::BAD_GATEWAY.as_u16()
            } else {
                log_status.as_u16()
            }),
            elapsed,
            first_byte_ms,
            usage,
            &log_client_method,
            &log_client_path,
            log_source_model.as_deref(),
            log_target_model.as_deref(),
            Some(final_log_info),
            log_request_log_id,
        )
        .await;

        tracing::info!("[{}] Delayed log recording completed", protocol);
    });

    if let Some(guard) = &cancel_guard {
        guard.disarm();
    }
    Ok(builder.body(Body::from_stream(stream)).unwrap())
}

async fn handle_non_streaming_request(
    request: reqwest::Request,
    client: &reqwest::Client,
    state: &Arc<AppState>,
    provider_id: i64,
    provider_name: &str,
    identity: RequestIdentity,
    upstream_protocol: Protocol,
    tool_shapes: &translate::ToolShapes,
    unmask_resolver: Option<Arc<redaction::UnmaskResolver>>,
    model_id: Option<&str>,
    client_method: &str,
    client_path: &str,
    start_time: Instant,
    timeouts: TimeoutConfig,
    source_model: Option<&str>,
    target_model: Option<&str>,
    mut log_info: RequestLogInfo,
    request_log_id: Option<i64>,
) -> Result<Response<Body>, StatusCode> {
    let protocol = identity.protocol;
    let translating = translate::can_translate(protocol, upstream_protocol);
    let cancel_guard = RequestLogCancelGuard::new(state, request_log_id, start_time);

    // Send request with timeout
    let response =
        match tokio::time::timeout(timeouts.non_stream_timeout, client.execute(request)).await {
            Ok(Ok(resp)) => resp,
            Ok(Err(e)) => {
                tracing::error!(error = %e, "Upstream request failed");
                log_info.set_gateway_error(
                    "upstream_request_failed",
                    crate::tr!("err.proxy.upstream_request_failed", e),
                    serde_json::json!({ "error": e.to_string() }),
                );
                let elapsed = start_time.elapsed().as_millis() as i64;
                record_request_stats(
                    state,
                    &identity,
                    provider_name,
                    model_id,
                    None,
                    elapsed,
                    elapsed,
                    TokenUsage::default(),
                    client_method,
                    client_path,
                    source_model,
                    target_model,
                    Some(log_info),
                    request_log_id,
                )
                .await;
                if let Some(guard) = &cancel_guard {
                    guard.disarm();
                }
                return Ok(json_error_response(
                    StatusCode::BAD_GATEWAY,
                    "upstream_error",
                    &crate::tr!("err.proxy.upstream_request_failed", e),
                ));
            }
            Err(_) => {
                tracing::error!("Request timeout");
                log_info.set_gateway_error(
                    "request_timeout",
                    crate::tr!("err.proxy.request_timeout"),
                    serde_json::json!({}),
                );
                let elapsed = start_time.elapsed().as_millis() as i64;
                record_request_stats(
                    state,
                    &identity,
                    provider_name,
                    model_id,
                    None,
                    elapsed,
                    elapsed,
                    TokenUsage::default(),
                    client_method,
                    client_path,
                    source_model,
                    target_model,
                    Some(log_info),
                    request_log_id,
                )
                .await;
                if let Some(guard) = &cancel_guard {
                    guard.disarm();
                }
                return Ok(json_error_response(
                    StatusCode::GATEWAY_TIMEOUT,
                    "upstream_timeout",
                    &crate::tr!("err.proxy.request_timeout"),
                ));
            }
        };

    let first_byte_ms = start_time.elapsed().as_millis() as i64;
    if let Some(guard) = &cancel_guard {
        guard.set_first_byte_ms(first_byte_ms);
    }
    let status = response.status();
    let resp_headers = response.headers().clone();
    let is_success = status.is_success();

    // Store provider response info
    log_info.provider_headers = Some(serialize_reqwest_headers(&resp_headers));

    // Read response body
    let body_bytes = match tokio::time::timeout(timeouts.non_stream_timeout, response.bytes()).await
    {
        Err(_) => {
            let message = crate::tr!("err.proxy.body_read_timeout");
            tracing::error!(provider_id, provider = provider_name, error = %message, "Timed out while reading upstream response body");
            log_info.set_gateway_error("body_read_timeout", message, serde_json::json!({}));
            let elapsed = start_time.elapsed().as_millis() as i64;
            record_request_stats(
                state,
                &identity,
                provider_name,
                model_id,
                Some(status.as_u16()),
                elapsed,
                first_byte_ms,
                TokenUsage::default(),
                client_method,
                client_path,
                source_model,
                target_model,
                Some(log_info),
                request_log_id,
            )
            .await;
            if let Some(guard) = &cancel_guard {
                guard.disarm();
            }
            return Ok(json_error_response(
                StatusCode::GATEWAY_TIMEOUT,
                "upstream_timeout",
                &crate::tr!("err.proxy.body_read_timeout"),
            ));
        }
        Ok(result) => match result {
            Ok(bytes) => bytes,
            Err(e) => {
                tracing::error!(error = %e, "Failed to read response body");
                log_info.set_gateway_error(
                    "read_body_failed",
                    crate::tr!("err.proxy.read_upstream_body_failed", e),
                    serde_json::json!({ "error": e.to_string() }),
                );
                let elapsed = start_time.elapsed().as_millis() as i64;
                record_request_stats(
                    state,
                    &identity,
                    provider_name,
                    model_id,
                    Some(status.as_u16()),
                    elapsed,
                    first_byte_ms,
                    TokenUsage::default(),
                    client_method,
                    client_path,
                    source_model,
                    target_model,
                    Some(log_info),
                    request_log_id,
                )
                .await;
                if let Some(guard) = &cancel_guard {
                    guard.disarm();
                }
                return Ok(json_error_response(
                    StatusCode::BAD_GATEWAY,
                    "upstream_body_error",
                    &crate::tr!("err.proxy.read_upstream_body_failed_generic"),
                ));
            }
        },
    };

    // Decompress if needed for logging and token parsing
    let content_encoding = resp_headers
        .get("content-encoding")
        .and_then(|v| v.to_str().ok());
    let decompressed_body = maybe_decompress(&body_bytes, content_encoding);

    // Store response body for logging (use decompressed version)
    log_info.provider_body = Some(truncate_body(&decompressed_body));

    if !is_success {
        let message = upstream_error_message(upstream_protocol, &decompressed_body);
        tracing::warn!(
            provider_id,
            provider = provider_name,
            status = %status,
            error = %message,
            "Upstream returned an HTTP error"
        );
        log_info.set_upstream_error(message.clone());
        let elapsed = start_time.elapsed().as_millis() as i64;
        record_request_stats(
            state,
            &identity,
            provider_name,
            model_id,
            Some(status.as_u16()),
            elapsed,
            first_byte_ms,
            TokenUsage::default(),
            client_method,
            client_path,
            source_model,
            target_model,
            Some(log_info),
            request_log_id,
        )
        .await;
        if let Some(guard) = &cancel_guard {
            guard.disarm();
        }
        // Pass through real HTTP errors with original status and body
        return Ok(build_passthrough_error_response(
            status,
            &decompressed_body,
            &resp_headers,
        ));
    }

    if is_success {
        if let Some(message) = response_body_error(upstream_protocol, &decompressed_body) {
            let message = crate::tr!("err.proxy.upstream_response_error", message);
            tracing::warn!(
                provider_id,
                provider = provider_name,
                error = %message,
                "Upstream returned a structured error with a successful HTTP status"
            );
            log_info.set_upstream_error(message.clone());
            let elapsed = start_time.elapsed().as_millis() as i64;
            record_request_stats(
                state,
                &identity,
                provider_name,
                model_id,
                Some(StatusCode::BAD_GATEWAY.as_u16()),
                elapsed,
                first_byte_ms,
                TokenUsage::default(),
                client_method,
                client_path,
                source_model,
                target_model,
                Some(log_info),
                request_log_id,
            )
            .await;
            if let Some(guard) = &cancel_guard {
                guard.disarm();
            }
            // 200 with error body: rewrite status to 502 for failover, but pass through original body
            return Ok(build_passthrough_error_response(
                StatusCode::BAD_GATEWAY,
                &decompressed_body,
                &resp_headers,
            ));
        }
    }

    // 只转换成功响应；转不动就报 502，交给上层继续故障转移。
    let converted_body = if translating {
        let converted = serde_json::from_slice::<Value>(&decompressed_body)
            .ok()
            .and_then(|value| {
                translate::convert_response(
                    upstream_protocol,
                    protocol,
                    &value,
                    &provider_id.to_string(),
                    tool_shapes,
                )
            })
            .and_then(|value| serde_json::to_vec(&value).ok());
        match converted {
            Some(body) => Some(body),
            None => {
                let message = crate::tr!("err.proxy.translate_to_client_failed");
                tracing::warn!(provider_id, provider = provider_name, error = %message, "Upstream response cannot be translated");
                log_info.set_gateway_error(
                    "translate_to_client_failed",
                    message.clone(),
                    serde_json::json!({}),
                );
                let elapsed = start_time.elapsed().as_millis() as i64;
                record_request_stats(
                    state,
                    &identity,
                    provider_name,
                    model_id,
                    Some(StatusCode::BAD_GATEWAY.as_u16()),
                    elapsed,
                    first_byte_ms,
                    TokenUsage::default(),
                    client_method,
                    client_path,
                    source_model,
                    target_model,
                    Some(log_info),
                    request_log_id,
                )
                .await;
                if let Some(guard) = &cancel_guard {
                    guard.disarm();
                }
                return Ok(json_error_response(
                    StatusCode::BAD_GATEWAY,
                    "translate_failed",
                    &message,
                ));
            }
        }
    } else {
        None
    };

    // Parse token usage (use decompressed body)
    let mut usage = TokenUsage::default();
    if identity.token_usage_enabled {
        parse_token_usage(&decompressed_body, upstream_protocol, &mut usage);
    }

    // Record success. Failure paths have all returned above with an error
    // response, so only the success path reaches here; the failover loop in
    // the caller records failures once per provider per request.
    if let Some(m) = model_id {
        provider_service::clear_provider_model_cooldown(provider_id, m);
    }
    record_provider_success(state, provider_id, provider_name).await;

    // Record stats
    let elapsed = start_time.elapsed().as_millis() as i64;
    record_request_stats(
        state,
        &identity,
        provider_name,
        model_id,
        Some(status.as_u16()),
        elapsed,
        first_byte_ms,
        usage,
        client_method,
        client_path,
        source_model,
        target_model,
        Some(log_info),
        request_log_id,
    )
    .await;
    if let Some(guard) = &cancel_guard {
        guard.disarm();
    }

    // Build response
    let mut builder =
        Response::builder().status(StatusCode::from_u16(status.as_u16()).unwrap_or(StatusCode::OK));

    let mut strip_content_encoding = false;
    let body = if let Some(ref resolver) = unmask_resolver {
        let mut plaintext = converted_body.unwrap_or_else(|| decompressed_body.clone());
        if let Ok(mut parsed) = serde_json::from_slice::<Value>(&plaintext) {
            if redaction::unmask_response_json(protocol, &mut parsed, resolver) {
                if let Ok(serialized) = serde_json::to_vec(&parsed) {
                    plaintext = serialized;
                }
            }
        }
        strip_content_encoding = has_body_encoding(content_encoding);
        Body::from(plaintext)
    } else {
        match converted_body {
            Some(body) => Body::from(body),
            None => Body::from(body_bytes),
        }
    };

    builder = if translating {
        // 转换后上游的 content-type / content-length 已经不成立，限流与追踪类的头
        // 照旧带给客户端。
        copy_metadata_headers(builder, &resp_headers).header("content-type", "application/json")
    } else {
        copy_response_headers_filtered(builder, &resp_headers, strip_content_encoding)
    };

    Ok(builder.body(body).unwrap())
}

/// 根据设置过滤日志详情字段
fn filter_log_detail(log_info: &mut RequestLogInfo, mode: &str, is_success: bool) {
    if mode == "failure_only" && is_success {
        log_info.client_headers = None;
        log_info.client_body = None;
        log_info.forward_headers = None;
        log_info.forward_body = None;
        log_info.provider_headers = None;
        log_info.provider_body = None;
    }
}

async fn emit_request_log_event(state: &Arc<AppState>, event: &str, log_id: i64) {
    let log_item = sqlx::query_as::<_, RequestLogItem>(
        "SELECT id, created_at, finished_at, cli_type, protocol, upstream_protocol, provider_id, profile, provider_name, model_id, status_code, elapsed_ms, first_byte_ms, input_tokens, cache_read_input_tokens, cache_creation_input_tokens, cache_creation_1h_input_tokens, output_tokens, 0.0 as total_cost, price_input_per_m, price_output_per_m, price_cache_read_per_m, price_cache_creation_per_m, price_cache_creation_1h_per_m, price_multiplier, price_tier_threshold, price_source, client_method, client_path, source_model, target_model FROM request_logs WHERE id = ?",
    )
    .bind(log_id)
    .fetch_one(&state.log_db)
    .await;

    if let Ok(mut item) = log_item {
        let (total_cost, breakdown) = crate::services::cost::cost_from_snapshot(
            &item.price,
            item.input_tokens,
            item.cache_read_input_tokens,
            item.cache_creation_input_tokens,
            item.cache_creation_1h_input_tokens,
            item.output_tokens,
        );
        item.total_cost = total_cost;
        item.cost = breakdown;
        if let Err(e) = state.app_handle.emit(event, item) {
            tracing::error!(error = %e, event, "Failed to emit request log event");
        }
    }
}

async fn start_request_log(
    state: &Arc<AppState>,
    identity: &RequestIdentity,
    provider_name: &str,
    model_id: Option<&str>,
    client_method: &str,
    client_path: &str,
    forward_url: Option<&str>,
    source_model: Option<&str>,
    target_model: Option<&str>,
) -> Option<i64> {
    let (debug_log,) =
        sqlx::query_as::<_, (i64,)>("SELECT debug_log FROM gateway_settings WHERE id = 1")
            .fetch_one(&state.db)
            .await
            .unwrap_or((0,));

    if debug_log == 0 {
        return None;
    }

    let log_id = match stats_service::start_request_log(
        &state.log_db,
        &identity.agent_id,
        identity.protocol.as_str(),
        identity.upstream_protocol.map(Protocol::as_str),
        identity.provider_id,
        &identity.profile,
        provider_name,
        model_id,
        client_method,
        client_path,
        forward_url,
        source_model,
        target_model,
    )
    .await
    {
        Ok(id) => id,
        Err(e) => {
            tracing::error!(error = %e, "Failed to start request log");
            return None;
        }
    };

    emit_request_log_event(state, "request-log-new", log_id).await;
    Some(log_id)
}

async fn record_request_stats(
    state: &Arc<AppState>,
    identity: &RequestIdentity,
    provider_name: &str,
    model_id: Option<&str>,
    status_code: Option<u16>,
    elapsed_ms: i64,
    first_byte_ms: i64,
    usage: TokenUsage,
    client_method: &str,
    client_path: &str,
    source_model: Option<&str>,
    target_model: Option<&str>,
    log_info: Option<RequestLogInfo>,
    request_log_id: Option<i64>,
) {
    // 读取 gateway 设置
    let settings: (i64, String) = sqlx::query_as::<_, (i64, String)>(
        "SELECT debug_log, log_detail_mode FROM gateway_settings WHERE id = 1",
    )
    .fetch_one(&state.db)
    .await
    .unwrap_or((0, "failure_only".to_string()));

    // Derive success from status_code (200-299 = success)
    let success = status_code
        .map(|code| (200..300).contains(&code))
        .unwrap_or(false);

    // 单价在这里定下来就不再变：日志和按天统计共用同一份快照，之后改倍率或目录价
    // 都只影响新请求，历史费用保持原样。
    let pricing = crate::services::cost::provider_pricing_for_model(
        &state.db,
        Some(identity.provider_id),
        &identity.agent_id,
        provider_name,
        model_id.or(source_model),
    )
    .await
    .unwrap_or_default();
    let price = crate::services::cost::resolve_price_snapshot(
        &pricing,
        usage.input_tokens,
        usage.cache_read_input_tokens,
        usage.cache_creation_input_tokens,
        1,
    );
    let (total_cost, _) = crate::services::cost::cost_from_snapshot(
        &price,
        usage.input_tokens,
        usage.cache_read_input_tokens,
        usage.cache_creation_input_tokens,
        usage.cache_creation_1h_input_tokens,
        usage.output_tokens,
    );

    if let Err(e) = stats_service::record_request(
        &state.stats_db,
        provider_name,
        &identity.agent_id,
        model_id,
        source_model,
        success,
        elapsed_ms,
        usage.input_tokens,
        usage.cache_read_input_tokens,
        usage.cache_creation_input_tokens,
        usage.output_tokens,
        total_cost,
    )
    .await
    {
        tracing::error!(error = %e, "Failed to record usage stats");
    }

    // debug_log = 0 时跳过新日志；已开始的日志仍要完成，避免页面一直显示进行中。
    if settings.0 == 0 && request_log_id.is_none() {
        return;
    }

    // 过滤详情字段
    let mut filtered_log_info = log_info;
    if let Some(ref mut info) = filtered_log_info {
        filter_log_detail(info, &settings.1, success);
    }

    let (log_id, event) = if let Some(log_id) = request_log_id {
        if let Err(e) = stats_service::finish_request_log(
            &state.log_db,
            log_id,
            &identity.agent_id,
            identity.protocol.as_str(),
            identity.upstream_protocol.map(Protocol::as_str),
            identity.provider_id,
            &identity.profile,
            provider_name,
            model_id,
            status_code,
            elapsed_ms,
            first_byte_ms,
            usage.input_tokens,
            usage.cache_read_input_tokens,
            usage.cache_creation_input_tokens,
            usage.cache_creation_1h_input_tokens,
            usage.output_tokens,
            client_method,
            client_path,
            source_model,
            target_model,
            filtered_log_info,
            &price,
        )
        .await
        {
            tracing::error!(error = %e, "Failed to finish request log");
            return;
        }
        (log_id, "request-log-updated")
    } else {
        let log_id = match stats_service::record_request_log(
            &state.log_db,
            &identity.agent_id,
            identity.protocol.as_str(),
            identity.upstream_protocol.map(Protocol::as_str),
            identity.provider_id,
            &identity.profile,
            provider_name,
            model_id,
            status_code,
            elapsed_ms,
            first_byte_ms,
            usage.input_tokens,
            usage.cache_read_input_tokens,
            usage.cache_creation_input_tokens,
            usage.cache_creation_1h_input_tokens,
            usage.output_tokens,
            client_method,
            client_path,
            source_model,
            target_model,
            filtered_log_info,
            &price,
        )
        .await
        {
            Ok(id) => id,
            Err(e) => {
                tracing::error!(error = %e, "Failed to record request log");
                return;
            }
        };
        (log_id, "request-log-new")
    };

    emit_request_log_event(state, event, log_id).await;
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderMap;
    use flate2::write::GzEncoder;
    use flate2::Compression;
    use std::io::Write;

    fn encode_gzip(data: &[u8]) -> Vec<u8> {
        let mut enc = GzEncoder::new(Vec::new(), Compression::default());
        enc.write_all(data).unwrap();
        enc.finish().unwrap()
    }

    #[test]
    fn try_decompress_handles_multi_member_gzip() {
        let mut combined = encode_gzip(b"part1-");
        combined.extend_from_slice(&encode_gzip(b"part2-done"));
        let decoded = try_decompress(&combined, Some("gzip")).unwrap();
        assert_eq!(decoded, b"part1-part2-done");
    }

    #[test]
    fn inspect_stream_prefix_handles_split_errors_keepalives_and_gemini_array() {
        // 半截错误帧不能提前放行
        let split_err = b"data: {\"type\":\"err";
        assert!(matches!(
            inspect_stream_prefix(Protocol::AnthropicMessages, split_err, false, None),
            StreamPrefixState::NeedMore
        ));

        // 单换行保活注释立刻放行（C-9）
        let ping = b": ping\n";
        assert!(matches!(
            inspect_stream_prefix(Protocol::OpenaiResponses, ping, false, None),
            StreamPrefixState::Ready(StreamResponseKind::Sse)
        ));

        // 保活后粘连半截错误帧不得误放行
        let ping_then_split = b": ping\ndata: {\"type\":\"err";
        assert!(matches!(
            inspect_stream_prefix(Protocol::AnthropicMessages, ping_then_split, false, None),
            StreamPrefixState::NeedMore
        ));

        // 双换行保活后粘连半截错误帧不得误放行
        let double_nl_ping_then_split = b": ping\n\ndata: {\"type\":\"err";
        assert!(matches!(
            inspect_stream_prefix(
                Protocol::AnthropicMessages,
                double_nl_ping_then_split,
                false,
                None
            ),
            StreamPrefixState::NeedMore
        ));

        // 保活后紧跟同包错误帧必须在提交 200 前拦截判错
        let ping_then_error =
            b": ping\n\nevent: error\ndata: {\"type\":\"error\",\"error\":{\"message\":\"overloaded\"}}\n\n";
        match inspect_stream_prefix(Protocol::AnthropicMessages, ping_then_error, false, None) {
            StreamPrefixState::Error(msg) => assert!(msg.contains("overloaded")),
            _ => panic!("expected Error for comment followed by error event"),
        }

        // Responses created 后同包紧跟 failed 必须判错
        let created_then_failed = concat!(
            "event: response.created\ndata: {\"type\":\"response.created\",\"response\":{\"id\":\"r1\"}}\n\n",
            "event: response.failed\ndata: {\"type\":\"response.failed\",\"response\":{\"status\":\"failed\",\"error\":{\"message\":\"boom\"}}}\n\n"
        );
        match inspect_stream_prefix(
            Protocol::OpenaiResponses,
            created_then_failed.as_bytes(),
            false,
            None,
        ) {
            StreamPrefixState::Error(msg) => assert!(msg.contains("boom")),
            _ => panic!("expected Error for response.created + response.failed"),
        }

        // 保活后紧跟裸 JSON 错误体必须判错
        let ping_then_json_err = b": PING\n\n{\"error\":{\"message\":\"bad\"}}";
        match inspect_stream_prefix(
            Protocol::AnthropicMessages,
            ping_then_json_err,
            false,
            None,
        ) {
            StreamPrefixState::Error(msg) => assert!(msg.contains("bad")),
            _ => panic!("expected Error for comment followed by bare JSON error"),
        }

        // 保活后紧跟合法裸 JSON 不得错标为 StreamResponseKind::Json（chunks 仍含 `: PING\n\n`）
        let ping_then_json_ok = b": PING\n\n{\"choices\":[]}";
        assert!(matches!(
            inspect_stream_prefix(Protocol::OpenaiChat, ping_then_json_ok, false, None),
            StreamPrefixState::Ready(StreamResponseKind::Sse)
        ));

        // 完整 data 帧后粘连半截下一帧时，不丢失 saw_sse_data，仍应放行
        let data_then_half = b"data: {\"type\":\"message_start\"}\n\ndata: {\"half";
        assert!(matches!(
            inspect_stream_prefix(Protocol::AnthropicMessages, data_then_half, false, None),
            StreamPrefixState::Ready(StreamResponseKind::Sse)
        ));

        // 仅收到注释帧即 EOF 的死流不得误判 Ready
        assert!(matches!(
            inspect_stream_prefix(Protocol::AnthropicMessages, b": ping\n\n", true, None),
            StreamPrefixState::NeedMore
        ));

        // 单换行完整错误 JSON 立即判错
        let single_line_err = b"data: {\"type\":\"error\",\"error\":{\"message\":\"overloaded\"}}";
        match inspect_stream_prefix(Protocol::AnthropicMessages, single_line_err, false, None) {
            StreamPrefixState::Error(msg) => assert!(msg.contains("overloaded")),
            _ => panic!("expected Error for complete error JSON"),
        }

        // 数组包裹错误（Gemini REST 形状）立即判错
        let array_err = br#"[{"error":{"code":429,"message":"quota exceeded"}}]"#;
        match inspect_stream_prefix(
            Protocol::GeminiGenerateContent,
            array_err,
            false,
            Some(StreamResponseKind::Json),
        ) {
            StreamPrefixState::Error(msg) => assert!(msg.contains("quota exceeded")),
            _ => panic!("expected Error for array-wrapped error"),
        }

        // Gemini 不带 ?alt=sse 的未闭合 JSON 数组流首包放行
        let gemini_array = b"[{\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"hi\"";
        assert!(matches!(
            inspect_stream_prefix(
                Protocol::GeminiGenerateContent,
                gemini_array,
                false,
                Some(StreamResponseKind::Json)
            ),
            StreamPrefixState::Ready(StreamResponseKind::Json)
        ));
    }

    #[test]
    fn drain_sse_events_flushes_single_line_keepalives_and_preserves_native_errors() {
        // 单换行保活立即透出
        let mut buf = b": ping\n".to_vec();
        let (out, err) = drain_sse_events(&mut buf, Protocol::AnthropicMessages, None);
        assert!(err.is_none());
        assert_eq!(out.as_ref(), b": ping\n");
        assert!(buf.is_empty());

        // 标准双换行保活后紧接单换行保活不卡死
        let mut buf2 = b": ping1\n\n: ping2\n".to_vec();
        let (out2, err2) = drain_sse_events(&mut buf2, Protocol::AnthropicMessages, None);
        assert!(err2.is_none());
        assert_eq!(out2.as_ref(), b": ping1\n\n: ping2\n");
        assert!(buf2.is_empty());

        // 注释行后接半截错误帧：仅透出注释，半截帧留待下一包拼齐判错
        let mut buf3 = b": ping\ndata: {\"type\":\"err".to_vec();
        let (out3, err3) = drain_sse_events(&mut buf3, Protocol::AnthropicMessages, None);
        assert!(err3.is_none());
        assert_eq!(out3.as_ref(), b": ping\n");
        assert_eq!(buf3, b"data: {\"type\":\"err");

        // 原生错误帧必须原样保留（不抹掉 error.type / response.error.code）
        let native_anth =
            b"event: error\ndata: {\"type\":\"error\",\"error\":{\"type\":\"overloaded_error\",\"message\":\"busy\"}}\n\n";
        let mut buf4 = native_anth.to_vec();
        let (out4, err4) = drain_sse_events(&mut buf4, Protocol::AnthropicMessages, None);
        assert_eq!(err4.as_deref(), Some("busy"));
        assert_eq!(out4.as_ref(), native_anth);

        let native_resp =
            b"event: response.failed\ndata: {\"type\":\"response.failed\",\"response\":{\"status\":\"failed\",\"error\":{\"code\":\"context_length_exceeded\",\"message\":\"too long\"}}}\n\n";
        let mut buf5 = native_resp.to_vec();
        let (out5, err5) = drain_sse_events(&mut buf5, Protocol::OpenaiResponses, None);
        assert_eq!(err5.as_deref(), Some("too long"));
        assert_eq!(out5.as_ref(), native_resp);
    }

    #[test]
    fn stream_error_event_responses_includes_top_level_fields() {
        let raw = stream_error_event_with_message(Protocol::OpenaiResponses, "stream broke");
        let text = String::from_utf8(raw.to_vec()).unwrap();
        let data = text.lines().find_map(|l| l.strip_prefix("data: ")).unwrap();
        let json: Value = serde_json::from_str(data).unwrap();
        assert_eq!(json["type"], "error");
        assert_eq!(json["code"], "upstream_stream_error");
        assert_eq!(json["message"], "stream broke");
        assert!(json.get("param").is_some());
        assert_eq!(json["error"]["message"], "stream broke");
    }

    #[test]
    fn decode_inbound_request_body_handles_supported_unsupported_corrupt_and_empty() {
        let mut headers = HeaderMap::new();
        headers.insert(
            axum::http::header::CONTENT_ENCODING,
            HeaderValue::from_static("gzip"),
        );
        let compressed = encode_gzip(br#"{"model":"gpt-5","stream":true}"#);
        let decoded = decode_inbound_request_body(compressed, &mut headers).unwrap();
        assert_eq!(decoded, br#"{"model":"gpt-5","stream":true}"#);
        assert!(headers.get(axum::http::header::CONTENT_ENCODING).is_none());

        let mut zstd_headers = HeaderMap::new();
        zstd_headers.insert(
            axum::http::header::CONTENT_ENCODING,
            HeaderValue::from_static("zstd"),
        );
        let zstd_body = zstd::encode_all(&br#"{"model":"claude"}"#[..], 3).unwrap();
        let zstd_decoded = decode_inbound_request_body(zstd_body, &mut zstd_headers).unwrap();
        assert_eq!(zstd_decoded, br#"{"model":"claude"}"#);
        assert!(zstd_headers
            .get(axum::http::header::CONTENT_ENCODING)
            .is_none());

        let mut bad_enc_headers = HeaderMap::new();
        bad_enc_headers.insert(
            axum::http::header::CONTENT_ENCODING,
            HeaderValue::from_static("lz4"),
        );
        let resp = decode_inbound_request_body(b"abc".to_vec(), &mut bad_enc_headers).unwrap_err();
        assert_eq!(resp.status(), StatusCode::UNSUPPORTED_MEDIA_TYPE);

        let mut corrupt_headers = HeaderMap::new();
        corrupt_headers.insert(
            axum::http::header::CONTENT_ENCODING,
            HeaderValue::from_static("gzip"),
        );
        let resp =
            decode_inbound_request_body(b"not-valid-gzip".to_vec(), &mut corrupt_headers)
                .unwrap_err();
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST);

        let mut empty_headers = HeaderMap::new();
        empty_headers.insert(
            axum::http::header::CONTENT_ENCODING,
            HeaderValue::from_static("gzip"),
        );
        let empty = decode_inbound_request_body(Vec::new(), &mut empty_headers).unwrap();
        assert!(empty.is_empty());
        assert!(empty_headers
            .get(axum::http::header::CONTENT_ENCODING)
            .is_none());
    }

    #[test]
    fn ensure_sse_frame_boundary_appends_missing_newlines() {
        let mut empty = Vec::new();
        ensure_sse_frame_boundary(&mut empty);
        assert!(empty.is_empty());

        let mut complete = b"data: ok\n\n".to_vec();
        ensure_sse_frame_boundary(&mut complete);
        assert_eq!(complete, b"data: ok\n\n");

        let mut single_nl = b"data: ok\n".to_vec();
        ensure_sse_frame_boundary(&mut single_nl);
        assert_eq!(single_nl, b"data: ok\n\n");

        let mut no_nl = b"data: ok".to_vec();
        ensure_sse_frame_boundary(&mut no_nl);
        assert_eq!(no_nl, b"data: ok\n\n");
    }

    #[test]
    fn strip_leading_sse_comments_allows_json_usage_fallback() {
        let raw = b": PING\n\n: keepalive\r\n{\"usage\":{\"input_tokens\":12,\"output_tokens\":34}}";
        let trimmed = strip_leading_sse_comments(raw);
        assert!(trimmed.starts_with(b"{"));
        let mut usage = TokenUsage::default();
        parse_token_usage(trimmed, Protocol::AnthropicMessages, &mut usage);
        assert_eq!(usage.input_tokens, 12);
        assert_eq!(usage.output_tokens, 34);
    }

    #[test]
    fn parse_retry_after_supports_delta_seconds_and_http_date() {
        let mut h = HeaderMap::new();
        h.insert(
            axum::http::header::RETRY_AFTER,
            HeaderValue::from_static("15"),
        );
        assert_eq!(parse_retry_after_secs(&h), Some(15));

        let future = (chrono::Utc::now() + chrono::Duration::seconds(20)).to_rfc2822();
        let mut h_date = HeaderMap::new();
        h_date.insert(
            axum::http::header::RETRY_AFTER,
            HeaderValue::from_str(&future).unwrap(),
        );
        let parsed = parse_retry_after_secs(&h_date).expect("should parse RFC 2822 date");
        assert!((10..=25).contains(&parsed), "unexpected delta: {parsed}");
    }

    #[test]
    fn classify_upstream_error_separates_billing_rate_limit_and_model_404() {
        let empty = HeaderMap::new();
        assert_eq!(
            classify_upstream_error(401, &empty, b""),
            UpstreamErrorAction::AccountUnusable
        );
        assert_eq!(
            classify_upstream_error(402, &empty, b""),
            UpstreamErrorAction::AccountUnusable
        );
        assert_eq!(
            classify_upstream_error(403, &empty, b""),
            UpstreamErrorAction::AccountUnusable
        );
        assert_eq!(
            classify_upstream_error(404, &empty, b"model not found"),
            UpstreamErrorAction::ModelUnavailable
        );
        assert_eq!(
            classify_upstream_error(400, &empty, b"bad request"),
            UpstreamErrorAction::ClientError
        );
        assert_eq!(
            classify_upstream_error(503, &empty, b"overloaded"),
            UpstreamErrorAction::TransientFailure
        );

        // Gemini RPM 429 文案包含裸 quota，不得误判为账户欠费
        let mut h = HeaderMap::new();
        h.insert(
            axum::http::header::RETRY_AFTER,
            HeaderValue::from_static("12"),
        );
        assert_eq!(
            classify_upstream_error(
                429,
                &h,
                br#"{"error":{"message":"Quota exceeded for quota metric 'Generate Content API requests per minute'"}}"#,
            ),
            UpstreamErrorAction::RateLimited { retry_after_secs: 12 }
        );

        // 明确余额/账单耗尽 429 走 AccountUnusable
        assert_eq!(
            classify_upstream_error(429, &h, br#"{"error":{"code":"insufficient_quota"}}"#),
            UpstreamErrorAction::AccountUnusable
        );
        assert_eq!(
            classify_upstream_error(429, &empty, "当前账号余额不足".as_bytes()),
            UpstreamErrorAction::AccountUnusable
        );
    }

    #[tokio::test]
    async fn collect_request_body_exact_limit_and_plus_one_byte() {
        let limit = 1024;
        let ok = collect_request_body(Body::from(vec![b'a'; limit]), limit)
            .await
            .expect("exact limit should succeed");
        assert_eq!(ok.len(), limit);

        let err = collect_request_body(Body::from(vec![b'a'; limit + 1]), limit)
            .await
            .expect_err("limit + 1 should fail");
        assert_eq!(err, ReadRequestBodyError::TooLarge);

        let resp = request_body_error_response(&err, 64);
        assert_eq!(resp.status(), StatusCode::PAYLOAD_TOO_LARGE);
        assert_eq!(
            resp.headers()
                .get(axum::http::header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok()),
            Some("application/json")
        );
        let bytes = axum::body::to_bytes(resp.into_body(), 4096).await.unwrap();
        let json: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(json["error"]["type"], "request_body_too_large");
        assert!(json["error"]["message"].as_str().unwrap().contains("64"));
    }

    #[tokio::test]
    async fn collect_request_body_chunked_stream_enforces_limit() {
        let limit = 16;
        let exact_stream = futures_util::stream::iter(vec![
            Ok::<Bytes, std::io::Error>(Bytes::from_static(b"12345678")),
            Ok::<Bytes, std::io::Error>(Bytes::from_static(b"abcdefgh")),
        ]);
        let ok = collect_request_body(Body::from_stream(exact_stream), limit)
            .await
            .expect("chunked exact limit should succeed");
        assert_eq!(ok, b"12345678abcdefgh");

        let over_stream = futures_util::stream::iter(vec![
            Ok::<Bytes, std::io::Error>(Bytes::from_static(b"12345678")),
            Ok::<Bytes, std::io::Error>(Bytes::from_static(b"abcdefghi")),
        ]);
        let err = collect_request_body(Body::from_stream(over_stream), limit)
            .await
            .expect_err("chunked limit + 1 should fail");
        assert_eq!(err, ReadRequestBodyError::TooLarge);
    }

    #[tokio::test]
    async fn collect_request_body_non_limit_stream_error_returns_json_400() {
        let failing_stream = futures_util::stream::once(async {
            Err::<Bytes, std::io::Error>(std::io::Error::new(
                std::io::ErrorKind::ConnectionReset,
                "connection reset",
            ))
        });
        let err = collect_request_body(Body::from_stream(failing_stream), 1024)
            .await
            .expect_err("stream error should fail");
        assert!(matches!(err, ReadRequestBodyError::ReadFailed(ref msg) if msg.contains("connection reset")));

        let resp = request_body_error_response(&err, 64);
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
        assert_eq!(
            resp.headers()
                .get(axum::http::header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok()),
            Some("application/json")
        );
        let bytes = axum::body::to_bytes(resp.into_body(), 4096).await.unwrap();
        let json: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(json["error"]["type"], "request_body_read_failed");
        assert!(json["error"]["message"]
            .as_str()
            .unwrap()
            .contains("connection reset"));
    }

    #[tokio::test]
    async fn read_request_body_uses_db_limit_and_logs_metadata_only() {
        let temp_dir =
            std::env::temp_dir().join(format!("ccg-body-limit-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&temp_dir).unwrap();
        let main_path = temp_dir.join("ccg_gateway.db");
        let log_path = temp_dir.join("ccg_logs.db");

        let db = crate::db::init_db(&main_path).await.unwrap();
        let log_db = crate::db::init_db(&log_path).await.unwrap();

        let default_mb: i64 =
            sqlx::query_scalar("SELECT max_request_body_mb FROM gateway_settings WHERE id = 1")
                .fetch_one(&db)
                .await
                .unwrap();
        assert_eq!(default_mb, crate::config::DEFAULT_MAX_REQUEST_BODY_MB);

        sqlx::query("UPDATE gateway_settings SET max_request_body_mb = 1 WHERE id = 1")
            .execute(&db)
            .await
            .unwrap();

        let one_mib = 1024 * 1024;
        let sentinel = b"SECRET_IMAGE_PAYLOAD";
        let mut oversized = vec![b'x'; one_mib + 1];
        oversized[..sentinel.len()].copy_from_slice(sentinel);

        let mut headers = HeaderMap::new();
        headers.insert(
            axum::http::header::CONTENT_LENGTH,
            HeaderValue::from_str(&oversized.len().to_string()).unwrap(),
        );

        let method = axum::http::Method::POST;
        let ok = read_request_body(
            &db,
            &log_db,
            "codex",
            &method,
            "/responses",
            &HeaderMap::new(),
            Body::from(vec![b'x'; one_mib]),
            false,
        )
        .await
        .expect("exact 1 MiB should succeed");
        assert_eq!(ok.len(), one_mib);

        let resp = read_request_body(
            &db,
            &log_db,
            "codex",
            &method,
            "/responses",
            &headers,
            Body::from(oversized.clone()),
            false,
        )
        .await
        .expect_err("1 MiB + 1 should be rejected");
        assert_eq!(resp.status(), StatusCode::PAYLOAD_TOO_LARGE);

        let row: (String, String, String) = sqlx::query_as(
            "SELECT event_type, message_key, message_params FROM system_logs",
        )
        .fetch_one(&log_db)
        .await
        .unwrap();
        assert_eq!(row.0, "request_body_too_large");
        assert_eq!(row.1, "logs.sysLog.request_body_too_large");
        let params: Value = serde_json::from_str(&row.2).unwrap();
        assert_eq!(params["agent_id"], "codex");
        assert_eq!(params["method"], "POST");
        assert_eq!(params["path"], "/responses");
        assert_eq!(params["limit_mb"], 1);
        assert_eq!(params["content_length"], one_mib + 1);
        assert!(!row.2.contains("SECRET_IMAGE_PAYLOAD"));

        // 热生效：调高上限后立刻允许 1 MiB + 1 字节通过
        sqlx::query("UPDATE gateway_settings SET max_request_body_mb = 2 WHERE id = 1")
            .execute(&db)
            .await
            .unwrap();
        let passed = read_request_body(
            &db,
            &log_db,
            "codex",
            &method,
            "/responses",
            &headers,
            Body::from(oversized),
            false,
        )
        .await
        .expect("raising limit should apply immediately");
        assert_eq!(passed.len(), one_mib + 1);

        db.close().await;
        log_db.close().await;
        let _ = std::fs::remove_dir_all(&temp_dir);
    }
}
