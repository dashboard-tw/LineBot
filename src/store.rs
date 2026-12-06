use std::collections::HashMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::sync::Mutex;

use crate::geo::Point;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
struct User {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    county: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    location: Option<[f64; 2]>,
}

impl User {
    fn is_empty(&self) -> bool {
        self.county.is_none() && self.location.is_none()
    }
}

pub struct Store {
    path: PathBuf,
    users: Mutex<HashMap<String, User>>,
}

fn round(v: f64) -> f64 {
    (v * 10_000.0).round() / 10_000.0
}

fn parse(text: &str) -> std::io::Result<HashMap<String, User>> {
    let raw: HashMap<String, Value> = serde_json::from_str(text).map_err(std::io::Error::other)?;
    raw.into_iter()
        .map(|(id, v)| {
            let user = match v {
                Value::String(code) => User {
                    county: Some(code),
                    location: None,
                },
                other => serde_json::from_value(other).map_err(std::io::Error::other)?,
            };
            Ok((id, user))
        })
        .collect()
}

impl Store {
    pub fn open(path: PathBuf) -> std::io::Result<Self> {
        let users = match std::fs::read_to_string(&path) {
            Ok(text) => parse(&text)?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => HashMap::new(),
            Err(e) => return Err(e),
        };
        Ok(Self {
            path,
            users: Mutex::new(users),
        })
    }

    pub async fn get(&self, user_id: &str) -> Option<String> {
        self.users.lock().await.get(user_id)?.county.clone()
    }

    pub async fn location(&self, user_id: &str) -> Option<Point> {
        let [lat, lon] = self.users.lock().await.get(user_id)?.location?;
        Point::new(lat, lon)
    }

    pub async fn set(&self, user_id: &str, county_code: &str) -> std::io::Result<()> {
        self.update(user_id, |u| u.county = Some(county_code.to_string()))
            .await
    }

    pub async fn set_location(&self, user_id: &str, at: Point) -> std::io::Result<()> {
        self.update(user_id, |u| {
            u.location = Some([round(at.lat), round(at.lon)])
        })
        .await
    }

    pub async fn clear_location(&self, user_id: &str) -> std::io::Result<()> {
        self.update(user_id, |u| u.location = None).await
    }

    pub async fn remove(&self, user_id: &str) -> std::io::Result<()> {
        let mut users = self.users.lock().await;
        if users.remove(user_id).is_some() {
            self.save(&users).await?;
        }
        Ok(())
    }

    async fn update(&self, user_id: &str, change: impl FnOnce(&mut User)) -> std::io::Result<()> {
        let mut users = self.users.lock().await;
        let before = users.get(user_id).cloned().unwrap_or_default();
        let mut after = before.clone();
        change(&mut after);
        if after == before {
            return Ok(());
        }
        if after.is_empty() {
            users.remove(user_id);
        } else {
            users.insert(user_id.to_string(), after);
        }
        self.save(&users).await
    }

    async fn save(&self, users: &HashMap<String, User>) -> std::io::Result<()> {
        if let Some(dir) = self.path.parent() {
            tokio::fs::create_dir_all(dir).await?;
        }
        let tmp = self.path.with_extension("json.tmp");
        tokio::fs::write(&tmp, serde_json::to_vec(users)?).await?;
        tokio::fs::rename(&tmp, &self.path).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> (PathBuf, PathBuf) {
        let dir = std::env::temp_dir().join(format!("linebot-store-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        (dir.clone(), dir.join("users.json"))
    }

    #[tokio::test]
    async fn keeps_county_after_reopen_and_forgets_on_remove() {
        let (dir, path) = temp("county");
        let store = Store::open(path.clone()).unwrap();
        assert_eq!(store.get("U1").await, None);
        store.set("U1", "63000").await.unwrap();

        let store = Store::open(path.clone()).unwrap();
        assert_eq!(store.get("U1").await.as_deref(), Some("63000"));
        store.remove("U1").await.unwrap();

        let store = Store::open(path).unwrap();
        assert_eq!(store.get("U1").await, None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn reads_old_file_and_keeps_location_until_cleared() {
        let (dir, path) = temp("location");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(&path, r#"{"U1":"68000"}"#).unwrap();

        let store = Store::open(path.clone()).unwrap();
        assert_eq!(store.get("U1").await.as_deref(), Some("68000"));
        let at = Point::new(24.993_712_3, 121.300_987_6).unwrap();
        store.set_location("U1", at).await.unwrap();

        let store = Store::open(path.clone()).unwrap();
        let saved = store.location("U1").await.unwrap();
        assert_eq!((saved.lat, saved.lon), (24.9937, 121.301));
        store.clear_location("U1").await.unwrap();
        assert!(store.location("U1").await.is_none());
        assert_eq!(store.get("U1").await.as_deref(), Some("68000"));

        store.set_location("U2", at).await.unwrap();
        store.remove("U2").await.unwrap();
        let store = Store::open(path).unwrap();
        assert!(store.location("U2").await.is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
