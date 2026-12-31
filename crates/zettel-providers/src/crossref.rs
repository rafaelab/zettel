//! Crossref works, ported from `src/dataSources/crossref.jl`.

use serde_json::Value;
use zettel_core::{Entry, Parsed, Person, Severity};

use crate::ProviderError;
use crate::record::{Draft, Object, Report, array, literal, personal, prose, scalar};

/// Crossref types with their BibTeX entry types.
const typeMap: [(&str, &str); 14] = [("journal-article", "article"), ("book", "book"), ("book-chapter", "inbook"), ("edited-book", "book"), ("monograph", "book"), ("proceedings-article", "inproceedings"), ("proceedings", "proceedings"), ("report", "techreport"), ("dissertation", "phdthesis"), ("dataset", "misc"), ("posted-content", "misc"), ("reference-entry", "misc"), ("other", "misc"), ("code", "misc")];

/// The BibTeX type of a record.
///
/// # Inputs
/// - `message`: the Crossref work.
/// - `report`: receives the diagnostics.
///
/// # Output
/// Returns the type, which is `misc` for a missing or unknown Crossref type.
fn entryTypeOf(message: &Object, report: &mut Report) -> &'static str {
	let Some(kind) = scalar(message.get("type")) else {
		report.add(Severity::Warning, "provider.unknownType", "type", "the record has no type: `misc` is used");
		return "misc";
	};
	match typeMap.iter().find(|(name, _)| *name == kind) {
		Some(&(_, entryType)) => {
			if entryType == "misc" && kind != "other" {
				report.add(Severity::Info, "provider.typeAsMisc", "type", format!("BibTeX has no type for {kind:?}: `misc` is used"));
			}
			entryType
		}
		None => {
			report.add(Severity::Warning, "provider.unknownType", "type", format!("unknown type {kind:?}: `misc` is used"));
			"misc"
		}
	}
}

/// The persons of a Crossref contributor list. A member `name` is an organisation.
///
/// # Inputs
/// - `message`: the Crossref work.
/// - `role`: `author`, `editor`, or `translator`.
/// - `report`: receives the diagnostics.
///
/// # Output
/// Returns the persons, in order.
fn people(message: &Object, role: &str, report: &mut Report) -> Vec<Person> {
	let mut found = Vec::new();
	for item in array(message, role) {
		let mut part = |name: &str| prose(item.get(name), role, report);
		let (name, family, given, suffix) = (part("name"), part("family"), part("given"), part("suffix"));
		let person = if let Some(name) = name {
			literal(name, role, report)
		} else if let Some(family) = family {
			personal(family, given, suffix, role, report)
		} else if let Some(given) = given {
			report.add(Severity::Warning, "provider.literalName", role, format!("{given:?} has no family name: it is kept as a literal name"));
			literal(given, role, report)
		} else {
			report.add(Severity::Warning, "provider.invalidName", role, "a contributor without a name is skipped");
			None
		};
		found.extend(person);
	}
	found
}

/// The publication year: that of the first of `published`, `published-print`, `published-online`, and `issued` that has one.
///
/// # Inputs
/// - `message`: the Crossref work.
///
/// # Output
/// Returns the year, or `None` when no date has a number for it.
fn year(message: &Object) -> Option<String> {
	["published", "published-print", "published-online", "issued"].iter().find_map(|key| {
		let first = message.get(*key)?.get("date-parts")?.get(0)?.get(0)?;
		// An unknown date is `[[null]]`.
		scalar(Some(first)).filter(|y| y.bytes().all(|b| b.is_ascii_digit()))
	})
}

/// Reads a response of the Crossref works endpoint.
///
/// # Inputs
/// - `document`: the JSON of the response.
///
/// # Output
/// Returns the entry and its diagnostics.
///
/// # Errors
/// Returns [`ProviderError::MissingObject`] when there is no `message` object.
pub(crate) fn parse(document: &Value) -> Result<Parsed<Entry>, ProviderError> {
	let message = document.get("message").and_then(Value::as_object).ok_or(ProviderError::MissingObject("message"))?;

	let mut report = Report::default();
	let entryType = entryTypeOf(message, &mut report);
	let mut draft = Draft::new(entryType, report);

	for role in ["author", "editor", "translator"] {
		let found = people(message, role, &mut draft.report);
		draft.people(role, found);
	}
	draft.first("title", array(message, "title"));
	let container = match entryType {
		"inproceedings" | "proceedings" | "inbook" => "booktitle",
		"book" => "series",
		_ => "journal",
	};
	draft.first(container, array(message, "container-title"));
	for (field, member) in [("publisher", "publisher"), ("year", ""), ("volume", "volume"), ("number", "issue"), ("pages", "page")] {
		let value = if field == "year" { year(message) } else { prose(message.get(member), field, &mut draft.report) };
		draft.text(field, value);
	}
	// Identifiers are verbatim: nothing is decoded in them.
	draft.text("doi", scalar(message.get("DOI")));
	draft.text("url", scalar(message.get("URL")));
	draft.first("isbn", array(message, "ISBN"));

	if scalar(message.get("article-number")).is_some() {
		let severity = if draft.has("pages") { Severity::Info } else { Severity::Warning };
		draft.report.add(severity, "provider.dropped", "pages", "the member `article-number` of the record is not imported");
	}
	draft.report.dropped(message, &["subtitle", "abstract", "ISSN", "chair"]);

	draft.finish()
}
