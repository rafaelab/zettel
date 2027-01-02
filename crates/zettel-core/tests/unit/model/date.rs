//! Tests of `src/model/date.rs` that need its private items: a child module of it, compiled with the crate.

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


// --------------------------------------------------------------------------------------------- //
