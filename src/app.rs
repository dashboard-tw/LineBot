use std::collections::HashMap;
use std::future::Future;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::extract::State;
use axum::http::StatusCode;
use chrono::{FixedOffset, Utc};
use line_bot_sdk_rust::client::LINE;
use line_bot_sdk_rust::line_messaging_api::apis::MessagingApiApi;
use line_bot_sdk_rust::line_messaging_api::models::{
    MarkMessagesAsReadByTokenRequest, ReplyMessageRequest, ShowLoadingAnimationRequest,
};
use line_bot_sdk_rust::line_webhook::models::{CallbackRequest, Event, MessageContent, Source};
use line_bot_sdk_rust::parser::signature::validate_signature;
use line_bot_sdk_rust::support::axum::Signature;
use serde_json::Value;

use crate::county::{self, County};
use crate::dashboard::Dashboard;
use crate::features::{self, Ctx, Feature, Need};
use crate::geo::Point;
use crate::limit::Limiter;
use crate::messages::{self, Card, Quick};
use crate::report::Time;
use crate::store::Store;

const PENDING_FOR: Duration = Duration::from_secs(10 * 60);
const REPLY_WITHIN: Duration = Duration::from_secs(25);
const LOADING_SECONDS: i32 = 30;
const SPECIAL_KEYS: &[&str] = &[
    "county",
    "換縣市",
    "選縣市",
    "clear_location",
    "清除位置",
    "刪除位置",
    "my_location",
    "我的位置",
    "guide",
    "使用說明",
    "說明",
    "怎麼用",
];

pub fn understood(text: &str) -> bool {
    let t = text.trim();
    SPECIAL_KEYS.contains(&t) || Feature::from_key(t).is_some() || county::parse(t).is_some()
}

pub struct App {
    pub line: LINE,
    pub channel_secret: String,
    pub dashboard: Dashboard,
    pub store: Store,
    pub public_url: String,
    pub pending: Mutex<HashMap<String, (Feature, Instant)>>,
    pub limiter: Limiter,
}

fn taiwan_now() -> Time {
    Utc::now().with_timezone(&FixedOffset::east_opt(8 * 3600).unwrap())
}

impl App {
    fn ctx(&self) -> Ctx<'_> {
        Ctx {
            dash: &self.dashboard,
            now: taiwan_now(),
        }
    }

    fn remember(&self, user: &str, feature: Feature) {
        let mut pending = self.pending.lock().unwrap();
        pending.retain(|_, (_, at)| at.elapsed() < PENDING_FOR);
        pending.insert(user.to_string(), (feature, Instant::now()));
    }

    fn take_pending(&self, user: &str) -> Option<Feature> {
        let (feature, at) = self.pending.lock().unwrap().remove(user)?;
        (at.elapsed() < PENDING_FOR).then_some(feature)
    }

    async fn render(&self, card: impl Future<Output = Card>) -> Value {
        match tokio::time::timeout(REPLY_WITHIN, card).await {
            Ok(c) => messages::card(&c, &self.public_url),
            Err(_) => messages::text("資料讀取太久，請稍後再試一次。", Quick::None),
        }
    }

    async fn saved_county(&self, user: &str) -> Option<County> {
        county::by_code(&self.store.get(user).await?)
    }

    async fn run(&self, user: &str, feature: Feature) -> Value {
        match feature.need() {
            Need::Location => match self.store.location(user).await {
                Some(at) => {
                    let ctx = self.ctx();
                    self.render(features::at_location(&ctx, feature, at)).await
                }
                None => {
                    self.remember(user, feature);
                    messages::ask_location(feature.place_word())
                }
            },
            Need::County => match self.saved_county(user).await {
                Some(c) => {
                    let ctx = self.ctx();
                    self.render(features::for_county(&ctx, feature, c)).await
                }
                None => {
                    self.remember(user, feature);
                    messages::ask_county()
                }
            },
        }
    }

    async fn on_county(&self, user: &str, county: County) -> Value {
        if let Err(e) = self.store.set(user, county.code).await {
            tracing::error!("save county failed: {e}");
        }
        let feature = self
            .take_pending(user)
            .filter(|f| matches!(f.need(), Need::County))
            .unwrap_or(Feature::Overview);
        let ctx = self.ctx();
        self.render(features::for_county(&ctx, feature, county))
            .await
    }

    async fn on_location(&self, user: &str, at: Point) -> Value {
        if let Err(e) = self.store.set_location(user, at).await {
            tracing::error!("save location failed: {e}");
        }
        let feature = self
            .take_pending(user)
            .filter(|f| matches!(f.need(), Need::Location))
            .unwrap_or(Feature::Nearby);
        let ctx = self.ctx();
        self.render(features::at_location(&ctx, feature, at)).await
    }

    async fn on_key(&self, user: &str, key: &str) -> Option<Value> {
        let key = key.trim();
        if matches!(key, "county" | "換縣市" | "選縣市") {
            return Some(messages::ask_county());
        }
        if matches!(key, "clear_location" | "清除位置" | "刪除位置") {
            if let Err(e) = self.store.clear_location(user).await {
                tracing::error!("clear location failed: {e}");
            }
            return Some(messages::location_cleared());
        }
        if matches!(key, "my_location" | "我的位置") {
            let place = match self.store.location(user).await {
                Some(at) => {
                    let ctx = self.ctx();
                    Some(
                        features::place_name(&ctx, at)
                            .await
                            .unwrap_or_else(|| "臺灣以外".to_string()),
                    )
                }
                None => None,
            };
            if place.is_none() {
                self.remember(user, Feature::Nearby);
            }
            return Some(messages::my_location(place.as_deref()));
        }
        if matches!(key, "guide" | "使用說明" | "說明" | "怎麼用") {
            return Some(messages::welcome(&self.public_url));
        }
        if let Some(feature) = Feature::from_key(key) {
            return Some(self.run(user, feature).await);
        }
        None
    }

    async fn on_text(&self, user: &str, text: &str) -> (Value, bool) {
        if let Some(reply) = self.on_key(user, text).await {
            return (reply, true);
        }
        if let Some(c) = county::parse(text) {
            return (self.on_county(user, c).await, true);
        }
        (messages::help(), false)
    }

    async fn show_loading(&self, user: &str) {
        let request = ShowLoadingAnimationRequest {
            chat_id: user.to_string(),
            loading_seconds: Some(LOADING_SECONDS),
        };
        if let Err(e) = self
            .line
            .messaging_api_client
            .show_loading_animation(request)
            .await
        {
            tracing::warn!("loading animation failed: {e:?}");
        }
    }

    async fn acknowledge(&self, user: &str, read: Option<&String>) {
        tokio::join!(self.mark_read(read), self.show_loading(user));
    }

    async fn mark_read(&self, token: Option<&String>) {
        let Some(token) = token else {
            tracing::info!("no read token in message");
            return;
        };
        let request = MarkMessagesAsReadByTokenRequest::new(token.clone());
        match self
            .line
            .messaging_api_client
            .mark_messages_as_read_by_token(request)
            .await
        {
            Ok(()) => tracing::info!("marked as read"),
            Err(e) => tracing::warn!("mark as read failed: {e:?}"),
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
                self.reply(e.reply_token, messages::welcome(&self.public_url))
                    .await;
            }
            Event::UnfollowEvent(e) => {
                if let Some(id) = user_id(&e.source) {
                    self.pending.lock().unwrap().remove(id);
                    if let Err(err) = self.store.remove(id).await {
                        tracing::error!("remove user failed: {err}");
                    }
                }
            }
            Event::MessageEvent(e) => {
                let (Some(token), Some(id)) = (e.reply_token, user_id(&e.source)) else {
                    return;
                };
                let key = match e.message.as_ref() {
                    MessageContent::TextMessageContent(t) => t.text.trim().to_string(),
                    MessageContent::LocationMessageContent(l) => {
                        format!("location:{},{}", l.latitude, l.longitude)
                    }
                    _ => "other".to_string(),
                };
                if !self.limiter.allow(id, &key) {
                    return;
                }
                let reply = match e.message.as_ref() {
                    MessageContent::TextMessageContent(t) if understood(&t.text) => {
                        let read = t.mark_as_read_token.as_ref();
                        let (_, (reply, _)) =
                            tokio::join!(self.acknowledge(id, read), self.on_text(id, &t.text));
                        reply
                    }
                    MessageContent::TextMessageContent(t) => self.on_text(id, &t.text).await.0,
                    MessageContent::LocationMessageContent(l) => {
                        match Point::new(l.latitude, l.longitude) {
                            Some(at) => {
                                let read = l.mark_as_read_token.as_ref();
                                let (_, reply) = tokio::join!(
                                    self.acknowledge(id, read),
                                    self.on_location(id, at)
                                );
                                reply
                            }
                            None => messages::help(),
                        }
                    }
                    _ => messages::help(),
                };
                self.reply(token, reply).await;
            }
            Event::PostbackEvent(e) => {
                let data = e.postback.data.as_str();
                if data.starts_with("tab=") {
                    return;
                }
                let (Some(token), Some(id)) = (e.reply_token, user_id(&e.source)) else {
                    return;
                };
                if !self.limiter.allow(id, data) {
                    return;
                }
                let (_, reply) = tokio::join!(self.show_loading(id), self.on_key(id, data));
                let reply = reply.unwrap_or_else(messages::help);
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

#[cfg(test)]
mod tests {
    use super::understood;

    #[test]
    fn menu_words_and_counties_are_understood() {
        for t in [
            "天氣",
            "我的位置",
            "使用說明",
            "換縣市",
            "清除位置",
            "台北",
            " 高雄市 ",
        ] {
            assert!(understood(t), "{t}");
        }
        for t in ["你好", "", "123"] {
            assert!(!understood(t), "{t}");
        }
    }
}
