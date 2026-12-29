use super::*;
use crate::db::models::{ConfigFormat, ConfigOperation, ConfigOperationKind};
use crate::services::config_patch::{patch_content, write_atomic_text, PatchContext};

const PROMPT_WRITE_MODE_MERGE: &str = "merge";
const PROMPT_WRITE_MODE_OVERWRITE: &str = "overwrite";
const PROMPT_BLOCK_START: &str = "<!-- CCG-GATEWAY:PROMPT:START -->";
const PROMPT_BLOCK_END: &str = "<!-- CCG-GATEWAY:PROMPT:END -->";

/// 返回写入目标文件，以及非空时表示只写该 JSON 路径。
async fn resolve_prompt_file(
    db: &SqlitePool,
    agent_id: &str,
) -> Result<(std::path::PathBuf, Vec<String>)> {
    let agent = crate::services::agent::get_agent(db, agent_id)
        .await
        .map_err(|error| error.to_string())?
        .ok_or_else(|| crate::tr!("err.prompt.agent_unknown", agent_id))?;
    let feature = agent.features.prompts;
    if !feature.enabled {
        return Err(crate::tr!("err.prompt.agent_unsupported", agent_id));
    }
    let file = feature
        .file
        .as_deref()
        .ok_or_else(|| crate::tr!("err.prompt.missing_file", agent_id))?;
    Ok((
        crate::services::cli_config::resolve_cli_config_file(db, agent_id, file).await,
        feature.path.clone(),
    ))
}

fn normalize_write_mode(raw: Option<&str>, default_mode: &str) -> Result<String> {
    match raw.map(str::trim) {
        None => Ok(default_mode.to_string()),
        Some(PROMPT_WRITE_MODE_MERGE) => Ok(PROMPT_WRITE_MODE_MERGE.to_string()),
        Some(PROMPT_WRITE_MODE_OVERWRITE) => Ok(PROMPT_WRITE_MODE_OVERWRITE.to_string()),
        Some(other) => Err(crate::tr!("err.prompt.invalid_write_mode", other)),
    }
}

fn validate_prompt_content(content: &str, write_mode: &str) -> Result<()> {
    if write_mode == PROMPT_WRITE_MODE_MERGE
        && (content.contains(PROMPT_BLOCK_START) || content.contains(PROMPT_BLOCK_END))
    {
        return Err(crate::tr!("err.prompt.content_contains_marker"));
    }
    Ok(())
}

fn normalize_prompt_text(text: &str) -> String {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

fn find_managed_block(
    text: &str,
) -> std::result::Result<Option<(std::ops::Range<usize>, &str)>, ()> {
    let starts: Vec<_> = text.match_indices(PROMPT_BLOCK_START).collect();
    let ends: Vec<_> = text.match_indices(PROMPT_BLOCK_END).collect();
    match (starts.as_slice(), ends.as_slice()) {
        ([], []) => Ok(None),
        ([(start, _)], [(end, _)]) if start < end => {
            let body_start = start + PROMPT_BLOCK_START.len();
            Ok(Some((
                *start..end + PROMPT_BLOCK_END.len(),
                &text[body_start..*end],
            )))
        }
        _ => Err(()),
    }
}

fn render_managed_block(prompt_content: &str, newline: &str) -> String {
    let body = prompt_content
        .replace("\r\n", "\n")
        .replace('\r', "\n")
        .trim_matches('\n')
        .replace('\n', newline);
    format!("{PROMPT_BLOCK_START}{newline}{body}{newline}{PROMPT_BLOCK_END}")
}

fn apply_managed_block(
    existing: &str,
    prompt_content: &str,
    known_unmanaged_prompts: &[&str],
    trailing_newline: bool,
) -> std::result::Result<String, ()> {
    let newline = if existing.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let rendered = render_managed_block(prompt_content, newline);
    let suffix = if trailing_newline { newline } else { "" };

    if let Some((range, _)) = find_managed_block(existing)? {
        return Ok(format!(
            "{}{}{}",
            &existing[..range.start],
            rendered,
            &existing[range.end..]
        ));
    }

    let existing_normalized = normalize_prompt_text(existing);
    if existing.trim().is_empty()
        || known_unmanaged_prompts
            .iter()
            .any(|p| !p.trim().is_empty() && normalize_prompt_text(p) == existing_normalized)
    {
        return Ok(format!("{rendered}{suffix}"));
    }

    let head = existing.trim_end_matches(['\r', '\n']);
    Ok(format!("{head}{newline}{newline}{rendered}{suffix}"))
}

fn remove_managed_block(
    existing: &str,
    trailing_newline: bool,
) -> std::result::Result<Option<String>, ()> {
    let Some((range, _)) = find_managed_block(existing)? else {
        return Ok(None);
    };
    let nl = if existing.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let before = &existing[..range.start];
    let after = &existing[range.end..];
    let joined = match (before.trim().is_empty(), after.trim().is_empty()) {
        (true, true) => String::new(),
        (true, false) => after.trim_start_matches(['\r', '\n']).to_string(),
        (false, true) => format!(
            "{}{}",
            before.trim_end_matches(['\r', '\n']),
            if trailing_newline { nl } else { "" }
        ),
        (false, false) => format!(
            "{}{}{}{}",
            before.trim_end_matches(['\r', '\n']),
            nl,
            nl,
            after.trim_start_matches(['\r', '\n'])
        ),
    };
    Ok(Some(joined))
}

fn text_matches_prompt(current_text: &str, prompt_content: &str) -> bool {
    match find_managed_block(current_text) {
        Ok(Some((_, body))) => normalize_prompt_text(body) == normalize_prompt_text(prompt_content),
        Ok(None) => normalize_prompt_text(current_text) == normalize_prompt_text(prompt_content),
        Err(()) => false,
    }
}

fn extract_json_string(raw: &str, json_path: &[String]) -> Option<String> {
    let text = raw.strip_prefix('\u{feff}').unwrap_or(raw);
    if text.trim().is_empty() {
        return Some(String::new());
    }
    let mut value = serde_json::from_str::<serde_json::Value>(text).ok()?;
    for key in json_path {
        value = value.get(key)?.clone();
    }
    value.as_str().map(str::to_string)
}

async fn read_target_text(path: &std::path::Path, json_path: &[String]) -> Option<String> {
    let raw = tokio::fs::read_to_string(path).await.ok()?;
    if json_path.is_empty() {
        Some(raw)
    } else {
        extract_json_string(&raw, json_path)
    }
}

async fn write_target_text(
    path: &std::path::Path,
    json_path: &[String],
    cli_type: &str,
    target_text: String,
) -> Result<()> {
    if json_path.is_empty() {
        return write_atomic_text(path, &target_text).await;
    }

    let raw = tokio::fs::read_to_string(path).await.unwrap_or_default();
    let context = PatchContext {
        target_endpoint: String::new(),
        target_token: String::new(),
        agent_id: cli_type.to_string(),
    };
    let operation = ConfigOperation {
        id: "prompt".to_string(),
        op: ConfigOperationKind::Set,
        file: path.to_string_lossy().into_owned(),
        format: ConfigFormat::Json,
        private: false,
        preserve_on_remove: false,
        path: json_path.to_vec(),
        value: Some(serde_json::Value::String(target_text)),
    };
    let next = patch_content(ConfigFormat::Json, &raw, &[operation], &context)?;
    write_atomic_text(path, &next).await
}

async fn prompt_enabled_in_file_async(
    db: &SqlitePool,
    agent_id: &str,
    prompt_content: &str,
) -> bool {
    let Ok((file, json_path)) = resolve_prompt_file(db, agent_id).await else {
        return false;
    };
    read_target_text(&file, &json_path)
        .await
        .is_some_and(|current| text_matches_prompt(&current, prompt_content))
}

async fn load_all_prompt_contents(db: &SqlitePool) -> Result<Vec<String>> {
    let rows: Vec<(String,)> = sqlx::query_as("SELECT content FROM prompt_presets")
        .fetch_all(db)
        .await
        .map_err(|e| e.to_string())?;
    Ok(rows.into_iter().map(|(content,)| content).collect())
}

// Prompt commands
#[tauri::command]
pub async fn get_prompts(db: State<'_, SqlitePool>) -> Result<Vec<PromptResponse>> {
    let prompts = sqlx::query_as::<_, PromptPreset>("SELECT * FROM prompt_presets ORDER BY id")
        .fetch_all(db.inner())
        .await
        .map_err(|e| e.to_string())?;

    let mut results = Vec::new();
    for prompt in prompts {
        let mut cli_flags = Vec::new();
        for cli_type in crate::services::agent::agent_ids_for_feature("prompts") {
            let enabled = prompt_enabled_in_file_async(db.inner(), cli_type, &prompt.content).await;
            cli_flags.push(PromptCliFlag {
                cli_type: cli_type.to_string(),
                enabled,
            });
        }

        results.push(PromptResponse {
            id: prompt.id,
            name: prompt.name,
            content: prompt.content,
            write_mode: prompt.write_mode,
            cli_flags,
        });
    }
    Ok(results)
}

#[tauri::command]
pub async fn get_prompt(db: State<'_, SqlitePool>, id: i64) -> Result<PromptResponse> {
    let prompt = sqlx::query_as::<_, PromptPreset>("SELECT * FROM prompt_presets WHERE id = ?")
        .bind(id)
        .fetch_optional(db.inner())
        .await
        .map_err(|e| e.to_string())?
        .ok_or_else(|| crate::tr!("err.prompt.not_found"))?;

    let mut cli_flags = Vec::new();
    for cli_type in crate::services::agent::agent_ids_for_feature("prompts") {
        let enabled = prompt_enabled_in_file_async(db.inner(), cli_type, &prompt.content).await;
        cli_flags.push(PromptCliFlag {
            cli_type: cli_type.to_string(),
            enabled,
        });
    }

    Ok(PromptResponse {
        id: prompt.id,
        name: prompt.name,
        content: prompt.content,
        write_mode: prompt.write_mode,
        cli_flags,
    })
}

#[tauri::command]
pub async fn create_prompt(
    db: State<'_, SqlitePool>,
    input: PromptCreate,
) -> Result<PromptResponse> {
    let write_mode = normalize_write_mode(input.write_mode.as_deref(), PROMPT_WRITE_MODE_MERGE)?;
    validate_prompt_content(&input.content, &write_mode)?;
    let now = now_timestamp();

    let result = sqlx::query(
        "INSERT INTO prompt_presets (name, content, write_mode, updated_at) VALUES (?, ?, ?, ?)",
    )
    .bind(&input.name)
    .bind(&input.content)
    .bind(&write_mode)
    .bind(now)
    .execute(db.inner())
    .await
    .map_err(map_db_error)?;

    let id = result.last_insert_rowid();

    // Sync to CLI files if cli_flags provided
    let cli_flags = input.cli_flags.unwrap_or_default();
    if !cli_flags.is_empty() {
        sync_single_prompt_to_cli(db.inner(), &input.content, &write_mode, &[], &cli_flags).await?;
    }

    get_prompt(db, id).await
}

#[tauri::command]
pub async fn update_prompt(
    db: State<'_, SqlitePool>,
    id: i64,
    input: PromptUpdate,
) -> Result<PromptResponse> {
    let current = sqlx::query_as::<_, PromptPreset>("SELECT * FROM prompt_presets WHERE id = ?")
        .bind(id)
        .fetch_optional(db.inner())
        .await
        .map_err(|e| e.to_string())?
        .ok_or_else(|| crate::tr!("err.prompt.not_found"))?;

    let new_name = input.name.unwrap_or_else(|| current.name.clone());
    let new_content = input.content.unwrap_or_else(|| current.content.clone());
    let new_write_mode =
        normalize_write_mode(input.write_mode.as_deref(), &current.write_mode)?;
    validate_prompt_content(&new_content, &new_write_mode)?;

    let should_resync_existing = input.cli_flags.is_none()
        && (new_content != current.content || new_write_mode != current.write_mode);
    let mut previously_enabled = Vec::new();
    if should_resync_existing {
        for cli_type in crate::services::agent::agent_ids_for_feature("prompts") {
            if prompt_enabled_in_file_async(db.inner(), cli_type, &current.content).await {
                previously_enabled.push(cli_type.to_string());
            }
        }
    }

    let now = now_timestamp();
    if new_name != current.name
        || new_content != current.content
        || new_write_mode != current.write_mode
    {
        sqlx::query(
            "UPDATE prompt_presets SET name = ?, content = ?, write_mode = ?, updated_at = ? WHERE id = ?",
        )
        .bind(&new_name)
        .bind(&new_content)
        .bind(&new_write_mode)
        .bind(now)
        .bind(id)
        .execute(db.inner())
        .await
        .map_err(map_db_error)?;
    }

    let extra_known = [current.content.as_str()];
    if let Some(cli_flags) = input.cli_flags {
        sync_single_prompt_to_cli(
            db.inner(),
            &new_content,
            &new_write_mode,
            &extra_known,
            &cli_flags,
        )
        .await?;
    } else if !previously_enabled.is_empty() {
        let mut known = load_all_prompt_contents(db.inner()).await?;
        known.push(current.content);
        let known_refs: Vec<&str> = known.iter().map(String::as_str).collect();
        for cli_type in previously_enabled {
            sync_prompt_to_cli_async(
                db.inner(),
                &new_content,
                &new_write_mode,
                &known_refs,
                &cli_type,
                true,
            )
            .await?;
        }
    }

    get_prompt(db, id).await
}

#[tauri::command]
pub async fn toggle_prompt_cli(
    db: State<'_, SqlitePool>,
    id: i64,
    cli_type: String,
    enabled: bool,
) -> Result<PromptResponse> {
    let prompt = sqlx::query_as::<_, PromptPreset>("SELECT * FROM prompt_presets WHERE id = ?")
        .bind(id)
        .fetch_optional(db.inner())
        .await
        .map_err(|e| e.to_string())?
        .ok_or_else(|| crate::tr!("err.prompt.not_found"))?;

    let known = if enabled && prompt.write_mode == PROMPT_WRITE_MODE_MERGE {
        load_all_prompt_contents(db.inner()).await?
    } else {
        Vec::new()
    };
    let known_refs: Vec<&str> = known.iter().map(String::as_str).collect();

    sync_prompt_to_cli_async(
        db.inner(),
        &prompt.content,
        &prompt.write_mode,
        &known_refs,
        &cli_type,
        enabled,
    )
    .await?;

    get_prompt(db, id).await
}

#[tauri::command]
pub async fn delete_prompt(db: State<'_, SqlitePool>, id: i64) -> Result<()> {
    let prompt = sqlx::query_as::<_, PromptPreset>("SELECT * FROM prompt_presets WHERE id = ?")
        .bind(id)
        .fetch_optional(db.inner())
        .await
        .map_err(|error| error.to_string())?
        .ok_or_else(|| crate::tr!("err.prompt.not_found"))?;

    sqlx::query("DELETE FROM prompt_presets WHERE id = ?")
        .bind(id)
        .execute(db.inner())
        .await
        .map_err(map_db_error)?;

    for agent_id in crate::services::agent::agent_ids_for_feature("prompts") {
        sync_prompt_to_cli_async(db.inner(), &prompt.content, &prompt.write_mode, &[], agent_id, false)
            .await?;
    }

    Ok(())
}

async fn sync_prompt_to_cli_async(
    db: &SqlitePool,
    prompt_content: &str,
    write_mode: &str,
    known_unmanaged_prompts: &[&str],
    cli_type: &str,
    is_enabled: bool,
) -> Result<()> {
    let (path, json_path) = resolve_prompt_file(db, cli_type).await?;
    let trailing_newline = json_path.is_empty();

    if !is_enabled && !tokio::fs::try_exists(&path).await.unwrap_or(false) {
        return Ok(());
    }

    let existing = if tokio::fs::try_exists(&path).await.unwrap_or(false) {
        if json_path.is_empty() {
            tokio::fs::read_to_string(&path).await.unwrap_or_default()
        } else {
            let raw = tokio::fs::read_to_string(&path).await.unwrap_or_default();
            extract_json_string(&raw, &json_path).unwrap_or_default()
        }
    } else {
        String::new()
    };

    let target = if is_enabled {
        if write_mode == PROMPT_WRITE_MODE_MERGE {
            let next = apply_managed_block(
                &existing,
                prompt_content,
                known_unmanaged_prompts,
                trailing_newline,
            )
            .map_err(|()| crate::tr!("err.prompt.marker_invalid", path.display()))?;
            Some(next)
        } else {
            Some(prompt_content.to_string())
        }
    } else {
        match find_managed_block(&existing) {
            Ok(Some((_, body))) => {
                if normalize_prompt_text(body) == normalize_prompt_text(prompt_content) {
                    remove_managed_block(&existing, trailing_newline)
                        .map_err(|()| crate::tr!("err.prompt.marker_invalid", path.display()))?
                } else {
                    None
                }
            }
            Ok(None) => {
                if normalize_prompt_text(prompt_content) == normalize_prompt_text(&existing) {
                    // JSON 字段写入空串而非删除键：避免级联清掉父对象（如 personalization）
                    Some(String::new())
                } else {
                    None
                }
            }
            Err(()) => return Err(crate::tr!("err.prompt.marker_invalid", path.display())),
        }
    };

    if let Some(target_text) = target {
        write_target_text(&path, &json_path, cli_type, target_text).await?;
    }

    Ok(())
}

// Sync a single prompt to CLI files based on enabled flags
async fn sync_single_prompt_to_cli(
    db: &SqlitePool,
    prompt_content: &str,
    write_mode: &str,
    extra_known_unmanaged: &[&str],
    cli_flags: &[PromptCliFlag],
) -> Result<()> {
    let known = load_all_prompt_contents(db).await?;
    let mut known_refs: Vec<&str> = known.iter().map(String::as_str).collect();
    known_refs.extend_from_slice(extra_known_unmanaged);

    for cli_type in crate::services::agent::agent_ids_for_feature("prompts") {
        let is_enabled = cli_flags
            .iter()
            .any(|f| f.cli_type == cli_type && f.enabled);

        sync_prompt_to_cli_async(
            db,
            prompt_content,
            write_mode,
            &known_refs,
            cli_type,
            is_enabled,
        )
        .await?;
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merge_appends_updates_and_removes_only_managed_block() {
        let existing = "# User rules\nAlways write tests.\n";
        let merged = apply_managed_block(existing, "Use Rust.", &[], true).unwrap();
        assert!(merged.starts_with("# User rules\nAlways write tests.\n\n"));
        assert!(merged.contains(PROMPT_BLOCK_START));
        assert!(merged.contains("Use Rust."));
        assert!(merged.contains(PROMPT_BLOCK_END));
        assert!(text_matches_prompt(&merged, "Use Rust."));
        assert!(!text_matches_prompt(&merged, "Other."));

        let with_tail = format!("{merged}\n# Footer\nKeep me.\n");
        let updated = apply_managed_block(&with_tail, "Use TypeScript.", &[], true).unwrap();
        assert!(updated.starts_with("# User rules\nAlways write tests.\n\n"));
        assert!(updated.contains("Use TypeScript."));
        assert!(!updated.contains("Use Rust."));
        assert!(updated.ends_with("\n\n# Footer\nKeep me.\n"));

        let removed = remove_managed_block(&updated, true).unwrap().unwrap();
        assert_eq!(removed, "# User rules\nAlways write tests.\n\n# Footer\nKeep me.\n");
    }

    #[test]
    fn merge_replaces_known_unmanaged_prompt_without_duplicating() {
        let old_prompt = "Legacy overwrite prompt";
        let wrapped = apply_managed_block(old_prompt, old_prompt, &[old_prompt], true).unwrap();
        assert_eq!(wrapped.matches(old_prompt).count(), 1);
        assert!(wrapped.starts_with(PROMPT_BLOCK_START));
        assert!(wrapped.trim_end().ends_with(PROMPT_BLOCK_END));

        let switched = apply_managed_block(old_prompt, "New merge prompt", &[old_prompt], true).unwrap();
        assert!(!switched.contains(old_prompt));
        assert!(switched.contains("New merge prompt"));
        assert!(text_matches_prompt(&switched, "New merge prompt"));
    }

    #[test]
    fn malformed_markers_and_marker_injection_are_rejected() {
        let broken = format!("{PROMPT_BLOCK_START}\norphan");
        assert!(apply_managed_block(&broken, "Hello", &[], true).is_err());
        assert!(remove_managed_block(&broken, true).is_err());
        assert!(!text_matches_prompt(&broken, "orphan"));

        let duplicated = format!("{PROMPT_BLOCK_START}\na\n{PROMPT_BLOCK_END}\n{PROMPT_BLOCK_START}\nb\n{PROMPT_BLOCK_END}");
        assert!(apply_managed_block(&duplicated, "Hello", &[], true).is_err());

        assert!(validate_prompt_content(&format!("bad {PROMPT_BLOCK_START}"), PROMPT_WRITE_MODE_MERGE).is_err());
        assert!(validate_prompt_content(&format!("ok {PROMPT_BLOCK_START}"), PROMPT_WRITE_MODE_OVERWRITE).is_ok());
    }

    #[tokio::test]
    async fn json_field_merge_and_overwrite_preserve_sibling_keys() {
        let dir = std::env::temp_dir().join(format!("ccg-prompt-json-test-{}", uuid::Uuid::new_v4()));
        tokio::fs::create_dir_all(&dir).await.unwrap();
        let path = dir.join("app-config.json");
        let json_path = vec!["personalization".to_string(), "customPrompt".to_string()];

        let initial = serde_json::json!({
            "otherKey": 42,
            "personalization": {
                "theme": "light",
                "customPrompt": "User note"
            }
        });
        tokio::fs::write(&path, serde_json::to_string_pretty(&initial).unwrap())
            .await
            .unwrap();

        let existing = read_target_text(&path, &json_path).await.unwrap();
        let merged = apply_managed_block(&existing, "CCG prompt", &[], false).unwrap();
        write_target_text(&path, &json_path, "workbuddy", merged)
            .await
            .unwrap();

        let saved: serde_json::Value =
            serde_json::from_str(&tokio::fs::read_to_string(&path).await.unwrap()).unwrap();
        assert_eq!(saved["otherKey"], 42);
        assert_eq!(saved["personalization"]["theme"], "light");
        let field = saved["personalization"]["customPrompt"].as_str().unwrap();
        assert!(field.starts_with("User note\n\n"));
        assert!(text_matches_prompt(field, "CCG prompt"));

        let removed = remove_managed_block(field, false).unwrap().unwrap();
        write_target_text(&path, &json_path, "workbuddy", removed)
            .await
            .unwrap();
        let after_disable: serde_json::Value =
            serde_json::from_str(&tokio::fs::read_to_string(&path).await.unwrap()).unwrap();
        assert_eq!(after_disable["personalization"]["customPrompt"], "User note");
        assert_eq!(after_disable["personalization"]["theme"], "light");

        write_target_text(&path, &json_path, "workbuddy", "Full override".to_string())
            .await
            .unwrap();
        let overwritten: serde_json::Value =
            serde_json::from_str(&tokio::fs::read_to_string(&path).await.unwrap()).unwrap();
        assert_eq!(overwritten["otherKey"], 42);
        assert_eq!(overwritten["personalization"]["customPrompt"], "Full override");

        let _ = std::fs::remove_dir_all(&dir);
    }
}
