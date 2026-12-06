mod air;
mod disaster;
mod location;
mod today;

use std::sync::Arc;
use std::time::Duration;

use crate::county::County;
use crate::dashboard::{Dashboard, Rows};
use crate::geo::Point;
use crate::messages::Card;
use crate::report::Time;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Feature {
    Overview,
    Weather,
    Air,
    Outage,
    Quake,
    Storm,
    Flood,
    Shelter,
    ShelterNear,
    Nearby,
    Medical,
    Aed,
    Health,
    Ltc,
}

pub enum Need {
    County,
    Location,
}

impl Feature {
    pub fn from_key(key: &str) -> Option<Self> {
        Some(match key.trim() {
            "overview" | "查詢" | "今天" => Self::Overview,
            "weather" | "天氣" => Self::Weather,
            "air" | "空氣品質" | "空氣" | "空品" => Self::Air,
            "outage" | "停水停電" | "停水" | "停電" => Self::Outage,
            "quake" | "地震" => Self::Quake,
            "storm" | "颱風豪雨" | "颱風" | "豪雨" | "停班停課" => Self::Storm,
            "flood" | "淹水土石流" | "淹水" | "土石流" => Self::Flood,
            "shelter" | "避難處所" | "避難" | "收容所" => Self::Shelter,
            "shelter_near" | "最近的避難處所" => Self::ShelterNear,
            "nearby" | "我家附近" | "附近" => Self::Nearby,
            "medical" | "藥局醫院" | "藥局" | "醫院" => Self::Medical,
            "aed" | "AED" | "Aed" => Self::Aed,
            "health" | "冷熱提醒" | "冷熱" => Self::Health,
            "ltc" | "長照據點" | "長照" => Self::Ltc,
            _ => return None,
        })
    }

    pub fn need(self) -> Need {
        match self {
            Self::ShelterNear
            | Self::Nearby
            | Self::Medical
            | Self::Aed
            | Self::Health
            | Self::Ltc => Need::Location,
            _ => Need::County,
        }
    }

    pub fn place_word(self) -> &'static str {
        match self {
            Self::ShelterNear => "離你最近的避難處所",
            Self::Medical => "離你最近的藥局和醫院",
            Self::Aed => "離你最近的 AED",
            Self::Health => "你這一區的冷熱提醒",
            Self::Ltc => "離你最近的長照據點",
            _ => "你家附近的情況",
        }
    }
}

pub struct Ctx<'a> {
    pub dash: &'a Dashboard,
    pub now: Time,
}

pub fn minutes(m: u64) -> Duration {
    Duration::from_secs(m * 60)
}

#[derive(Default)]
pub struct Sources(Vec<String>);

impl Sources {
    pub fn add(&mut self, rows: &Option<Arc<Rows>>) {
        if let Some(agency) = rows.as_ref().and_then(|r| r.agency())
            && !self.0.iter().any(|s| s == agency)
        {
            self.0.push(agency.to_string());
        }
    }

    pub fn into_vec(self) -> Vec<String> {
        self.0
    }
}

pub fn data(rows: &Option<Arc<Rows>>) -> &[serde_json::Value] {
    rows.as_ref().map_or(&[], |r| r.data.as_slice())
}

pub async fn for_county(ctx: &Ctx<'_>, feature: Feature, county: County) -> Card {
    match feature {
        Feature::Weather => today::weather(ctx, county).await,
        Feature::Air => air::card(ctx, county).await,
        Feature::Outage => today::outage(ctx, county).await,
        Feature::Quake => disaster::quake(ctx, county).await,
        Feature::Storm => disaster::storm(ctx, county).await,
        Feature::Flood => disaster::flood(ctx, county).await,
        Feature::Shelter => disaster::shelter(ctx, county).await,
        _ => today::overview(ctx, county).await,
    }
}

pub async fn place_name(ctx: &Ctx<'_>, at: Point) -> Option<String> {
    location::place_name(ctx, &at).await
}

pub async fn at_location(ctx: &Ctx<'_>, feature: Feature, at: Point) -> Card {
    match feature {
        Feature::Aed => location::aed(ctx, at).await,
        Feature::Medical => location::medical(ctx, at).await,
        Feature::ShelterNear => location::shelter(ctx, at).await,
        Feature::Health => location::health(ctx, at).await,
        Feature::Ltc => location::ltc(ctx, at).await,
        _ => location::nearby(ctx, at).await,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menu_postbacks_and_words_map_to_features() {
        for key in [
            "weather", "air", "outage", "quake", "storm", "flood", "shelter", "nearby", "medical",
            "aed", "health", "ltc",
        ] {
            assert!(Feature::from_key(key).is_some(), "{key}");
        }
        assert_eq!(Feature::from_key("颱風"), Some(Feature::Storm));
        for label in [
            "天氣",
            "空氣品質",
            "停水停電",
            "冷熱提醒",
            "地震",
            "颱風豪雨",
            "淹水土石流",
            "避難處所",
            "我家附近",
            "藥局醫院",
            "AED",
            "長照據點",
        ] {
            assert!(Feature::from_key(label).is_some(), "{label}");
        }
        assert_eq!(Feature::from_key(" AED "), Some(Feature::Aed));
        assert_eq!(Feature::from_key("tab=today"), None);
        assert!(matches!(Feature::Aed.need(), Need::Location));
        assert!(matches!(Feature::Quake.need(), Need::County));
    }
}
