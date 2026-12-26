pub mod handlers;

use axum::{routing::get, Router};
use reqwest::Client as HttpClient;
use sqlx::SqlitePool;
use std::sync::Arc;
use tauri::AppHandle;

#[derive(Clone)]
pub struct AppState {
    pub db: SqlitePool,
    pub log_db: SqlitePool,
    pub stats_db: SqlitePool,
    pub app_handle: AppHandle,
    pub http_client: HttpClient,
    pub redaction: Arc<crate::services::redaction::RedactionRuntime>,
}

pub fn create_router(state: AppState) -> Router {
    // 桌面端前端走 Tauri IPC，CLI 代理客户端不走浏览器 CORS；省略 CORS 层可防止
    // 任意网页向本地网关发起跨域请求。
    Router::new()
        .route("/health", get(|| async { "ok" }))
        // Catch-all proxy route for CLI tools (Claude Code, Codex, Gemini)
        .fallback(handlers::proxy_handler_catchall)
        .with_state(Arc::new(state))
}
