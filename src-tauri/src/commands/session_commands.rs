use super::*;
use sqlx::sqlite::SqliteConnectOptions;
use sqlx::{Connection, SqliteConnection};

async fn run_session_blocking<T, F>(task: F) -> Result<T>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T> + Send + 'static,
{
    tokio::task::spawn_blocking(task)
        .await
        .map_err(|e| crate::tr!("err.session.file_task_failed", e))?
}

/// Parse Claude Code session file to extract info (first_message, git_branch, summary)
/// Returns (first_message, git_branch, summary)
fn parse_claude_session_info(file_path: &std::path::Path) -> (String, String, String) {
    use std::io::{BufRead, BufReader};

    let mut first_message = String::new();
    let mut git_branch = String::new();
    let mut summary = String::new();

    // Check file size to avoid reading very large files entirely
    let file_size = file_path.metadata().map(|m| m.len()).unwrap_or(0);
    let should_limit_read = file_size > 10 * 1024 * 1024; // 10MB

    let file = match std::fs::File::open(file_path) {
        Ok(f) => f,
        Err(_) => return (first_message, git_branch, summary),
    };

    let reader = BufReader::new(file);
    let mut lines_read = 0;
    let max_lines = if should_limit_read { 50 } else { 200 };

    for line in reader.lines() {
        if lines_read >= max_lines {
            break;
        }
        lines_read += 1;

        let line = match line {
            Ok(l) => l,
            Err(_) => continue,
        };

        let line = line.trim();
        if line.is_empty() {
            continue;
        }

        let data: serde_json::Value = match serde_json::from_str(line) {
            Ok(d) => d,
            Err(_) => continue,
        };

        // Extract summary
        if data.get("type").and_then(|t| t.as_str()) == Some("summary") {
            if let Some(s) = data.get("summary").and_then(|s| s.as_str()) {
                summary = s.to_string();
            }
        }

        // Extract git branch
        if git_branch.is_empty() {
            if let Some(branch) = data.get("gitBranch").and_then(|b| b.as_str()) {
                git_branch = branch.to_string();
            }
        }

        // Extract first message from user type
        if first_message.is_empty() && data.get("type").and_then(|t| t.as_str()) == Some("user") {
            if let Some(message) = data.get("message") {
                if let Some(content) = message.get("content") {
                    let text = if let Some(content_str) = content.as_str() {
                        // content is a string
                        if content_str != "Warmup" {
                            content_str.chars().take(200).collect::<String>()
                        } else {
                            String::new()
                        }
                    } else if let Some(content_arr) = content.as_array() {
                        // content is an array of items
                        let mut text_parts = Vec::new();
                        for item in content_arr {
                            if item.get("type").and_then(|t| t.as_str()) == Some("text") {
                                if let Some(t) = item.get("text").and_then(|t| t.as_str()) {
                                    text_parts.push(t);
                                }
                            }
                        }
                        let joined = text_parts.join("\n");
                        if !joined.is_empty() && joined != "Warmup" {
                            joined.chars().take(200).collect::<String>()
                        } else {
                            String::new()
                        }
                    } else {
                        String::new()
                    };

                    if !text.is_empty() {
                        first_message = text;
                    }
                }
            }
        }
    }

    (first_message, git_branch, summary)
}

/// Claude Code 会把项目路径里的非字母数字替换成 `-`，因此目录名无法还原
/// 中文、空格或本身带 `-` 的目录。会话 JSONL 的 `cwd` 才是真实路径。
fn claude_project_cwd(project_dir: &std::path::Path) -> Option<String> {
    use std::io::{BufRead, BufReader};

    for entry in std::fs::read_dir(project_dir).ok()?.flatten() {
        let path = entry.path();
        if path.extension().and_then(|ext| ext.to_str()) != Some("jsonl") {
            continue;
        }
        let stem = path
            .file_stem()
            .and_then(|stem| stem.to_str())
            .unwrap_or("");
        if stem == "sessions-index" || stem.starts_with("agent-") {
            continue;
        }
        let Ok(file) = std::fs::File::open(&path) else {
            continue;
        };
        for line in BufReader::new(file).lines().take(80).flatten() {
            let Ok(value) = serde_json::from_str::<serde_json::Value>(&line) else {
                continue;
            };
            if let Some(cwd) = value
                .get("cwd")
                .and_then(|cwd| cwd.as_str())
                .map(str::trim)
                .filter(|cwd| !cwd.is_empty())
            {
                return Some(cwd.to_string());
            }
        }
    }
    None
}

fn decode_claude_project_info(
    encoded_name: &str,
    project_dir: &std::path::Path,
) -> (String, String) {
    if let Some(cwd) = claude_project_cwd(project_dir) {
        let display_name = std::path::Path::new(&cwd)
            .file_name()
            .and_then(|name| name.to_str())
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| cwd.clone());
        return (display_name, cwd);
    }
    decode_claude_project_name(encoded_name)
}

/// Decode Claude Code project name to (display_name, full_path)
/// Format: D--my-develop-project-other -> ("other", "D:\\my-develop\\project\\other")
fn decode_claude_project_name(encoded_name: &str) -> (String, String) {
    #[cfg(target_os = "windows")]
    {
        // Windows format: D--path-parts (drive letter + double dash + path with single dashes)
        if encoded_name.len() >= 3
            && encoded_name.chars().nth(1) == Some('-')
            && encoded_name.chars().nth(2) == Some('-')
        {
            let drive = encoded_name
                .chars()
                .next()
                .unwrap()
                .to_uppercase()
                .to_string();
            let path_part = &encoded_name[3..]; // Skip "D--"
            let path_parts: Vec<&str> = path_part.split('-').collect();
            let full_path = format!("{}:\\{}", drive, path_parts.join("\\"));
            let display_name = path_parts.last().unwrap_or(&encoded_name).to_string();
            return (display_name, full_path);
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        // Unix format: starts with - then path parts separated by -
        if encoded_name.starts_with("-") {
            let parts: Vec<&str> = encoded_name[1..].split('-').collect();
            let full_path = format!("/{}", parts.join("/"));
            let display_name = parts.last().unwrap_or(&encoded_name).to_string();
            return (display_name, full_path);
        }
    }
    (encoded_name.to_string(), encoded_name.to_string())
}

// Extract cwd from Codex session file
fn extract_codex_cwd(file_path: &std::path::Path) -> Option<String> {
    use std::io::{BufRead, BufReader};
    let file = std::fs::File::open(file_path).ok()?;
    let reader = BufReader::new(file);

    for line in reader.lines().flatten().take(50) {
        if let Ok(data) = serde_json::from_str::<serde_json::Value>(&line) {
            if data.get("type").and_then(|t| t.as_str()) == Some("session_meta") {
                if let Some(cwd) = data
                    .get("payload")
                    .and_then(|p| p.get("cwd"))
                    .and_then(|c| c.as_str())
                {
                    return Some(cwd.to_string());
                }
            }
        }
    }
    None
}

// Handle Codex projects (group sessions by cwd)
fn get_codex_projects(
    sessions_dir: std::path::PathBuf,
    page: i64,
    page_size: i64,
) -> Result<PaginatedProjects> {
    use std::collections::HashMap;
    use walkdir::WalkDir;

    if !sessions_dir.exists() {
        return Ok(PaginatedProjects {
            items: vec![],
            total: 0,
            page,
            page_size,
        });
    }

    // Group sessions by cwd (search recursively in date subdirectories)
    let mut project_map: HashMap<String, Vec<(std::path::PathBuf, std::fs::Metadata)>> =
        HashMap::new();

    // Use WalkDir to recursively search all subdirectories
    for entry in WalkDir::new(&sessions_dir)
        .follow_links(false)
        .into_iter()
        .filter_map(|e| e.ok())
    {
        let path = entry.path();
        if path.is_file() {
            let filename = path.file_name().and_then(|n| n.to_str()).unwrap_or("");

            if filename.starts_with("rollout-") && filename.ends_with(".jsonl") {
                if let Some(cwd) = extract_codex_cwd(path) {
                    if let Ok(meta) = path.metadata() {
                        project_map
                            .entry(cwd)
                            .or_insert_with(Vec::new)
                            .push((path.to_path_buf(), meta));
                    }
                }
            }
        }
    }

    // Build project list
    let mut projects_data: Vec<(String, String, usize, i64, f64)> = Vec::new();
    for (cwd, files) in project_map {
        let total_size: i64 = files.iter().map(|(_, m)| m.len() as i64).sum();
        let last_modified = files
            .iter()
            .filter_map(|(_, m)| m.modified().ok())
            .map(|t| {
                t.duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_secs_f64())
                    .unwrap_or(0.0)
            })
            .max_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal))
            .unwrap_or(0.0);

        let display_name = std::path::Path::new(&cwd)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("Unknown")
            .to_string();

        projects_data.push((
            cwd.clone(),
            display_name,
            files.len(),
            total_size,
            last_modified,
        ));
    }

    // Sort by last_modified descending
    projects_data.sort_by(|a, b| b.4.partial_cmp(&a.4).unwrap_or(std::cmp::Ordering::Equal));

    let total = projects_data.len() as i64;
    let start = ((page - 1) * page_size) as usize;
    let items: Vec<_> = projects_data
        .into_iter()
        .skip(start)
        .take(page_size as usize)
        .map(
            |(cwd, display_name, session_count, total_size, last_modified)| ProjectInfo {
                name: cwd.clone(),
                display_name,
                full_path: cwd,
                session_count: session_count as i64,
                total_size,
                last_modified,
            },
        )
        .collect();

    Ok(PaginatedProjects {
        items,
        total,
        page,
        page_size,
    })
}

/// Calculate SHA256 hash of a path (same as Gemini CLI)
fn get_path_hash(path: &str) -> String {
    use sha2::{Digest, Sha256};
    let mut hasher = Sha256::new();
    hasher.update(path.as_bytes());
    format!("{:x}", hasher.finalize())
}

/// Build hash -> path mapping for Gemini projects using rainbow table method
fn build_gemini_path_mapping(
    target_hashes: &std::collections::HashSet<String>,
) -> std::collections::HashMap<String, String> {
    use std::collections::HashMap;

    let mut results: HashMap<String, String> = HashMap::new();
    let home = dirs::home_dir().unwrap_or_default();

    // Define search paths with max depth
    let mut search_paths: Vec<(std::path::PathBuf, usize)> = vec![
        (home.clone(), 0),
        (home.join("Desktop"), 4),
        (home.join("Documents"), 4),
        (home.join("Downloads"), 3),
        (home.join("Projects"), 4),
        (home.join("Code"), 4),
        (home.join("workspace"), 4),
        (home.join("dev"), 4),
        (home.join("src"), 4),
        (home.join("work"), 4),
        (home.join("repos"), 4),
        (home.join("github"), 4),
    ];

    // Windows specific paths
    #[cfg(target_os = "windows")]
    {
        for drive in ["C:", "D:", "E:", "F:"] {
            let drive_path = std::path::PathBuf::from(format!("{}\\", drive));
            if drive_path.exists() {
                search_paths.extend(vec![
                    (drive_path.join("Projects"), 4),
                    (drive_path.join("Code"), 4),
                    (drive_path.join("workspace"), 4),
                    (drive_path.join("dev"), 4),
                ]);
            }
        }
    }

    fn scan_dir(
        dir_path: &std::path::Path,
        max_depth: usize,
        current_depth: usize,
        target_hashes: &std::collections::HashSet<String>,
        results: &mut std::collections::HashMap<String, String>,
    ) {
        if current_depth > max_depth || results.len() >= target_hashes.len() {
            return;
        }

        // Calculate hash for current directory
        let path_str = dir_path.to_string_lossy().to_string();
        let path_hash = get_path_hash(&path_str);
        if target_hashes.contains(&path_hash) && !results.contains_key(&path_hash) {
            results.insert(path_hash, path_str);
        }

        if results.len() >= target_hashes.len() {
            return;
        }

        // Scan subdirectories
        if let Ok(entries) = std::fs::read_dir(dir_path) {
            for entry in entries.flatten() {
                let item_path = entry.path();
                if !item_path.is_dir() {
                    continue;
                }

                let name = item_path.file_name().and_then(|n| n.to_str()).unwrap_or("");

                // Skip hidden and common irrelevant directories
                if name.starts_with('.')
                    || name == "node_modules"
                    || name == "venv"
                    || name == "__pycache__"
                    || name == "Library"
                    || name == "Applications"
                    || name == "target"
                    || name == "dist"
                    || name == "build"
                {
                    continue;
                }

                scan_dir(
                    &item_path,
                    max_depth,
                    current_depth + 1,
                    target_hashes,
                    results,
                );
                if results.len() >= target_hashes.len() {
                    return;
                }
            }
        }
    }

    for (search_path, depth) in search_paths {
        if search_path.exists() {
            scan_dir(&search_path, depth, 0, target_hashes, &mut results);
        }
        if results.len() >= target_hashes.len() {
            break;
        }
    }

    results
}

// Handle Gemini projects (from hash directories with chats subfolder)
fn get_gemini_projects(
    tmp_dir: std::path::PathBuf,
    page: i64,
    page_size: i64,
) -> Result<PaginatedProjects> {
    use std::collections::HashSet;

    if !tmp_dir.exists() {
        return Ok(PaginatedProjects {
            items: vec![],
            total: 0,
            page,
            page_size,
        });
    }

    let mut project_dirs: Vec<(std::path::PathBuf, f64)> = Vec::new();
    let mut all_hashes: HashSet<String> = HashSet::new();

    if let Ok(entries) = std::fs::read_dir(&tmp_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }

            let name = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("")
                .to_string();

            let chats_dir = path.join("chats");
            if chats_dir.exists() {
                if let Ok(meta) = path.metadata() {
                    if let Ok(mtime) = meta.modified() {
                        let secs = mtime
                            .duration_since(std::time::UNIX_EPOCH)
                            .map(|d| d.as_secs_f64())
                            .unwrap_or(0.0);

                        // Check if it's a valid 64-char hex hash
                        if name.len() == 64 && name.chars().all(|c| c.is_ascii_hexdigit()) {
                            all_hashes.insert(name.clone());
                        }
                        project_dirs.push((path, secs));
                    }
                }
            }
        }
    }

    // Sort by last_modified descending
    project_dirs.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));

    let total = project_dirs.len() as i64;
    let start = ((page - 1) * page_size) as usize;
    let page_dirs: Vec<_> = project_dirs
        .into_iter()
        .skip(start)
        .take(page_size as usize)
        .collect();

    // Build path mapping using rainbow table method
    let path_mapping = build_gemini_path_mapping(&all_hashes);

    let mut projects = Vec::new();
    for (path, _) in page_dirs {
        let hash_name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");

        let chats_dir = path.join("chats");
        let mut session_count = 0i64;
        let mut total_size = 0i64;
        let mut last_modified = 0f64;

        if let Ok(entries) = std::fs::read_dir(&chats_dir) {
            for entry in entries.flatten() {
                let session_path = entry.path();
                if session_path.is_file() {
                    let filename = session_path
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("");

                    if filename.starts_with("session-") && filename.ends_with(".json") {
                        session_count += 1;
                        if let Ok(meta) = session_path.metadata() {
                            total_size += meta.len() as i64;
                            if let Ok(mtime) = meta.modified() {
                                let secs = mtime
                                    .duration_since(std::time::UNIX_EPOCH)
                                    .map(|d| d.as_secs_f64())
                                    .unwrap_or(0.0);
                                if secs > last_modified {
                                    last_modified = secs;
                                }
                            }
                        }
                    }
                }
            }
        }

        if session_count > 0 {
            let is_hash = hash_name.len() == 64 && hash_name.chars().all(|c| c.is_ascii_hexdigit());

            // Try to get project path from rainbow table
            let (display_name, full_path) = if is_hash {
                if let Some(real_path) = path_mapping.get(hash_name) {
                    let name = std::path::Path::new(real_path)
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or(&format!("Project {}", &hash_name[..8]))
                        .to_string();
                    (name, real_path.clone())
                } else {
                    (
                        format!("Project {}", &hash_name[..8]),
                        hash_name.to_string(),
                    )
                }
            } else {
                (hash_name.to_string(), hash_name.to_string())
            };

            projects.push(ProjectInfo {
                name: hash_name.to_string(),
                display_name,
                full_path,
                session_count,
                total_size,
                last_modified,
            });
        }
    }

    Ok(PaginatedProjects {
        items: projects,
        total,
        page,
        page_size,
    })
}

fn codex_payload_text(value: Option<&serde_json::Value>) -> Option<String> {
    let value = value?;
    if let Some(text) = value.as_str() {
        let text = text.trim();
        return (!text.is_empty()).then(|| text.to_string());
    }
    let text = value
        .as_array()?
        .iter()
        .filter_map(|item| item.get("text").and_then(|text| text.as_str()))
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .collect::<Vec<_>>()
        .join("\n");
    (!text.is_empty()).then_some(text)
}

fn codex_is_injected_user_text(text: &str) -> bool {
    text.starts_with("# AGENTS.md instructions")
        || text.starts_with("<environment_context>")
        || text.starts_with("<user_instructions>")
}

fn codex_title_text(text: &str) -> String {
    let mut result = text.to_string();
    loop {
        let Some(start) = result.find("<image") else {
            break;
        };
        let end = result[start..]
            .find("</image>")
            .map(|offset| start + offset + "</image>".len())
            .or_else(|| result[start..].find("/>").map(|offset| start + offset + 2));
        let Some(end) = end else {
            break;
        };
        result.replace_range(start..end, "");
    }
    let result = result.trim();
    if result.is_empty() {
        crate::tr!("session.image")
    } else {
        result.to_string()
    }
}

fn codex_first_user_message(path: &std::path::Path) -> String {
    use std::io::{BufRead, BufReader};
    let Ok(file) = std::fs::File::open(path) else {
        return String::new();
    };
    let mut fallback = String::new();
    for line in BufReader::new(file).lines().flatten().take(500) {
        let Ok(data) = serde_json::from_str::<serde_json::Value>(&line) else {
            continue;
        };
        let Some(payload) = data.get("payload") else {
            continue;
        };
        let record_type = data.get("type").and_then(|value| value.as_str());
        let payload_type = payload.get("type").and_then(|value| value.as_str());
        if record_type != Some("response_item")
            || payload_type != Some("message")
            || payload.get("role").and_then(|value| value.as_str()) != Some("user")
        {
            continue;
        }
        let Some(text) = codex_payload_text(payload.get("content")) else {
            continue;
        };
        let text = text.trim();
        if text.is_empty() {
            continue;
        }
        let title = codex_title_text(text);
        if fallback.is_empty() {
            fallback = title.chars().take(200).collect();
        }
        if !codex_is_injected_user_text(text) {
            return title.chars().take(200).collect();
        }
    }
    fallback
}

// Handle Codex sessions (find by cwd)
fn get_codex_sessions(
    sessions_dir: std::path::PathBuf,
    project_name: &str,
    page: i64,
    page_size: i64,
) -> Result<PaginatedSessions> {
    use walkdir::WalkDir;

    if !sessions_dir.exists() {
        return Ok(PaginatedSessions {
            items: vec![],
            total: 0,
            page,
            page_size,
        });
    }

    let mut session_files: Vec<(std::path::PathBuf, std::fs::Metadata)> = Vec::new();

    // Use WalkDir to recursively search all subdirectories
    for entry in WalkDir::new(&sessions_dir)
        .follow_links(false)
        .into_iter()
        .filter_map(|e| e.ok())
    {
        let path = entry.path();
        if path.is_file() {
            let filename = path.file_name().and_then(|n| n.to_str()).unwrap_or("");

            if filename.starts_with("rollout-") && filename.ends_with(".jsonl") {
                if let Some(cwd) = extract_codex_cwd(path) {
                    if cwd == project_name {
                        if let Ok(meta) = path.metadata() {
                            session_files.push((path.to_path_buf(), meta));
                        }
                    }
                }
            }
        }
    }

    // Sort by mtime descending
    session_files.sort_by(|a, b| {
        let a_mtime =
            a.1.modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs_f64())
                .unwrap_or(0.0);
        let b_mtime =
            b.1.modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs_f64())
                .unwrap_or(0.0);
        b_mtime
            .partial_cmp(&a_mtime)
            .unwrap_or(std::cmp::Ordering::Equal)
    });

    let total = session_files.len() as i64;
    let start = ((page - 1) * page_size) as usize;
    let page_files: Vec<_> = session_files
        .into_iter()
        .skip(start)
        .take(page_size as usize)
        .collect();

    let mut sessions = Vec::new();
    for (path, meta) in page_files {
        let session_id = path
            .file_stem()
            .and_then(|n| n.to_str())
            .unwrap_or("")
            .to_string();

        let size = meta.len() as i64;
        let mtime = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_secs_f64())
            .unwrap_or(0.0);

        let first_message = codex_first_user_message(&path);

        sessions.push(SessionInfo {
            session_id,
            size,
            mtime,
            first_message,
            git_branch: String::new(),
            summary: String::new(),
        });
    }

    Ok(PaginatedSessions {
        items: sessions,
        total,
        page,
        page_size,
    })
}

// Handle Codex sessions (find by cwd) - 异步版本，支持自定义配置目录
async fn get_codex_sessions_async(
    db: &SqlitePool,
    agent_id: &str,
    project_name: &str,
    page: i64,
    page_size: i64,
) -> Result<PaginatedSessions> {
    let config_dir = get_cli_config_dir_path(db, agent_id).await;
    let sessions_dir = config_dir.join("sessions");
    let project_name = project_name.to_string();

    run_session_blocking(move || get_codex_sessions(sessions_dir, &project_name, page, page_size))
        .await
}

// Handle Gemini sessions
fn get_gemini_sessions(
    chats_dir: std::path::PathBuf,
    page: i64,
    page_size: i64,
) -> Result<PaginatedSessions> {
    if !chats_dir.exists() {
        return Ok(PaginatedSessions {
            items: vec![],
            total: 0,
            page,
            page_size,
        });
    }

    let mut session_files: Vec<(std::path::PathBuf, std::fs::Metadata)> = Vec::new();

    if let Ok(entries) = std::fs::read_dir(&chats_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_file() {
                let filename = path.file_name().and_then(|n| n.to_str()).unwrap_or("");

                if filename.starts_with("session-") && filename.ends_with(".json") {
                    if let Ok(meta) = path.metadata() {
                        session_files.push((path, meta));
                    }
                }
            }
        }
    }

    // Sort by mtime descending
    session_files.sort_by(|a, b| {
        let a_mtime =
            a.1.modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs_f64())
                .unwrap_or(0.0);
        let b_mtime =
            b.1.modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs_f64())
                .unwrap_or(0.0);
        b_mtime
            .partial_cmp(&a_mtime)
            .unwrap_or(std::cmp::Ordering::Equal)
    });

    let total = session_files.len() as i64;
    let start = ((page - 1) * page_size) as usize;
    let page_files: Vec<_> = session_files
        .into_iter()
        .skip(start)
        .take(page_size as usize)
        .collect();

    let mut sessions = Vec::new();
    for (path, meta) in page_files {
        let session_id = path
            .file_stem()
            .and_then(|n| n.to_str())
            .unwrap_or("")
            .to_string();

        let size = meta.len() as i64;
        let mtime = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_secs_f64())
            .unwrap_or(0.0);

        // Try to extract first message
        let mut first_message = String::new();
        if let Ok(content) = std::fs::read_to_string(&path) {
            if let Ok(json) = serde_json::from_str::<serde_json::Value>(&content) {
                if let Some(messages) = json.get("messages").and_then(|m| m.as_array()) {
                    for msg in messages {
                        if msg.get("type").and_then(|t| t.as_str()) == Some("user") {
                            if let Some(content_val) = msg.get("content") {
                                if let Some(text) = content_val.as_str() {
                                    first_message = text.chars().take(200).collect();
                                    break;
                                } else if let Some(arr) = content_val.as_array() {
                                    for item in arr {
                                        if let Some(text) =
                                            item.get("text").and_then(|t| t.as_str())
                                        {
                                            first_message = text.chars().take(200).collect();
                                            break;
                                        }
                                    }
                                    if !first_message.is_empty() {
                                        break;
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        sessions.push(SessionInfo {
            session_id,
            size,
            mtime,
            first_message,
            git_branch: String::new(),
            summary: String::new(),
        });
    }

    Ok(PaginatedSessions {
        items: sessions,
        total,
        page,
        page_size,
    })
}

// Handle Gemini sessions - 异步版本，支持自定义配置目录
async fn get_gemini_sessions_async(
    db: &SqlitePool,
    agent_id: &str,
    project_name: &str,
    page: i64,
    page_size: i64,
) -> Result<PaginatedSessions> {
    let config_dir = get_cli_config_dir_path(db, agent_id).await;
    let chats_dir = config_dir.join("tmp").join(project_name).join("chats");
    run_session_blocking(move || get_gemini_sessions(chats_dir, page, page_size)).await
}

// Parse Codex messages from JSONL file - 异步版本，支持自定义配置目录
async fn get_codex_messages_async(
    db: &SqlitePool,
    agent_id: &str,
    session_id: &str,
) -> Result<Vec<SessionMessage>> {
    use std::io::{BufRead, BufReader};
    use walkdir::WalkDir;

    let config_dir = get_cli_config_dir_path(db, agent_id).await;
    let sessions_dir = config_dir.join("sessions");
    let session_id = session_id.to_string();

    run_session_blocking(move || {
        // Find the session file by searching recursively
        let mut session_file_path: Option<std::path::PathBuf> = None;
        for entry in WalkDir::new(&sessions_dir)
            .follow_links(false)
            .into_iter()
            .filter_map(|e| e.ok())
        {
            let path = entry.path();
            if path.is_file() {
                // Match session_id which is the stem (filename without extension)
                if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
                    if stem == session_id {
                        session_file_path = Some(path.to_path_buf());
                        break;
                    }
                }
            }
        }

        let session_file = session_file_path
            .ok_or_else(|| crate::tr!("err.session.file_not_found", session_id))?;

        let file = std::fs::File::open(&session_file)
            .map_err(|e| crate::tr!("err.session.file_open_failed", e))?;
        let reader = BufReader::new(file);

        let mut messages = Vec::new();

        for line in reader.lines().flatten() {
            if let Ok(data) = serde_json::from_str::<serde_json::Value>(&line) {
                let msg_type = data.get("type").and_then(|t| t.as_str());

                // Only process response_item for structured messages
                if msg_type == Some("response_item") {
                    if let Some(payload) = data.get("payload") {
                        let item_type = payload.get("type").and_then(|t| t.as_str());
                        let role = payload.get("role").and_then(|r| r.as_str());
                        let timestamp = data.get("timestamp").and_then(|t| t.as_i64());

                        // User / developer / system messages: keep injected context in the record.
                        if matches!(role, Some("user") | Some("developer") | Some("system"))
                            && item_type == Some("message")
                        {
                            if let Some(content_list) =
                                payload.get("content").and_then(|c| c.as_array())
                            {
                                let text_parts: Vec<String> = content_list
                                    .iter()
                                    .filter_map(|item| {
                                        let item_type = item.get("type").and_then(|t| t.as_str());
                                        if item_type == Some("input_text")
                                            || item_type == Some("text")
                                        {
                                            item.get("text")
                                                .and_then(|t| t.as_str())
                                                .map(str::trim)
                                                .filter(|text| !text.is_empty())
                                                .map(str::to_string)
                                        } else {
                                            None
                                        }
                                    })
                                    .collect();
                                if !text_parts.is_empty() {
                                    let content = text_parts.join("\n\n");
                                    let content = if content.contains("<image") {
                                        content
                                    } else {
                                        strip_image_markers(&content)
                                    };
                                    let injected = role != Some("user")
                                        || codex_is_injected_user_text(&content);
                                    let message = SessionMessage {
                                        role: "user".to_string(),
                                        content,
                                        timestamp,
                                    };
                                    messages.push(if injected {
                                        message.injected()
                                    } else {
                                        message
                                    });
                                }
                            }
                        }
                        // Assistant messages
                        else if role == Some("assistant") && item_type == Some("message") {
                            if let Some(content_list) =
                                payload.get("content").and_then(|c| c.as_array())
                            {
                                let text_parts: Vec<String> = content_list
                                    .iter()
                                    .filter_map(|item| {
                                        let item_type = item.get("type").and_then(|t| t.as_str());
                                        if item_type == Some("output_text")
                                            || item_type == Some("text")
                                        {
                                            item.get("text")
                                                .and_then(|t| t.as_str())
                                                .map(str::trim)
                                                .filter(|text| !text.is_empty())
                                                .map(str::to_string)
                                        } else {
                                            None
                                        }
                                    })
                                    .collect();
                                if !text_parts.is_empty() {
                                    messages.push(SessionMessage {
                                        role: "assistant".to_string(),
                                        content: text_parts.join("\n\n"),
                                        timestamp,
                                    });
                                }
                            }
                        }
                        // Reasoning summary
                        else if item_type == Some("reasoning") {
                            let summary = payload.get("summary").and_then(|s| s.as_array());
                            if let Some(summary_arr) = summary {
                                let text_parts: Vec<String> = summary_arr
                                    .iter()
                                    .filter_map(|item| {
                                        if item.get("type").and_then(|t| t.as_str())
                                            == Some("summary_text")
                                        {
                                            item.get("text")
                                                .and_then(|t| t.as_str())
                                                .map(str::trim)
                                                .filter(|text| !text.is_empty())
                                                .map(str::to_string)
                                        } else {
                                            None
                                        }
                                    })
                                    .collect();
                                if !text_parts.is_empty() {
                                    messages.push(SessionMessage {
                                        role: "assistant".to_string(),
                                        content: crate::tr!(
                                            "session.reasoning",
                                            text_parts.join("\n")
                                        ),
                                        timestamp,
                                    });
                                }
                            }
                        }
                        // Function call (tool use)
                        else if item_type == Some("function_call") {
                            let name = payload
                                .get("name")
                                .and_then(|n| n.as_str())
                                .unwrap_or("unknown");
                            let arguments = payload
                                .get("arguments")
                                .and_then(|a| a.as_str())
                                .unwrap_or("{}");
                            let args_str =
                                match serde_json::from_str::<serde_json::Value>(arguments) {
                                    Ok(args_obj) => serde_json::to_string_pretty(&args_obj)
                                        .unwrap_or_else(|_| arguments.to_string()),
                                    Err(_) => arguments.to_string(),
                                };
                            messages.push(SessionMessage {
                                role: "assistant".to_string(),
                                content: crate::tr!("session.tool_call", name, args_str),
                                timestamp,
                            });
                        }
                        // Function call output (tool result)
                        else if item_type == Some("function_call_output") {
                            let output =
                                payload.get("output").and_then(|o| o.as_str()).unwrap_or("");
                            if !output.is_empty() {
                                messages.push(SessionMessage {
                                    role: "user".to_string(),
                                    content: crate::tr!("session.tool_result", output),
                                    timestamp,
                                });
                            }
                        }
                    }
                }
            }
        }

        Ok(messages)
    })
    .await
}

// Parse Claude Code messages from JSONL content
fn strip_image_markers(text: &str) -> String {
    static RE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let re = RE.get_or_init(|| regex::Regex::new(r"(?i)\[image(?:\s*#?\s*\d+)?\]").unwrap());
    re.replace_all(text, "").trim().to_string()
}

fn image_markdown_data_url(mime: &str, data: &str) -> String {
    if data.starts_with("data:") {
        format!("![image]({})", data)
    } else {
        format!("![image](data:{};base64,{})", mime, data)
    }
}

fn image_markdown_url(url: &str) -> String {
    format!("![image]({})", url)
}

fn is_claude_image_source_marker(text: &str) -> bool {
    let text = text.trim();
    text.starts_with("[Image: source: ") && text.ends_with(']')
}

fn claude_image_markdown(item: &serde_json::Value) -> Option<String> {
    let source = item.get("source")?;
    match source.get("type").and_then(|kind| kind.as_str()) {
        Some("base64") => {
            let data = source.get("data").and_then(|data| data.as_str())?;
            let mime = source
                .get("media_type")
                .and_then(|mime| mime.as_str())
                .unwrap_or("image/png");
            Some(image_markdown_data_url(mime, data))
        }
        Some("url") => source
            .get("url")
            .and_then(|url| url.as_str())
            .map(image_markdown_url),
        _ => None,
    }
}

fn flush_session_parts(
    messages: &mut Vec<SessionMessage>,
    role: &str,
    parts: &mut Vec<String>,
    timestamp: Option<i64>,
) {
    if parts.is_empty() {
        return;
    }
    let content = parts.join("\n\n");
    parts.clear();
    if !content.trim().is_empty() {
        messages.push(SessionMessage {
            role: role.to_string(),
            content,
            timestamp,
        });
    }
}

fn parse_claude_jsonl(content: &str) -> Result<Vec<SessionMessage>> {
    use std::io::{BufRead, BufReader};

    let mut messages = Vec::new();
    let reader = BufReader::new(content.as_bytes());

    for line in reader.lines().flatten() {
        if line.trim().is_empty() {
            continue;
        }

        if let Ok(data) = serde_json::from_str::<serde_json::Value>(&line) {
            let msg_type = data.get("type").and_then(|t| t.as_str());

            if msg_type == Some("attachment") {
                let content = data
                    .get("rendered")
                    .and_then(|rendered| rendered.as_array())
                    .map(|items| {
                        items
                            .iter()
                            .filter_map(|item| {
                                item.get("content").and_then(|content| content.as_str())
                            })
                            .collect::<Vec<_>>()
                            .join("\n")
                    })
                    .unwrap_or_default();
                let content = content.trim();
                if !content.is_empty() && content != "Warmup" {
                    let role = data
                        .get("renderedRole")
                        .and_then(|role| role.as_str())
                        .unwrap_or("user");
                    messages.push(
                        SessionMessage {
                            role: if role == "assistant" {
                                "assistant"
                            } else {
                                "user"
                            }
                            .to_string(),
                            content: content.to_string(),
                            timestamp: None,
                        }
                        .injected(),
                    );
                }
                continue;
            }

            if msg_type == Some("user") || msg_type == Some("assistant") {
                let role = msg_type.unwrap();
                let timestamp = data.get("timestamp").and_then(|t| t.as_i64());

                if let Some(message) = data.get("message") {
                    let content_val = message.get("content");

                    if let Some(arr) = content_val.and_then(|c| c.as_array()) {
                        let has_image = arr.iter().any(|item| {
                            item.get("type").and_then(|kind| kind.as_str()) == Some("image")
                        });
                        let mut parts: Vec<String> = Vec::new();
                        for item in arr {
                            let Some(item_type) = item.get("type").and_then(|kind| kind.as_str())
                            else {
                                continue;
                            };
                            match item_type {
                                "text" => {
                                    if let Some(text) =
                                        item.get("text").and_then(|text| text.as_str())
                                    {
                                        if is_claude_image_source_marker(text) {
                                            continue;
                                        }
                                        let text = if has_image {
                                            strip_image_markers(text)
                                        } else {
                                            text.to_string()
                                        };
                                        if !text.is_empty() {
                                            parts.push(text);
                                        }
                                    }
                                }
                                "tool_use" if role == "assistant" => {
                                    flush_session_parts(&mut messages, role, &mut parts, timestamp);
                                    let tool_name = item
                                        .get("name")
                                        .and_then(|name| name.as_str())
                                        .unwrap_or("unknown");
                                    let input_str = item
                                        .get("input")
                                        .map(|input| {
                                            serde_json::to_string_pretty(input)
                                                .unwrap_or_else(|_| "{}".to_string())
                                        })
                                        .unwrap_or_else(|| "{}".to_string());
                                    messages.push(SessionMessage {
                                        role: "assistant".to_string(),
                                        content: crate::tr!(
                                            "session.tool_call",
                                            tool_name,
                                            input_str
                                        ),
                                        timestamp,
                                    });
                                }
                                "tool_result" if role == "user" => {
                                    flush_session_parts(&mut messages, role, &mut parts, timestamp);
                                    let result_str = item
                                        .get("content")
                                        .map(|content| {
                                            content.as_str().map(str::to_string).unwrap_or_else(
                                                || {
                                                    serde_json::to_string_pretty(content)
                                                        .unwrap_or_default()
                                                },
                                            )
                                        })
                                        .unwrap_or_default();
                                    if !result_str.is_empty() {
                                        messages.push(SessionMessage {
                                            role: "user".to_string(),
                                            content: crate::tr!("session.tool_result", result_str),
                                            timestamp,
                                        });
                                    }
                                }
                                "thinking" if role == "assistant" => {
                                    flush_session_parts(&mut messages, role, &mut parts, timestamp);
                                    if let Some(thinking) =
                                        item.get("thinking").and_then(|text| text.as_str())
                                    {
                                        if !thinking.is_empty() {
                                            messages.push(SessionMessage {
                                                role: "assistant".to_string(),
                                                content: crate::tr!("session.thinking", thinking),
                                                timestamp,
                                            });
                                        }
                                    }
                                }
                                "image" => {
                                    parts.push(
                                        claude_image_markdown(item)
                                            .unwrap_or_else(|| crate::tr!("session.image")),
                                    );
                                }
                                _ => {}
                            }
                        }
                        flush_session_parts(&mut messages, role, &mut parts, timestamp);
                    } else if let Some(text) = content_val.and_then(|c| c.as_str()) {
                        if !text.is_empty()
                            && text != "Warmup"
                            && !is_claude_image_source_marker(text)
                        {
                            messages.push(SessionMessage {
                                role: role.to_string(),
                                content: text.to_string(),
                                timestamp,
                            });
                        }
                    }
                }
            }
        }
    }

    Ok(messages)
}

fn get_session_messages_from_file(
    cli_type: &str,
    session_file: std::path::PathBuf,
) -> Result<Vec<SessionMessage>> {
    let content = std::fs::read_to_string(&session_file)
        .map_err(|e| crate::tr!("err.session.file_read_failed", e))?;

    parse_session_messages_content(cli_type, &content)
}

fn parse_session_messages_content(cli_type: &str, content: &str) -> Result<Vec<SessionMessage>> {
    // For Claude Code JSONL format
    if cli_type == "claude_code" {
        return parse_claude_jsonl(content);
    }

    // For Gemini JSON format
    let json: serde_json::Value = serde_json::from_str(content)
        .map_err(|e| crate::tr!("err.session.json_parse_failed", e))?;

    let mut messages = Vec::new();

    // Try to parse messages in different formats
    if let Some(msgs) = json.get("messages").and_then(|m| m.as_array()) {
        // Standard format with messages array
        for msg in msgs {
            let msg_type = msg.get("type").and_then(|t| t.as_str()).unwrap_or("");

            let timestamp = msg
                .get("timestamp")
                .and_then(|t| t.as_str())
                .map(|s| {
                    chrono::DateTime::parse_from_rfc3339(s)
                        .ok()
                        .map(|dt| dt.timestamp())
                })
                .flatten();

            if msg_type == "user" {
                // User message
                let mut text_parts = Vec::new();
                if let Some(content_val) = msg.get("content") {
                    if let Some(text) = content_val.as_str() {
                        text_parts.push(text.to_string());
                    } else if let Some(arr) = content_val.as_array() {
                        for item in arr {
                            if let Some(text) = item.get("text").and_then(|t| t.as_str()) {
                                text_parts.push(text.to_string());
                            }
                        }
                    }
                }

                let content = text_parts.join("\n\n");

                if !content.is_empty() {
                    messages.push(SessionMessage {
                        role: "user".to_string(),
                        content,
                        timestamp,
                    });
                }
            } else if msg_type == "gemini" || msg_type == "assistant" || msg_type == "ai" {
                // Gemini/Assistant message - may contain content, thoughts, and toolCalls
                let mut text_parts = Vec::new();

                // Get main content
                if let Some(content_val) = msg.get("content") {
                    if let Some(text) = content_val.as_str() {
                        if !text.is_empty() {
                            text_parts.push(text.to_string());
                        }
                    }
                }

                // Handle thoughts
                if let Some(thoughts) = msg.get("thoughts").and_then(|t| t.as_array()) {
                    for thought in thoughts {
                        if let Some(desc) = thought.get("description").and_then(|d| d.as_str()) {
                            if !desc.is_empty() {
                                text_parts.push(crate::tr!("session.thinking", desc));
                            }
                        }
                    }
                }

                // Handle tool calls
                if let Some(tool_calls) = msg.get("toolCalls").and_then(|t| t.as_array()) {
                    for tool_call in tool_calls {
                        let tool_name = tool_call
                            .get("displayName")
                            .or_else(|| tool_call.get("name"))
                            .and_then(|n| n.as_str())
                            .unwrap_or("unknown");
                        let result_display = tool_call
                            .get("resultDisplay")
                            .and_then(|r| r.as_str())
                            .unwrap_or("");
                        if !result_display.is_empty() {
                            text_parts.push(crate::tr!("session.tool", tool_name, result_display));
                        }
                    }
                }

                let final_content = text_parts.join("\n\n");
                if !final_content.is_empty() {
                    messages.push(SessionMessage {
                        role: "assistant".to_string(),
                        content: final_content,
                        timestamp,
                    });
                }
            }
        }
    } else if let Some(conversation) = json.as_object() {
        // Try to parse as flat object with role-based keys
        for (key, value) in conversation {
            if key == "id" || key == "title" || key == "created_at" || key == "updated_at" {
                continue;
            }
            let role = if key.starts_with("user") || key.starts_with("human") {
                "user"
            } else if key.starts_with("assistant") || key.starts_with("ai") {
                "assistant"
            } else {
                continue;
            };

            if let Some(text) = value.as_str() {
                messages.push(SessionMessage {
                    role: role.to_string(),
                    content: text.to_string(),
                    timestamp: None,
                });
            }
        }
    }

    Ok(messages)
}

async fn ensure_opencode_v2(connection: &mut SqliteConnection) -> Result<()> {
    let table_count = sqlx::query_scalar::<_, i64>(
        r#"
        SELECT COUNT(*)
        FROM sqlite_master
        WHERE type = 'table'
          AND name IN ('session_v2', 'session_message')
        "#,
    )
    .fetch_one(&mut *connection)
    .await
    .map_err(|error| crate::tr!("err.session.opencode_schema_failed", error))?;

    if table_count < 2 {
        return Err(crate::tr!("err.session.opencode_v2_required"));
    }
    Ok(())
}

fn opencode_data_dir() -> Result<std::path::PathBuf> {
    if let Ok(data_dir) = std::env::var("OPENCODE_DATA") {
        if !data_dir.is_empty() {
            return Ok(std::path::PathBuf::from(data_dir));
        }
    }
    if let Ok(xdg_data_home) = std::env::var("XDG_DATA_HOME") {
        if !xdg_data_home.is_empty() {
            return Ok(std::path::PathBuf::from(xdg_data_home).join("opencode"));
        }
    }

    let home = dirs::home_dir().ok_or_else(|| crate::tr!("err.session.home_dir_missing"))?;
    let legacy = home.join(".local").join("share").join("opencode");

    // OpenCode V2 on Windows uses %LOCALAPPDATA%\opencode, while older
    // builds kept the XDG-style path. Use the newest database when both exist.
    let mut candidates = vec![legacy.clone()];
    if cfg!(windows) {
        if let Some(local_app_data) = dirs::data_local_dir() {
            candidates.push(local_app_data.join("opencode"));
        }
    }
    let existing = candidates
        .iter()
        .filter(|directory| directory.join("opencode.db").is_file())
        .max_by_key(|directory| {
            std::fs::metadata(directory.join("opencode.db"))
                .and_then(|metadata| metadata.modified())
                .ok()
                .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|duration| duration.as_millis())
                .unwrap_or(0)
        });

    Ok(existing.cloned().unwrap_or(legacy))
}

fn opencode_db_path() -> Result<std::path::PathBuf> {
    if let Ok(custom_path) = std::env::var("OPENCODE_DB") {
        if !custom_path.is_empty() {
            let path = std::path::PathBuf::from(custom_path);
            return if path.is_absolute() {
                Ok(path)
            } else {
                Ok(opencode_data_dir()?.join(path))
            };
        }
    }

    Ok(opencode_data_dir()?.join("opencode.db"))
}

async fn open_opencode_db() -> Result<SqliteConnection> {
    let path = opencode_db_path()?;
    if !path.is_file() {
        return Err(crate::tr!(
            "err.session.opencode_db_not_found",
            path.display()
        ));
    }

    let options = SqliteConnectOptions::new()
        .filename(&path)
        .read_only(true)
        .create_if_missing(false);
    let mut connection = SqliteConnection::connect_with(&options)
        .await
        .map_err(|error| crate::tr!("err.session.opencode_db_open_failed", error))?;
    ensure_opencode_v2(&mut connection).await?;
    Ok(connection)
}

async fn query_opencode_projects(
    connection: &mut SqliteConnection,
    page: i64,
    page_size: i64,
) -> Result<PaginatedProjects> {
    let total = sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM project")
        .fetch_one(&mut *connection)
        .await
        .map_err(|error| crate::tr!("err.session.opencode_count_projects_failed", error))?;
    let offset = (page - 1) * page_size;
    let rows = sqlx::query_as::<_, (String, String, Option<String>, i64, i64, i64)>(
        r#"
        SELECT
            p.id,
            p.worktree,
            p.name,
            (SELECT COUNT(*)
             FROM session_v2 s
             WHERE s.project_id = p.id
               AND s.time_archived IS NULL
               AND s.parent_id IS NULL) AS session_count,
            COALESCE((SELECT SUM(length(CAST(sm.data AS BLOB)))
                      FROM session_message sm
                      JOIN session_v2 s ON s.id = sm.session_id
                      WHERE s.project_id = p.id AND s.time_archived IS NULL), 0)
                AS total_size,
            MAX(
                COALESCE((SELECT MAX(s.time_updated)
                          FROM session_v2 s
                          WHERE s.project_id = p.id AND s.time_archived IS NULL), 0),
                p.time_updated,
                0
            ) AS last_modified
        FROM project p
        ORDER BY last_modified DESC, p.id ASC
        LIMIT ? OFFSET ?
        "#,
    )
    .bind(page_size)
    .bind(offset)
    .fetch_all(&mut *connection)
    .await
    .map_err(|error| crate::tr!("err.session.opencode_query_projects_failed", error))?;

    let items = rows
        .into_iter()
        .map(
            |(id, worktree, name, session_count, total_size, last_modified)| ProjectInfo {
                display_name: name
                    .filter(|name| !name.trim().is_empty())
                    .unwrap_or_else(|| id.clone()),
                name: id,
                full_path: worktree,
                session_count,
                total_size,
                last_modified: last_modified as f64 / 1000.0,
            },
        )
        .collect();

    Ok(PaginatedProjects {
        items,
        total,
        page,
        page_size,
    })
}

async fn get_opencode_projects(page: i64, page_size: i64) -> Result<PaginatedProjects> {
    let mut connection = open_opencode_db().await?;
    query_opencode_projects(&mut connection, page, page_size).await
}

fn opencode_text_from_content(value: &serde_json::Value) -> String {
    let mut parts = Vec::new();
    if let Some(text) = value
        .get("text")
        .and_then(serde_json::Value::as_str)
        .filter(|text| !text.trim().is_empty())
    {
        parts.push(text.to_owned());
    }
    if let Some(content) = value.get("content") {
        if let Some(text) = content.as_str().filter(|text| !text.trim().is_empty()) {
            parts.push(text.to_owned());
        } else if let Some(content) = content.as_array() {
            for part in content {
                if part
                    .get("type")
                    .and_then(serde_json::Value::as_str)
                    .is_some_and(|kind| kind != "text")
                {
                    continue;
                }
                if let Some(text) = part
                    .get("text")
                    .and_then(serde_json::Value::as_str)
                    .filter(|text| !text.trim().is_empty())
                {
                    parts.push(text.to_owned());
                }
            }
        }
    }
    strip_image_markers(&parts.join("\n"))
}

fn opencode_user_content(value: &serde_json::Value) -> String {
    let mut parts = Vec::new();
    if let Some(text) = value.get("text").and_then(|text| text.as_str()) {
        let text = strip_image_markers(text);
        if !text.is_empty() {
            parts.push(text);
        }
    }
    if let Some(files) = value.get("files").and_then(|files| files.as_array()) {
        for file in files {
            let Some(mime) = file.get("mime").and_then(|mime| mime.as_str()) else {
                continue;
            };
            if !mime.starts_with("image/") {
                continue;
            }
            if let Some(data) = file.get("data").and_then(|data| data.as_str()) {
                parts.push(image_markdown_data_url(mime, data));
            }
        }
    }
    if parts.is_empty() {
        opencode_text_from_content(value)
    } else {
        parts.join("\n\n")
    }
}

fn opencode_image_part(part: &serde_json::Value) -> Option<String> {
    if let Some(url) = part.get("url").and_then(|url| url.as_str()) {
        return Some(image_markdown_url(url));
    }
    if let Some(data) = part.get("data").and_then(|data| data.as_str()) {
        let mime = part
            .get("mime")
            .or_else(|| part.get("mediaType"))
            .and_then(|mime| mime.as_str())
            .unwrap_or("image/png");
        return Some(image_markdown_data_url(mime, data));
    }
    Some("[image]".to_string())
}

fn opencode_preview(text: String) -> String {
    text.chars().take(200).collect()
}

async fn opencode_first_user_text(
    connection: &mut SqliteConnection,
    session_id: &str,
) -> Result<String> {
    let rows = sqlx::query_scalar::<_, String>(
        r#"
        SELECT data
        FROM session_message
        WHERE session_id = ? AND type = 'user'
        ORDER BY seq ASC, time_created ASC, id ASC
        LIMIT 10
        "#,
    )
    .bind(session_id)
    .fetch_all(&mut *connection)
    .await
    .map_err(|error| crate::tr!("err.session.opencode_query_preview_failed", error))?;

    for data in rows {
        if let Ok(value) = serde_json::from_str::<serde_json::Value>(&data) {
            let text = opencode_text_from_content(&value);
            if !text.trim().is_empty() {
                return Ok(opencode_preview(text));
            }
        }
    }

    Ok(String::new())
}

async fn query_opencode_sessions(
    connection: &mut SqliteConnection,
    project_id: &str,
    page: i64,
    page_size: i64,
) -> Result<PaginatedSessions> {
    let total = sqlx::query_scalar::<_, i64>(
        r#"
        SELECT COUNT(*)
        FROM session_v2
        WHERE project_id = ? AND time_archived IS NULL AND parent_id IS NULL
        "#,
    )
    .bind(project_id)
    .fetch_one(&mut *connection)
    .await
    .map_err(|error| crate::tr!("err.session.opencode_count_sessions_failed", error))?;
    let offset = (page - 1) * page_size;
    let rows = sqlx::query_as::<_, (String, String, i64, i64)>(
        r#"
        SELECT
            s.id,
            COALESCE(s.title, ''),
            COALESCE(s.time_updated, 0),
            COALESCE((SELECT SUM(length(CAST(sm.data AS BLOB)))
                      FROM session_message sm
                      WHERE sm.session_id = s.id), 0)
        FROM session_v2 s
        WHERE s.project_id = ? AND s.time_archived IS NULL AND s.parent_id IS NULL
        ORDER BY s.time_updated DESC, s.id ASC
        LIMIT ? OFFSET ?
        "#,
    )
    .bind(project_id)
    .bind(page_size)
    .bind(offset)
    .fetch_all(&mut *connection)
    .await
    .map_err(|error| crate::tr!("err.session.opencode_query_sessions_failed", error))?;

    let mut items = Vec::with_capacity(rows.len());
    for (session_id, title, time_updated, size) in rows {
        let preview = opencode_first_user_text(connection, &session_id).await?;
        items.push(SessionInfo {
            session_id,
            size,
            mtime: time_updated as f64 / 1000.0,
            first_message: if preview.is_empty() {
                title.clone()
            } else {
                preview
            },
            git_branch: String::new(),
            summary: title,
        });
    }

    Ok(PaginatedSessions {
        items,
        total,
        page,
        page_size,
    })
}

async fn get_opencode_sessions(
    project_id: &str,
    page: i64,
    page_size: i64,
) -> Result<PaginatedSessions> {
    let mut connection = open_opencode_db().await?;
    query_opencode_sessions(&mut connection, project_id, page, page_size).await
}

fn opencode_tool_output(state: &serde_json::Value) -> Option<String> {
    if let Some(output) = state
        .get("output")
        .and_then(serde_json::Value::as_str)
        .filter(|output| !output.trim().is_empty())
    {
        return Some(output.to_owned());
    }

    let content = state.get("content")?.as_array()?;
    let text = content
        .iter()
        .filter_map(|block| block.get("text").and_then(serde_json::Value::as_str))
        .filter(|text| !text.trim().is_empty())
        .collect::<Vec<_>>()
        .join("\n");
    if text.trim().is_empty() {
        None
    } else {
        Some(text)
    }
}

fn opencode_part_text(part: &serde_json::Value) -> Option<String> {
    match part.get("type").and_then(|kind| kind.as_str()) {
        Some("text") => part
            .get("text")
            .and_then(|text| text.as_str())
            .filter(|text| !text.trim().is_empty())
            .map(str::to_owned),
        Some("reasoning") => part
            .get("text")
            .or_else(|| part.get("thinking"))
            .and_then(|text| text.as_str())
            .filter(|text| !text.trim().is_empty())
            .map(|text| crate::tr!("session.thinking", text)),
        Some("tool") => {
            let name = part
                .get("tool")
                .or_else(|| part.get("name"))
                .and_then(|name| name.as_str())
                .unwrap_or("unknown");
            let state = part.get("state");
            let input = state
                .and_then(|state| state.get("input"))
                .or_else(|| part.get("input"))
                .map(|input| serde_json::to_string_pretty(input).unwrap_or_default())
                .unwrap_or_else(|| "{}".to_string());
            let mut output = crate::tr!("session.tool_call", name, input);
            if let Some(result) = state.and_then(opencode_tool_output) {
                output.push('\n');
                output.push_str(&crate::tr!("session.tool_result", result));
            }
            Some(output)
        }
        Some("file") | Some("image") => opencode_image_part(part),
        _ => None,
    }
}

async fn query_opencode_messages(
    connection: &mut SqliteConnection,
    project_id: &str,
    session_id: &str,
) -> Result<Vec<SessionMessage>> {
    let rows = sqlx::query_as::<_, (String, i64, String)>(
        r#"
        SELECT sm.type, COALESCE(sm.time_created, 0), sm.data
        FROM session_message sm
        JOIN session_v2 s ON s.id = sm.session_id
        WHERE sm.session_id = ? AND s.project_id = ? AND s.time_archived IS NULL
        ORDER BY sm.seq ASC, sm.time_created ASC, sm.id ASC
        "#,
    )
    .bind(session_id)
    .bind(project_id)
    .fetch_all(&mut *connection)
    .await
    .map_err(|error| crate::tr!("err.session.opencode_query_messages_failed", error))?;

    let mut messages = Vec::new();
    for (message_type, time_created, data) in rows {
        let injected = matches!(message_type.as_str(), "system" | "developer");
        let role = match message_type.as_str() {
            "user" | "system" | "developer" => "user",
            "assistant" => "assistant",
            _ => continue,
        };
        let Ok(data) = serde_json::from_str::<serde_json::Value>(&data) else {
            continue;
        };

        let timestamp = Some(time_created / 1000);
        if role == "user" {
            let content = opencode_user_content(&data);
            if content.trim().is_empty() {
                continue;
            }
            let message = SessionMessage {
                role: "user".to_string(),
                content,
                timestamp,
            };
            messages.push(if injected {
                message.injected()
            } else {
                message
            });
            continue;
        }

        let mut pushed = false;
        if let Some(parts) = data.get("content").and_then(|content| content.as_array()) {
            for part in parts {
                let Some(content) = opencode_part_text(part) else {
                    continue;
                };
                if content.trim().is_empty() {
                    continue;
                }
                messages.push(SessionMessage {
                    role: "assistant".to_string(),
                    content,
                    timestamp,
                });
                pushed = true;
            }
        }
        if !pushed {
            let content = opencode_text_from_content(&data);
            if !content.trim().is_empty() {
                messages.push(SessionMessage {
                    role: "assistant".to_string(),
                    content,
                    timestamp,
                });
            }
        }
    }

    Ok(messages)
}

async fn get_opencode_messages(project_id: &str, session_id: &str) -> Result<Vec<SessionMessage>> {
    let mut connection = open_opencode_db().await?;
    query_opencode_messages(&mut connection, project_id, session_id).await
}

async fn session_adapter(db: &SqlitePool, agent_id: &str) -> Result<String> {
    let resolved = crate::services::agent::get_agent(db, agent_id)
        .await
        .map_err(|error| error.to_string())?
        .ok_or_else(|| crate::tr!("err.session.agent_unknown", agent_id))?;
    let feature = resolved.features.sessions;
    if !feature.enabled {
        return Err(crate::tr!("err.session.agent_unsupported", agent_id));
    }
    let adapter = feature
        .adapter
        .ok_or_else(|| crate::tr!("err.session.missing_adapter", agent_id))?;
    if !matches!(
        adapter.as_str(),
        "claude_code"
            | "codex"
            | "gemini"
            | "opencode"
            | "kimi_code"
            | "zcode"
            | "grok"
            | "pi"
            | "omp"
            | "dsh"
            | "antigravity"
            | "workbuddy"
    ) {
        return Err(crate::tr!("err.session.adapter_unsupported", adapter));
    }
    Ok(adapter)
}

// ==================== kimi-code 会话适配 ====================
//
// kimi-code 数据布局（~/.kimi-code/）：
//   session_index.jsonl          # 索引：每行 {sessionId, sessionDir, workDir}
//   sessions/<workDirKey>/<id>/
//     state.json                 # {title, lastPrompt, workDir, archived, createdAt, updatedAt}
//     agents/main/wire.jsonl     # AgentRecord 事件日志
//
// wire.jsonl 的每行是 AgentRecord（顶层 type），与消息还原相关的记录类型：
//   metadata / config.update / turn.prompt / context.append_message /
//   context.append_loop_event / usage.record 等。
// 消息内容从 context.append_message.message 还原：
//   message.role = system|user|assistant|tool
//   message.content = ContentPart[]（text / think / image_url / audio_url / video_url）
//   message.toolCalls = ToolCall[]（assistant 调用工具）
//   message.toolCallId = string（tool 角色消息对应的结果）

/// 读取并解析 kimi-code 的 session_index.jsonl，返回 (sessionId, sessionDir, workDir) 列表。
/// 后出现的删除标记会移除同 sessionId 的条目，与 kimi-code 的 readSessionIndex 语义一致。
fn read_kimi_session_index(
    home_dir: &std::path::Path,
) -> Vec<(String, std::path::PathBuf, String)> {
    let index_path = home_dir.join("session_index.jsonl");
    let Ok(file) = std::fs::File::open(&index_path) else {
        return Vec::new();
    };
    let mut map: std::collections::HashMap<String, (std::path::PathBuf, String)> =
        std::collections::HashMap::new();
    for line in std::io::BufRead::lines(std::io::BufReader::new(file)).flatten() {
        if line.trim().is_empty() {
            continue;
        }
        let Ok(data) = serde_json::from_str::<serde_json::Value>(&line) else {
            continue;
        };
        let Some(session_id) = data.get("sessionId").and_then(|v| v.as_str()) else {
            continue;
        };
        // 删除标记：{ sessionId, deleted: true }
        if data.get("deleted").and_then(|d| d.as_bool()) == Some(true) {
            map.remove(session_id);
            continue;
        }
        let Some(session_dir) = data.get("sessionDir").and_then(|v| v.as_str()) else {
            continue;
        };
        let work_dir = data
            .get("workDir")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        map.insert(
            session_id.to_string(),
            (std::path::PathBuf::from(session_dir), work_dir),
        );
    }
    map.into_iter()
        .map(|(session_id, (session_dir, work_dir))| (session_id, session_dir, work_dir))
        .collect()
}

/// 从 state.json 提取 kimi-code 会话展示信息。
/// 返回 (title, last_prompt, archived, created_at, updated_at, work_dir)
fn read_kimi_state_info(session_dir: &std::path::Path) -> (String, String, bool, f64, f64, String) {
    let state_path = session_dir.join("state.json");
    let mut title = String::new();
    let mut last_prompt = String::new();
    let mut archived = false;
    let mut created_at = 0.0f64;
    let mut updated_at = 0.0f64;
    let mut work_dir = String::new();

    if let Ok(content) = std::fs::read_to_string(&state_path) {
        if let Ok(data) = serde_json::from_str::<serde_json::Value>(&content) {
            title = data
                .get("title")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            last_prompt = data
                .get("lastPrompt")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            archived = data
                .get("archived")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            work_dir = data
                .get("workDir")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            created_at = parse_kimi_time(data.get("createdAt"));
            updated_at = parse_kimi_time(data.get("updatedAt"));
        }
    }
    (
        title,
        last_prompt,
        archived,
        created_at,
        updated_at,
        work_dir,
    )
}

/// kimi-code 时间字段兼容 ISO-8601 字符串和 epoch 秒/毫秒。
fn parse_kimi_time(value: Option<&serde_json::Value>) -> f64 {
    let Some(value) = value else { return 0.0 };
    if let Some(s) = value.as_str() {
        return chrono::DateTime::parse_from_rfc3339(s)
            .ok()
            .map(|dt| dt.timestamp_millis() as f64 / 1000.0)
            .unwrap_or(0.0);
    }
    if let Some(n) = value.as_f64() {
        return if n > 1e12 { n / 1000.0 } else { n };
    }
    0.0
}

/// 取会话目录下最新的 wire.jsonl 修改时间（主 agent 与子 agent 均检查）。
fn kimi_latest_wire_mtime(session_dir: &std::path::Path) -> f64 {
    fn wire_mtime_at(dir: &std::path::Path) -> Option<f64> {
        let meta = std::fs::metadata(dir.join("wire.jsonl")).ok()?;
        let mtime = meta.modified().ok()?;
        Some(
            mtime
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs_f64())
                .unwrap_or(0.0),
        )
    }

    let mut latest = wire_mtime_at(session_dir).unwrap_or(0.0);
    let agents_dir = session_dir.join("agents");
    if let Ok(entries) = std::fs::read_dir(&agents_dir) {
        for entry in entries.flatten() {
            if let Some(secs) = wire_mtime_at(&entry.path()) {
                if secs > latest {
                    latest = secs;
                }
            }
        }
    }
    latest
}

/// 计算 kimi-code 会话目录占用大小（字节）。
fn kimi_session_size(session_dir: &std::path::Path) -> i64 {
    fn directory_size(directory: &std::path::Path) -> i64 {
        let mut total = 0i64;
        if let Ok(entries) = std::fs::read_dir(directory) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_file() {
                    if let Ok(meta) = path.metadata() {
                        total += meta.len() as i64;
                    }
                } else if path.is_dir() {
                    total += directory_size(&path);
                }
            }
        }
        total
    }

    directory_size(session_dir)
}

/// kimi-code 项目列表：按 workDir 分组所有会话。
fn get_kimi_projects(
    home_dir: &std::path::Path,
    page: i64,
    page_size: i64,
) -> Result<PaginatedProjects> {
    let entries = read_kimi_session_index(home_dir);
    // 按 workDir 分组（空 workDir 归到 "unknown"）
    let mut groups: std::collections::HashMap<String, Vec<(String, std::path::PathBuf, String)>> =
        std::collections::HashMap::new();
    for (session_id, session_dir, work_dir) in entries {
        let key = if work_dir.is_empty() {
            "unknown".to_string()
        } else {
            work_dir.clone()
        };
        groups
            .entry(key)
            .or_default()
            .push((session_id, session_dir, work_dir));
    }

    let mut projects: Vec<ProjectInfo> = Vec::new();
    for (work_dir, sessions) in groups {
        let mut session_count = 0i64;
        let mut total_size = 0i64;
        let mut last_modified = 0f64;
        let mut display_name = String::new();
        for (_, session_dir, _) in &sessions {
            let (_, _, archived, created_at, updated_at, _) = read_kimi_state_info(session_dir);
            if archived {
                continue;
            }
            session_count += 1;
            total_size += kimi_session_size(session_dir);
            let wire_mtime = kimi_latest_wire_mtime(session_dir);
            let mtime = updated_at.max(wire_mtime).max(created_at);
            if mtime > last_modified {
                last_modified = mtime;
            }
        }
        if session_count == 0 {
            continue;
        }
        if display_name.is_empty() {
            display_name = std::path::Path::new(&work_dir)
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or(&work_dir)
                .to_string();
        }
        projects.push(ProjectInfo {
            name: work_dir.clone(),
            display_name,
            full_path: work_dir,
            session_count,
            total_size,
            last_modified,
        });
    }

    projects.sort_by(|a, b| {
        b.last_modified
            .partial_cmp(&a.last_modified)
            .unwrap_or(std::cmp::Ordering::Equal)
    });

    let total = projects.len() as i64;
    let start = ((page - 1) * page_size) as usize;
    let items: Vec<_> = projects
        .into_iter()
        .skip(start)
        .take(page_size as usize)
        .collect();

    Ok(PaginatedProjects {
        items,
        total,
        page,
        page_size,
    })
}

fn kimi_first_user_message(session_dir: &std::path::Path) -> String {
    let wire = session_dir.join("agents").join("main").join("wire.jsonl");
    let Ok(content) = std::fs::read_to_string(wire) else {
        return String::new();
    };
    let Ok(messages) = parse_kimi_wire_jsonl(&content) else {
        return String::new();
    };
    messages
        .iter()
        .find(|message| {
            message.role == "user"
                && !message.is_injected()
                && !message.display_content().trim().is_empty()
        })
        .map(|message| message.display_content().chars().take(200).collect())
        .unwrap_or_default()
}

/// kimi-code 项目下的会话列表。
fn get_kimi_sessions(
    home_dir: &std::path::Path,
    project_name: &str,
    page: i64,
    page_size: i64,
) -> Result<PaginatedSessions> {
    let entries = read_kimi_session_index(home_dir);
    let mut sessions: Vec<SessionInfo> = Vec::new();
    for (session_id, session_dir, work_dir) in entries {
        if work_dir != project_name {
            continue;
        }
        let (title, last_prompt, archived, created_at, updated_at, _) =
            read_kimi_state_info(&session_dir);
        if archived {
            continue;
        }
        let size = kimi_session_size(&session_dir);
        let wire_mtime = kimi_latest_wire_mtime(&session_dir);
        let mtime = updated_at.max(wire_mtime).max(created_at);
        let first_message = kimi_first_user_message(&session_dir);
        let first_message = if first_message.is_empty() {
            if !title.is_empty() {
                title
            } else {
                last_prompt
            }
        } else {
            first_message
        };
        sessions.push(SessionInfo {
            session_id,
            size,
            mtime,
            first_message,
            git_branch: String::new(),
            summary: String::new(),
        });
    }

    sessions.sort_by(|a, b| {
        b.mtime
            .partial_cmp(&a.mtime)
            .unwrap_or(std::cmp::Ordering::Equal)
    });

    let total = sessions.len() as i64;
    let start = ((page - 1) * page_size) as usize;
    let items: Vec<_> = sessions
        .into_iter()
        .skip(start)
        .take(page_size as usize)
        .collect();

    Ok(PaginatedSessions {
        items,
        total,
        page,
        page_size,
    })
}

/// 把单个 kosong ContentPart 渲染成展示文本。
fn render_kimi_content_part(part: &serde_json::Value) -> Option<String> {
    let part_type = part.get("type").and_then(|t| t.as_str())?;
    match part_type {
        "text" => part
            .get("text")
            .and_then(|t| t.as_str())
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string()),
        "think" => part
            .get("think")
            .and_then(|t| t.as_str())
            .filter(|s| !s.is_empty())
            .map(|s| crate::tr!("session.thinking", s)),
        "image_url" => Some(crate::tr!("session.image")),
        "audio_url" => Some(crate::tr!("session.audio")),
        "video_url" => Some(crate::tr!("session.video")),
        _ => None,
    }
}

/// 从 context.append_message 记录还原 SessionMessage。
/// assistant 消息合并其 toolCalls；tool 角色消息作为工具结果展示。
fn parse_kimi_append_message(
    record: &serde_json::Value,
    timestamp: Option<i64>,
) -> Option<SessionMessage> {
    let message = record.get("message")?;
    let role = message.get("role").and_then(|r| r.as_str())?;
    let origin_kind = message
        .get("origin")
        .and_then(|origin| origin.get("kind"))
        .and_then(|kind| kind.as_str());
    let mut parts: Vec<String> = Vec::new();

    if let Some(content_arr) = message.get("content").and_then(|c| c.as_array()) {
        for item in content_arr {
            if let Some(text) = render_kimi_content_part(item) {
                parts.push(text);
            }
        }
    }

    // assistant 的工具调用
    if role == "assistant" {
        if let Some(tool_calls) = message.get("toolCalls").and_then(|t| t.as_array()) {
            for call in tool_calls {
                let name = call
                    .get("name")
                    .and_then(|n| n.as_str())
                    .unwrap_or("unknown");
                let arguments = call.get("arguments");
                let args_str = if let Some(args) = arguments {
                    if let Some(s) = args.as_str() {
                        match serde_json::from_str::<serde_json::Value>(s) {
                            Ok(v) => {
                                serde_json::to_string_pretty(&v).unwrap_or_else(|_| s.to_string())
                            }
                            Err(_) => s.to_string(),
                        }
                    } else {
                        serde_json::to_string_pretty(args).unwrap_or_else(|_| "{}".to_string())
                    }
                } else {
                    "{}".to_string()
                };
                parts.push(crate::tr!("session.tool_call", name, args_str));
            }
        }
    }

    // tool 角色消息：工具结果，content 里可能是文本或结构
    if role == "tool" {
        let content_val = message.get("content");
        let result_str = if let Some(s) = content_val.and_then(|c| c.as_str()) {
            s.trim().to_string()
        } else if let Some(arr) = content_val.and_then(|c| c.as_array()) {
            let mut text_parts = Vec::new();
            for item in arr {
                if let Some(text) = render_kimi_content_part(item) {
                    let text = text.trim();
                    if !text.is_empty() {
                        text_parts.push(text.to_string());
                    }
                }
            }
            text_parts.join("\n").trim().to_string()
        } else {
            String::new()
        };
        if !result_str.is_empty() {
            let content = if result_str.contains("<image") {
                crate::tr!("session.tool_result_plain", result_str)
            } else {
                crate::tr!("session.tool_result", result_str)
            };
            parts.push(content);
        }
    }

    if parts.is_empty() {
        return None;
    }
    let display_role = if role == "tool" || role == "system" {
        "user"
    } else {
        role
    };
    let content = parts.join("\n\n");
    let content_start = content.trim_start();
    let injected = role == "system"
        || (role == "user"
            && (matches!(origin_kind, Some(kind) if kind != "user")
                || content_start.starts_with("<system-reminder>")
                || content_start.starts_with("<user_info>")
                || content_start.starts_with("<rules>")));
    let message = SessionMessage {
        role: display_role.to_string(),
        content,
        timestamp,
    };
    Some(if injected {
        message.injected()
    } else {
        message
    })
}

fn kimi_append_text(message: &mut SessionMessage, text: String) {
    if message.content.is_empty() {
        message.content = text;
    } else {
        message.content.push_str("\n\n");
        message.content.push_str(&text);
    }
}

fn kimi_assistant_message(timestamp: Option<i64>) -> SessionMessage {
    SessionMessage {
        role: "assistant".to_string(),
        content: String::new(),
        timestamp,
    }
}

fn flush_kimi_assistant(
    messages: &mut Vec<SessionMessage>,
    assistant: &mut Option<SessionMessage>,
) {
    if let Some(message) = assistant.take() {
        if !message.content.trim().is_empty() {
            messages.push(message);
        }
    }
}

fn kimi_tool_arguments(value: Option<&serde_json::Value>) -> String {
    let Some(value) = value else {
        return "{}".to_string();
    };
    if let Some(text) = value.as_str() {
        return match serde_json::from_str::<serde_json::Value>(text) {
            Ok(parsed) => {
                serde_json::to_string_pretty(&parsed).unwrap_or_else(|_| text.to_string())
            }
            Err(_) => text.to_string(),
        };
    }
    serde_json::to_string_pretty(value).unwrap_or_else(|_| "{}".to_string())
}

fn kimi_tool_result_text(value: &serde_json::Value) -> String {
    if let Some(text) = value.as_str() {
        return text.trim().to_string();
    }
    if let Some(parts) = value.as_array() {
        return parts
            .iter()
            .filter_map(render_kimi_content_part)
            .collect::<Vec<_>>()
            .join("\n")
            .trim()
            .to_string();
    }
    String::new()
}

/// 解析 wire.jsonl 还原 kimi-code 会话消息流。
///
/// 用户消息来自 turn.prompt / context.append_message；assistant 文本和工具调用
/// 由 context.append_loop_event 的 step.begin / content.part / tool.call 还原，
/// 工具结果来自 tool.result。旧版 wire 若直接把消息写进 context.append_message，
/// 仍按原结构兼容。
fn parse_kimi_wire_jsonl(content: &str) -> Result<Vec<SessionMessage>> {
    let mut messages: Vec<SessionMessage> = Vec::new();
    let mut assistant: Option<SessionMessage> = None;

    for line in content.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let Ok(data) = serde_json::from_str::<serde_json::Value>(line) else {
            continue;
        };
        let record_type = data.get("type").and_then(|t| t.as_str()).unwrap_or("");
        // AgentRecord 的时间字段是 time（毫秒）
        let timestamp = data
            .get("time")
            .and_then(|t| t.as_f64())
            .map(|ms| (ms / 1000.0) as i64);

        match record_type {
            "turn.prompt" => {
                flush_kimi_assistant(&mut messages, &mut assistant);
                let input = data.get("input").and_then(|value| value.as_array());
                let mut parts = Vec::new();
                if let Some(input) = input {
                    for part in input {
                        if let Some(text) = render_kimi_content_part(part) {
                            parts.push(text);
                        }
                    }
                }
                if !parts.is_empty() {
                    messages.push(SessionMessage {
                        role: "user".to_string(),
                        content: parts.join("\n\n"),
                        timestamp,
                    });
                }
            }
            "context.append_message" => {
                if let Some(message) = parse_kimi_append_message(&data, timestamp) {
                    flush_kimi_assistant(&mut messages, &mut assistant);
                    messages.push(message);
                }
            }
            "context.append_loop_event" => {
                let Some(event) = data.get("event") else {
                    continue;
                };
                let event_type = event.get("type").and_then(|t| t.as_str()).unwrap_or("");
                match event_type {
                    "step.begin" => {
                        flush_kimi_assistant(&mut messages, &mut assistant);
                        assistant = Some(kimi_assistant_message(timestamp));
                    }
                    "content.part" => {
                        let Some(part) = event.get("part") else {
                            continue;
                        };
                        if part.get("type").and_then(|kind| kind.as_str()) == Some("think") {
                            let thinking = part
                                .get("think")
                                .and_then(|text| text.as_str())
                                .unwrap_or("")
                                .trim();
                            if !thinking.is_empty() {
                                flush_kimi_assistant(&mut messages, &mut assistant);
                                messages.push(SessionMessage {
                                    role: "assistant".to_string(),
                                    content: crate::tr!("session.thinking", thinking),
                                    timestamp,
                                });
                            }
                            continue;
                        }
                        let Some(text) = render_kimi_content_part(part) else {
                            continue;
                        };
                        let current =
                            assistant.get_or_insert_with(|| kimi_assistant_message(timestamp));
                        kimi_append_text(current, text);
                    }
                    "tool.call" => {
                        let name = event
                            .get("name")
                            .and_then(|name| name.as_str())
                            .unwrap_or("unknown");
                        let arguments = kimi_tool_arguments(event.get("args"));
                        let current =
                            assistant.get_or_insert_with(|| kimi_assistant_message(timestamp));
                        kimi_append_text(current, crate::tr!("session.tool_call", name, arguments));
                    }
                    "tool.result" => {
                        flush_kimi_assistant(&mut messages, &mut assistant);
                        let Some(output) =
                            event.get("result").and_then(|result| result.get("output"))
                        else {
                            continue;
                        };
                        let text = kimi_tool_result_text(output);
                        if !text.is_empty() {
                            let content = if text.contains("<image") {
                                crate::tr!("session.tool_result_plain", text)
                            } else {
                                crate::tr!("session.tool_result", text)
                            };
                            messages.push(SessionMessage {
                                role: "user".to_string(),
                                content,
                                timestamp,
                            });
                        }
                    }
                    "step.end" => {
                        flush_kimi_assistant(&mut messages, &mut assistant);
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }
    flush_kimi_assistant(&mut messages, &mut assistant);

    // 部分版本会同时写 turn.prompt 和 context.append_message，避免重复展示同一轮用户输入。
    messages.dedup_by(|later, earlier| {
        earlier.role == "user"
            && later.role == "user"
            && earlier.content == later.content
            && match (earlier.timestamp, later.timestamp) {
                (Some(a), Some(b)) => (a - b).abs() <= 1,
                _ => false,
            }
    });

    Ok(messages)
}

/// 读取 kimi-code 会话消息。
fn get_kimi_messages(
    home_dir: &std::path::Path,
    project_name: &str,
    session_id: &str,
) -> Result<Vec<SessionMessage>> {
    // 通过 session_index 定位 sessionDir，再读 wire.jsonl
    let entries = read_kimi_session_index(home_dir);
    let session_dir = entries
        .into_iter()
        .find(|(id, _, work_dir)| id == session_id && work_dir == project_name)
        .map(|(_, dir, _)| dir)
        .or_else(|| {
            // 索引缺失时回退到按 sessions 目录递归查找同名会话目录
            let sessions_root = home_dir.join("sessions");
            if let Ok(entries) = std::fs::read_dir(&sessions_root) {
                for bucket in entries.flatten() {
                    let candidate = bucket.path().join(session_id);
                    if candidate.is_dir() {
                        return Some(candidate);
                    }
                }
            }
            None
        })
        .ok_or_else(|| crate::tr!("err.session.directory_not_found", session_id))?;

    let wire_path = session_dir.join("agents").join("main").join("wire.jsonl");
    let content = std::fs::read_to_string(&wire_path)
        .map_err(|e| crate::tr!("err.session.wire_read_failed", session_id, e))?;
    parse_kimi_wire_jsonl(&content)
}

// ==================== zcode 会话适配 ====================
//
// zcode 数据布局（~/.zcode/）：
//   v2/tasks-index.sqlite               # 会话索引（tasks 表：task_id, title, workspace_path, ...）
//   cli/rollout/model-io-<task_id>.jsonl # 每个会话的模型请求/响应日志
//
// rollout jsonl 每行是一条 model_io 记录：
//   startedAt / model / request.body.input / response.text / response.toolCalls / error
// input 是累积上下文（OpenAI responses 格式），含 developer 系统指令与 user 输入。
// 还原消息流：按 input 顺序保留 user 消息（含 system-reminder）+ response.text，按内容去重。

fn zcode_db_path(home_dir: &std::path::Path) -> std::path::PathBuf {
    home_dir.join("v2").join("tasks-index.sqlite")
}

fn zcode_rollout_path(home_dir: &std::path::Path, session_id: &str) -> std::path::PathBuf {
    home_dir
        .join("cli")
        .join("rollout")
        .join(format!("model-io-{}.jsonl", session_id))
}

async fn open_zcode_db(home_dir: &std::path::Path) -> Result<SqliteConnection> {
    let path = zcode_db_path(home_dir);
    if !path.is_file() {
        return Err(crate::tr!("err.session.zcode_db_not_found", path.display()));
    }
    let options = SqliteConnectOptions::new()
        .filename(&path)
        .read_only(true)
        .create_if_missing(false);
    SqliteConnection::connect_with(&options)
        .await
        .map_err(|error| crate::tr!("err.session.zcode_db_open_failed", error))
}

/// zcode 项目列表：按 workspace_path 分组 tasks 表。
async fn get_zcode_projects(
    home_dir: std::path::PathBuf,
    page: i64,
    page_size: i64,
) -> Result<PaginatedProjects> {
    let mut connection = open_zcode_db(&home_dir).await?;
    let rows = sqlx::query_as::<_, (String, String, i64, i64)>(
        r#"
        SELECT task_id, workspace_path, created_at, updated_at
        FROM tasks
        WHERE deleted = 0 AND archived = 0 AND workspace_path <> ''
        ORDER BY updated_at DESC
        "#,
    )
    .fetch_all(&mut connection)
    .await
    .map_err(|error| crate::tr!("err.session.zcode_query_tasks_failed", error))?;

    let mut groups: std::collections::HashMap<String, Vec<(String, i64, i64)>> =
        std::collections::HashMap::new();
    for (task_id, workspace_path, created_at, updated_at) in rows {
        groups
            .entry(workspace_path)
            .or_default()
            .push((task_id, created_at, updated_at));
    }

    let mut projects: Vec<ProjectInfo> = Vec::new();
    for (workspace_path, tasks) in &groups {
        let mut session_count = 0i64;
        let mut total_size = 0i64;
        let mut last_modified = 0f64;
        for (task_id, created_at, updated_at) in tasks {
            session_count += 1;
            let rollout = zcode_rollout_path(&home_dir, task_id);
            if let Ok(meta) = std::fs::metadata(&rollout) {
                total_size += meta.len() as i64;
                if let Ok(mtime) = meta.modified() {
                    let secs = mtime
                        .duration_since(std::time::UNIX_EPOCH)
                        .map(|d| d.as_secs_f64())
                        .unwrap_or(0.0);
                    if secs > last_modified {
                        last_modified = secs;
                    }
                }
            }
            let db_mtime = (*updated_at as f64 / 1000.0).max(*created_at as f64 / 1000.0);
            if db_mtime > last_modified {
                last_modified = db_mtime;
            }
        }
        let display_name = std::path::Path::new(workspace_path)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(workspace_path)
            .to_string();
        projects.push(ProjectInfo {
            name: workspace_path.clone(),
            display_name,
            full_path: workspace_path.clone(),
            session_count,
            total_size,
            last_modified,
        });
    }

    projects.sort_by(|a, b| {
        b.last_modified
            .partial_cmp(&a.last_modified)
            .unwrap_or(std::cmp::Ordering::Equal)
    });

    let total = projects.len() as i64;
    let start = ((page - 1) * page_size) as usize;
    let items: Vec<_> = projects
        .into_iter()
        .skip(start)
        .take(page_size as usize)
        .collect();

    Ok(PaginatedProjects {
        items,
        total,
        page,
        page_size,
    })
}

/// zcode 项目下的会话列表。
async fn get_zcode_sessions(
    home_dir: std::path::PathBuf,
    project_name: String,
    page: i64,
    page_size: i64,
) -> Result<PaginatedSessions> {
    let mut connection = open_zcode_db(&home_dir).await?;
    let rows = sqlx::query_as::<_, (String, String, i64, i64)>(
        r#"
        SELECT task_id, title, created_at, updated_at
        FROM tasks
        WHERE workspace_path = ? AND deleted = 0 AND archived = 0
        ORDER BY updated_at DESC
        "#,
    )
    .bind(project_name.as_str())
    .fetch_all(&mut connection)
    .await
    .map_err(|error| crate::tr!("err.session.zcode_query_sessions_failed", error))?;

    let mut sessions: Vec<SessionInfo> = Vec::new();
    for (task_id, title, created_at, updated_at) in rows {
        let mut size = 0i64;
        let mut mtime = 0f64;
        let rollout = zcode_rollout_path(&home_dir, &task_id);
        if let Ok(meta) = std::fs::metadata(&rollout) {
            size = meta.len() as i64;
            if let Ok(mt) = meta.modified() {
                mtime = mt
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_secs_f64())
                    .unwrap_or(0.0);
            }
        }
        let db_mtime = (updated_at as f64 / 1000.0).max(created_at as f64 / 1000.0);
        if db_mtime > mtime {
            mtime = db_mtime;
        }
        let first_message = zcode_first_user_message(&home_dir, &task_id);
        let first_message = if first_message.is_empty() {
            title
        } else {
            first_message
        };
        sessions.push(SessionInfo {
            session_id: task_id,
            size,
            mtime,
            first_message,
            git_branch: String::new(),
            summary: String::new(),
        });
    }

    sessions.sort_by(|a, b| {
        b.mtime
            .partial_cmp(&a.mtime)
            .unwrap_or(std::cmp::Ordering::Equal)
    });

    let total = sessions.len() as i64;
    let start = ((page - 1) * page_size) as usize;
    let items: Vec<_> = sessions
        .into_iter()
        .skip(start)
        .take(page_size as usize)
        .collect();

    Ok(PaginatedSessions {
        items,
        total,
        page,
        page_size,
    })
}

/// 从 rollout 记录的 input 消息提取文本（content 可能是字符串或 input_text 数组）。
fn extract_zcode_input_text(message: &serde_json::Value) -> String {
    let Some(content) = message.get("content") else {
        return String::new();
    };
    if let Some(s) = content.as_str() {
        return s.to_string();
    }
    if let Some(arr) = content.as_array() {
        let mut parts = Vec::new();
        for item in arr {
            let kind = item.get("type").and_then(|t| t.as_str());
            if kind == Some("input_text") || kind == Some("text") {
                if let Some(t) = item.get("text").and_then(|t| t.as_str()) {
                    parts.push(t.to_string());
                }
            }
        }
        return parts.join("\n");
    }
    String::new()
}

fn parse_zcode_time(value: &str) -> Option<i64> {
    chrono::DateTime::parse_from_rfc3339(value)
        .ok()
        .map(|dt| dt.timestamp())
}

/// 解析 rollout jsonl 还原 zcode 会话消息流。
/// 每行是一条 model_io 记录：input 是累积上下文，取最后一条真实 user 输入 + response.text，按内容去重。
fn parse_zcode_rollout(content: &str) -> Result<Vec<SessionMessage>> {
    let mut messages: Vec<SessionMessage> = Vec::new();
    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();

    for line in content.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let Ok(rec) = serde_json::from_str::<serde_json::Value>(line) else {
            continue;
        };
        let timestamp = rec
            .get("startedAt")
            .and_then(|t| t.as_str())
            .and_then(parse_zcode_time);

        // 按 input 顺序保留 user 消息；system-reminder 作为用户消息保留。
        if let Some(input) = rec
            .get("request")
            .and_then(|r| r.get("body"))
            .and_then(|b| b.get("input"))
            .and_then(|i| i.as_array())
        {
            for msg in input {
                let role = msg.get("role").and_then(|r| r.as_str()).unwrap_or("");
                if role != "user" && role != "developer" && role != "system" {
                    continue;
                }
                let text = extract_zcode_input_text(msg);
                if text.is_empty() {
                    continue;
                }
                if seen.insert(text.clone()) {
                    let injected = role != "user" || text.starts_with("<system-reminder>");
                    let message = SessionMessage {
                        role: "user".to_string(),
                        content: text,
                        timestamp,
                    };
                    messages.push(if injected {
                        message.injected()
                    } else {
                        message
                    });
                }
            }
        }

        // response.text + toolCalls
        if let Some(resp) = rec.get("response") {
            if let Some(text) = resp
                .get("text")
                .and_then(|t| t.as_str())
                .filter(|t| !t.is_empty())
            {
                if seen.insert(text.to_string()) {
                    messages.push(SessionMessage {
                        role: "assistant".to_string(),
                        content: text.to_string(),
                        timestamp,
                    });
                }
            }
            if let Some(tool_calls) = resp.get("toolCalls").and_then(|t| t.as_array()) {
                for call in tool_calls {
                    let name = call
                        .get("toolName")
                        .or_else(|| call.get("name"))
                        .and_then(|n| n.as_str())
                        .unwrap_or("unknown");
                    let args = call
                        .get("input")
                        .or_else(|| call.get("args"))
                        .or_else(|| call.get("arguments"));
                    let args_str = match args {
                        Some(value) => {
                            serde_json::to_string_pretty(value).unwrap_or_else(|_| "{}".to_string())
                        }
                        None => "{}".to_string(),
                    };
                    messages.push(SessionMessage {
                        role: "assistant".to_string(),
                        content: crate::tr!("session.tool_call", name, args_str),
                        timestamp,
                    });
                }
            }
        }
    }

    Ok(messages)
}

fn zcode_first_user_message(home_dir: &std::path::Path, session_id: &str) -> String {
    let rollout = zcode_rollout_path(home_dir, session_id);
    let Ok(content) = std::fs::read_to_string(rollout) else {
        return String::new();
    };
    let Ok(messages) = parse_zcode_rollout(&content) else {
        return String::new();
    };
    messages
        .iter()
        .find(|message| {
            message.role == "user"
                && !message.content.trim().is_empty()
                && !message.content.starts_with("<system-reminder>")
        })
        .or_else(|| {
            messages
                .iter()
                .find(|message| message.role == "user" && !message.content.trim().is_empty())
        })
        .map(|message| message.content.chars().take(200).collect())
        .unwrap_or_default()
}

/// 读取 zcode 会话消息。
fn get_zcode_messages(home_dir: &std::path::Path, session_id: &str) -> Result<Vec<SessionMessage>> {
    let rollout = zcode_rollout_path(home_dir, session_id);
    let content = std::fs::read_to_string(&rollout)
        .map_err(|e| crate::tr!("err.session.rollout_read_failed", session_id, e))?;
    parse_zcode_rollout(&content)
}

// ==================== grok 会话适配 ====================
//
// grok 数据布局（~/.grok/）：
//   sessions/<encoded-cwd>/<session-id>/
//     summary.json            # 索引：info(id,cwd)、generated_title、时间戳、消息计数
//     chat_history.jsonl      # ConversationItem 流（权威对话日志，用于还原消息）
//     updates.jsonl           # ACP 会话更新流（chunk 级，不用于还原）
// cwd 编码：短路径 URL 百分号编码；长路径 slug-hash，原始路径存目录下 .cwd 文件
//
// chat_history.jsonl 每行是一个 ConversationItem（serde tag="type"）：
//   {"type":"system","content":"..."}
//   {"type":"user","content":[{"type":"text","text":"..."}],"synthetic_reason":null}
//   {"type":"assistant","content":"...","tool_calls":[{"id":"..","name":"..","arguments":".."}]}
//   {"type":"tool_result","tool_call_id":"..","content":".."}
//   {"type":"reasoning",...} / {"type":"backend_tool_call",...}

/// 百分号解码（grok 短路径 cwd 用 urlencoding::encode，标准百分号编码）。
fn grok_percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(input.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hi = (bytes[i + 1] as char).to_digit(16);
            let lo = (bytes[i + 2] as char).to_digit(16);
            if let (Some(h), Some(l)) = (hi, lo) {
                out.push((h * 16 + l) as u8);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// 解码 grok 的 encoded-cwd 目录名为原始 cwd。
/// 短路径 URL 百分号编码（解码后以 / 或 X: 开头）；长路径 slug-hash，读 .cwd 文件。
fn decode_grok_cwd(encoded_dir: &std::path::Path) -> Option<String> {
    let name = encoded_dir.file_name()?.to_str()?;
    let decoded = grok_percent_decode(name);
    let looks_like_path =
        decoded.starts_with('/') || (cfg!(windows) && decoded.chars().nth(1) == Some(':'));
    if looks_like_path {
        return Some(decoded);
    }
    std::fs::read_to_string(encoded_dir.join(".cwd"))
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .or(Some(decoded))
}

fn grok_sessions_root(base_dir: &std::path::Path) -> std::path::PathBuf {
    base_dir.join("sessions")
}

/// 读取 grok summary.json，返回 (title, cwd, git_branch)。
fn read_grok_summary(session_dir: &std::path::Path) -> (String, Option<String>, String) {
    let Ok(content) = std::fs::read_to_string(session_dir.join("summary.json")) else {
        return (String::new(), None, String::new());
    };
    let Ok(v) = serde_json::from_str::<serde_json::Value>(&content) else {
        return (String::new(), None, String::new());
    };
    let title = v
        .get("generated_title")
        .and_then(|t| t.as_str())
        .filter(|s| !s.is_empty())
        .or_else(|| v.get("session_summary").and_then(|t| t.as_str()))
        .unwrap_or("")
        .to_string();
    let cwd = v
        .get("info")
        .and_then(|i| i.get("cwd"))
        .and_then(|c| c.as_str())
        .map(String::from);
    let branch = v
        .get("head_branch")
        .and_then(|b| b.as_str())
        .unwrap_or("")
        .to_string();
    (title, cwd, branch)
}

/// 从消息 content 字段提取文本。
/// 支持两种形态：字符串（assistant / 老格式 ChatRequestMessage）或
/// ContentPart 数组（ConversationItem user）。兼容 image 与 image_url 两种图片块。
fn grok_extract_text(content: Option<&serde_json::Value>) -> Option<String> {
    let value = content?;
    if let Some(s) = value.as_str() {
        return (!s.is_empty()).then(|| s.to_string());
    }
    if let Some(arr) = value.as_array() {
        let mut parts = Vec::new();
        for item in arr {
            match item.get("type").and_then(|t| t.as_str()) {
                Some("text") => {
                    if let Some(t) = item
                        .get("text")
                        .and_then(|t| t.as_str())
                        .filter(|s| !s.is_empty())
                    {
                        parts.push(t.to_string());
                    }
                }
                Some("image") | Some("image_url") => {
                    let url = item.get("url").and_then(|url| url.as_str()).or_else(|| {
                        item.get("image_url").and_then(|image| {
                            image
                                .get("url")
                                .and_then(|url| url.as_str())
                                .or_else(|| image.as_str())
                        })
                    });
                    if let Some(url) = url {
                        parts.push(image_markdown_url(url));
                    } else if let Some(data) = item.get("data").and_then(|data| data.as_str()) {
                        let mime = item
                            .get("mime")
                            .or_else(|| item.get("mediaType"))
                            .and_then(|mime| mime.as_str())
                            .unwrap_or("image/png");
                        parts.push(image_markdown_data_url(mime, data));
                    } else {
                        parts.push(crate::tr!("session.image"));
                    }
                }
                _ => {}
            }
        }
        return (!parts.is_empty()).then(|| parts.join("\n"));
    }
    None
}

/// 从单个 tool_call 提取 (name, arguments)，兼容两种结构：
/// - ConversationItem 扁平：{id, name, arguments}
/// - ChatRequestMessage 嵌套：{id, type:"function", function:{name, arguments}}
fn grok_extract_tool_call(call: &serde_json::Value) -> Option<(String, String)> {
    if let Some(name) = call.get("name").and_then(|n| n.as_str()) {
        let args = call
            .get("arguments")
            .and_then(|a| a.as_str())
            .unwrap_or("{}");
        return Some((name.to_string(), args.to_string()));
    }
    let func = call.get("function")?;
    let name = func.get("name").and_then(|n| n.as_str())?;
    let args = func
        .get("arguments")
        .and_then(|a| a.as_str())
        .unwrap_or("{}");
    Some((name.to_string(), args.to_string()))
}

fn grok_is_injected_user_text(text: &str) -> bool {
    let text = text.trim_start();
    text.starts_with("<user_info>") || text.starts_with("<rules>")
}

fn grok_clean_user_text(text: &str) -> String {
    let text = text.trim();
    let text = text.strip_prefix("<user_query>").unwrap_or(text);
    let text = text.strip_suffix("</user_query>").unwrap_or(text);
    text.trim().to_string()
}

/// 从 chat_history.jsonl 提取第一条真实用户输入作为标题回退。
fn grok_first_user_message(session_dir: &std::path::Path) -> String {
    use std::io::{BufRead, BufReader};
    let Ok(file) = std::fs::File::open(session_dir.join("chat_history.jsonl")) else {
        return String::new();
    };
    let mut fallback: Option<String> = None;
    for line in BufReader::new(file).lines().flatten() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let Ok(v) = serde_json::from_str::<serde_json::Value>(line) else {
            continue;
        };
        if v.get("type").and_then(|t| t.as_str()) != Some("user") {
            continue;
        }
        if let Some(text) = grok_extract_text(v.get("content")) {
            if !text.is_empty() {
                let injected =
                    v.get("synthetic_reason").is_some() || grok_is_injected_user_text(&text);
                let text = if injected {
                    text
                } else {
                    grok_clean_user_text(&text)
                };
                if !injected {
                    return text;
                }
                fallback.get_or_insert(text);
            }
        }
    }
    fallback.unwrap_or_default()
}

/// 解析 grok chat_history.jsonl 还原会话消息流。
/// 兼容两种格式（与 grok read_chat_history_sync 一致）：
///   - chat_format_version >= 1：ConversationItem，判别字段 `type`
///     {type:"user",content:[{type:"text",text}],synthetic_reason?}
///     {type:"assistant",content:"...",tool_calls:[{id,name,arguments}]}
///     {type:"tool_result",tool_call_id,content}
///   - chat_format_version 0（旧 grok）：ChatRequestMessage，判别字段 `role`
///     {role:"user",content:"..." 或 [{type:"text",text}]}
///     {role:"assistant",content:"...",tool_calls:[{id,type:"function",function:{name,arguments}}]}
///     {role:"tool",content:"...",tool_call_id}
fn parse_grok_chat_history(content: &str) -> Result<Vec<SessionMessage>> {
    let mut messages = Vec::new();
    for line in content.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let Ok(v) = serde_json::from_str::<serde_json::Value>(line) else {
            continue;
        };
        // 判别：v1 用 type，v0 用 role
        let item_type = v.get("type").and_then(|t| t.as_str());
        let item_role = v.get("role").and_then(|r| r.as_str());
        let role = match (item_type, item_role) {
            (Some("user"), _) | (None, Some("user")) => Some("user"),
            (Some("assistant"), _) | (None, Some("assistant")) => Some("assistant"),
            (Some("tool_result"), _) | (None, Some("tool")) => Some("tool_result"),
            (Some("system"), _) | (None, Some("system")) => Some("system"),
            (Some("reasoning"), _) | (None, Some("reasoning")) => Some("reasoning"),
            // backend_tool_call 等不展示
            _ => continue,
        };
        match role {
            Some("reasoning") => {
                let mut parts = Vec::new();
                if let Some(summary) = v.get("summary").and_then(|value| value.as_array()) {
                    for item in summary {
                        if let Some(text) = item
                            .get("text")
                            .and_then(|text| text.as_str())
                            .filter(|text| !text.trim().is_empty())
                        {
                            parts.push(text.to_string());
                        }
                    }
                }
                if parts.is_empty() {
                    if let Some(text) = grok_extract_text(v.get("content")) {
                        if !text.trim().is_empty() {
                            parts.push(text);
                        }
                    }
                }
                if !parts.is_empty() {
                    messages.push(SessionMessage {
                        role: "assistant".to_string(),
                        content: crate::tr!("session.thinking", parts.join("\n")),
                        timestamp: None,
                    });
                }
            }
            Some("system") => {
                let Some(text) = grok_extract_text(v.get("content")) else {
                    continue;
                };
                if !text.is_empty() {
                    messages.push(
                        SessionMessage {
                            role: "user".to_string(),
                            content: text,
                            timestamp: None,
                        }
                        .injected(),
                    );
                }
            }
            Some("user") => {
                // synthetic_reason 标记运行时注入，也保留在消息流里；标题另行优先真实输入。
                let Some(text) = grok_extract_text(v.get("content")) else {
                    continue;
                };
                if text.is_empty() {
                    continue;
                }
                let injected =
                    v.get("synthetic_reason").is_some() || grok_is_injected_user_text(&text);
                let content = if injected {
                    text
                } else {
                    grok_clean_user_text(&text)
                };
                let message = SessionMessage {
                    role: "user".to_string(),
                    content,
                    timestamp: None,
                };
                messages.push(if injected {
                    message.injected()
                } else {
                    message
                });
            }
            Some("assistant") => {
                let mut parts = Vec::new();
                if let Some(text) = grok_extract_text(v.get("content")) {
                    if !text.is_empty() {
                        parts.push(text);
                    }
                }
                if let Some(tool_calls) = v.get("tool_calls").and_then(|t| t.as_array()) {
                    for call in tool_calls {
                        let Some((name, args_str)) = grok_extract_tool_call(call) else {
                            continue;
                        };
                        let pretty = serde_json::from_str::<serde_json::Value>(&args_str)
                            .ok()
                            .and_then(|p| serde_json::to_string_pretty(&p).ok())
                            .unwrap_or_else(|| args_str.clone());
                        parts.push(crate::tr!("session.tool_call", name, pretty));
                    }
                }
                if parts.is_empty() {
                    continue;
                }
                messages.push(SessionMessage {
                    role: "assistant".to_string(),
                    content: parts.join("\n\n"),
                    timestamp: None,
                });
            }
            Some("tool_result") => {
                // v1 tool_result.content 是字符串；v0 tool.content 可能是字符串或块数组
                let text = v
                    .get("content")
                    .and_then(|c| c.as_str())
                    .map(|s| s.trim().to_string())
                    .or_else(|| grok_extract_text(v.get("content")))
                    .unwrap_or_default();
                let mut parts = Vec::new();
                if !text.is_empty() {
                    parts.push(crate::tr!("session.tool_result", text));
                }
                if let Some(images) = v.get("images").and_then(|images| images.as_array()) {
                    for image in images {
                        if let Some(url) = image.get("url").and_then(|url| url.as_str()) {
                            parts.push(image_markdown_url(url));
                        } else if let Some(data) = image.get("data").and_then(|data| data.as_str())
                        {
                            let mime = image
                                .get("mime")
                                .or_else(|| image.get("mediaType"))
                                .and_then(|mime| mime.as_str())
                                .unwrap_or("image/png");
                            parts.push(image_markdown_data_url(mime, data));
                        }
                    }
                }
                if parts.is_empty() {
                    continue;
                }
                messages.push(SessionMessage {
                    role: "user".to_string(),
                    content: parts.join("\n\n"),
                    timestamp: None,
                });
            }
            _ => {}
        }
    }
    Ok(messages)
}

fn get_grok_projects(
    base_dir: &std::path::Path,
    page: i64,
    page_size: i64,
) -> Result<PaginatedProjects> {
    let sessions_root = grok_sessions_root(base_dir);
    let mut projects = Vec::new();
    if let Ok(entries) = std::fs::read_dir(&sessions_root) {
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }
            let name = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("")
                .to_string();
            if name.is_empty() || name.starts_with('.') {
                continue;
            }
            let mut session_count = 0i64;
            let mut total_size = 0i64;
            let mut last_modified = 0f64;
            if let Ok(sessions) = std::fs::read_dir(&path) {
                for session in sessions.flatten() {
                    let sp = session.path();
                    if !sp.is_dir() {
                        continue;
                    }
                    let summary_path = sp.join("summary.json");
                    if !summary_path.exists() {
                        continue;
                    }
                    session_count += 1;
                    if let Ok(meta) = summary_path.metadata() {
                        total_size += meta.len() as i64;
                        if let Ok(mt) = meta.modified() {
                            let secs = mt
                                .duration_since(std::time::UNIX_EPOCH)
                                .map(|d| d.as_secs_f64())
                                .unwrap_or(0.0);
                            if secs > last_modified {
                                last_modified = secs;
                            }
                        }
                    }
                }
            }
            if session_count == 0 {
                continue;
            }
            let cwd = decode_grok_cwd(&path);
            let full_path = cwd.clone().unwrap_or_else(|| name.clone());
            let display_name = cwd
                .as_deref()
                .and_then(|c| std::path::Path::new(c).file_name())
                .and_then(|n| n.to_str())
                .map(String::from)
                .unwrap_or_else(|| name.clone());
            projects.push(ProjectInfo {
                name,
                display_name,
                full_path,
                session_count,
                total_size,
                last_modified,
            });
        }
    }
    projects.sort_by(|a, b| {
        b.last_modified
            .partial_cmp(&a.last_modified)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let total = projects.len() as i64;
    let start = ((page - 1) * page_size) as usize;
    let items: Vec<_> = projects
        .into_iter()
        .skip(start)
        .take(page_size as usize)
        .collect();
    Ok(PaginatedProjects {
        items,
        total,
        page,
        page_size,
    })
}

fn get_grok_sessions(
    base_dir: &std::path::Path,
    project_name: &str,
    page: i64,
    page_size: i64,
) -> Result<PaginatedSessions> {
    let project_dir = grok_sessions_root(base_dir).join(project_name);
    let mut sessions = Vec::new();
    if project_dir.exists() {
        if let Ok(entries) = std::fs::read_dir(&project_dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if !path.is_dir() {
                    continue;
                }
                let summary_path = path.join("summary.json");
                if !summary_path.exists() {
                    continue;
                }
                let session_id = path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("")
                    .to_string();
                if session_id.is_empty() {
                    continue;
                }
                let mut size = 0i64;
                let mut mtime = 0f64;
                for fname in ["summary.json", "updates.jsonl", "chat_history.jsonl"] {
                    let f = path.join(fname);
                    if let Ok(meta) = f.metadata() {
                        size += meta.len() as i64;
                        if let Ok(mt) = meta.modified() {
                            let secs = mt
                                .duration_since(std::time::UNIX_EPOCH)
                                .map(|d| d.as_secs_f64())
                                .unwrap_or(0.0);
                            if secs > mtime {
                                mtime = secs;
                            }
                        }
                    }
                }
                let (title, _cwd, git_branch) = read_grok_summary(&path);
                let first_message = grok_first_user_message(&path);
                let summary = if !title.is_empty() {
                    title
                } else {
                    first_message.clone()
                };
                sessions.push(SessionInfo {
                    session_id,
                    size,
                    mtime,
                    first_message: first_message.chars().take(200).collect(),
                    git_branch,
                    summary: summary.chars().take(200).collect(),
                });
            }
        }
    }
    sessions.sort_by(|a, b| {
        b.mtime
            .partial_cmp(&a.mtime)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let total = sessions.len() as i64;
    let start = ((page - 1) * page_size) as usize;
    let items: Vec<_> = sessions
        .into_iter()
        .skip(start)
        .take(page_size as usize)
        .collect();
    Ok(PaginatedSessions {
        items,
        total,
        page,
        page_size,
    })
}

fn get_grok_messages(
    base_dir: &std::path::Path,
    project_name: &str,
    session_id: &str,
) -> Result<Vec<SessionMessage>> {
    let session_dir = grok_sessions_root(base_dir)
        .join(project_name)
        .join(session_id);
    if !session_dir.exists() {
        return Err(crate::tr!("err.session.directory_not_found", session_id));
    }
    let chat_path = session_dir.join("chat_history.jsonl");
    let content = std::fs::read_to_string(&chat_path)
        .map_err(|e| crate::tr!("err.session.chat_history_read_failed", session_id, e))?;
    parse_grok_chat_history(&content)
}

// ==================== Pi / OMP (pi_family) 会话适配 ====================
//
// 布局：
//   Pi:  <config_dir>/sessions/<encoded-cwd>/<timestamp>_<uuid>.jsonl
//        (若仍使用旧 config_dir，则回退 <config_dir>/agent/sessions/...)
//   OMP: <config_dir>/agent/sessions/<encoded-cwd>/<timestamp>_<uuid>.jsonl
//        以及 <config_dir>/profiles/<profile>/agent/sessions/...
//
// 会话文件首行 header:
//   {"type":"session","version":3,"id":"...","timestamp":"...","cwd":"..."}
// 消息条目:
//   {"type":"message","id":"...","parentId":"...","timestamp":"...","message":{role,content,...}}
// 名称条目:
//   {"type":"session_info","name":"..."}
//
// 树结构：按 leaf 回溯 parentId 取活跃分支；leaf 取文件中最后出现的带 id 的条目。

fn pi_family_sessions_root(base_dir: &std::path::Path) -> std::path::PathBuf {
    let direct_sessions = base_dir.join("sessions");
    if direct_sessions.is_dir() || !base_dir.join("agent").exists() {
        direct_sessions
    } else {
        base_dir.join("agent").join("sessions")
    }
}

fn pi_family_sessions_roots(base_dir: &std::path::Path, adapter: &str) -> Vec<std::path::PathBuf> {
    if adapter != "omp" {
        return vec![pi_family_sessions_root(base_dir)];
    }

    let mut roots = Vec::new();
    let default_root = base_dir.join("agent").join("sessions");
    if default_root.is_dir() {
        roots.push(default_root);
    }

    let profiles_dir = base_dir.join("profiles");
    if let Ok(entries) = std::fs::read_dir(&profiles_dir) {
        let mut profile_roots: Vec<(String, std::path::PathBuf)> = entries
            .flatten()
            .filter_map(|entry| {
                let path = entry.path();
                if !path.is_dir() {
                    return None;
                }
                let name = path.file_name()?.to_str()?.to_string();
                let sessions_dir = path.join("agent").join("sessions");
                sessions_dir.is_dir().then_some((name, sessions_dir))
            })
            .collect();
        profile_roots.sort_by(|left, right| left.0.cmp(&right.0));
        roots.extend(profile_roots.into_iter().map(|(_, path)| path));
    }

    roots
}

fn pi_family_file_mtime(path: &std::path::Path) -> f64 {
    path.metadata()
        .ok()
        .and_then(|meta| meta.modified().ok())
        .and_then(|mtime| mtime.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|duration| duration.as_secs_f64())
        .unwrap_or(0.0)
}

fn pi_family_extract_text(content: &serde_json::Value) -> Option<String> {
    if let Some(text) = content.as_str() {
        return (!text.is_empty()).then(|| text.to_string());
    }
    let arr = content.as_array()?;
    let mut parts = Vec::new();
    for item in arr {
        match item.get("type").and_then(|value| value.as_str()) {
            Some("text") => {
                if let Some(text) = item
                    .get("text")
                    .and_then(|value| value.as_str())
                    .filter(|text| !text.is_empty())
                {
                    parts.push(text.to_string());
                }
            }
            Some("image") | Some("image_url") => parts.push(crate::tr!("session.image")),
            Some("thinking") => {
                if let Some(thinking) = item
                    .get("thinking")
                    .and_then(|value| value.as_str())
                    .filter(|text| !text.is_empty())
                {
                    parts.push(crate::tr!("session.thinking", thinking));
                }
            }
            Some("toolCall") | Some("tool_use") => {
                let name = item
                    .get("name")
                    .and_then(|value| value.as_str())
                    .unwrap_or("tool");
                let args = item
                    .get("arguments")
                    .cloned()
                    .or_else(|| item.get("input").cloned())
                    .unwrap_or_else(|| serde_json::json!({}));
                let pretty =
                    serde_json::to_string_pretty(&args).unwrap_or_else(|_| args.to_string());
                parts.push(crate::tr!("session.tool_call", name, pretty));
            }
            _ => {}
        }
    }
    (!parts.is_empty()).then(|| parts.join("\n\n"))
}

fn pi_family_format_message(
    message: &serde_json::Value,
) -> Option<(String, String, Option<i64>, bool)> {
    let role = message.get("role").and_then(|value| value.as_str())?;
    let timestamp = message
        .get("timestamp")
        .and_then(|value| value.as_i64())
        .or_else(|| {
            message
                .get("timestamp")
                .and_then(|value| value.as_f64())
                .map(|value| value as i64)
        });
    match role {
        "user" => {
            let text = pi_family_extract_text(message.get("content")?)?;
            Some(("user".to_string(), text, timestamp, false))
        }
        "assistant" => {
            let text = message
                .get("content")
                .and_then(pi_family_extract_text)
                .unwrap_or_default();
            if text.is_empty() {
                return None;
            }
            Some(("assistant".to_string(), text, timestamp, false))
        }
        "toolResult" | "tool_result" | "tool" => {
            let text = message
                .get("content")
                .and_then(pi_family_extract_text)
                .unwrap_or_default();
            if text.is_empty() {
                return None;
            }
            let tool_name = message
                .get("toolName")
                .or_else(|| message.get("name"))
                .and_then(|value| value.as_str())
                .unwrap_or("tool");
            Some((
                "user".to_string(),
                crate::tr!("session.tool_result_named", tool_name, text),
                timestamp,
                false,
            ))
        }
        "bashExecution" => {
            let command = message
                .get("command")
                .and_then(|value| value.as_str())
                .unwrap_or("");
            let output = message
                .get("output")
                .and_then(|value| value.as_str())
                .unwrap_or("");
            if command.is_empty() && output.is_empty() {
                return None;
            }
            Some((
                "user".to_string(),
                format!("**[Bash]**\n```\n{}\n```\n{}", command, output),
                timestamp,
                false,
            ))
        }
        "system" | "developer" => {
            let text = message
                .get("content")
                .and_then(pi_family_extract_text)
                .unwrap_or_default();
            if text.is_empty() {
                return None;
            }
            Some(("user".to_string(), text, timestamp, true))
        }
        _ => None,
    }
}

fn pi_family_decode_project_name(name: &str) -> String {
    if name.starts_with("--") && name.ends_with("--") && name.len() > 4 {
        let inner = &name[2..name.len() - 2];
        if cfg!(windows) && inner.len() >= 2 && inner.as_bytes()[1] == b'-' {
            let drive = inner.chars().next().unwrap_or('C');
            let rest = inner[2..].replace('-', "\\");
            return format!("{}:\\{}", drive, rest);
        }
        return format!("/{}", inner.replace('-', "/"));
    }
    if let Some(rest) = name.strip_prefix("-tmp-") {
        return format!("$TMP/{}", rest.replace('-', "/"));
    }
    if let Some(rest) = name.strip_prefix("-tmp") {
        if rest.is_empty() {
            return "$TMP".to_string();
        }
        if let Some(rest) = rest.strip_prefix('-') {
            return format!("$TMP/{}", rest.replace('-', "/"));
        }
    }
    if let Some(rest) = name.strip_prefix('-') {
        if rest.is_empty() {
            return "~".to_string();
        }
        return format!("~/{}", rest.replace('-', "/"));
    }
    name.to_string()
}

fn pi_family_read_session_header(
    path: &std::path::Path,
) -> Option<(String, String, String, String, i64)> {
    use std::io::{BufRead, BufReader};
    let file = std::fs::File::open(path).ok()?;
    let mut reader = BufReader::new(file);
    let mut line = String::new();
    let mut session_id = String::new();
    let mut cwd = String::new();
    let mut name = String::new();
    let mut first_message = String::new();
    let mut message_count = 0i64;
    let mut saw_header = false;
    loop {
        line.clear();
        let bytes = reader.read_line(&mut line).ok()?;
        if bytes == 0 {
            break;
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Ok(value) = serde_json::from_str::<serde_json::Value>(trimmed) else {
            continue;
        };
        match value.get("type").and_then(|item| item.as_str()) {
            Some("session") if !saw_header => {
                saw_header = true;
                session_id = value
                    .get("id")
                    .and_then(|item| item.as_str())
                    .unwrap_or("")
                    .to_string();
                cwd = value
                    .get("cwd")
                    .and_then(|item| item.as_str())
                    .unwrap_or("")
                    .to_string();
            }
            Some("session_info") => {
                if let Some(session_name) = value
                    .get("name")
                    .and_then(|item| item.as_str())
                    .map(str::trim)
                    .filter(|item| !item.is_empty())
                {
                    name = session_name.to_string();
                }
            }
            Some("message") => {
                message_count += 1;
                if first_message.is_empty() {
                    if let Some(message) = value.get("message") {
                        if message.get("role").and_then(|item| item.as_str()) == Some("user") {
                            if let Some(text) = message
                                .get("content")
                                .and_then(pi_family_extract_text)
                                .filter(|text| !text.is_empty())
                            {
                                first_message = text;
                            }
                        }
                    }
                }
            }
            _ => {}
        }
        if saw_header && message_count > 0 && !first_message.is_empty() && !name.is_empty() {
            // keep scanning for latest name, but first_message is enough for listing
        }
    }
    if !saw_header {
        return None;
    }
    if session_id.is_empty() {
        session_id = path
            .file_stem()
            .and_then(|item| item.to_str())
            .unwrap_or("")
            .to_string();
    }
    Some((session_id, cwd, name, first_message, message_count))
}

fn get_pi_family_projects(
    base_dir: &std::path::Path,
    adapter: &str,
    page: i64,
    page_size: i64,
) -> Result<PaginatedProjects> {
    use std::collections::HashMap;
    let mut by_name: HashMap<String, (ProjectInfo, bool)> = HashMap::new();
    for sessions_root in pi_family_sessions_roots(base_dir, adapter) {
        let Ok(entries) = std::fs::read_dir(&sessions_root) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }
            let name = path
                .file_name()
                .and_then(|item| item.to_str())
                .unwrap_or("")
                .to_string();
            if name.is_empty() || name.starts_with('.') {
                continue;
            }
            let mut session_count = 0i64;
            let mut total_size = 0i64;
            let mut last_modified = 0f64;
            let mut cwd_hint = String::new();
            if let Ok(sessions) = std::fs::read_dir(&path) {
                for session in sessions.flatten() {
                    let session_path = session.path();
                    if !session_path.is_file() {
                        continue;
                    }
                    if session_path.extension().and_then(|item| item.to_str()) != Some("jsonl") {
                        continue;
                    }
                    session_count += 1;
                    if let Ok(meta) = session_path.metadata() {
                        total_size += meta.len() as i64;
                        let mtime = pi_family_file_mtime(&session_path);
                        if mtime > last_modified {
                            last_modified = mtime;
                        }
                    }
                    if cwd_hint.is_empty() {
                        if let Some((_, cwd, _, _, _)) =
                            pi_family_read_session_header(&session_path)
                        {
                            if !cwd.is_empty() {
                                cwd_hint = cwd;
                            }
                        }
                    }
                }
            }
            if session_count == 0 {
                continue;
            }
            let has_real_cwd = !cwd_hint.is_empty();
            let full_path = if has_real_cwd {
                cwd_hint
            } else {
                pi_family_decode_project_name(&name)
            };
            let display_name = std::path::Path::new(&full_path)
                .file_name()
                .and_then(|item| item.to_str())
                .map(String::from)
                .filter(|item| !item.is_empty())
                .unwrap_or_else(|| name.clone());

            match by_name.get_mut(&name) {
                Some((existing, existing_has_real_cwd)) => {
                    existing.session_count += session_count;
                    existing.total_size += total_size;
                    if last_modified > existing.last_modified {
                        existing.last_modified = last_modified;
                    }
                    if !*existing_has_real_cwd && has_real_cwd {
                        existing.full_path = full_path;
                        existing.display_name = display_name;
                        *existing_has_real_cwd = true;
                    }
                }
                None => {
                    by_name.insert(
                        name.clone(),
                        (
                            ProjectInfo {
                                name,
                                display_name,
                                full_path,
                                session_count,
                                total_size,
                                last_modified,
                            },
                            has_real_cwd,
                        ),
                    );
                }
            }
        }
    }
    let mut projects: Vec<ProjectInfo> = by_name.into_values().map(|(info, _)| info).collect();
    projects.sort_by(|a, b| {
        b.last_modified
            .partial_cmp(&a.last_modified)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.name.cmp(&b.name))
    });
    let total = projects.len() as i64;
    let start = ((page - 1) * page_size) as usize;
    let items: Vec<_> = projects
        .into_iter()
        .skip(start)
        .take(page_size as usize)
        .collect();
    Ok(PaginatedProjects {
        items,
        total,
        page,
        page_size,
    })
}

fn get_pi_family_sessions(
    base_dir: &std::path::Path,
    adapter: &str,
    project_name: &str,
    page: i64,
    page_size: i64,
) -> Result<PaginatedSessions> {
    let mut sessions = Vec::new();
    let mut seen_ids = std::collections::HashSet::new();
    for sessions_root in pi_family_sessions_roots(base_dir, adapter) {
        let project_dir = sessions_root.join(project_name);
        if !project_dir.exists() {
            continue;
        }
        let Ok(entries) = std::fs::read_dir(&project_dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            if path.extension().and_then(|item| item.to_str()) != Some("jsonl") {
                continue;
            }
            let file_stem = path
                .file_stem()
                .and_then(|item| item.to_str())
                .unwrap_or("")
                .to_string();
            if file_stem.is_empty() {
                continue;
            }
            let Some((_session_id, _cwd, name, first_message, _count)) =
                pi_family_read_session_header(&path)
            else {
                continue;
            };
            // Prefer filename stem for stable file lookup; header id may be uuid only.
            if !seen_ids.insert(file_stem.clone()) {
                continue;
            }
            let size = path.metadata().map(|meta| meta.len() as i64).unwrap_or(0);
            let mtime = pi_family_file_mtime(&path);
            let summary = if !name.is_empty() {
                name
            } else {
                first_message.clone()
            };
            sessions.push(SessionInfo {
                session_id: file_stem,
                size,
                mtime,
                first_message: first_message.chars().take(200).collect(),
                git_branch: String::new(),
                summary: summary.chars().take(200).collect(),
            });
        }
    }
    sessions.sort_by(|a, b| {
        b.mtime
            .partial_cmp(&a.mtime)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.session_id.cmp(&b.session_id))
    });
    let total = sessions.len() as i64;
    let start = ((page - 1) * page_size) as usize;
    let items: Vec<_> = sessions
        .into_iter()
        .skip(start)
        .take(page_size as usize)
        .collect();
    Ok(PaginatedSessions {
        items,
        total,
        page,
        page_size,
    })
}

fn pi_family_resolve_session_file(
    base_dir: &std::path::Path,
    adapter: &str,
    project_name: &str,
    session_id: &str,
) -> Option<std::path::PathBuf> {
    for sessions_root in pi_family_sessions_roots(base_dir, adapter) {
        let project_dir = sessions_root.join(project_name);
        if !project_dir.exists() {
            continue;
        }
        let direct = project_dir.join(format!("{}.jsonl", session_id));
        if direct.exists() {
            return Some(direct);
        }
        // Allow matching by header uuid when UI only has uuid, or by stem prefix/suffix.
        if let Ok(entries) = std::fs::read_dir(&project_dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.extension().and_then(|item| item.to_str()) != Some("jsonl") {
                    continue;
                }
                let stem = path
                    .file_stem()
                    .and_then(|item| item.to_str())
                    .unwrap_or("");
                if stem == session_id || stem.ends_with(&format!("_{}", session_id)) {
                    return Some(path);
                }
                if let Some((header_id, _, _, _, _)) = pi_family_read_session_header(&path) {
                    if header_id == session_id {
                        return Some(path);
                    }
                }
            }
        }
    }
    None
}

fn parse_pi_family_session_messages(content: &str) -> Result<Vec<SessionMessage>> {
    use std::collections::HashMap;
    let mut entries: HashMap<String, serde_json::Value> = HashMap::new();
    let mut order: Vec<String> = Vec::new();
    let mut parents: HashMap<String, Option<String>> = HashMap::new();
    let mut last_id: Option<String> = None;

    for line in content.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let Ok(value) = serde_json::from_str::<serde_json::Value>(line) else {
            continue;
        };
        let Some(entry_type) = value.get("type").and_then(|item| item.as_str()) else {
            continue;
        };
        let Some(id) = value.get("id").and_then(|item| item.as_str()) else {
            continue;
        };
        let parent_id = value
            .get("parentId")
            .and_then(|item| item.as_str())
            .map(String::from);
        parents.insert(id.to_string(), parent_id);
        last_id = Some(id.to_string());
        if entry_type == "message" {
            if let Some(message) = value.get("message").cloned() {
                entries.insert(id.to_string(), message);
                order.push(id.to_string());
            }
        }
    }

    // Reconstruct active branch from last leaf.
    let mut active: std::collections::HashSet<String> = std::collections::HashSet::new();
    if let Some(mut current) = last_id {
        loop {
            active.insert(current.clone());
            match parents.get(&current).cloned().flatten() {
                Some(parent) => current = parent,
                None => break,
            }
        }
    } else {
        for id in &order {
            active.insert(id.clone());
        }
    }

    let mut messages = Vec::new();
    for id in order {
        if !active.contains(&id) {
            continue;
        }
        let Some(message) = entries.get(&id) else {
            continue;
        };
        if let Some((role, content, timestamp, injected)) = pi_family_format_message(message) {
            let message = SessionMessage {
                role,
                content,
                timestamp,
            };
            messages.push(if injected {
                message.injected()
            } else {
                message
            });
        }
    }
    Ok(messages)
}

fn get_pi_family_messages(
    base_dir: &std::path::Path,
    adapter: &str,
    project_name: &str,
    session_id: &str,
) -> Result<Vec<SessionMessage>> {
    let path = pi_family_resolve_session_file(base_dir, adapter, project_name, session_id)
        .ok_or_else(|| crate::tr!("err.session.file_not_found", session_id))?;
    let content = std::fs::read_to_string(&path)
        .map_err(|error| crate::tr!("err.session.read_failed", path.display(), error))?;
    parse_pi_family_session_messages(&content)
}

fn delete_pi_family_session(
    base_dir: &std::path::Path,
    adapter: &str,
    project_name: &str,
    session_id: &str,
) -> Result<()> {
    let path = pi_family_resolve_session_file(base_dir, adapter, project_name, session_id)
        .ok_or_else(|| crate::tr!("err.session.file_not_found", session_id))?;
    std::fs::remove_file(&path).map_err(|error| crate::tr!("err.session.delete_failed", error))?;
    Ok(())
}

fn delete_pi_family_project(
    base_dir: &std::path::Path,
    adapter: &str,
    project_name: &str,
) -> Result<()> {
    for sessions_root in pi_family_sessions_roots(base_dir, adapter) {
        let project_dir = sessions_root.join(project_name);
        if project_dir.exists() {
            std::fs::remove_dir_all(&project_dir)
                .map_err(|error| crate::tr!("err.session.delete_project_failed", error))?;
        }
    }
    Ok(())
}

// ==================== DeepSeek Harness 会话适配 ====================
//
// dsh 把每个会话存成独立的 JSONL 日志：
//   <config_dir>/sessions/--<cwd>--/<session-id>/session.vN.jsonl[.zstd]
// 第一行是物理 header（version/id/createdAt/cwd），后续每行是一个 SessionEvent：
//   user/message（source.kind == "user" 是人类输入，其他注入也保留）、assistant/message、
//   tool/call、tool/result、session/title 等。只读解析，删除由 dsh 自己管理。

fn dsh_sessions_root(base_dir: &std::path::Path) -> std::path::PathBuf {
    base_dir.join("sessions")
}

fn dsh_session_version(name: &str) -> Option<(u64, bool)> {
    let (name, compressed) = match name.strip_suffix(".zstd") {
        Some(name) => (name, true),
        None => (name, false),
    };
    let stem = name.strip_suffix(".jsonl")?;
    if stem == "session" {
        return Some((0, compressed));
    }
    let version = stem.strip_prefix("session.v")?.parse::<u64>().ok()?;
    Some((version, compressed))
}

fn dsh_session_file(session_dir: &std::path::Path) -> Option<std::path::PathBuf> {
    let mut best: Option<(u64, bool, std::path::PathBuf)> = None;
    for entry in std::fs::read_dir(session_dir).ok()?.flatten() {
        if !entry.path().is_file() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().to_string();
        let Some((version, compressed)) = dsh_session_version(&name) else {
            continue;
        };
        let replace = match &best {
            None => true,
            Some((best_version, best_compressed, _)) => {
                version > *best_version
                    || (version == *best_version && compressed && !*best_compressed)
            }
        };
        if replace {
            best = Some((version, compressed, entry.path()));
        }
    }
    best.map(|(_, _, path)| path)
}

fn dsh_read_session_text(path: &std::path::Path) -> Result<String> {
    let bytes = if path.extension().and_then(|ext| ext.to_str()) == Some("zstd") {
        let file = std::fs::File::open(path)
            .map_err(|error| crate::tr!("err.session.read_failed", path.display(), error))?;
        zstd::stream::decode_all(file)
            .map_err(|error| crate::tr!("err.session.read_failed", path.display(), error))?
    } else {
        std::fs::read(path)
            .map_err(|error| crate::tr!("err.session.read_failed", path.display(), error))?
    };
    Ok(String::from_utf8_lossy(&bytes).to_string())
}

fn dsh_header(text: &str) -> Option<serde_json::Value> {
    let first = text.lines().find(|line| !line.trim().is_empty())?;
    let value: serde_json::Value = serde_json::from_str(first).ok()?;
    if value.get("version").is_some()
        || value.get("cwd").is_some()
        || value.get("createdAt").is_some()
    {
        Some(value)
    } else {
        None
    }
}

fn dsh_attachment_image(object: &serde_json::Map<String, serde_json::Value>) -> Option<String> {
    let attachment = object.get("attachment")?;
    let id = attachment.get("attachmentId").and_then(|id| id.as_str())?;
    let hash = id.strip_prefix("sha256:")?;
    if hash.len() < 2 {
        return None;
    }
    let path = dirs::home_dir()?
        .join(".dsh")
        .join("attachments")
        .join("v1")
        .join("objects")
        .join(&hash[..2])
        .join(hash);
    if !path.is_file() {
        return None;
    }
    let bytes = std::fs::read(&path).ok()?;
    let encoded = {
        use base64::Engine as _;
        base64::engine::general_purpose::STANDARD.encode(bytes)
    };
    let mime = attachment
        .get("mediaType")
        .and_then(|mime| mime.as_str())
        .unwrap_or("image/png");
    Some(image_markdown_data_url(mime, &encoded))
}

fn dsh_content_text(value: &serde_json::Value) -> String {
    match value {
        serde_json::Value::String(text) => text.clone(),
        serde_json::Value::Array(items) => items
            .iter()
            .map(dsh_content_text)
            .filter(|text| !text.trim().is_empty())
            .collect::<Vec<_>>()
            .join("\n"),
        serde_json::Value::Object(object) => {
            if let Some(kind) = object.get("type").and_then(|v| v.as_str()) {
                if kind == "reasoning" || kind == "thinking" {
                    let thinking = object
                        .get("text")
                        .or_else(|| object.get("thinking"))
                        .or_else(|| object.get("reasoning"))
                        .and_then(|v| v.as_str())
                        .unwrap_or("");
                    if !thinking.is_empty() {
                        return crate::tr!("session.thinking", thinking);
                    }
                }
            }
            if let Some(text) = object.get("text").and_then(|v| v.as_str()) {
                return text.to_string();
            }
            if let Some(thinking) = object.get("thinking").and_then(|v| v.as_str()) {
                if !thinking.is_empty() {
                    return crate::tr!("session.thinking", thinking);
                }
            }
            if let Some(kind) = object.get("type").and_then(|v| v.as_str()) {
                match kind {
                    "tool_use" | "toolCall" | "tool_call" => {
                        let name = object
                            .get("name")
                            .and_then(|v| v.as_str())
                            .unwrap_or("unknown");
                        let input = object
                            .get("input")
                            .or_else(|| object.get("arguments"))
                            .map(|v| serde_json::to_string_pretty(v).unwrap_or_default())
                            .unwrap_or_else(|| "{}".to_string());
                        return crate::tr!("session.tool_call", name, input);
                    }
                    "tool_result" | "toolResult" => {
                        let result = object
                            .get("content")
                            .map(dsh_content_text)
                            .unwrap_or_default();
                        if !result.is_empty() {
                            return crate::tr!("session.tool_result", result);
                        }
                    }
                    "image" | "image_url" => {
                        return dsh_attachment_image(object)
                            .unwrap_or_else(|| crate::tr!("session.image"));
                    }
                    _ => {}
                }
            }
            if let Some(content) = object.get("content") {
                let text = dsh_content_text(content);
                if !text.trim().is_empty() {
                    return text;
                }
            }
            serde_json::to_string(object).unwrap_or_default()
        }
        _ => value.to_string(),
    }
}

fn dsh_is_human_user(data: &serde_json::Value) -> bool {
    match data
        .get("source")
        .and_then(|source| source.get("kind"))
        .and_then(|kind| kind.as_str())
    {
        Some(kind) => kind == "user",
        None => true,
    }
}

fn dsh_event_message(line: &str) -> Option<SessionMessage> {
    let value: serde_json::Value = serde_json::from_str(line).ok()?;
    let event_type = value.get("type")?.as_str()?;
    let data = value.get("data").cloned().unwrap_or_default();
    let timestamp = value
        .get("time")
        .and_then(|v| v.as_i64())
        .map(|time| time / 1000);
    let (role, content, injected) = match event_type {
        "user/message" => (
            "user",
            dsh_content_text(data.get("content")?),
            !dsh_is_human_user(&data),
        ),
        "assistant/message" => {
            let message = data.get("message")?;
            let content = message
                .get("content")
                .map(dsh_content_text)
                .unwrap_or_default();
            ("assistant", content, false)
        }
        "system/message" | "developer/message" => {
            let message = data.get("message")?;
            let content = message
                .get("content")
                .map(dsh_content_text)
                .unwrap_or_default();
            ("user", content, true)
        }
        "tool/call" => {
            let name = data
                .get("name")
                .and_then(|v| v.as_str())
                .unwrap_or("unknown");
            let input = data
                .get("arguments")
                .map(|v| {
                    v.as_str()
                        .map(str::to_string)
                        .unwrap_or_else(|| serde_json::to_string_pretty(v).unwrap_or_default())
                })
                .unwrap_or_else(|| "{}".to_string());
            (
                "assistant",
                crate::tr!("session.tool_call", name, input),
                false,
            )
        }
        "tool/result" => {
            let message = data.get("message")?;
            let content = message
                .get("content")
                .map(dsh_content_text)
                .unwrap_or_default();
            let content = if content.contains("<image") || content.contains("![image](") {
                crate::tr!("session.tool_result_plain", content)
            } else {
                crate::tr!("session.tool_result", content)
            };
            ("user", content, false)
        }
        _ => return None,
    };
    if content.trim().is_empty() {
        return None;
    }
    let message = SessionMessage {
        role: role.to_string(),
        content,
        timestamp,
    };
    Some(if injected {
        message.injected()
    } else {
        message
    })
}

fn dsh_event_messages(line: &str) -> Vec<SessionMessage> {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(line) else {
        return Vec::new();
    };
    if value.get("type").and_then(|kind| kind.as_str()) != Some("assistant/message") {
        return dsh_event_message(line).into_iter().collect();
    }
    let data = value.get("data").cloned().unwrap_or_default();
    let timestamp = value
        .get("time")
        .and_then(|time| time.as_i64())
        .map(|time| time / 1000);
    let Some(content) = data
        .get("message")
        .and_then(|message| message.get("content"))
        .and_then(|content| content.as_array())
    else {
        return dsh_event_message(line).into_iter().collect();
    };

    let mut messages = Vec::new();
    for item in content {
        let kind = item
            .get("type")
            .and_then(|kind| kind.as_str())
            .unwrap_or("");
        if matches!(kind, "tool-call" | "tool_use" | "tool_call") {
            continue;
        }
        if !matches!(
            kind,
            "reasoning" | "thinking" | "text" | "image" | "image_url"
        ) {
            continue;
        }
        let text = dsh_content_text(item);
        if !text.trim().is_empty() {
            messages.push(SessionMessage {
                role: "assistant".to_string(),
                content: text,
                timestamp,
            });
        }
    }
    messages
}

fn dsh_first_user_message(text: &str) -> String {
    let mut fallback = String::new();
    for line in text.lines() {
        let Ok(value) = serde_json::from_str::<serde_json::Value>(line) else {
            continue;
        };
        if value.get("type").and_then(|v| v.as_str()) != Some("user/message") {
            continue;
        }
        let Some(data) = value.get("data") else {
            continue;
        };
        if let Some(content) = data.get("content").map(dsh_content_text) {
            let content = content.trim();
            if content.is_empty() {
                continue;
            }
            if fallback.is_empty() {
                fallback = content.chars().take(200).collect();
            }
            if dsh_is_human_user(data) {
                return content.chars().take(200).collect();
            }
        }
    }
    fallback
}

fn dsh_session_title(text: &str) -> Option<String> {
    let mut title = None;
    for line in text.lines() {
        let Ok(value) = serde_json::from_str::<serde_json::Value>(line) else {
            continue;
        };
        if value.get("type").and_then(|v| v.as_str()) != Some("session/title") {
            continue;
        }
        if let Some(next) = value
            .get("data")
            .and_then(|data| data.get("title"))
            .and_then(|value| value.as_str())
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            title = Some(next.to_string());
        }
    }
    title
}

fn dsh_project_cwd(project_dir: &std::path::Path) -> Option<String> {
    for entry in std::fs::read_dir(project_dir).ok()?.flatten() {
        if !entry.path().is_dir() {
            continue;
        }
        let Some(file) = dsh_session_file(&entry.path()) else {
            continue;
        };
        let Ok(text) = dsh_read_session_text(&file) else {
            continue;
        };
        if let Some(cwd) = dsh_header(&text).and_then(|header| {
            header
                .get("cwd")
                .and_then(|v| v.as_str())
                .map(str::to_string)
        }) {
            return Some(cwd);
        }
    }
    None
}

fn get_dsh_projects(
    base_dir: &std::path::Path,
    page: i64,
    page_size: i64,
) -> Result<PaginatedProjects> {
    let root = dsh_sessions_root(base_dir);
    let mut projects = Vec::new();
    if let Ok(entries) = std::fs::read_dir(&root) {
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }
            let name = entry.file_name().to_string_lossy().to_string();
            if name.starts_with('.') {
                continue;
            }
            let mut session_count = 0i64;
            let mut total_size = 0i64;
            let mut last_modified = 0f64;
            if let Ok(sessions) = std::fs::read_dir(&path) {
                for session in sessions.flatten() {
                    if !session.path().is_dir() {
                        continue;
                    }
                    let Some(file) = dsh_session_file(&session.path()) else {
                        continue;
                    };
                    session_count += 1;
                    if let Ok(meta) = file.metadata() {
                        total_size += meta.len() as i64;
                        if let Ok(mtime) = meta.modified() {
                            let secs = mtime
                                .duration_since(std::time::UNIX_EPOCH)
                                .map(|d| d.as_secs_f64())
                                .unwrap_or(0.0);
                            if secs > last_modified {
                                last_modified = secs;
                            }
                        }
                    }
                }
            }
            if session_count == 0 {
                continue;
            }
            let cwd = dsh_project_cwd(&path);
            projects.push(ProjectInfo {
                name,
                display_name: cwd
                    .clone()
                    .unwrap_or_else(|| path.to_string_lossy().to_string()),
                full_path: cwd.unwrap_or_else(|| path.to_string_lossy().to_string()),
                session_count,
                total_size,
                last_modified,
            });
        }
    }
    projects.sort_by(|a, b| {
        b.last_modified
            .partial_cmp(&a.last_modified)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let total = projects.len() as i64;
    let start = ((page - 1) * page_size) as usize;
    let items = projects
        .into_iter()
        .skip(start)
        .take(page_size as usize)
        .collect();
    Ok(PaginatedProjects {
        items,
        total,
        page,
        page_size,
    })
}

fn get_dsh_sessions(
    base_dir: &std::path::Path,
    project_name: &str,
    page: i64,
    page_size: i64,
) -> Result<PaginatedSessions> {
    let project_dir = dsh_sessions_root(base_dir).join(project_name);
    let mut sessions = Vec::new();
    if let Ok(entries) = std::fs::read_dir(&project_dir) {
        for entry in entries.flatten() {
            if !entry.path().is_dir() {
                continue;
            }
            let Some(file) = dsh_session_file(&entry.path()) else {
                continue;
            };
            let size = file.metadata().map(|meta| meta.len() as i64).unwrap_or(0);
            let mtime = file
                .metadata()
                .ok()
                .and_then(|meta| meta.modified().ok())
                .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|duration| duration.as_secs_f64())
                .unwrap_or(0.0);
            let text = dsh_read_session_text(&file).unwrap_or_default();
            let first_message = dsh_first_user_message(&text);
            let summary = dsh_session_title(&text).unwrap_or_else(|| first_message.clone());
            sessions.push(SessionInfo {
                session_id: entry.file_name().to_string_lossy().to_string(),
                size,
                mtime,
                first_message,
                git_branch: String::new(),
                summary,
            });
        }
    }
    sessions.sort_by(|a, b| {
        b.mtime
            .partial_cmp(&a.mtime)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let total = sessions.len() as i64;
    let start = ((page - 1) * page_size) as usize;
    let items = sessions
        .into_iter()
        .skip(start)
        .take(page_size as usize)
        .collect();
    Ok(PaginatedSessions {
        items,
        total,
        page,
        page_size,
    })
}

fn dsh_resolve_session_dir(
    base_dir: &std::path::Path,
    project_name: &str,
    session_id: &str,
) -> Option<std::path::PathBuf> {
    let project_dir = dsh_sessions_root(base_dir).join(project_name);
    let direct = project_dir.join(session_id);
    if direct.is_dir() && dsh_session_file(&direct).is_some() {
        return Some(direct);
    }
    for entry in std::fs::read_dir(&project_dir).ok()?.flatten() {
        if !entry.path().is_dir() {
            continue;
        }
        let Some(file) = dsh_session_file(&entry.path()) else {
            continue;
        };
        let text = dsh_read_session_text(&file).ok()?;
        let header_id = dsh_header(&text).and_then(|header| {
            header
                .get("id")
                .and_then(|v| v.as_str())
                .map(str::to_string)
        });
        if header_id.as_deref() == Some(session_id) {
            return Some(entry.path());
        }
    }
    None
}

fn get_dsh_messages(
    base_dir: &std::path::Path,
    project_name: &str,
    session_id: &str,
) -> Result<Vec<SessionMessage>> {
    let session_dir = dsh_resolve_session_dir(base_dir, project_name, session_id)
        .ok_or_else(|| crate::tr!("err.session.directory_not_found", session_id))?;
    let file = dsh_session_file(&session_dir)
        .ok_or_else(|| crate::tr!("err.session.file_not_found", session_id))?;
    let text = dsh_read_session_text(&file)?;
    let mut messages = Vec::new();
    for line in text.lines() {
        messages.extend(dsh_event_messages(line));
    }
    Ok(messages)
}

// ==================== Antigravity 会话适配 ====================
//
// Antigravity 数据布局（默认 ~/.gemini/）：
//   antigravity/conversation_summaries.db        # 会话索引（App / IDE）
//   antigravity-cli/conversation_summaries.db    # 会话索引（CLI，可选）
//   config/projects/<project_id>.json            # 项目名称与工作目录元数据
//   <app_data_dir>/brain/<id>/.system_generated/logs/
//     transcript_full.jsonl                      # 完整会话日志（优先）
//     transcript.jsonl                           # 精简会话日志（回退）

const ANTIGRAVITY_UNASSIGNED_PROJECT: &str = "_unassigned";

#[derive(Debug, Clone)]
struct AntigravitySummaryRow {
    conversation_id: String,
    title: String,
    preview: String,
    last_modified: f64,
    workspace_uris: String,
    project_id: String,
    app_dir: std::path::PathBuf,
}

fn antigravity_summary_dbs(
    base_dir: &std::path::Path,
) -> Vec<(std::path::PathBuf, std::path::PathBuf)> {
    let candidates = [
        base_dir.join("antigravity"),
        base_dir.join("antigravity-cli"),
        base_dir.to_path_buf(),
    ];
    let mut result = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for app_dir in candidates {
        let db_path = app_dir.join("conversation_summaries.db");
        if db_path.is_file() && seen.insert(db_path.clone()) {
            result.push((app_dir, db_path));
        }
    }
    result
}

fn antigravity_decode_file_uri(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let mut path = if let Some(rest) = trimmed.strip_prefix("file://") {
        let decoded = urlencoding::decode(rest)
            .map(|value| value.into_owned())
            .unwrap_or_else(|_| rest.to_string());
        let bytes = decoded.as_bytes();
        if bytes.len() >= 3
            && bytes[0] == b'/'
            && bytes[1].is_ascii_alphabetic()
            && bytes[2] == b':'
        {
            decoded[1..].to_string()
        } else {
            decoded
        }
    } else {
        trimmed.to_string()
    };

    while path.len() > 1 && (path.ends_with('/') || path.ends_with('\\')) {
        if path.len() == 3 && path.as_bytes()[1] == b':' {
            break;
        }
        path.pop();
    }
    let trimmed = path.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_string())
}

fn antigravity_first_workspace_path(workspace_uris: &str) -> Option<String> {
    let uris = serde_json::from_str::<Vec<String>>(workspace_uris).ok()?;
    uris.into_iter()
        .find_map(|uri| antigravity_decode_file_uri(&uri))
}

fn antigravity_parse_timestamp_f64(raw: &str) -> Option<f64> {
    let s = raw.trim();
    if s.is_empty() {
        return None;
    }
    let parsed = chrono::DateTime::parse_from_rfc3339(s).ok().or_else(|| {
        let bytes = s.as_bytes();
        if bytes.len() >= 19 && bytes[10] == b' ' {
            let mut normalized = s.to_string();
            normalized.replace_range(10..11, "T");
            chrono::DateTime::parse_from_rfc3339(&normalized).ok()
        } else {
            None
        }
    });
    if let Some(dt) = parsed {
        return Some(dt.timestamp() as f64 + dt.timestamp_subsec_nanos() as f64 / 1_000_000_000.0);
    }
    if let Ok(naive) = chrono::NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M:%S%.f") {
        let dt = naive.and_utc();
        return Some(dt.timestamp() as f64 + dt.timestamp_subsec_nanos() as f64 / 1_000_000_000.0);
    }
    None
}

fn antigravity_parse_timestamp_i64(raw: &str) -> Option<i64> {
    antigravity_parse_timestamp_f64(raw).map(|value| value.floor() as i64)
}

fn antigravity_is_safe_id(value: &str) -> bool {
    let trimmed = value.trim();
    !trimmed.is_empty()
        && trimmed != "."
        && trimmed != ".."
        && !trimmed.contains('/')
        && !trimmed.contains('\\')
}

fn antigravity_resolve_app_dir(
    base_dir: &std::path::Path,
    fallback_app_dir: &std::path::Path,
    app_data_dir: &str,
) -> std::path::PathBuf {
    let trimmed = app_data_dir.trim();
    if trimmed.is_empty() {
        return fallback_app_dir.to_path_buf();
    }
    let candidate = std::path::Path::new(trimmed);
    if candidate.is_absolute() && candidate.is_dir() {
        return candidate.to_path_buf();
    }
    if antigravity_is_safe_id(trimmed) {
        let joined = base_dir.join(trimmed);
        if joined.is_dir() {
            return joined;
        }
    }
    fallback_app_dir.to_path_buf()
}

fn antigravity_transcript_file(
    app_dir: &std::path::Path,
    conversation_id: &str,
) -> Option<std::path::PathBuf> {
    if !antigravity_is_safe_id(conversation_id) {
        return None;
    }
    let logs_dir = app_dir
        .join("brain")
        .join(conversation_id)
        .join(".system_generated")
        .join("logs");
    let full = logs_dir.join("transcript_full.jsonl");
    if full.is_file() {
        return Some(full);
    }
    let compact = logs_dir.join("transcript.jsonl");
    if compact.is_file() {
        return Some(compact);
    }
    None
}

fn antigravity_conversation_size(app_dir: &std::path::Path, conversation_id: &str) -> i64 {
    if let Some(file) = antigravity_transcript_file(app_dir, conversation_id) {
        if let Ok(meta) = file.metadata() {
            return meta.len() as i64;
        }
    }
    if antigravity_is_safe_id(conversation_id) {
        let db_file = app_dir
            .join("conversations")
            .join(format!("{}.db", conversation_id));
        if let Ok(meta) = db_file.metadata() {
            return meta.len() as i64;
        }
    }
    0
}

fn antigravity_load_project_meta(
    base_dir: &std::path::Path,
    project_id: &str,
) -> Option<(Option<String>, Option<String>)> {
    if !antigravity_is_safe_id(project_id) {
        return None;
    }
    let mut candidates = vec![base_dir
        .join("config")
        .join("projects")
        .join(format!("{}.json", project_id))];
    if let Some(parent) = base_dir.parent() {
        candidates.push(
            parent
                .join("config")
                .join("projects")
                .join(format!("{}.json", project_id)),
        );
    }
    let path = candidates.into_iter().find(|path| path.is_file())?;
    let content = std::fs::read_to_string(path).ok()?;
    let value = serde_json::from_str::<serde_json::Value>(&content).ok()?;
    let name = value
        .get("name")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .map(str::to_string);
    let folder_path = value
        .get("projectResources")
        .and_then(|resources| resources.get("resources"))
        .and_then(|items| items.as_array())
        .and_then(|items| {
            items.iter().find_map(|item| {
                item.get("folderUri")
                    .or_else(|| item.get("gitFolder").and_then(|git| git.get("folderUri")))
                    .and_then(|uri| uri.as_str())
                    .and_then(antigravity_decode_file_uri)
            })
        });
    Some((name, folder_path))
}

fn antigravity_project_key(row: &AntigravitySummaryRow) -> String {
    let project_id = row.project_id.trim();
    if !project_id.is_empty() {
        return project_id.to_string();
    }
    if let Some(workspace) = antigravity_first_workspace_path(&row.workspace_uris) {
        return workspace;
    }
    ANTIGRAVITY_UNASSIGNED_PROJECT.to_string()
}

async fn antigravity_load_summaries(
    base_dir: &std::path::Path,
) -> Result<Vec<AntigravitySummaryRow>> {
    let dbs = antigravity_summary_dbs(base_dir);
    let mut by_id: std::collections::HashMap<String, AntigravitySummaryRow> =
        std::collections::HashMap::new();

    for (fallback_app_dir, db_path) in dbs {
        let options = SqliteConnectOptions::new()
            .filename(&db_path)
            .read_only(true)
            .create_if_missing(false);
        let mut connection = SqliteConnection::connect_with(&options)
            .await
            .map_err(|error| crate::tr!("err.session.antigravity_db_open_failed", error))?;

        let has_table = sqlx::query_scalar::<_, String>(
            "SELECT name FROM sqlite_master WHERE type = 'table' AND name = 'conversation_summaries'",
        )
        .fetch_optional(&mut connection)
        .await
        .map_err(|error| crate::tr!("err.session.antigravity_query_failed", error))?;
        if has_table.is_none() {
            continue;
        }

        let columns: std::collections::HashSet<String> = sqlx::query_as::<_, (i64, String)>(
            "SELECT cid, name FROM pragma_table_info('conversation_summaries')",
        )
        .fetch_all(&mut connection)
        .await
        .map_err(|error| crate::tr!("err.session.antigravity_query_failed", error))?
        .into_iter()
        .map(|(_, name)| name)
        .collect();

        let parent_filter = if columns.contains("parent_conversation_id") {
            "WHERE TRIM(COALESCE(parent_conversation_id, '')) = ''"
        } else {
            ""
        };
        let app_data_col = if columns.contains("app_data_dir") {
            "COALESCE(app_data_dir, '')"
        } else {
            "''"
        };
        let project_col = if columns.contains("project_id") {
            "COALESCE(project_id, '')"
        } else {
            "''"
        };
        let workspace_col = if columns.contains("workspace_uris") {
            "COALESCE(workspace_uris, '')"
        } else {
            "''"
        };

        let sql = format!(
            "SELECT conversation_id, COALESCE(title, ''), COALESCE(preview, ''), COALESCE(CAST(last_modified_time AS TEXT), ''), {workspace_col}, {project_col}, {app_data_col} FROM conversation_summaries {parent_filter}"
        );
        let rows =
            sqlx::query_as::<_, (String, String, String, String, String, String, String)>(&sql)
                .fetch_all(&mut connection)
                .await
                .map_err(|error| crate::tr!("err.session.antigravity_query_failed", error))?;

        for (
            conversation_id,
            title,
            preview,
            last_modified_raw,
            workspace_uris,
            project_id,
            app_data_dir,
        ) in rows
        {
            if !antigravity_is_safe_id(&conversation_id) {
                continue;
            }
            let app_dir = antigravity_resolve_app_dir(base_dir, &fallback_app_dir, &app_data_dir);
            let mut last_modified =
                antigravity_parse_timestamp_f64(&last_modified_raw).unwrap_or(0.0);
            if last_modified <= 0.0 {
                if let Some(file) = antigravity_transcript_file(&app_dir, &conversation_id) {
                    last_modified = file
                        .metadata()
                        .ok()
                        .and_then(|meta| meta.modified().ok())
                        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
                        .map(|duration| duration.as_secs_f64())
                        .unwrap_or(0.0);
                }
            }
            let entry = AntigravitySummaryRow {
                conversation_id: conversation_id.clone(),
                title,
                preview,
                last_modified,
                workspace_uris,
                project_id,
                app_dir,
            };
            match by_id.get(&conversation_id) {
                Some(existing) if existing.last_modified >= entry.last_modified => {}
                _ => {
                    by_id.insert(conversation_id, entry);
                }
            }
        }
    }

    Ok(by_id.into_values().collect())
}

async fn get_antigravity_projects(
    base_dir: &std::path::Path,
    page: i64,
    page_size: i64,
) -> Result<PaginatedProjects> {
    let summaries = antigravity_load_summaries(base_dir).await?;
    let mut grouped: std::collections::HashMap<String, Vec<AntigravitySummaryRow>> =
        std::collections::HashMap::new();
    for row in summaries {
        grouped
            .entry(antigravity_project_key(&row))
            .or_default()
            .push(row);
    }

    let mut projects = Vec::with_capacity(grouped.len());
    for (project_key, rows) in grouped {
        let session_count = rows.len() as i64;
        let mut total_size = 0i64;
        let mut last_modified = 0f64;
        let mut workspace_path: Option<String> = None;

        for row in &rows {
            total_size += antigravity_conversation_size(&row.app_dir, &row.conversation_id);
            if row.last_modified > last_modified {
                last_modified = row.last_modified;
            }
            if workspace_path.is_none() {
                workspace_path = antigravity_first_workspace_path(&row.workspace_uris);
            }
        }

        let (meta_name, meta_folder) = if project_key != ANTIGRAVITY_UNASSIGNED_PROJECT {
            antigravity_load_project_meta(base_dir, &project_key).unwrap_or((None, None))
        } else {
            (None, None)
        };
        let resolved_path = workspace_path.or(meta_folder);
        let full_path = resolved_path
            .clone()
            .or_else(|| meta_name.clone())
            .unwrap_or_else(|| project_key.clone());
        let display_name = meta_name
            .or(resolved_path)
            .unwrap_or_else(|| project_key.clone());

        projects.push(ProjectInfo {
            name: project_key,
            display_name,
            full_path,
            session_count,
            total_size,
            last_modified,
        });
    }

    projects.sort_by(|a, b| {
        b.last_modified
            .partial_cmp(&a.last_modified)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.name.cmp(&b.name))
    });
    let total = projects.len() as i64;
    let start = ((page - 1) * page_size) as usize;
    let items = projects
        .into_iter()
        .skip(start)
        .take(page_size as usize)
        .collect();
    Ok(PaginatedProjects {
        items,
        total,
        page,
        page_size,
    })
}

async fn get_antigravity_sessions(
    base_dir: &std::path::Path,
    project_name: &str,
    page: i64,
    page_size: i64,
) -> Result<PaginatedSessions> {
    let summaries = antigravity_load_summaries(base_dir).await?;
    let mut sessions = Vec::new();

    for row in summaries {
        if antigravity_project_key(&row) != project_name {
            continue;
        }
        let size = antigravity_conversation_size(&row.app_dir, &row.conversation_id);
        let title = row.title.trim();
        let preview = row.preview.trim();
        let label = if !title.is_empty() {
            title.to_string()
        } else if !preview.is_empty() {
            preview.to_string()
        } else {
            String::new()
        };
        let first_message: String = label.chars().take(200).collect();
        sessions.push(SessionInfo {
            session_id: row.conversation_id,
            size,
            mtime: row.last_modified,
            first_message: first_message.clone(),
            git_branch: String::new(),
            summary: first_message,
        });
    }

    sessions.sort_by(|a, b| {
        b.mtime
            .partial_cmp(&a.mtime)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.session_id.cmp(&b.session_id))
    });
    let total = sessions.len() as i64;
    let start = ((page - 1) * page_size) as usize;
    let items = sessions
        .into_iter()
        .skip(start)
        .take(page_size as usize)
        .collect();
    Ok(PaginatedSessions {
        items,
        total,
        page,
        page_size,
    })
}

fn antigravity_extract_user_request(content: &str) -> String {
    let trimmed = content.trim();
    if let Some(start) = trimmed.find("<USER_REQUEST>") {
        let after_start = &trimmed[start + "<USER_REQUEST>".len()..];
        if let Some(end) = after_start.find("</USER_REQUEST>") {
            let inner = after_start[..end].trim();
            if !inner.is_empty() {
                return inner.to_string();
            }
        }
    }
    trimmed.to_string()
}

fn antigravity_strip_generic_timestamps(content: &str) -> String {
    let mut lines = content.lines().peekable();
    while let Some(line) = lines.peek() {
        let trimmed = line.trim();
        if trimmed.starts_with("Created At:") || trimmed.starts_with("Completed At:") {
            lines.next();
        } else {
            break;
        }
    }
    lines.collect::<Vec<_>>().join("\n").trim().to_string()
}

fn antigravity_media_tags(value: &serde_json::Value) -> Vec<String> {
    let Some(items) = value.get("media").and_then(|v| v.as_array()) else {
        return Vec::new();
    };
    let mut tags = Vec::new();
    for item in items {
        let mime = item
            .get("mime_type")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let Some(uri) = item.get("uri").and_then(|v| v.as_str()) else {
            continue;
        };
        let is_image = mime.starts_with("image/")
            || [".png", ".jpg", ".jpeg", ".gif", ".webp"]
                .iter()
                .any(|ext| uri.to_ascii_lowercase().ends_with(ext));
        if !is_image {
            continue;
        }
        if let Some(path) = antigravity_decode_file_uri(uri) {
            let escaped = path.replace('"', "&quot;");
            tags.push(format!("<image path=\"{}\" />", escaped));
        }
    }
    tags
}

fn antigravity_normalize_tool_args(args: &serde_json::Value) -> String {
    let normalized = match args {
        serde_json::Value::Object(map) => {
            let mut out = serde_json::Map::with_capacity(map.len());
            for (key, value) in map {
                let unwrapped = match value {
                    serde_json::Value::String(raw) => serde_json::from_str::<serde_json::Value>(raw)
                        .unwrap_or_else(|_| serde_json::Value::String(raw.clone())),
                    other => other.clone(),
                };
                out.insert(key.clone(), unwrapped);
            }
            serde_json::Value::Object(out)
        }
        other => other.clone(),
    };
    serde_json::to_string_pretty(&normalized).unwrap_or_else(|_| "{}".to_string())
}

fn parse_antigravity_transcript(content: &str) -> Vec<SessionMessage> {
    let mut messages = Vec::new();
    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Ok(value) = serde_json::from_str::<serde_json::Value>(trimmed) else {
            continue;
        };
        let source = value.get("source").and_then(|v| v.as_str()).unwrap_or("");
        let kind = value.get("type").and_then(|v| v.as_str()).unwrap_or("");
        let timestamp = value
            .get("created_at")
            .and_then(|v| v.as_str())
            .and_then(antigravity_parse_timestamp_i64);

        match kind {
            "USER_INPUT" => {
                let mut parts = Vec::new();
                if let Some(raw) = value.get("content").and_then(|v| v.as_str()) {
                    let text = antigravity_extract_user_request(raw);
                    if !text.is_empty() {
                        parts.push(text);
                    }
                }
                parts.extend(antigravity_media_tags(&value));
                let body = parts.join("\n\n");
                if !body.trim().is_empty() {
                    let message = SessionMessage {
                        role: "user".to_string(),
                        content: body,
                        timestamp,
                    };
                    messages.push(if source == "USER_EXPLICIT" {
                        message
                    } else {
                        message.injected()
                    });
                }
            }
            "PLANNER_RESPONSE" => {
                if let Some(thinking) = value
                    .get("thinking")
                    .and_then(|v| v.as_str())
                    .map(str::trim)
                    .filter(|v| !v.is_empty())
                {
                    messages.push(SessionMessage {
                        role: "assistant".to_string(),
                        content: crate::tr!("session.thinking", thinking),
                        timestamp,
                    });
                }
                if let Some(text) = value
                    .get("content")
                    .and_then(|v| v.as_str())
                    .map(str::trim)
                    .filter(|v| !v.is_empty())
                {
                    messages.push(SessionMessage {
                        role: "assistant".to_string(),
                        content: text.to_string(),
                        timestamp,
                    });
                }
                if let Some(tool_calls) = value.get("tool_calls").and_then(|v| v.as_array()) {
                    for tool_call in tool_calls {
                        let name = tool_call
                            .get("name")
                            .and_then(|v| v.as_str())
                            .unwrap_or("unknown");
                        let args = tool_call
                            .get("args")
                            .map(antigravity_normalize_tool_args)
                            .unwrap_or_else(|| "{}".to_string());
                        messages.push(SessionMessage {
                            role: "assistant".to_string(),
                            content: crate::tr!("session.tool_call", name, args),
                            timestamp,
                        });
                    }
                }
                if let Some(error) = value
                    .get("error")
                    .and_then(|v| v.as_str())
                    .map(str::trim)
                    .filter(|v| !v.is_empty())
                {
                    messages.push(SessionMessage {
                        role: "assistant".to_string(),
                        content: error.to_string(),
                        timestamp,
                    });
                }
            }
            "GENERIC" => {
                let mut parts = Vec::new();
                if let Some(raw) = value.get("content").and_then(|v| v.as_str()) {
                    let stripped = antigravity_strip_generic_timestamps(raw);
                    if !stripped.is_empty() {
                        parts.push(stripped);
                    }
                }
                if parts.is_empty() {
                    if let Some(error) = value
                        .get("error")
                        .and_then(|v| v.as_str())
                        .map(str::trim)
                        .filter(|v| !v.is_empty())
                    {
                        parts.push(error.to_string());
                    }
                }
                parts.extend(antigravity_media_tags(&value));
                let body = parts.join("\n\n");
                if !body.trim().is_empty() {
                    let formatted = if body.contains("<image") || body.contains("![image](") {
                        crate::tr!("session.tool_result_plain", body)
                    } else {
                        crate::tr!("session.tool_result", body)
                    };
                    messages.push(SessionMessage {
                        role: "user".to_string(),
                        content: formatted,
                        timestamp,
                    });
                }
            }
            "SYSTEM_MESSAGE" | "CHECKPOINT" => {
                if let Some(text) = value
                    .get("content")
                    .and_then(|v| v.as_str())
                    .map(str::trim)
                    .filter(|v| !v.is_empty())
                {
                    messages.push(
                        SessionMessage {
                            role: "user".to_string(),
                            content: text.to_string(),
                            timestamp,
                        }
                        .injected(),
                    );
                }
            }
            "ERROR_MESSAGE" => {
                let text = value
                    .get("error")
                    .and_then(|v| v.as_str())
                    .map(str::trim)
                    .filter(|v| !v.is_empty())
                    .or_else(|| {
                        value
                            .get("content")
                            .and_then(|v| v.as_str())
                            .map(str::trim)
                            .filter(|v| !v.is_empty())
                    });
                if let Some(text) = text {
                    messages.push(
                        SessionMessage {
                            role: "assistant".to_string(),
                            content: text.to_string(),
                            timestamp,
                        }
                        .injected(),
                    );
                }
            }
            _ => {}
        }
    }
    messages
}

async fn get_antigravity_messages(
    base_dir: &std::path::Path,
    session_id: &str,
) -> Result<Vec<SessionMessage>> {
    if !antigravity_is_safe_id(session_id) {
        return Err(crate::tr!("err.session.file_not_found", session_id));
    }

    let mut transcript = [
        base_dir.join("antigravity"),
        base_dir.join("antigravity-cli"),
        base_dir.to_path_buf(),
    ]
    .into_iter()
    .find_map(|dir| antigravity_transcript_file(&dir, session_id));

    if transcript.is_none() {
        if let Ok(summaries) = antigravity_load_summaries(base_dir).await {
            if let Some(row) = summaries
                .into_iter()
                .find(|row| row.conversation_id == session_id)
            {
                transcript = antigravity_transcript_file(&row.app_dir, session_id);
            }
        }
    }

    let Some(file) = transcript else {
        return Err(crate::tr!("err.session.file_not_found", session_id));
    };
    let session_id = session_id.to_string();
    run_session_blocking(move || {
        let content = std::fs::read_to_string(&file)
            .map_err(|error| crate::tr!("err.session.read_failed", session_id, error))?;
        Ok(parse_antigravity_transcript(&content))
    })
    .await
}

// ==================== WorkBuddy 会话适配（只读） ====================
//
// WorkBuddy 数据布局（~/.workbuddy/，可通过 WORKBUDDY_CONFIG_DIR 覆盖）：
//   workbuddy.db                       # SQLite 元数据（sessions 表：id/cwd/title/custom_title/deleted_at/updated_at）
//   projects/<encoded-cwd>/<id>.jsonl  # 完整会话事件流（message / reasoning / function_call / function_call_result）

#[derive(Debug, Clone)]
struct WorkbuddyDbSessionMeta {
    cwd: String,
    title: String,
    custom_title: String,
    deleted: bool,
    updated_at_secs: f64,
}

fn workbuddy_is_safe_segment(value: &str) -> bool {
    !value.is_empty()
        && value != "."
        && value != ".."
        && !value.contains('/')
        && !value.contains('\\')
        && !value.contains('\0')
}

fn workbuddy_normalize_timestamp_secs(raw: i64) -> i64 {
    if raw > 1_000_000_000_000 {
        raw / 1000
    } else {
        raw
    }
}

fn workbuddy_normalize_timestamp_f64(raw: i64) -> f64 {
    if raw <= 0 {
        0.0
    } else if raw > 1_000_000_000_000 {
        raw as f64 / 1000.0
    } else {
        raw as f64
    }
}

async fn workbuddy_load_db_sessions(
    base_dir: &std::path::Path,
) -> std::collections::HashMap<String, WorkbuddyDbSessionMeta> {
    let mut map = std::collections::HashMap::new();
    let db_path = base_dir.join("workbuddy.db");
    if !db_path.is_file() {
        return map;
    }

    let options = SqliteConnectOptions::new()
        .filename(&db_path)
        .read_only(true)
        .create_if_missing(false);
    let Ok(mut connection) = SqliteConnection::connect_with(&options).await else {
        return map;
    };

    let has_table = sqlx::query_scalar::<_, String>(
        "SELECT name FROM sqlite_master WHERE type = 'table' AND name = 'sessions'",
    )
    .fetch_optional(&mut connection)
    .await
    .ok()
    .flatten();
    if has_table.is_none() {
        return map;
    }

    let Ok(col_rows) = sqlx::query_as::<_, (i64, String)>(
        "SELECT cid, name FROM pragma_table_info('sessions')",
    )
    .fetch_all(&mut connection)
    .await
    else {
        return map;
    };
    let columns: std::collections::HashSet<String> =
        col_rows.into_iter().map(|(_, name)| name).collect();
    if !columns.contains("id") {
        return map;
    }

    let cwd_col = if columns.contains("cwd") {
        "COALESCE(cwd, '')"
    } else {
        "''"
    };
    let title_col = if columns.contains("title") {
        "COALESCE(title, '')"
    } else {
        "''"
    };
    let custom_title_col = if columns.contains("custom_title") {
        "COALESCE(custom_title, '')"
    } else {
        "''"
    };
    let deleted_col = if columns.contains("deleted_at") {
        "CASE WHEN deleted_at IS NOT NULL THEN 1 ELSE 0 END"
    } else {
        "0"
    };
    let updated_col = if columns.contains("updated_at") {
        "COALESCE(updated_at, 0)"
    } else {
        "0"
    };

    let sql = format!(
        "SELECT id, {cwd_col}, {title_col}, {custom_title_col}, {deleted_col}, {updated_col} FROM sessions"
    );
    let Ok(rows) =
        sqlx::query_as::<_, (String, String, String, String, i64, i64)>(&sql)
            .fetch_all(&mut connection)
            .await
    else {
        return map;
    };

    for (id, cwd, title, custom_title, deleted_flag, updated_at) in rows {
        map.insert(
            id,
            WorkbuddyDbSessionMeta {
                cwd,
                title,
                custom_title,
                deleted: deleted_flag != 0,
                updated_at_secs: workbuddy_normalize_timestamp_f64(updated_at),
            },
        );
    }
    map
}

fn workbuddy_split_user_text(raw: &str) -> (Vec<String>, String) {
    let mut reminders = Vec::new();
    let mut remainder = String::new();
    let mut rest = raw;

    while let Some(start) = rest.find("<system-reminder") {
        remainder.push_str(&rest[..start]);
        let after_start = &rest[start..];
        if let Some(end_offset) = after_start.find("</system-reminder>") {
            let end = end_offset + "</system-reminder>".len();
            let block = after_start[..end].trim();
            if !block.is_empty() {
                reminders.push(block.to_string());
            }
            rest = &after_start[end..];
        } else {
            remainder.push_str(after_start);
            rest = "";
            break;
        }
    }
    remainder.push_str(rest);

    let trimmed = remainder.trim();
    let user_text = if let Some(start) = trimmed.find("<user_query>") {
        let after_start = &trimmed[start + "<user_query>".len()..];
        if let Some(end) = after_start.find("</user_query>") {
            after_start[..end].trim().to_string()
        } else {
            trimmed.to_string()
        }
    } else {
        trimmed.to_string()
    };

    (reminders, user_text)
}

fn workbuddy_extract_content_parts(content: &serde_json::Value) -> Vec<String> {
    if let Some(text) = content.as_str() {
        let trimmed = text.trim();
        return if trimmed.is_empty() {
            Vec::new()
        } else {
            vec![trimmed.to_string()]
        };
    }
    let Some(items) = content.as_array() else {
        return Vec::new();
    };
    let mut parts = Vec::new();
    for item in items {
        if let Some(text) = item.as_str() {
            let trimmed = text.trim();
            if !trimmed.is_empty() {
                parts.push(trimmed.to_string());
            }
            continue;
        }
        let Some(object) = item.as_object() else {
            continue;
        };
        match object.get("type").and_then(|v| v.as_str()) {
            Some("input_text" | "output_text" | "text" | "reasoning_text") | None => {
                if let Some(text) = object
                    .get("text")
                    .and_then(|v| v.as_str())
                    .map(str::trim)
                    .filter(|text| !text.is_empty())
                {
                    parts.push(text.to_string());
                }
            }
            Some("image_blob_ref" | "image" | "image_url") => {
                parts.push(crate::tr!("session.image"));
            }
            _ => {}
        }
    }
    parts
}

fn workbuddy_extract_tool_output(value: &serde_json::Value) -> String {
    if let Some(output) = value.get("output") {
        if let Some(text) = output.as_str() {
            let trimmed = text.trim();
            if !trimmed.is_empty() {
                return trimmed.to_string();
            }
        } else if let Some(object) = output.as_object() {
            if let Some(text) = object
                .get("text")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|text| !text.is_empty())
            {
                return text.to_string();
            }
        } else if output.is_array() {
            let parts = workbuddy_extract_content_parts(output);
            if !parts.is_empty() {
                return parts.join("\n\n");
            }
        }
    }
    if let Some(text) = value
        .get("providerData")
        .and_then(|pd| pd.get("toolResult"))
        .and_then(|tr| tr.get("content"))
        .and_then(|c| c.as_str())
        .map(str::trim)
        .filter(|text| !text.is_empty())
    {
        return text.to_string();
    }
    String::new()
}

fn workbuddy_read_jsonl_preview(file_path: &std::path::Path) -> (String, String) {
    use std::io::{BufRead, BufReader};

    let mut first_message = String::new();
    let mut cwd = String::new();
    let Ok(file) = std::fs::File::open(file_path) else {
        return (first_message, cwd);
    };
    let reader = BufReader::new(file);

    for line in reader.lines().take(120).flatten() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Ok(value) = serde_json::from_str::<serde_json::Value>(trimmed) else {
            continue;
        };
        if cwd.is_empty() {
            if let Some(value_cwd) = value
                .get("cwd")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|v| !v.is_empty())
            {
                cwd = value_cwd.to_string();
            }
        }
        if first_message.is_empty()
            && value.get("type").and_then(|v| v.as_str()) == Some("message")
            && value.get("role").and_then(|v| v.as_str()) == Some("user")
        {
            if let Some(content) = value.get("content") {
                let joined = workbuddy_extract_content_parts(content).join("\n\n");
                let (_, user_text) = workbuddy_split_user_text(&joined);
                if !user_text.is_empty() {
                    first_message = user_text.chars().take(200).collect();
                }
            }
        }
        if !cwd.is_empty() && !first_message.is_empty() {
            break;
        }
    }

    (first_message, cwd)
}

fn parse_workbuddy_jsonl(content: &str) -> Vec<SessionMessage> {
    let mut messages = Vec::new();
    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Ok(value) = serde_json::from_str::<serde_json::Value>(trimmed) else {
            continue;
        };
        let timestamp = value
            .get("timestamp")
            .and_then(|v| v.as_i64())
            .map(workbuddy_normalize_timestamp_secs);

        match value.get("type").and_then(|v| v.as_str()) {
            Some("message") => {
                let role = value.get("role").and_then(|v| v.as_str()).unwrap_or("");
                let Some(content_val) = value.get("content") else {
                    continue;
                };
                let parts = workbuddy_extract_content_parts(content_val);
                if parts.is_empty() {
                    continue;
                }
                let joined = parts.join("\n\n");
                match role {
                    "user" => {
                        let (reminders, user_text) = workbuddy_split_user_text(&joined);
                        if !reminders.is_empty() {
                            messages.push(
                                SessionMessage {
                                    role: "user".to_string(),
                                    content: reminders.join("\n\n"),
                                    timestamp,
                                }
                                .injected(),
                            );
                        }
                        if !user_text.is_empty() {
                            messages.push(SessionMessage {
                                role: "user".to_string(),
                                content: user_text,
                                timestamp,
                            });
                        }
                    }
                    "assistant" => {
                        if !joined.is_empty() {
                            messages.push(SessionMessage {
                                role: "assistant".to_string(),
                                content: joined,
                                timestamp,
                            });
                        }
                    }
                    _ => {}
                }
            }
            Some("reasoning") => {
                let parts = value
                    .get("rawContent")
                    .map(workbuddy_extract_content_parts)
                    .filter(|parts| !parts.is_empty())
                    .or_else(|| value.get("content").map(workbuddy_extract_content_parts))
                    .unwrap_or_default();
                if !parts.is_empty() {
                    messages.push(SessionMessage {
                        role: "assistant".to_string(),
                        content: crate::tr!("session.thinking", parts.join("\n\n")),
                        timestamp,
                    });
                }
            }
            Some("function_call") => {
                let name = value
                    .get("name")
                    .and_then(|v| v.as_str())
                    .unwrap_or("tool");
                let pretty_args = match value.get("arguments") {
                    Some(serde_json::Value::String(raw)) => {
                        match serde_json::from_str::<serde_json::Value>(raw) {
                            Ok(parsed) => {
                                serde_json::to_string_pretty(&parsed).unwrap_or_else(|_| raw.clone())
                            }
                            Err(_) => raw.clone(),
                        }
                    }
                    Some(other) => {
                        serde_json::to_string_pretty(other).unwrap_or_else(|_| other.to_string())
                    }
                    None => "{}".to_string(),
                };
                messages.push(SessionMessage {
                    role: "assistant".to_string(),
                    content: crate::tr!("session.tool_call", name, pretty_args),
                    timestamp,
                });
            }
            Some("function_call_result") => {
                let text = workbuddy_extract_tool_output(&value);
                if text.is_empty() {
                    continue;
                }
                let name = value
                    .get("name")
                    .and_then(|v| v.as_str())
                    .unwrap_or("tool");
                messages.push(SessionMessage {
                    role: "user".to_string(),
                    content: crate::tr!("session.tool_result_named", name, text),
                    timestamp,
                });
            }
            _ => {}
        }
    }
    messages
}

fn workbuddy_display_name_from_path(full_path: &str, fallback: &str) -> String {
    std::path::Path::new(full_path)
        .file_name()
        .and_then(|name| name.to_str())
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| {
            if !full_path.trim().is_empty() {
                full_path.trim().to_string()
            } else {
                fallback.to_string()
            }
        })
}

async fn get_workbuddy_projects(
    base_dir: &std::path::Path,
    page: i64,
    page_size: i64,
) -> Result<PaginatedProjects> {
    let db_meta = workbuddy_load_db_sessions(base_dir).await;
    let projects_dir = base_dir.join("projects");

    run_session_blocking(move || {
        let mut projects = Vec::new();
        if projects_dir.is_dir() {
            if let Ok(entries) = std::fs::read_dir(&projects_dir) {
                for entry in entries.flatten() {
                    let path = entry.path();
                    if !path.is_dir() {
                        continue;
                    }
                    let Some(name) = path
                        .file_name()
                        .and_then(|n| n.to_str())
                        .map(str::to_string)
                    else {
                        continue;
                    };
                    if name.is_empty() || name.starts_with('.') {
                        continue;
                    }

                    let mut session_count = 0i64;
                    let mut total_size = 0i64;
                    let mut last_modified = 0f64;
                    let mut resolved_cwd = String::new();

                    if let Ok(files) = std::fs::read_dir(&path) {
                        for file in files.flatten() {
                            let session_path = file.path();
                            if !session_path.is_file()
                                || session_path.extension().and_then(|e| e.to_str())
                                    != Some("jsonl")
                            {
                                continue;
                            }
                            let Some(session_id) = session_path
                                .file_stem()
                                .and_then(|s| s.to_str())
                                .filter(|s| !s.is_empty())
                            else {
                                continue;
                            };

                            let meta = db_meta.get(session_id);
                            if meta.is_some_and(|item| item.deleted) {
                                continue;
                            }
                            session_count += 1;

                            if resolved_cwd.is_empty() {
                                if let Some(cwd) = meta
                                    .map(|item| item.cwd.trim())
                                    .filter(|cwd| !cwd.is_empty())
                                {
                                    resolved_cwd = cwd.to_string();
                                }
                            }
                            if let Some(updated) = meta.map(|item| item.updated_at_secs) {
                                if updated > last_modified {
                                    last_modified = updated;
                                }
                            }
                            if let Ok(file_meta) = session_path.metadata() {
                                total_size += file_meta.len() as i64;
                                if let Ok(mtime) = file_meta.modified() {
                                    let secs = mtime
                                        .duration_since(std::time::UNIX_EPOCH)
                                        .map(|d| d.as_secs_f64())
                                        .unwrap_or(0.0);
                                    if secs > last_modified {
                                        last_modified = secs;
                                    }
                                }
                            }
                        }
                    }

                    if session_count == 0 {
                        continue;
                    }

                    let (display_name, full_path) = if !resolved_cwd.is_empty() {
                        (
                            workbuddy_display_name_from_path(&resolved_cwd, &name),
                            resolved_cwd,
                        )
                    } else {
                        decode_claude_project_info(&name, &path)
                    };

                    projects.push(ProjectInfo {
                        name,
                        display_name,
                        full_path,
                        session_count,
                        total_size,
                        last_modified,
                    });
                }
            }
        }

        projects.sort_by(|a, b| {
            b.last_modified
                .partial_cmp(&a.last_modified)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| a.name.cmp(&b.name))
        });

        let total = projects.len() as i64;
        let start = ((page - 1) * page_size) as usize;
        let items = projects
            .into_iter()
            .skip(start)
            .take(page_size as usize)
            .collect();
        Ok(PaginatedProjects {
            items,
            total,
            page,
            page_size,
        })
    })
    .await
}

async fn get_workbuddy_sessions(
    base_dir: &std::path::Path,
    project_name: &str,
    page: i64,
    page_size: i64,
) -> Result<PaginatedSessions> {
    if !workbuddy_is_safe_segment(project_name) {
        return Ok(PaginatedSessions {
            items: Vec::new(),
            total: 0,
            page,
            page_size,
        });
    }
    let db_meta = workbuddy_load_db_sessions(base_dir).await;
    let project_dir = base_dir.join("projects").join(project_name);

    run_session_blocking(move || {
        let mut sessions = Vec::new();
        if project_dir.is_dir() {
            if let Ok(entries) = std::fs::read_dir(&project_dir) {
                for entry in entries.flatten() {
                    let path = entry.path();
                    if !path.is_file()
                        || path.extension().and_then(|e| e.to_str()) != Some("jsonl")
                    {
                        continue;
                    }
                    let Some(session_id) = path
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .filter(|s| !s.is_empty())
                        .map(str::to_string)
                    else {
                        continue;
                    };
                    let meta = db_meta.get(&session_id);
                    if meta.is_some_and(|item| item.deleted) {
                        continue;
                    }

                    let mut size = 0i64;
                    let mut mtime = meta.map(|item| item.updated_at_secs).unwrap_or(0.0);
                    if let Ok(file_meta) = path.metadata() {
                        size = file_meta.len() as i64;
                        if let Ok(modified) = file_meta.modified() {
                            let secs = modified
                                .duration_since(std::time::UNIX_EPOCH)
                                .map(|d| d.as_secs_f64())
                                .unwrap_or(0.0);
                            if secs > mtime {
                                mtime = secs;
                            }
                        }
                    }

                    let db_title = meta
                        .and_then(|item| {
                            let custom = item.custom_title.trim();
                            if !custom.is_empty() {
                                Some(custom.to_string())
                            } else {
                                let title = item.title.trim();
                                (!title.is_empty()).then(|| title.to_string())
                            }
                        })
                        .unwrap_or_default();

                    let label = if !db_title.is_empty() {
                        db_title
                    } else {
                        let (preview, _) = workbuddy_read_jsonl_preview(&path);
                        preview
                    };
                    let first_message: String = label.chars().take(200).collect();

                    sessions.push(SessionInfo {
                        session_id,
                        size,
                        mtime,
                        first_message: first_message.clone(),
                        git_branch: String::new(),
                        summary: first_message,
                    });
                }
            }
        }

        sessions.sort_by(|a, b| {
            b.mtime
                .partial_cmp(&a.mtime)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| a.session_id.cmp(&b.session_id))
        });

        let total = sessions.len() as i64;
        let start = ((page - 1) * page_size) as usize;
        let items = sessions
            .into_iter()
            .skip(start)
            .take(page_size as usize)
            .collect();
        Ok(PaginatedSessions {
            items,
            total,
            page,
            page_size,
        })
    })
    .await
}

fn get_workbuddy_messages(
    base_dir: &std::path::Path,
    project_name: &str,
    session_id: &str,
) -> Result<Vec<SessionMessage>> {
    if !workbuddy_is_safe_segment(project_name) || !workbuddy_is_safe_segment(session_id) {
        return Err(crate::tr!("err.session.file_not_found", session_id));
    }
    let session_file = base_dir
        .join("projects")
        .join(project_name)
        .join(format!("{session_id}.jsonl"));
    if !session_file.is_file() {
        return Err(crate::tr!("err.session.file_not_found", session_id));
    }
    let content = std::fs::read_to_string(&session_file)
        .map_err(|error| crate::tr!("err.session.read_failed", session_id, error))?;
    Ok(parse_workbuddy_jsonl(&content))
}

// Session commands
#[tauri::command]
pub async fn get_session_projects(
    db: State<'_, SqlitePool>,
    cli_type: String,
    page: Option<i64>,
    page_size: Option<i64>,
) -> Result<PaginatedProjects> {
    let page = page.unwrap_or(1).max(1);
    let page_size = page_size.unwrap_or(20).clamp(1, 100);
    let adapter = session_adapter(db.inner(), &cli_type).await?;

    if adapter == "antigravity" {
        let base_dir = get_cli_base_dir_async(db.inner(), &cli_type).await;
        return get_antigravity_projects(&base_dir, page, page_size).await;
    }

    if adapter == "workbuddy" {
        let base_dir = get_cli_base_dir_async(db.inner(), &cli_type).await;
        return get_workbuddy_projects(&base_dir, page, page_size).await;
    }

    if adapter == "dsh" {
        let base_dir = get_cli_base_dir_async(db.inner(), &cli_type).await;
        return run_session_blocking(move || get_dsh_projects(&base_dir, page, page_size)).await;
    }

    if adapter == "opencode" {
        return get_opencode_projects(page, page_size).await;
    }

    if adapter == "kimi_code" {
        let base_dir = get_cli_base_dir_async(db.inner(), &cli_type).await;
        return run_session_blocking(move || get_kimi_projects(&base_dir, page, page_size)).await;
    }

    if adapter == "zcode" {
        let base_dir = get_cli_base_dir_async(db.inner(), &cli_type).await;
        return get_zcode_projects(base_dir, page, page_size).await;
    }

    if adapter == "grok" {
        let base_dir = get_cli_base_dir_async(db.inner(), &cli_type).await;
        return run_session_blocking(move || get_grok_projects(&base_dir, page, page_size)).await;
    }

    if adapter == "pi" || adapter == "omp" {
        let base_dir = get_cli_base_dir_async(db.inner(), &cli_type).await;
        return run_session_blocking(move || {
            get_pi_family_projects(&base_dir, &adapter, page, page_size)
        })
        .await;
    }

    let base_dir = get_cli_base_dir_async(db.inner(), &cli_type).await;
    let projects_dir = cli_helpers::projects_dir(&base_dir, &adapter);

    // For Codex, we need special handling since sessions are not in project folders
    if adapter == "codex" {
        return run_session_blocking(move || get_codex_projects(projects_dir, page, page_size))
            .await;
    }

    // For Gemini, check if sessions are in hash directories with chats subfolder
    if adapter == "gemini" {
        return run_session_blocking(move || get_gemini_projects(projects_dir, page, page_size))
            .await;
    }

    run_session_blocking(move || {
        let mut projects = Vec::new();

        if projects_dir.exists() {
            if let Ok(entries) = std::fs::read_dir(&projects_dir) {
                for entry in entries.flatten() {
                    let path = entry.path();
                    if path.is_dir() {
                        let name = path
                            .file_name()
                            .and_then(|n| n.to_str())
                            .unwrap_or("")
                            .to_string();

                        if name.is_empty() || name.starts_with('.') {
                            continue;
                        }

                        // Count sessions and calculate size
                        let mut session_count = 0i64;
                        let mut total_size = 0i64;
                        let mut last_modified = 0f64;

                        if let Ok(sessions) = std::fs::read_dir(&path) {
                            for session in sessions.flatten() {
                                let session_path = session.path();
                                if session_path.is_file() {
                                    // Only count .jsonl files, exclude index and agent files
                                    let ext = session_path
                                        .extension()
                                        .and_then(|e| e.to_str())
                                        .unwrap_or("");
                                    if ext != "jsonl" {
                                        continue;
                                    }
                                    let stem = session_path
                                        .file_stem()
                                        .and_then(|s| s.to_str())
                                        .unwrap_or("");
                                    if stem == "sessions-index" || stem.starts_with("agent-") {
                                        continue;
                                    }

                                    session_count += 1;
                                    if let Ok(meta) = session_path.metadata() {
                                        total_size += meta.len() as i64;
                                        if let Ok(mtime) = meta.modified() {
                                            let secs = mtime
                                                .duration_since(std::time::UNIX_EPOCH)
                                                .map(|d| d.as_secs_f64())
                                                .unwrap_or(0.0);
                                            if secs > last_modified {
                                                last_modified = secs;
                                            }
                                        }
                                    }
                                }
                            }
                        }

                        let (display_name, full_path) = if adapter == "claude_code" {
                            // 优先读会话 JSONL 的真实 cwd；目录名解码只作兜底。
                            decode_claude_project_info(&name, &path)
                        } else {
                            (name.clone(), path.to_string_lossy().to_string())
                        };

                        projects.push(ProjectInfo {
                            name: name.clone(),
                            display_name,
                            full_path,
                            session_count,
                            total_size,
                            last_modified,
                        });
                    }
                }
            }
        }

        // Sort by last_modified descending
        projects.sort_by(|a, b| {
            b.last_modified
                .partial_cmp(&a.last_modified)
                .unwrap_or(std::cmp::Ordering::Equal)
        });

        let total = projects.len() as i64;
        let start = ((page - 1) * page_size) as usize;
        let items: Vec<_> = projects
            .into_iter()
            .skip(start)
            .take(page_size as usize)
            .collect();

        Ok(PaginatedProjects {
            items,
            total,
            page,
            page_size,
        })
    })
    .await
}

#[tauri::command]
pub async fn get_project_sessions(
    db: State<'_, SqlitePool>,
    cli_type: String,
    project_name: String,
    page: Option<i64>,
    page_size: Option<i64>,
) -> Result<PaginatedSessions> {
    let page = page.unwrap_or(1).max(1);
    let page_size = page_size.unwrap_or(20).clamp(1, 100);
    let adapter = session_adapter(db.inner(), &cli_type).await?;

    if adapter == "antigravity" {
        let base_dir = get_cli_base_dir_async(db.inner(), &cli_type).await;
        return get_antigravity_sessions(&base_dir, &project_name, page, page_size).await;
    }

    if adapter == "workbuddy" {
        let base_dir = get_cli_base_dir_async(db.inner(), &cli_type).await;
        return get_workbuddy_sessions(&base_dir, &project_name, page, page_size).await;
    }

    if adapter == "dsh" {
        let base_dir = get_cli_base_dir_async(db.inner(), &cli_type).await;
        let project_name = project_name.clone();
        return run_session_blocking(move || {
            get_dsh_sessions(&base_dir, &project_name, page, page_size)
        })
        .await;
    }

    if adapter == "opencode" {
        return get_opencode_sessions(&project_name, page, page_size).await;
    }

    // Special handling for kimi-code
    if adapter == "kimi_code" {
        let base_dir = get_cli_base_dir_async(db.inner(), &cli_type).await;
        let project_name = project_name.clone();
        return run_session_blocking(move || {
            get_kimi_sessions(&base_dir, &project_name, page, page_size)
        })
        .await;
    }

    // Special handling for zcode
    if adapter == "zcode" {
        let base_dir = get_cli_base_dir_async(db.inner(), &cli_type).await;
        return get_zcode_sessions(base_dir, project_name, page, page_size).await;
    }

    // Special handling for grok
    if adapter == "grok" {
        let base_dir = get_cli_base_dir_async(db.inner(), &cli_type).await;
        let project_name = project_name.clone();
        return run_session_blocking(move || {
            get_grok_sessions(&base_dir, &project_name, page, page_size)
        })
        .await;
    }

    if adapter == "pi" || adapter == "omp" {
        let base_dir = get_cli_base_dir_async(db.inner(), &cli_type).await;
        let project_name = project_name.clone();
        return run_session_blocking(move || {
            get_pi_family_sessions(&base_dir, &adapter, &project_name, page, page_size)
        })
        .await;
    }

    // Special handling for Codex
    if adapter == "codex" {
        return get_codex_sessions_async(db.inner(), &cli_type, &project_name, page, page_size)
            .await;
    }

    // Special handling for Gemini
    if adapter == "gemini" {
        return get_gemini_sessions_async(db.inner(), &cli_type, &project_name, page, page_size)
            .await;
    }

    // Claude Code default handling
    let base_dir = get_cli_base_dir_async(db.inner(), &cli_type).await;
    let project_dir = base_dir.join("projects").join(&project_name);

    run_session_blocking(move || {
        let mut sessions = Vec::new();

        if project_dir.exists() {
            if let Ok(entries) = std::fs::read_dir(&project_dir) {
                for entry in entries.flatten() {
                    let path = entry.path();
                    if path.is_file() {
                        // Only process .jsonl files
                        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
                        if ext != "jsonl" {
                            continue;
                        }

                        let session_id = path
                            .file_stem()
                            .and_then(|n| n.to_str())
                            .unwrap_or("")
                            .to_string();

                        // Skip empty, index files, and agent files
                        if session_id.is_empty()
                            || session_id == "sessions-index"
                            || session_id.starts_with("agent-")
                        {
                            continue;
                        }

                        let mut size = 0i64;
                        let mut mtime = 0f64;

                        if let Ok(meta) = path.metadata() {
                            size = meta.len() as i64;
                            if let Ok(mt) = meta.modified() {
                                mtime = mt
                                    .duration_since(std::time::UNIX_EPOCH)
                                    .map(|d| d.as_secs_f64())
                                    .unwrap_or(0.0);
                            }
                        }

                        // Try to read first message from JSONL (Claude Code uses JSONL format)
                        let (first_message, git_branch, summary) = parse_claude_session_info(&path);

                        sessions.push(SessionInfo {
                            session_id,
                            size,
                            mtime,
                            first_message,
                            git_branch,
                            summary,
                        });
                    }
                }
            }
        }

        // Sort by mtime descending
        sessions.sort_by(|a, b| {
            b.mtime
                .partial_cmp(&a.mtime)
                .unwrap_or(std::cmp::Ordering::Equal)
        });

        let total = sessions.len() as i64;
        let start = ((page - 1) * page_size) as usize;
        let items: Vec<_> = sessions
            .into_iter()
            .skip(start)
            .take(page_size as usize)
            .collect();

        Ok(PaginatedSessions {
            items,
            total,
            page,
            page_size,
        })
    })
    .await
}

#[tauri::command]
pub async fn get_session_messages(
    db: State<'_, SqlitePool>,
    cli_type: String,
    project_name: String,
    session_id: String,
) -> Result<Vec<SessionMessage>> {
    let adapter = session_adapter(db.inner(), &cli_type).await?;
    if adapter == "antigravity" {
        let base_dir = get_cli_base_dir_async(db.inner(), &cli_type).await;
        return get_antigravity_messages(&base_dir, &session_id).await;
    }

    if adapter == "workbuddy" {
        let base_dir = get_cli_base_dir_async(db.inner(), &cli_type).await;
        let project_name = project_name.clone();
        let session_id = session_id.clone();
        return run_session_blocking(move || {
            get_workbuddy_messages(&base_dir, &project_name, &session_id)
        })
        .await;
    }

    if adapter == "dsh" {
        let base_dir = get_cli_base_dir_async(db.inner(), &cli_type).await;
        let project_name = project_name.clone();
        let session_id = session_id.clone();
        return run_session_blocking(move || {
            get_dsh_messages(&base_dir, &project_name, &session_id)
        })
        .await;
    }

    if adapter == "opencode" {
        return get_opencode_messages(&project_name, &session_id).await;
    }

    // Special handling for kimi-code
    if adapter == "kimi_code" {
        let base_dir = get_cli_base_dir_async(db.inner(), &cli_type).await;
        let project_name = project_name.clone();
        let session_id = session_id.clone();
        return run_session_blocking(move || {
            get_kimi_messages(&base_dir, &project_name, &session_id)
        })
        .await;
    }

    // Special handling for zcode
    if adapter == "zcode" {
        let base_dir = get_cli_base_dir_async(db.inner(), &cli_type).await;
        let session_id = session_id.clone();
        return run_session_blocking(move || get_zcode_messages(&base_dir, &session_id)).await;
    }

    // Special handling for grok
    if adapter == "grok" {
        let base_dir = get_cli_base_dir_async(db.inner(), &cli_type).await;
        let project_name = project_name.clone();
        let session_id = session_id.clone();
        return run_session_blocking(move || {
            get_grok_messages(&base_dir, &project_name, &session_id)
        })
        .await;
    }

    if adapter == "pi" || adapter == "omp" {
        let base_dir = get_cli_base_dir_async(db.inner(), &cli_type).await;
        let project_name = project_name.clone();
        let session_id = session_id.clone();
        return run_session_blocking(move || {
            get_pi_family_messages(&base_dir, &adapter, &project_name, &session_id)
        })
        .await;
    }

    // Special handling for Codex JSONL format
    if adapter == "codex" {
        return get_codex_messages_async(db.inner(), &cli_type, &session_id).await;
    }

    let base_dir = get_cli_base_dir_async(db.inner(), &cli_type).await;
    let session_file =
        cli_helpers::session_file_path(&base_dir, &adapter, &project_name, &session_id);

    run_session_blocking(move || get_session_messages_from_file(&adapter, session_file)).await
}

#[tauri::command]
pub async fn delete_session(
    db: State<'_, SqlitePool>,
    cli_type: String,
    project_name: String,
    session_id: String,
) -> Result<()> {
    let adapter = session_adapter(db.inner(), &cli_type).await?;
    if adapter == "antigravity" {
        return Err(crate::tr!("err.session.antigravity_readonly_session"));
    }

    if adapter == "workbuddy" {
        return Err(crate::tr!("err.session.workbuddy_readonly_session"));
    }

    if adapter == "dsh" {
        return Err(crate::tr!("err.session.dsh_readonly_session"));
    }

    if adapter == "opencode" {
        return Err(crate::tr!("err.session.opencode_readonly_session"));
    }

    if adapter == "zcode" {
        return Err(crate::tr!("err.session.zcode_readonly_session"));
    }

    let base_dir = get_cli_base_dir_async(db.inner(), &cli_type).await;

    // Special handling for grok - 删除整个会话目录
    if adapter == "grok" {
        let project_name = project_name.clone();
        let session_id = session_id.clone();
        return run_session_blocking(move || {
            let session_dir = base_dir
                .join("sessions")
                .join(&project_name)
                .join(&session_id);
            if !session_dir.exists() {
                return Err(crate::tr!("err.session.directory_not_found", session_id));
            }
            std::fs::remove_dir_all(&session_dir)
                .map_err(|e| crate::tr!("err.session.delete_failed", e))?;
            Ok(())
        })
        .await;
    }

    if adapter == "pi" || adapter == "omp" {
        let project_name = project_name.clone();
        let session_id = session_id.clone();
        return run_session_blocking(move || {
            delete_pi_family_session(&base_dir, &adapter, &project_name, &session_id)
        })
        .await;
    }

    // Special handling for kimi-code - 删除整个会话目录
    if adapter == "kimi_code" {
        let project_name = project_name.clone();
        let session_id = session_id.clone();
        return run_session_blocking(move || {
            let entries = read_kimi_session_index(&base_dir);
            let session_dir = entries
                .into_iter()
                .find(|(id, _, work_dir)| *id == session_id && *work_dir == project_name)
                .map(|(_, dir, _)| dir);
            let Some(session_dir) = session_dir else {
                return Err(crate::tr!("err.session.directory_not_found", session_id));
            };
            if !session_dir.exists() {
                return Err(crate::tr!(
                    "err.session.directory_not_found",
                    session_dir.display()
                ));
            }
            std::fs::remove_dir_all(&session_dir)
                .map_err(|e| crate::tr!("err.session.delete_failed", e))?;
            Ok(())
        })
        .await;
    }

    // Special handling for Codex - need to search recursively
    if adapter == "codex" {
        let sessions_dir = base_dir.join("sessions");
        return run_session_blocking(move || {
            use walkdir::WalkDir;

            for entry in WalkDir::new(&sessions_dir)
                .follow_links(false)
                .into_iter()
                .filter_map(|e| e.ok())
            {
                let path = entry.path();
                if path.is_file() {
                    if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
                        if stem == session_id {
                            // Verify the cwd matches project_name
                            if let Some(cwd) = extract_codex_cwd(path) {
                                if cwd == project_name {
                                    std::fs::remove_file(path)
                                        .map_err(|e| crate::tr!("err.session.delete_failed", e))?;
                                    return Ok(());
                                }
                            }
                        }
                    }
                }
            }
            Err(crate::tr!("err.session.file_not_found_plain"))
        })
        .await;
    }

    let session_file =
        cli_helpers::session_file_path(&base_dir, &adapter, &project_name, &session_id);

    if tokio::fs::metadata(&session_file).await.is_err() {
        return Err(crate::tr!(
            "err.session.file_not_found",
            session_file.display()
        ));
    }

    tokio::fs::remove_file(&session_file)
        .await
        .map_err(|e| crate::tr!("err.session.delete_named_failed", session_file.display(), e))?;

    Ok(())
}

#[tauri::command]
pub async fn delete_project(
    db: State<'_, SqlitePool>,
    cli_type: String,
    project_name: String,
) -> Result<()> {
    let adapter = session_adapter(db.inner(), &cli_type).await?;
    if adapter == "antigravity" {
        return Err(crate::tr!("err.session.antigravity_readonly_project"));
    }

    if adapter == "workbuddy" {
        return Err(crate::tr!("err.session.workbuddy_readonly_project"));
    }

    if adapter == "dsh" {
        return Err(crate::tr!("err.session.dsh_readonly_project"));
    }

    if adapter == "opencode" {
        return Err(crate::tr!("err.session.opencode_readonly_project"));
    }

    if adapter == "zcode" {
        return Err(crate::tr!("err.session.zcode_readonly_project"));
    }

    let base_dir = get_cli_base_dir_async(db.inner(), &cli_type).await;

    // Special handling for grok - 删除该 cwd 分组下的所有会话
    if adapter == "grok" {
        let project_name = project_name.clone();
        return run_session_blocking(move || {
            let project_dir = base_dir.join("sessions").join(&project_name);
            if project_dir.exists() {
                let _ = std::fs::remove_dir_all(&project_dir);
            }
            Ok(())
        })
        .await;
    }

    if adapter == "pi" || adapter == "omp" {
        let project_name = project_name.clone();
        return run_session_blocking(move || {
            delete_pi_family_project(&base_dir, &adapter, &project_name)
        })
        .await;
    }

    // Special handling for kimi-code - 删除该 workDir 下的所有会话目录
    if adapter == "kimi_code" {
        let project_name = project_name.clone();
        return run_session_blocking(move || {
            let entries = read_kimi_session_index(&base_dir);
            for (_, session_dir, work_dir) in &entries {
                if work_dir == &project_name && session_dir.exists() {
                    let _ = std::fs::remove_dir_all(session_dir);
                }
            }
            Ok(())
        })
        .await;
    }

    if adapter == "codex" {
        // For Codex, delete all session files matching the project cwd
        let sessions_dir = base_dir.join("sessions");
        return run_session_blocking(move || {
            use walkdir::WalkDir;

            if sessions_dir.exists() {
                // Use WalkDir to recursively search all subdirectories
                for entry in WalkDir::new(&sessions_dir)
                    .follow_links(false)
                    .into_iter()
                    .filter_map(|e| e.ok())
                {
                    let path = entry.path();
                    if path.is_file() {
                        let filename = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
                        if filename.starts_with("rollout-") && filename.ends_with(".jsonl") {
                            if let Some(cwd) = extract_codex_cwd(path) {
                                if cwd == project_name {
                                    let _ = std::fs::remove_file(path);
                                }
                            }
                        }
                    }
                }
            }
            Ok(())
        })
        .await;
    }

    // For Claude Code and Gemini, delete the project directory
    let project_dir = cli_helpers::project_dir(&base_dir, &adapter, &project_name);

    tokio::fs::remove_dir_all(&project_dir)
        .await
        .map_err(|e| crate::tr!("err.session.delete_project_failed", e))?;

    Ok(())
}

#[cfg(test)]
mod dsh_session_tests {
    use super::*;

    #[test]
    fn parses_session_file_versions() {
        assert_eq!(dsh_session_version("session.jsonl"), Some((0, false)));
        assert_eq!(dsh_session_version("session.v1.jsonl"), Some((1, false)));
        assert_eq!(
            dsh_session_version("session.v3.jsonl.zstd"),
            Some((3, true))
        );
        assert_eq!(dsh_session_version("other.jsonl"), None);
    }

    #[test]
    fn parses_user_and_assistant_messages() {
        let user = r#"{"type":"user/message","time":1700000000000,"data":{"role":"user","content":"hello"}}"#;
        let message = dsh_event_message(user).expect("user message");
        assert_eq!(message.role, "user");
        assert_eq!(message.content, "hello");
        assert_eq!(message.timestamp, Some(1700000000));

        let assistant = r#"{"type":"assistant/message","time":1700000001000,"data":{"message":{"role":"assistant","content":[{"type":"text","text":"hi"},{"type":"thinking","thinking":"plan"}]}}}"#;
        let message = dsh_event_message(assistant).expect("assistant message");
        assert_eq!(message.role, "assistant");
        assert!(message.content.contains("hi"));
        assert!(message.content.contains("plan"));
    }

    #[test]
    fn splits_assistant_reasoning_and_text() {
        let line = r#"{"type":"assistant/message","time":1700000001000,"data":{"message":{"role":"assistant","content":[{"type":"reasoning","text":"plan"},{"type":"text","text":"hi"},{"type":"tool-call","name":"read_file","arguments":"{}"}]}}}"#;
        let messages = dsh_event_messages(line);
        assert_eq!(messages.len(), 2);
        assert!(messages[0].content.contains("plan"));
        assert_eq!(messages[1].content, "hi");
    }

    #[test]
    fn parses_tool_events() {
        let call =
            r#"{"type":"tool/call","data":{"name":"read_file","arguments":"{\"path\":\"a\"}"}}"#;
        let message = dsh_event_message(call).expect("tool call");
        assert_eq!(message.role, "assistant");
        assert!(message.content.contains("read_file"));

        let result =
            r#"{"type":"tool/result","data":{"message":{"role":"tool","content":"done"}}}"#;
        let message = dsh_event_message(result).expect("tool result");
        assert_eq!(message.role, "user");
        assert!(message.content.contains("done"));
    }

    #[test]
    fn extracts_first_user_message() {
        let text = r#"{"version":3,"id":"s1","cwd":"/work"}
{"type":"user/message","data":{"content":[{"type":"text","text":"first question"}]}}
{"type":"assistant/message","data":{"message":{"content":"answer"}}}"#;
        assert_eq!(dsh_first_user_message(text), "first question");
    }

    #[test]
    fn keeps_injected_user_messages_and_prefers_human_title() {
        let synthetic = r#"{"type":"user/message","data":{"content":"skill catalog","source":{"kind":"skill"}}}"#;
        let message = dsh_event_message(synthetic).expect("injected user message");
        assert_eq!(message.role, "user");
        assert_eq!(message.display_content(), "skill catalog");

        let text = r#"{"version":4,"id":"s1","cwd":"/work"}
{"type":"user/message","data":{"content":"skill catalog","source":{"kind":"skill"}}}
{"type":"user/message","data":{"content":"real prompt","source":{"kind":"user"}}}"#;
        assert_eq!(dsh_first_user_message(text), "real prompt");

        let only_injected = r#"{"version":4,"id":"s1","cwd":"/work"}
{"type":"user/message","data":{"content":"skill catalog","source":{"kind":"skill"}}}"#;
        assert_eq!(dsh_first_user_message(only_injected), "skill catalog");
    }

    #[test]
    fn reads_latest_session_title() {
        let text = r#"{"version":4,"id":"s1","cwd":"/work"}
{"type":"session/title","data":{"title":"First title","messageSeqs":[],"source":{"kind":"fallback"}}}
{"type":"session/title","data":{"title":"Latest title","messageSeqs":[],"source":{"kind":"user"}}}"#;
        assert_eq!(dsh_session_title(text).as_deref(), Some("Latest title"));
    }

    #[test]
    fn marks_reasoning_blocks_as_thinking() {
        let content = serde_json::json!([
            { "type": "reasoning", "text": "plan" },
            { "type": "text", "text": "answer" }
        ]);
        let text = dsh_content_text(&content);
        assert!(text.contains("answer"));
        assert!(text.contains(&crate::tr!("session.thinking", "plan")));
    }

    #[test]
    fn reads_concatenated_zstd_frames() {
        let dir = std::env::temp_dir().join(format!("ccg-dsh-zstd-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("session.v4.jsonl.zstd");
        let header = "{\"type\":\"session\",\"version\":4,\"id\":\"s1\",\"createdAt\":1700000000000,\"cwd\":\"/work\"}\n";
        let event = "{\"type\":\"user/message\",\"time\":1700000000000,\"data\":{\"role\":\"user\",\"content\":\"hello\",\"source\":{\"kind\":\"user\"}}}\n";
        let mut bytes = zstd::encode_all(header.as_bytes(), 0).unwrap();
        bytes.extend(zstd::encode_all(event.as_bytes(), 0).unwrap());
        std::fs::write(&path, bytes).unwrap();

        let text = dsh_read_session_text(&path).unwrap();
        assert!(text.contains("\"type\":\"session\""));
        assert!(text.contains("hello"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn selects_newest_session_file() {
        let dir = std::env::temp_dir().join(format!("ccg-dsh-version-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("session.v3.jsonl"), "").unwrap();
        std::fs::write(dir.join("session.v4.jsonl"), "").unwrap();
        assert_eq!(
            dsh_session_file(&dir)
                .unwrap()
                .file_name()
                .unwrap()
                .to_string_lossy(),
            "session.v4.jsonl"
        );

        std::fs::write(dir.join("session.v4.jsonl.zstd"), "").unwrap();
        assert_eq!(
            dsh_session_file(&dir)
                .unwrap()
                .file_name()
                .unwrap()
                .to_string_lossy(),
            "session.v4.jsonl.zstd"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn claude_project_reads_real_cwd_instead_of_decoding_name() {
        let dir =
            std::env::temp_dir().join(format!("ccg-claude-project-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let cwd = format!(
            "{}{}新建文件夹",
            std::env::temp_dir().display(),
            std::path::MAIN_SEPARATOR
        );
        let line = serde_json::json!({
            "type": "user",
            "message": { "role": "user", "content": "hi" },
            "cwd": cwd,
        })
        .to_string();
        std::fs::write(dir.join("session.jsonl"), line).unwrap();

        assert_eq!(claude_project_cwd(&dir).as_deref(), Some(cwd.as_str()));
        let (display_name, full_path) =
            decode_claude_project_info("C--Users-mos-Desktop------", &dir);
        assert_eq!(display_name, "新建文件夹");
        assert_eq!(full_path, cwd);

        let _ = std::fs::remove_dir_all(&dir);
    }

    async fn opencode_test_connection() -> SqliteConnection {
        let mut connection = SqliteConnection::connect("sqlite::memory:")
            .await
            .expect("in-memory sqlite");

        sqlx::query(
            "CREATE TABLE project (id TEXT PRIMARY KEY, worktree TEXT, name TEXT, time_updated INTEGER)",
        )
        .execute(&mut connection)
        .await
        .unwrap();
        sqlx::query(
            r#"
            CREATE TABLE session_v2 (
                id TEXT PRIMARY KEY,
                project_id TEXT NOT NULL,
                parent_id TEXT,
                title TEXT,
                time_created INTEGER,
                time_updated INTEGER,
                time_archived INTEGER
            )
            "#,
        )
        .execute(&mut connection)
        .await
        .unwrap();
        sqlx::query(
            r#"
            CREATE TABLE session_message (
                id TEXT PRIMARY KEY,
                session_id TEXT NOT NULL,
                type TEXT NOT NULL,
                seq INTEGER NOT NULL,
                time_created INTEGER,
                time_updated INTEGER,
                data TEXT NOT NULL
            )
            "#,
        )
        .execute(&mut connection)
        .await
        .unwrap();

        connection
    }

    #[tokio::test]
    async fn reads_opencode_v2_sessions_and_messages() {
        let mut connection = opencode_test_connection().await;
        sqlx::query(
            "INSERT INTO project (id, worktree, name, time_updated) VALUES ('p1', '/work', 'Work', 1700000000000)",
        )
        .execute(&mut connection)
        .await
        .unwrap();
        sqlx::query(
            r#"
            INSERT INTO session_v2
                (id, project_id, parent_id, title, time_created, time_updated, time_archived)
            VALUES
                ('s1', 'p1', NULL, 'V2 title', 1700000000000, 1700000002000, NULL)
            "#,
        )
        .execute(&mut connection)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO session_message (id, session_id, type, seq, time_created, time_updated, data) VALUES ('m1', 's1', 'user', 1, 1700000000000, 1700000000000, ?)",
        )
        .bind(
            r#"{"time":{"created":1700000000000},"text":"[Image 1] hello v2","files":[{"mime":"image/png","data":"abc","name":"x.png"}]}"#,
        )
        .execute(&mut connection)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO session_message (id, session_id, type, seq, time_created, time_updated, data) VALUES ('m2', 's1', 'assistant', 2, 1700000001000, 1700000001000, ?)",
        )
        .bind(
            r#"{"time":{"created":1700000001000},"content":[{"type":"reasoning","text":"think"},{"type":"text","text":"hi"},{"type":"tool","name":"shell","state":{"input":{"command":"ls"},"content":[{"type":"text","text":"file.txt"}]}}]}"#,
        )
        .execute(&mut connection)
        .await
        .unwrap();

        let projects = query_opencode_projects(&mut connection, 1, 20)
            .await
            .expect("projects");
        assert_eq!(projects.total, 1);
        assert_eq!(projects.items[0].session_count, 1);
        assert!(projects.items[0].total_size > 0);

        let sessions = query_opencode_sessions(&mut connection, "p1", 1, 20)
            .await
            .expect("sessions");
        assert_eq!(sessions.total, 1);
        assert_eq!(sessions.items[0].first_message, "hello v2");
        assert_eq!(sessions.items[0].summary, "V2 title");

        let messages = query_opencode_messages(&mut connection, "p1", "s1")
            .await
            .expect("messages");
        assert_eq!(messages.len(), 4);
        assert_eq!(messages[0].role, "user");
        assert!(messages[0].content.contains("hello v2"));
        assert!(messages[0]
            .content
            .contains("![image](data:image/png;base64,abc)"));
        assert_eq!(messages[1].role, "assistant");
        assert!(messages[1].content.contains("think"));
        assert_eq!(messages[2].role, "assistant");
        assert_eq!(messages[2].content, "hi");
        assert_eq!(messages[3].role, "assistant");
        assert!(messages[3].content.contains("shell"));
        assert!(messages[3].content.contains("file.txt"));
    }
}

#[cfg(test)]
mod kimi_session_tests {
    use super::*;

    #[test]
    fn parses_prompt_assistant_tool_call_and_result() {
        let wire = r#"{"type":"turn.prompt","input":[{"type":"text","text":"check the repo"}],"time":1000}
{"type":"context.append_message","message":{"role":"user","content":[{"type":"text","text":"check the repo"}],"toolCalls":[]},"time":1002}
{"type":"context.append_loop_event","event":{"type":"step.begin","uuid":"step-1"},"time":1003}
{"type":"context.append_loop_event","event":{"type":"content.part","stepUuid":"step-1","part":{"type":"think","think":"look around"}},"time":1004}
{"type":"context.append_loop_event","event":{"type":"content.part","stepUuid":"step-1","part":{"type":"text","text":"I will inspect it."}},"time":1005}
{"type":"context.append_loop_event","event":{"type":"tool.call","stepUuid":"step-1","toolCallId":"call-1","name":"Bash","args":{"command":"ls"}},"time":1006}
{"type":"context.append_loop_event","event":{"type":"step.end","uuid":"step-1","finishReason":"tool_use"},"time":1007}
{"type":"context.append_loop_event","event":{"type":"tool.result","toolCallId":"call-1","result":{"output":[{"type":"text","text":"a.txt"},{"type":"text","text":"b.txt"}]}},"time":1008}"#;

        let messages = parse_kimi_wire_jsonl(wire).expect("messages");
        assert_eq!(messages.len(), 4);
        assert_eq!(messages[0].role, "user");
        assert_eq!(messages[0].content, "check the repo");
        assert_eq!(messages[1].role, "assistant");
        assert!(messages[1].content.contains("look around"));
        assert_eq!(messages[2].role, "assistant");
        assert!(messages[2].content.contains("I will inspect it."));
        assert!(messages[2].content.contains("Bash"));
        assert!(messages[2].content.contains("\"command\": \"ls\""));
        assert_eq!(messages[3].role, "user");
        assert!(messages[3].content.contains("a.txt"));
        assert!(messages[3].content.contains("b.txt"));
    }

    #[test]
    fn session_size_includes_nested_agent_files() {
        let dir =
            std::env::temp_dir().join(format!("ccg-kimi-session-size-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("agents").join("main")).unwrap();
        std::fs::write(dir.join("state.json"), b"1234").unwrap();
        std::fs::write(
            dir.join("agents").join("main").join("wire.jsonl"),
            b"123456",
        )
        .unwrap();

        assert_eq!(kimi_session_size(&dir), 10);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn first_message_uses_first_prompt() {
        let dir =
            std::env::temp_dir().join(format!("ccg-kimi-first-message-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("agents").join("main")).unwrap();
        let wire = r#"{"type":"turn.prompt","input":[{"type":"text","text":"first prompt"}],"time":1000}
{"type":"turn.prompt","input":[{"type":"text","text":"second prompt"}],"time":2000}"#;
        std::fs::write(dir.join("agents").join("main").join("wire.jsonl"), wire).unwrap();

        assert_eq!(kimi_first_user_message(&dir), "first prompt");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn marks_injected_origin_and_skips_it_for_title() {
        let dir =
            std::env::temp_dir().join(format!("ccg-kimi-injected-origin-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("agents").join("main")).unwrap();
        let wire = r#"{"type":"context.append_message","message":{"role":"user","content":[{"type":"text","text":"<system-reminder>noise</system-reminder>"}],"origin":{"kind":"injection"}},"time":1000}
{"type":"turn.prompt","input":[{"type":"text","text":"real prompt"}],"time":2000}"#;
        std::fs::write(dir.join("agents").join("main").join("wire.jsonl"), wire).unwrap();

        let messages = parse_kimi_wire_jsonl(wire).expect("messages");
        assert_eq!(messages.len(), 2);
        assert!(messages[0].is_injected());
        assert_eq!(messages[1].content, "real prompt");
        assert_eq!(kimi_first_user_message(&dir), "real prompt");

        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod pi_family_session_tests {
    use super::*;

    fn write_sample_session(dir: &std::path::Path, filename: &str, id: &str, cwd: &str, prompt: &str) {
        std::fs::create_dir_all(dir).unwrap();
        let content = format!(
            "{}\n{}\n",
            serde_json::json!({
                "type": "session",
                "version": 3,
                "id": id,
                "timestamp": "2026-01-01T00:00:00Z",
                "cwd": cwd
            }),
            serde_json::json!({
                "type": "message",
                "id": "m1",
                "parentId": null,
                "timestamp": "2026-01-01T00:00:01Z",
                "message": { "role": "user", "content": prompt }
            })
        );
        std::fs::write(dir.join(filename), content).unwrap();
    }

    #[test]
    fn omp_aggregates_default_and_named_profile_sessions() {
        let root = std::env::temp_dir().join(format!("ccg-omp-sessions-{}", uuid::Uuid::new_v4()));
        let default_proj = root.join("agent").join("sessions").join("--repo--");
        let work_proj = root
            .join("profiles")
            .join("work")
            .join("agent")
            .join("sessions")
            .join("--repo--");
        let alt_proj = root
            .join("profiles")
            .join("alt")
            .join("agent")
            .join("sessions")
            .join("--other--");

        write_sample_session(
            &default_proj,
            "2026-01-01_s1.jsonl",
            "s1",
            "/repo",
            "from default",
        );
        write_sample_session(
            &work_proj,
            "2026-01-02_s2.jsonl",
            "s2",
            "/repo",
            "from work profile",
        );
        write_sample_session(
            &alt_proj,
            "2026-01-03_s3.jsonl",
            "s3",
            "/other",
            "from alt profile",
        );

        let projects = get_pi_family_projects(&root, "omp", 1, 20).expect("omp projects");
        assert_eq!(projects.total, 2);
        let repo_project = projects
            .items
            .iter()
            .find(|project| project.name == "--repo--")
            .expect("merged repo project");
        assert_eq!(repo_project.session_count, 2);

        let repo_sessions =
            get_pi_family_sessions(&root, "omp", "--repo--", 1, 20).expect("omp sessions");
        assert_eq!(repo_sessions.total, 2);

        let msgs = get_pi_family_messages(&root, "omp", "--repo--", "2026-01-02_s2")
            .expect("messages from work profile");
        assert_eq!(msgs.len(), 1);
        assert_eq!(msgs[0].content, "from work profile");

        delete_pi_family_project(&root, "omp", "--repo--").expect("delete merged project");
        assert!(!default_proj.exists());
        assert!(!work_proj.exists());
        assert!(alt_proj.exists());

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn pi_uses_direct_sessions_dir_under_agent_config_dir() {
        let root = std::env::temp_dir().join(format!("ccg-pi-sessions-{}", uuid::Uuid::new_v4()));
        let proj = root.join("sessions").join("--app--");
        write_sample_session(&proj, "2026-01-01_s1.jsonl", "s1", "/app", "pi prompt");

        let projects = get_pi_family_projects(&root, "pi", 1, 20).expect("pi projects");
        assert_eq!(projects.total, 1);
        assert_eq!(projects.items[0].name, "--app--");

        let msgs =
            get_pi_family_messages(&root, "pi", "--app--", "s1").expect("pi messages by uuid");
        assert_eq!(msgs[0].content, "pi prompt");

        let _ = std::fs::remove_dir_all(&root);
    }
}

#[cfg(test)]
mod grok_session_tests {
    use super::*;

    #[test]
    fn keeps_synthetic_messages_and_prefers_human_title() {
        let dir =
            std::env::temp_dir().join(format!("ccg-grok-synthetic-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let content = r#"{"type":"user","content":[{"type":"text","text":"skill catalog"}],"synthetic_reason":"skill"}
{"type":"user","content":[{"type":"text","text":"<user_info>\nenv\n</user_info>\n<rules>\nrules\n</rules>"}]}
{"type":"user","content":[{"type":"text","text":"<user_query>\nreal prompt\n</user_query>"}]}"#;
        std::fs::write(dir.join("chat_history.jsonl"), content).unwrap();

        let messages = parse_grok_chat_history(content).expect("messages");
        assert_eq!(messages.len(), 3);
        assert_eq!(messages[0].role, "user");
        assert_eq!(messages[0].display_content(), "skill catalog");
        assert!(messages[1].is_injected());
        assert_eq!(messages[2].display_content(), "real prompt");
        assert_eq!(grok_first_user_message(&dir), "real prompt");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn parses_reasoning_and_tool_result_images() {
        let content = r#"{"type":"reasoning","summary":[{"type":"summary_text","text":"think"}]}
{"type":"tool_result","tool_call_id":"call-1","content":"read","images":[{"type":"image","url":"data:image/png;base64,abc"}]}"#;
        let messages = parse_grok_chat_history(content).expect("messages");
        assert_eq!(messages.len(), 2);
        assert_eq!(messages[0].role, "assistant");
        assert!(messages[0].content.contains("think"));
        assert_eq!(messages[1].role, "user");
        assert!(messages[1].content.contains("read"));
        assert!(messages[1]
            .content
            .contains("![image](data:image/png;base64,abc)"));
    }
}

#[cfg(test)]
mod zcode_session_tests {
    use super::*;

    #[test]
    fn keeps_system_reminder_but_prefers_real_user_for_title() {
        let content = r#"{"startedAt":"2026-01-01T00:00:00Z","request":{"body":{"input":[{"role":"user","content":[{"type":"input_text","text":"<system-reminder>noise</system-reminder>"}]},{"role":"user","content":"real prompt"}]}},"response":{"text":"ok"}}"#;

        let messages = parse_zcode_rollout(content).expect("messages");
        assert!(messages
            .iter()
            .any(|message| message.display_content().starts_with("<system-reminder>")));
        assert!(messages
            .iter()
            .any(|message| message.content == "real prompt"));
    }
}

#[cfg(test)]
mod claude_session_tests {
    use super::*;

    #[test]
    fn includes_attachment_rendered_messages() {
        let content = r#"{"type":"user","message":{"role":"user","content":"hi"}}
{"type":"attachment","renderedRole":"system","rendered":[{"content":"<system-reminder>env</system-reminder>"}]}
{"type":"assistant","message":{"role":"assistant","content":[{"type":"text","text":"hello"}]}}"#;
        let messages = parse_claude_jsonl(content).expect("messages");
        assert_eq!(messages.len(), 3);
        assert_eq!(messages[0].role, "user");
        assert_eq!(messages[1].role, "user");
        assert!(messages[1].display_content().contains("env"));
        assert_eq!(messages[2].role, "assistant");
    }

    #[test]
    fn renders_base64_image_and_removes_image_marker() {
        let content = r#"{"type":"user","message":{"role":"user","content":[{"type":"text","text":"[Image #1] now"},{"type":"image","source":{"type":"base64","media_type":"image/png","data":"abc"}}]}}
{"type":"user","isMeta":true,"turnCompanion":true,"message":{"role":"user","content":[{"type":"text","text":"[Image: source: C:\\tmp\\x.png]"}]}}"#;
        let messages = parse_claude_jsonl(content).expect("messages");
        assert_eq!(messages.len(), 1);
        let content = messages[0].display_content();
        assert!(content.contains("![image](data:image/png;base64,abc)"));
        assert!(content.contains("now"));
        assert!(!content.contains("[Image #1]"));
        assert!(!content.contains("[Image: source:"));
    }
}

#[cfg(test)]
mod codex_session_tests {
    use super::*;

    #[test]
    fn first_message_prefers_real_prompt_over_injected_context() {
        let dir = std::env::temp_dir().join(format!("ccg-codex-title-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("session.jsonl");
        let content = r##"{"type":"response_item","payload":{"type":"message","role":"developer","content":[{"type":"input_text","text":"<skills_instructions>skills</skills_instructions>"}]}}
{"type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"# AGENTS.md instructions\n\n<INSTRUCTIONS>rules</INSTRUCTIONS>"}]}}
{"type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"<image name=[image #1] path=\"D:\\tmp\\shot.png\">\n\n</image>\n\nreal prompt"}]}}"##;
        std::fs::write(&path, content).unwrap();
        assert_eq!(codex_first_user_message(&path), "real prompt");

        let only_injected = r##"{"type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"# AGENTS.md instructions\n\n<INSTRUCTIONS>rules</INSTRUCTIONS>"}]}}"##;
        std::fs::write(&path, only_injected).unwrap();
        assert!(codex_first_user_message(&path).starts_with("# AGENTS.md instructions"));

        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod antigravity_session_tests {
    use super::*;

    #[test]
    fn decodes_file_uris_for_windows_and_unix() {
        assert_eq!(
            antigravity_decode_file_uri("file:///d%3A/my-develop/project/ccg-gateway/"),
            Some("d:/my-develop/project/ccg-gateway".to_string())
        );
        assert_eq!(
            antigravity_decode_file_uri("file:///Users/dev/my%20app/"),
            Some("/Users/dev/my app".to_string())
        );
        assert_eq!(
            antigravity_decode_file_uri("C:/Users/mos/shot.png"),
            Some("C:/Users/mos/shot.png".to_string())
        );
    }

    #[test]
    fn parses_antigravity_timestamps() {
        let space_ts = antigravity_parse_timestamp_i64("2026-11-20 22:11:03.6307115+00:00");
        let rfc_ts = antigravity_parse_timestamp_i64("2026-11-20T22:11:03Z");
        assert!(space_ts.is_some());
        assert_eq!(space_ts, rfc_ts);
    }

    #[test]
    fn parses_transcript_events_and_marks_injected() {
        let content = concat!(
            r#"{"step_index":0,"source":"USER_EXPLICIT","type":"USER_INPUT","created_at":"2026-12-09T11:13:30Z","content":"<USER_REQUEST>\nHello Antigravity\n</USER_REQUEST>\n<ADDITIONAL_METADATA>\nnow\n</ADDITIONAL_METADATA>","media":[{"mime_type":"image/png","uri":"file:///C:/tmp/shot.png"}]}"#,
            "\n",
            r#"{"step_index":1,"source":"MODEL","type":"PLANNER_RESPONSE","created_at":"2026-12-09T11:13:31Z","thinking":"Plan first","content":"Working on it","tool_calls":[{"name":"read_file","args":{"Path":"\"C:\\\\tmp\\\\a.txt\"","StartLine":"1"}}]}"#,
            "\n",
            r#"{"step_index":2,"source":"MODEL","type":"GENERIC","created_at":"2026-12-09T11:13:32Z","content":"Created At: 2026-12-09T19:13:32+08:00\nCompleted At: 2026-12-09T19:13:33+08:00\nfile body"}"#,
            "\n",
            r#"{"step_index":3,"source":"SYSTEM","type":"SYSTEM_MESSAGE","created_at":"2026-12-09T11:13:34Z","content":"internal notice"}"#,
            "\n",
            r#"{"step_index":4,"source":"SYSTEM","type":"ERROR_MESSAGE","created_at":"2026-12-09T11:13:35Z","error":"API error (attempt 1)"}"#,
            "\n"
        );
        let messages = parse_antigravity_transcript(content);
        assert_eq!(messages.len(), 7);
        assert_eq!(messages[0].role, "user");
        assert!(messages[0].content.contains("Hello Antigravity"));
        assert!(!messages[0].content.contains("<ADDITIONAL_METADATA>"));
        assert!(messages[0].content.contains("<image path=\"C:/tmp/shot.png\" />"));
        assert_eq!(messages[1].role, "assistant");
        assert!(messages[1].content.contains("Plan first"));
        assert_eq!(messages[2].role, "assistant");
        assert_eq!(messages[2].content, "Working on it");
        assert_eq!(messages[3].role, "assistant");
        assert!(messages[3].content.contains("read_file"));
        assert!(messages[3].content.contains("\"StartLine\": 1"));
        assert_eq!(messages[4].role, "user");
        assert!(messages[4].content.contains("file body"));
        assert!(!messages[4].content.contains("Created At:"));
        assert!(messages[5].is_injected());
        assert!(messages[6].is_injected());
    }

    #[tokio::test]
    async fn lists_projects_sessions_and_messages_from_sqlite_and_brain() {
        let dir = std::env::temp_dir().join(format!(
            "ccg-antigravity-session-test-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let app_dir = dir.join("antigravity");
        let projects_dir = dir.join("config").join("projects");
        let logs_dir = app_dir
            .join("brain")
            .join("conv-1")
            .join(".system_generated")
            .join("logs");
        std::fs::create_dir_all(&projects_dir).unwrap();
        std::fs::create_dir_all(&logs_dir).unwrap();

        std::fs::write(
            projects_dir.join("proj-1.json"),
            r#"{"id":"proj-1","name":"ccg-gateway","projectResources":{"resources":[{"gitFolder":{"folderUri":"file:///d%3A/dev/ccg-gateway"}}]}}"#,
        )
        .unwrap();
        std::fs::write(
            logs_dir.join("transcript_full.jsonl"),
            r#"{"step_index":0,"source":"USER_EXPLICIT","type":"USER_INPUT","created_at":"2026-12-09T11:13:30Z","content":"<USER_REQUEST>\nCheck adapter\n</USER_REQUEST>"}"#,
        )
        .unwrap();

        let db_path = app_dir.join("conversation_summaries.db");
        let options = SqliteConnectOptions::new()
            .filename(&db_path)
            .create_if_missing(true);
        let mut conn = SqliteConnection::connect_with(&options).await.unwrap();
        sqlx::query(
            r#"
            CREATE TABLE conversation_summaries (
                conversation_id TEXT PRIMARY KEY,
                title TEXT NOT NULL DEFAULT '',
                preview TEXT NOT NULL DEFAULT '',
                last_modified_time TEXT NOT NULL,
                workspace_uris TEXT NOT NULL DEFAULT '',
                project_id TEXT NOT NULL DEFAULT '',
                parent_conversation_id TEXT NOT NULL DEFAULT '',
                app_data_dir TEXT NOT NULL DEFAULT ''
            )
            "#,
        )
        .execute(&mut conn)
        .await
        .unwrap();
        sqlx::query(
            r#"
            INSERT INTO conversation_summaries
            (conversation_id, title, preview, last_modified_time, workspace_uris, project_id, parent_conversation_id, app_data_dir)
            VALUES
            ('conv-1', 'Adapter Task', 'Preview', '2026-12-09 11:15:00.000+00:00', '["file:///d%3A/dev/ccg-gateway"]', 'proj-1', '', 'antigravity'),
            ('conv-sub', 'Subagent', 'Sub', '2026-12-09 11:16:00.000+00:00', '["file:///d%3A/dev/ccg-gateway"]', 'proj-1', 'conv-1', 'antigravity')
            "#,
        )
        .execute(&mut conn)
        .await
        .unwrap();
        drop(conn);

        let projects = get_antigravity_projects(&dir, 1, 20).await.unwrap();
        assert_eq!(projects.total, 1);
        assert_eq!(projects.items[0].name, "proj-1");
        assert_eq!(projects.items[0].display_name, "ccg-gateway");
        assert_eq!(projects.items[0].full_path, "d:/dev/ccg-gateway");
        assert_eq!(projects.items[0].session_count, 1);

        let sessions = get_antigravity_sessions(&dir, "proj-1", 1, 20)
            .await
            .unwrap();
        assert_eq!(sessions.total, 1);
        assert_eq!(sessions.items[0].session_id, "conv-1");
        assert_eq!(sessions.items[0].first_message, "Adapter Task");
        assert!(sessions.items[0].size > 0);

        let messages = get_antigravity_messages(&dir, "conv-1").await.unwrap();
        assert_eq!(messages.len(), 1);
        assert_eq!(messages[0].role, "user");
        assert_eq!(messages[0].content, "Check adapter");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn workbuddy_adapter_reads_db_metadata_and_jsonl_messages() {
        let dir = std::env::temp_dir().join(format!("ccg-workbuddy-test-{}", uuid::Uuid::new_v4()));
        let project_dir = dir.join("projects").join("d-dev-demo");
        std::fs::create_dir_all(&project_dir).unwrap();

        let jsonl = concat!(
            r#"{"type":"message","role":"user","timestamp":1796865214775,"cwd":"D:\\dev\\demo","content":[{"type":"input_text","text":"<system-reminder data-role=\"user-context\">ctx</system-reminder>\n<user_query>帮我检查一下接口</user_query>"}]}"#,
            "\n",
            r#"{"type":"reasoning","timestamp":1796865215000,"rawContent":[{"type":"reasoning_text","text":"先读一下文件"}]}"#,
            "\n",
            r#"{"type":"function_call","timestamp":1796865216000,"name":"Read","arguments":"{\"path\":\"main.rs\"}"}"#,
            "\n",
            r#"{"type":"function_call_result","timestamp":1796865217000,"name":"Read","output":{"type":"text","text":"fn main() {}"}}"#,
            "\n",
            r#"{"type":"message","role":"assistant","timestamp":1796865218000,"content":[{"type":"output_text","text":"接口看起来正常"}]}"#,
            "\n"
        );
        std::fs::write(project_dir.join("sess-1.jsonl"), jsonl).unwrap();
        std::fs::write(project_dir.join("sess-deleted.jsonl"), jsonl).unwrap();

        let db_path = dir.join("workbuddy.db");
        let options = SqliteConnectOptions::new()
            .filename(&db_path)
            .create_if_missing(true);
        let mut conn = SqliteConnection::connect_with(&options).await.unwrap();
        sqlx::query(
            r#"
            CREATE TABLE sessions (
                id TEXT PRIMARY KEY,
                cwd TEXT NOT NULL,
                title TEXT,
                custom_title TEXT,
                deleted_at INTEGER,
                updated_at INTEGER NOT NULL
            )
            "#,
        )
        .execute(&mut conn)
        .await
        .unwrap();
        sqlx::query(
            r#"
            INSERT INTO sessions (id, cwd, title, custom_title, deleted_at, updated_at)
            VALUES
            ('sess-1', 'D:\dev\demo', '原始标题', '接口排查', NULL, 1796865218000),
            ('sess-deleted', 'D:\dev\demo', '已删除会话', NULL, 1796865219000, 1796865219000)
            "#,
        )
        .execute(&mut conn)
        .await
        .unwrap();
        drop(conn);

        let projects = get_workbuddy_projects(&dir, 1, 20).await.unwrap();
        assert_eq!(projects.total, 1);
        assert_eq!(projects.items[0].name, "d-dev-demo");
        assert_eq!(projects.items[0].display_name, "demo");
        assert_eq!(projects.items[0].full_path, r"D:\dev\demo");
        assert_eq!(projects.items[0].session_count, 1);

        let sessions = get_workbuddy_sessions(&dir, "d-dev-demo", 1, 20)
            .await
            .unwrap();
        assert_eq!(sessions.total, 1);
        assert_eq!(sessions.items[0].session_id, "sess-1");
        assert_eq!(sessions.items[0].first_message, "接口排查");

        let messages = get_workbuddy_messages(&dir, "d-dev-demo", "sess-1").unwrap();
        assert_eq!(messages.len(), 6);
        assert!(messages[0].is_injected());
        assert_eq!(messages[1].role, "user");
        assert_eq!(messages[1].content, "帮我检查一下接口");
        assert_eq!(messages[1].timestamp, Some(1796865214));
        assert_eq!(messages[2].role, "assistant");
        assert!(messages[2].content.contains("先读一下文件"));
        assert_eq!(messages[3].role, "assistant");
        assert!(messages[3].content.contains("Read"));
        assert_eq!(messages[4].role, "user");
        assert!(messages[4].content.contains("fn main() {}"));
        assert_eq!(messages[5].role, "assistant");
        assert_eq!(messages[5].content, "接口看起来正常");

        let _ = std::fs::remove_dir_all(&dir);
    }
}
