//! The search API of SciX (Science Explorer, <https://scixplorer.org>), the successor of the Astrophysics Data System.
//! It keeps the requests and answers of ADS, as that documents them (<https://github.com/adsabs/adsabs-dev-api>).

use serde_json::Value;
use zettel_core::{Parsed, Person, Severity, WorkId};

use crate::record::{Draft, Object, Report, buildLiteral, getArray, getProse, getScalar, splitName};
use crate::{LookupError, ProviderError, Record, Source};


// --------------------------------------------------------------------------------------------- //
//                                           constants                                           //
// --------------------------------------------------------------------------------------------- //


/// The fields that are asked for.
///
/// The documentation of the API is divided on whether `identifier` is returned, so [`parse`] does not rely on it.
pub(crate) const fieldList: &str = "bibcode,alternate_bibcode,identifier,doctype,title,author,editor,pub,year,volume,issue,page,eid,doi,isbn,issn,arxiv_class";


/// SciX document types with their BibTeX entry types.
const typeMap: [(&str, &str); 10] = [("article", "article"), ("inproceedings", "inproceedings"), ("proceedings", "proceedings"), ("inbook", "inbook"), ("book", "book"), ("phdthesis", "phdthesis"), ("mastersthesis", "mastersthesis"), ("techreport", "techreport"), ("eprint", "misc"), ("misc", "misc")];


// --------------------------------------------------------------------------------------------- //
//                                            records                                            //
// --------------------------------------------------------------------------------------------- //


/// Reads a response of the search endpoint with the record of one bibcode.
///
/// # Inputs
/// - `asked`: the bibcode asked for.
/// - `body`: the bytes of the response.
///
/// # Output
/// Returns the record and its diagnostics.
/// Its aliases hold the other bibcodes, the DOIs, and the arXiv identifier that SciX gives for the work.
///
/// # Errors
/// Returns [`LookupError::NotFound`] and [`LookupError::NotUnique`] when there is not one record, and the errors of a body that is not a response of SciX.
pub(crate) fn parse(asked: &WorkId, body: &[u8]) -> Result<Parsed<Record>, LookupError> {
	let document: Value = serde_json::from_slice(body).map_err(|e| ProviderError::InvalidJson(e.to_string()))?;
	let records = document.get("response").and_then(|r| r.get("docs")).and_then(Value::as_array).ok_or(ProviderError::MissingObject("response.docs"))?;
	let record = match &records[..] {
		[] => return Err(LookupError::NotFound(Source::Scix, asked.clone())),
		[only] => only.as_object().ok_or(ProviderError::MissingObject("response.docs[0]"))?,
		_ => return Err(LookupError::NotUnique(Source::Scix, asked.clone())),
	};
	let bibcode = getScalar(record.get("bibcode")).and_then(|code| WorkId::parseBibcode(&code)).ok_or(ProviderError::MissingObject("response.docs[0].bibcode"))?;
	let aliases = _getAliases(record, &bibcode);

	let mut report = Report::default();
	let doctype = getScalar(record.get("doctype")).unwrap_or_default();
	let entryType = _getEntryType(&doctype, &mut report);
	let mut draft = Draft::new(entryType, report);
	for role in ["author", "editor"] {
		let people = _getPeople(record, role, &mut draft.report);
		draft.addPeople(role, people);
	}
	draft.addFirst("title", getArray(record, "title"));

	// For the other types, `pub` holds the title again, or words such as "Ph.D. Thesis" and "arXiv e-prints".
	let container = match entryType {
		"article" => Some("journal"),
		"inproceedings" | "inbook" => Some("booktitle"),
		_ => None,
	};
	if let Some(container) = container {
		let name = getProse(record.get("pub"), container, &mut draft.report);
		draft.addText(container, name);
	}
	draft.addText("year", getScalar(record.get("year")));
	// A preprint has its identifier in place of a volume and a page.
	if doctype != "eprint" {
		draft.addText("volume", getScalar(record.get("volume")));
		draft.addText("number", getScalar(record.get("issue")));
		let eid = _getFirst(record, "eid");
		if eid.is_none() {
			draft.addText("pages", _getFirst(record, "page"));
		}
		draft.addText("eid", eid);
	}
	let dois = getArray(record, "doi").iter().filter_map(|v| getScalar(Some(v)));
	// The DOI that arXiv gives its papers says what `eprint` says.
	draft.addText("doi", dois.into_iter().find(|doi| matches!(WorkId::parseDoi(doi), Some(WorkId::Doi(_)))));
	draft.addText("isbn", _getFirst(record, "isbn"));
	draft.addText("issn", _getFirst(record, "issn"));
	if let Some(WorkId::Arxiv { id, .. }) = aliases.iter().find(|id| id.getKind() == "arxiv") {
		draft.addText("eprint", Some(id.clone()));
		draft.addText("archiveprefix", Some("arXiv".to_owned()));
		draft.addText("primaryclass", _getFirst(record, "arxiv_class"));
	}
	draft.addText("adsurl", Some(format!("https://scixplorer.org/abs/{}/abstract", bibcode.to_string().replace('&', "%26"))));

	let parsed = draft.finishWith(&["title", "year"])?;
	return Ok(Parsed { value: Record { entry: parsed.value, aliases }, diagnostics: parsed.diagnostics });
}


/// Collects the identifiers of a record.
///
/// # Inputs
/// - `record`: the record.
/// - `bibcode`: its bibcode.
///
/// # Output
/// Returns them without repeats, the bibcode first, with the arXiv identifiers that bibcodes hold.
fn _getAliases(record: &Object, bibcode: &WorkId) -> Vec<WorkId> {
	let mut found = vec![bibcode.clone()];
	for name in ["alternate_bibcode", "doi", "identifier"] {
		found.extend(getArray(record, name).iter().filter_map(Value::as_str).filter_map(WorkId::parse));
	}
	let held: Vec<WorkId> = found.iter().filter_map(WorkId::getArxivOfBibcode).collect();
	let mut aliases: Vec<WorkId> = Vec::new();
	for id in found.into_iter().chain(held) {
		if ! aliases.contains(&id) {
			aliases.push(id);
		}
	}
	return aliases;
}


/// Gets the BibTeX type of a record.
///
/// # Inputs
/// - `doctype`: the type that SciX gives.
/// - `report`: receives the diagnostics.
///
/// # Output
/// Returns the type, which is `misc` for one that BibTeX does not have.
fn _getEntryType(doctype: &str, report: &mut Report) -> &'static str {
	let found = typeMap.iter().find(|(name, _)| *name == doctype).map(|&(_, entryType)| entryType);
	return found.unwrap_or_else(|| {
		report.add(Severity::Info, "provider.typeAsMisc", "type", format!("BibTeX has no type for {doctype:?}: `misc` is used"));
		return "misc";
	});
}


/// Gets the persons of a list, which SciX gives as `Family, Given`.
///
/// # Inputs
/// - `record`: the record.
/// - `role`: `author` or `editor`.
/// - `report`: receives the diagnostics.
///
/// # Output
/// Returns the persons, in order; a name without a comma is an organisation.
fn _getPeople(record: &Object, role: &str, report: &mut Report) -> Vec<Person> {
	let mut found = Vec::new();
	for item in getArray(record, role) {
		let Some(name) = getProse(Some(item), role, report) else { continue };
		let person = if name.contains(',') { splitName(&name, role) } else { None };
		found.extend(person.or_else(|| buildLiteral(name, role, report)));
	}
	return found;
}


/// Gets the first value of a member that is a list, or its only value.
///
/// # Inputs
/// - `record`: the record.
/// - `name`: the name of the member.
///
/// # Output
/// Returns the value, or `None` when there is none.
fn _getFirst(record: &Object, name: &str) -> Option<String> {
	let value = record.get(name)?;
	return getScalar(value.as_array().map_or(Some(value), |list| list.first()));
}


// --------------------------------------------------------------------------------------------- //
