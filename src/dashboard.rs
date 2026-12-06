use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use reqwest::StatusCode;
use serde::Deserialize;
use serde_json::Value;
use tokio::sync::Mutex;

pub const API_BASE: &str = "https://dashboard.tw/api/v1";

#[derive(Clone, Debug, Default, Deserialize)]
pub struct Source {
    #[serde(default)]
    pub agency: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct Meta {
    #[serde(default)]
    pub source: Source,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct Rows {
    #[serde(default)]
    pub data: Vec<Value>,
    #[serde(default)]
    pub meta: Meta,
}

struct Entry {
    rows: Arc<Rows>,
    etag: Option<String>,
    fetched_at: Instant,
}

#[derive(Deserialize)]
struct TokenAnswer {
    access_token: String,
    expires_in: u64,
}

struct Token {
    value: String,
    expires_at: Instant,
}

pub struct Dashboard {
    http: reqwest::Client,
    client_id: String,
    client_secret: String,
    token: Mutex<Option<Token>>,
    cache: Mutex<HashMap<String, Arc<Mutex<Option<Entry>>>>>,
}

type Error = Box<dyn std::error::Error + Send + Sync>;

impl Dashboard {
    pub fn new(client_id: String, client_secret: String) -> Self {
        let http = reqwest::Client::builder()
            .user_agent("twdash-linebot/0.1")
            .timeout(Duration::from_secs(8))
            .build()
            .expect("http client");
        Self {
            http,
            client_id,
            client_secret,
            token: Mutex::new(None),
            cache: Mutex::new(HashMap::new()),
        }
    }

    async fn access_token(&self, rejected: Option<&str>) -> Result<String, Error> {
        let mut token = self.token.lock().await;
        if let Some(t) = token.as_ref()
            && Instant::now() < t.expires_at
            && Some(t.value.as_str()) != rejected
        {
            return Ok(t.value.clone());
        }
        let response = self
            .http
            .post(format!("{API_BASE}/auth/token"))
            .form(&[
                ("grant_type", "client_credentials"),
                ("client_id", self.client_id.as_str()),
                ("client_secret", self.client_secret.as_str()),
            ])
            .send()
            .await?;
        if !response.status().is_success() {
            return Err(format!("token request failed: HTTP {}", response.status()).into());
        }
        let answer: TokenAnswer = response.json().await?;
        if answer.access_token.trim().is_empty() {
            return Err("token response is empty".into());
        }
        let lifetime = Duration::from_secs(answer.expires_in.saturating_sub(60));
        *token = Some(Token {
            value: answer.access_token.clone(),
            expires_at: Instant::now() + lifetime,
        });
        tracing::info!("dashboard.tw token refreshed");
        Ok(answer.access_token)
    }

    pub async fn rows(&self, path: &str, ttl: Duration) -> Option<Arc<Rows>> {
        let slot = self
            .cache
            .lock()
            .await
            .entry(path.to_string())
            .or_default()
            .clone();
        let mut entry = slot.lock().await;
        if let Some(e) = entry.as_ref()
            && e.fetched_at.elapsed() < ttl
        {
            return Some(e.rows.clone());
        }
        let etag = entry.as_ref().and_then(|e| e.etag.clone());
        match self.fetch(path, etag.as_deref()).await {
            Ok(Fetched::NotModified) => {
                if let Some(e) = entry.as_mut() {
                    e.fetched_at = Instant::now();
                }
            }
            Ok(Fetched::Fresh(rows, etag)) => {
                *entry = Some(Entry {
                    rows: Arc::new(rows),
                    etag,
                    fetched_at: Instant::now(),
                });
            }
            Err(e) => tracing::warn!("dashboard.tw {path}: {e}"),
        }
        entry.as_ref().map(|e| e.rows.clone())
    }

    async fn fetch(&self, path: &str, etag: Option<&str>) -> Result<Fetched, Error> {
        let mut bearer = self.access_token(None).await?;
        for attempt in 0..2 {
            let mut request = self
                .http
                .get(format!("{API_BASE}{path}"))
                .bearer_auth(&bearer);
            if let Some(etag) = etag {
                request = request.header("If-None-Match", etag);
            }
            let response = request.send().await?;
            match response.status() {
                StatusCode::UNAUTHORIZED if attempt == 0 => {
                    bearer = self.access_token(Some(&bearer)).await?;
                }
                StatusCode::NOT_MODIFIED => return Ok(Fetched::NotModified),
                status if status.is_success() => {
                    let etag = response
                        .headers()
                        .get("ETag")
                        .and_then(|v| v.to_str().ok())
                        .map(str::to_owned);
                    return Ok(Fetched::Fresh(response.json().await?, etag));
                }
                status => return Err(format!("HTTP {status}").into()),
            }
        }
        Err("token rejected twice".into())
    }
}

enum Fetched {
    NotModified,
    Fresh(Rows, Option<String>),
}
