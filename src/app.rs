use std::sync::Arc;
use std::time::Duration;

use axum::extract::State;
use axum::http::StatusCode;
use chrono::{FixedOffset, Utc};
use line_bot_sdk_rust::client::LINE;
use line_bot_sdk_rust::line_messaging_api::apis::MessagingApiApi;
use line_bot_sdk_rust::line_messaging_api::models::ReplyMessageRequest;
use line_bot_sdk_rust::line_webhook::models::{CallbackRequest, Event, MessageContent, Source};
use line_bot_sdk_rust::parser::signature::validate_signature;
use line_bot_sdk_rust::support::axum::Signature;
use serde_json::Value;

use crate::county::{self, County};
use crate::dashboard::{Dashboard, Rows};
use crate::messages;
use crate::report::{self, Report};
use crate::store::Store;

pub struct App {
    pub line: LINE,
    pub channel_secret: String,
    pub dashboard: Dashboard,
    pub store: Store,
}

const MIN: u64 = 60;

fn taiwan_now() -> report::Time {
    Utc::now().with_timezone(&FixedOffset::east_opt(8 * 3600).unwrap())
}

fn data(rows: &Option<Arc<Rows>>) -> &[Value] {
    rows.as_ref().map_or(&[], |r| r.data.as_slice())
}

impl App {
    async fn report(&self, county: County) -> Report {
        let d = &self.dashboard;
        let ttl = |m: u64| Duration::from_secs(m * MIN);
        let (forecast, aqi, sites, water, water_tp, power, quake) = tokio::join!(
            d.rows("/datasets/county_forecast/latest", ttl(60)),
            d.rows("/datasets/aqi_obs/latest", ttl(30)),
            d.rows("/datasets/aqi_obs/sites", ttl(24 * 60)),
            d.rows("/datasets/water_outage/latest", ttl(30)),
            d.rows("/datasets/water_outage_taipei/latest", ttl(30)),
            d.rows("/datasets/power_outage/latest", ttl(30)),
            d.rows("/datasets/earthquake/latest", ttl(15)),
        );
        let now = taiwan_now();
        let mut water_rows = data(&water).to_vec();
        water_rows.extend_from_slice(data(&water_tp));
        let sections = vec![
            report::weather(data(&forecast), county.code, now),
            report::air(
                data(&aqi),
                &report::site_counties(data(&sites)),
                county.code,
            ),
            report::outage(&water_rows, data(&power), county.code, now),
            report::earthquake(data(&quake), &county, now),
        ];
        let mut sources: Vec<String> = vec![];
        for rows in [&forecast, &aqi, &water, &water_tp, &power, &quake]
            .into_iter()
            .flatten()
        {
            let agency = rows.meta.source.agency.trim();
            if !agency.is_empty() && !sources.iter().any(|s| s == agency) {
                sources.push(agency.to_string());
            }
        }
        Report {
            county,
            now,
            sections,
            sources,
        }
    }

    async fn report_message(&self, county: County) -> Value {
        let report = tokio::time::timeout(Duration::from_secs(20), self.report(county)).await;
        match report {
            Ok(r) => messages::report_card(&r),
            Err(_) => serde_json::json!({
                "type": "text",
                "text": "資料讀取太久，請稍後再試一次。"
            }),
        }
    }

    async fn saved_county(&self, user_id: Option<&str>) -> Option<County> {
        county::by_code(&self.store.get(user_id?).await?)
    }

    async fn on_text(&self, user_id: Option<&str>, text: &str) -> Value {
        if let Some(c) = county::parse(text) {
            if let Some(id) = user_id
                && let Err(e) = self.store.set(id, c.code).await
            {
                tracing::error!("save county failed: {e}");
            }
            return self.report_message(c).await;
        }
        match text.trim() {
            "換縣市" | "選縣市" => messages::ask_county(),
            "查詢" | "今天" | "天氣" | "空氣品質" | "停水停電" | "地震" => {
                match self.saved_county(user_id).await {
                    Some(c) => self.report_message(c).await,
                    None => messages::ask_county(),
                }
            }
            _ => messages::help(),
        }
    }

    async fn on_postback(&self, user_id: Option<&str>, data: &str) -> Value {
        match data {
            messages::POSTBACK_COUNTY => messages::ask_county(),
            messages::POSTBACK_REPORT => match self.saved_county(user_id).await {
                Some(c) => self.report_message(c).await,
                None => messages::ask_county(),
            },
            _ => messages::help(),
        }
    }

    async fn reply(&self, token: String, message: Value) {
        let message = match messages::to_sdk(message) {
            Ok(m) => m,
            Err(e) => {
                tracing::error!("message does not match SDK model: {e}");
                return;
            }
        };
        let request = ReplyMessageRequest {
            reply_token: token,
            messages: vec![message],
            notification_disabled: None,
        };
        if let Err(e) = self.line.messaging_api_client.reply_message(request).await {
            tracing::error!("reply failed: {e:?}");
        }
    }

    async fn handle(&self, event: Event) {
        match event {
            Event::FollowEvent(e) => {
                self.reply(e.reply_token, messages::welcome()).await;
            }
            Event::UnfollowEvent(e) => {
                if let Some(id) = user_id(&e.source)
                    && let Err(err) = self.store.remove(id).await
                {
                    tracing::error!("remove user failed: {err}");
                }
            }
            Event::MessageEvent(e) => {
                let (Some(token), Some(id)) = (e.reply_token, user_id(&e.source)) else {
                    return;
                };
                let reply = match e.message.as_ref() {
                    MessageContent::TextMessageContent(t) => self.on_text(Some(id), &t.text).await,
                    _ => messages::help(),
                };
                self.reply(token, reply).await;
            }
            Event::PostbackEvent(e) => {
                let (Some(token), Some(id)) = (e.reply_token, user_id(&e.source)) else {
                    return;
                };
                let reply = self.on_postback(Some(id), &e.postback.data).await;
                self.reply(token, reply).await;
            }
            _ => {}
        }
    }
}

fn user_id(source: &Option<Box<Source>>) -> Option<&str> {
    match source.as_deref()? {
        Source::UserSource(u) => u.user_id.as_deref(),
        _ => None,
    }
}

pub async fn callback(
    State(app): State<Arc<App>>,
    signature: Signature,
    body: String,
) -> StatusCode {
    if !validate_signature(&app.channel_secret, &signature.key, &body) {
        return StatusCode::BAD_REQUEST;
    }
    let request: CallbackRequest = match serde_json::from_str(&body) {
        Ok(r) => r,
        Err(e) => {
            tracing::warn!("bad webhook body: {e}");
            return StatusCode::BAD_REQUEST;
        }
    };
    for event in request.events {
        let app = app.clone();
        tokio::spawn(async move { app.handle(event).await });
    }
    StatusCode::OK
}
