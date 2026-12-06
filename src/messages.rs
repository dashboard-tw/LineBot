use line_bot_sdk_rust::line_messaging_api::models::Message;
use serde_json::{Value, json};

use crate::county::{self, County};
use crate::report::{Section, Spot, Time};

const BLUE: &str = "#2f7ce0";
const INK: &str = "#0d1b2e";
const GRAY: &str = "#5b6675";

pub const SITE: &str = "https://dashboard.tw";

pub fn county_url(county: &County) -> String {
    format!("{SITE}/county/{}", county.code)
}

#[derive(Clone, Debug)]
pub struct Card {
    pub title: String,
    pub now: Time,
    pub sections: Vec<Section>,
    pub sources: Vec<String>,
    pub more_url: String,
    pub buttons: Vec<(String, String)>,
    pub quick: Quick,
    pub swipe: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Quick {
    Counties,
    Location,
    Place,
    None,
}

fn quick_reply(kind: Quick) -> Option<Value> {
    let items: Vec<Value> = match kind {
        Quick::None => return None,
        Quick::Location => vec![json!({
            "type": "action",
            "action": {"type": "location", "label": "傳送我的位置"}
        })],
        Quick::Place => vec![
            json!({
                "type": "action",
                "action": {"type": "location", "label": "傳新的位置"}
            }),
            json!({
                "type": "action",
                "action": {"type": "message", "label": "清除位置", "text": "清除位置"}
            }),
        ],
        Quick::Counties => county::QUICK_PICKS
            .iter()
            .filter_map(|code| county::by_code(code))
            .map(|c| {
                json!({
                    "type": "action",
                    "action": {"type": "message", "label": c.name, "text": c.name}
                })
            })
            .collect(),
    };
    Some(json!({ "items": items }))
}

pub fn text(body: &str, quick: Quick) -> Value {
    let mut m = json!({"type": "text", "text": body});
    if let Some(q) = quick_reply(quick) {
        m["quickReply"] = q;
    }
    m
}

pub fn welcome(public_url: &str) -> Value {
    let para =
        |t: &str| json!({"type": "text", "text": t, "size": "lg", "color": INK, "wrap": true});
    json!({
        "type": "flex",
        "altText": "歡迎使用臺灣儀表板。請打你住的縣市，例如「台北」或「高雄」。",
        "contents": {
            "type": "bubble",
            "size": "giga",
            "hero": {
                "type": "image",
                "url": format!("{public_url}/welcome.png?v=1"),
                "size": "full",
                "aspectRatio": "1:1",
                "aspectMode": "fit"
            },
            "body": {
                "type": "box", "layout": "vertical", "spacing": "lg", "paddingAll": "xl",
                "contents": [
                    {"type": "text", "text": "歡迎使用臺灣儀表板。", "size": "xl", "weight": "bold", "color": INK, "wrap": true},
                    para("請打你住的縣市，例如「台北」或「高雄」。也可以直接按下面的按鈕。"),
                    para("選好之後，按下方的選單就能看天氣、空氣品質、停水停電和地震。"),
                    {"type": "text", "text": "臺灣儀表板是雲際科技工作室的公益專案，不隸屬於任何政府機關。", "size": "sm", "color": GRAY, "wrap": true}
                ]
            }
        },
        "quickReply": quick_reply(Quick::Counties)
    })
}

pub fn ask_county() -> Value {
    text(
        "請打你住的縣市，例如「台北」。\n也可以按下面的按鈕。",
        Quick::Counties,
    )
}

pub fn ask_location(what: &str) -> Value {
    text(
        &format!(
            "要查{what}，請按下面的「傳送我的位置」。\n\n位置會記住，下次不用再傳。\n想刪掉時，打「清除位置」。"
        ),
        Quick::Location,
    )
}

pub fn my_location(place: Option<&str>) -> Value {
    match place {
        Some(p) => text(
            &format!(
                "你記住的位置在{p}附近。\n\n要換位置，按「傳新的位置」。\n要刪掉，按「清除位置」。"
            ),
            Quick::Place,
        ),
        None => text(
            "目前沒有記住你的位置。\n\n請按下面的「傳送我的位置」。\n位置會記住，查附近時不用再傳。",
            Quick::Location,
        ),
    }
}

pub fn location_cleared() -> Value {
    text(
        "已經刪掉你的位置。\n下次查附近時，再傳一次就好。",
        Quick::None,
    )
}

pub fn help() -> Value {
    text(
        "請按下方的選單。\n\n\
         也可以打字，例如：\n\
         「台中」看台中市今天的情況\n\
         「天氣」「地震」「AED」\n\
         「換縣市」改成別的縣市",
        Quick::Counties,
    )
}

const HEADER_BG: &str = INK;
const HEADER_SUB: &str = "#b9c6d8";
const SECTION_BG: &str = "#f1f5f9";

fn spot_box(spot: &Spot, public_url: &str) -> Value {
    let mut contents = vec![json!({
        "type": "text", "text": spot.name, "size": "md", "weight": "bold", "color": INK, "wrap": true
    })];
    for line in &spot.lines {
        contents
            .push(json!({"type": "text", "text": line, "size": "sm", "color": GRAY, "wrap": true}));
    }
    if let Some(place) = spot.map.as_ref().filter(|p| p.has_target()) {
        contents.push(json!({
            "type": "button",
            "style": "secondary",
            "color": "#ffffff",
            "height": "sm",
            "margin": "sm",
            "action": {"type": "uri", "label": "開地圖", "uri": place.link(public_url)}
        }));
    }
    json!({
        "type": "box", "layout": "vertical", "spacing": "xs", "margin": "md",
        "contents": contents
    })
}

fn section_box(s: &Section, public_url: &str) -> Value {
    let mut contents = vec![
        json!({"type": "text", "text": s.title, "size": "sm", "weight": "bold", "color": BLUE}),
        json!({"type": "text", "text": s.headline, "size": "lg", "weight": "bold", "color": INK, "wrap": true}),
    ];
    for line in &s.lines {
        contents
            .push(json!({"type": "text", "text": line, "size": "md", "color": INK, "wrap": true}));
    }
    for (i, spot) in s.spots.iter().enumerate() {
        if i > 0 {
            contents.push(json!({"type": "separator", "margin": "md", "color": "#d6dde6"}));
        }
        contents.push(spot_box(spot, public_url));
    }
    json!({
        "type": "box", "layout": "vertical", "spacing": "xs", "margin": "md",
        "paddingAll": "md", "backgroundColor": SECTION_BG, "cornerRadius": "md",
        "contents": contents
    })
}

const MAX_BUBBLES: usize = 12;

fn source_text(c: &Card) -> String {
    if c.sources.is_empty() {
        "資料整理：臺灣儀表板".to_string()
    } else {
        format!("資料來源：{}，經臺灣儀表板整理", c.sources.join("、"))
    }
}

fn alt_text(c: &Card) -> String {
    format!(
        "{}：{}",
        c.title,
        c.sections
            .iter()
            .map(|s| format!("{} {}", s.title, s.headline))
            .collect::<Vec<_>>()
            .join("，")
    )
    .chars()
    .take(390)
    .collect()
}

fn footer_buttons(c: &Card) -> Vec<Value> {
    let mut footer = vec![json!({
        "type": "button", "style": "primary", "color": BLUE, "height": "md",
        "action": {"type": "uri", "label": "看更多", "uri": c.more_url}
    })];
    for (label, data) in &c.buttons {
        footer.push(json!({
            "type": "button", "style": "secondary", "height": "md",
            "action": {"type": "postback", "label": label, "data": data, "displayText": label}
        }));
    }
    footer
}

fn spot_bubble(title: &str, spot: &Spot, i: usize, n: usize, public_url: &str) -> Value {
    let (distance, rest) = match spot.lines.split_first() {
        Some((d, rest)) if d.starts_with("約 ") => (Some(d), rest),
        _ => (None, spot.lines.as_slice()),
    };
    let order = if distance.is_some() {
        format!("第 {} 近，共 {n} 個", i + 1)
    } else {
        format!("第 {} 個，共 {n} 個", i + 1)
    };
    let mut body = vec![];
    if let Some(d) = distance {
        body.push(json!({"type": "text", "text": d, "size": "xl", "weight": "bold", "color": BLUE, "wrap": true}));
    }
    body.push(json!({"type": "text", "text": spot.name, "size": "lg", "weight": "bold", "color": INK, "wrap": true}));
    for line in rest {
        body.push(json!({"type": "text", "text": line, "size": "md", "color": GRAY, "wrap": true}));
    }
    let mut bubble = json!({
        "type": "bubble",
        "size": "kilo",
        "header": {
            "type": "box", "layout": "vertical", "paddingAll": "lg", "backgroundColor": HEADER_BG,
            "contents": [
                {"type": "text", "text": title, "size": "lg", "weight": "bold", "color": "#ffffff", "wrap": true},
                {"type": "text", "text": order, "size": "sm", "color": HEADER_SUB}
            ]
        },
        "body": {"type": "box", "layout": "vertical", "spacing": "sm", "paddingAll": "lg", "contents": body}
    });
    if let Some(place) = spot.map.as_ref().filter(|p| p.has_target()) {
        bubble["footer"] = json!({
            "type": "box", "layout": "vertical", "paddingAll": "lg", "paddingTop": "none",
            "contents": [{
                "type": "button", "style": "primary", "color": BLUE, "height": "md",
                "action": {"type": "uri", "label": "開地圖", "uri": place.link(public_url)}
            }]
        });
    }
    bubble
}

fn swipe_card(c: &Card, public_url: &str) -> Option<Value> {
    let with_spots: Vec<&Section> = c.sections.iter().filter(|s| !s.spots.is_empty()).collect();
    if !c.swipe || with_spots.is_empty() {
        return None;
    }
    let mut bubbles = vec![];
    for s in &with_spots {
        let title = if c.sections.len() == 1 {
            c.title.as_str()
        } else {
            s.title
        };
        for (i, spot) in s.spots.iter().enumerate() {
            if bubbles.len() + 1 < MAX_BUBBLES {
                bubbles.push(spot_bubble(title, spot, i, s.spots.len(), public_url));
            }
        }
    }
    let mut last = vec![
        json!({"type": "text", "text": c.title, "size": "lg", "weight": "bold", "color": INK, "wrap": true}),
    ];
    for s in c.sections.iter().filter(|s| s.spots.is_empty()) {
        last.push(json!({"type": "text", "text": format!("{}：{}", s.title, s.headline), "size": "md", "color": INK, "wrap": true}));
    }
    last.push(json!({"type": "text", "text": "到臺灣儀表板看地圖和完整清單。", "size": "md", "color": INK, "wrap": true}));
    last.push(json!({"type": "text", "text": format!("{} 查詢", c.now.format("%-m/%-d %H:%M")), "size": "sm", "color": GRAY}));
    last.push(
        json!({"type": "text", "text": source_text(c), "size": "sm", "color": GRAY, "wrap": true}),
    );
    bubbles.push(json!({
        "type": "bubble",
        "size": "kilo",
        "body": {"type": "box", "layout": "vertical", "spacing": "md", "paddingAll": "lg", "contents": last},
        "footer": {"type": "box", "layout": "vertical", "spacing": "sm", "paddingAll": "lg", "paddingTop": "none", "contents": footer_buttons(c)}
    }));
    let mut m = json!({
        "type": "flex",
        "altText": alt_text(c),
        "contents": {"type": "carousel", "contents": bubbles}
    });
    if let Some(q) = quick_reply(c.quick) {
        m["quickReply"] = q;
    }
    Some(m)
}

pub fn card(c: &Card, public_url: &str) -> Value {
    if let Some(m) = swipe_card(c, public_url) {
        return m;
    }
    let header = json!({
        "type": "box", "layout": "vertical", "paddingAll": "lg", "backgroundColor": HEADER_BG,
        "contents": [
            {"type": "text", "text": c.title, "size": "xl", "weight": "bold", "color": "#ffffff", "wrap": true},
            {
                "type": "text",
                "text": format!("{} 查詢", c.now.format("%-m/%-d %H:%M")),
                "size": "sm",
                "color": HEADER_SUB
            }
        ]
    });
    let mut body: Vec<Value> = c
        .sections
        .iter()
        .map(|s| section_box(s, public_url))
        .collect();
    body.push(json!({"type": "text", "text": source_text(c), "size": "sm", "color": GRAY, "wrap": true, "margin": "lg"}));

    let footer = footer_buttons(c);
    let mut m = json!({
        "type": "flex",
        "altText": alt_text(c),
        "contents": {
            "type": "bubble",
            "size": "mega",
            "header": header,
            "body": {"type": "box", "layout": "vertical", "paddingAll": "lg", "paddingTop": "md", "contents": body},
            "footer": {"type": "box", "layout": "vertical", "spacing": "sm", "paddingAll": "lg", "paddingTop": "none", "contents": footer}
        }
    });
    if let Some(q) = quick_reply(c.quick) {
        m["quickReply"] = q;
    }
    m
}

pub fn to_sdk(value: Value) -> Result<Message, serde_json::Error> {
    serde_json::from_value(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geo::Point;
    use crate::maplink::Place;
    use chrono::DateTime;

    const PUBLIC: &str = "https://line.dashboard.tw";

    fn sample() -> Card {
        let mut section = Section::new("AED", "最近的 AED", vec![]);
        section.spots.push(Spot {
            name: "臺北車站".into(),
            lines: vec!["約 350 公尺".into(), "一樓服務台旁".into()],
            map: Some(Place::new(
                "臺北車站",
                Some("臺北市中正區北平西路3號"),
                Point::new(25.0478, 121.517),
            )),
        });
        Card {
            title: "臺北市".into(),
            now: DateTime::parse_from_rfc3339("2026-12-06T20:40:00+08:00").unwrap(),
            sections: vec![
                Section::new(
                    "天氣",
                    "今晚到明天早上 多雲",
                    vec!["氣溫 16 到 19 度".into()],
                ),
                section,
            ],
            sources: vec!["交通部中央氣象署".into()],
            more_url: format!("{SITE}/county/63000"),
            buttons: vec![("換縣市".into(), "county".into())],
            quick: Quick::Counties,
            swipe: false,
        }
    }

    #[test]
    fn every_message_converts_to_sdk_type() {
        for m in [
            welcome(PUBLIC),
            ask_county(),
            help(),
            ask_location("AED"),
            my_location(Some("臺北市中正區")),
            my_location(None),
            card(&sample(), PUBLIC),
        ] {
            let original = m.clone();
            let sdk = to_sdk(m).expect("SDK should accept the message");
            let back = serde_json::to_value(&sdk).unwrap();
            assert_eq!(back["type"], original["type"]);
            assert!(!back["quickReply"]["items"].as_array().unwrap().is_empty());
        }
    }

    #[test]
    fn welcome_shows_guide_image_from_our_site() {
        let m = serde_json::to_value(to_sdk(welcome(PUBLIC)).unwrap()).unwrap();
        assert_eq!(m["type"], "flex");
        assert_eq!(
            m["contents"]["hero"]["url"],
            "https://line.dashboard.tw/welcome.png?v=1"
        );
        assert!(m.to_string().contains("不隸屬於任何政府機關"));
    }

    #[test]
    fn location_question_offers_location_button() {
        let m = serde_json::to_value(to_sdk(ask_location("AED")).unwrap()).unwrap();
        assert_eq!(m["quickReply"]["items"][0]["action"]["type"], "location");
    }

    #[test]
    fn card_links_only_to_dashboard_domains() {
        let text = card(&sample(), PUBLIC).to_string();
        for part in text.split("https://").skip(1) {
            let host: String = part
                .chars()
                .take_while(|c| *c != '/' && *c != '"')
                .collect();
            assert!(
                host == "dashboard.tw" || host.ends_with(".dashboard.tw"),
                "unexpected host {host}"
            );
        }
        assert!(text.contains("https://line.dashboard.tw/map?name="));
        assert!(text.contains("開地圖"));
    }

    #[test]
    fn card_has_source_and_buttons() {
        let sdk = serde_json::to_value(to_sdk(card(&sample(), PUBLIC)).unwrap()).unwrap();
        let text = sdk.to_string();
        assert!(text.contains("資料來源：交通部中央氣象署，經臺灣儀表板整理"));
        assert!(text.contains("看更多"));
        assert!(text.contains("換縣市"));
    }

    #[test]
    fn place_lists_become_swipeable_cards() {
        let mut c = sample();
        c.swipe = true;
        let m = serde_json::to_value(to_sdk(card(&c, PUBLIC)).unwrap()).unwrap();
        let bubbles = m["contents"]["contents"].as_array().unwrap();
        assert_eq!(m["contents"]["type"], "carousel");
        assert_eq!(bubbles.len(), 2);
        let first = bubbles[0].to_string();
        assert!(first.contains("約 350 公尺"));
        assert!(first.contains("第 1 近，共 1 個"));
        assert!(first.contains("開地圖"));
        let last = bubbles[1].to_string();
        assert!(last.contains("資料來源：交通部中央氣象署，經臺灣儀表板整理"));
        assert!(last.contains("看更多"));
        assert!(last.contains("換縣市"));
        assert!(!m["quickReply"]["items"].as_array().unwrap().is_empty());
    }

    #[test]
    fn swipe_without_places_stays_one_card() {
        let mut c = sample();
        c.swipe = true;
        c.sections.retain(|s| s.spots.is_empty());
        let m = card(&c, PUBLIC);
        assert_eq!(m["contents"]["type"], "bubble");
    }
}
