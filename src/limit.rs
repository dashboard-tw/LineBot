use std::collections::{HashMap, VecDeque};
use std::sync::Mutex;
use std::time::{Duration, Instant};

const SAME_WITHIN: Duration = Duration::from_secs(5);
const WINDOW: Duration = Duration::from_secs(60);
const MAX_IN_WINDOW: usize = 20;

#[derive(Default)]
struct Recent {
    last: Option<(String, Instant)>,
    times: VecDeque<Instant>,
}

#[derive(Default)]
pub struct Limiter {
    users: Mutex<HashMap<String, Recent>>,
}

impl Limiter {
    pub fn allow(&self, user: &str, key: &str) -> bool {
        self.allow_at(user, key, Instant::now())
    }

    fn allow_at(&self, user: &str, key: &str, now: Instant) -> bool {
        let mut users = self.users.lock().unwrap();
        users.retain(|_, r| {
            r.times
                .back()
                .is_some_and(|t| now.duration_since(*t) < WINDOW)
        });
        let r = users.entry(user.to_string()).or_default();
        while r
            .times
            .front()
            .is_some_and(|t| now.duration_since(*t) >= WINDOW)
        {
            r.times.pop_front();
        }
        if r.times.len() >= MAX_IN_WINDOW {
            return false;
        }
        if let Some((last, at)) = &r.last
            && last == key
            && now.duration_since(*at) < SAME_WITHIN
        {
            return false;
        }
        r.times.push_back(now);
        r.last = Some((key.to_string(), now));
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_tap_within_five_seconds_is_dropped() {
        let l = Limiter::default();
        let t = Instant::now();
        assert!(l.allow_at("U1", "天氣", t));
        assert!(!l.allow_at("U1", "天氣", t + Duration::from_secs(2)));
        assert!(l.allow_at("U1", "地震", t + Duration::from_secs(3)));
        assert!(l.allow_at("U1", "天氣", t + Duration::from_secs(4)));
        assert!(l.allow_at("U2", "天氣", t + Duration::from_secs(4)));
        assert!(!l.allow_at("U1", "天氣", t + Duration::from_secs(8)));
        assert!(l.allow_at("U1", "天氣", t + Duration::from_secs(10)));
    }

    #[test]
    fn more_than_twenty_a_minute_is_dropped() {
        let l = Limiter::default();
        let t = Instant::now();
        for i in 0..20 {
            assert!(l.allow_at("U1", &i.to_string(), t + Duration::from_secs(i)));
        }
        assert!(!l.allow_at("U1", "x", t + Duration::from_secs(30)));
        assert!(l.allow_at("U2", "x", t + Duration::from_secs(30)));
        assert!(l.allow_at("U1", "x", t + Duration::from_secs(61)));
    }
}
