//! Calendar days are supplied by the platform. Durations are always monotonic.
use crate::model::{Map, Stats};
use serde::{Deserialize, Serialize};

#[derive(Default, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Daily {
    pub presses: u64,
    pub by_key: Map<u64>,
    pub voice_ms: u64,
    pub longest: Vec<u64>,
}

fn increment(counters: &mut Map<u64>, key: &str, n: u64) {
    let count = counters.entry(key.into()).or_default();
    *count = count.saturating_add(n);
}

fn rank(list: &mut Vec<u64>, n: u64) {
    let i = list.partition_point(|&value| value > n);
    if i < 15 && n > 0 {
        list.insert(i, n);
        list.truncate(15);
    }
}

impl Stats {
    pub(crate) fn press(&mut self, day: u32, key: &str) {
        let daily = self.days.entry(day).or_default();
        self.presses = self.presses.saturating_add(1);
        daily.presses = daily.presses.saturating_add(1);
        increment(&mut self.by_key, key, 1);
        increment(&mut daily.by_key, key, 1);
    }

    pub(crate) fn voice(&mut self, day: u32, duration: u64) {
        self.voice_ms = self.voice_ms.saturating_add(duration);
        let daily = self.days.entry(day).or_default();
        daily.voice_ms = daily.voice_ms.saturating_add(duration);
        rank(&mut daily.longest, duration);
    }

    pub fn summary(&self, today: u32, days: Option<u32>) -> Daily {
        let mut result = Daily::default();
        let start = days
            .map(|period| today.saturating_sub(period.saturating_sub(1)))
            .unwrap_or(0);
        let end = if days.is_some() { today } else { u32::MAX };
        for (_, daily) in self.days.range(start..=end) {
            for &ms in &daily.longest {
                rank(&mut result.longest, ms);
            }
            if days.is_some() {
                result.presses = result.presses.saturating_add(daily.presses);
                result.voice_ms = result.voice_ms.saturating_add(daily.voice_ms);
                for (key, &presses) in &daily.by_key {
                    increment(&mut result.by_key, key, presses);
                }
            }
        }
        if days.is_none() {
            result.by_key = self.by_key.clone();
            result.presses = self.presses;
            result.voice_ms = self.voice_ms;
        }
        result
    }
}

// Ordinal of a Gregorian date from the operating system, with 1 Jan 1 as day 1.
pub fn ordinal(year: u16, month: u16, day: u16) -> u32 {
    let y = u32::from(year) - 1;
    let before_month = [0, 31, 59, 90, 120, 151, 181, 212, 243, 273, 304, 334][month as usize - 1];
    let leap = year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400));
    365 * y + y / 4 - y / 100
        + y / 400
        + before_month
        + u32::from(month > 2 && leap)
        + u32::from(day)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn local_calendar_ranges_survive_leap_days_and_midnight() {
        assert_eq!(ordinal(2024, 2, 28) + 2, ordinal(2024, 3, 1));
        assert_eq!(ordinal(2025, 12, 31) + 1, ordinal(2026, 1, 1));
        let mut s = Stats::default();
        for day in 1..=40 {
            s.press(day, "options");
            s.voice(day, day as u64 * 100);
        }
        assert_eq!(s.summary(40, Some(1)).voice_ms, 4000);
        assert_eq!(s.summary(40, Some(7)).by_key["options"], 7);
        assert_eq!(s.summary(40, None).longest.len(), 15);
        assert_eq!(s.summary(40, None).longest[0], 4000);
    }
}
