use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};
use std::time::{Duration, Instant};

use reqwest::StatusCode;
use serde::Deserialize;
use serde_json::Value;
use tokio::sync::Mutex;

pub const API_BASE: &str = "https://dashboard.tw/api/v1";
const QUOTA_RESERVE: i64 = 30;
const MAX_PAGES: usize = 20;

#[derive(Clone, Debug, Default, Deserialize)]
pub struct Source {
    #[serde(default)]
    pub agency: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct Meta {
    #[serde(default)]
    pub source: Source,
    #[serde(default)]
    pub next_cursor: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct Rows {
    #[serde(default)]
    pub data: Vec<Value>,
    #[serde(default)]
    pub meta: Meta,
}

impl Rows {
    pub fn agency(&self) -> Option<&str> {
        Some(self.meta.source.agency.trim()).filter(|a| !a.is_empty())
    }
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
    remaining: AtomicI64,
    remaining_day: AtomicI64,
}

type Error = Box<dyn std::error::Error + Send + Sync>;

enum Fetched {
    NotModified,
    Fresh(Rows, Option<String>),
}

impl Dashboard {
    pub fn new(client_id: String, client_secret: String) -> Self {
        let http = reqwest::Client::builder()
            .user_agent("twdash-linebot/0.1")
            .timeout(Duration::from_secs(10))
            .build()
            .expect("http client");
        Self {
            http,
            client_id,
            client_secret,
            token: Mutex::new(None),
            cache: Mutex::new(HashMap::new()),
            remaining: AtomicI64::new(i64::MAX),
            remaining_day: AtomicI64::new(taiwan_day()),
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

    fn quota_left(&self) -> i64 {
        if self.remaining_day.load(Ordering::Relaxed) != taiwan_day() {
            return i64::MAX;
        }
        self.remaining.load(Ordering::Relaxed)
    }

    fn set_quota_left(&self, left: i64) {
        self.remaining_day.store(taiwan_day(), Ordering::Relaxed);
        self.remaining.store(left, Ordering::Relaxed);
    }

    fn quota_low(&self) -> bool {
        self.quota_left() <= QUOTA_RESERVE
    }

    async fn slot(&self, key: &str) -> Arc<Mutex<Option<Entry>>> {
        self.cache
            .lock()
            .await
            .entry(key.to_string())
            .or_default()
            .clone()
    }

    pub async fn rows(&self, path: &str, ttl: Duration) -> Option<Arc<Rows>> {
        let slot = self.slot(path).await;
        let mut entry = slot.lock().await;
        if let Some(e) = entry.as_ref()
            && (e.fetched_at.elapsed() < ttl || self.quota_low())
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

    pub async fn all_rows(&self, path: &str, ttl: Duration) -> Option<Arc<Rows>> {
        let slot = self.slot(path).await;
        let mut entry = slot.lock().await;
        if let Some(e) = entry.as_ref()
            && (e.fetched_at.elapsed() < ttl || self.quota_low())
        {
            return Some(e.rows.clone());
        }
        let mut all = Rows::default();
        let mut cursor: Option<String> = None;
        let mut complete = false;
        for _ in 0..MAX_PAGES {
            let page_path = match &cursor {
                Some(c) => {
                    let sep = if path.contains('?') { '&' } else { '?' };
                    format!("{path}{sep}cursor={}", urlencode(c))
                }
                None => path.to_string(),
            };
            match self.fetch(&page_path, None).await {
                Ok(Fetched::Fresh(page, _)) => {
                    all.meta.source = page.meta.source.clone();
                    all.data.extend(page.data);
                    cursor = page.meta.next_cursor.filter(|c| !c.is_empty());
                    if cursor.is_none() {
                        complete = true;
                        break;
                    }
                }
                Ok(Fetched::NotModified) => break,
                Err(e) => {
                    tracing::warn!("dashboard.tw {page_path}: {e}");
                    break;
                }
            }
        }
        if complete {
            *entry = Some(Entry {
                rows: Arc::new(all),
                etag: None,
                fetched_at: Instant::now(),
            });
        }
        entry.as_ref().map(|e| e.rows.clone())
    }

    async fn fetch(&self, path: &str, etag: Option<&str>) -> Result<Fetched, Error> {
        if self.quota_left() <= 0 {
            return Err("daily quota used up".into());
        }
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
            if let Some(left) = response
                .headers()
                .get("X-RateLimit-Remaining")
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.parse::<i64>().ok())
            {
                self.set_quota_left(left);
                if left <= QUOTA_RESERVE {
                    tracing::warn!("dashboard.tw quota low: {left} calls left today");
                }
            }
            match response.status() {
                StatusCode::UNAUTHORIZED if attempt == 0 => {
                    bearer = self.access_token(Some(&bearer)).await?;
                }
                StatusCode::NOT_MODIFIED => return Ok(Fetched::NotModified),
                StatusCode::TOO_MANY_REQUESTS => {
                    self.set_quota_left(0);
                    return Err("HTTP 429".into());
                }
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

fn taiwan_day() -> i64 {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    (secs + 8 * 3600) / 86400
}

pub fn urlencode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn urlencode_handles_chinese_and_symbols() {
        assert_eq!(urlencode("abc-1_2.~"), "abc-1_2.~");
        assert_eq!(urlencode("a b&c"), "a%20b%26c");
        assert_eq!(urlencode("臺"), "%E8%87%BA");
    }

    #[test]
    fn rows_reads_next_cursor() {
        let rows: Rows = serde_json::from_str(
            r#"{"data":[{"a":1}],"meta":{"source":{"agency":"衛生福利部"},"next_cursor":"abc"}}"#,
        )
        .unwrap();
        assert_eq!(rows.data.len(), 1);
        assert_eq!(rows.meta.next_cursor.as_deref(), Some("abc"));
        assert_eq!(rows.agency(), Some("衛生福利部"));
    }
}
