use serde::{Deserialize, Serialize};
use sqlx::FromRow;

use crate::time::now_timestamp;

// ==================== Agent / Protocol ====================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Protocol {
    AnthropicMessages,
    OpenaiChat,
    OpenaiResponses,
    GeminiGenerateContent,
}

impl Protocol {
    pub const ALL: [Protocol; 4] = [
        Protocol::AnthropicMessages,
        Protocol::OpenaiChat,
        Protocol::OpenaiResponses,
        Protocol::GeminiGenerateContent,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Protocol::AnthropicMessages => "anthropic_messages",
            Protocol::OpenaiChat => "openai_chat",
            Protocol::OpenaiResponses => "openai_responses",
            Protocol::GeminiGenerateContent => "gemini_generate_content",
        }
    }
}

impl std::str::FromStr for Protocol {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value.trim() {
            "anthropic_messages" => Ok(Protocol::AnthropicMessages),
            "openai_chat" => Ok(Protocol::OpenaiChat),
            "openai_responses" => Ok(Protocol::OpenaiResponses),
            "gemini_generate_content" => Ok(Protocol::GeminiGenerateContent),
            _ => Err(format!("未知 Protocol: {}", value)),
        }
    }
}

impl std::fmt::Display for Protocol {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ToggleFeature {
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AdapterFeature {
    pub enabled: bool,
    pub adapter: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProfileLaunch {
    #[serde(default)]
    pub default: Vec<String>,
    #[serde(default)]
    pub non_default: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProfileFeature {
    pub enabled: bool,
    pub profile_file: Option<String>,
    #[serde(default)]
    pub operations: Vec<ConfigOperation>,
    pub launch: Option<ProfileLaunch>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SkillFeature {
    pub enabled: bool,
    pub directory: Option<String>,
    #[serde(default)]
    pub directories: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct McpFeature {
    pub enabled: bool,
    pub file: Option<String>,
    pub format: Option<ConfigFormat>,
    pub adapter: Option<McpAdapter>,
    #[serde(default)]
    pub servers_path: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum McpAdapter {
    Opencode,
    Dsh,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FileFeature {
    pub enabled: bool,
    pub file: Option<String>,
    /// 非空时写入目标文件中的该 JSON 路径，而不是整文件覆盖。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub path: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConfigFormat {
    Json,
    Jsonc,
    Toml,
    Yaml,
    CordisYaml,
    Env,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConfigOperationKind {
    Set,
    Remove,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConfigOperation {
    pub id: String,
    pub op: ConfigOperationKind,
    pub file: String,
    pub format: ConfigFormat,
    #[serde(default)]
    pub private: bool,
    #[serde(default)]
    pub preserve_on_remove: bool,
    #[serde(default)]
    pub path: Vec<String>,
    pub value: Option<serde_json::Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProviderConfigFeature {
    pub enabled: bool,
    #[serde(default)]
    pub operations: Vec<ConfigOperation>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GlobalPresetFeature {
    pub enabled: bool,
    pub file: Option<String>,
    pub format: Option<ConfigFormat>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CredentialSource {
    pub file_id: String,
    #[serde(default)]
    pub path: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OfficialLoginOperationKind {
    ReplaceFile,
    SetField,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OfficialLoginOperation {
    pub id: String,
    pub op: OfficialLoginOperationKind,
    pub file: String,
    pub format: Option<ConfigFormat>,
    #[serde(default)]
    pub private: bool,
    #[serde(default)]
    pub preserve_on_remove: bool,
    #[serde(default)]
    pub path: Vec<String>,
    pub content_from: Option<CredentialSource>,
    pub value: Option<serde_json::Value>,
    pub value_from: Option<CredentialSource>,
}

impl OfficialLoginOperation {
    pub fn source_format(&self) -> ConfigFormat {
        match self.op {
            OfficialLoginOperationKind::SetField => ConfigFormat::Json,
            OfficialLoginOperationKind::ReplaceFile => self.format.unwrap_or(ConfigFormat::Json),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OfficialManagedConfig {
    pub file: String,
    pub format: ConfigFormat,
    pub provider: String,
    pub provider_type: String,
    pub oauth_key: String,
    pub oauth_storage: String,
    #[serde(default)]
    pub base_url: Option<String>,
    #[serde(default)]
    pub base_url_env: Option<String>,
    #[serde(default)]
    pub oauth_host_env: Option<String>,
    #[serde(default)]
    pub services: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OfficialLoginFeature {
    pub enabled: bool,
    #[serde(default)]
    pub operations: Vec<OfficialLoginOperation>,
    #[serde(default)]
    pub managed_config: Option<OfficialManagedConfig>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AgentIconPath {
    pub d: String,
    pub fill: Option<String>,
    pub opacity: Option<f64>,
    pub fill_rule: Option<String>,
    pub clip_rule: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AgentIconGradientStop {
    pub offset: f64,
    pub color: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AgentIcon {
    pub view_box: String,
    pub linear_gradient: Option<Vec<AgentIconGradientStop>>,
    pub paths: Vec<AgentIconPath>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AgentFeatures {
    pub provider_config: ProviderConfigFeature,
    pub global_preset: GlobalPresetFeature,
    pub profiles: ProfileFeature,
    pub official_login: OfficialLoginFeature,
    pub model_mapping: ToggleFeature,
    pub token_usage: ToggleFeature,
    pub skills: SkillFeature,
    pub mcp: McpFeature,
    pub sessions: AdapterFeature,
    pub prompts: FileFeature,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AgentDefinition {
    pub schema_version: u32,
    pub id: String,
    pub sort_order: i64,
    pub name: String,
    pub remark: Option<String>,
    /// 英文界面下的备注，缺省时前端回退到 remark
    pub remark_en: Option<String>,
    pub icon: Option<AgentIcon>,
    pub config_dir: String,
    pub config_dir_env: Option<String>,
    pub user_agent: Vec<String>,
    pub protocols: Vec<Protocol>,
    pub features: AgentFeatures,
}

#[derive(Debug, Clone, Serialize)]
pub struct AgentInfo {
    pub schema_version: u32,
    pub id: String,
    pub name: String,
    pub remark: Option<String>,
    pub remark_en: Option<String>,
    pub icon: Option<AgentIcon>,
    pub config_dir: String,
    pub config_dir_env: Option<String>,
    pub user_agent: Vec<String>,
    pub protocols: Vec<Protocol>,
    pub features: AgentFeatures,
}

#[derive(Debug, Clone, Serialize)]
pub struct AgentDefinitionLoadError {
    pub source: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, FromRow)]
pub struct AgentDiagnostic {
    pub id: i64,
    pub kind: String,
    pub key: String,
    pub payload_json: String,
    pub first_seen: i64,
    pub last_seen: i64,
    pub occurrence_count: i64,
}

// ==================== Provider 相关实体 ====================

#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct ProviderProfile {
    pub cli_type: String,
    pub name: String,
    pub sort_order: i64,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProviderProfileResponse {
    pub cli_type: String,
    pub name: String,
    pub label: String,
    pub is_default: bool,
    pub sort_order: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProviderProfileCreate {
    pub cli_type: String,
    pub name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProviderProfileRename {
    pub cli_type: String,
    pub name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct Provider {
    pub id: i64,
    pub cli_type: String,
    pub profile: String,
    pub protocol: String,
    pub name: String,
    pub base_url: String,
    pub api_key: String,
    pub enabled: i64,
    /// 连续失败计数：跨冷却期保留，成功一次才清零。
    pub consecutive_failures: i64,
    pub blacklisted_until: Option<i64>,
    pub sort_order: i64,
    pub custom_useragent: Option<String>,
    pub price_multiplier: f64,
    /// 转成 Anthropic 协议时源请求没给 max_tokens 的兜底值，按上游模型的上限设。
    pub translate_max_tokens: i64,
    /// 脱敏策略：inherit（跟随全局）/ force_on / force_off。
    pub redaction_mode: String,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct ProviderModelMap {
    pub id: i64,
    pub provider_id: i64,
    pub source_model: String,
    pub target_model: String,
    pub enabled: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct ProviderModelBlacklist {
    pub id: i64,
    pub provider_id: i64,
    pub model_pattern: String,
}

/// 阶梯熔断档位：连续失败达到 failure_count 即拉黑 blacklist_minutes 分钟。
#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct ProviderBlacklistTier {
    pub id: i64,
    pub provider_id: i64,
    pub failure_count: i64,
    pub blacklist_minutes: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct ProviderModel {
    pub id: i64,
    pub provider_id: i64,
    pub model_name: String,
    pub source: String,
    pub enabled: i64,
    pub first_seen_at: i64,
    pub last_seen_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct ProviderModelSyncState {
    pub provider_id: i64,
    pub last_attempt_at: Option<i64>,
    pub last_success_at: Option<i64>,
    pub last_error: Option<String>,
    pub model_count: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProviderModelsResponse {
    pub provider_id: i64,
    pub models: Vec<ProviderModel>,
    pub sync_state: Option<ProviderModelSyncState>,
}

#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct ModelPriceCatalogEntry {
    pub model_key: String,
    pub model_name: String,
    pub source_provider: Option<String>,
    pub input_price_per_m: f64,
    pub output_price_per_m: f64,
    pub cache_read_price_per_m: f64,
    pub cache_creation_price_per_m: f64,
    /// 长上下文分层价的 JSON 数组，无分层时为 NULL，由前端解析展示。
    pub tiers: Option<String>,
    pub fetched_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct ModelPriceOverride {
    pub id: i64,
    pub model_pattern: String,
    pub alias_model: Option<String>,
    pub input_price_per_m: f64,
    pub output_price_per_m: f64,
    pub cache_read_price_per_m: f64,
    pub cache_creation_price_per_m: f64,
    pub cache_creation_1h_price_per_m: Option<f64>,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ModelPriceOverrideInput {
    pub id: Option<i64>,
    pub model_pattern: String,
    pub alias_model: Option<String>,
    pub input_price_per_m: Option<f64>,
    pub output_price_per_m: Option<f64>,
    pub cache_read_price_per_m: Option<f64>,
    pub cache_creation_price_per_m: Option<f64>,
    pub cache_creation_1h_price_per_m: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct PriceSyncState {
    pub id: i64,
    pub last_attempt_at: Option<i64>,
    pub last_success_at: Option<i64>,
    pub last_error: Option<String>,
    pub model_count: i64,
    pub updated_at: i64,
}

// Input DTOs
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelMapInput {
    pub source_model: String,
    pub target_model: String,
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelBlacklistInput {
    pub model_pattern: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BlacklistTierInput {
    pub failure_count: i64,
    pub blacklist_minutes: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProviderCreate {
    pub cli_type: Option<String>,
    pub profile: Option<String>,
    pub protocol: Option<String>,
    pub name: String,
    pub base_url: String,
    pub api_key: String,
    pub enabled: Option<bool>,
    pub custom_useragent: Option<String>,
    pub price_multiplier: Option<f64>,
    pub translate_max_tokens: Option<i64>,
    pub redaction_mode: Option<String>,
    pub model_maps: Option<Vec<ModelMapInput>>,
    pub model_blacklist: Option<Vec<ModelBlacklistInput>>,
    pub blacklist_tiers: Option<Vec<BlacklistTierInput>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProviderUpdate {
    pub profile: Option<String>,
    pub protocol: Option<String>,
    pub name: Option<String>,
    pub base_url: Option<String>,
    pub api_key: Option<String>,
    pub enabled: Option<bool>,
    pub custom_useragent: Option<String>,
    pub price_multiplier: Option<f64>,
    pub translate_max_tokens: Option<i64>,
    pub redaction_mode: Option<String>,
    pub model_maps: Option<Vec<ModelMapInput>>,
    pub model_blacklist: Option<Vec<ModelBlacklistInput>>,
    pub blacklist_tiers: Option<Vec<BlacklistTierInput>>,
}

// Response DTOs
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelMapResponse {
    pub id: i64,
    pub source_model: String,
    pub target_model: String,
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelBlacklistResponse {
    pub id: i64,
    pub model_pattern: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BlacklistTierResponse {
    pub id: i64,
    pub failure_count: i64,
    pub blacklist_minutes: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProviderResponse {
    pub id: i64,
    pub cli_type: String,
    pub profile: String,
    pub protocol: String,
    pub name: String,
    pub base_url: String,
    pub api_key: String,
    pub enabled: bool,
    /// 连续失败计数：跨冷却期保留，成功一次才清零（前端按档位展示）。
    pub consecutive_failures: i64,
    pub blacklisted_until: Option<i64>,
    pub sort_order: i64,
    pub custom_useragent: Option<String>,
    pub price_multiplier: f64,
    pub translate_max_tokens: i64,
    pub redaction_mode: String,
    pub is_blacklisted: bool,
    pub model_maps: Vec<ModelMapResponse>,
    pub model_blacklist: Vec<ModelBlacklistResponse>,
    pub blacklist_tiers: Vec<BlacklistTierResponse>,
}

impl From<Provider> for ProviderResponse {
    fn from(p: Provider) -> Self {
        let now = now_timestamp();
        let is_blacklisted = p.blacklisted_until.map(|t| t > now).unwrap_or(false);

        Self {
            id: p.id,
            cli_type: p.cli_type,
            profile: p.profile,
            protocol: p.protocol,
            name: p.name,
            base_url: p.base_url,
            api_key: p.api_key,
            enabled: p.enabled != 0,
            consecutive_failures: p.consecutive_failures,
            blacklisted_until: p.blacklisted_until,
            sort_order: p.sort_order,
            custom_useragent: p.custom_useragent,
            price_multiplier: p.price_multiplier,
            translate_max_tokens: p.translate_max_tokens,
            redaction_mode: p.redaction_mode,
            is_blacklisted,
            model_maps: vec![],
            model_blacklist: vec![],
            blacklist_tiers: vec![],
        }
    }
}

/// 熔断状态变化时推给前端的增量事件：服务商页把列表缓存在内存里，
/// 没有这个事件就只能靠重新挂载页面才能看到熔断/恢复。
#[derive(Debug, Clone, Serialize)]
pub struct ProviderHealthEvent {
    pub provider_id: i64,
    pub consecutive_failures: i64,
    pub blacklisted_until: Option<i64>,
    pub is_blacklisted: bool,
}

impl ProviderHealthEvent {
    pub fn new(
        provider_id: i64,
        consecutive_failures: i64,
        blacklisted_until: Option<i64>,
    ) -> Self {
        let now = now_timestamp();
        // 失败计数跨冷却期保留（成功一次才清零），这里直接透传原始值，
        // 前端结合档位表判断当前命中档。
        Self {
            provider_id,
            consecutive_failures,
            blacklisted_until,
            is_blacklisted: blacklisted_until.is_some_and(|t| t > now),
        }
    }
}

// ==================== Model Detection 相关实体 ====================

#[derive(Debug, Clone, Deserialize)]
pub struct TestProviderModelsInput {
    pub model_name: String,
    pub provider_ids: Vec<i64>,
    pub test_text: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct TestProviderResult {
    pub provider_id: i64,
    pub provider_name: String,
    pub actual_model: String,
    pub status_code: Option<u16>,
    pub elapsed_ms: u64,
    pub response_text: String,
    pub request_url: String,
    pub request_headers: String,
    pub request_body: String,
    pub response_headers: String,
    pub response_body: String,
}

// ==================== Scheduled Task 相关实体 ====================

#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct ScheduledTask {
    pub id: i64,
    pub name: String,
    pub task_type: String,
    pub enabled: i64,
    pub schedule_type: String,
    pub schedule_expr: String,
    pub payload_json: String,
    pub retry_limit: i64,
    pub retry_interval_minutes: i64,
    pub retry_count: i64,
    pub last_run_at: Option<i64>,
    pub next_run_at: i64,
    pub last_status: String,
    pub last_error: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScheduledTaskCreate {
    pub name: String,
    pub task_type: String,
    pub enabled: Option<bool>,
    pub schedule_type: String,
    pub schedule_expr: String,
    pub payload_json: String,
    pub retry_limit: Option<i64>,
    pub retry_interval_minutes: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScheduledTaskUpdate {
    pub name: Option<String>,
    pub enabled: Option<bool>,
    pub schedule_type: Option<String>,
    pub schedule_expr: Option<String>,
    pub payload_json: Option<String>,
    pub retry_limit: Option<i64>,
    pub retry_interval_minutes: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScheduledTaskResponse {
    pub id: i64,
    pub name: String,
    pub task_type: String,
    pub enabled: bool,
    pub schedule_type: String,
    pub schedule_expr: String,
    pub payload_json: String,
    pub retry_limit: i64,
    pub retry_interval_minutes: i64,
    pub retry_count: i64,
    pub last_run_at: Option<i64>,
    pub next_run_at: i64,
    pub last_status: String,
    pub last_error: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
}

impl From<ScheduledTask> for ScheduledTaskResponse {
    fn from(task: ScheduledTask) -> Self {
        Self {
            id: task.id,
            name: task.name,
            task_type: task.task_type,
            enabled: task.enabled == 1,
            schedule_type: task.schedule_type,
            schedule_expr: task.schedule_expr,
            payload_json: task.payload_json,
            retry_limit: task.retry_limit,
            retry_interval_minutes: task.retry_interval_minutes,
            retry_count: task.retry_count,
            last_run_at: task.last_run_at,
            next_run_at: task.next_run_at,
            last_status: task.last_status,
            last_error: task.last_error,
            created_at: task.created_at,
            updated_at: task.updated_at,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct ScheduledTaskRun {
    pub id: i64,
    pub task_id: i64,
    pub task_name: String,
    pub task_type: String,
    pub trigger_type: String,
    pub status: String,
    pub started_at: i64,
    pub finished_at: Option<i64>,
    pub elapsed_ms: i64,
    pub total_count: i64,
    pub success_count: i64,
    pub failure_count: i64,
    pub skipped_count: i64,
    pub error_message: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct ScheduledTaskRunItem {
    pub id: i64,
    pub run_id: i64,
    pub provider_id: Option<i64>,
    pub provider_name: String,
    pub model_name: String,
    pub status: String,
    pub status_code: Option<i64>,
    pub elapsed_ms: i64,
    pub error_message: Option<String>,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScheduledTaskRunListResponse {
    pub items: Vec<ScheduledTaskRun>,
    pub total: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProviderKeepalivePayload {
    pub target_mode: String,
    pub cli_type: Option<String>,
    pub profile: Option<String>,
    pub provider_ids: Option<Vec<i64>>,
    pub model_name: String,
    pub test_text: Option<String>,
}

// ==================== Settings 相关实体 ====================

// Gateway Settings (简化版 - 用于API响应)
#[derive(Debug, Serialize, Deserialize, FromRow)]
pub struct GatewaySettings {
    pub debug_log: i64,
    pub log_detail_mode: String,
    pub launch_on_startup: i64,
    pub silent_startup: i64,
    pub minimize_to_tray_on_close: i64,
    pub gateway_host: String,
    pub gateway_port: i64,
    pub window_width: Option<f64>,
    pub window_height: Option<f64>,
    pub update_auto_check: i64,
    pub update_accel_enabled: i64,
    pub update_accel_prefix: String,
    pub max_request_body_mb: i64,
}

// Timeout Settings (简化版 - 用于API响应)
#[derive(Debug, Serialize, Deserialize, FromRow)]
pub struct TimeoutSettings {
    pub stream_first_byte_timeout: i64,
    pub stream_idle_timeout: i64,
    pub non_stream_timeout: i64,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct TimeoutSettingsUpdate {
    pub stream_first_byte_timeout: Option<i64>,
    pub stream_idle_timeout: Option<i64>,
    pub non_stream_timeout: Option<i64>,
}

// CLI Settings
#[derive(Debug, Serialize, Deserialize, FromRow)]
pub struct CliSettingsRow {
    pub cli_type: String,
    pub default_json_config: Option<String>,
    pub config_dir: Option<String>,
    pub config_write_mode: String,
    #[allow(dead_code)]
    pub last_provider_direct_provider_id: Option<i64>,
    pub last_official_credential_id: Option<i64>,
    pub updated_at: i64,
}

#[derive(Debug, Serialize)]
pub struct CliSettingsResponse {
    pub cli_type: String,
    pub enabled: bool,
    pub default_json_config: String,
    pub cli_mode: String,
    pub config_dir: String,
    pub default_config_dir: String,
    pub config_write_mode: String,
    pub last_official_credential_id: Option<i64>,
}

#[derive(Debug, Deserialize)]
pub struct CliSettingsUpdate {
    pub enabled: Option<bool>,
    pub default_json_config: Option<String>,
    pub config_dir: Option<String>,
    pub config_write_mode: Option<String>,
}

// WebDAV Settings
#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct WebdavSettingsRow {
    pub id: i64,
    pub url: Option<String>,
    pub username: Option<String>,
    pub password: Option<String>,
    pub path: Option<String>,
    pub enabled: i64,
    pub updated_at: i64,
}

// WebDAV Settings (简化版 - 用于API响应)
#[derive(Debug, Serialize, Deserialize, FromRow)]
pub struct WebdavSettings {
    pub url: String,
    pub username: String,
    pub password: String,
}

#[derive(Debug, Deserialize)]
pub struct WebdavSettingsUpdate {
    pub url: Option<String>,
    pub username: Option<String>,
    pub password: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct WebdavBackup {
    pub filename: String,
    pub size: i64,
    pub modified: String,
}

// ==================== Official Credential 相关实体 ====================

#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct OfficialCredential {
    pub id: i64,
    pub cli_type: String,
    pub name: String,
    pub credential_json: String,
    pub sort_order: i64,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OfficialCredentialCreate {
    pub cli_type: String,
    pub name: String,
    pub credential_json: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OfficialCredentialUpdate {
    pub name: Option<String>,
    pub credential_json: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OfficialCredentialResponse {
    pub id: i64,
    pub cli_type: String,
    pub name: String,
    pub credential_json: String,
    pub sort_order: i64,
    pub is_active: bool,
    pub is_written: bool,
    pub display_info: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OfficialCredentialFile {
    pub format: ConfigFormat,
    pub content: serde_json::Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OfficialCredentialPayload {
    pub schema_version: u32,
    pub files: std::collections::HashMap<String, OfficialCredentialFile>,
}

// ==================== MCP 相关实体 ====================

// MCP Config (对应数据库表)
#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct McpConfig {
    pub id: i64,
    pub name: String,
    pub config_json: String,
    pub updated_at: i64,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct McpCliFlag {
    pub cli_type: String,
    pub enabled: bool,
}

#[derive(Debug, Serialize)]
pub struct McpResponse {
    pub id: i64,
    pub name: String,
    pub config_json: String,
    pub cli_flags: Vec<McpCliFlag>,
}

#[derive(Debug, Deserialize)]
pub struct McpCreate {
    pub name: String,
    pub config_json: String,
    pub enabled: Option<bool>,
    pub cli_flags: Option<Vec<McpCliFlag>>,
}

#[derive(Debug, Deserialize)]
pub struct McpUpdate {
    pub name: Option<String>,
    pub config_json: Option<String>,
    pub enabled: Option<bool>,
    pub cli_flags: Option<Vec<McpCliFlag>>,
}

// ==================== Prompt 相关实体 ====================

#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct PromptPreset {
    pub id: i64,
    pub name: String,
    pub content: String,
    pub write_mode: String,
    pub updated_at: i64,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct PromptCliFlag {
    pub cli_type: String,
    pub enabled: bool,
}

#[derive(Debug, Serialize)]
pub struct PromptResponse {
    pub id: i64,
    pub name: String,
    pub content: String,
    pub write_mode: String,
    pub cli_flags: Vec<PromptCliFlag>,
}

#[derive(Debug, Deserialize)]
pub struct PromptCreate {
    pub name: String,
    pub content: String,
    #[serde(default)]
    pub write_mode: Option<String>,
    pub enabled: Option<bool>,
    pub cli_flags: Option<Vec<PromptCliFlag>>,
}

#[derive(Debug, Deserialize)]
pub struct PromptUpdate {
    pub name: Option<String>,
    pub content: Option<String>,
    #[serde(default)]
    pub write_mode: Option<String>,
    pub enabled: Option<bool>,
    pub cli_flags: Option<Vec<PromptCliFlag>>,
}

// ==================== Skill 相关实体 ====================

// Skill Repo (仓库配置 - 对应数据库表)
#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct SkillRepo {
    pub name: String,   // 显示名称（从 source 提取）
    pub source: String, // 用户输入的原值（URL/repo/local path）
}

#[derive(Debug, Deserialize)]
pub struct SkillRepoCreate {
    pub url: String,
}

// Skill Config (已安装的 Skill - 对应数据库表)
#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct SkillConfig {
    pub id: i64,
    pub name: String,
    pub description: Option<String>,
    pub directory: String,
    pub repo_owner: Option<String>,
    pub repo_name: Option<String>,
    pub repo_branch: Option<String>,
    pub readme_url: Option<String>,
    pub installed_at: i64,
}

// 可发现的 Skill (来自仓库，未安装)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiscoverableSkill {
    pub key: String,
    pub name: String,
    pub description: String,
    pub directory: String,
    pub install_directory: String,
    pub readme_url: Option<String>,
    pub repo: SkillRepo,
    pub is_favorited: bool,
    pub is_installed: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SkillCliFlag {
    pub cli_type: String,
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SkillSharedDirGroup {
    pub directory: String,
    pub cli_types: Vec<String>,
}

// 已安装 Skill 响应
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstalledSkillResponse {
    pub id: String,
    pub name: String,
    pub description: Option<String>,
    pub directory: String,
    pub repo: Option<SkillRepo>,
    pub readme_url: Option<String>,
    pub installed_at: i64,
    pub cli_flags: Vec<SkillCliFlag>,
    pub exists_on_disk: bool,
    pub is_favorited: bool,
    pub can_favorite: bool,
    pub favorite_key: Option<String>,
    pub market_display: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct SkillFavorite {
    pub id: i64,
    pub skill_key: String,
    pub name: String,
    pub description: Option<String>,
    pub directory: String,
    pub readme_url: Option<String>,
    pub repo_name: String,
    pub repo_source: String,
    pub repo_branch: Option<String>,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SkillFavoriteItem {
    pub key: String,
    pub name: String,
    pub description: Option<String>,
    pub directory: String,
    pub readme_url: Option<String>,
    pub repo: SkillRepo,
    pub is_installed: bool,
}

// ==================== Request Logs 相关实体 ====================

/// Request log detail info (用于写入日志)
#[derive(Default)]
pub struct RequestLogInfo {
    pub client_headers: Option<String>,
    pub client_body: Option<String>,
    pub forward_url: Option<String>,
    pub forward_headers: Option<String>,
    pub forward_body: Option<String>,
    pub provider_headers: Option<String>,
    pub provider_body: Option<String>,
    pub error_message: Option<String>,
    /// 错误来源：gateway（网关生成）/ upstream（上游透传原文）
    pub error_source: Option<String>,
    /// 结构化错误码（gateway 错误时由前端按 logErrors.* 词条渲染）
    pub error_code: Option<String>,
    /// 结构化错误参数（JSON 对象字符串）
    pub error_params: Option<String>,
}

impl RequestLogInfo {
    /// 记录网关生成的错误：message 列存渲染文本兜底，来源/错误码/参数供前端按语言重渲染
    pub fn set_gateway_error(&mut self, code: &str, message: String, params: serde_json::Value) {
        self.error_message = Some(message);
        self.error_source = Some("gateway".to_string());
        self.error_code = Some(code.to_string());
        self.error_params = Some(params.to_string());
    }

    /// 记录上游透传的错误原文（不做翻译，仅原样保存）
    pub fn set_upstream_error(&mut self, message: String) {
        self.error_message = Some(message);
        self.error_source = Some("upstream".to_string());
        self.error_code = None;
        self.error_params = None;
    }
}

// Request Log Item (列表视图)
#[derive(Debug, Clone, Serialize, FromRow)]
pub struct RequestLogItem {
    pub id: i64,
    pub created_at: i64,
    pub finished_at: Option<i64>,
    pub cli_type: String,
    pub protocol: Option<String>,
    /// 真的走了协议转换时才有值：请求最终发给上游用的协议。
    pub upstream_protocol: Option<String>,
    pub provider_id: Option<i64>,
    pub profile: Option<String>,
    pub provider_name: String,
    pub model_id: Option<String>,
    pub status_code: Option<i64>,
    pub elapsed_ms: i64,
    pub first_byte_ms: i64,
    pub input_tokens: i64,
    pub cache_read_input_tokens: i64,
    pub cache_creation_input_tokens: i64,
    pub cache_creation_1h_input_tokens: i64,
    pub output_tokens: i64,
    pub total_cost: f64,
    /// 请求完成时固化的计费单价，费用由它算出来，不随目录价或倍率变化。
    #[sqlx(flatten)]
    #[serde(skip)]
    pub price: crate::services::cost::PriceSnapshot,
    /// 计费单价明细，读取时算出来，不落库。
    #[sqlx(skip)]
    pub cost: crate::services::cost::CostBreakdown,
    pub client_method: String,
    pub client_path: String,
    pub source_model: Option<String>,
    pub target_model: Option<String>,
}

// Request Log Detail (详情视图)
#[derive(Debug, Serialize, FromRow)]
pub struct RequestLogDetail {
    pub id: i64,
    pub created_at: i64,
    pub finished_at: Option<i64>,
    pub cli_type: String,
    pub protocol: Option<String>,
    /// 真的走了协议转换时才有值：请求最终发给上游用的协议。
    pub upstream_protocol: Option<String>,
    pub provider_id: Option<i64>,
    pub profile: Option<String>,
    pub provider_name: String,
    pub model_id: Option<String>,
    pub status_code: Option<i64>,
    pub elapsed_ms: i64,
    pub first_byte_ms: i64,
    pub input_tokens: i64,
    pub cache_read_input_tokens: i64,
    pub cache_creation_input_tokens: i64,
    pub cache_creation_1h_input_tokens: i64,
    pub output_tokens: i64,
    pub total_cost: f64,
    /// 请求完成时固化的计费单价，费用由它算出来，不随目录价或倍率变化。
    #[sqlx(flatten)]
    #[serde(skip)]
    pub price: crate::services::cost::PriceSnapshot,
    /// 计费单价明细，读取时算出来，不落库。
    #[sqlx(skip)]
    pub cost: crate::services::cost::CostBreakdown,
    pub client_method: String,
    pub client_path: String,
    pub client_headers: Option<String>,
    pub client_body: Option<String>,
    pub forward_url: Option<String>,
    pub forward_headers: Option<String>,
    pub forward_body: Option<String>,
    pub provider_headers: Option<String>,
    pub provider_body: Option<String>,
    pub error_message: Option<String>,
    /// 错误来源：gateway / upstream，旧数据为 NULL
    pub error_source: Option<String>,
    /// 结构化错误码，旧数据为 NULL
    pub error_code: Option<String>,
    /// 结构化错误参数（JSON 对象字符串），旧数据为 NULL
    pub error_params: Option<String>,
    pub source_model: Option<String>,
    pub target_model: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct PaginatedLogs {
    pub items: Vec<RequestLogItem>,
    pub total: i64,
    pub page: i64,
    pub page_size: i64,
}

// ==================== System Logs 相关实体 ====================

#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct SystemLog {
    pub id: i64,
    pub created_at: i64,
    pub event_type: String,
    pub message: String,
}

// System Log Item (用于列表视图)
#[derive(Debug, Serialize, sqlx::FromRow)]
pub struct SystemLogItem {
    pub id: i64,
    pub created_at: i64,
    pub event_type: String,
    pub message: String,
    /// 结构化消息键（前端 systemLogs.* 词条），旧数据为 NULL
    pub message_key: Option<String>,
    /// 结构化消息参数（JSON 对象字符串），旧数据为 NULL
    pub message_params: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct SystemLogListResponse {
    pub items: Vec<SystemLogItem>,
    pub total: i64,
    pub page: i64,
    pub page_size: i64,
}

// ==================== Usage Stats 相关实体 ====================

// Provider Stats (从 request_logs 聚合)
#[derive(Debug, Serialize)]
pub struct ProviderStatsResponse {
    pub provider_name: String,
    pub total_requests: i64,
    pub total_success: i64,
    pub total_tokens: i64,
    pub total_cache_read_tokens: i64,
    pub total_cache_creation_tokens: i64,
    pub total_elapsed_ms: i64,
    pub total_cost: f64,
    pub success_rate: f64,
}

#[derive(Debug, Serialize, FromRow)]
pub struct AdvancedStatsRow {
    pub date: String,
    pub cli_type: String,
    pub provider_name: String,
    pub model_id: String,
    pub total_requests: i64,
    pub total_success: i64,
    pub total_tokens: i64,
    pub total_input_tokens: i64,
    pub total_output_tokens: i64,
    pub total_cache_read_tokens: i64,
    pub total_cache_creation_tokens: i64,
    pub total_cost: f64,
}

// ==================== Session 相关实体 (非数据库) ====================

// Project Info (从文件系统读取)
#[derive(Debug, Serialize)]
pub struct ProjectInfo {
    pub name: String,
    pub display_name: String,
    pub full_path: String,
    pub session_count: i64,
    pub total_size: i64,
    pub last_modified: f64,
}

// Session Info (从文件系统读取)
#[derive(Debug, Serialize)]
pub struct SessionInfo {
    pub session_id: String,
    pub size: i64,
    pub mtime: f64,
    pub first_message: String,
    pub git_branch: String,
    pub summary: String,
}

#[derive(Debug, Serialize)]
pub struct PaginatedProjects {
    pub items: Vec<ProjectInfo>,
    pub total: i64,
    pub page: i64,
    pub page_size: i64,
}

#[derive(Debug, Serialize)]
pub struct PaginatedSessions {
    pub items: Vec<SessionInfo>,
    pub total: i64,
    pub page: i64,
    pub page_size: i64,
}

// Session Message (从会话文件解析)
#[derive(Debug)]
pub struct SessionMessage {
    pub role: String,
    pub content: String,
    pub timestamp: Option<i64>,
}

impl SessionMessage {
    const INJECTED_PREFIX: &'static str = "\u{1e}CCG_INJECTED\u{1e}";

    pub fn injected(mut self) -> Self {
        if !self.is_injected() {
            self.content = format!("{}{}", Self::INJECTED_PREFIX, self.content);
        }
        self
    }

    pub fn is_injected(&self) -> bool {
        self.content.starts_with(Self::INJECTED_PREFIX)
    }

    pub fn display_content(&self) -> &str {
        self.content
            .strip_prefix(Self::INJECTED_PREFIX)
            .unwrap_or(&self.content)
    }

    pub fn kind(&self) -> &str {
        if self.is_injected() {
            "injected"
        } else {
            self.role.as_str()
        }
    }
}

impl serde::Serialize for SessionMessage {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut state = serializer.serialize_struct("SessionMessage", 4)?;
        state.serialize_field("role", &self.role)?;
        state.serialize_field("content", self.display_content())?;
        state.serialize_field("timestamp", &self.timestamp)?;
        state.serialize_field("kind", self.kind())?;
        state.end()
    }
}

// ==================== System Status (非数据库) ====================

#[cfg(test)]
mod session_message_tests {
    use super::*;

    #[test]
    fn injected_message_serializes_kind_and_hides_marker() {
        let message = SessionMessage {
            role: "user".to_string(),
            content: "AGENTS.md".to_string(),
            timestamp: Some(1),
        }
        .injected();
        let value = serde_json::to_value(message).unwrap();
        assert_eq!(value["kind"], "injected");
        assert_eq!(value["content"], "AGENTS.md");
    }

    #[test]
    fn normal_message_keeps_role_as_kind() {
        let message = SessionMessage {
            role: "assistant".to_string(),
            content: "hello".to_string(),
            timestamp: None,
        };
        let value = serde_json::to_value(message).unwrap();
        assert_eq!(value["kind"], "assistant");
        assert_eq!(value["content"], "hello");
    }
}

#[derive(Debug, Serialize)]
pub struct SystemStatus {
    pub status: String,
    pub host: String,
    pub port: u16,
    pub gateway_url: String,
    pub error_message: Option<String>,
    /// 结构化错误码：bind_failed / serve_stopped，前端据此翻译，error_message 为原始详情
    pub error_code: Option<String>,
    pub host_env_override: bool,
    pub port_env_override: bool,
    pub data_dir: String,
    pub default_data_dir: String,
    pub data_dir_env_override: bool,
    pub log_file: bool,
    pub log_file_env_override: bool,
    pub log_level: String,
    pub log_level_env_override: bool,
    pub uptime: i64,
    pub version: String,
}

// ==================== Redaction 相关实体 ====================

#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct RedactionRule {
    pub id: i64,
    pub rule_key: Option<String>,
    pub name: String,
    pub category: String,
    pub kind: String,
    pub pattern: String,
    pub replacement: String,
    pub filter_mode: String,
    pub enabled: i64,
    pub is_builtin: i64,
    pub sort_order: i64,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct RedactionRuleResponse {
    pub id: i64,
    pub rule_key: Option<String>,
    pub name: String,
    pub category: String,
    pub kind: String,
    pub pattern: String,
    pub replacement: String,
    pub filter_mode: String,
    pub enabled: bool,
    pub is_builtin: bool,
    pub sort_order: i64,
    pub created_at: i64,
    pub updated_at: i64,
}

impl From<RedactionRule> for RedactionRuleResponse {
    fn from(r: RedactionRule) -> Self {
        Self {
            id: r.id,
            rule_key: r.rule_key,
            name: r.name,
            category: r.category,
            kind: r.kind,
            pattern: r.pattern,
            replacement: r.replacement,
            filter_mode: r.filter_mode,
            enabled: r.enabled != 0,
            is_builtin: r.is_builtin != 0,
            sort_order: r.sort_order,
            created_at: r.created_at,
            updated_at: r.updated_at,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct RedactionConfigResponse {
    pub enabled: bool,
    pub custom_rules_text: String,
    pub rules: Vec<RedactionRuleResponse>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct RedactionRuleUpdate {
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct RedactionMatchItem {
    pub rule_name: String,
    pub placeholder: String,
    pub original: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct RedactionTestResult {
    pub masked_text: String,
    pub restored_text: String,
    pub matches: Vec<RedactionMatchItem>,
}
