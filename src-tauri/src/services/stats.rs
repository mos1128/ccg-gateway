use crate::config::get_data_dir;
use crate::db::models::RequestLogInfo;
use crate::services::cost::PriceSnapshot;
use crate::time::{local_date_from_timestamp, now_timestamp, today_local_date};
use chrono::{Duration, Local, NaiveDate};
use sqlx::SqlitePool;
use std::path::PathBuf;

const REQUEST_DETAIL_DIR: &str = "request-bodies";

/// Record a request in the daily usage statistics
pub async fn record_request(
    stats_db: &SqlitePool,
    provider_name: &str,
    cli_type: &str,
    model_id: Option<&str>,
    source_model: Option<&str>,
    success: bool,
    elapsed_ms: i64,
    input_tokens: i64,
    cache_read_input_tokens: i64,
    cache_creation_input_tokens: i64,
    output_tokens: i64,
    total_cost: f64,
) -> Result<(), sqlx::Error> {
    let today = today_local_date();
    let stat_model_id = model_id.or(source_model).unwrap_or("未知模型");

    sqlx::query(
        r#"
        INSERT INTO usage_daily_model (usage_date, cli_type, provider_name, model_id, request_count, success_count, failure_count, input_tokens, cache_read_input_tokens, cache_creation_input_tokens, output_tokens, elapsed_ms, total_cost)
        VALUES (?, ?, ?, ?, 1, ?, ?, ?, ?, ?, ?, ?, ?)
        ON CONFLICT(usage_date, cli_type, provider_name, model_id) DO UPDATE SET
            request_count = request_count + 1,
            success_count = success_count + excluded.success_count,
            failure_count = failure_count + excluded.failure_count,
            input_tokens = input_tokens + excluded.input_tokens,
            cache_read_input_tokens = cache_read_input_tokens + excluded.cache_read_input_tokens,
            cache_creation_input_tokens = cache_creation_input_tokens + excluded.cache_creation_input_tokens,
            output_tokens = output_tokens + excluded.output_tokens,
            elapsed_ms = elapsed_ms + excluded.elapsed_ms,
            total_cost = COALESCE(total_cost, 0) + excluded.total_cost
        "#,
    )
    .bind(&today)
    .bind(cli_type)
    .bind(provider_name)
    .bind(stat_model_id)
    .bind(if success { 1 } else { 0 })
    .bind(if success { 0 } else { 1 })
    .bind(input_tokens)
    .bind(cache_read_input_tokens)
    .bind(cache_creation_input_tokens)
    .bind(output_tokens)
    .bind(elapsed_ms)
    .bind(total_cost)
    .execute(stats_db)
    .await?;

    Ok(())
}

pub async fn clear_usage_stats(stats_db: &SqlitePool) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM usage_daily_model")
        .execute(stats_db)
        .await?;
    sqlx::query("VACUUM").execute(stats_db).await?;
    Ok(())
}

fn request_log_detail_day(created_at: i64) -> String {
    local_date_from_timestamp(created_at)
}

fn request_log_detail_path_for_day(log_id: i64, day: &str, name: &str) -> Option<PathBuf> {
    match name {
        "client.body" | "forward.body" | "provider.body" | "client.headers" | "forward.headers"
        | "provider.headers" => Some(
            get_data_dir()
                .join(REQUEST_DETAIL_DIR)
                .join(day)
                .join(format!("{}-{}", log_id, name)),
        ),
        _ => None,
    }
}

fn request_log_detail_path(log_id: i64, created_at: i64, name: &str) -> Option<PathBuf> {
    request_log_detail_path_for_day(log_id, &request_log_detail_day(created_at), name)
}

async fn write_request_log_detail(
    log_id: i64,
    created_at: i64,
    name: &str,
    content: Option<&String>,
) {
    let Some(content) = content else {
        return;
    };
    let Some(path) = request_log_detail_path(log_id, created_at, name) else {
        return;
    };
    let Some(parent) = path.parent() else {
        return;
    };

    if let Err(e) = tokio::fs::create_dir_all(parent).await {
        tracing::error!(error = %e, path = %parent.display(), "Failed to create request body directory");
        return;
    }

    let tmp_path = path.with_file_name(format!(
        "{}.{}.tmp",
        path.file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("body"),
        uuid::Uuid::new_v4()
    ));

    if let Err(e) = tokio::fs::write(&tmp_path, content.as_bytes()).await {
        tracing::error!(error = %e, path = %tmp_path.display(), "Failed to write request detail file");
        return;
    }

    let _ = tokio::fs::remove_file(&path).await;
    if let Err(e) = tokio::fs::rename(&tmp_path, &path).await {
        let _ = tokio::fs::remove_file(&tmp_path).await;
        tracing::error!(error = %e, path = %path.display(), "Failed to finalize request detail file");
    }
}

async fn write_request_log_details(log_id: i64, created_at: i64, info: &RequestLogInfo) {
    write_request_log_detail(
        log_id,
        created_at,
        "client.headers",
        info.client_headers.as_ref(),
    )
    .await;
    write_request_log_detail(log_id, created_at, "client.body", info.client_body.as_ref()).await;
    write_request_log_detail(
        log_id,
        created_at,
        "forward.headers",
        info.forward_headers.as_ref(),
    )
    .await;
    write_request_log_detail(
        log_id,
        created_at,
        "forward.body",
        info.forward_body.as_ref(),
    )
    .await;
    write_request_log_detail(
        log_id,
        created_at,
        "provider.headers",
        info.provider_headers.as_ref(),
    )
    .await;
    write_request_log_detail(
        log_id,
        created_at,
        "provider.body",
        info.provider_body.as_ref(),
    )
    .await;
}

pub async fn read_request_log_detail(log_id: i64, created_at: i64, name: &str) -> Option<String> {
    let path = request_log_detail_path(log_id, created_at, name)?;
    match tokio::fs::read_to_string(&path).await {
        Ok(content) => Some(content),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => {
            tracing::warn!(error = %e, path = %path.display(), "Failed to read request detail file");
            None
        }
    }
}

pub async fn clear_request_log_detail_files() -> std::io::Result<()> {
    let dir = get_data_dir().join(REQUEST_DETAIL_DIR);
    match tokio::fs::remove_dir_all(&dir).await {
        Ok(_) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
    }
}

pub async fn cleanup_request_log_detail_files(retention_days: i64) -> std::io::Result<()> {
    if retention_days <= 0 {
        return Ok(());
    }

    let dir = get_data_dir().join(REQUEST_DETAIL_DIR);
    let mut entries = match tokio::fs::read_dir(&dir).await {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e),
    };

    let cutoff = Local::now().date_naive() - Duration::days(retention_days);
    while let Some(entry) = entries.next_entry().await? {
        let file_type = entry.file_type().await?;
        if !file_type.is_dir() {
            continue;
        }

        let Some(day) = entry.file_name().to_str().map(str::to_string) else {
            continue;
        };
        let Ok(day) = NaiveDate::parse_from_str(&day, "%Y-%m-%d") else {
            continue;
        };

        if day < cutoff {
            let path = entry.path();
            if let Err(e) = tokio::fs::remove_dir_all(&path).await {
                tracing::warn!(
                    error = %e,
                    path = %path.display(),
                    "Failed to remove expired request detail directory"
                );
            }
        }
    }

    Ok(())
}

/// Record a request log entry, returns the inserted log ID
pub async fn record_request_log(
    log_db: &SqlitePool,
    cli_type: &str,
    protocol: &str,
    upstream_protocol: Option<&str>,
    provider_id: i64,
    profile: &str,
    provider_name: &str,
    model_id: Option<&str>,
    status_code: Option<u16>,
    elapsed_ms: i64,
    first_byte_ms: i64,
    input_tokens: i64,
    cache_read_input_tokens: i64,
    cache_creation_input_tokens: i64,
    cache_creation_1h_input_tokens: i64,
    output_tokens: i64,
    client_method: &str,
    client_path: &str,
    source_model: Option<&str>,
    target_model: Option<&str>,
    info: Option<RequestLogInfo>,
    price: &PriceSnapshot,
) -> Result<i64, sqlx::Error> {
    let now = now_timestamp();
    let info = info.unwrap_or_default();

    let result = sqlx::query(
        r#"
        INSERT INTO request_logs (created_at, finished_at, cli_type, protocol, upstream_protocol, provider_id, profile, provider_name, model_id, status_code, elapsed_ms, first_byte_ms, input_tokens, cache_read_input_tokens, cache_creation_input_tokens, cache_creation_1h_input_tokens, output_tokens, client_method, client_path, forward_url, error_message, error_source, error_code, error_params, source_model, target_model, price_input_per_m, price_output_per_m, price_cache_read_per_m, price_cache_creation_per_m, price_cache_creation_1h_per_m, price_multiplier, price_tier_threshold, price_source)
        VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
        "#,
    )
    .bind(now)
    .bind(now)
    .bind(cli_type)
    .bind(protocol)
    .bind(upstream_protocol)
    .bind(provider_id)
    .bind(profile)
    .bind(provider_name)
    .bind(model_id)
    .bind(status_code.map(|c| c as i64))
    .bind(elapsed_ms)
    .bind(first_byte_ms)
    .bind(input_tokens)
    .bind(cache_read_input_tokens)
    .bind(cache_creation_input_tokens)
    .bind(cache_creation_1h_input_tokens)
    .bind(output_tokens)
    .bind(client_method)
    .bind(client_path)
    .bind(&info.forward_url)
    .bind(&info.error_message)
    .bind(&info.error_source)
    .bind(&info.error_code)
    .bind(&info.error_params)
    .bind(source_model)
    .bind(target_model)
    .bind(price.price_input_per_m)
    .bind(price.price_output_per_m)
    .bind(price.price_cache_read_per_m)
    .bind(price.price_cache_creation_per_m)
    .bind(price.price_cache_creation_1h_per_m)
    .bind(price.price_multiplier)
    .bind(price.price_tier_threshold)
    .bind(&price.price_source)
    .execute(log_db)
    .await?;

    let log_id = result.last_insert_rowid();
    write_request_log_details(log_id, now, &info).await;
    Ok(log_id)
}

pub async fn start_request_log(
    log_db: &SqlitePool,
    cli_type: &str,
    protocol: &str,
    upstream_protocol: Option<&str>,
    provider_id: i64,
    profile: &str,
    provider_name: &str,
    model_id: Option<&str>,
    client_method: &str,
    client_path: &str,
    forward_url: Option<&str>,
    source_model: Option<&str>,
    target_model: Option<&str>,
) -> Result<i64, sqlx::Error> {
    let now = now_timestamp();

    let result = sqlx::query(
        r#"
        INSERT INTO request_logs (created_at, finished_at, cli_type, protocol, upstream_protocol, provider_id, profile, provider_name, model_id, client_method, client_path, forward_url, source_model, target_model)
        VALUES (?, NULL, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
        "#,
    )
    .bind(now)
    .bind(cli_type)
    .bind(protocol)
    .bind(upstream_protocol)
    .bind(provider_id)
    .bind(profile)
    .bind(provider_name)
    .bind(model_id)
    .bind(client_method)
    .bind(client_path)
    .bind(forward_url)
    .bind(source_model)
    .bind(target_model)
    .execute(log_db)
    .await?;

    Ok(result.last_insert_rowid())
}

pub async fn finish_request_log(
    log_db: &SqlitePool,
    log_id: i64,
    cli_type: &str,
    protocol: &str,
    upstream_protocol: Option<&str>,
    provider_id: i64,
    profile: &str,
    provider_name: &str,
    model_id: Option<&str>,
    status_code: Option<u16>,
    elapsed_ms: i64,
    first_byte_ms: i64,
    input_tokens: i64,
    cache_read_input_tokens: i64,
    cache_creation_input_tokens: i64,
    cache_creation_1h_input_tokens: i64,
    output_tokens: i64,
    client_method: &str,
    client_path: &str,
    source_model: Option<&str>,
    target_model: Option<&str>,
    info: Option<RequestLogInfo>,
    price: &PriceSnapshot,
) -> Result<(), sqlx::Error> {
    let (created_at,) =
        sqlx::query_as::<_, (i64,)>("SELECT created_at FROM request_logs WHERE id = ?")
            .bind(log_id)
            .fetch_one(log_db)
            .await?;
    let finished_at = now_timestamp();
    let info = info.unwrap_or_default();

    sqlx::query(
        r#"
        UPDATE request_logs
        SET finished_at = ?, cli_type = ?, protocol = ?, upstream_protocol = ?, provider_id = ?, profile = ?,
            provider_name = ?, model_id = ?, status_code = ?,
            elapsed_ms = ?, first_byte_ms = ?, input_tokens = ?, cache_read_input_tokens = ?,
            cache_creation_input_tokens = ?, cache_creation_1h_input_tokens = ?, output_tokens = ?, client_method = ?, client_path = ?,
            forward_url = ?, error_message = ?, error_source = ?, error_code = ?, error_params = ?,
            source_model = ?, target_model = ?,
            price_input_per_m = ?, price_output_per_m = ?, price_cache_read_per_m = ?,
            price_cache_creation_per_m = ?, price_cache_creation_1h_per_m = ?, price_multiplier = ?, price_tier_threshold = ?,
            price_source = ?
        WHERE id = ?
        "#,
    )
    .bind(finished_at)
    .bind(cli_type)
    .bind(protocol)
    .bind(upstream_protocol)
    .bind(provider_id)
    .bind(profile)
    .bind(provider_name)
    .bind(model_id)
    .bind(status_code.map(|c| c as i64))
    .bind(elapsed_ms)
    .bind(first_byte_ms)
    .bind(input_tokens)
    .bind(cache_read_input_tokens)
    .bind(cache_creation_input_tokens)
    .bind(cache_creation_1h_input_tokens)
    .bind(output_tokens)
    .bind(client_method)
    .bind(client_path)
    .bind(&info.forward_url)
    .bind(&info.error_message)
    .bind(&info.error_source)
    .bind(&info.error_code)
    .bind(&info.error_params)
    .bind(source_model)
    .bind(target_model)
    .bind(price.price_input_per_m)
    .bind(price.price_output_per_m)
    .bind(price.price_cache_read_per_m)
    .bind(price.price_cache_creation_per_m)
    .bind(price.price_cache_creation_1h_per_m)
    .bind(price.price_multiplier)
    .bind(price.price_tier_threshold)
    .bind(&price.price_source)
    .bind(log_id)
    .execute(log_db)
    .await?;

    write_request_log_details(log_id, created_at, &info).await;
    Ok(())
}

pub async fn update_request_log_first_byte(
    log_db: &SqlitePool,
    log_id: i64,
    first_byte_ms: i64,
) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE request_logs SET first_byte_ms = ? WHERE id = ? AND finished_at IS NULL")
        .bind(first_byte_ms)
        .bind(log_id)
        .execute(log_db)
        .await?;
    Ok(())
}

pub async fn cancel_request_log(
    log_db: &SqlitePool,
    log_id: i64,
    status_code: u16,
    elapsed_ms: i64,
    first_byte_ms: i64,
    error_message: &str,
    error_code: &str,
) -> Result<bool, sqlx::Error> {
    let finished_at = now_timestamp();
    let result = sqlx::query(
        r#"
        UPDATE request_logs
        SET finished_at = ?, status_code = ?, elapsed_ms = ?,
            first_byte_ms = CASE WHEN first_byte_ms > 0 THEN first_byte_ms ELSE ? END,
            error_message = COALESCE(error_message, ?),
            error_source = COALESCE(error_source, 'gateway'),
            error_code = COALESCE(error_code, ?)
        WHERE id = ? AND finished_at IS NULL
        "#,
    )
    .bind(finished_at)
    .bind(status_code as i64)
    .bind(elapsed_ms)
    .bind(first_byte_ms)
    .bind(error_message)
    .bind(error_code)
    .bind(log_id)
    .execute(log_db)
    .await?;

    Ok(result.rows_affected() > 0)
}

/// 记录一条结构化系统日志：`message` 列存 key 作为兜底文本，
/// 前端按 `message_key` + `message_params` 用当前语言渲染。
pub async fn record_system_log_event(
    log_db: &SqlitePool,
    event_type: &str,
    message_key: &str,
    params: serde_json::Value,
) -> Result<(), sqlx::Error> {
    let now = now_timestamp();

    sqlx::query(
        r#"
        INSERT INTO system_logs (created_at, event_type, message, message_key, message_params)
        VALUES (?, ?, ?, ?, ?)
        "#,
    )
    .bind(now)
    .bind(event_type)
    .bind(message_key)
    .bind(message_key)
    .bind(params.to_string())
    .execute(log_db)
    .await?;

    Ok(())
}

pub async fn record_system_log_event_dedup(
    log_db: &SqlitePool,
    event_type: &str,
    message_key: &str,
    params: serde_json::Value,
    window_seconds: i64,
) -> Result<bool, sqlx::Error> {
    let now = now_timestamp();
    let params_text = params.to_string();
    let duplicate: Option<(i64,)> = sqlx::query_as(
        "SELECT id FROM system_logs
         WHERE event_type = ? AND message_key = ? AND message_params = ? AND created_at >= ?
         ORDER BY id DESC LIMIT 1",
    )
    .bind(event_type)
    .bind(message_key)
    .bind(&params_text)
    .bind(now - window_seconds.max(0))
    .fetch_optional(log_db)
    .await?;
    if duplicate.is_some() {
        return Ok(false);
    }
    record_system_log_event(log_db, event_type, message_key, params).await?;
    Ok(true)
}
