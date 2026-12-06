use chrono::Duration;
use serde_json::Value;

use super::today::QUAKE;
use super::{Ctx, Sources, data, minutes};
use crate::county::County;
use crate::geo::Point;
use crate::maplink::Place;
use crate::messages::{Card, Quick, SITE};
use crate::report::{Section, Spot, Time, clock, in_county, intensity_in, text, time};

const QUAKE_LOCAL: &str = "/datasets/earthquake_local/latest";
const WARNING: &str = "/datasets/weather_warning/latest";
const CLOSURE: &str = "/datasets/work_closure/latest";
const ALERT: &str = "/datasets/disaster_alert/latest";
const SHELTER_REPORT: &str = "/datasets/shelter_report/latest";

fn short(s: &str, n: usize) -> String {
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if s.chars().count() > n {
        s.chars().take(n).collect::<String>() + "…"
    } else {
        s
    }
}

fn card(
    ctx: &Ctx<'_>,
    title: String,
    sections: Vec<Section>,
    sources: Sources,
    page: &str,
) -> Card {
    Card {
        title,
        now: ctx.now,
        sections,
        sources: sources.into_vec(),
        more_url: format!("{SITE}{page}"),
        buttons: vec![("換縣市".into(), "county".into())],
        quick: Quick::None,
        swipe: false,
    }
}

fn epicenter(row: &Value) -> Option<String> {
    let loc = text(row, "location")?;
    let place = loc
        .split_once('(')
        .and_then(|(_, rest)| rest.split(')').next())
        .map(|p| p.trim().trim_start_matches("位於").to_string())
        .unwrap_or_else(|| loc.to_string());
    Some(match row.get("magnitude").and_then(Value::as_f64) {
        Some(m) => format!("震央在{place}，規模 {m:.1}"),
        None => format!("震央在{place}"),
    })
}

pub fn felt_quakes(rows: &[Value], county: &County, now: Time, days: i64) -> Vec<Spot> {
    let mut felt: Vec<(Time, Spot)> = rows
        .iter()
        .filter_map(|r| {
            let at = time(r, "origin_time")?;
            let level = intensity_in(text(r, "county_intensities")?, county.name)?;
            Some((
                at,
                Spot {
                    name: format!("{} {}{level}", clock(at, now), county.name),
                    lines: epicenter(r).into_iter().collect(),
                    map: None,
                },
            ))
        })
        .filter(|(at, _)| now - *at < Duration::days(days))
        .collect();
    felt.sort_by_key(|(at, _)| std::cmp::Reverse(*at));
    felt.dedup_by(|a, b| a.1.name == b.1.name);
    felt.into_iter().take(3).map(|(_, s)| s).collect()
}

pub async fn quake(ctx: &Ctx<'_>, county: County) -> Card {
    let (big, local) = tokio::join!(
        ctx.dash.rows(QUAKE, minutes(5)),
        ctx.dash.rows(QUAKE_LOCAL, minutes(5)),
    );
    let mut rows = data(&big).to_vec();
    rows.extend_from_slice(data(&local));
    let spots = felt_quakes(&rows, &county, ctx.now, 30);
    let mut section = if spots.is_empty() {
        let mut s = Section::new(
            "地震",
            format!("最近 30 天{}沒有有感地震", county.name),
            vec![],
        );
        if let Some(latest) = rows
            .iter()
            .filter_map(|r| Some((time(r, "origin_time")?, r)))
            .max_by_key(|(t, _)| *t)
        {
            s.lines
                .push(format!("全臺最近一次是 {}", clock(latest.0, ctx.now)));
            s.lines.extend(epicenter(latest.1));
        }
        s
    } else {
        Section::new("地震", format!("{}最近感覺到的地震", county.name), vec![])
    };
    section.spots = spots;
    let mut sources = Sources::default();
    sources.add(&big);
    card(
        ctx,
        format!("{}的地震", county.name),
        vec![section],
        sources,
        "/earthquake",
    )
}

pub fn active_warnings(rows: &[Value], code: &str, now: Time) -> Vec<String> {
    let mut list: Vec<(Time, String)> = rows
        .iter()
        .filter(|r| in_county(r, code))
        .filter_map(|r| {
            let end = time(r, "ends_at")?;
            (end > now).then_some(())?;
            let name = format!(
                "{}{}",
                text(r, "phenomena").unwrap_or("天氣"),
                text(r, "significance").unwrap_or("特報")
            );
            Some((end, format!("{name}，到{}", clock(end, now))))
        })
        .collect();
    list.sort_by_key(|(end, _)| *end);
    list.dedup_by(|a, b| a.1 == b.1);
    list.into_iter().map(|(_, s)| s).collect()
}

pub fn closures(rows: &[Value], code: &str, now: Time) -> Vec<String> {
    let today = now.date_naive();
    let mut list: Vec<(String, String)> = rows
        .iter()
        .filter(|r| in_county(r, code))
        .filter_map(|r| {
            let day = chrono::NaiveDate::parse_from_str(text(r, "day")?, "%Y-%m-%d").ok()?;
            let label = match (day - today).num_days() {
                0 => "今天".to_string(),
                1 => "明天".to_string(),
                d if d > 1 => day.format("%-m/%-d").to_string(),
                _ => return None,
            };
            Some((day.to_string(), format!("{label}：{}", text(r, "status")?)))
        })
        .collect();
    list.sort();
    list.into_iter().map(|(_, s)| s).collect()
}

pub async fn storm(ctx: &Ctx<'_>, county: County) -> Card {
    let (warn, close) = tokio::join!(
        ctx.dash.rows(WARNING, minutes(5)),
        ctx.dash.rows(CLOSURE, minutes(10)),
    );
    let warnings = active_warnings(data(&warn), county.code, ctx.now);
    let head = if warnings.is_empty() {
        "目前沒有颱風或豪雨的警特報".to_string()
    } else {
        format!("目前有 {} 個警特報", warnings.len())
    };
    let closing = closures(data(&close), county.code, ctx.now);
    let close_head = if closing.is_empty() {
        "目前沒有停班停課的消息".to_string()
    } else {
        format!("{}的公告", county.name)
    };
    let mut sources = Sources::default();
    sources.add(&warn);
    sources.add(&close);
    card(
        ctx,
        format!("{}的颱風豪雨", county.name),
        vec![
            Section::new("警特報", head, warnings),
            Section::new("停班停課", close_head, closing),
        ],
        sources,
        "/warning",
    )
}

fn alert_spots(rows: &[Value], code: &str, now: Time) -> Vec<Spot> {
    let mut list: Vec<(Time, Spot)> = rows
        .iter()
        .filter(|r| text(r, "county_codes").is_some_and(|c| c.split(',').any(|x| x.trim() == code)))
        .filter(|r| {
            matches!(
                text(r, "kind"),
                Some("flood" | "flood_sensor" | "debris_flow" | "reservoir_release")
            )
        })
        .filter(|r| text(r, "msg_type") != Some("Cancel"))
        .filter(|r| time(r, "expires_at").is_none_or(|t| t > now))
        .filter_map(|r| {
            let sent = time(r, "sent_at").unwrap_or(now);
            let name = text(r, "headline")?.to_string();
            let mut lines = vec![];
            if let Some(d) = text(r, "description") {
                lines.push(short(d, 70));
            }
            lines.push(format!("發布時間 {}", clock(sent, now)));
            let point = Point::from_row(r, "lat", "lon");
            let map = point.map(|p| Place::new(&name, None, Some(p)));
            Some((sent, Spot { name, lines, map }))
        })
        .collect();
    list.sort_by_key(|(t, _)| std::cmp::Reverse(*t));
    list.into_iter().take(4).map(|(_, s)| s).collect()
}

fn sensor_spots(rows: &[Value], sites: &[Value]) -> Vec<Spot> {
    let mut wet: Vec<(f64, Spot)> = rows
        .iter()
        .filter_map(|r| {
            let depth = r.get("depth_cm")?.as_f64()?;
            (depth >= 10.0).then_some(())?;
            let code = text(r, "station_code")?;
            let site = sites
                .iter()
                .find(|s| text(s, "station_code") == Some(code))?;
            let name = text(site, "name").unwrap_or("淹水感測器").to_string();
            let map = Place::new(&name, None, Point::from_row(site, "lat", "lon"));
            Some((
                depth,
                Spot {
                    name,
                    lines: vec![format!("淹水 {depth:.0} 公分")],
                    map: Some(map),
                },
            ))
        })
        .collect();
    wet.sort_by(|a, b| b.0.total_cmp(&a.0));
    wet.into_iter().take(3).map(|(_, s)| s).collect()
}

pub async fn flood(ctx: &Ctx<'_>, county: County) -> Card {
    let sensors = format!("/datasets/flood_sensor/latest?county={}", county.code);
    let sensor_sites = format!("/datasets/flood_sensor/sites?county={}", county.code);
    let (alerts, wet, sites) = tokio::join!(
        ctx.dash.rows(ALERT, minutes(5)),
        ctx.dash.all_rows(&sensors, minutes(10)),
        ctx.dash.all_rows(&sensor_sites, minutes(24 * 60)),
    );
    let alert_list = alert_spots(data(&alerts), county.code, ctx.now);
    let wet_list = sensor_spots(data(&wet), data(&sites));
    let mut a = Section::new(
        "淹水和土石流示警",
        if alert_list.is_empty() {
            "目前沒有淹水或土石流的示警".to_string()
        } else {
            format!("目前有 {} 則示警", alert_list.len())
        },
        vec![],
    );
    a.spots = alert_list;
    let mut w = Section::new(
        "淹水感測器",
        if wet_list.is_empty() {
            "目前沒有感測器測到淹水".to_string()
        } else {
            "這些地方測到淹水".to_string()
        },
        vec![],
    );
    w.spots = wet_list;
    let mut sources = Sources::default();
    sources.add(&alerts);
    sources.add(&wet);
    card(
        ctx,
        format!("{}的淹水", county.name),
        vec![a, w],
        sources,
        "/flood",
    )
}

pub fn open_shelters(rows: &[Value], county: &County) -> Vec<Spot> {
    rows.iter()
        .filter(|r| in_county(r, county.code))
        .filter(|r| text(r, "closed_at").is_none())
        .take(5)
        .filter_map(|r| {
            let name = text(r, "name")?.to_string();
            let town = text(r, "town").unwrap_or("");
            let mut lines = vec![];
            if !town.is_empty() {
                lines.push(town.to_string());
            }
            match (
                r.get("refugees").and_then(Value::as_i64),
                r.get("capacity").and_then(Value::as_i64),
            ) {
                (Some(n), Some(c)) => lines.push(format!("現在收容 {n} 人，可收容 {c} 人")),
                (None, Some(c)) => lines.push(format!("可收容 {c} 人")),
                _ => {}
            }
            let query = format!("{}{town}{name}", county.name);
            Some(Spot {
                map: Some(Place::new(&name, Some(&query), None)),
                name,
                lines,
            })
        })
        .collect()
}

pub async fn shelter(ctx: &Ctx<'_>, county: County) -> Card {
    let rows = ctx.dash.rows(SHELTER_REPORT, minutes(5)).await;
    let open = open_shelters(data(&rows), &county);
    let mut s = Section::new(
        "收容所",
        if open.is_empty() {
            "目前沒有開設中的收容所".to_string()
        } else {
            format!("{}目前開設的收容所", county.name)
        },
        vec![],
    );
    s.spots = open;
    let mut sources = Sources::default();
    sources.add(&rows);
    let mut c = card(
        ctx,
        format!("{}的避難處所", county.name),
        vec![s],
        sources,
        "/nearby",
    );
    c.buttons
        .insert(0, ("找離我最近的".into(), "shelter_near".into()));
    c.swipe = true;
    c
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::county;
    use chrono::DateTime;
    use serde_json::json;

    fn t(s: &str) -> Time {
        DateTime::parse_from_rfc3339(s).unwrap()
    }
    const NOW: &str = "2026-12-06T20:40:00+08:00";

    #[test]
    fn quakes_newest_first_within_days() {
        let rows = vec![
            json!({"origin_time":"2026-11-20T10:00:00+08:00","county_intensities":"臺北市 1級","location":"花蓮縣近海","magnitude":4.0}),
            json!({"origin_time":"2026-12-02T12:32:19+08:00","county_intensities":"宜蘭縣 4級、臺北市 2級","location":"宜蘭縣政府南南東方 38.8 公里 (位於臺灣東部海域)","magnitude":4.5}),
            json!({"origin_time":"2026-10-01T10:00:00+08:00","county_intensities":"臺北市 3級"}),
        ];
        let taipei = county::by_code("63000").unwrap();
        let s = felt_quakes(&rows, &taipei, t(NOW), 30);
        assert_eq!(s.len(), 2);
        assert_eq!(s[0].name, "12/2 12:32 臺北市震度 2 級");
        assert_eq!(s[0].lines, vec!["震央在臺灣東部海域，規模 4.5"]);
        assert_eq!(s[1].name, "11/20 10:00 臺北市震度 1 級");
    }

    #[test]
    fn warnings_only_active_ones() {
        let rows = vec![
            json!({"county_code":"10015","phenomena":"豪雨","significance":"特報","ends_at":"2026-12-07T08:00:00+08:00"}),
            json!({"county_code":"10015","phenomena":"陸上強風","significance":"特報","ends_at":"2026-12-06T12:00:00+08:00"}),
            json!({"county_code":"63000","phenomena":"豪雨","significance":"特報","ends_at":"2026-12-07T08:00:00+08:00"}),
        ];
        assert_eq!(
            active_warnings(&rows, "10015", t(NOW)),
            vec!["豪雨特報，到明天 08:00"]
        );
    }

    #[test]
    fn closures_today_and_tomorrow() {
        let rows = vec![
            json!({"county_code":"10015","day":"2026-12-07","status":"明天停止上班、停止上課。"}),
            json!({"county_code":"10015","day":"2026-12-06","status":"今天照常上班、照常上課。"}),
            json!({"county_code":"10015","day":"2026-12-05","status":"舊的"}),
        ];
        assert_eq!(
            closures(&rows, "10015", t(NOW)),
            vec![
                "今天：今天照常上班、照常上課。",
                "明天：明天停止上班、停止上課。"
            ]
        );
    }

    #[test]
    fn flood_alerts_filter_county_and_kind() {
        let rows = vec![
            json!({"county_codes":"10015,10014","kind":"debris_flow","msg_type":"Alert","headline":"土石流紅色警戒","sent_at":"2026-12-06T19:00:00+08:00","expires_at":"2026-12-07T19:00:00+08:00"}),
            json!({"county_codes":"10015","kind":"road_closure","headline":"道路封閉","sent_at":"2026-12-06T19:00:00+08:00"}),
            json!({"county_codes":"10015","kind":"flood","msg_type":"Cancel","headline":"解除","sent_at":"2026-12-06T19:00:00+08:00"}),
            json!({"county_codes":"63000","kind":"flood","headline":"淹水","sent_at":"2026-12-06T19:00:00+08:00","lat":25.0,"lon":121.5}),
        ];
        let s = alert_spots(&rows, "10015", t(NOW));
        assert_eq!(s.len(), 1);
        assert_eq!(s[0].name, "土石流紅色警戒");
        let tp = alert_spots(&rows, "63000", t(NOW));
        assert!(tp[0].map.is_some());
    }

    #[test]
    fn sensors_over_10cm_with_map() {
        let sites = vec![json!({"station_code":"A","name":"中山路口","lat":25.0,"lon":121.5})];
        let rows = vec![
            json!({"station_code":"A","depth_cm":25.0}),
            json!({"station_code":"B","depth_cm":40.0}),
            json!({"station_code":"A","depth_cm":3.0}),
        ];
        let s = sensor_spots(&rows, &sites);
        assert_eq!(s.len(), 1);
        assert_eq!(s[0].lines, vec!["淹水 25 公分"]);
        assert!(s[0].map.as_ref().unwrap().has_target());
    }

    #[test]
    fn open_shelters_have_map_search() {
        let hualien = county::by_code("10015").unwrap();
        let rows = vec![
            json!({"county_code":"10015","town":"秀林鄉","name":"秀林國小","refugees":12,"capacity":200}),
        ];
        let s = open_shelters(&rows, &hualien);
        assert_eq!(s[0].lines, vec!["秀林鄉", "現在收容 12 人，可收容 200 人"]);
        assert_eq!(s[0].map.as_ref().unwrap().addr, "花蓮縣秀林鄉秀林國小");
    }
}
