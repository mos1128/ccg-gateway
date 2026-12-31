use atomic_write_file::AtomicWriteFile;
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::Write;
use std::net::IpAddr;
use std::path::PathBuf;
use std::sync::OnceLock;

#[cfg(debug_assertions)]
pub const DEFAULT_LOG_LEVEL: &str = "info,ccg_gateway=debug,ccg_gateway_lib=debug";

#[cfg(not(debug_assertions))]
pub const DEFAULT_LOG_LEVEL: &str = "info";

pub const DEFAULT_MAX_REQUEST_BODY_MB: i64 = 64;
pub const MIN_MAX_REQUEST_BODY_MB: i64 = 1;
pub const MAX_MAX_REQUEST_BODY_MB: i64 = 512;

pub fn validate_max_request_body_mb(mb: i64) -> Result<i64, String> {
    if (MIN_MAX_REQUEST_BODY_MB..=MAX_MAX_REQUEST_BODY_MB).contains(&mb) {
        Ok(mb)
    } else {
        Err(crate::tr!(
            "err.settings.max_request_body_mb_invalid",
            MIN_MAX_REQUEST_BODY_MB,
            MAX_MAX_REQUEST_BODY_MB
        ))
    }
}

pub fn clamp_max_request_body_mb(mb: i64) -> i64 {
    mb.clamp(MIN_MAX_REQUEST_BODY_MB, MAX_MAX_REQUEST_BODY_MB)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    pub server: ServerConfig,
    pub database: DatabaseConfig,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServerConfig {
    #[serde(default = "default_port")]
    pub port: u16,
    #[serde(default = "default_host")]
    pub host: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DatabaseConfig {
    #[serde(default = "default_db_path")]
    pub path: PathBuf,
    #[serde(default = "default_log_db_path")]
    pub log_path: PathBuf,
    #[serde(default = "default_stats_db_path")]
    pub stats_path: PathBuf,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct BootstrapConfig {
    #[serde(default)]
    pub data_dir: Option<String>,
    #[serde(default)]
    pub log_file: Option<bool>,
    #[serde(default)]
    pub log_level: Option<String>,
}

fn default_port() -> u16 {
    gateway_port_env_override().unwrap_or(7788)
}

fn default_host() -> String {
    gateway_host_env_override().unwrap_or_else(|| "127.0.0.1".into())
}

pub fn gateway_port_env_override() -> Option<u16> {
    std::env::var("CCG_GATEWAY_PORT")
        .ok()
        .and_then(|port| port.parse().ok())
        .filter(|port| *port > 0)
}

pub fn gateway_host_env_override() -> Option<String> {
    std::env::var("CCG_GATEWAY_HOST")
        .ok()
        .and_then(|host| validate_gateway_host(&host).ok())
}

pub fn validate_gateway_host(host: &str) -> Result<String, String> {
    let host = host.trim();
    if host.is_empty() {
        return Err(crate::tr!("err.cfg.host_required"));
    }
    if host.parse::<IpAddr>().is_ok() || host.eq_ignore_ascii_case("localhost") {
        return Ok(host.to_string());
    }
    if host.len() > 253
        || !host.is_ascii()
        || host.split('.').any(|label| {
            label.is_empty()
                || label.len() > 63
                || label.starts_with('-')
                || label.ends_with('-')
                || !label
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
        })
    {
        return Err(crate::tr!("err.cfg.host_invalid"));
    }
    Ok(host.to_string())
}

pub(crate) fn bind_addr_for(host: &str, port: u16) -> String {
    format!("{}:{}", host_with_ipv6_brackets(host), port)
}

fn default_db_path() -> PathBuf {
    get_data_dir().join("ccg_gateway.db")
}

fn default_log_db_path() -> PathBuf {
    get_data_dir().join("ccg_logs.db")
}

fn default_stats_db_path() -> PathBuf {
    get_data_dir().join("ccg_stats.db")
}

pub fn data_dir_env_override() -> Option<PathBuf> {
    std::env::var("CCG_DATA_DIR")
        .ok()
        .map(|dir| dir.trim().to_string())
        .filter(|dir| !dir.is_empty())
        .map(PathBuf::from)
}

pub fn log_file_env_override() -> Option<bool> {
    std::env::var("CCG_LOG_FILE").ok().and_then(|value| {
        match value.trim().to_ascii_lowercase().as_str() {
            "true" | "1" => Some(true),
            "false" | "0" => Some(false),
            _ => None,
        }
    })
}

pub fn log_level_env_override() -> Option<String> {
    std::env::var("CCG_LOG_LEVEL")
        .ok()
        .map(|level| level.trim().to_string())
        .filter(|level| !level.is_empty() && tracing_subscriber::EnvFilter::try_new(level).is_ok())
}

pub fn effective_log_level(default: &str) -> String {
    log_level_env_override()
        .or_else(|| {
            bootstrap_config()
                .log_level
                .as_ref()
                .map(|level| level.trim().to_string())
                .filter(|level| {
                    !level.is_empty() && tracing_subscriber::EnvFilter::try_new(level).is_ok()
                })
        })
        .unwrap_or_else(|| default.to_string())
}

pub fn bootstrap_config_path() -> PathBuf {
    dirs::config_dir()
        .or_else(dirs::home_dir)
        .unwrap_or_else(|| PathBuf::from("."))
        .join("ccg-gateway")
        .join("bootstrap.json")
}

fn read_bootstrap_config() -> BootstrapConfig {
    fs::read_to_string(bootstrap_config_path())
        .ok()
        .and_then(|content| serde_json::from_str(&content).ok())
        .unwrap_or_default()
}

fn bootstrap_config() -> &'static BootstrapConfig {
    static CONFIG: OnceLock<BootstrapConfig> = OnceLock::new();
    CONFIG.get_or_init(read_bootstrap_config)
}

pub fn update_bootstrap_config(
    data_dir: Option<String>,
    log_file: Option<bool>,
    log_level: Option<String>,
) -> Result<(), String> {
    // 以磁盘当前值为基准，避免进程内连续部分更新互相覆盖。
    let mut config = read_bootstrap_config();
    if let Some(data_dir) = data_dir {
        config.data_dir = Some(validate_data_dir(&data_dir)?);
    }
    if let Some(log_file) = log_file {
        config.log_file = Some(log_file);
    }
    if let Some(log_level) = log_level {
        config.log_level = Some(validate_log_level(&log_level)?);
    }

    let path = bootstrap_config_path();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|error| {
            crate::tr!("err.cfg.config_dir_create_failed", parent.display(), error)
        })?;
    }
    let content = serde_json::to_string_pretty(&config)
        .map_err(|error| crate::tr!("err.cfg.bootstrap_serialize_failed", error))?;
    let mut file = AtomicWriteFile::options()
        .open(&path)
        .map_err(|error| crate::tr!("err.cfg.bootstrap_create_failed", path.display(), error))?;
    file.write_all(content.as_bytes())
        .map_err(|error| crate::tr!("err.cfg.bootstrap_write_failed", path.display(), error))?;
    file.commit()
        .map_err(|error| crate::tr!("err.cfg.bootstrap_replace_failed", path.display(), error))
}

pub fn validate_log_level(log_level: &str) -> Result<String, String> {
    let log_level = log_level.trim();
    if log_level.is_empty() {
        return Err(crate::tr!("err.cfg.log_level_required"));
    }
    tracing_subscriber::EnvFilter::try_new(log_level)
        .map_err(|error| crate::tr!("err.cfg.log_level_invalid", error))?;
    Ok(log_level.to_string())
}

fn validate_data_dir(data_dir: &str) -> Result<String, String> {
    let data_dir = data_dir.trim();
    if data_dir.is_empty() {
        return Err(crate::tr!("err.cfg.data_dir_required"));
    }

    let path = PathBuf::from(expand_home_path(data_dir));
    if !path.is_absolute() {
        return Err(crate::tr!("err.cfg.data_dir_absolute_required"));
    }
    fs::create_dir_all(&path)
        .map_err(|error| crate::tr!("err.cfg.data_dir_create_failed", path.display(), error))?;

    let probe_path = path.join(format!(".ccg-gateway-write-test-{}", std::process::id()));
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&probe_path)
        .map_err(|error| crate::tr!("err.cfg.data_dir_not_writable", path.display(), error))?;
    let _ = fs::remove_file(&probe_path);

    Ok(path.to_string_lossy().to_string())
}

pub fn get_data_dir() -> PathBuf {
    if let Some(dir) = data_dir_env_override() {
        return dir;
    }
    if let Some(dir) = bootstrap_config()
        .data_dir
        .as_deref()
        .map(str::trim)
        .filter(|dir| !dir.is_empty())
    {
        return PathBuf::from(expand_home_path(dir));
    }
    get_default_data_dir()
}

pub fn get_default_data_dir() -> PathBuf {
    if let Some(home) = dirs::home_dir() {
        return home.join(".ccg-gateway");
    }
    PathBuf::from(".").join(".ccg-gateway")
}

pub fn get_log_dir() -> PathBuf {
    get_data_dir().join("logs")
}

pub fn is_file_log_enabled() -> bool {
    log_file_env_override()
        .or(bootstrap_config().log_file)
        .unwrap_or(false)
}

/// 获取 CLI 默认配置目录（不涉及数据库）
pub fn get_default_cli_config_dir(cli_type: &str) -> PathBuf {
    if let Some(path) = crate::services::agent::get_definition(cli_type)
        .and_then(|definition| definition.config_dir_env.as_deref())
        .and_then(|name| std::env::var(name).ok())
        .filter(|path| !path.trim().is_empty())
    {
        return PathBuf::from(expand_home_path(path.trim()));
    }
    crate::services::agent::default_config_directory(cli_type)
        .map(expand_home_path)
        .map(PathBuf::from)
        .unwrap_or_else(|| get_data_dir().join("unmanaged-agents").join(cli_type))
}

pub fn user_data_dir() -> PathBuf {
    if let Some(xdg) = std::env::var_os("XDG_DATA_HOME")
        .and_then(|value| value.into_string().ok())
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
    {
        return PathBuf::from(xdg);
    }

    #[cfg(windows)]
    {
        dirs::data_local_dir().unwrap_or_else(|| {
            dirs::home_dir()
                .unwrap_or_default()
                .join(".local")
                .join("share")
        })
    }
    #[cfg(not(windows))]
    {
        dirs::home_dir()
            .unwrap_or_default()
            .join(".local")
            .join("share")
    }
}

/// 展开 ~ 为用户目录，或展开 {data_dir} 为跨平台用户数据目录
pub fn expand_home_path(path: &str) -> String {
    if path == "~" || path.starts_with("~/") || path.starts_with("~\\") {
        let mut expanded = dirs::home_dir().unwrap_or_default();
        for component in path[1..].split(['/', '\\']).filter(|part| !part.is_empty()) {
            expanded.push(component);
        }
        expanded.to_string_lossy().to_string()
    } else if path == "{data_dir}"
        || path.starts_with("{data_dir}/")
        || path.starts_with("{data_dir}\\")
    {
        let mut expanded = user_data_dir();
        for component in path["{data_dir}".len()..]
            .split(['/', '\\'])
            .filter(|part| !part.is_empty())
        {
            expanded.push(component);
        }
        expanded.to_string_lossy().to_string()
    } else {
        path.to_string()
    }
}

/// 将绝对路径收缩为 ~ 开头的相对路径
pub fn shrink_home_path(path: &str) -> String {
    let Some(home) = dirs::home_dir() else {
        return path.to_string();
    };
    shrink_home_path_with_home(path, &home)
}

fn shrink_home_path_with_home(path: &str, home: &std::path::Path) -> String {
    let home_norm = home.to_string_lossy().replace('\\', "/");
    let home_norm = home_norm.trim_end_matches('/');
    if home_norm.is_empty() {
        return path.to_string();
    }

    let path_norm = path.replace('\\', "/");
    let mut path_chars = path_norm.char_indices();
    let mut home_chars = home_norm.chars();
    let matched_end;

    loop {
        match (home_chars.next(), path_chars.next()) {
            (None, Some((idx, '/'))) => {
                matched_end = idx;
                break;
            }
            (None, None) => return "~".to_string(),
            (None, Some(_)) | (Some(_), None) => return path.to_string(),
            (Some(hc), Some((_, pc))) => {
                #[cfg(windows)]
                let same = pc.to_lowercase().eq(hc.to_lowercase());
                #[cfg(not(windows))]
                let same = pc == hc;
                if !same {
                    return path.to_string();
                }
            }
        }
    }

    format!("~{}", &path_norm[matched_end..])
}

impl Default for Config {
    fn default() -> Self {
        Self {
            server: ServerConfig {
                port: default_port(),
                host: default_host(),
            },
            database: DatabaseConfig {
                path: default_db_path(),
                log_path: default_log_db_path(),
                stats_path: default_stats_db_path(),
            },
        }
    }
}

impl Config {
    pub fn with_stored_server(mut self, host: &str, port: i64) -> Self {
        if gateway_host_env_override().is_none() {
            self.server.host = validate_gateway_host(host).unwrap_or_else(|_| "127.0.0.1".into());
        }
        if gateway_port_env_override().is_none() {
            self.server.port = u16::try_from(port)
                .ok()
                .filter(|port| *port > 0)
                .unwrap_or(7788);
        }
        self
    }

    pub fn bind_addr(&self) -> String {
        bind_addr_for(&self.server.host, self.server.port)
    }

    pub fn gateway_base_url(&self) -> String {
        format!(
            "http://{}:{}",
            host_for_url(&self.server.host),
            self.server.port
        )
    }
}

fn host_for_url(host: &str) -> String {
    match host.parse::<IpAddr>() {
        Ok(IpAddr::V4(address)) if address.is_unspecified() => "127.0.0.1".to_string(),
        Ok(IpAddr::V6(address)) if address.is_unspecified() => "[::1]".to_string(),
        _ => host_with_ipv6_brackets(host),
    }
}

fn host_with_ipv6_brackets(host: &str) -> String {
    if host.contains(':') && !host.starts_with('[') {
        format!("[{}]", host)
    } else {
        host.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn shrink_home_path_respects_directory_boundaries_and_trailing_slashes() {
        let home = Path::new("C:\\Users\\mos");
        assert_eq!(shrink_home_path_with_home("C:\\Users\\mos", home), "~");
        assert_eq!(
            shrink_home_path_with_home("C:\\Users\\mos\\.claude", home),
            "~/.claude"
        );
        assert_eq!(
            shrink_home_path_with_home("C:/Users/mos/.claude", Path::new("C:\\Users\\mos\\")),
            "~/.claude"
        );
        assert_eq!(
            shrink_home_path_with_home("C:\\Users\\mos-backup\\.claude", home),
            "C:\\Users\\mos-backup\\.claude"
        );
        assert_eq!(
            shrink_home_path_with_home("/Users/mos2/.claude", Path::new("/Users/mos")),
            "/Users/mos2/.claude"
        );
        assert_eq!(
            shrink_home_path_with_home("/etc/hosts", Path::new("/")),
            "/etc/hosts"
        );
    }

    #[cfg(windows)]
    #[test]
    fn shrink_home_path_matches_case_insensitively_on_windows() {
        let home = Path::new("C:\\Users\\mos");
        assert_eq!(
            shrink_home_path_with_home("c:\\users\\mos\\.claude", home),
            "~/.claude"
        );
        assert_eq!(
            shrink_home_path_with_home("c:\\USERS\\MOS", home),
            "~"
        );
    }

    #[test]
    fn max_request_body_mb_validation_and_clamping() {
        assert!(validate_max_request_body_mb(0).is_err());
        assert!(validate_max_request_body_mb(-1).is_err());
        assert_eq!(validate_max_request_body_mb(1), Ok(1));
        assert_eq!(validate_max_request_body_mb(64), Ok(64));
        assert_eq!(validate_max_request_body_mb(512), Ok(512));
        assert!(validate_max_request_body_mb(513).is_err());

        assert_eq!(clamp_max_request_body_mb(-10), 1);
        assert_eq!(clamp_max_request_body_mb(0), 1);
        assert_eq!(clamp_max_request_body_mb(64), 64);
        assert_eq!(clamp_max_request_body_mb(999), 512);
    }
}
