//! Partial dates, derived from the text fields of an entry.

use super::Entry;


// --------------------------------------------------------------------------------------------- //
//                                         partial dates                                         //
// --------------------------------------------------------------------------------------------- //


/// A year with an optional month and day, in the proleptic Gregorian calendar.
///
/// # Fields
/// - `year`: the year.
/// - `month`: the month, from 1 to 12, if present.
/// - `day`: the day of the month, present only with a month.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PartialDate {
	year: i32,
	month: Option<u8>,
	day: Option<u8>,
}

impl PartialDate {
	/// Returns the year.
	///
	/// # Output
	/// Returns the year.
	pub fn getYear(&self) -> i32 {
		return self.year;
	}

	/// Returns the month, from 1 to 12, if present.
	///
	/// # Output
	/// Returns the month, or `None` when it is absent.
	pub fn getMonth(&self) -> Option<u8> {
		return self.month;
	}

	/// Returns the day of the month, present only with a month.
	///
	/// # Output
	/// Returns the day, or `None` when it is absent.
	pub fn getDay(&self) -> Option<u8> {
		return self.day;
	}

	/// Reads a date in the form `YYYY`, `YYYY-MM`, or `YYYY-MM-DD`.
	///
	/// # Inputs
	/// - `text`: the date text.
	///
	/// # Output
	/// Returns `Some` with the date, or `None` when the text is not in one of these forms or a number is out of range.
	fn parseIso(text: &str) -> Option<Self> {
		let mut parts = text.split('-');
		let year = parseDigits(parts.next()?, 4)?;
		let month = match parts.next() {
			Some(m) => Some(u8::try_from(parseDigits(m, 2)?).ok().filter(isMonth)?),
			None => None,
		};
		let day = match parts.next() {
			Some(d) => Some(checkDay(year, month?, parseDigits(d, 2)?)?),
			None => None,
		};
		return parts.next().is_none().then_some(Self { year, month, day });
	}
}


// --------------------------------------------------------------------------------------------- //
//                                            parsing                                            //
// --------------------------------------------------------------------------------------------- //


/// Reads `text` as a number of exactly `width` ASCII digits.
///
/// # Inputs
/// - `text`: the text to read.
/// - `width`: the number of digits required.
///
/// # Output
/// Returns `Some` with the number, or `None` when `text` does not have exactly `width` ASCII digits.
fn parseDigits(text: &str, width: usize) -> Option<i32> {
	let digits = text.len() == width && text.bytes().all(|b| b.is_ascii_digit());
	return digits.then(|| text.parse().ok()).flatten();
}


// --------------------------------------------------------------------------------------------- //
//
/// Checks whether `month` is from 1 to 12.
///
/// # Inputs
/// - `month`: the number to check.
///
/// # Output
/// Returns `true` for a month.
fn isMonth(month: &u8) -> bool {
	return (1 ..= 12).contains(month);
}


// --------------------------------------------------------------------------------------------- //
//
/// Checks that `day` is a day of `month` in `year`, following the Gregorian leap-year rule for February.
///
/// # Inputs
/// - `year`: the year, which decides the length of February.
/// - `month`: the month, from 1 to 12.
/// - `day`: the day of the month to check.
///
/// # Output
/// Returns `Some` with the day when it is within the month, or `None` otherwise.
fn checkDay(year: i32, month: u8, day: i32) -> Option<u8> {
	let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
	let length = match month {
		2 => 28 + i32::from(leap),
		4 | 6 | 9 | 11 => 30,
		_ => 31,
	};
	return u8::try_from(day).ok().filter(|_| (1 ..= length).contains(&day));
}


// --------------------------------------------------------------------------------------------- //
//                                        dates of entries                                       //
// --------------------------------------------------------------------------------------------- //


impl Entry {
	/// Reads the date of this entry.
	///
	/// The date in `date` if that field is present, and otherwise in `year`, `month`, and `day`.
	/// Only plain text is read, not expressions.
	///
	/// An unreadable `date` or `year` gives `None`; an unreadable month or day is left out.
	/// A conflict between `date` and `year` is not resolved here.
	///
	/// # Output
	/// Returns the [`PartialDate`], or `None` when the date cannot be read.
	pub fn getDate(&self) -> Option<PartialDate> {
		let text = |name| self.get(name).and_then(|v| v.getTextValue()).map(str::trim);
		if self.get("date").is_some() {
			return PartialDate::parseIso(text("date")?);
		}
		let year = parseDigits(text("year")?, 4)?;
		let month = text("month").and_then(_parseMonth);
		let day = month.and_then(|m| {
			let d = text("day")?;
			return checkDay(year, m, parseDigits(d, 1).or_else(|| parseDigits(d, 2))?);
		});
		return Some(PartialDate { year, month, day });
	}
}


/// Reads a month written as a number, or as an English name or its first three letters.
///
/// # Inputs
/// - `text`: the text to read, with any case.
///
/// # Output
/// Returns `Some` with the month from 1 to 12, or `None` when `text` is not one.
fn _parseMonth(text: &str) -> Option<u8> {
	/// English month names, in order.
	const nameList: [&str; 12] = ["january", "february", "march", "april", "may", "june", "july", "august", "september", "october", "november", "december"];
	if let Some(n) = parseDigits(text, 1).or_else(|| parseDigits(text, 2)) {
		return u8::try_from(n).ok().filter(isMonth);
	}
	return (1 ..).zip(nameList).find_map(|(n, name)| (text.eq_ignore_ascii_case(name) || text.eq_ignore_ascii_case(&name[.. 3])).then_some(n));
}


// --------------------------------------------------------------------------------------------- //
//                                             tests                                             //
// --------------------------------------------------------------------------------------------- //


#[cfg(test)]
mod tests {
	use super::super::{CitationKey, EntryType};
	use super::*;

	/// Builds an entry from `fields` and returns its date as year, month, and day.
	///
	/// # Inputs
	/// - `fields`: the name and value pairs of the entry.
	///
	/// # Output
	/// Returns the year, month, and day of the date, or `None` when the entry has none.
	fn makeDate(fields: &[(&str, &str)]) -> Option<(i32, Option<u8>, Option<u8>)> {
		let mut entry = Entry::new(CitationKey::new("k").unwrap(), EntryType::new("misc").unwrap());
		for &(name, value) in fields {
			entry.add(name, value).unwrap();
		}
		return entry.getDate().map(|d| (d.year, d.month, d.day));
	}

	#[test]
	fn yearMonthAndDayAreReadFromTheirFields() {
		assert_eq!(makeDate(&[("year", "2026")]), Some((2026, None, None)));
		assert_eq!(makeDate(&[("year", "2026"), ("month", "jan"), ("day", "5")]), Some((2026, Some(1), Some(5))));
		assert_eq!(makeDate(&[("year", "2026"), ("month", "September~1")]), Some((2026, None, None)));
		assert_eq!(makeDate(&[("year", "in press")]), None);
		assert_eq!(makeDate(&[("year", "c. 1850")]), None);
	}

	#[test]
	fn theDateFieldTakesPrecedence() {
		assert_eq!(makeDate(&[("date", "2024-02-29"), ("year", "2026")]), Some((2024, Some(2), Some(29))));
		for bad in ["2026-02-29", "2026-13", "2026/2027", "2026-01-01-01", "26"] {
			assert_eq!(makeDate(&[("date", bad), ("year", "2026")]), None, "{bad}");
		}
	}
}


// --------------------------------------------------------------------------------------------- //
