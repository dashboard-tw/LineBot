use std::collections::HashMap;

use serde_json::Value;

use super::today::{AQI, AQI_SITES};
use super::{Ctx, Sources, data, minutes};
use crate::county::County;
use crate::messages::{Card, Quick, SITE};
use crate::report::{self, text};

fn station_lines(rows: &[Value], sites: &[Value], code: &str) -> Vec<String> {
    let names: HashMap<i64, &str> = sites
        .iter()
        .filter(|s| report::in_county(s, code))
        .filter_map(|s| Some((s.get("site_id")?.as_i64()?, text(s, "name")?)))
        .collect();
    let mut stations: Vec<(&str, i64, &str)> = rows
        .iter()
        .filter_map(|r| {
            let name = names.get(&r.get("site_id")?.as_i64()?)?;
            Some((*name, r.get("aqi")?.as_i64()?, text(r, "status")?))
        })
        .collect();
    stations.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
    stations
        .into_iter()
        .take(8)
        .map(|(name, _, status)| format!("{name}　{status}"))
        .collect()
}

pub async fn card(ctx: &Ctx<'_>, county: County) -> Card {
    let (rows, sites) = tokio::join!(
        ctx.dash.rows(AQI, minutes(20)),
        ctx.dash.rows(AQI_SITES, minutes(24 * 60)),
    );
    let mut section = report::air(
        data(&rows),
        &report::site_counties(data(&sites)),
        county.code,
    );
    section
        .lines
        .extend(station_lines(data(&rows), data(&sites), county.code));
    let mut sources = Sources::default();
    sources.add(&rows);
    Card {
        title: format!("{}的空氣品質", county.name),
        now: ctx.now,
        sections: vec![section],
        sources: sources.into_vec(),
        more_url: format!("{SITE}/aqi"),
        buttons: vec![("換縣市".into(), "county".into())],
        quick: Quick::None,
        swipe: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn lists_worst_stations_first() {
        let sites = vec![
            json!({"site_id":1,"name":"松山","county_code":"63000"}),
            json!({"site_id":2,"name":"萬華","county_code":"63000"}),
            json!({"site_id":3,"name":"左營","county_code":"64000"}),
        ];
        let rows = vec![
            json!({"site_id":1,"aqi":40,"status":"良好"}),
            json!({"site_id":2,"aqi":70,"status":"普通"}),
            json!({"site_id":3,"aqi":120,"status":"對敏感族群不健康"}),
        ];
        assert_eq!(
            station_lines(&rows, &sites, "63000"),
            vec!["萬華　普通", "松山　良好"]
        );
    }
}
