//! Putting the entries of a bibliography in order.
//!
//! [`sort()`](sort()) sorts in place by the criteria in [`SortOptions`], by default the citation key.
//! The sort is stable: entries that compare as equal keep their order.
//! An entry named by the `crossref` field of another stays after it, because classic BibTeX requires that.

use std::cmp::Ordering;

use serde::{Deserialize, Serialize};

use super::shared::{getFieldText, fold, buildInfo, getSurname, buildWarning};
use crate::formats::bibtex::moveParentsLast;
use crate::model::Expansion;
use crate::{Bibliography, Diagnostic, Entry, FieldValue};


// --------------------------------------------------------------------------------------------- //
//                                            sorting                                            //
// --------------------------------------------------------------------------------------------- //


/// What to sort by.
///
/// `by` lists the criteria, the most significant first: `key`, `type`, `year`, `author`, or the name of any other field.
/// `year` uses the date of the entry, month and day included.
/// `key` is the citation key, not the field of that name.
/// `descending` reverses the order, and entries that lack a criterion stay last.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct SortOptions {
	pub by: Vec<String>,
	pub descending: bool,
}


impl Default for SortOptions {
	fn default() -> Self {
		return Self { by: vec!["key".to_owned()], descending: false };
	}
}


// --------------------------------------------------------------------------------------------- //
//
/// One criterion of one entry.
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
enum SortKey {
	Date(i32, Option<u8>, Option<u8>),
	/// Runs of digits and of other characters.
	Text(Vec<Run>, String),
}


/// One run of digits or of other characters in a sorted text.
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Run {
	/// Number of digits without leading zeros, then the digits.
	Number(usize, String),
	Other(String),
}


// --------------------------------------------------------------------------------------------- //
//
/// Sorts the entries.
/// Equal entries keep their order, and a `crossref` parent stays after its children, as classic BibTeX requires.
///
/// The entries are sorted by the criteria in turn, and then any parent named by `crossref` is moved after its children.
///
/// # Inputs
/// - `bibliography`: bibliography to sort in place.
/// - `options`: the criteria and the direction.
///
/// # Output
/// Returns a warning for each criterion that no entry has, and an information message when a parent was moved.
pub fn sort(bibliography: &mut Bibliography, options: &SortOptions) -> Vec<Diagnostic> {
	let mut total = Expansion::default();
	let keys: Vec<Vec<Option<SortKey>>> = bibliography.getEntries().iter().map(|entry| options.by.iter().map(|c| _buildSortKey(bibliography, entry, c, &mut total)).collect()).collect();
	// Most likely a misspelt name.
	let mut diagnostics: Vec<Diagnostic> = options.by.iter().enumerate().filter(|&(n, _)| ! keys.is_empty() && keys.iter().all(|k| k[n].is_none())).map(|(_, c)| buildWarning("sort.unusedCriterion", format!("no entry has {c:?}"))).collect();
	let mut order: Vec<usize> = (0 .. keys.len()).collect();
	order.sort_by(|&a, &b| {
		keys[a]
			.iter()
			.zip(&keys[b])
			.map(|pair| match pair {
				(Some(x), Some(y)) if options.descending => y.cmp(x),
				(Some(x), Some(y)) => x.cmp(y),
				(Some(_), None) => Ordering::Less,
				(None, Some(_)) => Ordering::Greater,
				(None, None) => Ordering::Equal,
			})
			.find(|o| o.is_ne())
			.unwrap_or(Ordering::Equal)
	});
	_reorderInPlace(bibliography, &order);
	let order = moveParentsLast(bibliography);
	if order.iter().enumerate().any(|(i, &j)| i != j) {
		_reorderInPlace(bibliography, &order);
		diagnostics.push(buildInfo("sort.parentAfterChild", "entries named by `crossref` are placed after the entries that name them"));
	}
	return diagnostics;
}


/// The sort key of `entry` for one criterion.
///
/// `key` and `type` sort by their text, and `year` by the date.
/// A name field sorts by the surname and given name of each name in turn.
/// Any other field sorts by its text, and a blank value counts as missing.
///
/// # Inputs
/// - `bibliography`: bibliography that holds the macros of the fields.
/// - `entry`: the entry to read.
/// - `criterion`: the name of the criterion, as in [`SortOptions::by`].
/// - `total`: expansion state passed on to [`getFieldText`].
///
/// # Output
/// Returns `Some` with the key, or `None` when the entry lacks the criterion or its value is empty.
fn _buildSortKey(bibliography: &Bibliography, entry: &Entry, criterion: &str, total: &mut Expansion) -> Option<SortKey> {
	return match criterion.to_ascii_lowercase().as_str() {
		"key" => Some(_buildNaturalKey(entry.getKey().getStr())),
		"type" => Some(_buildNaturalKey(entry.getEntryType().getStr())),
		"year" => entry.getDate().map(|d| SortKey::Date(d.getYear(), d.getMonth(), d.getDay())),
		_ => match entry.get(criterion)? {
			FieldValue::Names(list) => {
				let names: Vec<String> = list
					.getNames()
					.iter()
					.map(|p| {
						let given = match p {
							crate::Person::Personal(n) => n.getGiven().unwrap_or(""),
							crate::Person::Literal(_) => "",
						};
						// The separators sort before every letter.
						return format!("{}\u{1}{given}", getSurname(p));
					})
					.collect();
				(! names.is_empty()).then(|| _buildNaturalKey(&names.join("\u{2}")))
			}
			_ => getFieldText(bibliography, entry, criterion, total).filter(|t| ! t.trim().is_empty()).map(|t| _buildNaturalKey(&t)),
		},
	};
}


/// Text ordered ignoring case and diacritics, with numbers by value.
///
/// The original text is kept after the runs, so that texts that fold alike still have a fixed order.
///
/// # Inputs
/// - `text`: the text to sort by.
///
/// # Output
/// Returns a [`SortKey::Text`] of the runs of folded text, and the original text.
fn _buildNaturalKey(text: &str) -> SortKey {
	let folded = fold(text);
	let mut runs = Vec::new();
	let mut rest = folded.as_str();
	while let Some(first) = rest.chars().next() {
		let digits = first.is_ascii_digit();
		let end = rest.find(|c: char| c.is_ascii_digit() != digits).unwrap_or(rest.len());
		let (run, tail) = rest.split_at(end);
		runs.push(if digits {
			let number = run.trim_start_matches('0');
			Run::Number(number.len(), number.to_owned())
		} else {
			Run::Other(run.to_owned())
		});
		rest = tail;
	}
	return SortKey::Text(runs, text.to_owned());
}


/// Puts the entry at position `order[i]` at position `i`.
///
/// `order` must be a permutation of the positions.
/// An entry that `order` does not name is dropped; one named twice appears once.
///
/// # Inputs
/// - `bibliography`: bibliography to reorder in place.
/// - `order`: the old position of the entry for each new position.
fn _reorderInPlace(bibliography: &mut Bibliography, order: &[usize]) {
	let entries = std::mem::take(bibliography.getEntriesMut());
	let mut slots: Vec<Option<Entry>> = entries.into_iter().map(Some).collect();
	let sorted = order.iter().filter_map(|&i| slots[i].take()).collect();
	*bibliography.getEntriesMut() = sorted;
}


// --------------------------------------------------------------------------------------------- //
