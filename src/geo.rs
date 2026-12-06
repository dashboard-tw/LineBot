use serde_json::Value;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Point {
    pub lat: f64,
    pub lon: f64,
}

impl Point {
    pub fn new(lat: f64, lon: f64) -> Option<Self> {
        let ok = (-90.0..=90.0).contains(&lat) && (-180.0..=180.0).contains(&lon);
        ok.then_some(Self { lat, lon })
    }

    pub fn from_row(row: &Value, lat_key: &str, lon_key: &str) -> Option<Self> {
        let lat = row.get(lat_key)?.as_f64()?;
        let lon = row.get(lon_key)?.as_f64()?;
        if lat == 0.0 && lon == 0.0 {
            return None;
        }
        Self::new(lat, lon)
    }

    pub fn meters_to(&self, other: &Point) -> f64 {
        let r = 6_371_000.0_f64;
        let (p1, p2) = (self.lat.to_radians(), other.lat.to_radians());
        let dp = (other.lat - self.lat).to_radians();
        let dl = (other.lon - self.lon).to_radians();
        let a = (dp / 2.0).sin().powi(2) + p1.cos() * p2.cos() * (dl / 2.0).sin().powi(2);
        2.0 * r * a.sqrt().asin()
    }
}

pub fn distance_text(meters: f64) -> String {
    if meters < 1000.0 {
        let m = ((meters / 10.0).round() * 10.0).max(10.0);
        format!("約 {m:.0} 公尺")
    } else {
        format!("約 {:.1} 公里", meters / 1000.0)
    }
}

pub fn nearest<'a>(
    rows: &'a [Value],
    at: &Point,
    lat_key: &str,
    lon_key: &str,
    n: usize,
) -> Vec<(&'a Value, f64)> {
    let mut found: Vec<(&Value, f64)> = rows
        .iter()
        .filter_map(|r| Some((r, at.meters_to(&Point::from_row(r, lat_key, lon_key)?))))
        .collect();
    found.sort_by(|a, b| a.1.total_cmp(&b.1));
    found.truncate(n);
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn distance_between_taipei_and_kaohsiung() {
        let taipei = Point::new(25.0478, 121.5170).unwrap();
        let kaohsiung = Point::new(22.6394, 120.3020).unwrap();
        let km = taipei.meters_to(&kaohsiung) / 1000.0;
        assert!((290.0..300.0).contains(&km), "{km}");
    }

    #[test]
    fn distance_text_is_rounded() {
        assert_eq!(distance_text(3.0), "約 10 公尺");
        assert_eq!(distance_text(347.0), "約 350 公尺");
        assert_eq!(distance_text(1530.0), "約 1.5 公里");
    }

    #[test]
    fn nearest_skips_rows_without_coordinates() {
        let at = Point::new(25.0, 121.5).unwrap();
        let rows = vec![
            json!({"id":"far","lat":25.1,"lng":121.5}),
            json!({"id":"none"}),
            json!({"id":"zero","lat":0.0,"lng":0.0}),
            json!({"id":"near","lat":25.001,"lng":121.5}),
        ];
        let ids: Vec<&str> = nearest(&rows, &at, "lat", "lng", 5)
            .iter()
            .map(|(r, _)| r["id"].as_str().unwrap())
            .collect();
        assert_eq!(ids, vec!["near", "far"]);
    }
}
