//! DataCite DOIs, ported from `src/dataSources/datacite.jl`.

use serde_json::Value;
use zettel_core::{Entry, Parsed, Person, Severity};

use crate::ProviderError;
use crate::record::{Draft, Object, Report, array, literal, parsedName, personal, prose, scalar};

/// DataCite general resource types, in lower case, with their BibTeX entry types.
const typeMap: [(&str, &str); 11] = [("journalarticle", "article"), ("book", "book"), ("bookchapter", "inbook"), ("conferencepaper", "inproceedings"), ("conferenceproceeding", "proceedings"), ("dissertation", "phdthesis"), ("report", "techreport"), ("dataset", "misc"), ("software", "misc"), ("text", "misc"), ("other", "misc")];

/// The BibTeX type of a record.
///
/// # Inputs
/// - `attributes`: `data.attributes` of the record.
/// - `report`: receives the diagnostics.
///
/// # Output
/// Returns the type, which is `misc` for a missing or unknown resource type.
fn entryTypeOf(attributes: &Object, report: &mut Report) -> &'static str {
	let Some(kind) = scalar(attributes.get("types").and_then(|t| t.get("resourceTypeGeneral"))) else {
		report.add(Severity::Warning, "provider.unknownType", "type", "the record has no resource type: `misc` is used");
		return "misc";
	};
	let folded = kind.replace(char::is_whitespace, "").to_ascii_lowercase();
	match typeMap.iter().find(|(name, _)| *name == folded) {
		Some(&(_, entryType)) => {
			if entryType == "misc" && folded != "other" {
				report.add(Severity::Info, "provider.typeAsMisc", "type", format!("BibTeX has no type for {kind:?}: `misc` is used"));
			}
			entryType
		}
		None => {
			report.add(Severity::Warning, "provider.unknownType", "type", format!("unknown resource type {kind:?}: `misc` is used"));
			"misc"
		}
	}
}

/// One creator of a record.
///
/// An organisation, by `nameType`, is a literal name. Otherwise `familyName` and `givenName` are used. A bare `name` is split only when it has a comma or is said to be personal.
///
/// # Inputs
/// - `creator`: the creator object.
/// - `report`: receives the diagnostics.
///
/// # Output
/// Returns the person, or `None` when no name can be made.
fn creatorOf(creator: &Value, report: &mut Report) -> Option<Person> {
	let mut part = |name: &str| prose(creator.get(name), "author", report);
	let (name, family, given) = (part("name"), part("familyName"), part("givenName"));
	let nameType = scalar(creator.get("nameType"));
	let isPersonal = nameType.as_deref() == Some("Personal");

	if nameType.as_deref() == Some("Organizational")
		&& let Some(name) = name.clone()
	{
		return literal(name, "author", report);
	}
	if let Some(family) = family {
		return personal(family, given, None, "author", report);
	}
	match name.or(given) {
		Some(name) if isPersonal || name.contains(',') => parsedName(name, "author", report),
		Some(name) => {
			report.add(Severity::Info, "provider.literalName", "author", format!("{name:?} is not said to be a person: it is kept as a literal name"));
			literal(name, "author", report)
		}
		None => {
			report.add(Severity::Warning, "provider.invalidName", "author", "a creator without a name is skipped");
			None
		}
	}
}

/// The first run of four ASCII digits in `text`.
///
/// # Inputs
/// - `text`: a date.
///
/// # Output
/// Returns the digits, or `None` when there is no such run.
fn fourDigits(text: &str) -> Option<String> {
	text.as_bytes().windows(4).find(|w| w.iter().all(u8::is_ascii_digit)).map(|w| w.iter().map(|&b| char::from(b)).collect())
}

/// The publication year: `publicationYear`, or else the year of a date, preferring the one of type `Issued`.
///
/// # Inputs
/// - `attributes`: `data.attributes` of the record.
/// - `report`: receives the diagnostics.
///
/// # Output
/// Returns the year, or `None` when the record has no date.
fn year(attributes: &Object, report: &mut Report) -> Option<String> {
	if let Some(year) = scalar(attributes.get("publicationYear")) {
		return Some(year);
	}
	let dates = array(attributes, "dates");
	let issued = dates.iter().filter(|d| d.get("dateType").and_then(Value::as_str) == Some("Issued"));
	let (year, kind) = issued.chain(dates).find_map(|d| Some((fourDigits(d.get("date")?.as_str()?)?, scalar(d.get("dateType")))))?;
	let kind = kind.unwrap_or_else(|| "unknown".to_owned());
	report.add(Severity::Warning, "provider.yearFromDate", "year", format!("there is no publication year: it is taken from a date of type {kind:?}"));
	Some(year)
}

/// Reads a response of the DataCite DOIs endpoint.
///
/// # Inputs
/// - `document`: the JSON of the response.
///
/// # Output
/// Returns the entry and its diagnostics.
///
/// # Errors
/// Returns [`ProviderError::MissingObject`] when there is no `data.attributes` object.
pub(crate) fn parse(document: &Value) -> Result<Parsed<Entry>, ProviderError> {
	let data = document.get("data").and_then(Value::as_object).ok_or(ProviderError::MissingObject("data"))?;
	let attributes = data.get("attributes").and_then(Value::as_object).ok_or(ProviderError::MissingObject("data.attributes"))?;

	let mut report = Report::default();
	let entryType = entryTypeOf(attributes, &mut report);
	let mut draft = Draft::new(entryType, report);

	let authors = array(attributes, "creators").iter().filter_map(|c| creatorOf(c, &mut draft.report)).collect();
	draft.people("author", authors);

	let titles: Vec<Value> = array(attributes, "titles").iter().filter_map(|t| t.get("title").cloned()).collect();
	draft.first("title", &titles);

	let empty = Object::new();
	let container = attributes.get("container").and_then(Value::as_object).unwrap_or(&empty);
	let containerField = match entryType {
		"article" => "journal",
		"book" => "series",
		_ => "booktitle",
	};
	let containerTitle = prose(container.get("title"), containerField, &mut draft.report);
	draft.text(containerField, containerTitle);

	// Since schema 4.5 the publisher may be an object.
	let publisher = attributes.get("publisher").map(|p| p.get("name").unwrap_or(p));
	let publisher = prose(publisher, "publisher", &mut draft.report);
	draft.text("publisher", publisher);

	let year = year(attributes, &mut draft.report);
	draft.text("year", year);

	for (field, member) in [("volume", "volume"), ("number", "issue")] {
		let value = prose(container.get(member), field, &mut draft.report);
		draft.text(field, value);
	}
	let firstPage = scalar(container.get("firstPage"));
	let lastPage = scalar(container.get("lastPage"));
	if firstPage.is_none() && lastPage.is_some() {
		draft.report.add(Severity::Info, "provider.dropped", "pages", "a last page without a first page is not imported");
	}
	draft.text("pages", firstPage.map(|first| lastPage.map_or(first.clone(), |last| format!("{first}-{last}"))));

	draft.text("doi", scalar(attributes.get("doi")));
	draft.text("url", scalar(attributes.get("url")));

	let mut isbns = array(attributes, "identifiers").iter().filter(|i| scalar(i.get("identifierType")).is_some_and(|t| t.eq_ignore_ascii_case("isbn"))).filter_map(|i| scalar(i.get("identifier")));
	let isbn = isbns.next();
	if isbns.next().is_some() {
		draft.report.add(Severity::Info, "provider.extraValues", "isbn", "further ISBNs are not imported");
	}
	draft.text("isbn", isbn);

	draft.report.dropped(attributes, &["contributors", "descriptions", "relatedIdentifiers", "relatedItems", "subjects", "version", "language", "rightsList"]);

	draft.finish()
}
