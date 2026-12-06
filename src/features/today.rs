use serde_json::Value;

use super::{Ctx, Sources, data, minutes};
use crate::county::County;
use crate::messages::{Card, Quick, SITE, county_url};
use crate::report::{self, NO_DATA, Section, Spot, Time, in_county, period_label, text, time};

pub const FORECAST: &str = "/datasets/county_forecast/latest";
pub const AQI: &str = "/datasets/aqi_obs/latest";
pub const AQI_SITES: &str = "/datasets/aqi_obs/sites";
const WATER: &str = "/datasets/water_outage/latest";
const WATER_TAIPEI: &str = "/datasets/water_outage_taipei/latest";
const POWER: &str = "/datasets/power_outage/latest";
pub const QUAKE: &str = "/datasets/earthquake/latest";

fn change_county() -> Vec<(String, String)> {
    vec![("換縣市".into(), "county".into())]
}

pub async fn overview(ctx: &Ctx<'_>, county: County) -> Card {
    let d = ctx.dash;
    let (forecast, aqi, sites, water, water_tp, power, quake) = tokio::join!(
        d.rows(FORECAST, minutes(30)),
        d.rows(AQI, minutes(20)),
        d.rows(AQI_SITES, minutes(24 * 60)),
        d.rows(WATER, minutes(15)),
        d.rows(WATER_TAIPEI, minutes(15)),
        d.rows(POWER, minutes(15)),
        d.rows(QUAKE, minutes(5)),
    );
    let mut water_rows = data(&water).to_vec();
    water_rows.extend_from_slice(data(&water_tp));
    let mut sources = Sources::default();
    for r in [&forecast, &aqi, &water, &water_tp, &power, &quake] {
        sources.add(r);
    }
    Card {
        title: county.name.to_string(),
        now: ctx.now,
        sections: vec![
            report::weather(data(&forecast), county.code, ctx.now),
            report::air(
                data(&aqi),
                &report::site_counties(data(&sites)),
                county.code,
            ),
            report::outage(&water_rows, data(&power), county.code, ctx.now),
            report::earthquake(data(&quake), &county, ctx.now),
        ],
        sources: sources.into_vec(),
        more_url: county_url(&county),
        buttons: change_county(),
        quick: Quick::None,
        swipe: false,
    }
}

fn forecast_periods(rows: &[Value], code: &str, now: Time) -> Vec<(String, Vec<String>)> {
    let mut periods: Vec<(&Value, Time)> = rows
        .iter()
        .filter(|r| in_county(r, code))
        .filter_map(|r| Some((r, time(r, "starts_at")?)))
        .filter(|(r, _)| time(r, "ends_at").is_some_and(|e| e > now))
        .collect();
    periods.sort_by_key(|(_, s)| *s);
    periods
        .into_iter()
        .take(3)
        .map(|(row, start)| {
            let label = period_label(start, now);
            let head = match text(row, "weather") {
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
            if let Some(c) = text(row, "comfort") {
                lines.push(format!("感覺{c}"));
            }
            (head, lines)
        })
        .collect()
}

pub async fn weather(ctx: &Ctx<'_>, county: County) -> Card {
    let rows = ctx.dash.rows(FORECAST, minutes(30)).await;
    let mut periods = forecast_periods(data(&rows), county.code, ctx.now).into_iter();
    let section = match periods.next() {
        Some((head, lines)) => {
            let mut s = Section::new("天氣", head, lines);
            s.spots = periods
                .map(|(name, lines)| Spot {
                    name,
                    lines,
                    map: None,
                })
                .collect();
            s
        }
        None => Section::new("天氣", NO_DATA, vec![]),
    };
    let mut sources = Sources::default();
    sources.add(&rows);
    Card {
        title: format!("{}的天氣", county.name),
        now: ctx.now,
        sections: vec![section],
        sources: sources.into_vec(),
        more_url: format!("{SITE}/weather"),
        buttons: change_county(),
        quick: Quick::None,
        swipe: false,
    }
}

pub async fn outage(ctx: &Ctx<'_>, county: County) -> Card {
    let d = ctx.dash;
    let (water, water_tp, power) = tokio::join!(
        d.rows(WATER, minutes(15)),
        d.rows(WATER_TAIPEI, minutes(15)),
        d.rows(POWER, minutes(15)),
    );
    let mut water_rows = data(&water).to_vec();
    water_rows.extend_from_slice(data(&water_tp));
    let mut sources = Sources::default();
    for r in [&water, &water_tp, &power] {
        sources.add(r);
    }
    Card {
        title: format!("{}的停水停電", county.name),
        now: ctx.now,
        sections: vec![report::outage(
            &water_rows,
            data(&power),
            county.code,
            ctx.now,
        )],
        sources: sources.into_vec(),
        more_url: format!("{SITE}/outage"),
        buttons: change_county(),
        quick: Quick::None,
        swipe: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::DateTime;
    use serde_json::json;

    #[test]
    fn forecast_lists_next_three_periods() {
        let now = DateTime::parse_from_rfc3339("2026-12-06T20:40:00+08:00").unwrap();
        let row = |s: &str, e: &str, w: &str| json!({"county_code":"63000","starts_at":s,"ends_at":e,"weather":w,"min_temp_c":16,"max_temp_c":19,"rain_chance_pct":20,"comfort":"稍有寒意"});
        let rows = vec![
            row(
                "2026-12-07T06:00:00+08:00",
                "2026-12-07T18:00:00+08:00",
                "晴",
            ),
            row(
                "2026-12-06T18:00:00+08:00",
                "2026-12-07T06:00:00+08:00",
                "多雲",
            ),
            row(
                "2026-12-07T18:00:00+08:00",
                "2026-12-08T06:00:00+08:00",
                "陰",
            ),
            row(
                "2026-12-06T06:00:00+08:00",
                "2026-12-06T18:00:00+08:00",
                "雨",
            ),
        ];
        let p = forecast_periods(&rows, "63000", now);
        let heads: Vec<&str> = p.iter().map(|(h, _)| h.as_str()).collect();
        assert_eq!(
            heads,
            vec![
                "今晚到明天早上 多雲",
                "明天白天 晴",
                "明天晚上到隔天早上 陰"
            ]
        );
        assert_eq!(
            p[0].1,
            vec!["氣溫 16 到 19 度", "降雨機率 20%", "感覺稍有寒意"]
        );
    }
}
