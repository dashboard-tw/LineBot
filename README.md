# 臺灣儀表板 LINE 機器人

在 LINE 查你所在縣市的天氣、空氣品質、停水停電和地震。

資料來自 [臺灣儀表板](https://dashboard.tw) 的開放資料 API。
臺灣儀表板是雲際科技工作室的公益專案，跟政府機關沒有關係。

開發中。

## 怎麼用

- 加好友後，打你住的縣市，例如「台北」。
- 機器人會回一張卡片，有天氣、空氣品質、停水停電和地震。
- 縣市會記住。之後打「查詢」就會再看到同一個縣市。
- 打「換縣市」可以改縣市。

## 開發

需要 Rust 和一個 LINE Messaging API channel。

```bash
cp .env.example .env
cargo run
```

`.env` 要填這些值：

| 名稱 | 說明 |
|---|---|
| `LINE_CHANNEL_SECRET` | LINE Developers 的 channel secret |
| `LINE_CHANNEL_ACCESS_TOKEN` | LINE Developers 的 channel access token |
| `DASHBOARD_CLIENT_ID` | dashboard.tw 的 client ID |
| `DASHBOARD_CLIENT_SECRET` | dashboard.tw 的 client secret |
| `PORT` | webhook 監聽的連接埠，預設 8000 |
| `DATA_DIR` | 存放使用者縣市的資料夾，預設 `data` |

webhook 網址是 `/callback`，健康檢查是 `/healthz`。
伺服器只監聽 `127.0.0.1`，對外要經過反向代理或 Cloudflare Tunnel。

機器人只記錄 LINE 的 userId 和縣市。使用者封鎖機器人時會刪除這筆紀錄。

## 授權

GPLv3，見 [LICENSE](LICENSE)。

## 使用的套件

- [line-bot-sdk-rust](https://github.com/nanato12/line-bot-sdk-rust)，Apache-2.0
