use crate::db::models::TestProviderResult;
use crate::time::now_timestamp;
use sqlx::SqlitePool;
use std::collections::HashMap;
use std::sync::{OnceLock, RwLock};

/// Default timeout (seconds) used when the DB setting is unavailable.
const DEFAULT_STREAM_FIRST_BYTE_TIMEOUT: u64 = 30;
const MIN_RATE_LIMIT_SECS: u64 = 5;
const MAX_RATE_LIMIT_SECS: u64 = 300;
pub const DEFAULT_MODEL_COOLDOWN_SECS: u64 = 600;

#[derive(Default)]
struct RuntimeCooldowns {
    rate_limits: HashMap<i64, i64>,
    model_cooldowns: HashMap<(i64, String), i64>,
}

fn runtime_cooldowns() -> &'static RwLock<RuntimeCooldowns> {
    static STORE: OnceLock<RwLock<RuntimeCooldowns>> = OnceLock::new();
    STORE.get_or_init(|| RwLock::new(RuntimeCooldowns::default()))
}

fn normalize_model_key(model: &str) -> String {
    model.trim().to_ascii_lowercase()
}

pub fn set_provider_rate_limit(provider_id: i64, retry_after_secs: u64) {
    let duration = retry_after_secs.clamp(MIN_RATE_LIMIT_SECS, MAX_RATE_LIMIT_SECS) as i64;
    let until = now_timestamp() + duration;
    if let Ok(mut store) = runtime_cooldowns().write() {
        store.rate_limits.insert(provider_id, until);
    }
}

pub fn get_provider_rate_limit_until(provider_id: i64) -> Option<i64> {
    let now = now_timestamp();
    let store = runtime_cooldowns().read().ok()?;
    let until = *store.rate_limits.get(&provider_id)?;
    (until > now).then_some(until)
}

pub fn set_provider_model_cooldown(provider_id: i64, model: &str, duration_secs: u64) {
    let key = normalize_model_key(model);
    if key.is_empty() {
        return;
    }
    let until = now_timestamp() + duration_secs.max(1) as i64;
    if let Ok(mut store) = runtime_cooldowns().write() {
        store.model_cooldowns.insert((provider_id, key), until);
    }
}

pub fn get_provider_model_cooldown_until(provider_id: i64, model: &str) -> Option<i64> {
    let key = normalize_model_key(model);
    if key.is_empty() {
        return None;
    }
    let now = now_timestamp();
    let store = runtime_cooldowns().read().ok()?;
    let until = *store.model_cooldowns.get(&(provider_id, key))?;
    (until > now).then_some(until)
}

pub fn clear_provider_rate_limit(provider_id: i64) {
    if let Ok(mut store) = runtime_cooldowns().write() {
        store.rate_limits.remove(&provider_id);
    }
}

pub fn clear_provider_model_cooldown(provider_id: i64, model: &str) {
    let key = normalize_model_key(model);
    if key.is_empty() {
        return;
    }
    if let Ok(mut store) = runtime_cooldowns().write() {
        store.model_cooldowns.remove(&(provider_id, key));
    }
}

pub fn clear_runtime_cooldowns(provider_id: i64) {
    if let Ok(mut store) = runtime_cooldowns().write() {
        store.rate_limits.remove(&provider_id);
        store
            .model_cooldowns
            .retain(|(pid, _), _| *pid != provider_id);
    }
}

/// Read `stream_first_byte_timeout` from timeout_settings.
/// Falls back to 30s if the row is missing or the query fails.
pub async fn get_stream_first_byte_timeout(db: &SqlitePool) -> u64 {
    sqlx::query_as::<_, (i64,)>(
        "SELECT stream_first_byte_timeout FROM timeout_settings WHERE id = 1",
    )
    .fetch_optional(db)
    .await
    .ok()
    .flatten()
    .map(|(v,)| v as u64)
    .unwrap_or(DEFAULT_STREAM_FIRST_BYTE_TIMEOUT)
}

/// Record a successful request for a provider.
/// Resets consecutive_failures to 0, but never lifts an active blacklist:
/// in-flight requests that started before the breaker opened must not
/// shorten the cooldown.
/// Returns true when the provider actually recovered (had failures and
/// was not currently blacklisted).
pub async fn record_success(db: &SqlitePool, provider_id: i64) -> Result<bool, sqlx::Error> {
    clear_provider_rate_limit(provider_id);
    let now = now_timestamp();
    let mut tx = db.begin().await?;

    let state: Option<(i64, Option<i64>)> = sqlx::query_as(
        "SELECT consecutive_failures, blacklisted_until FROM providers WHERE id = ?",
    )
    .bind(provider_id)
    .fetch_optional(&mut *tx)
    .await?;

    let Some((failures, blacklisted_until)) = state else {
        tx.commit().await?;
        return Ok(false);
    };

    if blacklisted_until.is_some_and(|until| until > now) {
        tx.commit().await?;
        return Ok(false);
    }

    let result = sqlx::query(
        r#"
        UPDATE providers
        SET consecutive_failures = 0,
            blacklisted_until = NULL,
            updated_at = ?
        WHERE id = ?
          AND (blacklisted_until IS NULL OR blacklisted_until <= ?)
        "#,
    )
    .bind(now)
    .bind(provider_id)
    .bind(now)
    .execute(&mut *tx)
    .await?;

    tx.commit().await?;

    Ok(result.rows_affected() > 0 && failures > 0)
}

/// 档位被清空或异常时的兜底：连续失败 5 次拉黑 10 分钟。
const FALLBACK_TIER_FAILURE_COUNT: i64 = 5;
const FALLBACK_TIER_BLACKLIST_MINUTES: i64 = 10;

/// Record a failed request for a provider.
/// 阶梯熔断：失败计数跨冷却期保留（成功一次才清零，冷却到期不清零，
/// 否则高于第一档的档位永远数不到）。计数命中某档的 failure_count 时，
/// 取满足条件的最高档按该档时长拉黑。冷却期内到达的在途失败不计数，
/// 避免冷却被反复续期。
/// Uses a single write transaction to avoid lost updates under concurrent failures.
/// Returns (was_blacklisted, provider_name) tuple
pub async fn record_failure(
    db: &SqlitePool,
    provider_id: i64,
) -> Result<(bool, String), sqlx::Error> {
    let now = now_timestamp();
    let mut tx = db.begin().await?;

    let result = sqlx::query(
        r#"
        UPDATE providers
        SET consecutive_failures = consecutive_failures + 1,
            updated_at = ?
        WHERE id = ?
          AND (blacklisted_until IS NULL OR blacklisted_until <= ?)
        "#,
    )
    .bind(now)
    .bind(provider_id)
    .bind(now)
    .execute(&mut *tx)
    .await?;

    if result.rows_affected() == 0 {
        // 冷却期内的在途失败：不计数也不拉黑。
        tx.commit().await?;
        return Ok((false, String::new()));
    }

    let provider: Option<(String, i64)> =
        sqlx::query_as("SELECT name, consecutive_failures FROM providers WHERE id = ?")
            .bind(provider_id)
            .fetch_optional(&mut *tx)
            .await?;

    let Some((provider_name, failures)) = provider else {
        tx.commit().await?;
        return Ok((false, String::new()));
    };

    // 命中的最高档：失败次数达到越多，拉黑越久。
    let minutes = match_tier_minutes(&mut tx, provider_id, failures).await?;

    let should_blacklist = minutes.is_some();
    if let Some(minutes) = minutes {
        sqlx::query(
            "UPDATE providers SET blacklisted_until = ? + ? * 60, updated_at = ? WHERE id = ?",
        )
        .bind(now)
        .bind(minutes)
        .bind(now)
        .bind(provider_id)
        .execute(&mut *tx)
        .await?;
    }

    tx.commit().await?;

    if should_blacklist {
        tracing::warn!(
            provider_id = provider_id,
            failures = failures,
            "Provider blacklisted due to consecutive failures"
        );
    }

    Ok((should_blacklist, provider_name))
}

/// 401/403/404 专用：凭证/资源错误不会自愈，直接按最小档拉黑，
/// 不再给试探机会。失败计数保持不变（这类错误与渠道健康度无关）；
/// 已在冷却期内的重复调用不续期。
/// Returns (was_blacklisted, provider_name) tuple
pub async fn blacklist_first_tier(
    db: &SqlitePool,
    provider_id: i64,
) -> Result<(bool, String), sqlx::Error> {
    let now = now_timestamp();
    let mut tx = db.begin().await?;

    let provider: Option<(String, Option<i64>)> =
        sqlx::query_as("SELECT name, blacklisted_until FROM providers WHERE id = ?")
            .bind(provider_id)
            .fetch_optional(&mut *tx)
            .await?;

    let Some((provider_name, blacklisted_until)) = provider else {
        tx.commit().await?;
        return Ok((false, String::new()));
    };

    if blacklisted_until.is_some_and(|until| until > now) {
        // 已在冷却中：在途请求的重复 401/403/404 不续期。
        tx.commit().await?;
        return Ok((false, provider_name));
    }

    let minutes: i64 = sqlx::query_as::<_, (i64,)>(
        "SELECT blacklist_minutes FROM provider_blacklist_tier WHERE provider_id = ? ORDER BY failure_count ASC LIMIT 1",
    )
    .bind(provider_id)
    .fetch_optional(&mut *tx)
    .await?
    .map(|(minutes,)| minutes.max(1))
    .unwrap_or(FALLBACK_TIER_BLACKLIST_MINUTES);

    let result = sqlx::query(
        r#"
        UPDATE providers
        SET blacklisted_until = ? + ? * 60,
            updated_at = ?
        WHERE id = ?
          AND (blacklisted_until IS NULL OR blacklisted_until <= ?)
        "#,
    )
    .bind(now)
    .bind(minutes)
    .bind(now)
    .bind(provider_id)
    .bind(now)
    .execute(&mut *tx)
    .await?;

    tx.commit().await?;

    Ok((result.rows_affected() > 0, provider_name))
}

/// 取失败次数命中的最高档时长；无档位配置时回退到兜底档。
async fn match_tier_minutes(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    provider_id: i64,
    failures: i64,
) -> Result<Option<i64>, sqlx::Error> {
    let tiers: Vec<(i64, i64)> = sqlx::query_as(
        "SELECT failure_count, blacklist_minutes FROM provider_blacklist_tier WHERE provider_id = ? ORDER BY failure_count DESC",
    )
    .bind(provider_id)
    .fetch_all(&mut **tx)
    .await?;

    if tiers.is_empty() {
        return Ok(
            (failures >= FALLBACK_TIER_FAILURE_COUNT).then_some(FALLBACK_TIER_BLACKLIST_MINUTES)
        );
    }

    // 已按 failure_count 降序：第一个满足的即最高档。
    Ok(tiers
        .iter()
        .find(|(failure_count, _)| *failure_count <= failures)
        .map(|(_, minutes)| (*minutes).max(1)))
}

/// Reset provider failures and remove blacklist
pub async fn reset_failures(db: &SqlitePool, provider_id: i64) -> Result<(), sqlx::Error> {
    let now = now_timestamp();

    sqlx::query(
        r#"
        UPDATE providers
        SET consecutive_failures = 0,
            blacklisted_until = NULL,
            updated_at = ?
        WHERE id = ?
        "#,
    )
    .bind(now)
    .bind(provider_id)
    .execute(db)
    .await?;

    Ok(())
}

/// Test a single provider's model availability using streaming.
/// Sends a lightweight request with stream=true, succeeds on first chunk received.
pub async fn test_provider_model(
    db: &SqlitePool,
    provider_id: i64,
    model_name: &str,
    test_text: Option<&str>,
    timeout_secs: u64,
) -> TestProviderResult {
    // 1. Load provider
    let provider = match sqlx::query_as::<_, crate::db::models::Provider>(
        "SELECT * FROM providers WHERE id = ?",
    )
    .bind(provider_id)
    .fetch_optional(db)
    .await
    {
        Ok(Some(p)) => p,
        Ok(None) => {
            return TestProviderResult {
                provider_id,
                provider_name: "Unknown".to_string(),
                actual_model: model_name.to_string(),
                status_code: None,
                elapsed_ms: 0,
                response_text: "Provider not found".to_string(),
                request_url: String::new(),
                request_headers: String::new(),
                request_body: String::new(),
                response_headers: String::new(),
                response_body: String::new(),
            };
        }
        Err(e) => {
            return TestProviderResult {
                provider_id,
                provider_name: "Unknown".to_string(),
                actual_model: model_name.to_string(),
                status_code: None,
                elapsed_ms: 0,
                response_text: format!("DB error: {}", e),
                request_url: String::new(),
                request_headers: String::new(),
                request_body: String::new(),
                response_headers: String::new(),
                response_body: String::new(),
            };
        }
    };

    let provider_name = provider.name.clone();
    let cli_type = provider.cli_type.clone();
    let base_url = provider.base_url.trim_end_matches('/').to_string();
    let protocol = match provider.protocol.parse::<crate::db::models::Protocol>() {
        Ok(protocol) => protocol,
        Err(error) => {
            return TestProviderResult {
                provider_id,
                provider_name,
                actual_model: model_name.to_string(),
                status_code: None,
                elapsed_ms: 0,
                response_text: error,
                request_url: String::new(),
                request_headers: String::new(),
                request_body: String::new(),
                response_headers: String::new(),
                response_body: String::new(),
            };
        }
    };

    // 2. Resolve model mapping
    let model_maps = sqlx::query_as::<_, crate::db::models::ProviderModelMap>(
        "SELECT * FROM provider_model_map WHERE provider_id = ? AND enabled = 1 ORDER BY id",
    )
    .bind(provider_id)
    .fetch_all(db)
    .await
    .unwrap_or_default();

    let mut actual_model = model_name.to_string();
    for map in &model_maps {
        if crate::services::proxy::wildcard_match(&map.source_model, model_name) {
            actual_model = map.target_model.clone();
            break;
        }
    }

    // 3. Build a synthetic Agent request from the probe template, then route it
    //    through the same upstream-request constructor used by real forwarding.
    //    This keeps auth injection, hop-by-hop filtering, and UA override in one
    //    place; the only difference from a real request is that the body and
    //    Agent-specific headers come from the template (refined by captured
    //    headers) instead of a live CLI.
    let client = {
        static TEST_CLIENT: std::sync::OnceLock<reqwest::Client> = std::sync::OnceLock::new();
        TEST_CLIENT
            .get_or_init(|| reqwest::Client::builder().build().unwrap_or_default())
            .clone()
    };

    let probe =
        crate::services::proxy::build_probe_request(&cli_type, protocol, &actual_model, test_text);

    // Assemble the synthetic client header map: start from the template's
    // Agent-specific headers, then let captured headers (if any) refine the UA
    // / anthropic-beta so the probe stays close to the currently installed CLI.
    let mut client_headers = axum::http::HeaderMap::new();
    if let Ok(v) = reqwest::header::HeaderValue::from_str("application/json") {
        client_headers.insert(reqwest::header::CONTENT_TYPE, v);
    }
    for (name, value) in &probe.extra_headers {
        if let (Ok(n), Ok(v)) = (
            reqwest::header::HeaderName::from_bytes(name.as_bytes()),
            reqwest::header::HeaderValue::from_str(value),
        ) {
            client_headers.insert(n, v);
        }
    }
    apply_captured_header_override(&mut client_headers, &cli_type, protocol);

    let url = crate::services::proxy::join_upstream_url(&base_url, &probe.path);

    let request = match crate::services::proxy::build_upstream_request(
        &client,
        &provider,
        protocol,
        &url,
        &client_headers,
        probe.body.clone(),
        probe.method.clone(),
    ) {
        Ok(req) => req,
        Err(e) => {
            return TestProviderResult {
                provider_id,
                provider_name,
                actual_model,
                status_code: None,
                elapsed_ms: 0,
                response_text: format!("Failed to build request: {}", e),
                request_url: url,
                request_headers: headers_to_json(&client_headers),
                request_body: String::from_utf8_lossy(&probe.body).into_owned(),
                response_headers: String::new(),
                response_body: String::new(),
            };
        }
    };

    let request_body = String::from_utf8_lossy(&probe.body).into_owned();
    let request_headers = headers_to_json(request.headers());

    // Log request details
    tracing::info!(
        "[模型测试] {}\nURL: {}\nHeaders: {}\nBody: {}",
        provider_name,
        url,
        request_headers,
        request_body
    );

    // 4. Send request, measure time to first chunk
    let start = std::time::Instant::now();
    let response = match tokio::time::timeout(
        std::time::Duration::from_secs(timeout_secs),
        client.execute(request),
    )
    .await
    {
        Ok(r) => r,
        Err(_) => {
            return TestProviderResult {
                provider_id,
                provider_name,
                actual_model,
                status_code: None,
                elapsed_ms: start.elapsed().as_millis() as u64,
                response_text: crate::tr!("test.timeout"),
                request_url: url,
                request_headers,
                request_body,
                response_headers: String::new(),
                response_body: String::new(),
            };
        }
    };
    let elapsed_ms = start.elapsed().as_millis() as u64;

    match response {
        Ok(resp) => {
            let status_code = resp.status().as_u16();
            let response_headers = headers_to_json(resp.headers());
            if status_code >= 200 && status_code < 300 && probe.streaming {
                // Stream mode: wait for first chunk only
                use futures_util::StreamExt;
                let mut stream = resp.bytes_stream();
                let first_chunk = tokio::time::timeout(
                    std::time::Duration::from_secs(timeout_secs),
                    stream.next(),
                )
                .await;
                let first_chunk_ms = start.elapsed().as_millis() as u64;

                let (response_text, raw_chunk) = match first_chunk {
                    Ok(Some(Ok(bytes))) => {
                        let text = String::from_utf8_lossy(&bytes).to_string();
                        (crate::tr!("test.success"), text)
                    }
                    Ok(Some(Err(e))) => (crate::tr!("test.stream_error", e), String::new()),
                    Ok(None) => (crate::tr!("test.empty_stream"), String::new()),
                    Err(_) => (crate::tr!("test.stream_timeout"), String::new()),
                };

                TestProviderResult {
                    provider_id,
                    provider_name,
                    actual_model,
                    status_code: Some(status_code),
                    elapsed_ms: first_chunk_ms,
                    response_text,
                    request_url: url,
                    request_headers,
                    request_body,
                    response_headers,
                    response_body: raw_chunk,
                }
            } else {
                let body_text = resp.text().await.unwrap_or_default();
                let success = status_code >= 200 && status_code < 300;
                TestProviderResult {
                    provider_id,
                    provider_name,
                    actual_model,
                    status_code: Some(status_code),
                    elapsed_ms,
                    response_text: if success {
                        crate::tr!("test.success")
                    } else {
                        body_text.clone()
                    },
                    request_url: url,
                    request_headers,
                    request_body,
                    response_headers,
                    response_body: body_text,
                }
            }
        }
        Err(e) => TestProviderResult {
            provider_id,
            provider_name,
            actual_model,
            status_code: None,
            elapsed_ms,
            response_text: format!("{}", e),
            request_url: url,
            request_headers,
            request_body,
            response_headers: String::new(),
            response_body: String::new(),
        },
    }
}

/// Convert headers to formatted JSON string
fn headers_to_json(headers: &reqwest::header::HeaderMap) -> String {
    let mut map = serde_json::Map::new();
    for (name, value) in headers.iter() {
        let key = name.as_str().to_string();
        let val = value.to_str().unwrap_or("<binary>").to_string();
        map.insert(key, serde_json::Value::String(val));
    }
    serde_json::to_string_pretty(&map).unwrap_or_default()
}

/// Refine the synthetic probe headers with values learned from real CLI
/// traffic, when available. Claude reuses the captured `anthropic-beta`;
/// Codex/Gemini reuse the captured `user-agent`. Falls back silently to the
/// template defaults when no capture exists (cold start).
fn apply_captured_header_override(
    headers: &mut axum::http::HeaderMap,
    agent_id: &str,
    protocol: crate::db::models::Protocol,
) {
    for (key, value) in crate::services::proxy::get_captured_headers(agent_id, protocol) {
        if let (Ok(name), Ok(value)) = (
            axum::http::HeaderName::from_bytes(key.as_bytes()),
            axum::http::HeaderValue::from_str(&value),
        ) {
            headers.insert(name, value);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runtime_cooldowns_isolate_models_and_clear_cleanly() {
        let pid = i64::MAX - 42;
        clear_runtime_cooldowns(pid);

        set_provider_rate_limit(pid, 1);
        let rl = get_provider_rate_limit_until(pid).expect("should clamp to >= 5s");
        assert!(rl >= now_timestamp() + 4);

        set_provider_model_cooldown(pid, "Claude-Haiku-4-5", 60);
        assert!(get_provider_model_cooldown_until(pid, "claude-haiku-4-5").is_some());
        assert!(get_provider_model_cooldown_until(pid, "claude-sonnet-4-5").is_none());

        clear_provider_model_cooldown(pid, "claude-haiku-4-5");
        assert!(get_provider_model_cooldown_until(pid, "claude-haiku-4-5").is_none());

        set_provider_model_cooldown(pid, "model-a", 60);
        clear_runtime_cooldowns(pid);
        assert!(get_provider_rate_limit_until(pid).is_none());
        assert!(get_provider_model_cooldown_until(pid, "model-a").is_none());
    }
}
