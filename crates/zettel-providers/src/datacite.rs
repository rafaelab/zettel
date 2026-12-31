//! DataCite DOIs, ported from `src/dataSources/datacite.jl`.

use serde_json::Value;
use zettel_core::{Entry, Parsed, Person, Severity};

use crate::ProviderError;
use crate::record::{Draft, Object, Report, getArray, buildLiteral, parsedName, buildPersonal, getProse, getScalar};


// --------------------------------------------------------------------------------------------- //
//
/// DataCite general resource types, in lower case, with their BibTeX entry types.
const typeMap: [(&str, &str); 11] = [("journalarticle", "article"), ("book", "book"), ("bookchapter", "inbook"), ("conferencepaper", "inproceedings"), ("conferenceproceeding", "proceedings"), ("dissertation", "phdthesis"), ("report", "techreport"), ("dataset", "misc"), ("software", "misc"), ("text", "misc"), ("other", "misc")];


// --------------------------------------------------------------------------------------------- //
//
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
	let entryType = _getEntryType(attributes, &mut report);
	let mut draft = Draft::new(entryType, report);

	let authors = getArray(attributes, "creators").iter().filter_map(|c| _buildCreator(c, &mut draft.report)).collect();
	draft.addPeople("author", authors);

	let titles: Vec<Value> = getArray(attributes, "titles").iter().filter_map(|t| t.get("title").cloned()).collect();
	draft.addFirst("title", &titles);

	let empty = Object::new();
	let container = attributes.get("container").and_then(Value::as_object).unwrap_or(&empty);
	let containerField = match entryType {
		"article" => "journal",
		"book" => "series",
		_ => "booktitle",
	};
	let containerTitle = getProse(container.get("title"), containerField, &mut draft.report);
	draft.addText(containerField, containerTitle);

	// Since schema 4.5 the publisher may be an object.
	let publisher = attributes.get("publisher").map(|p| p.get("name").unwrap_or(p));
	let publisher = getProse(publisher, "publisher", &mut draft.report);
	draft.addText("publisher", publisher);

	let year = _getYear(attributes, &mut draft.report);
	draft.addText("year", year);

	for (field, member) in [("volume", "volume"), ("number", "issue")] {
		let value = getProse(container.get(member), field, &mut draft.report);
		draft.addText(field, value);
	}
	let firstPage = getScalar(container.get("firstPage"));
	let lastPage = getScalar(container.get("lastPage"));
	if firstPage.is_none() && lastPage.is_some() {
		draft.report.add(Severity::Info, "provider.dropped", "pages", "a last page without a first page is not imported");
	}
	draft.addText("pages", firstPage.map(|first| lastPage.map_or(first.clone(), |last| format!("{first}-{last}"))));

	draft.addText("doi", getScalar(attributes.get("doi")));
	draft.addText("url", getScalar(attributes.get("url")));

	let identifiers = getArray(attributes, "identifiers").iter();
	let isbnIdentifiers = identifiers.filter(|i| getScalar(i.get("identifierType")).is_some_and(|t| t.eq_ignore_ascii_case("isbn")));
	let mut isbns = isbnIdentifiers.filter_map(|i| getScalar(i.get("identifier")));
	let isbn = isbns.next();
	if isbns.next().is_some() {
		draft.report.add(Severity::Info, "provider.extraValues", "isbn", "further ISBNs are not imported");
	}
	draft.addText("isbn", isbn);

	let isAbstract = |d: &&Value| getScalar(d.get("descriptionType")).is_some_and(|t| t.eq_ignore_ascii_case("abstract"));
	let summary = getArray(attributes, "descriptions").iter().find(isAbstract).and_then(|d| d.get("description"));
	let summary = getProse(summary, "abstract", &mut draft.report);
	draft.addText("abstract", summary);
	// `xml` is the whole record again, encoded in base 64.
	draft.addRemaining(attributes, &["publicationYear", "xml"]);

	return draft.finish();
}


/// Gets the BibTeX type of a record.
///
/// # Inputs
/// - `attributes`: `data.attributes` of the record.
/// - `report`: receives the diagnostics.
///
/// # Output
/// Returns the type, which is `misc` for a missing or unknown resource type.
fn _getEntryType(attributes: &Object, report: &mut Report) -> &'static str {
	let Some(kind) = getScalar(attributes.get("types").and_then(|t| t.get("resourceTypeGeneral"))) else {
		report.add(Severity::Warning, "provider.unknownType", "type", "the record has no resource type: `misc` is used");
		return "misc";
	};
	let folded = kind.replace(char::is_whitespace, "").to_ascii_lowercase();
	let Some(&(_, entryType)) = typeMap.iter().find(|(name, _)| *name == folded) else {
		report.add(Severity::Warning, "provider.unknownType", "type", format!("unknown resource type {kind:?}: `misc` is used"));
		return "misc";
	};

	if entryType == "misc" && folded != "other" {
		report.add(Severity::Info, "provider.typeAsMisc", "type", format!("BibTeX has no type for {kind:?}: `misc` is used"));
	}
	return entryType;
}


/// Builds the person of one creator of a record.
///
/// An organisation, by `nameType`, is a literal name.
/// Otherwise `familyName` and `givenName` are used.
/// A bare `name` is split only when it has a comma or is said to be personal.
///
/// # Inputs
/// - `creator`: the creator object.
/// - `report`: receives the diagnostics.
///
/// # Output
/// Returns the person, or `None` when no name can be made.
fn _buildCreator(creator: &Value, report: &mut Report) -> Option<Person> {
	let mut part = |name: &str| getProse(creator.get(name), "author", report);
	let (name, family, given) = (part("name"), part("familyName"), part("givenName"));
	let nameType = getScalar(creator.get("nameType"));
	let isPersonal = nameType.as_deref() == Some("Personal");

	if nameType.as_deref() == Some("Organizational")
		&& let Some(name) = name.clone()
	{
		return buildLiteral(name, "author", report);
	}
	if let Some(family) = family {
		return buildPersonal(family, given, None, "author", report);
	}

	let Some(name) = name.or(given) else {
		report.add(Severity::Warning, "provider.invalidName", "author", "a creator without a name is skipped");
		return None;
	};
	if isPersonal || name.contains(',') {
		return parsedName(name, "author", report);
	}
	report.add(Severity::Info, "provider.literalName", "author", format!("{name:?} is not said to be a person: it is kept as a literal name"));
	return buildLiteral(name, "author", report);
}


/// Gets the publication year: `publicationYear`, or else the year of a date, preferring the one of type `Issued`.
///
/// # Inputs
/// - `attributes`: `data.attributes` of the record.
/// - `report`: receives the diagnostics.
///
/// # Output
/// Returns the year, or `None` when the record has no date.
fn _getYear(attributes: &Object, report: &mut Report) -> Option<String> {
	if let Some(year) = getScalar(attributes.get("publicationYear")) {
		return Some(year);
	}
	let dates = getArray(attributes, "dates");
	let issued = dates.iter().filter(|d| d.get("dateType").and_then(Value::as_str) == Some("Issued"));
	let (year, kind) = issued.chain(dates).find_map(|d| {
		let year = _findFourDigits(d.get("date")?.as_str()?)?;
		return Some((year, getScalar(d.get("dateType"))));
	})?;
	let kind = kind.unwrap_or_else(|| "unknown".to_owned());
	report.add(Severity::Warning, "provider.yearFromDate", "year", format!("there is no publication year: it is taken from a date of type {kind:?}"));
	return Some(year);
}


/// Finds the first run of four ASCII digits in `text`.
///
/// # Inputs
/// - `text`: a date.
///
/// # Output
/// Returns the digits, or `None` when there is no such run.
fn _findFourDigits(text: &str) -> Option<String> {
	let run = text.as_bytes().windows(4).find(|w| w.iter().all(u8::is_ascii_digit))?;
	return Some(run.iter().map(|&b| char::from(b)).collect());
}


// --------------------------------------------------------------------------------------------- //
