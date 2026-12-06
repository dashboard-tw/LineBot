# 臺灣儀表板 LINE 機器人

在 LINE 查你所在縣市的天氣、空氣品質、停水停電、地震和防災資訊。

資料來自 [臺灣儀表板](https://dashboard.tw) 的開放資料 API。
臺灣儀表板是雲際科技工作室的公益專案，不隸屬於任何政府機關。

開發中。

## 怎麼用

- 加好友後，打你住的縣市，例如「台北」。縣市會記住。
- 聊天室下方有選單，分成四頁。

| 頁 | 格子 |
|---|---|
| 今天 | 天氣、空氣品質、停水停電、冷熱提醒 |
| 防災 | 地震、颱風豪雨、淹水土石流、避難處所 |
| 生活 | 我家附近、藥局醫院、AED、長照據點 |
| 設定 | 換縣市、我的位置、使用說明、看網站 |

- 「冷熱提醒」「我家附近」「藥局醫院」「AED」「長照據點」第一次會請你傳送位置。位置會記住，下次不用再傳。打「清除位置」可以刪掉。
- 有地址的地點都有「開地圖」按鈕。iPhone 會開 Apple 地圖，其他手機和電腦會開 Google 地圖。
- 也可以打字，例如「天氣」「地震」「AED」「換縣市」「我的位置」「清除位置」。

## 開發

需要 Rust、Node.js 和一個 LINE Messaging API channel。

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
| `PORT` | 監聽的連接埠，預設 8000 |
| `DATA_DIR` | 存放使用者縣市的資料夾，預設 `data` |
| `PUBLIC_URL` | 機器人對外的網址，預設 `https://line.dashboard.tw` |

| 路徑 | 用途 |
|---|---|
| `/` | 首頁，加入好友的按鈕和行動條碼 |
| `/callback` | LINE webhook |
| `/map` | 依手機系統轉到 Apple 地圖或 Google 地圖 |
| `/healthz` | 健康檢查 |

伺服器只監聽 `127.0.0.1`，對外要經過反向代理或 Cloudflare Tunnel。

機器人只記錄 LINE 的 userId、縣市和最後一次傳的位置。位置只留到小數點後四位。使用者打「清除位置」會刪除位置，封鎖機器人時會刪除整筆紀錄。

## 圖文選單

準備好選單資料夾後，執行：

```bash
cargo run -- richmenu <資料夾>
```

資料夾裡要有 `menus.json` 和選單圖。這個指令會建立選單、設定分頁切換、設成預設選單，並刪除舊的選單。

## 授權

GPLv3，見 [LICENSE](LICENSE)。

## 使用的套件

- [line-bot-sdk-rust](https://github.com/nanato12/line-bot-sdk-rust)，Apache-2.0
