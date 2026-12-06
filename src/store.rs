use std::collections::HashMap;
use std::path::PathBuf;

use tokio::sync::Mutex;

pub struct Store {
    path: PathBuf,
    users: Mutex<HashMap<String, String>>,
}

impl Store {
    pub fn open(path: PathBuf) -> std::io::Result<Self> {
        let users = match std::fs::read_to_string(&path) {
            Ok(text) => serde_json::from_str(&text).map_err(std::io::Error::other)?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => HashMap::new(),
            Err(e) => return Err(e),
        };
        Ok(Self {
            path,
            users: Mutex::new(users),
        })
    }

    pub async fn get(&self, user_id: &str) -> Option<String> {
        self.users.lock().await.get(user_id).cloned()
    }

    pub async fn set(&self, user_id: &str, county_code: &str) -> std::io::Result<()> {
        let mut users = self.users.lock().await;
        if users.get(user_id).map(String::as_str) == Some(county_code) {
            return Ok(());
        }
        users.insert(user_id.to_string(), county_code.to_string());
        self.save(&users).await
    }

    pub async fn remove(&self, user_id: &str) -> std::io::Result<()> {
        let mut users = self.users.lock().await;
        if users.remove(user_id).is_some() {
            self.save(&users).await?;
        }
        Ok(())
    }

    async fn save(&self, users: &HashMap<String, String>) -> std::io::Result<()> {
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

    #[tokio::test]
    async fn keeps_county_after_reopen_and_forgets_on_remove() {
        let dir = std::env::temp_dir().join(format!("linebot-store-{}", std::process::id()));
        let path = dir.join("users.json");
        let _ = std::fs::remove_dir_all(&dir);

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
}
