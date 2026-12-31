//! Crossref works, ported from `src/dataSources/crossref.jl`.

use serde_json::Value;
use zettel_core::{Entry, Parsed, Person, Severity};

use crate::ProviderError;
use crate::record::{Draft, Object, Report, getArray, buildLiteral, buildPersonal, getProse, getScalar};


// --------------------------------------------------------------------------------------------- //
//
/// Crossref types with their BibTeX entry types.
const typeMap: [(&str, &str); 14] = [("journal-article", "article"), ("book", "book"), ("book-chapter", "inbook"), ("edited-book", "book"), ("monograph", "book"), ("proceedings-article", "inproceedings"), ("proceedings", "proceedings"), ("report", "techreport"), ("dissertation", "phdthesis"), ("dataset", "misc"), ("posted-content", "misc"), ("reference-entry", "misc"), ("other", "misc"), ("code", "misc")];


// --------------------------------------------------------------------------------------------- //
//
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
	let entryType = _getEntryType(message, &mut report);
	let mut draft = Draft::new(entryType, report);

	for role in ["author", "editor", "translator"] {
		let found = _getPeople(message, role, &mut draft.report);
		draft.addPeople(role, found);
	}
	draft.addFirst("title", getArray(message, "title"));
	let container = match entryType {
		"inproceedings" | "proceedings" | "inbook" => "booktitle",
		"book" => "series",
		_ => "journal",
	};
	draft.addFirst(container, getArray(message, "container-title"));
	for (field, member) in [("publisher", "publisher"), ("year", ""), ("volume", "volume"), ("number", "issue"), ("eid", "article-number"), ("pages", "page")] {
		let value = if field == "year" { _getYear(message) } else { getProse(message.get(member), field, &mut draft.report) };
		draft.addText(field, value);
	}
	// Identifiers are verbatim: nothing is decoded in them.
	draft.addText("doi", getScalar(message.get("DOI")));
	draft.addText("url", getScalar(message.get("URL")));
	draft.addFirst("isbn", getArray(message, "ISBN"));

	// A journal may have a print and an electronic ISSN: both are kept.
	let issns = getArray(message, "ISSN").iter().filter_map(|v| getScalar(Some(v))).collect::<Vec<_>>();
	draft.addText("issn", (! issns.is_empty()).then(|| issns.join(", ")));
	draft.addRemaining(message, &["type", "title", "container-title", "issue", "article-number", "page", "published", "published-print", "published-online", "issued", "DOI", "URL", "ISBN", "ISSN"]);

	return draft.finish();
}


/// Gets the BibTeX type of a record.
///
/// # Inputs
/// - `message`: the Crossref work.
/// - `report`: receives the diagnostics.
///
/// # Output
/// Returns the type, which is `misc` for a missing or unknown Crossref type.
fn _getEntryType(message: &Object, report: &mut Report) -> &'static str {
	let Some(kind) = getScalar(message.get("type")) else {
		report.add(Severity::Warning, "provider.unknownType", "type", "the record has no type: `misc` is used");
		return "misc";
	};
	let Some(&(_, entryType)) = typeMap.iter().find(|(name, _)| *name == kind) else {
		report.add(Severity::Warning, "provider.unknownType", "type", format!("unknown type {kind:?}: `misc` is used"));
		return "misc";
	};

	if entryType == "misc" && kind != "other" {
		report.add(Severity::Info, "provider.typeAsMisc", "type", format!("BibTeX has no type for {kind:?}: `misc` is used"));
	}
	return entryType;
}


/// Gets the persons of a Crossref contributor list.
///
/// A member `name` is an organisation.
///
/// # Inputs
/// - `message`: the Crossref work.
/// - `role`: `author`, `editor`, or `translator`.
/// - `report`: receives the diagnostics.
///
/// # Output
/// Returns the persons, in order.
fn _getPeople(message: &Object, role: &str, report: &mut Report) -> Vec<Person> {
	let mut found = Vec::new();
	for item in getArray(message, role) {
		let mut part = |name: &str| getProse(item.get(name), role, report);
		let (name, family, given, suffix) = (part("name"), part("family"), part("given"), part("suffix"));
		let person = if let Some(name) = name {
			buildLiteral(name, role, report)
		} else if let Some(family) = family {
			buildPersonal(family, given, suffix, role, report)
		} else if let Some(given) = given {
			report.add(Severity::Warning, "provider.literalName", role, format!("{given:?} has no family name: it is kept as a literal name"));
			buildLiteral(given, role, report)
		} else {
			report.add(Severity::Warning, "provider.invalidName", role, "a contributor without a name is skipped");
			None
		};
		found.extend(person);
	}
	return found;
}


/// Gets the publication year: that of the first of `published`, `published-print`, `published-online`, and `issued` that has one.
///
/// # Inputs
/// - `message`: the Crossref work.
///
/// # Output
/// Returns the year, or `None` when no date has a number for it.
fn _getYear(message: &Object) -> Option<String> {
	return ["published", "published-print", "published-online", "issued"].iter().find_map(|key| {
		let first = message.get(*key)?.get("date-parts")?.get(0)?.get(0)?;
		// An unknown date is `[[null]]`.
		return getScalar(Some(first)).filter(|y| y.bytes().all(|b| b.is_ascii_digit()));
	});
}


// --------------------------------------------------------------------------------------------- //
