use line_bot_sdk_rust::line_messaging_api::models::Message;
use serde_json::{Value, json};

use crate::county::{self, County};
use crate::report::Report;

const BLUE: &str = "#2f7ce0";
const INK: &str = "#0d1b2e";
const GRAY: &str = "#5b6675";

pub const POSTBACK_REPORT: &str = "report";
pub const POSTBACK_COUNTY: &str = "county";

pub fn county_url(county: &County) -> String {
    format!("https://dashboard.tw/county/{}", county.code)
}

fn quick_reply() -> Value {
    let items: Vec<Value> = county::QUICK_PICKS
        .iter()
        .filter_map(|code| county::by_code(code))
        .map(|c| {
            json!({
                "type": "action",
                "action": {"type": "message", "label": c.name, "text": c.name}
            })
        })
        .collect();
    json!({ "items": items })
}

fn text_with_counties(text: &str) -> Value {
    json!({"type": "text", "text": text, "quickReply": quick_reply()})
}

pub fn welcome() -> Value {
    text_with_counties(
        "歡迎使用臺灣儀表板。\n\n\
         請打你住的縣市，例如「台北」或「高雄」。\n\
         也可以直接按下面的按鈕。\n\n\
         選好之後會告訴你天氣、空氣品質、停水停電和地震。\n\
         下次按選單就能再看一次。\n\n\
         臺灣儀表板是雲際科技工作室的公益專案，跟政府機關沒有關係。",
    )
}

pub fn ask_county() -> Value {
    text_with_counties("請打你住的縣市，例如「台北」。\n也可以按下面的按鈕。")
}

pub fn help() -> Value {
    text_with_counties(
        "這裡可以查你住的縣市。\n\n\
         打縣市名稱，例如「台中」。\n\
         或按下面的按鈕。",
    )
}

fn section_box(title: &str, headline: &str, lines: &[String]) -> Value {
    let mut contents = vec![
        json!({"type": "text", "text": title, "size": "md", "weight": "bold", "color": BLUE}),
        json!({"type": "text", "text": headline, "size": "xl", "weight": "bold", "color": INK, "wrap": true}),
    ];
    for line in lines {
        contents
            .push(json!({"type": "text", "text": line, "size": "lg", "color": INK, "wrap": true}));
    }
    json!({"type": "box", "layout": "vertical", "spacing": "xs", "contents": contents})
}

pub fn report_card(report: &Report) -> Value {
    let mut body = vec![
        json!({"type": "text", "text": report.county.name, "size": "xxl", "weight": "bold", "color": INK}),
        json!({
            "type": "text",
            "text": format!("{} 查詢", report.now.format("%-m/%-d %H:%M")),
            "size": "md",
            "color": GRAY
        }),
    ];
    for s in &report.sections {
        body.push(json!({"type": "separator", "margin": "lg"}));
        let mut b = section_box(s.title, &s.headline, &s.lines);
        b["margin"] = json!("lg");
        body.push(b);
    }
    let source = if report.sources.is_empty() {
        "資料整理：臺灣儀表板".to_string()
    } else {
        format!("資料來源：{}，經臺灣儀表板整理", report.sources.join("、"))
    };
    body.push(json!({"type": "separator", "margin": "lg"}));
    body.push(json!({"type": "text", "text": source, "size": "sm", "color": GRAY, "wrap": true, "margin": "lg"}));

    let alt = format!(
        "{}：{}",
        report.county.name,
        report
            .sections
            .iter()
            .map(|s| format!("{} {}", s.title, s.headline))
            .collect::<Vec<_>>()
            .join("，")
    );
    json!({
        "type": "flex",
        "altText": alt.chars().take(400).collect::<String>(),
        "contents": {
            "type": "bubble",
            "size": "giga",
            "body": {"type": "box", "layout": "vertical", "paddingAll": "xl", "contents": body},
            "footer": {
                "type": "box",
                "layout": "vertical",
                "spacing": "md",
                "contents": [
                    {
                        "type": "button",
                        "style": "primary",
                        "color": BLUE,
                        "height": "md",
                        "action": {"type": "uri", "label": "看更多", "uri": county_url(&report.county)}
                    },
                    {
                        "type": "button",
                        "style": "secondary",
                        "height": "md",
                        "action": {"type": "postback", "label": "換縣市", "data": POSTBACK_COUNTY, "displayText": "換縣市"}
                    }
                ]
            }
        },
        "quickReply": quick_reply()
    })
}

pub fn to_sdk(value: Value) -> Result<Message, serde_json::Error> {
    serde_json::from_value(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::report::Section;
    use chrono::DateTime;

    fn sample() -> Report {
        Report {
            county: county::by_code("63000").unwrap(),
            now: DateTime::parse_from_rfc3339("2026-12-06T20:40:00+08:00").unwrap(),
            sections: vec![Section {
                title: "天氣",
                headline: "今晚到明天早上 多雲".into(),
                lines: vec!["氣溫 16 到 19 度".into()],
            }],
            sources: vec!["交通部中央氣象署".into()],
        }
    }

    #[test]
    fn every_message_converts_to_sdk_type() {
        for m in [welcome(), ask_county(), help(), report_card(&sample())] {
            let original = m.clone();
            let sdk = to_sdk(m).expect("SDK should accept the message");
            let back = serde_json::to_value(&sdk).unwrap();
            assert_eq!(back["type"], original["type"]);
            assert_eq!(back["quickReply"]["items"].as_array().unwrap().len(), 13);
        }
    }

    #[test]
    fn card_links_only_to_dashboard() {
        let card = report_card(&sample()).to_string();
        assert!(card.contains("https://dashboard.tw/county/63000"));
        let links = card.matches("http").count();
        assert_eq!(links, card.matches("https://dashboard.tw/").count());
    }

    #[test]
    fn card_has_source_and_buttons() {
        let card = report_card(&sample());
        let sdk = serde_json::to_value(to_sdk(card).unwrap()).unwrap();
        let text = sdk.to_string();
        assert!(text.contains("資料來源：交通部中央氣象署，經臺灣儀表板整理"));
        assert!(text.contains("看更多"));
        assert!(text.contains("換縣市"));
        assert!(text.contains("\"size\":\"xxl\""));
    }
}
