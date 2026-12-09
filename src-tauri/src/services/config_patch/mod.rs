mod cordis;
mod env;
mod json;
mod jsonc;
mod preset;
mod toml;
mod writer;
mod yaml;

use crate::db::models::{ConfigFormat, ConfigOperation, ConfigOperationKind};
use serde_json::Value;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct PatchContext {
    pub target_endpoint: String,
    pub target_token: String,
    pub agent_id: String,
}

#[derive(Debug, Clone)]
pub(super) struct ResolvedOperation {
    pub id: String,
    pub kind: ConfigOperationKind,
    pub path: Vec<String>,
    pub value: Option<Value>,
}

fn resolve_runtime_string(
    operation: &ConfigOperation,
    input: &str,
    context: &PatchContext,
) -> Result<String, String> {
    let mut output = String::with_capacity(input.len());
    let mut remaining = input;
    while let Some(start) = remaining.find('{') {
        output.push_str(&remaining[..start]);
        let candidate = &remaining[start..];
        let (placeholder, replacement) = if candidate.starts_with("{target.endpoint}") {
            if context.target_endpoint.is_empty() {
                return Err(crate::tr!(
                    "err.config_patch.missing_target_endpoint",
                    operation.id
                ));
            }
            ("{target.endpoint}", context.target_endpoint.as_str())
        } else if candidate.starts_with("{target.token}") {
            if context.target_token.is_empty() {
                return Err(crate::tr!(
                    "err.config_patch.missing_target_token",
                    operation.id
                ));
            }
            ("{target.token}", context.target_token.as_str())
        } else if candidate.starts_with("{agent.id}") {
            ("{agent.id}", context.agent_id.as_str())
        } else if candidate.starts_with("{target.")
            || candidate.starts_with("{agent.")
            || candidate.starts_with("{profile")
        {
            return Err(crate::tr!(
                "err.config_patch.unknown_template_variable",
                operation.id
            ));
        } else {
            output.push('{');
            remaining = &candidate[1..];
            continue;
        };
        output.push_str(replacement);
        remaining = &candidate[placeholder.len()..];
    }
    output.push_str(remaining);
    Ok(output)
}

fn resolve_runtime_value(
    operation: &ConfigOperation,
    value: &Value,
    context: &PatchContext,
) -> Result<Value, String> {
    match value {
        Value::String(value) => {
            resolve_runtime_string(operation, value, context).map(Value::String)
        }
        Value::Array(values) => values
            .iter()
            .map(|value| resolve_runtime_value(operation, value, context))
            .collect::<Result<Vec<_>, _>>()
            .map(Value::Array),
        Value::Object(values) => values
            .iter()
            .map(|(key, value)| {
                Ok((
                    resolve_runtime_string(operation, key, context)?,
                    resolve_runtime_value(operation, value, context)?,
                ))
            })
            .collect::<Result<serde_json::Map<_, _>, String>>()
            .map(Value::Object),
        _ => Ok(value.clone()),
    }
}

fn resolve_value(operation: &ConfigOperation, context: &PatchContext) -> Result<Value, String> {
    let value = operation
        .value
        .as_ref()
        .ok_or_else(|| crate::tr!("err.config_patch.missing_value", operation.id))?;
    resolve_runtime_value(operation, value, context)
}

fn resolve_operations(
    operations: &[ConfigOperation],
    context: &PatchContext,
) -> Result<Vec<ResolvedOperation>, String> {
    operations
        .iter()
        .map(|operation| {
            if operation.id.trim().is_empty() {
                return Err(crate::tr!("err.config_patch.operation_id_required"));
            }
            if operation.path.is_empty() || operation.path.iter().any(|part| part.is_empty()) {
                return Err(crate::tr!("err.config_patch.path_required", operation.id));
            }
            let writes_value = operation.op == ConfigOperationKind::Set;
            let value = if writes_value {
                Some(resolve_value(operation, context)?)
            } else {
                if operation.value.is_some() {
                    return Err(crate::tr!(
                        "err.config_patch.value_not_accepted",
                        operation.id
                    ));
                }
                None
            };
            Ok(ResolvedOperation {
                id: operation.id.clone(),
                kind: operation.op,
                path: operation.path.clone(),
                value,
            })
        })
        .collect()
}

pub fn patch_content(
    format: ConfigFormat,
    content: &str,
    operations: &[ConfigOperation],
    context: &PatchContext,
) -> Result<String, String> {
    let operations = resolve_operations(operations, context)?;
    match format {
        ConfigFormat::Json => json::patch(content, &operations),
        ConfigFormat::Jsonc => jsonc::patch(content, &operations),
        ConfigFormat::Toml => toml::patch(content, &operations),
        ConfigFormat::Yaml => yaml::patch(content, &operations),
        ConfigFormat::CordisYaml => cordis::patch(content, &operations),
        ConfigFormat::Env => env::patch(content, &operations),
    }
}

pub fn operations_applied(
    format: ConfigFormat,
    content: &str,
    operations: &[ConfigOperation],
    context: &PatchContext,
) -> Result<bool, String> {
    let patched = patch_content(format, content, operations, context)?;
    match format {
        ConfigFormat::Json => {
            let current: Value =
                serde_json::from_str(content).map_err(|error| error.to_string())?;
            let next: Value = serde_json::from_str(&patched).map_err(|error| error.to_string())?;
            Ok(current == next)
        }
        ConfigFormat::Jsonc => jsonc::equivalent(content, &patched),
        ConfigFormat::Toml => {
            let current: ::toml::Value =
                ::toml::from_str(content).map_err(|error| error.to_string())?;
            let next: ::toml::Value =
                ::toml::from_str(&patched).map_err(|error| error.to_string())?;
            Ok(current == next)
        }
        ConfigFormat::Yaml => {
            let current: Value =
                serde_yaml::from_str(content).map_err(|error| error.to_string())?;
            let next: Value = serde_yaml::from_str(&patched).map_err(|error| error.to_string())?;
            Ok(current == next)
        }
        ConfigFormat::Env => Ok(content == patched),
        ConfigFormat::CordisYaml => Ok(cordis::configs(content)? == cordis::configs(&patched)?
            && cordis::applied(content, &resolve_operations(operations, context)?)?),
    }
}

pub async fn patch_file(
    path: &Path,
    format: ConfigFormat,
    operations: &[ConfigOperation],
    context: &PatchContext,
) -> Result<PathBuf, String> {
    let path = path.to_path_buf();
    let operations = operations.to_vec();
    let context = context.clone();
    let task_path = path.clone();
    tokio::task::spawn_blocking(move || {
        let content = match std::fs::read_to_string(&task_path) {
            Ok(content) => content,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
            Err(error) => {
                return Err(crate::tr!(
                    "err.config_patch.read_file_failed",
                    task_path.display(),
                    error
                ));
            }
        };
        let next = patch_content(format, &content, &operations, &context)?;
        writer::write_atomic(&task_path, next.as_bytes())?;
        Ok(())
    })
    .await
    .map_err(|error| crate::tr!("err.config_patch.write_task_failed", error))??;
    Ok(path)
}

pub async fn write_atomic_json(path: &Path, value: &Value) -> Result<(), String> {
    let path = path.to_path_buf();
    let bytes = serde_json::to_vec_pretty(value).map_err(|error| error.to_string())?;
    tokio::task::spawn_blocking(move || writer::write_atomic(&path, &bytes))
        .await
        .map_err(|error| crate::tr!("err.config_patch.write_task_failed", error))?
}

pub async fn write_atomic_text(path: &Path, content: &str) -> Result<(), String> {
    write_atomic_text_with_privacy(path, content, false).await
}

pub async fn write_atomic_text_with_privacy(
    path: &Path,
    content: &str,
    private: bool,
) -> Result<(), String> {
    let path = path.to_path_buf();
    let bytes = content.as_bytes().to_vec();
    tokio::task::spawn_blocking(move || writer::write_atomic_with_privacy(&path, &bytes, private))
        .await
        .map_err(|error| crate::tr!("err.config_patch.write_task_failed", error))?
}

fn inverse_operation(operation: &ConfigOperation) -> Option<ConfigOperation> {
    if operation.preserve_on_remove {
        return None;
    }
    let op = match operation.op {
        ConfigOperationKind::Set => ConfigOperationKind::Remove,
        ConfigOperationKind::Remove => return None,
    };
    Some(ConfigOperation {
        id: format!("disable-{}", operation.id),
        op,
        file: operation.file.clone(),
        format: operation.format,
        private: operation.private,
        preserve_on_remove: false,
        path: operation.path.clone(),
        value: None,
    })
}

pub fn safely_remove_operations(
    format: ConfigFormat,
    content: &str,
    operations: &[ConfigOperation],
    context: &PatchContext,
) -> Result<String, String> {
    if content.trim().is_empty() {
        return Ok(content.to_string());
    }

    let mut current = content.to_string();
    for operation in operations {
        let Some(inverse) = inverse_operation(operation) else {
            continue;
        };
        let matches = if format == ConfigFormat::CordisYaml {
            let owned = yaml::to_string(&cordis::configs(&current)?)?;
            operations_applied(
                ConfigFormat::Yaml,
                &owned,
                std::slice::from_ref(operation),
                context,
            )
        } else {
            operations_applied(format, &current, std::slice::from_ref(operation), context)
        };
        if !matches.unwrap_or(false) {
            continue;
        }
        current = patch_content(format, &current, &[inverse], context)?;
    }
    Ok(current)
}

pub fn apply_preset(
    format: ConfigFormat,
    content: &str,
    preset_content: &str,
) -> Result<String, String> {
    if format == ConfigFormat::CordisYaml {
        return cordis::preset(content, preset_content, false);
    }
    preset::apply(format, content, preset_content)
}

pub fn safely_remove_preset(
    format: ConfigFormat,
    content: &str,
    preset_content: &str,
) -> Result<String, String> {
    if format == ConfigFormat::CordisYaml {
        return cordis::preset(content, preset_content, true);
    }
    preset::remove(format, content, preset_content)
}

pub fn reset_content(format: ConfigFormat, content: &str) -> Result<String, String> {
    if format == ConfigFormat::CordisYaml {
        cordis::reset(content)
    } else {
        Ok(String::new())
    }
}

pub fn has_cordis_block(content: &str) -> bool {
    cordis::has_block(content)
}

pub(crate) fn jsonc_mcp_contains(content: &str, servers_path: &[String], mcp_name: &str) -> bool {
    jsonc::mcp_contains(content, servers_path, mcp_name)
}

pub(crate) fn jsonc_mcp_sync(
    content: &str,
    servers_path: &[String],
    mcp_name: &str,
    mcp_config: Option<&Value>,
) -> Result<Option<String>, String> {
    jsonc::mcp_sync(content, servers_path, mcp_name, mcp_config)
}

pub fn validate_preset(format: ConfigFormat, content: &str) -> Result<(), String> {
    apply_preset(format, "", content).map(|_| ())
}

/// Remove fields owned by a mode before merging a global preset.
pub fn sanitize_preset(
    format: ConfigFormat,
    content: &str,
    operations: &[ConfigOperation],
    context: &PatchContext,
) -> Result<String, String> {
    if content.trim().is_empty() {
        return Ok(content.to_string());
    }
    let removals: Vec<ConfigOperation> = operations
        .iter()
        .filter_map(|operation| {
            let kind = match operation.op {
                ConfigOperationKind::Set => ConfigOperationKind::Remove,
                ConfigOperationKind::Remove => return None,
            };
            Some(ConfigOperation {
                id: format!("protect-{}", operation.id),
                op: kind,
                file: operation.file.clone(),
                format: operation.format,
                private: operation.private,
                preserve_on_remove: false,
                path: operation.path.clone(),
                value: None,
            })
        })
        .collect();
    if removals.is_empty() {
        return Ok(content.to_string());
    }
    patch_content(
        if format == ConfigFormat::CordisYaml {
            ConfigFormat::Yaml
        } else {
            format
        },
        content,
        &removals,
        context,
    )
}

#[cfg(test)]
mod template_tests {
    use super::*;
    use crate::db::models::AgentDefinition;
    use serde_json::Value;

    #[test]
    fn zcode_template_targets_desktop_and_cli() {
        let definition: AgentDefinition =
            serde_json::from_str(include_str!("../../../agent-definitions/zcode.json"))
                .expect("zcode template");
        assert!(definition
            .protocols
            .contains(&crate::db::models::Protocol::GeminiGenerateContent));

        let desktop_ops: Vec<_> = definition
            .features
            .provider_config
            .operations
            .iter()
            .filter(|operation| operation.file == "v2/config.json")
            .cloned()
            .collect();
        let cli_ops: Vec<_> = definition
            .features
            .provider_config
            .operations
            .iter()
            .filter(|operation| operation.file == "v2/provider_config.json")
            .cloned()
            .collect();
        assert!(!desktop_ops.is_empty());
        assert!(!cli_ops.is_empty());
        assert_eq!(
            desktop_ops.len() + cli_ops.len(),
            definition.features.provider_config.operations.len()
        );

        let context = PatchContext {
            target_endpoint: "https://gateway.test".to_string(),
            target_token: "ccg--zcode".to_string(),
            agent_id: "zcode".to_string(),
        };

        let existing_cli = serde_json::json!({
            "schemaVersion": 1,
            "config": {
                "providerConfigRules": {
                    "providerRules": [
                        {
                            "providerId": "user-custom",
                            "baseUrl": "https://user.example",
                            "enabled": true
                        }
                    ]
                }
            }
        });
        let existing_str = serde_json::to_string_pretty(&existing_cli).unwrap();
        let patched_cli = patch_content(ConfigFormat::Json, &existing_str, &cli_ops, &context)
            .expect("patch zcode cli");
        let parsed: Value = serde_json::from_str(&patched_cli).unwrap();
        let rules = parsed["config"]["providerConfigRules"]["providerRules"]
            .as_array()
            .expect("providerRules array");
        assert_eq!(rules.len(), 3);
        assert_eq!(rules[0]["providerId"], "user-custom");
        assert_eq!(rules[1]["providerId"], "ccg-openai");
        assert_eq!(rules[1]["baseUrl"], "https://gateway.test/v1");
        assert_eq!(rules[1]["apiKey"], "ccg--zcode");
        assert_eq!(rules[1]["enabled"], true);
        assert_eq!(rules[2]["providerId"], "ccg-anthropic");
        assert_eq!(rules[2]["baseUrl"], "https://gateway.test");
        assert_eq!(rules[2]["apiKey"], "ccg--zcode");

        assert!(
            operations_applied(ConfigFormat::Json, &patched_cli, &cli_ops, &context)
                .expect("cli ops applied")
        );

        let cleaned =
            safely_remove_operations(ConfigFormat::Json, &patched_cli, &cli_ops, &context)
                .expect("remove zcode cli ops");
        let cleaned_val: Value = serde_json::from_str(&cleaned).unwrap();
        assert_eq!(cleaned_val, existing_cli);

        let from_empty =
            patch_content(ConfigFormat::Json, "{}", &cli_ops, &context).expect("patch empty");
        let cleaned_empty =
            safely_remove_operations(ConfigFormat::Json, &from_empty, &cli_ops, &context)
                .expect("clean empty");
        let cleaned_empty_val: Value = serde_json::from_str(&cleaned_empty).unwrap();
        assert_eq!(cleaned_empty_val, serde_json::json!({ "schemaVersion": 1 }));
    }

    #[test]
    fn json_array_selector_supports_partial_and_full_removal() {
        let context = PatchContext {
            target_endpoint: "https://gateway.test".to_string(),
            target_token: "token-1".to_string(),
            agent_id: "zcode".to_string(),
        };
        let ops = vec![
            ConfigOperation {
                id: "set-url".to_string(),
                op: ConfigOperationKind::Set,
                file: "test.json".to_string(),
                format: ConfigFormat::Json,
                private: false,
                preserve_on_remove: false,
                path: vec![
                    "rules".to_string(),
                    "@providerId=ccg".to_string(),
                    "baseUrl".to_string(),
                ],
                value: Some(Value::String("{target.endpoint}".to_string())),
            },
            ConfigOperation {
                id: "set-key".to_string(),
                op: ConfigOperationKind::Set,
                file: "test.json".to_string(),
                format: ConfigFormat::Json,
                private: false,
                preserve_on_remove: false,
                path: vec![
                    "rules".to_string(),
                    "@providerId=ccg".to_string(),
                    "apiKey".to_string(),
                ],
                value: Some(Value::String("{target.token}".to_string())),
            },
        ];

        let patched = patch_content(ConfigFormat::Json, "{}", &ops, &context).unwrap();
        let remove_key = vec![ConfigOperation {
            id: "rm-key".to_string(),
            op: ConfigOperationKind::Remove,
            file: "test.json".to_string(),
            format: ConfigFormat::Json,
            private: false,
            preserve_on_remove: false,
            path: vec![
                "rules".to_string(),
                "@providerId=ccg".to_string(),
                "apiKey".to_string(),
            ],
            value: None,
        }];
        let partial = patch_content(ConfigFormat::Json, &patched, &remove_key, &context).unwrap();
        let partial_val: Value = serde_json::from_str(&partial).unwrap();
        assert_eq!(
            partial_val,
            serde_json::json!({
                "rules": [{ "providerId": "ccg", "baseUrl": "https://gateway.test" }]
            })
        );

        let full_clean =
            safely_remove_operations(ConfigFormat::Json, &patched, &ops, &context).unwrap();
        let full_val: Value = serde_json::from_str(&full_clean).unwrap();
        assert_eq!(full_val, serde_json::json!({}));
    }

    #[test]
    fn opencode_template_uses_v2_provider_keys() {
        let definition: AgentDefinition =
            serde_json::from_str(include_str!("../../../agent-definitions/opencode.json"))
                .expect("opencode template");
        let operations = definition.features.provider_config.operations;
        let context = PatchContext {
            target_endpoint: "https://gateway.test".to_string(),
            target_token: "token-123".to_string(),
            agent_id: "opencode".to_string(),
        };
        let output = patch_content(ConfigFormat::Jsonc, "{}", &operations, &context).unwrap();
        let value: Value = serde_json::from_str(&output).unwrap();

        assert_eq!(
            value["providers"]["anthropic"]["settings"]["baseURL"],
            "https://gateway.test/v1"
        );
        assert_eq!(
            value["providers"]["openai"]["settings"]["apiKey"],
            "token-123"
        );
        assert!(value.get("provider").is_none());
        assert_eq!(
            definition.features.mcp.servers_path,
            vec!["mcp".to_string(), "servers".to_string()]
        );
    }

    #[test]
    fn jsonc_preset_and_mcp_preserve_comments() {
        let target = "{\n  // keep comment\n  \"theme\": \"dark\"\n}\n";
        let preset = "{\n  // preset comment\n  \"model\": \"claude-sonnet-4-6\"\n}\n";

        let applied = apply_preset(ConfigFormat::Jsonc, target, preset).expect("apply jsonc preset");
        assert!(applied.contains("// keep comment"));
        assert!(applied.contains("\"model\": \"claude-sonnet-4-6\""));

        let removed =
            safely_remove_preset(ConfigFormat::Jsonc, &applied, preset).expect("remove jsonc preset");
        assert!(removed.contains("// keep comment"));
        assert!(!removed.contains("\"claude-sonnet-4-6\""));

        let servers_path = vec!["mcpServers".to_string()];
        let synced = jsonc_mcp_sync(
            target,
            &servers_path,
            "context7",
            Some(&serde_json::json!({ "command": "npx" })),
        )
        .expect("sync jsonc mcp")
        .expect("updated jsonc");
        assert!(synced.contains("// keep comment"));
        assert!(jsonc_mcp_contains(&synced, &servers_path, "context7"));

        let cleared = jsonc_mcp_sync(&synced, &servers_path, "context7", None)
            .expect("remove jsonc mcp")
            .expect("updated jsonc");
        assert!(cleared.contains("// keep comment"));
        assert!(!jsonc_mcp_contains(&cleared, &servers_path, "context7"));
    }
}

#[cfg(test)]
mod kimi_template_tests {
    use super::*;
    use crate::db::models::AgentDefinition;
    use serde_json::Value;

    #[test]
    fn kimi_template_sets_provider_protocols_and_paths() {
        let definition: AgentDefinition =
            serde_json::from_str(include_str!("../../../agent-definitions/kimi_code.json"))
                .expect("kimi template");
        assert_eq!(
            definition.protocols,
            vec![
                crate::db::models::Protocol::OpenaiResponses,
                crate::db::models::Protocol::OpenaiChat,
                crate::db::models::Protocol::AnthropicMessages,
            ]
        );
        let operations = definition.features.provider_config.operations;
        let context = PatchContext {
            target_endpoint: "https://gateway.test".to_string(),
            target_token: "token-123".to_string(),
            agent_id: "kimi_code".to_string(),
        };
        let output = patch_content(ConfigFormat::Toml, "", &operations, &context).unwrap();
        let value: ::toml::Value = ::toml::from_str(&output).unwrap();

        assert_eq!(
            value["providers"]["anthropic"]["type"].as_str(),
            Some("anthropic")
        );
        assert_eq!(
            value["providers"]["anthropic"]["base_url"].as_str(),
            Some("https://gateway.test")
        );
        assert_eq!(
            value["providers"]["anthropic"]["api_key"].as_str(),
            Some("token-123")
        );
        assert_eq!(
            value["providers"]["openai"]["type"].as_str(),
            Some("openai_responses")
        );
        assert_eq!(
            value["providers"]["openai"]["base_url"].as_str(),
            Some("https://gateway.test")
        );
        assert_eq!(
            value["providers"]["openai-chat"]["type"].as_str(),
            Some("openai")
        );
        assert_eq!(
            value["providers"]["openai-chat"]["api_key"].as_str(),
            Some("token-123")
        );
        assert_eq!(
            value["models"]["ccg-anthropic/claude"]["provider"].as_str(),
            Some("anthropic")
        );
        assert_eq!(
            value["models"]["ccg-anthropic/claude"]["model"].as_str(),
            Some("claude-sonnet-4-6")
        );
        assert_eq!(
            value["models"]["ccg-anthropic/claude"]["max_context_size"].as_integer(),
            Some(200000)
        );
        assert_eq!(
            value["models"]["ccg-openai/gpt"]["provider"].as_str(),
            Some("openai")
        );
        assert_eq!(
            value["models"]["ccg-openai/gpt"]["model"].as_str(),
            Some("gpt-5.2")
        );
        assert_eq!(
            value["models"]["ccg-openai/gpt"]["max_context_size"].as_integer(),
            Some(400000)
        );

        let cleaned =
            safely_remove_operations(ConfigFormat::Toml, &output, &operations, &context).unwrap();
        let cleaned_val: ::toml::Value = ::toml::from_str(&cleaned).unwrap();
        assert!(cleaned_val.get("providers").is_none());
        assert!(cleaned_val.get("models").is_none());

        let raw: Value =
            serde_json::from_str(include_str!("../../../agent-definitions/kimi_code.json"))
                .expect("kimi template json");
        assert_eq!(raw["config_dir_env"], "KIMI_CODE_HOME");
        assert_eq!(
            raw["features"]["official_login"]["operations"][0]["file"],
            "credentials/kimi-code.json"
        );
        assert_eq!(
            raw["features"]["official_login"]["managed_config"]["provider"],
            "managed:kimi-code"
        );
        assert_eq!(
            raw["features"]["official_login"]["managed_config"]["oauth_key"],
            "oauth/kimi-code"
        );
        assert_eq!(
            raw["features"]["official_login"]["managed_config"]["oauth_storage"],
            "file"
        );
    }
}

#[cfg(test)]
mod agent_template_path_tests {
    use crate::db::models::{AgentDefinition, Protocol};

    fn definition(source: &str) -> AgentDefinition {
        serde_json::from_str(source).expect("agent template")
    }

    fn first_operation_file(definition: &AgentDefinition) -> Option<&str> {
        definition
            .features
            .provider_config
            .operations
            .first()
            .map(|operation| operation.file.as_str())
    }

    #[test]
    fn pi_template_uses_settings_and_auth_files() {
        let definition = definition(include_str!("../../../agent-definitions/pi.json"));
        assert_eq!(definition.config_dir, "~/.pi/agent");
        assert_eq!(
            definition.config_dir_env.as_deref(),
            Some("PI_CODING_AGENT_DIR")
        );
        assert_eq!(
            definition.features.global_preset.file.as_deref(),
            Some("settings.json")
        );
        assert_eq!(
            definition.features.global_preset.format,
            Some(crate::db::models::ConfigFormat::Jsonc)
        );
        assert_eq!(first_operation_file(&definition), Some("models.json"));

        assert!(definition.features.official_login.enabled);
        let operation = definition
            .features
            .official_login
            .operations
            .first()
            .expect("pi auth operation");
        assert_eq!(operation.file, "auth.json");
        assert_eq!(
            operation
                .content_from
                .as_ref()
                .map(|source| source.file_id.as_str()),
            Some("pi_auth")
        );
    }

    #[test]
    fn omp_template_uses_config_yml_for_global_preset() {
        let definition = definition(include_str!("../../../agent-definitions/omp.json"));
        assert_eq!(
            definition.features.global_preset.file.as_deref(),
            Some("agent/config.yml")
        );
        assert_eq!(first_operation_file(&definition), Some("agent/models.yml"));
    }

    #[test]
    fn grok_template_identifies_cli_and_shell() {
        let definition = definition(include_str!("../../../agent-definitions/grok.json"));
        assert!(definition
            .user_agent
            .iter()
            .any(|value| value == "grok-cli"));
        assert!(definition
            .user_agent
            .iter()
            .any(|value| value == "grok-shell"));
    }

    #[test]
    fn custom_provider_agents_declare_openai_chat() {
        for (name, source) in [
            (
                "opencode",
                include_str!("../../../agent-definitions/opencode.json"),
            ),
            (
                "zcode",
                include_str!("../../../agent-definitions/zcode.json"),
            ),
            ("grok", include_str!("../../../agent-definitions/grok.json")),
        ] {
            let definition = definition(source);
            assert!(
                definition.protocols.contains(&Protocol::OpenaiChat),
                "{name} should declare openai_chat"
            );
        }
    }

    #[test]
    fn dsh_template_enables_readonly_sessions() {
        let definition = definition(include_str!(
            "../../../agent-definitions/deepseek_harness.json"
        ));
        assert!(definition.features.sessions.enabled);
        assert_eq!(definition.features.sessions.adapter.as_deref(), Some("dsh"));
    }
}
