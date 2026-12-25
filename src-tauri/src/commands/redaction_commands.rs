use std::sync::Arc;

use sqlx::SqlitePool;
use tauri::State;

use super::{map_db_error, Result};
use crate::db::models::{
    RedactionConfigResponse, RedactionMatchItem, RedactionRule, RedactionRuleResponse,
    RedactionRuleUpdate, RedactionTestResult,
};
use crate::services::redaction::{
    self, RedactionEngine, RedactionMap, RedactionRuntime, UnmaskResolver,
};
use crate::time::now_timestamp;

async fn reload_runtime(db: &SqlitePool, runtime: &Arc<RedactionRuntime>) -> Result<()> {
    runtime.reload(db).await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn get_redaction_config(db: State<'_, SqlitePool>) -> Result<RedactionConfigResponse> {
    let (enabled, saved_custom_text): (i64, String) = sqlx::query_as(
        "SELECT redaction_enabled, redaction_custom_text FROM gateway_settings WHERE id = 1",
    )
    .fetch_one(db.inner())
    .await
    .map_err(|e| e.to_string())?;
    let rules = sqlx::query_as::<_, RedactionRule>(
        "SELECT * FROM redaction_rules ORDER BY is_builtin DESC, sort_order, id",
    )
    .fetch_all(db.inner())
    .await
    .map_err(|e| e.to_string())?;

    let custom_rules_text = if saved_custom_text.is_empty() {
        redaction::format_custom_rules_text(&rules)
    } else {
        saved_custom_text
    };

    Ok(RedactionConfigResponse {
        enabled: enabled != 0,
        custom_rules_text,
        rules: rules.into_iter().map(RedactionRuleResponse::from).collect(),
    })
}

#[tauri::command]
pub async fn set_redaction_enabled(
    db: State<'_, SqlitePool>,
    runtime: State<'_, Arc<RedactionRuntime>>,
    enabled: bool,
) -> Result<()> {
    let now = now_timestamp();
    sqlx::query("UPDATE gateway_settings SET redaction_enabled = ?, updated_at = ? WHERE id = 1")
        .bind(enabled as i64)
        .bind(now)
        .execute(db.inner())
        .await
        .map_err(map_db_error)?;
    reload_runtime(db.inner(), runtime.inner()).await
}

#[tauri::command]
pub async fn update_redaction_rule(
    db: State<'_, SqlitePool>,
    runtime: State<'_, Arc<RedactionRuntime>>,
    id: i64,
    input: RedactionRuleUpdate,
) -> Result<RedactionRuleResponse> {
    let existing = sqlx::query_as::<_, RedactionRule>("SELECT * FROM redaction_rules WHERE id = ?")
        .bind(id)
        .fetch_optional(db.inner())
        .await
        .map_err(|e| e.to_string())?
        .ok_or_else(|| crate::tr!("err.redaction.not_found"))?;

    sqlx::query("UPDATE redaction_rules SET enabled = ?, updated_at = ? WHERE id = ?")
        .bind(input.enabled as i64)
        .bind(now_timestamp())
        .bind(existing.id)
        .execute(db.inner())
        .await
        .map_err(map_db_error)?;

    reload_runtime(db.inner(), runtime.inner()).await?;

    let row = sqlx::query_as::<_, RedactionRule>("SELECT * FROM redaction_rules WHERE id = ?")
        .bind(id)
        .fetch_one(db.inner())
        .await
        .map_err(|e| e.to_string())?;
    Ok(RedactionRuleResponse::from(row))
}

#[tauri::command]
pub async fn save_custom_redaction_rules(
    db: State<'_, SqlitePool>,
    runtime: State<'_, Arc<RedactionRuntime>>,
    text: String,
) -> Result<RedactionConfigResponse> {
    // 先校验并解析全部行（无效正则直接带行号返回，不动数据库）。
    let parsed = redaction::parse_custom_rules_text(&text)?;
    let now = now_timestamp();

    let mut tx = db.begin().await.map_err(|e| e.to_string())?;
    sqlx::query(
        "UPDATE gateway_settings SET redaction_custom_text = ?, updated_at = ? WHERE id = 1",
    )
    .bind(&text)
    .bind(now)
    .execute(&mut *tx)
    .await
    .map_err(map_db_error)?;

    sqlx::query("DELETE FROM redaction_rules WHERE is_builtin = 0")
        .execute(&mut *tx)
        .await
        .map_err(map_db_error)?;

    for (idx, rule) in parsed.iter().enumerate() {
        let sort_order = 310 + (idx as i64) * 10;
        sqlx::query(
            r#"
            INSERT INTO redaction_rules
                (rule_key, name, category, kind, pattern, replacement, filter_mode, enabled, is_builtin, sort_order, created_at, updated_at)
            VALUES (NULL, ?, 'custom', ?, ?, ?, 'none', 1, 0, ?, ?, ?)
            "#,
        )
        .bind(&rule.name)
        .bind(rule.kind)
        .bind(&rule.pattern)
        .bind(&rule.replacement)
        .bind(sort_order)
        .bind(now)
        .bind(now)
        .execute(&mut *tx)
        .await
        .map_err(map_db_error)?;
    }

    tx.commit().await.map_err(|e| e.to_string())?;
    reload_runtime(db.inner(), runtime.inner()).await?;
    get_redaction_config(db).await
}

#[tauri::command]
pub async fn test_redaction(
    db: State<'_, SqlitePool>,
    text: String,
) -> Result<RedactionTestResult> {
    let salt: String =
        sqlx::query_scalar("SELECT redaction_salt FROM gateway_settings WHERE id = 1")
            .fetch_one(db.inner())
            .await
            .map_err(|e| e.to_string())?;
    let rules = sqlx::query_as::<_, RedactionRule>(
        "SELECT * FROM redaction_rules ORDER BY sort_order, id",
    )
    .fetch_all(db.inner())
    .await
    .map_err(|e| e.to_string())?;

    // 测试框不受全局开关限制，直接按当前启用规则预览脱敏与还原效果。
    let engine = RedactionEngine::from_rules(true, salt, &rules);
    let mut map = RedactionMap::new();
    let mut matches: Vec<RedactionMatchItem> = Vec::new();
    let masked_text = engine
        .mask_text(&text, &mut map, Some(&mut matches))
        .into_owned();
    let restored_text = match UnmaskResolver::from_map(&map) {
        Some(resolver) => resolver.replace_complete(&masked_text, false).0,
        None => masked_text.clone(),
    };

    Ok(RedactionTestResult {
        masked_text,
        restored_text,
        matches,
    })
}
