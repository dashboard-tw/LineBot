use std::path::Path;

use reqwest::{Client, Method, RequestBuilder};
use serde::Deserialize;
use serde_json::{Value, json};

const API: &str = "https://api.line.me/v2/bot";
const DATA_API: &str = "https://api-data.line.me/v2/bot";
const NAME_PREFIX: &str = "臺灣儀表板";

type Error = Box<dyn std::error::Error>;

#[derive(Deserialize)]
struct Config {
    default: String,
    menus: Vec<Menu>,
}

#[derive(Deserialize)]
struct Menu {
    alias: String,
    image: String,
    menu: Value,
}

struct Line {
    http: Client,
    token: String,
}

impl Line {
    fn request(&self, method: Method, url: String) -> RequestBuilder {
        self.http.request(method, url).bearer_auth(&self.token)
    }

    async fn send(&self, req: RequestBuilder, what: &str) -> Result<Value, Error> {
        let res = req.send().await?;
        let status = res.status();
        let body = res.text().await?;
        if !status.is_success() {
            return Err(format!("{what} 失敗：{status} {body}").into());
        }
        Ok(serde_json::from_str(&body).unwrap_or(Value::Null))
    }
}

pub async fn apply(dir: &Path, token: String) -> Result<(), Error> {
    let config: Config = serde_json::from_str(&std::fs::read_to_string(dir.join("menus.json"))?)?;
    let line = Line {
        http: Client::new(),
        token,
    };

    for m in &config.menus {
        line.send(
            line.request(Method::POST, format!("{API}/richmenu/validate"))
                .json(&m.menu),
            &format!("檢查 {}", m.alias),
        )
        .await?;
    }

    let old = line
        .send(
            line.request(Method::GET, format!("{API}/richmenu/list")),
            "讀取選單",
        )
        .await?;
    let old_ids: Vec<String> = old["richmenus"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|m| {
            m["name"]
                .as_str()
                .is_some_and(|n| n.starts_with(NAME_PREFIX))
        })
        .filter_map(|m| m["richMenuId"].as_str().map(str::to_string))
        .collect();

    let mut created = vec![];
    for m in &config.menus {
        let res = line
            .send(
                line.request(Method::POST, format!("{API}/richmenu"))
                    .json(&m.menu),
                &format!("建立 {}", m.alias),
            )
            .await?;
        let id = res["richMenuId"]
            .as_str()
            .ok_or("LINE 沒有回傳選單編號")?
            .to_string();
        let image = std::fs::read(dir.join(&m.image))?;
        line.send(
            line.request(Method::POST, format!("{DATA_API}/richmenu/{id}/content"))
                .header("Content-Type", "image/png")
                .body(image),
            &format!("上傳 {} 圖片", m.alias),
        )
        .await?;
        println!("建立 {} {id}", m.alias);
        created.push((m.alias.clone(), id));
    }

    let aliases = line
        .send(
            line.request(Method::GET, format!("{API}/richmenu/alias/list")),
            "讀取別名",
        )
        .await?;
    let existing: Vec<&str> = aliases["aliases"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|a| a["richMenuAliasId"].as_str())
        .collect();
    for (alias, id) in &created {
        let req = if existing.contains(&alias.as_str()) {
            line.request(Method::POST, format!("{API}/richmenu/alias/{alias}"))
                .json(&json!({"richMenuId": id}))
        } else {
            line.request(Method::POST, format!("{API}/richmenu/alias"))
                .json(&json!({"richMenuAliasId": alias, "richMenuId": id}))
        };
        line.send(req, &format!("設定別名 {alias}")).await?;
    }

    let default_id = created
        .iter()
        .find(|(alias, _)| *alias == config.default)
        .map(|(_, id)| id)
        .ok_or("menus.json 的 default 找不到對應的選單")?;
    line.send(
        line.request(
            Method::POST,
            format!("{API}/user/all/richmenu/{default_id}"),
        ),
        "設為預設選單",
    )
    .await?;
    println!("預設選單 {}", config.default);

    for id in old_ids {
        line.send(
            line.request(Method::DELETE, format!("{API}/richmenu/{id}")),
            "刪除舊選單",
        )
        .await?;
        println!("刪除舊選單 {id}");
    }
    Ok(())
}
