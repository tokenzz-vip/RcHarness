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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Resolution {
    Day,
    Month,
    Year,
}

#[derive(Debug)]
pub struct Bucket {
    pub start: u32,
    pub presses: u64,
    pub voice_ms: u64,
}

#[derive(Debug)]
pub struct VoiceSession {
    pub day: u32,
    pub duration_ms: u64,
}

#[derive(Debug)]
pub struct UsageSummary {
    pub start: u32,
    pub today: u32,
    pub totals: Daily,
    pub active_days: usize,
    pub sessions: Vec<VoiceSession>,
    pub resolution: Resolution,
    pub buckets: Vec<Bucket>,
    pub has_undated_history: bool,
}

// A monthly or yearly chart starts at the boundary of the first bucket,
// even if the first *record* falls in the middle of that month or year.
fn buckets(start: u32, today: u32, resolution: Resolution) -> Vec<Bucket> {
    let (year, month, _) = calendar_date(start);
    let mut cursor = match resolution {
        Resolution::Day => start,
        Resolution::Month => ordinal(year, month, 1),
        Resolution::Year => ordinal(year, 1, 1),
    };
    let mut result = Vec::new();
    while cursor <= today {
        result.push(Bucket {
            start: cursor,
            presses: 0,
            voice_ms: 0,
        });
        let (year, month, _) = calendar_date(cursor);
        cursor = match resolution {
            Resolution::Day => cursor + 1,
            Resolution::Month if month < 12 => ordinal(year, month + 1, 1),
            _ => ordinal(year + 1, 1, 1),
        };
    }
    result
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
    /// Record one verified remote press after filtering duplicate reports.
    pub fn press(&mut self, day: u32, key: &str) {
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
        self.usage_summary(today, days).totals
    }

    pub fn usage_summary(&self, today: u32, days: Option<u32>) -> UsageSummary {
        let today = today.clamp(1, ordinal(9999, 12, 31));
        let start = match days {
            Some(period) => today.saturating_sub(period.saturating_sub(1)).max(1),
            None => self
                .days
                .range(1..=today)
                .next()
                .map_or(today, |(&day, _)| day),
        };
        let resolution = match today - start + 1 {
            1..=31 => Resolution::Day,
            32..=366 => Resolution::Month,
            _ => Resolution::Year,
        };
        let mut buckets = buckets(start, today, resolution);
        let mut totals = Daily::default();
        let mut sessions = Vec::new();
        let mut active_days = 0;
        for (&day, daily) in self.days.range(start..=today) {
            active_days += usize::from(daily.presses != 0 || daily.voice_ms != 0);
            totals.presses = totals.presses.saturating_add(daily.presses);
            totals.voice_ms = totals.voice_ms.saturating_add(daily.voice_ms);
            for (key, &presses) in &daily.by_key {
                increment(&mut totals.by_key, key, presses);
            }
            let index = buckets.partition_point(|b| b.start <= day) - 1;
            let bucket = &mut buckets[index];
            bucket.presses = bucket.presses.saturating_add(daily.presses);
            bucket.voice_ms = bucket.voice_ms.saturating_add(daily.voice_ms);
            for &duration_ms in &daily.longest {
                let i = sessions.partition_point(|s: &VoiceSession| {
                    (s.duration_ms, s.day) > (duration_ms, day)
                });
                if duration_ms > 0 && i < 15 {
                    sessions.insert(i, VoiceSession { day, duration_ms });
                    sessions.truncate(15);
                }
            }
        }
        totals.longest = sessions.iter().map(|s| s.duration_ms).collect();

        // Older backups only held lifetime totals. Keep the undated portion
        // in All without fabricating an active date or counting future rows.
        let mut has_undated_history = false;
        if days.is_none() {
            let mut presses = self.presses;
            let mut voice_ms = self.voice_ms;
            let mut keys = self.by_key.clone();
            for (_, future) in self.days.range(today + 1..) {
                presses = presses.saturating_sub(future.presses);
                voice_ms = voice_ms.saturating_sub(future.voice_ms);
                for (key, count) in &future.by_key {
                    if let Some(total) = keys.get_mut(key) {
                        *total = total.saturating_sub(*count);
                    }
                }
            }
            has_undated_history = presses > totals.presses || voice_ms > totals.voice_ms;
            totals.presses = totals.presses.max(presses);
            totals.voice_ms = totals.voice_ms.max(voice_ms);
            for (key, count) in keys {
                if count > totals.by_key.get(&key).copied().unwrap_or_default() {
                    totals.by_key.insert(key, count);
                    has_undated_history = true;
                }
            }
        }
        UsageSummary {
            start,
            today,
            totals,
            active_days,
            sessions,
            resolution,
            buckets,
            has_undated_history,
        }
    }
}

/// Convert an ordinal back to the local calendar date, without a timezone or
/// a duration-based approximation of a month.
pub fn calendar_date(day: u32) -> (u16, u16, u16) {
    let day = day.clamp(1, ordinal(9999, 12, 31));
    let (mut year, mut end) = (1_u16, 10_000_u16);
    while end - year > 1 {
        let middle = year.midpoint(end);
        if ordinal(middle, 1, 1) <= day {
            year = middle;
        } else {
            end = middle;
        }
    }
    let month = (1..=12)
        .rev()
        .find(|&month| ordinal(year, month, 1) <= day)
        .unwrap_or(1);
    (year, month, (day - ordinal(year, month, 1) + 1) as u16)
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

    #[test]
    fn local_dates_round_trip_at_century_leap_and_year_boundaries() {
        for (year, month, day) in [
            (1, 1, 1),
            (1900, 3, 1),
            (2000, 2, 29),
            (2024, 2, 29),
            (2026, 1, 1),
            (9999, 12, 31),
        ] {
            assert_eq!(calendar_date(ordinal(year, month, day)), (year, month, day));
        }
    }

    #[test]
    fn window_excludes_future_records_and_ranks_equal_durations_by_latest_day() {
        let today = ordinal(2026, 11, 9);
        let mut stats = Stats::default();
        for day in [today - 7, today - 6, today - 1, today, today + 1] {
            stats.press(day, "options");
            stats.voice(day, 2000);
        }
        stats.voice(today + 1, 8000);
        stats.press(today + 1, "mute");
        let week = stats.usage_summary(today, Some(7));
        assert_eq!(week.start, today - 6);
        assert_eq!(week.buckets.len(), 7);
        assert_eq!(week.active_days, 3);
        assert_eq!(week.totals.presses, 3);
        assert_eq!(week.totals.voice_ms, 6000);
        assert_eq!(week.sessions.len(), 3);
        assert_eq!(week.sessions[0].day, today);
        assert_eq!(week.sessions[2].day, today - 6);
        let all = stats.usage_summary(today, None);
        assert_eq!(all.totals.presses, 4);
        assert_eq!(all.totals.voice_ms, 8000);
        assert_eq!(all.totals.longest, [2000; 4]);
        assert!(!all.totals.by_key.contains_key("mute"));
        assert!(!all.has_undated_history);
    }

    #[test]
    fn charts_fill_calendar_gaps_and_include_partial_months_and_years() {
        let today = ordinal(2026, 11, 9);
        let mut stats = Stats::default();
        stats.press(today, "netflix");
        stats.voice(ordinal(2026, 8, 31), 2000);
        let months = stats.usage_summary(today, None);
        assert_eq!(months.resolution, Resolution::Month);
        assert_eq!(months.active_days, 2);
        assert_eq!(months.buckets.len(), 4);
        assert_eq!(months.buckets[0].start, ordinal(2026, 8, 1));
        assert_eq!(months.buckets[0].voice_ms, 2000);
        assert_eq!(months.buckets[2].presses, 0);
        assert_eq!(months.buckets[3].presses, 1);
        stats.press(ordinal(2024, 12, 31), "buttonA");
        let years = stats.usage_summary(today, None);
        assert_eq!(years.resolution, Resolution::Year);
        assert_eq!(years.buckets.len(), 3);
        assert_eq!(years.buckets[1].start, ordinal(2025, 1, 1));
        assert_eq!(years.buckets[1].presses, 0);
        assert_eq!(
            years.buckets.iter().map(|b| b.presses).sum::<u64>(),
            years.totals.presses
        );
        assert_eq!(
            years.buckets.iter().map(|b| b.voice_ms).sum::<u64>(),
            years.totals.voice_ms
        );
    }

    #[test]
    fn legacy_aggregate_is_kept_without_inventing_dates_or_sessions() {
        let mut stats: Stats =
            serde_json::from_str(r#"{"presses":5,"by_key":{"buttonA":5},"voice_ms":3000}"#)
                .unwrap();
        stats.press(0, "buttonA");
        stats.press(40, "buttonA");
        stats.voice(40, 1000);
        let all = stats.usage_summary(40, None);
        assert!(all.has_undated_history);
        assert_eq!(all.totals.presses, 7);
        assert_eq!(all.totals.by_key["buttonA"], 7);
        assert_eq!(all.totals.voice_ms, 4000);
        assert_eq!(all.active_days, 1);
        assert_eq!(all.buckets[0].presses, 1);
        assert_eq!(all.sessions.len(), 1);
        let today = stats.usage_summary(40, Some(1));
        assert_eq!(today.totals.presses, 1);
        assert!(!today.has_undated_history);
    }

    #[test]
    fn chart_resolution_uses_inclusive_calendar_day_count() {
        let stats = Stats::default();
        for (days, resolution) in [
            (31, Resolution::Day),
            (32, Resolution::Month),
            (366, Resolution::Month),
            (367, Resolution::Year),
        ] {
            let summary = stats.usage_summary(ordinal(2026, 1, 9), Some(days));
            assert_eq!(summary.resolution, resolution);
            assert_eq!(summary.active_days, 0);
            assert!(summary.sessions.is_empty());
        }
    }
}
