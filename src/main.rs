mod app;
mod county;
mod dashboard;
mod features;
mod geo;
mod home;
mod limit;
mod maplink;
mod messages;
mod report;
mod richmenu;
mod store;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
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

    if std::env::args().nth(1).as_deref() == Some("richmenu") {
        let dir = std::env::args().nth(2).unwrap_or_else(|| "richmenu".into());
        if let Err(e) = richmenu::apply(&PathBuf::from(dir), env("LINE_CHANNEL_ACCESS_TOKEN")).await
        {
            eprintln!("{e}");
            std::process::exit(1);
        }
        return;
    }

    let data_dir = std::env::var("DATA_DIR").unwrap_or_else(|_| "data".into());
    let store =
        store::Store::open(PathBuf::from(data_dir).join("users.json")).expect("無法讀取使用者資料");
    let public_url = std::env::var("PUBLIC_URL")
        .ok()
        .filter(|v| !v.trim().is_empty())
        .unwrap_or_else(|| "https://line.dashboard.tw".into());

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
        public_url: public_url.trim_end_matches('/').to_string(),
        pending: Mutex::new(HashMap::new()),
        limiter: limit::Limiter::default(),
    });

    let router = Router::new()
        .route("/", get(home::index))
        .route("/avatar.png", get(home::avatar))
        .route("/welcome.png", get(home::welcome))
        .route("/callback", post(app::callback))
        .route("/map", get(maplink::handler))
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
