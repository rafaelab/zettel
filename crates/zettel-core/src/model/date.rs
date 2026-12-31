//! Partial dates, derived from the text fields of an entry.

use super::Entry;

/// A year with an optional month and day, in the proleptic Gregorian calendar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PartialDate {
    year: i32,
    month: Option<u8>,
    day: Option<u8>,
}

impl PartialDate {
    pub fn year(&self) -> i32 {
        self.year
    }

    /// From 1 to 12.
    pub fn month(&self) -> Option<u8> {
        self.month
    }

    /// Present only with a month.
    pub fn day(&self) -> Option<u8> {
        self.day
    }

    /// Reads `YYYY`, `YYYY-MM`, or `YYYY-MM-DD`.
    fn from_iso(text: &str) -> Option<Self> {
        let mut parts = text.split('-');
        let year = number(parts.next()?, 4)?;
        let month = match parts.next() {
            Some(m) => Some(u8::try_from(number(m, 2)?).ok().filter(is_month)?),
            None => None,
        };
        let day = match parts.next() {
            Some(d) => Some(day_of(year, month?, number(d, 2)?)?),
            None => None,
        };
        parts.next().is_none().then_some(Self { year, month, day })
    }
}

/// A number written with exactly `width` ASCII digits.
fn number(text: &str, width: usize) -> Option<i32> {
    let digits = text.len() == width && text.bytes().all(|b| b.is_ascii_digit());
    digits.then(|| text.parse().ok()).flatten()
}

fn is_month(month: &u8) -> bool {
    (1..=12).contains(month)
}

/// A month as a number, or an English name or its first three letters.
fn month_of(text: &str) -> Option<u8> {
    const NAMES: [&str; 12] = [
        "january",
        "february",
        "march",
        "april",
        "may",
        "june",
        "july",
        "august",
        "september",
        "october",
        "november",
        "december",
    ];
    if let Some(n) = number(text, 1).or_else(|| number(text, 2)) {
        return u8::try_from(n).ok().filter(is_month);
    }
    (1..).zip(NAMES).find_map(|(n, name)| {
        (text.eq_ignore_ascii_case(name) || text.eq_ignore_ascii_case(&name[..3])).then_some(n)
    })
}

fn day_of(year: i32, month: u8, day: i32) -> Option<u8> {
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let length = match month {
        2 => 28 + i32::from(leap),
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    };
    u8::try_from(day)
        .ok()
        .filter(|_| (1..=length).contains(&day))
}

impl Entry {
    /// The date in `date` if that field is present, and otherwise in `year`, `month`,
    /// and `day`. Only plain text is read, not expressions.
    ///
    /// An unreadable `date` or `year` gives `None`; an unreadable month or day is left
    /// out. A conflict between `date` and `year` is not resolved here.
    pub fn date(&self) -> Option<PartialDate> {
        let text = |name| self.get(name).and_then(|v| v.as_text()).map(str::trim);
        if self.get("date").is_some() {
            return PartialDate::from_iso(text("date")?);
        }
        let year = number(text("year")?, 4)?;
        let month = text("month").and_then(month_of);
        let day = month.and_then(|m| {
            let d = text("day")?;
            day_of(year, m, number(d, 1).or_else(|| number(d, 2))?)
        });
        Some(PartialDate { year, month, day })
    }
}

#[cfg(test)]
mod tests {
    use super::super::{CitationKey, EntryType};
    use super::*;

    fn date(fields: &[(&str, &str)]) -> Option<(i32, Option<u8>, Option<u8>)> {
        let mut entry = Entry::new(
            CitationKey::new("k").unwrap(),
            EntryType::new("misc").unwrap(),
        );
        for &(name, value) in fields {
            entry.add(name, value).unwrap();
        }
        entry.date().map(|d| (d.year, d.month, d.day))
    }

    #[test]
    fn from_year_month_day() {
        assert_eq!(date(&[("year", "2026")]), Some((2026, None, None)));
        assert_eq!(
            date(&[("year", "2026"), ("month", "jan"), ("day", "5")]),
            Some((2026, Some(1), Some(5)))
        );
        assert_eq!(
            date(&[("year", "2026"), ("month", "September~1")]),
            Some((2026, None, None))
        );
        assert_eq!(date(&[("year", "in press")]), None);
        assert_eq!(date(&[("year", "c. 1850")]), None);
    }

    #[test]
    fn date_field_takes_precedence() {
        assert_eq!(
            date(&[("date", "2024-02-29"), ("year", "2026")]),
            Some((2024, Some(2), Some(29)))
        );
        for bad in ["2026-02-29", "2026-13", "2026/2027", "2026-01-01-01", "26"] {
            assert_eq!(date(&[("date", bad), ("year", "2026")]), None, "{bad}");
        }
    }
}
