use chrono::NaiveDate;
use serde_json::Value;

use super::{Ctx, Sources, data, minutes};
use crate::county::{self, County};
use crate::geo::{Point, distance_text, nearest};
use crate::maplink::Place;
use crate::messages::{Card, Quick, SITE};
use crate::report::{NO_DATA, Section, Spot, Time, period_label, text, time};

const TOWN_SITES: &str = "/datasets/town_forecast/sites";
const FAR_METERS: f64 = 30_000.0;

#[derive(Clone, Debug, PartialEq)]
pub struct Town {
    pub geocode: String,
    pub name: String,
    pub county: County,
}

pub fn nearest_town(sites: &[Value], at: &Point) -> Option<Town> {
    let (row, meters) = nearest(sites, at, "lat", "lon", 1).into_iter().next()?;
    (meters < FAR_METERS).then_some(())?;
    Some(Town {
        geocode: text(row, "geocode")?.to_string(),
        name: text(row, "name")?.to_string(),
        county: county::by_code(text(row, "county_code")?)?,
    })
}

async fn town_at(ctx: &Ctx<'_>, at: &Point) -> Option<Town> {
    let sites = ctx.dash.all_rows(TOWN_SITES, minutes(24 * 60)).await;
    nearest_town(data(&sites), at)
}

pub async fn place_name(ctx: &Ctx<'_>, at: &Point) -> Option<String> {
    let town = town_at(ctx, at).await?;
    Some(format!("{}{}", town.county.name, town.name))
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
        buttons: vec![],
        quick: Quick::Place,
        swipe: false,
    }
}

fn swipe(mut c: Card) -> Card {
    c.swipe = true;
    c
}

fn outside(ctx: &Ctx<'_>, title: &str, page: &str) -> Card {
    card(
        ctx,
        title.to_string(),
        vec![Section::new(
            "位置",
            "這個位置附近沒有資料",
            vec!["請在臺灣的位置再傳一次。".into()],
        )],
        Sources::default(),
        page,
    )
}

fn registry(dataset: &str, county: &County) -> String {
    format!("/datasets/{dataset}/latest?county={}", county.code)
}

fn same_town(addr: &str, town: &str) -> bool {
    addr.replace('台', "臺").contains(&town.replace('台', "臺"))
}

pub fn aed_spots(rows: &[Value], at: &Point, n: usize) -> Vec<Spot> {
    nearest(rows, at, "lat", "lng", n)
        .into_iter()
        .map(|(r, meters)| {
            let name = text(r, "place").unwrap_or("AED").to_string();
            let addr = text(r, "address");
            let mut lines = vec![distance_text(meters)];
            if let Some(spot) = text(r, "spot") {
                lines.push(format!("放在{spot}"));
            }
            lines.extend(addr.map(str::to_string));
            Spot {
                map: Some(Place::new(&name, addr, Point::from_row(r, "lat", "lng"))),
                name,
                lines,
            }
        })
        .collect()
}

pub fn shelter_spots(rows: &[Value], at: &Point, n: usize) -> Vec<Spot> {
    nearest(rows, at, "lat", "lon", n)
        .into_iter()
        .map(|(r, meters)| {
            let name = text(r, "name").unwrap_or("避難處所").to_string();
            let addr = text(r, "address");
            let mut lines = vec![distance_text(meters)];
            if r.get("is_open").and_then(Value::as_bool) == Some(true) {
                lines.push("目前開設中".into());
            }
            if let Some(kinds) = text(r, "disaster_types") {
                lines.push(format!("適用{}", kinds.replace(',', "、")));
            }
            lines.extend(addr.map(str::to_string));
            Spot {
                map: Some(Place::new(&name, addr, Point::from_row(r, "lat", "lon"))),
                name,
                lines,
            }
        })
        .collect()
}

fn hospital_rank(level: &str) -> Option<u8> {
    match level {
        "medical_center" => Some(0),
        "regional" => Some(1),
        "district" => Some(2),
        _ => None,
    }
}

fn facility_spot(r: &Value) -> Option<Spot> {
    let name = text(r, "name")?.to_string();
    let addr = text(r, "address");
    let mut lines = vec![];
    if let Some(phone) = text(r, "phone") {
        lines.push(format!("電話 {phone}"));
    }
    lines.extend(addr.map(str::to_string));
    Some(Spot {
        map: Some(Place::new(&name, addr, None)),
        name,
        lines,
    })
}

fn still_open(row: &Value, today: NaiveDate) -> bool {
    match text(row, "contract_end") {
        None => true,
        Some(end) => NaiveDate::parse_from_str(end, "%Y-%m-%d").map_or(true, |d| d >= today),
    }
}

pub fn medical_sections(rows: &[Value], town: &Town, today: NaiveDate) -> (Section, Section) {
    let open: Vec<&Value> = rows.iter().filter(|r| still_open(r, today)).collect();
    let in_town = |r: &&Value| text(r, "address").is_some_and(|a| same_town(a, &town.name));

    let pharmacies: Vec<Spot> = open
        .iter()
        .copied()
        .filter(|r| text(r, "level") == Some("pharmacy"))
        .filter(in_town)
        .take(3)
        .filter_map(facility_spot)
        .collect();
    let mut p = Section::new(
        "藥局",
        if pharmacies.is_empty() {
            format!("{}沒有找到健保藥局", town.name)
        } else {
            format!("{}的健保藥局", town.name)
        },
        vec![],
    );
    p.spots = pharmacies;

    let mut hospitals: Vec<(u8, &Value)> = open
        .iter()
        .copied()
        .filter(in_town)
        .filter_map(|r| Some((hospital_rank(text(r, "level")?)?, r)))
        .collect();
    let mut head = format!("{}的醫院", town.name);
    if hospitals.is_empty() {
        hospitals = open
            .iter()
            .copied()
            .filter_map(|r| Some((hospital_rank(text(r, "level")?)?, r)))
            .filter(|(rank, _)| *rank < 2)
            .collect();
        head = format!("{}的大醫院", town.county.name);
    }
    hospitals.sort_by_key(|(rank, _)| *rank);
    let spots: Vec<Spot> = hospitals
        .into_iter()
        .take(3)
        .filter_map(|(_, r)| facility_spot(r))
        .collect();
    let mut h = Section::new(
        "醫院",
        if spots.is_empty() {
            NO_DATA.to_string()
        } else {
            head
        },
        vec![],
    );
    h.spots = spots;
    (p, h)
}

pub fn town_weather(rows: &[Value], town: &Town, now: Time) -> Section {
    let mut periods: Vec<(&Value, Time)> = rows
        .iter()
        .filter(|r| text(r, "geocode") == Some(town.geocode.as_str()))
        .filter_map(|r| Some((r, time(r, "starts_at")?)))
        .filter(|(r, _)| time(r, "ends_at").is_some_and(|e| e > now))
        .collect();
    periods.sort_by_key(|(_, s)| *s);
    let Some((first, _)) = periods.first() else {
        return Section::new("天氣", NO_DATA, vec![]);
    };
    let mut head = match first.get("temp_c").and_then(Value::as_i64) {
        Some(t) => format!("現在 {t} 度"),
        None => "現在".to_string(),
    };
    if let Some(w) = text(first, "weather") {
        head = format!("{head}，{w}");
    }
    let mut lines = vec![];
    if let Some(p) = first.get("rain_chance_pct").and_then(Value::as_i64) {
        lines.push(format!("降雨機率 {p}%"));
    }
    if let Some((later, start)) = periods.iter().find(|(_, s)| (*s - now).num_hours() >= 6) {
        let mut line = period_label(*start, now);
        if let Some(t) = later.get("temp_c").and_then(Value::as_i64) {
            line.push_str(&format!(" {t} 度"));
        }
        if let Some(w) = text(later, "weather") {
            line.push_str(&format!("，{w}"));
        }
        lines.push(line);
    }
    Section::new("天氣", head, lines)
}

pub async fn nearby(ctx: &Ctx<'_>, at: Point) -> Card {
    let Some(town) = town_at(ctx, &at).await else {
        return outside(ctx, "我家附近", "/nearby");
    };
    let forecast = format!("/datasets/town_forecast/latest?site={}", town.geocode);
    let aed_path = registry("aed", &town.county);
    let shelter_path = registry("shelter", &town.county);
    let (weather, aeds, shelters) = tokio::join!(
        ctx.dash.rows(&forecast, minutes(30)),
        ctx.dash.all_rows(&aed_path, minutes(7 * 24 * 60)),
        ctx.dash.all_rows(&shelter_path, minutes(24 * 60)),
    );
    let mut a = Section::new("AED", "離你最近的 AED", vec![]);
    a.spots = aed_spots(data(&aeds), &at, 1);
    if a.spots.is_empty() {
        a.headline = NO_DATA.into();
    }
    let mut s = Section::new("避難處所", "離你最近的避難處所", vec![]);
    s.spots = shelter_spots(data(&shelters), &at, 1);
    if s.spots.is_empty() {
        s.headline = NO_DATA.into();
    }
    let mut sources = Sources::default();
    for r in [&weather, &aeds, &shelters] {
        sources.add(r);
    }
    card(
        ctx,
        format!("{}{}", town.county.name, town.name),
        vec![town_weather(data(&weather), &town, ctx.now), a, s],
        sources,
        "/nearby",
    )
}

pub async fn aed(ctx: &Ctx<'_>, at: Point) -> Card {
    let Some(town) = town_at(ctx, &at).await else {
        return outside(ctx, "附近的 AED", "/nearby");
    };
    let rows = ctx
        .dash
        .all_rows(&registry("aed", &town.county), minutes(7 * 24 * 60))
        .await;
    let spots = aed_spots(data(&rows), &at, 3);
    let mut s = Section::new(
        "AED",
        if spots.is_empty() {
            NO_DATA
        } else {
            "離你最近的 AED"
        },
        vec![],
    );
    s.spots = spots;
    let mut sources = Sources::default();
    sources.add(&rows);
    swipe(card(ctx, "附近的 AED".into(), vec![s], sources, "/nearby"))
}

pub async fn medical(ctx: &Ctx<'_>, at: Point) -> Card {
    let Some(town) = town_at(ctx, &at).await else {
        return outside(ctx, "附近的藥局和醫院", "/facility");
    };
    let rows = ctx
        .dash
        .all_rows(
            &registry("medical_facility", &town.county),
            minutes(7 * 24 * 60),
        )
        .await;
    let (p, h) = medical_sections(data(&rows), &town, ctx.now.date_naive());
    let mut sources = Sources::default();
    sources.add(&rows);
    swipe(card(
        ctx,
        format!("{}{}的藥局和醫院", town.county.name, town.name),
        vec![p, h],
        sources,
        "/facility",
    ))
}

pub async fn shelter(ctx: &Ctx<'_>, at: Point) -> Card {
    let Some(town) = town_at(ctx, &at).await else {
        return outside(ctx, "附近的避難處所", "/nearby");
    };
    let rows = ctx
        .dash
        .all_rows(&registry("shelter", &town.county), minutes(24 * 60))
        .await;
    let spots = shelter_spots(data(&rows), &at, 3);
    let mut s = Section::new(
        "避難處所",
        if spots.is_empty() {
            NO_DATA
        } else {
            "離你最近的避難處所"
        },
        vec![],
    );
    s.spots = spots;
    let mut sources = Sources::default();
    sources.add(&rows);
    swipe(card(
        ctx,
        "附近的避難處所".into(),
        vec![s],
        sources,
        "/nearby",
    ))
}

fn warning_rank(w: &str) -> u8 {
    match w {
        "高危險" => 4,
        "危險" => 3,
        "警戒" => 2,
        "注意" => 1,
        _ => 0,
    }
}

pub fn health_section(rows: &[Value], town: &Town, now: Time) -> Section {
    let until = now + chrono::Duration::hours(48);
    let upcoming: Vec<(&Value, Time)> = rows
        .iter()
        .filter(|r| text(r, "geocode") == Some(town.geocode.as_str()))
        .filter(|r| time(r, "ends_at").is_some_and(|e| e > now))
        .filter_map(|r| Some((r, time(r, "starts_at")?)))
        .filter(|(_, s)| *s < until)
        .collect();
    let worst = |kind: &str| {
        upcoming
            .iter()
            .filter(|(r, _)| text(r, "kind") == Some(kind))
            .filter_map(|(r, s)| {
                let w = text(r, "warning")?;
                (warning_rank(w) > 0).then_some((*r, *s, w))
            })
            .max_by(|a, b| {
                warning_rank(a.2)
                    .cmp(&warning_rank(b.2))
                    .then(b.1.cmp(&a.1))
            })
    };
    let mut lines = vec![];
    for (kind, name) in [("cold", "低溫"), ("heat", "高溫")] {
        if let Some((_, start, w)) = worst(kind) {
            lines.push(format!("{}{name}：{w}", period_label(start, now)));
        }
    }
    if let Some((r, start, _)) = worst("temp_diff") {
        let mut line = format!("{}早晚溫差大", period_label(start, now));
        if let (Some(hi), Some(lo)) = (
            r.get("max_temp_c").and_then(Value::as_f64),
            r.get("min_temp_c").and_then(Value::as_f64),
        ) {
            line.push_str(&format!("：最高 {hi:.0} 度，最低 {lo:.0} 度"));
        }
        lines.push(line);
    }
    if upcoming.is_empty() {
        return Section::new("冷熱提醒", NO_DATA, vec![]);
    }
    if lines.is_empty() {
        return Section::new("冷熱提醒", "接下來兩天沒有冷熱提醒", vec![]);
    }
    Section::new("冷熱提醒", "接下來兩天有提醒", lines)
}

pub async fn health(ctx: &Ctx<'_>, at: Point) -> Card {
    let Some(town) = town_at(ctx, &at).await else {
        return outside(ctx, "冷熱提醒", "/");
    };
    let rows = ctx
        .dash
        .all_rows(
            &format!("/datasets/health_weather/latest?site={}", town.geocode),
            minutes(60),
        )
        .await;
    let mut sources = Sources::default();
    sources.add(&rows);
    card(
        ctx,
        format!("{}{}的冷熱提醒", town.county.name, town.name),
        vec![health_section(data(&rows), &town, ctx.now)],
        sources,
        &format!("/county/{}", town.county.code),
    )
}

fn ltc_kind(abc: Option<&str>) -> Option<&'static str> {
    match abc? {
        "A" => Some("社區整合型服務中心"),
        "B" => Some("複合型服務中心"),
        "C" => Some("巷弄長照站"),
        _ => None,
    }
}

pub fn ltc_spots(rows: &[Value], at: &Point, n: usize) -> Vec<Spot> {
    nearest(rows, at, "lat", "lon", n)
        .into_iter()
        .map(|(r, meters)| {
            let name = text(r, "name").unwrap_or("長照據點").to_string();
            let addr = text(r, "address");
            let mut lines = vec![distance_text(meters)];
            lines.extend(ltc_kind(text(r, "abc")).map(str::to_string));
            lines.extend(addr.map(str::to_string));
            Spot {
                map: Some(Place::new(&name, addr, Point::from_row(r, "lat", "lon"))),
                name,
                lines,
            }
        })
        .collect()
}

pub async fn ltc(ctx: &Ctx<'_>, at: Point) -> Card {
    let Some(town) = town_at(ctx, &at).await else {
        return outside(ctx, "附近的長照據點", "/facility");
    };
    let rows = ctx
        .dash
        .all_rows(
            &registry("ltc_facility", &town.county),
            minutes(7 * 24 * 60),
        )
        .await;
    let spots = ltc_spots(data(&rows), &at, 3);
    let mut s = Section::new(
        "長照據點",
        if spots.is_empty() {
            NO_DATA
        } else {
            "離你最近的長照據點"
        },
        vec![],
    );
    s.spots = spots;
    let mut sources = Sources::default();
    sources.add(&rows);
    swipe(card(
        ctx,
        "附近的長照據點".into(),
        vec![s],
        sources,
        "/facility",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::DateTime;
    use serde_json::json;

    fn taipei_station() -> Point {
        Point::new(25.0478, 121.517).unwrap()
    }

    fn zhongzheng() -> Town {
        Town {
            geocode: "63000050".into(),
            name: "中正區".into(),
            county: county::by_code("63000").unwrap(),
        }
    }

    #[test]
    fn finds_town_and_rejects_far_points() {
        let sites = vec![
            json!({"geocode":"63000050","county_code":"63000","name":"中正區","lat":25.032,"lon":121.519}),
            json!({"geocode":"64000010","county_code":"64000","name":"新興區","lat":22.63,"lon":120.31}),
        ];
        assert_eq!(nearest_town(&sites, &taipei_station()), Some(zhongzheng()));
        let tokyo = Point::new(35.68, 139.76).unwrap();
        assert_eq!(nearest_town(&sites, &tokyo), None);
    }

    #[test]
    fn aed_nearest_first_with_map() {
        let rows = vec![
            json!({"place":"遠的","lat":25.10,"lng":121.60,"address":"甲"}),
            json!({"place":"臺北車站","spot":"一樓服務台旁","lat":25.0479,"lng":121.5171,"address":"臺北市中正區北平西路3號"}),
        ];
        let s = aed_spots(&rows, &taipei_station(), 3);
        assert_eq!(s[0].name, "臺北車站");
        assert!(s[0].lines[0].ends_with("公尺"), "{}", s[0].lines[0]);
        assert_eq!(s[0].lines[1], "放在一樓服務台旁");
        assert!(s[0].map.as_ref().unwrap().has_target());
    }

    fn today() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, 6).unwrap()
    }

    #[test]
    fn medical_uses_town_and_skips_closed() {
        let rows = vec![
            json!({"name":"關了的藥局","level":"pharmacy","address":"台北市中正區甲路1號","contract_end":"2025-01-01"}),
            json!({"name":"好藥局","level":"pharmacy","address":"台北市中正區乙路2號","phone":"02-1234-5678","contract_end":"2028-02-29"}),
            json!({"name":"別區藥局","level":"pharmacy","address":"臺北市大安區丙路3號"}),
            json!({"name":"臺大醫院","level":"medical_center","address":"臺北市中正區中山南路7號"}),
            json!({"name":"診所","level":"clinic","address":"臺北市中正區丁路4號"}),
        ];
        let (p, h) = medical_sections(&rows, &zhongzheng(), today());
        let names: Vec<&str> = p.spots.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, vec!["好藥局"]);
        assert_eq!(p.spots[0].lines[0], "電話 02-1234-5678");
        assert_eq!(h.headline, "中正區的醫院");
        assert_eq!(h.spots[0].name, "臺大醫院");
    }

    #[test]
    fn medical_falls_back_to_big_county_hospitals() {
        let rows = vec![
            json!({"name":"區域醫院","level":"regional","address":"臺北市大安區甲路1號"}),
            json!({"name":"地區醫院","level":"district","address":"臺北市大安區乙路2號"}),
        ];
        let (_, h) = medical_sections(&rows, &zhongzheng(), today());
        assert_eq!(h.headline, "臺北市的大醫院");
        assert_eq!(h.spots.len(), 1);
    }

    #[test]
    fn town_weather_now_and_later() {
        let now = DateTime::parse_from_rfc3339("2026-12-06T20:40:00+08:00").unwrap();
        let row = |s: &str, e: &str, t: i64, w: &str| json!({"geocode":"63000050","starts_at":s,"ends_at":e,"temp_c":t,"weather":w,"rain_chance_pct":10});
        let rows = vec![
            row(
                "2026-12-06T18:00:00+08:00",
                "2026-12-06T21:00:00+08:00",
                18,
                "多雲",
            ),
            row(
                "2026-12-06T21:00:00+08:00",
                "2026-12-07T00:00:00+08:00",
                17,
                "多雲",
            ),
            row(
                "2026-12-07T06:00:00+08:00",
                "2026-12-07T09:00:00+08:00",
                15,
                "晴",
            ),
        ];
        let s = town_weather(&rows, &zhongzheng(), now);
        assert_eq!(s.headline, "現在 18 度，多雲");
        assert_eq!(s.lines[0], "降雨機率 10%");
        assert!(s.lines[1].ends_with("15 度，晴"), "{}", s.lines[1]);
    }

    #[test]
    fn shelter_shows_open_and_types() {
        let rows = vec![
            json!({"name":"中正國小","is_open":true,"disaster_types":"水災,震災","address":"臺北市中正區","lat":25.04,"lon":121.52}),
        ];
        let s = shelter_spots(&rows, &taipei_station(), 3);
        assert_eq!(
            s[0].lines[1..],
            ["目前開設中", "適用水災、震災", "臺北市中正區"]
        );
    }

    #[test]
    fn health_picks_worst_warning_in_two_days() {
        let now = DateTime::parse_from_rfc3339("2026-12-06T20:00:00+08:00").unwrap();
        let rows = vec![
            json!({"geocode":"63000050","kind":"cold","starts_at":"2026-12-07T06:00:00+08:00","ends_at":"2026-12-08T06:00:00+08:00","warning":"注意"}),
            json!({"geocode":"63000050","kind":"cold","starts_at":"2026-12-07T18:00:00+08:00","ends_at":"2026-12-08T06:00:00+08:00","warning":"警戒"}),
            json!({"geocode":"63000050","kind":"cold","starts_at":"2026-12-10T06:00:00+08:00","ends_at":"2026-12-11T06:00:00+08:00","warning":"高危險"}),
            json!({"geocode":"63000050","kind":"heat","starts_at":"2026-12-07T12:00:00+08:00","ends_at":"2026-12-07T15:00:00+08:00","warning":null}),
            json!({"geocode":"63000050","kind":"temp_diff","starts_at":"2026-12-07T06:00:00+08:00","ends_at":"2026-12-08T06:00:00+08:00","warning":"注意","max_temp_c":24,"min_temp_c":13}),
        ];
        let s = health_section(&rows, &zhongzheng(), now);
        assert_eq!(s.headline, "接下來兩天有提醒");
        assert_eq!(s.lines.len(), 2);
        assert!(s.lines[0].ends_with("低溫：警戒"), "{}", s.lines[0]);
        assert!(
            s.lines[1].ends_with("早晚溫差大：最高 24 度，最低 13 度"),
            "{}",
            s.lines[1]
        );

        let calm = vec![
            json!({"geocode":"63000050","kind":"heat","starts_at":"2026-12-07T12:00:00+08:00","ends_at":"2026-12-07T15:00:00+08:00","warning":null}),
        ];
        assert_eq!(
            health_section(&calm, &zhongzheng(), now).headline,
            "接下來兩天沒有冷熱提醒"
        );
        assert_eq!(health_section(&[], &zhongzheng(), now).headline, NO_DATA);
    }

    #[test]
    fn ltc_lists_nearest_with_kind() {
        let rows = vec![
            json!({"name":"遠的據點","abc":"C","lat":25.1,"lon":121.6,"address":"甲"}),
            json!({"name":"近的據點","abc":"C","lat":25.0479,"lon":121.5171,"address":"臺北市中正區乙路1號"}),
        ];
        let s = ltc_spots(&rows, &taipei_station(), 1);
        assert_eq!(s[0].name, "近的據點");
        assert_eq!(s[0].lines[1], "巷弄長照站");
        assert!(s[0].map.as_ref().unwrap().has_target());
    }
}
