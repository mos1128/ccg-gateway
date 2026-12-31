use std::collections::HashMap;

/// 列定义
#[derive(Debug, Clone)]
pub struct ColumnDefinition {
    pub name: String,
    pub data_type: String,
    pub nullable: bool,
    pub default_value: Option<String>,
}

impl ColumnDefinition {
    pub fn to_sql(&self) -> String {
        let mut parts = vec![self.name.clone(), self.data_type.clone()];

        if !self.nullable {
            parts.push("NOT NULL".to_string());
        }

        if let Some(ref default) = self.default_value {
            parts.push(format!("DEFAULT {}", default));
        }

        parts.join(" ")
    }
}

#[derive(Debug, Clone)]
pub struct IndexDefinition {
    pub name: String,
    pub table: String,
    pub columns: Vec<String>,
}

impl IndexDefinition {
    pub fn to_create_sql(&self) -> String {
        format!(
            "CREATE INDEX IF NOT EXISTS {} ON {} ({})",
            self.name,
            self.table,
            self.columns.join(", ")
        )
    }
}

/// 表定义
#[derive(Debug, Clone)]
pub struct TableDefinition {
    pub name: String,
    pub columns: Vec<ColumnDefinition>,
    pub primary_key: Vec<String>,
    pub unique_constraints: Vec<Vec<String>>,
}

impl TableDefinition {
    /// 生成 CREATE TABLE SQL
    pub fn to_create_sql(&self) -> String {
        let mut sql = format!("CREATE TABLE IF NOT EXISTS {} (\n", self.name);

        // 列定义
        let column_defs: Vec<String> = self
            .columns
            .iter()
            .map(|col| format!("    {}", col.to_sql()))
            .collect();

        sql.push_str(&column_defs.join(",\n"));

        // 主键
        if !self.primary_key.is_empty() {
            sql.push_str(",\n    PRIMARY KEY (");
            sql.push_str(&self.primary_key.join(", "));
            sql.push(')');
        }

        // 唯一约束
        for unique_cols in &self.unique_constraints {
            sql.push_str(",\n    UNIQUE(");
            sql.push_str(&unique_cols.join(", "));
            sql.push(')');
        }

        sql.push_str("\n)");
        sql
    }
}

/// 数据库 Schema
#[derive(Debug, Clone)]
pub struct DatabaseSchema {
    pub version: i64,
    pub tables: HashMap<String, TableDefinition>,
    pub indexes: Vec<IndexDefinition>,
}

impl DatabaseSchema {
    /// 获取当前主数据库 Schema
    pub fn current() -> Self {
        Self {
            version: 49,
            tables: Self::define_main_tables(),
            indexes: Vec::new(),
        }
    }

    /// 获取日志数据库 Schema
    pub fn log_schema() -> Self {
        Self {
            version: 21,
            tables: Self::define_log_tables(),
            indexes: Self::define_log_indexes(),
        }
    }

    /// 生成所有表的 CREATE SQL
    pub fn to_create_all_sql(&self) -> Vec<String> {
        let mut sql: Vec<String> = self
            .tables
            .values()
            .map(|table| table.to_create_sql())
            .collect();
        sql.extend(self.indexes.iter().map(|index| index.to_create_sql()));
        sql
    }

    /// 定义主数据库表
    fn define_main_tables() -> HashMap<String, TableDefinition> {
        let mut tables = HashMap::new();

        // providers 表
        tables.insert(
            "providers".to_string(),
            TableDefinition {
                name: "providers".to_string(),
                columns: vec![
                    ColumnDefinition {
                        name: "id".to_string(),
                        data_type: "INTEGER".to_string(),
                        nullable: false,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "cli_type".to_string(),
                        data_type: "TEXT".to_string(),
                        nullable: false,
                        default_value: Some("'claude_code'".to_string()),
                    },
                    ColumnDefinition {
                        name: "profile".to_string(),
                        data_type: "TEXT".to_string(),
                        nullable: false,
                        default_value: Some("'default'".to_string()),
                    },
                    ColumnDefinition {
                        name: "protocol".to_string(),
                        data_type: "TEXT".to_string(),
                        nullable: false,
                        default_value: Some("'anthropic_messages'".to_string()),
                    },
                    ColumnDefinition {
                        name: "name".to_string(),
                        data_type: "TEXT".to_string(),
                        nullable: false,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "base_url".to_string(),
                        data_type: "TEXT".to_string(),
                        nullable: false,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "api_key".to_string(),
                        data_type: "TEXT".to_string(),
                        nullable: false,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "enabled".to_string(),
                        data_type: "INTEGER".to_string(),
                        nullable: false,
                        default_value: Some("1".to_string()),
                    },
                    ColumnDefinition {
                        name: "consecutive_failures".to_string(),
                        data_type: "INTEGER".to_string(),
                        nullable: false,
                        default_value: Some("0".to_string()),
                    },
                    ColumnDefinition {
                        name: "blacklisted_until".to_string(),
                        data_type: "INTEGER".to_string(),
                        nullable: true,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "sort_order".to_string(),
                        data_type: "INTEGER".to_string(),
                        nullable: false,
                        default_value: Some("0".to_string()),
                    },
                    ColumnDefinition {
                        name: "created_at".to_string(),
                        data_type: "INTEGER".to_string(),
                        nullable: false,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "custom_useragent".to_string(),
                        data_type: "TEXT".to_string(),
                        nullable: true,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "updated_at".to_string(),
                        data_type: "INTEGER".to_string(),
                        nullable: false,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "price_multiplier".to_string(),
                        data_type: "REAL".to_string(),
                        nullable: false,
                        default_value: Some("1".to_string()),
                    },
                    ColumnDefinition {
                        name: "translate_max_tokens".to_string(),
                        data_type: "INTEGER".to_string(),
                        nullable: false,
                        default_value: Some("32000".to_string()),
                    },
                    ColumnDefinition {
                        name: "redaction_mode".to_string(),
                        data_type: "TEXT".to_string(),
                        nullable: false,
                        default_value: Some("'inherit'".to_string()),
                    },
                ],
                primary_key: vec!["id".to_string()],
                unique_constraints: vec![vec![
                    "cli_type".to_string(),
                    "profile".to_string(),
                    "name".to_string(),
                ]],
            },
        );

        // provider_profiles 表
        tables.insert(
            "provider_profiles".to_string(),
            TableDefinition {
                name: "provider_profiles".to_string(),
                columns: vec![
                    ColumnDefinition {
                        name: "cli_type".to_string(),
                        data_type: "TEXT".to_string(),
                        nullable: false,
                        default_value: Some("'claude_code'".to_string()),
                    },
                    ColumnDefinition {
                        name: "name".to_string(),
                        data_type: "TEXT".to_string(),
                        nullable: false,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "sort_order".to_string(),
                        data_type: "INTEGER".to_string(),
                        nullable: false,
                        default_value: Some("0".to_string()),
                    },
                    ColumnDefinition {
                        name: "created_at".to_string(),
                        data_type: "INTEGER".to_string(),
                        nullable: false,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "updated_at".to_string(),
                        data_type: "INTEGER".to_string(),
                        nullable: false,
                        default_value: None,
                    },
                ],
                primary_key: vec!["cli_type".to_string(), "name".to_string()],
                unique_constraints: vec![],
            },
        );

        // provider_model_map 表
        tables.insert(
            "provider_model_map".to_string(),
            TableDefinition {
                name: "provider_model_map".to_string(),
                columns: vec![
                    ColumnDefinition {
                        name: "id".to_string(),
                        data_type: "INTEGER".to_string(),
                        nullable: false,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "provider_id".to_string(),
                        data_type: "INTEGER".to_string(),
                        nullable: false,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "source_model".to_string(),
                        data_type: "TEXT".to_string(),
                        nullable: false,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "target_model".to_string(),
                        data_type: "TEXT".to_string(),
                        nullable: false,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "enabled".to_string(),
                        data_type: "INTEGER".to_string(),
                        nullable: false,
                        default_value: Some("1".to_string()),
                    },
                ],
                primary_key: vec!["id".to_string()],
                unique_constraints: vec![vec![
                    "provider_id".to_string(),
                    "source_model".to_string(),
                ]],
            },
        );

        // provider_model_blacklist 表
        tables.insert(
            "provider_model_blacklist".to_string(),
            TableDefinition {
                name: "provider_model_blacklist".to_string(),
                columns: vec![
                    ColumnDefinition {
                        name: "id".to_string(),
                        data_type: "INTEGER".to_string(),
                        nullable: false,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "provider_id".to_string(),
                        data_type: "INTEGER".to_string(),
                        nullable: false,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "model_pattern".to_string(),
                        data_type: "TEXT".to_string(),
                        nullable: false,
                        default_value: None,
                    },
                ],
                primary_key: vec!["id".to_string()],
                unique_constraints: vec![vec![
                    "provider_id".to_string(),
                    "model_pattern".to_string(),
                ]],
            },
        );

        // provider_blacklist_tier 表：阶梯熔断档位。连续失败命中某档的
        // failure_count 即按该档 blacklist_minutes 拉黑；档位只增不减，
        // 失败计数跨冷却保留，服务商成功一次才清零。
        tables.insert(
            "provider_blacklist_tier".to_string(),
            TableDefinition {
                name: "provider_blacklist_tier".to_string(),
                columns: vec![
                    ColumnDefinition {
                        name: "id".to_string(),
                        data_type: "INTEGER".to_string(),
                        nullable: false,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "provider_id".to_string(),
                        data_type: "INTEGER".to_string(),
                        nullable: false,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "failure_count".to_string(),
                        data_type: "INTEGER".to_string(),
                        nullable: false,
                        default_value: Some("5".to_string()),
                    },
                    ColumnDefinition {
                        name: "blacklist_minutes".to_string(),
                        data_type: "INTEGER".to_string(),
                        nullable: false,
                        default_value: Some("10".to_string()),
                    },
                    ColumnDefinition {
                        name: "created_at".to_string(),
                        data_type: "INTEGER".to_string(),
                        nullable: false,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "updated_at".to_string(),
                        data_type: "INTEGER".to_string(),
                        nullable: false,
                        default_value: None,
                    },
                ],
                primary_key: vec!["id".to_string()],
                unique_constraints: vec![vec![
                    "provider_id".to_string(),
                    "failure_count".to_string(),
                ]],
            },
        );

        // model_price_catalog 表：外部价格源的最后一次成功快照。
        tables.insert(
            "model_price_catalog".to_string(),
            TableDefinition {
                name: "model_price_catalog".to_string(),
                columns: vec![
                    ColumnDefinition {
                        name: "model_key".to_string(),
                        data_type: "TEXT".to_string(),
                        nullable: false,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "model_name".to_string(),
                        data_type: "TEXT".to_string(),
                        nullable: false,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "source_provider".to_string(),
                        data_type: "TEXT".to_string(),
                        nullable: true,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "input_price_per_m".to_string(),
                        data_type: "REAL".to_string(),
                        nullable: false,
                        default_value: Some("0".to_string()),
                    },
                    ColumnDefinition {
                        name: "output_price_per_m".to_string(),
                        data_type: "REAL".to_string(),
                        nullable: false,
                        default_value: Some("0".to_string()),
                    },
                    ColumnDefinition {
                        name: "cache_read_price_per_m".to_string(),
                        data_type: "REAL".to_string(),
                        nullable: false,
                        default_value: Some("0".to_string()),
                    },
                    ColumnDefinition {
                        name: "cache_creation_price_per_m".to_string(),
                        data_type: "REAL".to_string(),
                        nullable: false,
                        default_value: Some("0".to_string()),
                    },
                    // 长上下文分层价，JSON 数组，无分层时为 NULL。
                    ColumnDefinition {
                        name: "tiers".to_string(),
                        data_type: "TEXT".to_string(),
                        nullable: true,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "fetched_at".to_string(),
                        data_type: "INTEGER".to_string(),
                        nullable: false,
                        default_value: None,
                    },
                ],
                primary_key: vec!["model_key".to_string()],
                unique_constraints: vec![],
            },
        );

        // model_price_overrides 表：用户自定义的模型别名或固定单价覆写（优先于官方目录）。
        tables.insert(
            "model_price_overrides".to_string(),
            TableDefinition {
                name: "model_price_overrides".to_string(),
                columns: vec![
                    ColumnDefinition {
                        name: "id".to_string(),
                        data_type: "INTEGER".to_string(),
                        nullable: false,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "model_pattern".to_string(),
                        data_type: "TEXT".to_string(),
                        nullable: false,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "alias_model".to_string(),
                        data_type: "TEXT".to_string(),
                        nullable: true,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "input_price_per_m".to_string(),
                        data_type: "REAL".to_string(),
                        nullable: false,
                        default_value: Some("0".to_string()),
                    },
                    ColumnDefinition {
                        name: "output_price_per_m".to_string(),
                        data_type: "REAL".to_string(),
                        nullable: false,
                        default_value: Some("0".to_string()),
                    },
                    ColumnDefinition {
                        name: "cache_read_price_per_m".to_string(),
                        data_type: "REAL".to_string(),
                        nullable: false,
                        default_value: Some("0".to_string()),
                    },
                    ColumnDefinition {
                        name: "cache_creation_price_per_m".to_string(),
                        data_type: "REAL".to_string(),
                        nullable: false,
                        default_value: Some("0".to_string()),
                    },
                    ColumnDefinition {
                        name: "cache_creation_1h_price_per_m".to_string(),
                        data_type: "REAL".to_string(),
                        nullable: true,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "updated_at".to_string(),
                        data_type: "INTEGER".to_string(),
                        nullable: false,
                        default_value: None,
                    },
                ],
                primary_key: vec!["id".to_string()],
                unique_constraints: vec![vec!["model_pattern".to_string()]],
            },
        );

        // price_sync_state 表：价格目录同步状态，失败时保留旧快照。
        tables.insert(
            "price_sync_state".to_string(),
            TableDefinition {
                name: "price_sync_state".to_string(),
                columns: vec![
                    ColumnDefinition {
                        name: "id".to_string(),
                        data_type: "INTEGER".to_string(),
                        nullable: false,
                        default_value: Some("1".to_string()),
                    },
                    ColumnDefinition {
                        name: "last_attempt_at".to_string(),
                        data_type: "INTEGER".to_string(),
                        nullable: true,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "last_success_at".to_string(),
                        data_type: "INTEGER".to_string(),
                        nullable: true,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "last_error".to_string(),
                        data_type: "TEXT".to_string(),
                        nullable: true,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "model_count".to_string(),
                        data_type: "INTEGER".to_string(),
                        nullable: false,
                        default_value: Some("0".to_string()),
                    },
                    ColumnDefinition {
                        name: "updated_at".to_string(),
                        data_type: "INTEGER".to_string(),
                        nullable: false,
                        default_value: None,
                    },
                ],
                primary_key: vec!["id".to_string()],
                unique_constraints: vec![],
            },
        );

        // provider_models 表：服务商模型快照，手动模型和自动模型分开保留。
        tables.insert(
            "provider_models".to_string(),
            TableDefinition {
                name: "provider_models".to_string(),
                columns: vec![
                    ColumnDefinition {
                        name: "id".to_string(),
                        data_type: "INTEGER".to_string(),
                        nullable: false,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "provider_id".to_string(),
                        data_type: "INTEGER".to_string(),
                        nullable: false,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "model_name".to_string(),
                        data_type: "TEXT".to_string(),
                        nullable: false,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "source".to_string(),
                        data_type: "TEXT".to_string(),
                        nullable: false,
                        default_value: Some("'auto'".to_string()),
                    },
                    ColumnDefinition {
                        name: "enabled".to_string(),
                        data_type: "INTEGER".to_string(),
                        nullable: false,
                        default_value: Some("1".to_string()),
                    },
                    ColumnDefinition {
                        name: "first_seen_at".to_string(),
                        data_type: "INTEGER".to_string(),
                        nullable: false,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "last_seen_at".to_string(),
                        data_type: "INTEGER".to_string(),
                        nullable: false,
                        default_value: None,
                    },
                ],
                primary_key: vec!["id".to_string()],
                unique_constraints: vec![vec!["provider_id".to_string(), "model_name".to_string()]],
            },
        );

        // provider_model_sync_state 表：每个服务商的模型同步状态。
        tables.insert(
            "provider_model_sync_state".to_string(),
            TableDefinition {
                name: "provider_model_sync_state".to_string(),
                columns: vec![
                    ColumnDefinition {
                        name: "provider_id".to_string(),
                        data_type: "INTEGER".to_string(),
                        nullable: false,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "last_attempt_at".to_string(),
                        data_type: "INTEGER".to_string(),
                        nullable: true,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "last_success_at".to_string(),
                        data_type: "INTEGER".to_string(),
                        nullable: true,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "last_error".to_string(),
                        data_type: "TEXT".to_string(),
                        nullable: true,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "model_count".to_string(),
                        data_type: "INTEGER".to_string(),
                        nullable: false,
                        default_value: Some("0".to_string()),
                    },
                    ColumnDefinition {
                        name: "updated_at".to_string(),
                        data_type: "INTEGER".to_string(),
                        nullable: false,
                        default_value: None,
                    },
                ],
                primary_key: vec!["provider_id".to_string()],
                unique_constraints: vec![],
            },
        );

        // scheduled_tasks 表
        tables.insert(
            "scheduled_tasks".to_string(),
            TableDefinition {
                name: "scheduled_tasks".to_string(),
                columns: vec![
                    ColumnDefinition {
                        name: "id".to_string(),
                        data_type: "INTEGER".to_string(),
                        nullable: false,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "name".to_string(),
                        data_type: "TEXT".to_string(),
                        nullable: false,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "task_type".to_string(),
                        data_type: "TEXT".to_string(),
                        nullable: false,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "enabled".to_string(),
                        data_type: "INTEGER".to_string(),
                        nullable: false,
                        default_value: Some("1".to_string()),
                    },
                    ColumnDefinition {
                        name: "schedule_type".to_string(),
                        data_type: "TEXT".to_string(),
                        nullable: false,
                        default_value: Some("'interval'".to_string()),
                    },
                    ColumnDefinition {
                        name: "schedule_expr".to_string(),
                        data_type: "TEXT".to_string(),
                        nullable: false,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "payload_json".to_string(),
                        data_type: "TEXT".to_string(),
                        nullable: false,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "retry_limit".to_string(),
                        data_type: "INTEGER".to_string(),
                        nullable: false,
                        default_value: Some("3".to_string()),
                    },
                    ColumnDefinition {
                        name: "retry_interval_minutes".to_string(),
                        data_type: "INTEGER".to_string(),
                        nullable: false,
                        default_value: Some("10".to_string()),
                    },
                    ColumnDefinition {
                        name: "retry_count".to_string(),
                        data_type: "INTEGER".to_string(),
                        nullable: false,
                        default_value: Some("0".to_string()),
                    },
                    ColumnDefinition {
                        name: "last_run_at".to_string(),
                        data_type: "INTEGER".to_string(),
                        nullable: true,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "next_run_at".to_string(),
                        data_type: "INTEGER".to_string(),
                        nullable: false,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "last_status".to_string(),
                        data_type: "TEXT".to_string(),
                        nullable: false,
                        default_value: Some("'pending'".to_string()),
                    },
                    ColumnDefinition {
                        name: "last_error".to_string(),
                        data_type: "TEXT".to_string(),
                        nullable: true,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "created_at".to_string(),
                        data_type: "INTEGER".to_string(),
                        nullable: false,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "updated_at".to_string(),
                        data_type: "INTEGER".to_string(),
                        nullable: false,
                        default_value: None,
                    },
                ],
                primary_key: vec!["id".to_string()],
                unique_constraints: vec![],
            },
        );

        // gateway_settings 表
        tables.insert(
            "gateway_settings".to_string(),
            TableDefinition {
                name: "gateway_settings".to_string(),
                columns: vec![
                    ColumnDefinition {
                        name: "id".to_string(),
                        data_type: "INTEGER".to_string(),
                        nullable: false,
                        default_value: Some("1".to_string()),
                    },
                    ColumnDefinition {
                        name: "debug_log".to_string(),
                        data_type: "INTEGER".to_string(),
                        nullable: false,
                        default_value: Some("0".to_string()),
                    },
                    ColumnDefinition {
                        name: "log_detail_mode".to_string(),
                        data_type: "TEXT".to_string(),
                        nullable: false,
                        default_value: Some("'failure_only'".to_string()),
                    },
                    ColumnDefinition {
                        name: "launch_on_startup".to_string(),
                        data_type: "INTEGER".to_string(),
                        nullable: false,
                        default_value: Some("0".to_string()),
                    },
                    ColumnDefinition {
                        name: "silent_startup".to_string(),
                        data_type: "INTEGER".to_string(),
                        nullable: false,
                        default_value: Some("0".to_string()),
                    },
                    ColumnDefinition {
                        name: "minimize_to_tray_on_close".to_string(),
                        data_type: "INTEGER".to_string(),
                        nullable: false,
                        default_value: Some("1".to_string()),
                    },
                    ColumnDefinition {
                        name: "gateway_host".to_string(),
                        data_type: "TEXT".to_string(),
                        nullable: false,
                        default_value: Some("'127.0.0.1'".to_string()),
                    },
                    ColumnDefinition {
                        name: "gateway_port".to_string(),
                        data_type: "INTEGER".to_string(),
                        nullable: false,
                        default_value: Some("7788".to_string()),
                    },
                    ColumnDefinition {
                        name: "window_width".to_string(),
                        data_type: "REAL".to_string(),
                        nullable: true,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "window_height".to_string(),
                        data_type: "REAL".to_string(),
                        nullable: true,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "updated_at".to_string(),
                        data_type: "INTEGER".to_string(),
                        nullable: false,
                        default_value: None,
                    },
                    // 界面语言设置：auto / zh-CN / en（auto 时按系统语言解析）。
                    // 老库靠 ALTER 追加，位置必须留在末尾。
                    ColumnDefinition {
                        name: "language".to_string(),
                        data_type: "TEXT".to_string(),
                        nullable: false,
                        default_value: Some("'auto'".to_string()),
                    },
                    // 应用内更新设置：启动自动检查、GitHub 加速开关与加速前缀。
                    ColumnDefinition {
                        name: "update_auto_check".to_string(),
                        data_type: "INTEGER".to_string(),
                        nullable: false,
                        default_value: Some("1".to_string()),
                    },
                    ColumnDefinition {
                        name: "update_accel_enabled".to_string(),
                        data_type: "INTEGER".to_string(),
                        nullable: false,
                        default_value: Some("1".to_string()),
                    },
                    ColumnDefinition {
                        name: "update_accel_prefix".to_string(),
                        data_type: "TEXT".to_string(),
                        nullable: false,
                        default_value: Some("'https://gh-proxy.com/'".to_string()),
                    },
                    ColumnDefinition {
                        name: "redaction_enabled".to_string(),
                        data_type: "INTEGER".to_string(),
                        nullable: false,
                        default_value: Some("0".to_string()),
                    },
                    ColumnDefinition {
                        name: "redaction_salt".to_string(),
                        data_type: "TEXT".to_string(),
                        nullable: false,
                        default_value: Some("''".to_string()),
                    },
                    ColumnDefinition {
                        name: "redaction_custom_text".to_string(),
                        data_type: "TEXT".to_string(),
                        nullable: false,
                        default_value: Some("''".to_string()),
                    },
                    ColumnDefinition {
                        name: "max_request_body_mb".to_string(),
                        data_type: "INTEGER".to_string(),
                        nullable: false,
                        default_value: Some("64".to_string()),
                    },
                ],
                primary_key: vec!["id".to_string()],
                unique_constraints: vec![],
            },
        );

        // timeout_settings 表
        tables.insert(
            "timeout_settings".to_string(),
            TableDefinition {
                name: "timeout_settings".to_string(),
                columns: vec![
                    ColumnDefinition {
                        name: "id".to_string(),
                        data_type: "INTEGER".to_string(),
                        nullable: false,
                        default_value: Some("1".to_string()),
                    },
                    ColumnDefinition {
                        name: "stream_first_byte_timeout".to_string(),
                        data_type: "INTEGER".to_string(),
                        nullable: false,
                        default_value: Some("30".to_string()),
                    },
                    ColumnDefinition {
                        name: "stream_idle_timeout".to_string(),
                        data_type: "INTEGER".to_string(),
                        nullable: false,
                        default_value: Some("60".to_string()),
                    },
                    ColumnDefinition {
                        name: "non_stream_timeout".to_string(),
                        data_type: "INTEGER".to_string(),
                        nullable: false,
                        default_value: Some("120".to_string()),
                    },
                    ColumnDefinition {
                        name: "updated_at".to_string(),
                        data_type: "INTEGER".to_string(),
                        nullable: false,
                        default_value: None,
                    },
                ],
                primary_key: vec!["id".to_string()],
                unique_constraints: vec![],
            },
        );

        // cli_settings 表
        tables.insert(
            "cli_settings".to_string(),
            TableDefinition {
                name: "cli_settings".to_string(),
                columns: vec![
                    ColumnDefinition {
                        name: "cli_type".to_string(),
                        data_type: "TEXT".to_string(),
                        nullable: false,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "default_json_config".to_string(),
                        data_type: "TEXT".to_string(),
                        nullable: true,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "config_dir".to_string(),
                        data_type: "TEXT".to_string(),
                        nullable: true,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "config_write_mode".to_string(),
                        data_type: "TEXT".to_string(),
                        nullable: false,
                        default_value: Some("'merge'".to_string()),
                    },
                    ColumnDefinition {
                        name: "last_provider_direct_provider_id".to_string(),
                        data_type: "INTEGER".to_string(),
                        nullable: true,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "last_official_credential_id".to_string(),
                        data_type: "INTEGER".to_string(),
                        nullable: true,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "updated_at".to_string(),
                        data_type: "INTEGER".to_string(),
                        nullable: false,
                        default_value: None,
                    },
                ],
                primary_key: vec!["cli_type".to_string()],
                unique_constraints: vec![],
            },
        );

        // mcp_configs 表
        tables.insert(
            "mcp_configs".to_string(),
            TableDefinition {
                name: "mcp_configs".to_string(),
                columns: vec![
                    ColumnDefinition {
                        name: "id".to_string(),
                        data_type: "INTEGER".to_string(),
                        nullable: false,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "name".to_string(),
                        data_type: "TEXT".to_string(),
                        nullable: false,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "config_json".to_string(),
                        data_type: "TEXT".to_string(),
                        nullable: false,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "updated_at".to_string(),
                        data_type: "INTEGER".to_string(),
                        nullable: false,
                        default_value: None,
                    },
                ],
                primary_key: vec!["id".to_string()],
                unique_constraints: vec![vec!["name".to_string()]],
            },
        );

        // prompt_presets 表
        tables.insert(
            "prompt_presets".to_string(),
            TableDefinition {
                name: "prompt_presets".to_string(),
                columns: vec![
                    ColumnDefinition {
                        name: "id".to_string(),
                        data_type: "INTEGER".to_string(),
                        nullable: false,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "name".to_string(),
                        data_type: "TEXT".to_string(),
                        nullable: false,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "content".to_string(),
                        data_type: "TEXT".to_string(),
                        nullable: false,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "write_mode".to_string(),
                        data_type: "TEXT".to_string(),
                        nullable: false,
                        default_value: Some("'overwrite'".to_string()),
                    },
                    ColumnDefinition {
                        name: "updated_at".to_string(),
                        data_type: "INTEGER".to_string(),
                        nullable: false,
                        default_value: None,
                    },
                ],
                primary_key: vec!["id".to_string()],
                unique_constraints: vec![vec!["name".to_string()]],
            },
        );

        // webdav_settings 表
        tables.insert(
            "webdav_settings".to_string(),
            TableDefinition {
                name: "webdav_settings".to_string(),
                columns: vec![
                    ColumnDefinition {
                        name: "id".to_string(),
                        data_type: "INTEGER".to_string(),
                        nullable: false,
                        default_value: Some("1".to_string()),
                    },
                    ColumnDefinition {
                        name: "url".to_string(),
                        data_type: "TEXT".to_string(),
                        nullable: true,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "username".to_string(),
                        data_type: "TEXT".to_string(),
                        nullable: true,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "password".to_string(),
                        data_type: "TEXT".to_string(),
                        nullable: true,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "path".to_string(),
                        data_type: "TEXT".to_string(),
                        nullable: true,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "enabled".to_string(),
                        data_type: "INTEGER".to_string(),
                        nullable: false,
                        default_value: Some("0".to_string()),
                    },
                    ColumnDefinition {
                        name: "updated_at".to_string(),
                        data_type: "INTEGER".to_string(),
                        nullable: false,
                        default_value: None,
                    },
                ],
                primary_key: vec!["id".to_string()],
                unique_constraints: vec![],
            },
        );

        // official_credentials 表（官方凭证）
        tables.insert(
            "official_credentials".to_string(),
            TableDefinition {
                name: "official_credentials".to_string(),
                columns: vec![
                    ColumnDefinition {
                        name: "id".to_string(),
                        data_type: "INTEGER".to_string(),
                        nullable: false,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "cli_type".to_string(),
                        data_type: "TEXT".to_string(),
                        nullable: false,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "name".to_string(),
                        data_type: "TEXT".to_string(),
                        nullable: false,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "credential_json".to_string(),
                        data_type: "TEXT".to_string(),
                        nullable: false,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "sort_order".to_string(),
                        data_type: "INTEGER".to_string(),
                        nullable: false,
                        default_value: Some("0".to_string()),
                    },
                    ColumnDefinition {
                        name: "created_at".to_string(),
                        data_type: "INTEGER".to_string(),
                        nullable: false,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "updated_at".to_string(),
                        data_type: "INTEGER".to_string(),
                        nullable: false,
                        default_value: None,
                    },
                ],
                primary_key: vec!["id".to_string()],
                unique_constraints: vec![vec!["cli_type".to_string(), "name".to_string()]],
            },
        );

        // skill_favorites 表（收藏的技能）
        tables.insert(
            "skill_favorites".to_string(),
            TableDefinition {
                name: "skill_favorites".to_string(),
                columns: vec![
                    ColumnDefinition {
                        name: "id".to_string(),
                        data_type: "INTEGER".to_string(),
                        nullable: false,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "skill_key".to_string(),
                        data_type: "TEXT".to_string(),
                        nullable: false,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "name".to_string(),
                        data_type: "TEXT".to_string(),
                        nullable: false,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "description".to_string(),
                        data_type: "TEXT".to_string(),
                        nullable: true,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "directory".to_string(),
                        data_type: "TEXT".to_string(),
                        nullable: false,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "readme_url".to_string(),
                        data_type: "TEXT".to_string(),
                        nullable: true,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "repo_name".to_string(),
                        data_type: "TEXT".to_string(),
                        nullable: false,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "repo_source".to_string(),
                        data_type: "TEXT".to_string(),
                        nullable: false,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "repo_branch".to_string(),
                        data_type: "TEXT".to_string(),
                        nullable: true,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "created_at".to_string(),
                        data_type: "INTEGER".to_string(),
                        nullable: false,
                        default_value: None,
                    },
                ],
                primary_key: vec!["id".to_string()],
                unique_constraints: vec![vec!["skill_key".to_string()]],
            },
        );

        // redaction_rules 表（敏感数据脱敏规则）
        tables.insert(
            "redaction_rules".to_string(),
            TableDefinition {
                name: "redaction_rules".to_string(),
                columns: vec![
                    ColumnDefinition {
                        name: "id".to_string(),
                        data_type: "INTEGER".to_string(),
                        nullable: false,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "rule_key".to_string(),
                        data_type: "TEXT".to_string(),
                        nullable: true,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "name".to_string(),
                        data_type: "TEXT".to_string(),
                        nullable: false,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "category".to_string(),
                        data_type: "TEXT".to_string(),
                        nullable: false,
                        default_value: Some("'custom'".to_string()),
                    },
                    ColumnDefinition {
                        name: "kind".to_string(),
                        data_type: "TEXT".to_string(),
                        nullable: false,
                        default_value: Some("'exact'".to_string()),
                    },
                    ColumnDefinition {
                        name: "pattern".to_string(),
                        data_type: "TEXT".to_string(),
                        nullable: false,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "replacement".to_string(),
                        data_type: "TEXT".to_string(),
                        nullable: false,
                        default_value: Some("''".to_string()),
                    },
                    ColumnDefinition {
                        name: "filter_mode".to_string(),
                        data_type: "TEXT".to_string(),
                        nullable: false,
                        default_value: Some("'none'".to_string()),
                    },
                    ColumnDefinition {
                        name: "enabled".to_string(),
                        data_type: "INTEGER".to_string(),
                        nullable: false,
                        default_value: Some("1".to_string()),
                    },
                    ColumnDefinition {
                        name: "is_builtin".to_string(),
                        data_type: "INTEGER".to_string(),
                        nullable: false,
                        default_value: Some("0".to_string()),
                    },
                    ColumnDefinition {
                        name: "sort_order".to_string(),
                        data_type: "INTEGER".to_string(),
                        nullable: false,
                        default_value: Some("0".to_string()),
                    },
                    ColumnDefinition {
                        name: "created_at".to_string(),
                        data_type: "INTEGER".to_string(),
                        nullable: false,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "updated_at".to_string(),
                        data_type: "INTEGER".to_string(),
                        nullable: false,
                        default_value: None,
                    },
                ],
                primary_key: vec!["id".to_string()],
                unique_constraints: vec![],
            },
        );

        tables
    }

    /// 定义日志数据库表
    fn define_log_tables() -> HashMap<String, TableDefinition> {
        let mut tables = HashMap::new();

        // request_logs 表
        tables.insert(
            "request_logs".to_string(),
            TableDefinition {
                name: "request_logs".to_string(),
                columns: vec![
                    ColumnDefinition {
                        name: "id".to_string(),
                        data_type: "INTEGER".to_string(),
                        nullable: false,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "created_at".to_string(),
                        data_type: "INTEGER".to_string(),
                        nullable: false,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "finished_at".to_string(),
                        data_type: "INTEGER".to_string(),
                        nullable: true,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "cli_type".to_string(),
                        data_type: "TEXT".to_string(),
                        nullable: false,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "protocol".to_string(),
                        data_type: "TEXT".to_string(),
                        nullable: true,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "provider_id".to_string(),
                        data_type: "INTEGER".to_string(),
                        nullable: true,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "profile".to_string(),
                        data_type: "TEXT".to_string(),
                        nullable: true,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "provider_name".to_string(),
                        data_type: "TEXT".to_string(),
                        nullable: false,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "model_id".to_string(),
                        data_type: "TEXT".to_string(),
                        nullable: true,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "status_code".to_string(),
                        data_type: "INTEGER".to_string(),
                        nullable: true,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "elapsed_ms".to_string(),
                        data_type: "INTEGER".to_string(),
                        nullable: false,
                        default_value: Some("0".to_string()),
                    },
                    ColumnDefinition {
                        name: "first_byte_ms".to_string(),
                        data_type: "INTEGER".to_string(),
                        nullable: false,
                        default_value: Some("0".to_string()),
                    },
                    ColumnDefinition {
                        name: "input_tokens".to_string(),
                        data_type: "INTEGER".to_string(),
                        nullable: false,
                        default_value: Some("0".to_string()),
                    },
                    ColumnDefinition {
                        name: "cache_read_input_tokens".to_string(),
                        data_type: "INTEGER".to_string(),
                        nullable: false,
                        default_value: Some("0".to_string()),
                    },
                    ColumnDefinition {
                        name: "cache_creation_input_tokens".to_string(),
                        data_type: "INTEGER".to_string(),
                        nullable: false,
                        default_value: Some("0".to_string()),
                    },
                    ColumnDefinition {
                        name: "output_tokens".to_string(),
                        data_type: "INTEGER".to_string(),
                        nullable: false,
                        default_value: Some("0".to_string()),
                    },
                    ColumnDefinition {
                        name: "client_method".to_string(),
                        data_type: "TEXT".to_string(),
                        nullable: false,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "client_path".to_string(),
                        data_type: "TEXT".to_string(),
                        nullable: false,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "forward_url".to_string(),
                        data_type: "TEXT".to_string(),
                        nullable: true,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "error_message".to_string(),
                        data_type: "TEXT".to_string(),
                        nullable: true,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "source_model".to_string(),
                        data_type: "TEXT".to_string(),
                        nullable: true,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "target_model".to_string(),
                        data_type: "TEXT".to_string(),
                        nullable: true,
                        default_value: None,
                    },
                    // 计费单价快照：请求完成时写入，之后不再随目录价或倍率变化。
                    // 四项单价是选完分层档后的目录价（未乘倍率），目录里没有该模型时为 NULL。
                    ColumnDefinition {
                        name: "price_input_per_m".to_string(),
                        data_type: "REAL".to_string(),
                        nullable: true,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "price_output_per_m".to_string(),
                        data_type: "REAL".to_string(),
                        nullable: true,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "price_cache_read_per_m".to_string(),
                        data_type: "REAL".to_string(),
                        nullable: true,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "price_cache_creation_per_m".to_string(),
                        data_type: "REAL".to_string(),
                        nullable: true,
                        default_value: None,
                    },
                    // 请求完成时的服务商倍率。NULL 表示这条日志还没有快照（进行中或旧数据）。
                    ColumnDefinition {
                        name: "price_multiplier".to_string(),
                        data_type: "REAL".to_string(),
                        nullable: true,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "price_tier_threshold".to_string(),
                        data_type: "INTEGER".to_string(),
                        nullable: true,
                        default_value: None,
                    },
                    // 价格来源（models.dev 的厂商渠道 id），展示用，未命中目录时为 NULL。
                    ColumnDefinition {
                        name: "price_source".to_string(),
                        data_type: "TEXT".to_string(),
                        nullable: true,
                        default_value: None,
                    },
                    // 老库靠 ALTER 追加，位置必须和 ALTER 一样留在末尾，免得下次升级整表重建
                    ColumnDefinition {
                        name: "upstream_protocol".to_string(),
                        data_type: "TEXT".to_string(),
                        nullable: true,
                        default_value: None,
                    },
                    // 错误来源与结构化错误：gateway（网关生成）/ upstream（上游透传）。
                    // error_message 为原始文本兜底，前端按 error_code + params 渲染。
                    ColumnDefinition {
                        name: "error_source".to_string(),
                        data_type: "TEXT".to_string(),
                        nullable: true,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "error_code".to_string(),
                        data_type: "TEXT".to_string(),
                        nullable: true,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "error_params".to_string(),
                        data_type: "TEXT".to_string(),
                        nullable: true,
                        default_value: None,
                    },
                    // 老库靠 ALTER 追加，必须留在末尾避免重建 request_logs。
                    ColumnDefinition {
                        name: "cache_creation_1h_input_tokens".to_string(),
                        data_type: "INTEGER".to_string(),
                        nullable: false,
                        default_value: Some("0".to_string()),
                    },
                    ColumnDefinition {
                        name: "price_cache_creation_1h_per_m".to_string(),
                        data_type: "REAL".to_string(),
                        nullable: true,
                        default_value: None,
                    },
                ],
                primary_key: vec!["id".to_string()],
                unique_constraints: vec![],
            },
        );

        // system_logs 表
        tables.insert(
            "system_logs".to_string(),
            TableDefinition {
                name: "system_logs".to_string(),
                columns: vec![
                    ColumnDefinition {
                        name: "id".to_string(),
                        data_type: "INTEGER".to_string(),
                        nullable: false,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "created_at".to_string(),
                        data_type: "INTEGER".to_string(),
                        nullable: false,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "event_type".to_string(),
                        data_type: "TEXT".to_string(),
                        nullable: false,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "message".to_string(),
                        data_type: "TEXT".to_string(),
                        nullable: false,
                        default_value: None,
                    },
                    // 结构化消息：message_key 为前端词条键（systemLogs.*），
                    // message_params 为 JSON 对象；message 列保留原始文本兜底。
                    ColumnDefinition {
                        name: "message_key".to_string(),
                        data_type: "TEXT".to_string(),
                        nullable: true,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "message_params".to_string(),
                        data_type: "TEXT".to_string(),
                        nullable: true,
                        default_value: None,
                    },
                ],
                primary_key: vec!["id".to_string()],
                unique_constraints: vec![],
            },
        );

        tables.insert(
            "agent_diagnostics".to_string(),
            TableDefinition {
                name: "agent_diagnostics".to_string(),
                columns: vec![
                    ColumnDefinition {
                        name: "id".to_string(),
                        data_type: "INTEGER".to_string(),
                        nullable: false,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "kind".to_string(),
                        data_type: "TEXT".to_string(),
                        nullable: false,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "key".to_string(),
                        data_type: "TEXT".to_string(),
                        nullable: false,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "payload_json".to_string(),
                        data_type: "TEXT".to_string(),
                        nullable: false,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "first_seen".to_string(),
                        data_type: "INTEGER".to_string(),
                        nullable: false,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "last_seen".to_string(),
                        data_type: "INTEGER".to_string(),
                        nullable: false,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "occurrence_count".to_string(),
                        data_type: "INTEGER".to_string(),
                        nullable: false,
                        default_value: Some("1".to_string()),
                    },
                ],
                primary_key: vec!["id".to_string()],
                unique_constraints: vec![vec!["kind".to_string(), "key".to_string()]],
            },
        );

        // scheduled_task_runs 表
        tables.insert(
            "scheduled_task_runs".to_string(),
            TableDefinition {
                name: "scheduled_task_runs".to_string(),
                columns: vec![
                    ColumnDefinition {
                        name: "id".to_string(),
                        data_type: "INTEGER".to_string(),
                        nullable: false,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "task_id".to_string(),
                        data_type: "INTEGER".to_string(),
                        nullable: false,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "task_name".to_string(),
                        data_type: "TEXT".to_string(),
                        nullable: false,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "task_type".to_string(),
                        data_type: "TEXT".to_string(),
                        nullable: false,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "trigger_type".to_string(),
                        data_type: "TEXT".to_string(),
                        nullable: false,
                        default_value: Some("'scheduled'".to_string()),
                    },
                    ColumnDefinition {
                        name: "status".to_string(),
                        data_type: "TEXT".to_string(),
                        nullable: false,
                        default_value: Some("'running'".to_string()),
                    },
                    ColumnDefinition {
                        name: "started_at".to_string(),
                        data_type: "INTEGER".to_string(),
                        nullable: false,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "finished_at".to_string(),
                        data_type: "INTEGER".to_string(),
                        nullable: true,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "elapsed_ms".to_string(),
                        data_type: "INTEGER".to_string(),
                        nullable: false,
                        default_value: Some("0".to_string()),
                    },
                    ColumnDefinition {
                        name: "total_count".to_string(),
                        data_type: "INTEGER".to_string(),
                        nullable: false,
                        default_value: Some("0".to_string()),
                    },
                    ColumnDefinition {
                        name: "success_count".to_string(),
                        data_type: "INTEGER".to_string(),
                        nullable: false,
                        default_value: Some("0".to_string()),
                    },
                    ColumnDefinition {
                        name: "failure_count".to_string(),
                        data_type: "INTEGER".to_string(),
                        nullable: false,
                        default_value: Some("0".to_string()),
                    },
                    ColumnDefinition {
                        name: "skipped_count".to_string(),
                        data_type: "INTEGER".to_string(),
                        nullable: false,
                        default_value: Some("0".to_string()),
                    },
                    ColumnDefinition {
                        name: "error_message".to_string(),
                        data_type: "TEXT".to_string(),
                        nullable: true,
                        default_value: None,
                    },
                ],
                primary_key: vec!["id".to_string()],
                unique_constraints: vec![],
            },
        );

        // scheduled_task_run_items 表
        tables.insert(
            "scheduled_task_run_items".to_string(),
            TableDefinition {
                name: "scheduled_task_run_items".to_string(),
                columns: vec![
                    ColumnDefinition {
                        name: "id".to_string(),
                        data_type: "INTEGER".to_string(),
                        nullable: false,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "run_id".to_string(),
                        data_type: "INTEGER".to_string(),
                        nullable: false,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "provider_id".to_string(),
                        data_type: "INTEGER".to_string(),
                        nullable: true,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "provider_name".to_string(),
                        data_type: "TEXT".to_string(),
                        nullable: false,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "model_name".to_string(),
                        data_type: "TEXT".to_string(),
                        nullable: false,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "status".to_string(),
                        data_type: "TEXT".to_string(),
                        nullable: false,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "status_code".to_string(),
                        data_type: "INTEGER".to_string(),
                        nullable: true,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "elapsed_ms".to_string(),
                        data_type: "INTEGER".to_string(),
                        nullable: false,
                        default_value: Some("0".to_string()),
                    },
                    ColumnDefinition {
                        name: "error_message".to_string(),
                        data_type: "TEXT".to_string(),
                        nullable: true,
                        default_value: None,
                    },
                    ColumnDefinition {
                        name: "created_at".to_string(),
                        data_type: "INTEGER".to_string(),
                        nullable: false,
                        default_value: None,
                    },
                ],
                primary_key: vec!["id".to_string()],
                unique_constraints: vec![],
            },
        );

        tables
    }

    fn define_log_indexes() -> Vec<IndexDefinition> {
        vec![
            IndexDefinition {
                name: "idx_request_logs_created_at".to_string(),
                table: "request_logs".to_string(),
                columns: vec!["created_at".to_string()],
            },
            IndexDefinition {
                name: "idx_request_logs_cli_created_at".to_string(),
                table: "request_logs".to_string(),
                columns: vec!["cli_type".to_string(), "created_at".to_string()],
            },
            IndexDefinition {
                name: "idx_request_logs_provider_created_at".to_string(),
                table: "request_logs".to_string(),
                columns: vec!["provider_name".to_string(), "created_at".to_string()],
            },
            IndexDefinition {
                name: "idx_request_logs_model_created_at".to_string(),
                table: "request_logs".to_string(),
                columns: vec!["model_id".to_string(), "created_at".to_string()],
            },
            IndexDefinition {
                name: "idx_request_logs_status_created_at".to_string(),
                table: "request_logs".to_string(),
                columns: vec!["status_code".to_string(), "created_at".to_string()],
            },
        ]
    }
}
