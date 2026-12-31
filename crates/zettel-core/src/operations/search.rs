//! Lookup by key and text search. Nothing is changed.

use serde::{Deserialize, Serialize};

use super::shared::{firstLast, fold, lastFirst, plain, valueText};
use crate::model::Expansion;
use crate::{Bibliography, Entry, FieldValue};

/// One condition on an entry.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct Term {
	pub text: String,
	/// The field to look in; without it, the citation key and every field.
	pub field: Option<String>,
}

/// A search: an entry matches if it meets every term and has the type, if one is given.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct SearchOptions {
	pub terms: Vec<Term>,
	/// An entry type, compared ignoring ASCII case.
	pub entryType: Option<String>,
	/// The whole value, or one whole name, must equal the text.
	pub exact: bool,
	/// Without it, case and diacritics are ignored. TeX accents and braces are ignored in both cases.
	pub caseSensitive: bool,
}

/// The strings in which a value can be found. A person is found as `Family, Given` and as `Given Family`.
fn forms(bibliography: &Bibliography, value: &FieldValue, total: &mut Expansion) -> Vec<String> {
	match value {
		FieldValue::Names(list) => {
			let join = |spell: fn(&crate::Person) -> String| list.names().iter().map(spell).collect::<Vec<_>>().join(" and ");
			let mut forms = vec![join(lastFirst), join(firstLast)];
			forms.extend(list.names().iter().map(lastFirst));
			forms.extend(list.names().iter().map(firstLast));
			forms
		}
		_ => vec![valueText(bibliography, value, total)],
	}
}

/// The positions of the matching entries, in their order.
pub fn search(bibliography: &Bibliography, options: &SearchOptions) -> Vec<usize> {
	let normalise = if options.caseSensitive { plain } else { fold };
	let queries: Vec<String> = options.terms.iter().map(|t| normalise(&t.text)).collect();
	let mut total = Expansion::default();
	let mut matches = |entry: &Entry| {
		if let Some(kind) = &options.entryType
			&& !entry.entryType().asStr().eq_ignore_ascii_case(kind)
		{
			return false;
		}
		options.terms.iter().zip(&queries).all(|(term, query)| {
			let found = |text: &str| {
				let text = normalise(text);
				if options.exact { text == *query } else { text.contains(query.as_str()) }
			};
			let values: Vec<&FieldValue> = match &term.field {
				Some(name) => entry.get(name).into_iter().collect(),
				None if found(entry.key().asStr()) => return true,
				None => entry.fields().iter().map(|(_, v)| v).collect(),
			};
			values.into_iter().any(|v| forms(bibliography, v, &mut total).iter().any(|f| found(f)))
		})
	};
	bibliography.entries().iter().enumerate().filter(|(_, e)| matches(e)).map(|(i, _)| i).collect()
}
