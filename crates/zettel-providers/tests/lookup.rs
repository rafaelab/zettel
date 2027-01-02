//! Records by DOI, arXiv identifier, and bibcode, from the saved responses in `tests/data`.
//! No test uses the network.

use std::cell::RefCell;

use zettel_core::{Entry, FieldValue, Parsed, Person, WorkId};
use zettel_providers::*;


// --------------------------------------------------------------------------------------------- //
//                                             setup                                             //
// --------------------------------------------------------------------------------------------- //


const arxivPaper: &[u8] = include_bytes!("data/arxiv-hep-th-9711200.xml");
const arxivCollaboration: &[u8] = include_bytes!("data/arxiv-1207.7214.xml");
const arxivUnknown: &[u8] = include_bytes!("data/arxiv-unknown.xml");
const scixArticle: &[u8] = include_bytes!("data/scix-article.json");
const scixEinstein: &[u8] = include_bytes!("data/scix-einstein1905.json");
const crossrefArticle: &[u8] = include_bytes!("data/crossref-einstein1905.json");
const dataCitePreprint: &[u8] = include_bytes!("data/datacite-hep-th-9711200.json");


/// Answers every request with one status and body, and keeps the requests.
struct Canned(u16, &'static [u8], RefCell<Vec<HttpRequest>>);

impl Transport for Canned {
	fn get(&self, request: &HttpRequest) -> Result<HttpResponse, TransportError> {
		self.2.borrow_mut().push(request.clone());
		return Ok(HttpResponse { status: self.0, body: self.1.to_vec() });
	}
}


/// Reads an identifier that must be one.
fn readId(text: &str) -> WorkId {
	return WorkId::parse(text).unwrap();
}


/// Options with a SciX token.
fn makeOptions() -> LookupOptions {
	return LookupOptions { request: RequestOptions::default(), scixToken: Some("secret".to_owned()) };
}


/// Looks up `text` at its usual source, which answers with `body`.
fn read(text: &str, body: &'static [u8]) -> Result<Parsed<Record>, LookupError> {
	let id = readId(text);
	return lookup(&Canned(200, body, RefCell::default()), Source::chooseFor(&id), &id, &makeOptions());
}


/// Checks text fields, `None` for a field that must be absent.
fn checkFields(entry: &Entry, expected: &[(&str, Option<&str>)]) {
	for (name, value) in expected {
		assert_eq!(entry.get(name).and_then(FieldValue::getTextValue), *value, "{name}");
	}
}


/// Gets the authors, as family name and given name, or as a literal name.
fn getAuthors(entry: &Entry) -> Vec<(String, Option<String>)> {
	let Some(FieldValue::Names(list)) = entry.get("author") else { panic!("no authors") };
	return list.getNames().iter().map(|person| match person {
		Person::Personal(name) => (name.getFamily().to_owned(), name.getGiven().map(str::to_owned)),
		Person::Literal(name) => (name.getStr().to_owned(), None),
	}).collect();
}


// --------------------------------------------------------------------------------------------- //
//                                       sources and requests                                    //
// --------------------------------------------------------------------------------------------- //


#[test]
fn eachKindOfIdentifierHasItsSource() {
	let url = |text: &str| {
		let id = readId(text);
		return buildLookup(Source::chooseFor(&id), &id, &makeOptions()).unwrap().url;
	};
	assert_eq!(url("doi:10.5555/X"), "https://api.crossref.org/works/10.5555%2Fx");
	assert_eq!(url("https://arxiv.org/abs/hep-th/9711200v2"), "https://export.arxiv.org/api/query?max_results=1&id_list=hep-th/9711200v2");
	let scix = url("2015A&A...577A..42B");
	assert!(scix.starts_with("https://api.scixplorer.org/v1/search/query?rows=2&fl=bibcode,"), "{scix}");
	assert!(scix.ends_with("&q=bibcode%3A%222015A%26A...577A..42B%22%20OR%20alternate_bibcode%3A%222015A%26A...577A..42B%22"), "{scix}");

	let dataCite = buildLookup("DataCite".parse().unwrap(), &readId("2301.00001v3"), &makeOptions()).unwrap();
	assert_eq!(dataCite.url, "https://api.datacite.org/dois/10.48550/arxiv.2301.00001");
	for (source, text) in [("crossref", "2301.00001"), ("arxiv", "10.5555/x"), ("scix", "10.5555/x"), ("datacite", "2015A&A...577A..42B")] {
		let refused = buildLookup(source.parse().unwrap(), &readId(text), &makeOptions());
		assert!(matches!(refused, Err(LookupError::WrongSource(..))), "{source} {text}");
	}
	assert_eq!("inspire".parse::<Source>().unwrap_err().getCode(), "provider.unknownProvider");
}


#[test]
fn theScixTokenGoesToScixOnlyAndIsHiddenByDebug() {
	let id = readId("2015A&A...577A..42B");
	let request = buildLookup(Source::Scix, &id, &makeOptions()).unwrap();
	assert!(request.headers.contains(&("Authorization", "Bearer secret".to_owned())));
	assert!(! format!("{request:?} {:?}", makeOptions()).contains("secret"));
	for text in ["10.5555/x", "2301.00001"] {
		let id = readId(text);
		let other = buildLookup(Source::chooseFor(&id), &id, &makeOptions()).unwrap();
		assert!(other.headers.iter().all(|(name, _)| matches!(*name, "User-Agent" | "Accept")), "{text}");
	}
	for token in [None, Some(" ".to_owned())] {
		let options = LookupOptions { scixToken: token, ..LookupOptions::default() };
		assert_eq!(buildLookup(Source::Scix, &id, &options), Err(LookupError::MissingToken));
	}
	let injected = LookupOptions { scixToken: Some("a\r\nX: y".to_owned()), ..LookupOptions::default() };
	assert_eq!(buildLookup(Source::Scix, &id, &injected).unwrap_err().getCode(), "provider.invalidHeader");
}


#[test]
fn aFailedStatusIsAnError() {
	let id = readId("2301.00001");
	let transport = Canned(429, b"Rate exceeded.", RefCell::default());
	assert_eq!(lookup(&transport, Source::Arxiv, &id, &makeOptions()), Err(ProviderError::Status(429).into()));
	assert_eq!(transport.2.borrow().len(), 1);
}


// --------------------------------------------------------------------------------------------- //
//                                             records                                           //
// --------------------------------------------------------------------------------------------- //


#[test]
fn doisAreReadByTheDoiProviders() {
	let crossref = read("10.1002/andp.19053221004", crossrefArticle).unwrap().value;
	checkFields(&crossref.entry, &[("journal", Some("Annalen der Physik")), ("volume", Some("322")), ("year", Some("1905"))]);

	let id = readId("hep-th/9711200");
	let dataCite = parseLookup(Source::Doi(Provider::DataCite), &id, dataCitePreprint).unwrap().value;
	// The DOI of a preprint is its arXiv identifier.
	assert_eq!(dataCite.entry.getWorkIds(), [id]);
}


#[test]
fn arxivPapersAreRead() {
	let record = read("hep-th/9711200", arxivPaper).unwrap().value;
	assert_eq!(record.entry.getEntryType().getStr(), "misc");
	assert_eq!(getAuthors(&record.entry), [("Maldacena".to_owned(), Some("Juan M.".to_owned()))]);
	checkFields(&record.entry, &[("title", Some("The Large N Limit of Superconformal Field Theories and Supergravity")), ("year", Some("1997")), ("eprint", Some("hep-th/9711200")), ("archiveprefix", Some("arXiv")), ("primaryclass", Some("hep-th")), ("journal", None)]);
	assert_eq!(record.aliases, [readId("hep-th/9711200v3")]);

	let versioned = read("hep-th/9711200v3", arxivPaper).unwrap().value;
	checkFields(&versioned.entry, &[("eprint", Some("hep-th/9711200v3"))]);

	let parsed = read("1207.7214", arxivCollaboration).unwrap();
	assert_eq!(getAuthors(&parsed.value.entry), [("The ATLAS Collaboration".to_owned(), None)]);
	checkFields(&parsed.value.entry, &[("doi", Some("10.1016/j.physletb.2012.08.020")), ("year", Some("2012"))]);
	assert!(parsed.diagnostics.iter().any(|d| d.getCode() == "provider.dropped" && d.getMessage().contains("Phys.Lett. B716")));
}


#[test]
fn arxivFailuresAreTold() {
	assert_eq!(read("2501.99999", arxivUnknown).unwrap_err().getCode(), "provider.notFound");
	// The form that the manual of the API gives for an error.
	let error = br#"<?xml version="1.0"?><feed xmlns="http://www.w3.org/2005/Atom"><entry><id>http://arxiv.org/api/errors#incorrect_id_format_for_1234.12345</id><title>Error</title><summary>incorrect id format for 1234.12345</summary></entry></feed>"#;
	assert_eq!(read("2501.99999", error), Err(LookupError::Refused("incorrect id format for 1234.12345".to_owned())));
	for body in [&b"Rate exceeded."[..], b"<html></html>", b"\xff", b"<feed><entry></entry></feed>"] {
		assert_eq!(read("2501.99999", body).unwrap_err().getCode(), "provider.invalidFeed");
	}
}


#[test]
fn scixArticlesAreRead() {
	let parsed = read("2024JTst....7..123D", scixArticle).unwrap();
	let record = &parsed.value;
	assert_eq!(record.entry.getEntryType().getStr(), "article");
	assert_eq!(getAuthors(&record.entry), [("Doe".to_owned(), Some("Jane".to_owned())), ("Pérez Rojas".to_owned(), Some("Hugo".to_owned())), ("Sample Collaboration".to_owned(), None)]);
	checkFields(&record.entry, &[("journal", Some("Journal of Testing")), ("year", Some("2024")), ("volume", Some("7")), ("number", Some("2")), ("pages", Some("123")), ("doi", Some("10.5555/sample")), ("eprint", Some("2301.00001")), ("primaryclass", Some("astro-ph.HE")), ("adsurl", Some("https://scixplorer.org/abs/2024JTst....7..123D/abstract"))]);
	for text in ["2023arXiv230100001D", "2301.00001", "10.5555/sample", "2024JTst....7..123D"] {
		assert!(record.aliases.contains(&readId(text)), "{text}");
	}
	assert!(parsed.diagnostics.iter().any(|d| d.getCode() == "provider.markup" && d.getField() == Some("title")));
}


#[test]
fn aRecordedScixAnswerIsRead() {
	let record = read("1905AnP...322..891E", scixEinstein).unwrap().value;
	checkFields(&record.entry, &[("journal", Some("Annalen der Physik")), ("volume", Some("322")), ("number", Some("10")), ("pages", Some("891")), ("doi", Some("10.1002/andp.19053221004"))]);
	// The other bibcode of the paper, which has the volume of the series.
	assert!(record.aliases.contains(&readId("1905AnP....17..891E")));
}


#[test]
fn scixPreprintsHaveNoJournal() {
	let body = br#"{"response": {"numFound": 1, "docs": [{"bibcode": "2023arXiv230100001D", "doctype": "eprint", "title": ["T"], "author": ["Doe, J."], "pub": "arXiv e-prints", "year": "2023", "eid": "arXiv:2301.00001", "page": ["arXiv:2301.00001"], "identifier": ["arXiv:2301.00001"]}]}}"#;
	let record = read("2023arXiv230100001D", body).unwrap().value;
	assert_eq!(record.entry.getEntryType().getStr(), "misc");
	checkFields(&record.entry, &[("eprint", Some("2301.00001")), ("journal", None), ("eid", None), ("pages", None), ("doi", None)]);
}


#[test]
fn scixFailuresAreTold() {
	let code = |body: &'static [u8]| read("2024JTst....7..123D", body).unwrap_err().getCode();
	assert_eq!(code(br#"{"response": {"numFound": 0, "docs": []}}"#), "provider.notFound");
	assert_eq!(code(br#"{"response": {"numFound": 2, "docs": [{}, {}]}}"#), "provider.notUnique");
	assert_eq!(code(br#"{"response": {"docs": [{"title": ["T"]}]}}"#), "provider.missingObject");
	assert_eq!(code(br#"{"error": "x"}"#), "provider.missingObject");
	assert_eq!(code(b"{"), "provider.invalidJson");
}


// --------------------------------------------------------------------------------------------- //
