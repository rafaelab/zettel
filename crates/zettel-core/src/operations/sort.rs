//! Stable sorting of the entries.

use std::cmp::Ordering;

use serde::{Deserialize, Serialize};

use super::shared::{fieldText, fold, info, surname, warning};
use crate::formats::bibtex::parentsLast;
use crate::model::Expansion;
use crate::{Bibliography, Diagnostic, Entry, FieldValue};

/// What to sort by.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct SortOptions {
	/// Criteria, the most significant first: `key`, `type`, `year`, `author`, or the name of any other field. `year` uses the date of the entry, month and day included. `key` is the citation key, not the field of that name.
	pub by: Vec<String>,
	/// Reverses the order. Entries that lack a criterion stay last.
	pub descending: bool,
}

impl Default for SortOptions {
	fn default() -> Self {
		Self { by: vec!["key".to_owned()], descending: false }
	}
}

/// One criterion of one entry.
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
enum SortKey {
	Date(i32, Option<u8>, Option<u8>),
	/// Runs of digits and of other characters.
	Text(Vec<Run>, String),
}

#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Run {
	/// Number of digits without leading zeros, then the digits.
	Number(usize, String),
	Other(String),
}

/// Text ordered ignoring case and diacritics, with numbers by value.
fn natural(text: &str) -> SortKey {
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
	SortKey::Text(runs, text.to_owned())
}

fn sortKey(bibliography: &Bibliography, entry: &Entry, criterion: &str, total: &mut Expansion) -> Option<SortKey> {
	match criterion.to_ascii_lowercase().as_str() {
		"key" => Some(natural(entry.key().asStr())),
		"type" => Some(natural(entry.entryType().asStr())),
		"year" => entry.date().map(|d| SortKey::Date(d.year(), d.month(), d.day())),
		_ => match entry.get(criterion)? {
			FieldValue::Names(list) => {
				let names: Vec<String> = list
					.names()
					.iter()
					.map(|p| {
						let given = match p {
							crate::Person::Personal(n) => n.given().unwrap_or(""),
							crate::Person::Literal(_) => "",
						};
						// The separators sort before every letter.
						format!("{}\u{1}{given}", surname(p))
					})
					.collect();
				(!names.is_empty()).then(|| natural(&names.join("\u{2}")))
			}
			_ => fieldText(bibliography, entry, criterion, total).filter(|t| !t.trim().is_empty()).map(|t| natural(&t)),
		},
	}
}

/// Sorts the entries. Equal entries keep their order, and a `crossref` parent stays after its children, as classic BibTeX requires.
pub fn sort(bibliography: &mut Bibliography, options: &SortOptions) -> Vec<Diagnostic> {
	let mut total = Expansion::default();
	let keys: Vec<Vec<Option<SortKey>>> = bibliography.entries().iter().map(|entry| options.by.iter().map(|c| sortKey(bibliography, entry, c, &mut total)).collect()).collect();
	// Most likely a misspelt name.
	let mut diagnostics: Vec<Diagnostic> = options
		.by
		.iter()
		.enumerate()
		.filter(|&(n, _)| !keys.is_empty() && keys.iter().all(|k| k[n].is_none()))
		.map(|(_, c)| warning("sort.unusedCriterion", format!("no entry has {c:?}")))
		.collect();
	let mut order: Vec<usize> = (0..keys.len()).collect();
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
	reorder(bibliography, &order);
	let order = parentsLast(bibliography);
	if order.iter().enumerate().any(|(i, &j)| i != j) {
		reorder(bibliography, &order);
		diagnostics.push(info("sort.parentAfterChild", "entries named by `crossref` are placed after the entries that name them"));
	}
	diagnostics
}

/// Puts the entry at position `order[i]` at position `i`; `order` is a permutation.
fn reorder(bibliography: &mut Bibliography, order: &[usize]) {
	let entries = std::mem::take(bibliography.entriesMut());
	let mut slots: Vec<Option<Entry>> = entries.into_iter().map(Some).collect();
	let sorted = order.iter().filter_map(|&i| slots[i].take()).collect();
	*bibliography.entriesMut() = sorted;
}
