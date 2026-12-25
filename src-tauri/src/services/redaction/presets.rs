use crate::time::now_timestamp;
use sqlx::SqlitePool;

#[derive(Debug, Clone, Copy)]
pub struct BuiltinRuleDef {
    pub rule_key: &'static str,
    pub name: &'static str,
    pub category: &'static str,
    pub kind: &'static str,
    pub pattern: &'static str,
    pub replacement: &'static str,
    pub filter_mode: &'static str,
    pub enabled: bool,
    pub sort_order: i64,
}

/// 精选 15 条零回溯（Rust regex 兼容）、高置信度内置规则。
/// 顺序决定重叠匹配时的优先级：专属密钥前缀 -> 通用凭据 -> 连接串密码 -> 配置赋值 -> 个人隐私。
pub const BUILTIN_RULES: &[BuiltinRuleDef] = &[
    BuiltinRuleDef {
        rule_key: "builtin_anthropic_key",
        name: "Anthropic API Key",
        category: "ai_cloud",
        kind: "regex",
        pattern: r"\bsk-ant-(?:api\d{2}-)?[A-Za-z0-9_-]{20,}\b",
        replacement: "sk-ant-ccgmask-{hash}",
        filter_mode: "none",
        enabled: true,
        sort_order: 10,
    },
    BuiltinRuleDef {
        rule_key: "builtin_openai_key",
        name: "OpenAI API Key",
        category: "ai_cloud",
        kind: "regex",
        pattern: r"\bsk-(?:proj-|svcacct-|admin-)?[A-Za-z0-9_-]{20,}\b",
        replacement: "sk-ccgmask-{hash}",
        filter_mode: "none",
        enabled: true,
        sort_order: 20,
    },
    BuiltinRuleDef {
        rule_key: "builtin_github_token",
        name: "GitHub Token",
        category: "ai_cloud",
        kind: "regex",
        pattern: r"\b(?:ghp|gho|ghu|ghs|ghr)_[A-Za-z0-9]{30,}\b|\bgithub_pat_[A-Za-z0-9_]{30,}\b",
        replacement: "ghp_ccgmask_{hash}",
        filter_mode: "none",
        enabled: true,
        sort_order: 30,
    },
    BuiltinRuleDef {
        rule_key: "builtin_aws_access_key",
        name: "AWS Access Key",
        category: "ai_cloud",
        kind: "regex",
        pattern: r"\b(?:A3T[A-Z0-9]|AKIA|ASIA)[A-Z0-9]{16}\b",
        replacement: "CCGMASK_AWS_{hash}",
        filter_mode: "none",
        enabled: true,
        sort_order: 40,
    },
    BuiltinRuleDef {
        rule_key: "builtin_google_api_key",
        name: "Google API Key",
        category: "ai_cloud",
        kind: "regex",
        pattern: r"\bAIza[0-9A-Za-z_-]{35}\b",
        replacement: "AIza_ccgmask_{hash}",
        filter_mode: "none",
        enabled: true,
        sort_order: 50,
    },
    BuiltinRuleDef {
        rule_key: "builtin_aliyun_key",
        name: "Aliyun AccessKey",
        category: "ai_cloud",
        kind: "regex",
        pattern: r"\bLTAI[A-Za-z0-9]{12,24}\b",
        replacement: "LTAI_ccgmask_{hash}",
        filter_mode: "none",
        enabled: true,
        sort_order: 60,
    },
    BuiltinRuleDef {
        rule_key: "builtin_private_key_pem",
        name: "PEM Private Key",
        category: "credentials",
        kind: "regex",
        pattern: r"-----BEGIN (?:RSA |EC |DSA |OPENSSH |PGP |ENCRYPTED )?PRIVATE KEY-----[\s\S]+?-----END (?:RSA |EC |DSA |OPENSSH |PGP |ENCRYPTED )?PRIVATE KEY-----",
        replacement: "-----BEGIN PRIVATE KEY-----\nCCGMASK_PRIVKEY_{hash}\n-----END PRIVATE KEY-----",
        filter_mode: "none",
        enabled: true,
        sort_order: 70,
    },
    BuiltinRuleDef {
        rule_key: "builtin_jwt_token",
        name: "JWT Token",
        category: "credentials",
        kind: "regex",
        pattern: r"\beyJ[A-Za-z0-9_-]{10,}\.eyJ[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}\b",
        replacement: "eyJ.CCGMASK_JWT_{hash}.sig",
        filter_mode: "none",
        enabled: true,
        sort_order: 80,
    },
    BuiltinRuleDef {
        rule_key: "builtin_bearer_token",
        name: "Authorization Bearer",
        category: "credentials",
        kind: "regex",
        pattern: r"(?i)\bAuthorization\s*[:=]\s*Bearer\s+([A-Za-z0-9._~+/=-]{16,})",
        replacement: "CCGMASK_BEARER_{hash}",
        filter_mode: "none",
        enabled: true,
        sort_order: 90,
    },
    BuiltinRuleDef {
        rule_key: "builtin_db_uri_password",
        name: "Database URI Password",
        category: "database",
        kind: "regex",
        pattern: r"(?i)\b(?:postgres(?:ql)?|mysql|mariadb|mongodb(?:\+srv)?|redis|rediss|amqp|amqps|mssql|sqlserver)://[^/\s:@]*:([^/\s@]+)@",
        replacement: "CCGMASK_DBPWD_{hash}",
        filter_mode: "none",
        enabled: true,
        sort_order: 100,
    },
    BuiltinRuleDef {
        rule_key: "builtin_kv_secret",
        name: "Config Secret Assignment",
        category: "config_secrets",
        kind: "regex",
        pattern: r#"(?i)(?:^|[\s,{'"`])(?:[A-Z0-9_.-]*?(?:PASSWORD|PASSWD|DB_PASS|MYSQL_PWD|REDIS_PASS|API_KEY|APIKEY|SECRET_KEY|ACCESS_KEY|PRIVATE_KEY|CLIENT_SECRET|JWT_SECRET|AUTH_TOKEN|ACCESS_TOKEN|REFRESH_TOKEN))['"]?[ \t]*[:=][ \t]*(?:"([^"\r\n]{6,})"|'([^'\r\n]{6,})'|([^\s"'`,;}\]]{6,}))"#,
        replacement: "CCGMASK_SECRET_{hash}",
        filter_mode: "kv_literal",
        enabled: true,
        sort_order: 110,
    },
    BuiltinRuleDef {
        rule_key: "builtin_private_ipv4",
        name: "Private IPv4",
        category: "pii",
        kind: "regex",
        pattern: r"\b(?:10(?:\.(?:25[0-5]|2[0-4]\d|1?\d?\d)){3}|(?:172\.(?:1[6-9]|2\d|3[01])|192\.168)(?:\.(?:25[0-5]|2[0-4]\d|1?\d?\d)){2})\b",
        replacement: "{ipv4}",
        filter_mode: "none",
        enabled: false,
        sort_order: 200,
    },
    BuiltinRuleDef {
        rule_key: "builtin_email",
        name: "Email Address",
        category: "pii",
        kind: "regex",
        pattern: r"\b[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,}\b",
        replacement: "user-{hash}@example.invalid",
        filter_mode: "none",
        enabled: false,
        sort_order: 210,
    },
    BuiltinRuleDef {
        rule_key: "builtin_cn_phone",
        name: "CN Mobile Phone",
        category: "pii",
        kind: "regex",
        pattern: r"\b1[3-9]\d{9}\b",
        replacement: "CCGMASK_PHONE_{hash}",
        filter_mode: "none",
        enabled: false,
        sort_order: 220,
    },
    BuiltinRuleDef {
        rule_key: "builtin_cn_id_card",
        name: "CN ID Card",
        category: "pii",
        kind: "regex",
        pattern: r"\b[1-9]\d{5}(?:19|20)\d{2}(?:0[1-9]|1[0-2])(?:0[1-9]|[12]\d|3[01])\d{3}[\dXx]\b",
        replacement: "CCGMASK_ID_{hash}",
        filter_mode: "none",
        enabled: false,
        sort_order: 230,
    },
];

/// 幂等补齐缺失的内置规则，绝不覆盖用户已有的开关或编辑。
pub async fn ensure_builtin_rules(pool: &SqlitePool) -> Result<(), sqlx::Error> {
    let now = now_timestamp();
    for rule in BUILTIN_RULES {
        let exists: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM redaction_rules WHERE rule_key = ?")
                .bind(rule.rule_key)
                .fetch_one(pool)
                .await?;
        if exists == 0 {
            sqlx::query(
                r#"
                INSERT INTO redaction_rules
                    (rule_key, name, category, kind, pattern, replacement, filter_mode, enabled, is_builtin, sort_order, created_at, updated_at)
                VALUES (?, ?, ?, ?, ?, ?, ?, ?, 1, ?, ?, ?)
                "#,
            )
            .bind(rule.rule_key)
            .bind(rule.name)
            .bind(rule.category)
            .bind(rule.kind)
            .bind(rule.pattern)
            .bind(rule.replacement)
            .bind(rule.filter_mode)
            .bind(rule.enabled as i64)
            .bind(rule.sort_order)
            .bind(now)
            .bind(now)
            .execute(pool)
            .await?;
        }
    }
    Ok(())
}
