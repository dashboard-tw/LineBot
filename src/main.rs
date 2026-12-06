mod app;
mod county;
mod dashboard;
mod messages;
mod report;
mod store;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::routing::{get, post};
use line_bot_sdk_rust::client::LINE;

fn env(name: &str) -> String {
    match std::env::var(name) {
        Ok(v) if !v.trim().is_empty() => v,
        _ => {
            eprintln!("缺少環境變數 {name}，請參考 .env.example");
            std::process::exit(1);
        }
    }
}

#[tokio::main]
async fn main() {
    let _ = dotenvy::dotenv();
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()),
        )
        .init();

    let data_dir = std::env::var("DATA_DIR").unwrap_or_else(|_| "data".into());
    let store =
        store::Store::open(PathBuf::from(data_dir).join("users.json")).expect("無法讀取使用者資料");

    let app = Arc::new(app::App {
        line: LINE::builder(env("LINE_CHANNEL_ACCESS_TOKEN"))
            .timeout(Duration::from_secs(10))
            .build(),
        channel_secret: env("LINE_CHANNEL_SECRET"),
        dashboard: dashboard::Dashboard::new(
            env("DASHBOARD_CLIENT_ID"),
            env("DASHBOARD_CLIENT_SECRET"),
        ),
        store,
    });

    let router = Router::new()
        .route("/callback", post(app::callback))
        .route("/healthz", get(|| async { "ok" }))
        .with_state(app);

    let port = std::env::var("PORT").unwrap_or_else(|_| "8000".into());
    let addr = format!("127.0.0.1:{port}");
    let listener = tokio::net::TcpListener::bind(&addr)
        .await
        .expect("無法監聽連接埠");
    tracing::info!("listening on {addr}");
    axum::serve(listener, router).await.expect("server error");
}
