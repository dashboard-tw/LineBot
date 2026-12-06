use axum::extract::Query;
use axum::http::{HeaderMap, HeaderValue, header};
use axum::response::{Html, IntoResponse, Response};
use serde::Deserialize;

use crate::dashboard::urlencode;
use crate::geo::Point;

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub struct Place {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub addr: String,
    pub lat: Option<f64>,
    pub lon: Option<f64>,
}

#[derive(Debug, PartialEq)]
pub enum Device {
    Apple,
    Android,
    Other,
}

pub fn device(user_agent: &str) -> Device {
    let ua = user_agent.to_ascii_lowercase();
    if ua.contains("iphone") || ua.contains("ipad") || ua.contains("ipod") {
        Device::Apple
    } else if ua.contains("android") {
        Device::Android
    } else {
        Device::Other
    }
}

fn clean(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_control())
        .take(120)
        .collect::<String>()
        .trim()
        .to_string()
}

impl Place {
    pub fn new(name: &str, addr: Option<&str>, point: Option<Point>) -> Self {
        Self {
            name: clean(name),
            addr: addr.map(clean).unwrap_or_default(),
            lat: point.map(|p| p.lat),
            lon: point.map(|p| p.lon),
        }
    }

    fn point(&self) -> Option<Point> {
        Point::new(self.lat?, self.lon?)
    }

    fn sanitized(&self) -> Self {
        let p = self.point();
        Self {
            name: clean(&self.name),
            addr: clean(&self.addr),
            lat: p.map(|p| p.lat),
            lon: p.map(|p| p.lon),
        }
    }

    pub fn has_target(&self) -> bool {
        !self.addr.is_empty() || self.point().is_some()
    }

    pub fn link(&self, public_url: &str) -> String {
        let mut q = vec![format!("name={}", urlencode(&self.name))];
        if !self.addr.is_empty() {
            q.push(format!("addr={}", urlencode(&self.addr)));
        }
        if let Some(p) = self.point() {
            q.push(format!("lat={:.6}&lon={:.6}", p.lat, p.lon));
        }
        q.push("openExternalBrowser=1".into());
        format!("{}/map?{}", public_url.trim_end_matches('/'), q.join("&"))
    }

    pub fn target(&self, device: &Device) -> String {
        let query = if !self.addr.is_empty() {
            self.addr.clone()
        } else {
            self.name.clone()
        };
        match (device, self.point()) {
            (Device::Apple, Some(p)) => format!(
                "https://maps.apple.com/?ll={:.6},{:.6}&q={}",
                p.lat,
                p.lon,
                urlencode(if self.name.is_empty() {
                    &query
                } else {
                    &self.name
                })
            ),
            (Device::Apple, None) => format!("https://maps.apple.com/?q={}", urlencode(&query)),
            (_, Some(p)) if self.addr.is_empty() => format!(
                "https://www.google.com/maps/search/?api=1&query={:.6},{:.6}",
                p.lat, p.lon
            ),
            _ => format!(
                "https://www.google.com/maps/search/?api=1&query={}",
                urlencode(&query)
            ),
        }
    }
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

pub fn page(place: &Place, device: &Device) -> String {
    let target = escape(&place.target(device));
    let app = match device {
        Device::Apple => "用 Apple 地圖開啟",
        _ => "用 Google 地圖開啟",
    };
    let title = if place.name.is_empty() {
        "地圖".to_string()
    } else {
        escape(&place.name)
    };
    let addr = if place.addr.is_empty() {
        String::new()
    } else {
        format!("<p>{}</p>", escape(&place.addr))
    };
    format!(
        r#"<!DOCTYPE html>
<html lang="zh-Hant-TW">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta name="robots" content="noindex">
<meta http-equiv="refresh" content="0;url={target}">
<title>{title}｜臺灣儀表板</title>
<style>
body{{margin:0;font-family:"Noto Sans TC","PingFang TC","Microsoft JhengHei",sans-serif;background:#eef3f8;color:#0d1b2e}}
main{{max-width:520px;margin:0 auto;padding:40px 24px}}
h1{{font-size:28px;margin:0 0 8px}}
p{{font-size:20px;line-height:1.6;margin:0 0 28px;color:#33404f}}
a{{display:block;text-align:center;background:#2f7ce0;color:#fff;text-decoration:none;font-size:24px;font-weight:700;padding:20px;border-radius:16px}}
small{{display:block;margin-top:28px;font-size:16px;color:#5b6675}}
</style>
</head>
<body>
<main>
<h1>{title}</h1>
{addr}
<a href="{target}">{app}</a>
<small>臺灣儀表板 dashboard.tw</small>
</main>
</body>
</html>"#
    )
}

pub async fn handler(Query(place): Query<Place>, headers: HeaderMap) -> Response {
    let place = place.sanitized();
    if !place.has_target() && place.name.is_empty() {
        return (axum::http::StatusCode::BAD_REQUEST, "missing place").into_response();
    }
    let ua = headers
        .get(header::USER_AGENT)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    let mut response = Html(page(&place, &device(ua))).into_response();
    let h = response.headers_mut();
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    h.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static("default-src 'none'; style-src 'unsafe-inline'"),
    );
    h.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    response
}

#[cfg(test)]
mod tests {
    use super::*;

    const IPHONE: &str =
        "Mozilla/5.0 (iPhone; CPU iPhone OS 18_0 like Mac OS X) AppleWebKit/605.1.15 Line/15.0.0";
    const ANDROID: &str = "Mozilla/5.0 (Linux; Android 15; Pixel 8) AppleWebKit/537.36 Chrome/130.0 Mobile Safari/537.36 Line/15.0.0";
    const DESKTOP: &str =
        "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 Chrome/130.0";

    fn aed() -> Place {
        Place::new(
            "臺北車站",
            Some("臺北市中正區北平西路3號"),
            Point::new(25.0478, 121.517),
        )
    }

    #[test]
    fn detects_device() {
        assert_eq!(device(IPHONE), Device::Apple);
        assert_eq!(device(ANDROID), Device::Android);
        assert_eq!(device(DESKTOP), Device::Other);
    }

    #[test]
    fn apple_maps_on_iphone_google_elsewhere() {
        let p = aed();
        assert!(
            p.target(&Device::Apple)
                .starts_with("https://maps.apple.com/?ll=25.047800,121.517000&q=")
        );
        assert!(
            p.target(&Device::Android)
                .starts_with("https://www.google.com/maps/search/?api=1&query=%E8%87%BA")
        );
        assert_eq!(p.target(&Device::Android), p.target(&Device::Other));
    }

    #[test]
    fn address_only_place_still_works() {
        let p = Place::new("某某藥局", Some("臺北市大安區復興南路1號"), None);
        assert!(p.has_target());
        assert!(
            p.target(&Device::Apple)
                .starts_with("https://maps.apple.com/?q=%E8%87%BA")
        );
    }

    #[test]
    fn link_points_to_bot_and_opens_external_browser() {
        let link = aed().link("https://line.dashboard.tw/");
        assert!(link.starts_with("https://line.dashboard.tw/map?name="));
        assert!(link.ends_with("&openExternalBrowser=1"));
        assert!(!link.contains(' '));
    }

    #[test]
    fn page_escapes_text_and_redirects() {
        let p = Place::new("<b>\"x\"</b>", Some("a&b"), None);
        let html = page(&p, &Device::Other);
        assert!(html.contains("&lt;b&gt;&quot;x&quot;&lt;/b&gt;"));
        assert!(!html.contains("<b>"));
        assert!(html.contains("http-equiv=\"refresh\""));
        assert!(html.contains("用 Google 地圖開啟"));
        assert!(page(&p, &Device::Apple).contains("用 Apple 地圖開啟"));
    }

    #[test]
    fn rejects_bad_coordinates() {
        let p = Place {
            name: "x".into(),
            addr: String::new(),
            lat: Some(999.0),
            lon: Some(121.0),
        }
        .sanitized();
        assert_eq!(p.lat, None);
        assert!(!p.has_target());
    }
}
