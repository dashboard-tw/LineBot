use std::collections::HashMap;

use chrono::{DateTime, Duration, FixedOffset, Timelike};
use serde_json::Value;

use crate::county::County;

pub type Time = DateTime<FixedOffset>;

#[derive(Clone, Debug, PartialEq)]
pub struct Section {
    pub title: &'static str,
    pub headline: String,
    pub lines: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct Report {
    pub county: County,
    pub now: Time,
    pub sections: Vec<Section>,
    pub sources: Vec<String>,
}

const NO_DATA: &str = "目前沒有資料";

fn text<'a>(row: &'a Value, key: &str) -> Option<&'a str> {
    row.get(key)?.as_str().filter(|s| !s.trim().is_empty())
}

fn time(row: &Value, key: &str) -> Option<Time> {
    DateTime::parse_from_rfc3339(text(row, key)?).ok()
}

fn in_county(row: &Value, code: &str) -> bool {
    text(row, "county_code") == Some(code)
}

pub fn clock(t: Time, now: Time) -> String {
    let t = t.with_timezone(now.offset());
    let days = (t.date_naive() - now.date_naive()).num_days();
    let hm = t.format("%H:%M");
    match days {
        0 => format!("今天 {hm}"),
        1 => format!("明天 {hm}"),
        -1 => format!("昨天 {hm}"),
        _ => format!("{} {hm}", t.format("%-m/%-d")),
    }
}

fn period_label(start: Time, now: Time) -> String {
    let start = start.with_timezone(now.offset());
    let day = match (start.date_naive() - now.date_naive()).num_days() {
        d if d <= 0 => "今天",
        1 => "明天",
        _ => return clock(start, now) + " 起",
    };
    match start.hour() {
        6 if start <= now => "今天白天".to_string(),
        6 => format!("{day}白天"),
        18 if start <= now => "今晚到明天早上".to_string(),
        18 => format!("{day}晚上到隔天早上"),
        0..=5 => "今天清晨".to_string(),
        _ => clock(start, now) + " 起",
    }
}

pub fn weather(rows: &[Value], code: &str, now: Time) -> Section {
    let mut periods: Vec<(&Value, Time)> = rows
        .iter()
        .filter(|r| in_county(r, code))
        .filter_map(|r| Some((r, time(r, "starts_at")?)))
        .filter(|(r, _)| time(r, "ends_at").is_some_and(|end| end > now))
        .collect();
    periods.sort_by_key(|(_, start)| *start);
    let Some((row, start)) = periods.first() else {
        return Section {
            title: "天氣",
            headline: NO_DATA.into(),
            lines: vec![],
        };
    };
    let label = period_label(*start, now);
    let headline = match text(row, "weather") {
        Some(w) => format!("{label} {w}"),
        None => label,
    };
    let mut lines = vec![];
    let low = row.get("min_temp_c").and_then(Value::as_i64);
    let high = row.get("max_temp_c").and_then(Value::as_i64);
    match (low, high) {
        (Some(l), Some(h)) if l != h => lines.push(format!("氣溫 {l} 到 {h} 度")),
        (Some(t), _) | (_, Some(t)) => lines.push(format!("氣溫 {t} 度")),
        _ => {}
    }
    if let Some(p) = row.get("rain_chance_pct").and_then(Value::as_i64) {
        lines.push(format!("降雨機率 {p}%"));
    }
    Section {
        title: "天氣",
        headline,
        lines,
    }
}

pub fn air(rows: &[Value], site_county: &HashMap<i64, String>, code: &str) -> Section {
    let statuses: Vec<&str> = rows
        .iter()
        .filter(|r| {
            r.get("site_id")
                .and_then(Value::as_i64)
                .and_then(|id| site_county.get(&id))
                .is_some_and(|c| c == code)
        })
        .filter(|r| r.get("aqi").is_some_and(|v| !v.is_null()))
        .filter_map(|r| text(r, "status"))
        .collect();
    let mut counts: Vec<(&str, usize)> = vec![];
    for s in &statuses {
        match counts.iter_mut().find(|(name, _)| name == s) {
            Some((_, n)) => *n += 1,
            None => counts.push((s, 1)),
        }
    }
    let Some(&(top, n)) = counts.iter().max_by_key(|(_, n)| *n) else {
        return Section {
            title: "空氣品質",
            headline: NO_DATA.into(),
            lines: vec![],
        };
    };
    let total = statuses.len();
    let line = if n == total {
        format!("{total} 個測站都是{top}")
    } else {
        format!("{total} 個測站中有 {n} 個是{top}")
    };
    Section {
        title: "空氣品質",
        headline: top.to_string(),
        lines: vec![line],
    }
}

fn district_list(raw: &str, limit: usize) -> String {
    let mut seen: Vec<&str> = vec![];
    for d in raw.split([',', '，', '、']).map(str::trim) {
        if !d.is_empty() && !seen.contains(&d) {
            seen.push(d);
        }
    }
    let mut out = seen
        .iter()
        .take(limit)
        .copied()
        .collect::<Vec<_>>()
        .join("、");
    if seen.len() > limit {
        out.push('等');
    }
    out
}

fn water_line(row: &Value, now: Time) -> String {
    let place = text(row, "district")
        .map(|d| district_list(d, 3))
        .or_else(|| text(row, "area").map(|a| a.chars().take(20).collect()))
        .unwrap_or_else(|| "部分地區".into());
    let start = time(row, "starts_at");
    let end = time(row, "ends_at");
    let mut parts = vec![place];
    if let (Some(from), Some(to)) = (text(row, "daily_from"), text(row, "daily_to")) {
        if let (Some(s), Some(e)) = (start, end) {
            parts.push(format!(
                "{} 到 {}",
                s.with_timezone(now.offset()).format("%-m/%-d"),
                e.with_timezone(now.offset()).format("%-m/%-d")
            ));
        }
        parts.push(format!("每天 {from} 到 {to} 停水"));
    } else {
        match start {
            Some(s) if s > now => parts.push(format!("{} 開始停水", clock(s, now))),
            _ => parts.push("停水中".into()),
        }
        if let Some(e) = end {
            parts.push(format!("預計{} 恢復", clock(e, now)));
        }
    }
    parts.join("，")
}

pub fn outage(water: &[Value], power: &[Value], code: &str, now: Time) -> Section {
    let mut cases: Vec<&Value> = water
        .iter()
        .filter(|r| in_county(r, code))
        .filter(|r| time(r, "ends_at").is_some_and(|end| end > now))
        .collect();
    cases.sort_by_key(|r| time(r, "starts_at"));

    let fresh_power: Vec<&Value> = power
        .iter()
        .filter(|r| in_county(r, code))
        .filter(|r| time(r, "observed_at").is_some_and(|t| now - t < Duration::hours(3)))
        .collect();

    let headline = match (cases.len(), fresh_power.is_empty()) {
        (0, true) => "目前沒有停水停電".to_string(),
        (0, false) => "目前有停電".to_string(),
        (n, true) => format!("有 {n} 件停水"),
        (n, false) => format!("有 {n} 件停水，也有停電"),
    };
    let mut lines: Vec<String> = cases.iter().take(3).map(|r| water_line(r, now)).collect();
    if cases.len() > 3 {
        lines.push(format!("還有 {} 件，請看網站", cases.len() - 3));
    }
    if !fresh_power.is_empty() {
        let districts = fresh_power
            .iter()
            .filter_map(|r| text(r, "district"))
            .collect::<Vec<_>>()
            .join("、");
        let households: i64 = fresh_power
            .iter()
            .filter_map(|r| r.get("households").and_then(Value::as_i64))
            .sum();
        let place = if districts.is_empty() {
            "部分地區".to_string()
        } else {
            district_list(&districts, 3)
        };
        if households > 0 {
            lines.push(format!("{place}停電，共 {households} 戶"));
        } else {
            lines.push(format!("{place}停電"));
        }
    }
    Section {
        title: "停水停電",
        headline,
        lines,
    }
}

fn intensity_in(list: &str, county: &str) -> Option<String> {
    list.split(['、', ','])
        .map(str::trim)
        .find_map(|item| item.strip_prefix(county))
        .map(|level| {
            let level = level.trim();
            let (num, unit) = level.split_at(level.char_indices().nth(1).map_or(0, |(i, _)| i));
            format!("震度 {num} {unit}")
        })
}

pub fn earthquake(rows: &[Value], county: &County, now: Time) -> Section {
    let felt = rows
        .iter()
        .filter_map(|r| {
            let at = time(r, "origin_time")?;
            let level = intensity_in(text(r, "county_intensities")?, county.name)?;
            Some((r, at, level))
        })
        .filter(|(_, at, _)| now - *at < Duration::days(7))
        .max_by_key(|(_, at, _)| *at);
    let Some((row, at, level)) = felt else {
        return Section {
            title: "地震",
            headline: "最近 7 天沒有明顯的有感地震".into(),
            lines: vec![],
        };
    };
    let mut lines = vec![];
    if let Some(loc) = text(row, "location") {
        let place = loc
            .split_once('(')
            .and_then(|(_, rest)| rest.split(')').next())
            .map(|p| p.trim().trim_start_matches("位於").to_string())
            .unwrap_or_else(|| loc.to_string());
        match row.get("magnitude").and_then(Value::as_f64) {
            Some(m) => lines.push(format!("震央在{place}，規模 {m:.1}")),
            None => lines.push(format!("震央在{place}")),
        }
    }
    Section {
        title: "地震",
        headline: format!("{} {}{level}", clock(at, now), county.name),
        lines,
    }
}

pub fn site_counties(rows: &[Value]) -> HashMap<i64, String> {
    rows.iter()
        .filter_map(|r| {
            Some((
                r.get("site_id")?.as_i64()?,
                text(r, "county_code")?.to_string(),
            ))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::county;
    use serde_json::json;

    fn t(s: &str) -> Time {
        DateTime::parse_from_rfc3339(s).unwrap()
    }

    const NOW: &str = "2026-12-06T20:40:00+08:00";

    #[test]
    fn clock_uses_today_and_tomorrow() {
        let now = t(NOW);
        assert_eq!(clock(t("2026-12-06T22:00:00+08:00"), now), "今天 22:00");
        assert_eq!(clock(t("2026-12-07T06:00:00+08:00"), now), "明天 06:00");
        assert_eq!(clock(t("2026-12-09T06:00:00+08:00"), now), "12/9 06:00");
    }

    #[test]
    fn weather_picks_current_period() {
        let rows = vec![
            json!({"county_code":"63000","starts_at":"2026-12-06T18:00:00+08:00","ends_at":"2026-12-07T06:00:00+08:00","weather":"多雲","min_temp_c":16,"max_temp_c":19,"rain_chance_pct":20}),
            json!({"county_code":"63000","starts_at":"2026-12-07T06:00:00+08:00","ends_at":"2026-12-07T18:00:00+08:00","weather":"晴","min_temp_c":17,"max_temp_c":24,"rain_chance_pct":10}),
            json!({"county_code":"64000","starts_at":"2026-12-06T18:00:00+08:00","ends_at":"2026-12-07T06:00:00+08:00","weather":"晴","min_temp_c":20,"max_temp_c":25,"rain_chance_pct":0}),
        ];
        let s = weather(&rows, "63000", t(NOW));
        assert_eq!(s.headline, "今晚到明天早上 多雲");
        assert_eq!(s.lines, vec!["氣溫 16 到 19 度", "降雨機率 20%"]);
        assert_eq!(weather(&rows, "10002", t(NOW)).headline, NO_DATA);
    }

    #[test]
    fn air_uses_most_common_status() {
        let sites = site_counties(&[
            json!({"site_id":1,"county_code":"63000"}),
            json!({"site_id":2,"county_code":"63000"}),
            json!({"site_id":3,"county_code":"63000"}),
            json!({"site_id":4,"county_code":"64000"}),
        ]);
        let rows = vec![
            json!({"site_id":1,"aqi":40,"status":"良好"}),
            json!({"site_id":2,"aqi":60,"status":"普通"}),
            json!({"site_id":3,"aqi":65,"status":"普通"}),
            json!({"site_id":4,"aqi":120,"status":"對敏感族群不健康"}),
        ];
        let s = air(&rows, &sites, "63000");
        assert_eq!(s.headline, "普通");
        assert_eq!(s.lines, vec!["3 個測站中有 2 個是普通"]);
        assert_eq!(air(&rows, &sites, "10002").headline, NO_DATA);
    }

    #[test]
    fn outage_lists_active_water_cases_only() {
        let now = t(NOW);
        let water = vec![
            json!({"county_code":"64000","district":"三民區,鳳山區,前金區,鹽埕區","starts_at":"2026-12-06T05:00:00+08:00","ends_at":"2026-12-06T22:00:00+08:00"}),
            json!({"county_code":"64000","district":"左營區","starts_at":"2026-12-01T05:00:00+08:00","ends_at":"2026-12-01T22:00:00+08:00"}),
        ];
        let s = outage(&water, &[], "64000", now);
        assert_eq!(s.headline, "有 1 件停水");
        assert_eq!(
            s.lines,
            vec!["三民區、鳳山區、前金區等，停水中，預計今天 22:00 恢復"]
        );
        assert_eq!(
            outage(&water, &[], "63000", now).headline,
            "目前沒有停水停電"
        );
    }

    #[test]
    fn outage_ignores_old_power_reports() {
        let now = t(NOW);
        let power = vec![
            json!({"county_code":"10015","district":"秀林鄉","households":120,"observed_at":"2026-12-06T20:00:00+08:00"}),
            json!({"county_code":"10014","district":"成功鎮","households":50,"observed_at":"2026-11-20T20:00:00+08:00"}),
        ];
        let s = outage(&[], &power, "10015", now);
        assert_eq!(s.headline, "目前有停電");
        assert_eq!(s.lines, vec!["秀林鄉停電，共 120 戶"]);
        assert_eq!(
            outage(&[], &power, "10014", now).headline,
            "目前沒有停水停電"
        );
    }

    #[test]
    fn earthquake_shows_recent_felt_quake() {
        let now = t(NOW);
        let rows = vec![json!({
            "origin_time":"2026-12-02T12:32:19+08:00",
            "magnitude":4.5,
            "location":"宜蘭縣政府南南東方 38.8 公里 (位於臺灣東部海域)",
            "county_intensities":"宜蘭縣 4級、花蓮縣 3級、臺北市 2級、新北市 2級"
        })];
        let taipei = county::by_code("63000").unwrap();
        let s = earthquake(&rows, &taipei, now);
        assert_eq!(s.headline, "12/2 12:32 臺北市震度 2 級");
        assert_eq!(s.lines, vec!["震央在臺灣東部海域，規模 4.5"]);

        let tainan = county::by_code("67000").unwrap();
        assert_eq!(
            earthquake(&rows, &tainan, now).headline,
            "最近 7 天沒有明顯的有感地震"
        );
        let later = t("2026-12-10T12:00:00+08:00");
        assert_eq!(
            earthquake(&rows, &taipei, later).headline,
            "最近 7 天沒有明顯的有感地震"
        );
    }

    #[test]
    fn intensity_handles_weak_and_strong() {
        assert_eq!(
            intensity_in("花蓮縣 5弱、臺東縣 4級", "花蓮縣").as_deref(),
            Some("震度 5 弱")
        );
        assert_eq!(intensity_in("花蓮縣 5弱", "臺東縣"), None);
    }
}
