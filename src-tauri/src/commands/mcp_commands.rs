use super::*;

struct McpTarget {
    path: std::path::PathBuf,
    format: crate::db::models::ConfigFormat,
    adapter: Option<crate::db::models::McpAdapter>,
    servers_path: Vec<String>,
}

async fn resolve_mcp_target(db: &SqlitePool, agent_id: &str) -> Result<McpTarget> {
    let agent = crate::services::agent::get_agent(db, agent_id)
        .await
        .map_err(|error| error.to_string())?
        .ok_or_else(|| crate::tr!("err.mcp.agent_unknown", agent_id))?;
    let feature = agent.features.mcp;
    if !feature.enabled {
        return Err(crate::tr!("err.mcp.agent_unsupported", agent_id));
    }
    let file = feature
        .file
        .as_deref()
        .ok_or_else(|| crate::tr!("err.mcp.missing_file", agent_id))?;
    let format = feature
        .format
        .ok_or_else(|| crate::tr!("err.mcp.missing_format", agent_id))?;
    match feature.adapter {
        Some(crate::db::models::McpAdapter::Dsh) => {
            if format != crate::db::models::ConfigFormat::Yaml {
                return Err(crate::tr!("err.mcp.dsh_yaml_only", agent_id));
            }
        }
        _ => {
            if !matches!(
                format,
                crate::db::models::ConfigFormat::Json
                    | crate::db::models::ConfigFormat::Jsonc
                    | crate::db::models::ConfigFormat::Toml
            ) {
                return Err(crate::tr!("err.mcp.format_json_toml_only", agent_id));
            }
            if feature.servers_path.is_empty() {
                return Err(crate::tr!("err.mcp.missing_servers_path", agent_id));
            }
        }
    }
    Ok(McpTarget {
        path: crate::services::cli_config::resolve_cli_config_file(db, agent_id, file).await,
        format,
        adapter: feature.adapter,
        servers_path: feature.servers_path,
    })
}

fn apply_mcp_adapter(
    adapter: Option<crate::db::models::McpAdapter>,
    mcp_name: &str,
    config_json: &str,
) -> Result<String> {
    let Some(adapter) = adapter else {
        return Ok(config_json.to_string());
    };
    let config = serde_json::from_str(config_json)
        .map_err(|error| crate::tr!("err.mcp.json_invalid", error))?;
    let adapted = match adapter {
        crate::db::models::McpAdapter::Opencode => adapt_opencode_mcp(config)?,
        crate::db::models::McpAdapter::Dsh => crate::services::dsh_mcp::adapt(mcp_name, config)?,
    };
    serde_json::to_string(&adapted).map_err(|error| error.to_string())
}

fn adapt_opencode_mcp(config: serde_json::Value) -> Result<serde_json::Value> {
    let server = config
        .as_object()
        .ok_or_else(|| crate::tr!("err.mcp.opencode_object_required"))?;
    let server_type = match server.get("type") {
        Some(serde_json::Value::String(value)) => value.as_str(),
        Some(_) => return Err(crate::tr!("err.mcp.type_string_required")),
        None => match (server.contains_key("command"), server.contains_key("url")) {
            (true, false) => "stdio",
            (false, true) => "http",
            _ => return Err(crate::tr!("err.mcp.service_type_required")),
        },
    };

    let mut adapted = serde_json::Map::new();
    match server_type {
        "stdio" => {
            let command = server
                .get("command")
                .and_then(serde_json::Value::as_str)
                .filter(|command| !command.trim().is_empty())
                .ok_or_else(|| crate::tr!("err.mcp.command_required"))?;
            let mut command = vec![serde_json::json!(command)];
            if let Some(args) = server.get("args") {
                let args = args
                    .as_array()
                    .filter(|args| args.iter().all(serde_json::Value::is_string))
                    .ok_or_else(|| crate::tr!("err.mcp.args_string_array_required"))?;
                command.extend(args.iter().cloned());
            }
            adapted.insert("type".to_string(), serde_json::json!("local"));
            adapted.insert("command".to_string(), serde_json::Value::Array(command));
            if let Some(environment) = server.get("env") {
                if !environment.is_object() {
                    return Err(crate::tr!("err.mcp.env_object_required"));
                }
                adapted.insert("environment".to_string(), environment.clone());
            }
        }
        "sse" | "http" => {
            let url = server
                .get("url")
                .and_then(serde_json::Value::as_str)
                .filter(|url| !url.trim().is_empty())
                .ok_or_else(|| crate::tr!("err.mcp.url_required"))?;
            adapted.insert("type".to_string(), serde_json::json!("remote"));
            adapted.insert("url".to_string(), serde_json::json!(url));
            if let Some(headers) = server.get("headers") {
                if !headers.is_object() {
                    return Err(crate::tr!("err.mcp.headers_object_required"));
                }
                adapted.insert("headers".to_string(), headers.clone());
            }
        }
        value => return Err(crate::tr!("err.mcp.type_unsupported", value)),
    }
    Ok(serde_json::Value::Object(adapted))
}

fn json_value_at<'a>(
    value: &'a serde_json::Value,
    path: &[String],
) -> Option<&'a serde_json::Value> {
    path.iter().try_fold(value, |current, key| current.get(key))
}

fn json_object_at_mut<'a>(
    value: &'a mut serde_json::Value,
    path: &[String],
) -> Option<&'a mut serde_json::Map<String, serde_json::Value>> {
    let current = path
        .iter()
        .try_fold(value, |current, key| current.get_mut(key))?;
    current.as_object_mut()
}

fn ensure_json_object<'a>(
    value: &'a mut serde_json::Value,
    path: &[String],
) -> Result<&'a mut serde_json::Map<String, serde_json::Value>> {
    let mut current = value;
    for key in path {
        let object = current
            .as_object_mut()
            .ok_or_else(|| crate::tr!("err.mcp.path_not_object", path.join(".")))?;
        current = object
            .entry(key.clone())
            .or_insert_with(|| serde_json::json!({}));
    }
    current
        .as_object_mut()
        .ok_or_else(|| crate::tr!("err.mcp.path_not_object", path.join(".")))
}

fn toml_table_at<'a>(table: &'a toml_edit::Table, path: &[String]) -> Option<&'a toml_edit::Table> {
    path.iter().try_fold(table, |current, key| {
        current.get(key).and_then(toml_edit::Item::as_table)
    })
}

fn toml_table_at_mut<'a>(
    table: &'a mut toml_edit::Table,
    path: &[String],
) -> Option<&'a mut toml_edit::Table> {
    let mut current = table;
    for key in path {
        current = current.get_mut(key)?.as_table_mut()?;
    }
    Some(current)
}

fn ensure_toml_table<'a>(
    table: &'a mut toml_edit::Table,
    path: &[String],
) -> Result<&'a mut toml_edit::Table> {
    let mut current = table;
    for key in path {
        if !current.contains_key(key) {
            current.insert(key, toml_edit::Item::Table(toml_edit::Table::new()));
        }
        current = current
            .get_mut(key)
            .and_then(toml_edit::Item::as_table_mut)
            .ok_or_else(|| crate::tr!("err.mcp.path_not_toml_table", path.join(".")))?;
    }
    Ok(current)
}

async fn mcp_enabled_in_file_async(db: &SqlitePool, agent_id: &str, mcp_name: &str) -> bool {
    let Ok(target) = resolve_mcp_target(db, agent_id).await else {
        return false;
    };
    let Ok(content) = tokio::fs::read_to_string(&target.path).await else {
        return false;
    };
    match target.format {
        crate::db::models::ConfigFormat::Json => {
            serde_json::from_str::<serde_json::Value>(&content)
                .ok()
                .and_then(|config| {
                    json_value_at(&config, &target.servers_path)
                        .and_then(serde_json::Value::as_object)
                        .map(|servers| servers.contains_key(mcp_name))
                })
                .unwrap_or(false)
        }
        crate::db::models::ConfigFormat::Jsonc => {
            crate::services::config_patch::jsonc_mcp_contains(&content, &target.servers_path, mcp_name)
        }
        crate::db::models::ConfigFormat::Toml => content
            .parse::<toml_edit::DocumentMut>()
            .ok()
            .and_then(|document| {
                toml_table_at(document.as_table(), &target.servers_path)
                    .map(|servers| servers.contains_key(mcp_name))
            })
            .unwrap_or(false),
        crate::db::models::ConfigFormat::Yaml
            if target.adapter == Some(crate::db::models::McpAdapter::Dsh) =>
        {
            crate::services::dsh_mcp::contains(&content, mcp_name)
        }
        _ => false,
    }
}

async fn validate_mcp_config_for_flags(
    db: &SqlitePool,
    mcp_name: &str,
    config_json: &str,
    cli_flags: &[McpCliFlag],
) -> Result<()> {
    for flag in cli_flags.iter().filter(|flag| flag.enabled) {
        let target = resolve_mcp_target(db, &flag.cli_type).await?;
        let config_json = apply_mcp_adapter(target.adapter, mcp_name, config_json)?;
        if target.format == crate::db::models::ConfigFormat::Toml {
            parse_mcp_toml_table(&config_json)?;
        }
    }
    Ok(())
}

// MCP commands
#[tauri::command]
pub async fn get_mcps(db: State<'_, SqlitePool>) -> Result<Vec<McpResponse>> {
    let mcps = sqlx::query_as::<_, McpConfig>("SELECT * FROM mcp_configs ORDER BY id")
        .fetch_all(db.inner())
        .await
        .map_err(|e| e.to_string())?;

    let mut results = Vec::new();
    for mcp in mcps {
        let mut cli_flags = Vec::new();
        for cli_type in crate::services::agent::agent_ids_for_feature("mcp") {
            let enabled = mcp_enabled_in_file_async(db.inner(), cli_type, &mcp.name).await;
            cli_flags.push(McpCliFlag {
                cli_type: cli_type.to_string(),
                enabled,
            });
        }

        results.push(McpResponse {
            id: mcp.id,
            name: mcp.name,
            config_json: mcp.config_json,
            cli_flags,
        });
    }
    Ok(results)
}

#[tauri::command]
pub async fn get_mcp(db: State<'_, SqlitePool>, id: i64) -> Result<McpResponse> {
    let mcp = sqlx::query_as::<_, McpConfig>("SELECT * FROM mcp_configs WHERE id = ?")
        .bind(id)
        .fetch_optional(db.inner())
        .await
        .map_err(|e| e.to_string())?
        .ok_or_else(|| crate::tr!("err.mcp.not_found"))?;

    let mut cli_flags = Vec::new();
    for cli_type in crate::services::agent::agent_ids_for_feature("mcp") {
        let enabled = mcp_enabled_in_file_async(db.inner(), cli_type, &mcp.name).await;
        cli_flags.push(McpCliFlag {
            cli_type: cli_type.to_string(),
            enabled,
        });
    }

    Ok(McpResponse {
        id: mcp.id,
        name: mcp.name,
        config_json: mcp.config_json,
        cli_flags,
    })
}

#[tauri::command]
pub async fn create_mcp(db: State<'_, SqlitePool>, input: McpCreate) -> Result<McpResponse> {
    let now = now_timestamp();

    // Validate JSON format if config_json is not empty
    let config_trimmed = input.config_json.trim();
    if !config_trimmed.is_empty() {
        serde_json::from_str::<serde_json::Value>(config_trimmed)
            .map_err(|e| crate::tr!("err.mcp.json_format_invalid", e))?;
    }
    let cli_flags = input.cli_flags.unwrap_or_default();
    validate_mcp_config_for_flags(db.inner(), &input.name, config_trimmed, &cli_flags).await?;

    let result =
        sqlx::query("INSERT INTO mcp_configs (name, config_json, updated_at) VALUES (?, ?, ?)")
            .bind(&input.name)
            .bind(config_trimmed)
            .bind(now)
            .execute(db.inner())
            .await
            .map_err(map_db_error)?;

    let id = result.last_insert_rowid();

    // Sync to CLI files if cli_flags provided
    if !cli_flags.is_empty() {
        sync_single_mcp_to_cli(db.inner(), id, &input.name, config_trimmed, &cli_flags).await?;
    }

    get_mcp(db, id).await
}

#[tauri::command]
pub async fn update_mcp(
    db: State<'_, SqlitePool>,
    id: i64,
    input: McpUpdate,
) -> Result<McpResponse> {
    let now = now_timestamp();

    let current = sqlx::query_as::<_, McpConfig>("SELECT * FROM mcp_configs WHERE id = ?")
        .bind(id)
        .fetch_optional(db.inner())
        .await
        .map_err(|e| e.to_string())?
        .ok_or_else(|| crate::tr!("err.mcp.not_found"))?;

    // Validate JSON format if config_json is provided and not empty
    if let Some(ref config) = input.config_json {
        let config_trimmed = config.trim();
        if !config_trimmed.is_empty() {
            serde_json::from_str::<serde_json::Value>(config_trimmed)
                .map_err(|e| crate::tr!("err.mcp.json_format_invalid", e))?;
        }
    }

    let current_cli_flags = {
        let mut flags = Vec::new();
        for cli_type in crate::services::agent::agent_ids_for_feature("mcp") {
            flags.push(McpCliFlag {
                cli_type: cli_type.to_string(),
                enabled: mcp_enabled_in_file_async(db.inner(), cli_type, &current.name).await,
            });
        }
        flags
    };

    let has_explicit_cli_flags = input.cli_flags.is_some();
    let new_name = input.name.unwrap_or_else(|| current.name.clone());
    let new_config = input
        .config_json
        .map(|c| c.trim().to_string())
        .unwrap_or_else(|| current.config_json.clone());
    let cli_flags = input.cli_flags.unwrap_or(current_cli_flags);

    validate_mcp_config_for_flags(db.inner(), &new_name, &new_config, &cli_flags).await?;

    if new_name != current.name || new_config != current.config_json {
        sqlx::query(
            "UPDATE mcp_configs SET name = ?, config_json = ?, updated_at = ? WHERE id = ?",
        )
        .bind(&new_name)
        .bind(&new_config)
        .bind(now)
        .bind(id)
        .execute(db.inner())
        .await
        .map_err(map_db_error)?;
    }

    if new_name != current.name {
        delete_mcp_from_cli(db.inner(), &current.name).await?;
    }

    if has_explicit_cli_flags {
        sync_single_mcp_to_cli(db.inner(), id, &new_name, &new_config, &cli_flags).await?;
    } else {
        sync_enabled_mcp_to_cli(db.inner(), &new_name, &new_config, &cli_flags).await?;
    }

    get_mcp(db, id).await
}

#[tauri::command]
pub async fn toggle_mcp_cli(
    db: State<'_, SqlitePool>,
    id: i64,
    cli_type: String,
    enabled: bool,
) -> Result<McpResponse> {
    let mcp = sqlx::query_as::<_, McpConfig>("SELECT * FROM mcp_configs WHERE id = ?")
        .bind(id)
        .fetch_optional(db.inner())
        .await
        .map_err(|e| e.to_string())?
        .ok_or_else(|| crate::tr!("err.mcp.not_found"))?;

    sync_mcp_to_cli_async(db.inner(), &mcp.name, &mcp.config_json, &cli_type, enabled).await?;

    get_mcp(db, id).await
}

#[tauri::command]
pub async fn delete_mcp(db: State<'_, SqlitePool>, id: i64) -> Result<()> {
    // Get MCP name before deletion
    let mcp = sqlx::query_as::<_, McpConfig>("SELECT * FROM mcp_configs WHERE id = ?")
        .bind(id)
        .fetch_optional(db.inner())
        .await
        .map_err(|e| e.to_string())?
        .ok_or_else(|| crate::tr!("err.mcp.not_found"))?;

    let mcp_name = mcp.name.clone();

    // Delete from database
    sqlx::query("DELETE FROM mcp_configs WHERE id = ?")
        .bind(id)
        .execute(db.inner())
        .await
        .map_err(map_db_error)?;

    // Remove from all CLI configs
    delete_mcp_from_cli(db.inner(), &mcp_name).await?;

    Ok(())
}

async fn sync_mcp_to_cli_async(
    db: &SqlitePool,
    mcp_name: &str,
    mcp_config_json: &str,
    cli_type: &str,
    is_enabled: bool,
) -> Result<()> {
    let target = resolve_mcp_target(db, cli_type).await?;
    if !is_enabled && !tokio::fs::try_exists(&target.path).await.unwrap_or(false) {
        return Ok(());
    }
    let adapted_config = if is_enabled {
        Some(apply_mcp_adapter(
            target.adapter,
            mcp_name,
            mcp_config_json,
        )?)
    } else {
        None
    };
    let mcp_config_json = adapted_config.as_deref().unwrap_or(mcp_config_json);
    match target.format {
        crate::db::models::ConfigFormat::Json => {
            sync_json_mcp(&target, mcp_name, mcp_config_json, is_enabled).await
        }
        crate::db::models::ConfigFormat::Jsonc => {
            sync_jsonc_mcp(&target, mcp_name, mcp_config_json, is_enabled).await
        }
        crate::db::models::ConfigFormat::Toml => {
            sync_toml_mcp(&target, mcp_name, mcp_config_json, is_enabled).await
        }
        crate::db::models::ConfigFormat::Yaml
            if target.adapter == Some(crate::db::models::McpAdapter::Dsh) =>
        {
            crate::services::dsh_mcp::sync(&target.path, mcp_name, adapted_config.as_deref()).await
        }
        _ => Err(crate::tr!("err.mcp.format_adapter_mismatch")),
    }
}

async fn sync_json_mcp(
    target: &McpTarget,
    mcp_name: &str,
    mcp_config_json: &str,
    is_enabled: bool,
) -> Result<()> {
    let mut config = if tokio::fs::try_exists(&target.path).await.unwrap_or(false) {
        let content = tokio::fs::read_to_string(&target.path)
            .await
            .map_err(|error| error.to_string())?;
        if content.trim().is_empty() {
            serde_json::json!({})
        } else {
            match serde_json::from_str::<serde_json::Value>(&content) {
                Ok(config) => config,
                Err(error) if is_enabled => {
                    return Err(crate::tr!(
                        "err.mcp.parse_failed_not_written",
                        target.path.display(),
                        error
                    ));
                }
                Err(error) => {
                    tracing::warn!(
                        "Failed to parse {}, leaving file untouched: {}",
                        target.path.display(),
                        error
                    );
                    return Ok(());
                }
            }
        }
    } else {
        serde_json::json!({})
    };

    if is_enabled {
        let mcp_config = serde_json::from_str::<serde_json::Value>(mcp_config_json)
            .map_err(|error| crate::tr!("err.mcp.json_invalid", error))?;
        ensure_json_object(&mut config, &target.servers_path)?
            .insert(mcp_name.to_string(), mcp_config);
    } else if let Some(servers) = json_object_at_mut(&mut config, &target.servers_path) {
        servers.remove(mcp_name);
    } else {
        return Ok(());
    }

    let content = serde_json::to_string_pretty(&config).map_err(|error| error.to_string())?;
    crate::services::config_patch::write_atomic_text(&target.path, &content).await
}

async fn sync_jsonc_mcp(
    target: &McpTarget,
    mcp_name: &str,
    mcp_config_json: &str,
    is_enabled: bool,
) -> Result<()> {
    let existing = if tokio::fs::try_exists(&target.path).await.unwrap_or(false) {
        tokio::fs::read_to_string(&target.path)
            .await
            .map_err(|error| error.to_string())?
    } else {
        String::new()
    };

    let mcp_config = if is_enabled {
        Some(
            serde_json::from_str::<serde_json::Value>(mcp_config_json)
                .map_err(|error| crate::tr!("err.mcp.json_invalid", error))?,
        )
    } else {
        None
    };

    let updated = match crate::services::config_patch::jsonc_mcp_sync(
        &existing,
        &target.servers_path,
        mcp_name,
        mcp_config.as_ref(),
    ) {
        Ok(Some(updated)) => updated,
        Ok(None) => return Ok(()),
        Err(error) if is_enabled => {
            return Err(crate::tr!(
                "err.mcp.parse_failed_not_written",
                target.path.display(),
                error
            ));
        }
        Err(error) => {
            tracing::warn!(
                "Failed to parse {}, leaving file untouched: {}",
                target.path.display(),
                error
            );
            return Ok(());
        }
    };

    crate::services::config_patch::write_atomic_text(&target.path, &updated).await
}

async fn sync_toml_mcp(
    target: &McpTarget,
    mcp_name: &str,
    mcp_config_json: &str,
    is_enabled: bool,
) -> Result<()> {
    let mut document = if tokio::fs::try_exists(&target.path).await.unwrap_or(false) {
        let content = tokio::fs::read_to_string(&target.path)
            .await
            .map_err(|error| error.to_string())?;
        match content.parse::<toml_edit::DocumentMut>() {
            Ok(document) => document,
            Err(error) if is_enabled => {
                return Err(crate::tr!(
                    "err.mcp.parse_failed_not_written",
                    target.path.display(),
                    error
                ));
            }
            Err(error) => {
                tracing::warn!(
                    "Failed to parse {}, leaving file untouched: {}",
                    target.path.display(),
                    error
                );
                return Ok(());
            }
        }
    } else {
        toml_edit::DocumentMut::new()
    };

    if is_enabled {
        let server = parse_mcp_toml_table(mcp_config_json)?;
        ensure_toml_table(document.as_table_mut(), &target.servers_path)?
            .insert(mcp_name, toml_edit::Item::Table(server));
    } else if let Some(servers) = toml_table_at_mut(document.as_table_mut(), &target.servers_path) {
        servers.remove(mcp_name);
    } else {
        return Ok(());
    }

    crate::services::config_patch::write_atomic_text(&target.path, &document.to_string()).await
}

async fn sync_enabled_mcp_to_cli(
    db: &SqlitePool,
    mcp_name: &str,
    mcp_config_json: &str,
    cli_flags: &[McpCliFlag],
) -> Result<()> {
    for flag in cli_flags.iter().filter(|f| f.enabled) {
        sync_mcp_to_cli_async(db, mcp_name, mcp_config_json, &flag.cli_type, true).await?;
    }

    Ok(())
}

// Sync a single MCP to CLI files based on enabled flags
async fn sync_single_mcp_to_cli(
    db: &SqlitePool,
    _mcp_id: i64,
    mcp_name: &str,
    mcp_config_json: &str,
    cli_flags: &[McpCliFlag],
) -> Result<()> {
    for cli_type in crate::services::agent::agent_ids_for_feature("mcp") {
        let is_enabled = cli_flags
            .iter()
            .any(|f| f.cli_type == cli_type && f.enabled);

        sync_mcp_to_cli_async(db, mcp_name, mcp_config_json, cli_type, is_enabled).await?;
    }

    Ok(())
}

// Delete a single MCP from all CLI configs
async fn delete_mcp_from_cli(db: &SqlitePool, mcp_name: &str) -> Result<()> {
    for cli_type in crate::services::agent::agent_ids_for_feature("mcp") {
        sync_mcp_to_cli_async(db, mcp_name, "{}", cli_type, false).await?;
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_target(path: std::path::PathBuf) -> McpTarget {
        McpTarget {
            path,
            format: crate::db::models::ConfigFormat::Json,
            adapter: None,
            servers_path: vec!["mcpServers".to_string()],
        }
    }

    fn temp_test_dir() -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("ccg-gateway-mcp-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).expect("create temp dir");
        dir
    }

    #[tokio::test]
    async fn sync_json_mcp_treats_empty_file_as_empty_object() {
        let dir = temp_test_dir();
        let path = dir.join("mcp_config.json");
        tokio::fs::write(&path, "").await.expect("write empty file");

        let target = test_target(path.clone());
        sync_json_mcp(&target, "motty", r#"{"type":"http","url":"http://127.0.0.1:17890/mcp"}"#, true)
            .await
            .expect("sync should succeed on empty file");

        let written = tokio::fs::read_to_string(&path).await.expect("read written file");
        let parsed: serde_json::Value = serde_json::from_str(&written).expect("valid json");
        assert_eq!(parsed["mcpServers"]["motty"]["type"], "http");
        assert_eq!(parsed["mcpServers"]["motty"]["url"], "http://127.0.0.1:17890/mcp");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn sync_json_mcp_treats_whitespace_only_file_as_empty_object() {
        let dir = temp_test_dir();
        let path = dir.join("mcp_config.json");
        tokio::fs::write(&path, "  \r\n\t ").await.expect("write whitespace file");

        let target = test_target(path.clone());
        sync_json_mcp(&target, "motty", r#"{"command":"npx"}"#, false)
            .await
            .expect("disable should succeed on whitespace-only file");
        assert_eq!(
            tokio::fs::read_to_string(&path).await.expect("read file"),
            "  \r\n\t "
        );

        sync_json_mcp(&target, "motty", r#"{"command":"npx"}"#, true)
            .await
            .expect("enable should succeed on whitespace-only file");
        let parsed: serde_json::Value =
            serde_json::from_str(&tokio::fs::read_to_string(&path).await.expect("read written"))
                .expect("valid json");
        assert_eq!(parsed["mcpServers"]["motty"]["command"], "npx");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn sync_json_mcp_still_rejects_invalid_non_empty_json() {
        let dir = temp_test_dir();
        let path = dir.join("mcp_config.json");
        tokio::fs::write(&path, "{ invalid").await.expect("write invalid json");

        let target = test_target(path.clone());
        let err = sync_json_mcp(&target, "motty", r#"{"command":"npx"}"#, true)
            .await
            .expect_err("invalid non-empty json should fail");
        assert!(err.contains("mcp_config.json"));
        assert_eq!(
            tokio::fs::read_to_string(&path).await.expect("read untouched file"),
            "{ invalid"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }
}
