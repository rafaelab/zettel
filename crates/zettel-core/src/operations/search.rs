//! Searching the entries for text.
//! Nothing is changed.
//!
//! [`search()`](search()) takes [`SearchOptions`], made of [`Term`]s and an optional entry type, and returns the positions of the entries that match all of them.
//! To fetch one entry by its key, use [`Bibliography::get`](crate::Bibliography::get) instead.

use serde::{Deserialize, Serialize};

use super::shared::{formatFirstLast, fold, formatLastFirst, decodePlain, getValueText};
use crate::model::Expansion;
use crate::{Bibliography, Entry, FieldValue};


// --------------------------------------------------------------------------------------------- //
//                                             search                                            //
// --------------------------------------------------------------------------------------------- //


/// One condition on an entry.
///
/// `text` is the string to find, normalised as [`SearchOptions::caseSensitive`] says.
/// `field` is the field to look in; without it, the citation key and every field are searched.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct Term {
	pub text: String,
	pub field: Option<String>,
}


// --------------------------------------------------------------------------------------------- //
//
/// A search: an entry matches if it meets every term and has the type, if one is given.
///
/// # Fields
/// - `terms`: the conditions, all of which an entry must meet.
/// - `entryType`: an entry type, compared ignoring ASCII case.
/// - `exact`: the whole value, or one whole name, must equal the text.
/// - `caseSensitive`: without it, case and diacritics are ignored.
///   TeX accents and braces are ignored in both cases.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct SearchOptions {
	pub terms: Vec<Term>,
	pub entryType: Option<String>,
	pub exact: bool,
	pub caseSensitive: bool,
}


// --------------------------------------------------------------------------------------------- //
//
/// The positions of the matching entries, in their order.
///
/// Each term is normalised with `fold`, or with `decodePlain` when `caseSensitive` is set, and then matched as a whole or as a part of each value, as `exact` says.
/// A term without a field matches the key alone, or otherwise any field.
///
/// # Inputs
/// - `bibliography`: the bibliography to search.
/// - `options`: the terms, the entry type and the matching rules.
///
/// # Output
/// Returns the positions of the entries that meet every term and have the entry type, if one is given.
pub fn search(bibliography: &Bibliography, options: &SearchOptions) -> Vec<usize> {
	let normalise = if options.caseSensitive { decodePlain } else { fold };
	let queries: Vec<String> = options.terms.iter().map(|t| normalise(&t.text)).collect();
	let mut total = Expansion::default();
	let mut matches = |entry: &Entry| {
		if let Some(kind) = &options.entryType
			&& ! entry.getEntryType().getStr().eq_ignore_ascii_case(kind)
		{
			return false;
		}
		return options.terms.iter().zip(&queries).all(|(term, query)| {
			let found = |text: &str| {
				let text = normalise(text);
				return if options.exact { text == *query } else { text.contains(query.as_str()) };
			};
			let values: Vec<&FieldValue> = match &term.field {
				Some(name) => entry.get(name).into_iter().collect(),
				// A key that matches satisfies a term without a field, and the fields need not be read.
				None if found(entry.getKey().getStr()) => return true,
				None => entry.getFields().iter().map(|(_, v)| v).collect(),
			};
			return values.into_iter().any(|v| _getForms(bibliography, v, &mut total).iter().any(|f| found(f)));
		});
	};
	return bibliography.getEntries().iter().enumerate().filter(|(_, e)| matches(e)).map(|(i, _)| i).collect();
}


/// The strings in which a value can be found.
/// A person is found as `Family, Given` and as `Given Family`.
///
/// A list of names is also found as a whole, joined by ` and `, in each of the two spellings.
///
/// # Inputs
/// - `bibliography`: the bibliography that expands macros in the value.
/// - `value`: the field value to search.
/// - `total`: the expansion budget shared by the values of one search.
///
/// # Output
/// Returns every spelling of `value` that a term may match.
/// A value that is not a name list gives its text, as [`getValueText`] gives it.
fn _getForms(bibliography: &Bibliography, value: &FieldValue, total: &mut Expansion) -> Vec<String> {
	return match value {
		FieldValue::Names(list) => {
			let join = |spell: fn(&crate::Person) -> String| list.getNames().iter().map(spell).collect::<Vec<_>>().join(" and ");
			let mut forms = vec![join(formatLastFirst), join(formatFirstLast)];
			forms.extend(list.getNames().iter().map(formatLastFirst));
			forms.extend(list.getNames().iter().map(formatFirstLast));
			forms
		}
		_ => vec![getValueText(bibliography, value, total)],
	};
}


// --------------------------------------------------------------------------------------------- //
