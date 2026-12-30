//! Calendar arithmetic and clocks. Small enough that a date library would be a poor trade.

use std::cell::RefCell;
use std::collections::HashMap;

use windows::Win32::Foundation::SYSTEMTIME;
use windows::Win32::System::SystemInformation::{GetLocalTime, GetSystemTime};
use windows::Win32::System::Time::{
    DYNAMIC_TIME_ZONE_INFORMATION, EnumDynamicTimeZoneInformation, SystemTimeToTzSpecificLocalTimeEx,
};

pub const DAY_MS: i64 = 86_400_000;
pub const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];
/// Weekdays from Monday, matching [`Date::weekday`].
pub const WEEKDAYS: [&str; 7] =
    ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Date {
    pub year: i32,
    pub month: u32,
    pub day: u32,
}

impl Date {
    pub const fn new(year: i32, month: u32, day: u32) -> Self {
        Self { year, month, day }
    }

    /// Days since 1970-01-01 (Howard Hinnant's algorithm).
    pub fn days(self) -> i64 {
        let y = self.year as i64 - (self.month <= 2) as i64;
        let era = y.div_euclid(400);
        let yoe = y.rem_euclid(400);
        let doy = (153 * ((self.month as i64 + 9) % 12) + 2) / 5 + self.day as i64 - 1;
        era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468
    }

    pub fn from_days(days: i64) -> Self {
        let z = days + 719_468;
        let era = z.div_euclid(146_097);
        let doe = z.rem_euclid(146_097);
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let month = if mp < 10 { mp + 3 } else { mp - 9 };
        let year = yoe + era * 400 + (month <= 2) as i64;
        Self::new(year as i32, month as u32, (doy - (153 * mp + 2) / 5 + 1) as u32)
    }

    pub fn plus(self, days: i64) -> Self {
        Self::from_days(self.days() + days)
    }

    /// 0 is Monday.
    pub fn weekday(self) -> usize {
        (self.days() + 3).rem_euclid(7) as usize
    }

    pub fn weekday_name(self) -> &'static str {
        WEEKDAYS[self.weekday()]
    }

    pub fn month_name(self) -> &'static str {
        MONTHS[self.month as usize - 1]
    }

    pub fn month_len(self) -> u32 {
        let next = if self.month == 12 {
            Self::new(self.year + 1, 1, 1)
        } else {
            Self::new(self.year, self.month + 1, 1)
        };
        (next.days() - Self::new(self.year, self.month, 1).days()) as u32
    }

    pub fn year_len(self) -> i64 {
        Self::new(self.year + 1, 1, 1).days() - Self::new(self.year, 1, 1).days()
    }

    /// 1 on the first of January.
    pub fn day_of_year(self) -> i64 {
        self.days() - Self::new(self.year, 1, 1).days() + 1
    }

    pub fn iso_week(self) -> i64 {
        let thursday = self.plus(3 - self.weekday() as i64);
        (thursday.day_of_year() - 1) / 7 + 1
    }

    /// Shifts by whole months and lands on the first.
    pub fn month_start(self, offset: i32) -> Self {
        let m = self.year * 12 + self.month as i32 - 1 + offset;
        Self::new(m.div_euclid(12), m.rem_euclid(12) as u32 + 1, 1)
    }

    /// The next time this month and day comes round, today included. 29 February falls back to the 28th.
    pub fn next_anniversary(self, today: Self) -> Self {
        let on = |year| {
            let first = Self::new(year, self.month, 1);
            Self { day: self.day.min(first.month_len()), ..first }
        };
        if on(today.year) >= today { on(today.year) } else { on(today.year + 1) }
    }

    /// Reads `YYYY-MM-DD`, ignoring anything after it.
    pub fn parse(s: &str) -> Option<Self> {
        let mut parts = s.trim().get(..10).unwrap_or(s.trim()).splitn(3, '-');
        let year = parts.next()?.parse().ok()?;
        let month = parts.next()?.parse().ok()?;
        let day = parts.next()?.parse().ok()?;
        let valid = (1..=9999).contains(&year)
            && (1..=12).contains(&month)
            && (1..=Self::new(year, month, 1).month_len()).contains(&day);
        valid.then_some(Self::new(year, month, day))
    }

    pub fn iso(self) -> String {
        format!("{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }

    /// For example `4 Mar`.
    pub fn short(self) -> String {
        format!("{} {}", self.day, &self.month_name()[..3])
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DateTime {
    pub date: Date,
    pub hour: u32,
    pub minute: u32,
    pub second: u32,
    pub ms: u32,
}

impl DateTime {
    fn from_system(t: SYSTEMTIME) -> Self {
        Self {
            date: Date::new(t.wYear as i32, t.wMonth as u32, t.wDay as u32),
            hour: t.wHour as u32,
            minute: t.wMinute as u32,
            second: t.wSecond as u32,
            ms: t.wMilliseconds as u32,
        }
    }

    pub fn local() -> Self {
        Self::from_system(unsafe { GetLocalTime() })
    }

    pub fn utc() -> Self {
        Self::from_system(unsafe { GetSystemTime() })
    }

    /// The current time in a Windows time zone such as `Tokyo Standard Time`.
    pub fn in_zone(name: &str) -> Option<Self> {
        thread_local! {
            /// Listing the zones reads the registry hundreds of times, so do it once per zone.
            static ZONES: RefCell<HashMap<String, Option<DYNAMIC_TIME_ZONE_INFORMATION>>> = RefCell::default();
        }
        let zone =
            ZONES.with_borrow_mut(|z| *z.entry(name.to_owned()).or_insert_with(|| Self::find_zone(name)))?;
        let mut local = SYSTEMTIME::default();
        unsafe { SystemTimeToTzSpecificLocalTimeEx(Some(&zone), &GetSystemTime(), &mut local).ok()? };
        Some(Self::from_system(local))
    }

    fn find_zone(name: &str) -> Option<DYNAMIC_TIME_ZONE_INFORMATION> {
        let mut zone = DYNAMIC_TIME_ZONE_INFORMATION::default();
        let found = (0..).find_map(|i| unsafe {
            match EnumDynamicTimeZoneInformation(i, &mut zone) {
                0 => {
                    let len = zone.TimeZoneKeyName.iter().position(|c| *c == 0).unwrap_or(0);
                    (String::from_utf16_lossy(&zone.TimeZoneKeyName[..len]) == name).then_some(true)
                }
                _ => Some(false),
            }
        })?;
        found.then_some(zone)
    }

    pub fn from_epoch_ms(ms: i64) -> Self {
        let t = ms.rem_euclid(DAY_MS);
        Self {
            date: Date::from_days(ms.div_euclid(DAY_MS)),
            hour: (t / 3_600_000) as u32,
            minute: (t / 60_000 % 60) as u32,
            second: (t / 1000 % 60) as u32,
            ms: (t % 1000) as u32,
        }
    }

    /// Milliseconds since 1970 on this clock's own wall time.
    pub fn epoch_ms(self) -> i64 {
        self.date.days() * DAY_MS + self.day_ms()
    }

    pub fn day_ms(self) -> i64 {
        ((self.hour * 3600 + self.minute * 60 + self.second) * 1000 + self.ms) as i64
    }

    /// How much of the day has passed, 0 to 1.
    pub fn day_fraction(self) -> f32 {
        self.day_ms() as f32 / DAY_MS as f32
    }

    /// `14:05`, or `2:05` on a 12-hour clock.
    pub fn hm(self, h24: bool) -> String {
        if h24 {
            format!("{:02}:{:02}", self.hour, self.minute)
        } else {
            format!("{}:{:02}", (self.hour + 11) % 12 + 1, self.minute)
        }
    }

    pub fn am_pm(self) -> &'static str {
        if self.hour < 12 { "AM" } else { "PM" }
    }

    /// Like [`hm`](Self::hm), with AM or PM when it is needed.
    pub fn clock(self, h24: bool) -> String {
        if h24 { self.hm(true) } else { format!("{} {}", self.hm(false), self.am_pm()) }
    }

    /// Reads `YYYY-MM-DDTHH:MM[:SS]`, ignoring fractions and zone.
    pub fn parse(s: &str) -> Option<Self> {
        let date = Date::parse(s)?;
        let mut parts = s.get(11..)?.split(|c: char| !c.is_ascii_digit());
        let hour = parts.next()?.parse().ok()?;
        let minute = parts.next()?.parse().ok()?;
        let second = parts.next().and_then(|p| p.parse().ok()).unwrap_or(0);
        Some(Self { date, hour, minute, second, ms: 0 })
    }
}

/// Reads a date the way people write one, then returns whatever follows it:
/// `2026-05-01`, `1/5/2026`, `1 May`, `May 1 2026`, `today`, `tomorrow` or `Friday`.
/// Without a year it means the next one to come.
pub fn parse_date(text: &str, today: Date) -> Option<(Date, &str)> {
    let text = text.trim();
    let split = |n: usize| {
        let mut rest = text;
        let words: Vec<&str> = (0..n)
            .map_while(|_| {
                let (word, after) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
                rest = after.trim_start();
                (!word.is_empty()).then_some(word.trim_end_matches(','))
            })
            .collect();
        (words, rest)
    };
    let real = |y, m, d| Date::parse(&Date::new(y, m, d).iso());
    let coming = |m, d| {
        real(today.year, m, d)
            .filter(|x| *x >= today)
            .or_else(|| (1..5).find_map(|i| real(today.year + i, m, d)))
    };
    let month = |w: &str| {
        let w = w.to_lowercase();
        let known = |m: &&str| w.len() >= 3 && m.to_lowercase().starts_with(&w);
        MONTHS.iter().position(known).map(|i| i as u32 + 1)
    };
    let day = |w: &str| w.trim_end_matches(|c: char| c.is_ascii_alphabetic()).parse::<u32>().ok();

    let (words, rest) = split(1);
    let first = *words.first()?;
    if let Some(d) = Date::parse(first).filter(|_| first.len() == 10) {
        return Some((d, rest));
    }
    if first.contains(['/', '.']) {
        let parts: Vec<i32> = first.split(['/', '.']).map(|p| p.parse().ok()).collect::<Option<_>>()?;
        return match parts[..] {
            [d, m] => Some((coming(m as u32, d as u32)?, rest)),
            [d, m, y] => Some((real(if y < 100 { y + 2000 } else { y }, m as u32, d as u32)?, rest)),
            _ => None,
        };
    }
    let lower = first.to_lowercase();
    match lower.as_str() {
        "today" => return Some((today, rest)),
        "tomorrow" => return Some((today.plus(1), rest)),
        _ => {}
    }
    if let Some(i) = WEEKDAYS.iter().position(|w| lower.len() >= 3 && w.to_lowercase().starts_with(&lower)) {
        let ahead = (i as i64 - today.weekday() as i64).rem_euclid(7);
        return Some((today.plus(if ahead == 0 { 7 } else { ahead }), rest));
    }
    let (words, rest) = split(2);
    let [a, b] = words[..] else { return None };
    let (m, d) = month(b).zip(day(a)).or_else(|| month(a).zip(day(b)))?;
    let (words, after) = split(3);
    if let Some(y) = words.get(2).filter(|w| w.len() == 4).and_then(|w| w.parse().ok()) {
        return Some((real(y, m, d)?, after));
    }
    Some((coming(m, d)?, rest))
}

/// Reads `HH:MM` as minutes since midnight.
pub fn parse_hm(s: &str) -> Option<i64> {
    let (h, m) = s.trim().split_once(':')?;
    let (h, m) = (h.parse::<i64>().ok()?, m.parse::<i64>().ok()?);
    ((0..24).contains(&h) && (0..60).contains(&m)).then_some(h * 60 + m)
}

pub fn epoch_ms() -> i64 {
    DateTime::utc().epoch_ms()
}

/// `1:02:03`, or `2:03` under an hour.
pub fn hms(seconds: i64) -> String {
    let s = seconds.max(0);
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

/// The two largest units: `3d 4h`, `4h 12m`, `12m`.
pub fn span(seconds: i64) -> String {
    let s = seconds.max(0);
    match s {
        86_400.. => format!("{}d {}h", s / 86_400, s / 3600 % 24),
        3600.. => format!("{}h {}m", s / 3600, s / 60 % 60),
        _ => format!("{}m", s / 60),
    }
}

pub fn ago(seconds: i64) -> String {
    if seconds < 60 { "just now".into() } else { format!("{} ago", span(seconds)) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_round_trip() {
        for days in (-200_000..200_000).step_by(37) {
            assert_eq!(Date::from_days(days).days(), days);
        }
        assert_eq!(Date::new(1970, 1, 1).days(), 0);
        assert_eq!(Date::new(2000, 3, 1).days(), 11_017);
    }

    #[test]
    fn weekdays_and_weeks() {
        assert_eq!(Date::new(2026, 12, 30).weekday_name(), "Wednesday");
        assert_eq!(Date::new(2026, 12, 30).iso_week(), 53);
        assert_eq!(Date::new(2027, 1, 3).iso_week(), 53);
        assert_eq!(Date::new(2027, 1, 4).iso_week(), 1);
    }

    #[test]
    fn month_maths() {
        assert_eq!(Date::new(2028, 2, 1).month_len(), 29);
        assert_eq!(Date::new(2026, 1, 31).month_start(-1), Date::new(2025, 12, 1));
        assert_eq!(Date::new(2026, 12, 5).month_start(1), Date::new(2027, 1, 1));
        let leap = Date::new(2000, 2, 29);
        assert_eq!(leap.next_anniversary(Date::new(2027, 1, 1)), Date::new(2027, 2, 28));
    }

    #[test]
    fn parsing_rejects_nonsense() {
        assert_eq!(Date::parse("2026-02-30"), None);
        assert_eq!(Date::parse("hello"), None);
        assert_eq!(Date::parse("2026-02-03T10:00"), Some(Date::new(2026, 2, 3)));
        assert_eq!(DateTime::parse("2026-02-03T10:07").unwrap().hm(true), "10:07");
        assert_eq!(parse_hm("25:00"), None);
    }

    #[test]
    fn reads_dates_as_people_write_them() {
        let today = Date::new(2026, 12, 30); // A Wednesday.
        let read = |s| parse_date(s, today).map(|(d, rest)| (d.iso(), rest));
        let is = |s, date: &str, rest| assert_eq!(read(s), Some((date.to_owned(), rest)), "{s}");
        is("2026-05-01 Dentist 14:30", "2026-05-01", "Dentist 14:30");
        is("1/5/2027 Dentist", "2027-05-01", "Dentist");
        is("1 May Dentist", "2027-05-01", "Dentist");
        is("May 1st, 2028 Trip", "2028-05-01", "Trip");
        is("31 dec Party", "2026-12-31", "Party");
        is("tomorrow Bins", "2026-12-31", "Bins");
        is("Friday Bins", "2027-01-01", "Bins");
        is("29 Feb Leap", "2028-02-29", "Leap");
        assert_eq!(read("Dentist"), None);
        assert_eq!(read("40 May x"), None);
    }

    #[test]
    fn finds_windows_zones() {
        assert!(DateTime::in_zone("Tokyo Standard Time").is_some());
        assert!(DateTime::in_zone("Atlantis Standard Time").is_none());
    }
}
