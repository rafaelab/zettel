//! All responses here are synthetic: written by hand after the members that Zettel.jl reads, not recorded from Crossref or DataCite.
//! No test uses the network.

use std::cell::RefCell;

use zettel_core::{Entry, FieldValue, Parsed, Person};
use zettel_providers::*;


// --------------------------------------------------------------------------------------------- //
//                                             setup                                             //
// --------------------------------------------------------------------------------------------- //


/// Answers every request with the same status and body, and records the requests.
///
/// # Fields
/// - `status`: the HTTP status of every answer.
/// - `body`: the body of every answer.
/// - `seen`: the requests received, in order.
struct Canned {
	status: u16,
	body: &'static str,
	seen: RefCell<Vec<HttpRequest>>,
}

impl Canned {
	fn new(status: u16, body: &'static str) -> Self {
		return Self { status, body, seen: RefCell::default() };
	}
}

impl Transport for Canned {
	fn get(&self, request: &HttpRequest) -> Result<HttpResponse, TransportError> {
		self.seen.borrow_mut().push(request.clone());
		return Ok(HttpResponse { status: self.status, body: self.body.as_bytes().to_vec() });
	}
}


// --------------------------------------------------------------------------------------------- //
//
/// Gets the text field `name` of `entry`.
fn getText<'a>(entry: &'a Entry, name: &str) -> Option<&'a str> {
	return entry.get(name).and_then(FieldValue::getTextValue);
}


// --------------------------------------------------------------------------------------------- //
//
/// Gets the persons of the name field `field`, which must exist.
fn getNames<'a>(entry: &'a Entry, field: &str) -> &'a [Person] {
	return match entry.get(field) {
		Some(FieldValue::Names(list)) => list.getNames(),
		other => panic!("{field} is not a name list: {other:?}"),
	};
}


// --------------------------------------------------------------------------------------------- //
//
/// Checks for a diagnostic with `code` on `field`.
fn hasDiagnostic(parsed: &Parsed<Entry>, code: &str, field: Option<&str>) -> bool {
	return parsed.diagnostics.iter().any(|d| d.getCode() == code && d.getField() == field);
}


// --------------------------------------------------------------------------------------------- //
//
/// Gets the family and given names of a personal name, or the whole of a literal one.
fn getFamily(person: &Person) -> (&str, Option<&str>) {
	return match person {
		Person::Personal(name) => (name.getFamily(), name.getGiven()),
		Person::Literal(name) => (name.getStr(), None),
	};
}


// --------------------------------------------------------------------------------------------- //
//
/// Request options with a user agent and a token.
fn makeOptions() -> RequestOptions {
	return RequestOptions { userAgent: Some("Test/0".to_owned()), plusToken: Some("secret".to_owned()) };
}


// --------------------------------------------------------------------------------------------- //
//                                           requests                                            //
// --------------------------------------------------------------------------------------------- //


#[test]
fn urlsAreEncoded() {
	let url = |provider, doi| buildRequest(provider, doi, &RequestOptions::default()).unwrap().url;
	assert_eq!(url(Provider::Crossref, " 10.5555/a b#c?d%e;(f)<g>é "), "https://api.crossref.org/works/10.5555%2Fa%20b%23c%3Fd%25e%3B%28f%29%3Cg%3E%C3%A9");
	assert_eq!(url(Provider::DataCite, "10.5555/a/b#c?d%e"), "https://api.datacite.org/dois/10.5555/a/b%23c%3Fd%25e");
	assert_eq!(url(Provider::DataCite, "10.5555/../x"), "https://api.datacite.org/dois/10.5555%2F..%2Fx");
	assert_eq!(url(Provider::Crossref, "HTTPS://doi.org/10.5555/x"), "https://api.crossref.org/works/10.5555%2Fx");
	assert_eq!(cleanDoi("doi: 10.5555/X").unwrap(), "10.5555/X");
}


#[test]
fn whatIsNotADoiIsRefused() {
	for doi in ["", "10.5555", "10.5555/", "11.5555/x", "10./x", "10.5555/x\r\ny", "é", "https://example.org/10.5555/x"] {
		assert!(matches!(buildRequest(Provider::Crossref, doi, &RequestOptions::default()), Err(ProviderError::InvalidDoi(_))), "{doi:?}");
	}
}


#[test]
fn headersHoldNoContactAddress() {
	let plain = buildRequest(Provider::Crossref, "10.5555/x", &RequestOptions::default()).unwrap();
	assert_eq!(plain.headers, [("User-Agent", concat!("Zettel/", env!("CARGO_PKG_VERSION")).to_owned()), ("Accept", "application/json".to_owned())]);
	assert!(! plain.url.contains('?'));
}


#[test]
fn theTokenIsSentToCrossrefAndHiddenByDebug() {
	let options = makeOptions();
	let crossref = buildRequest(Provider::Crossref, "10.5555/x", &options).unwrap();
	assert!(crossref.headers.contains(&("Crossref-Plus-API-Token", "Bearer secret".to_owned())));
	assert!(! format!("{crossref:?} {options:?}").contains("secret"));
}


#[test]
fn dataCiteGetsNoToken() {
	let dataCite = buildRequest(Provider::DataCite, "10.5555/x", &makeOptions()).unwrap();
	assert_eq!(dataCite.headers.len(), 2);
}


#[test]
fn headerInjectionIsRefused() {
	let injected = RequestOptions { userAgent: Some("a\r\nX: y".to_owned()), plusToken: None };
	assert_eq!(buildRequest(Provider::Crossref, "10.5555/x", &injected), Err(ProviderError::InvalidHeader("User-Agent")));
}


// --------------------------------------------------------------------------------------------- //
//                                           crossref                                            //
// --------------------------------------------------------------------------------------------- //


const crossrefArticle: &str = r#"{"status": "ok", "message": {
	"type": "journal-article",
	"DOI": "10.5555/synthetic&amp;1",
	"URL": "https://doi.org/10.5555/synthetic",
	"title": ["A <i>synthetic</i> title &amp; more", "Second title"],
	"container-title": ["Journal of Placeholders"],
	"author": [
		{"family": "Van Example", "given": "Ada B.", "suffix": "Jr."},
		{"name": "Placeholder and Sample Collaboration"}
	],
	"published": {"date-parts": [[null]]},
	"issued": {"date-parts": [[2001, 2]]},
	"volume": "7", "issue": "2", "article-number": "012345",
	"publisher": "Example Publisher"
}}"#;


#[test]
fn crossrefArticleIsRead() {
	let parsed = parseResponse(Provider::Crossref, crossrefArticle.as_bytes()).unwrap();
	let entry = &parsed.value;
	assert_eq!((entry.getKey().getStr(), entry.getEntryType().getStr()), ("VanExample2001", "article"));
	let order: Vec<&str> = entry.getFields().iter().map(|(name, _)| name).collect();
	assert_eq!(order, ["author", "title", "journal", "publisher", "year", "volume", "number", "eid", "doi", "url"]);
	assert_eq!(getText(entry, "title"), Some("A <i>synthetic</i> title & more"));
	assert_eq!(getText(entry, "doi"), Some("10.5555/synthetic&amp;1"));
	let authors = getNames(entry, "author");
	assert_eq!(getFamily(&authors[0]), ("Van Example", Some("Ada B.")));
	assert!(matches!(&authors[0], Person::Personal(name) if name.getSuffix() == Some("Jr.")));
	assert!(matches!(&authors[1], Person::Literal(name) if name.getStr() == "Placeholder and Sample Collaboration"));
	assert!(hasDiagnostic(&parsed, "provider.markup", Some("title")));
	assert!(hasDiagnostic(&parsed, "provider.decodedReference", Some("title")));
	assert!(hasDiagnostic(&parsed, "provider.extraValues", Some("title")));
	assert_eq!(getText(entry, "eid"), Some("012345"));
	assert!(parsed.diagnostics.iter().all(|d| d.getEntry() == Some("VanExample2001")));
}


#[test]
fn crossrefContainersAndEditorsAreRead() {
	let chapter = br#"{"message": {"type": "book-chapter", "container-title": ["A Book"], "editor": [{"family": "Editor", "given": "E."}]}}"#;
	let parsed = parseResponse(Provider::Crossref, chapter).unwrap();
	assert_eq!(getText(&parsed.value, "booktitle"), Some("A Book"));
	assert_eq!(parsed.value.getKey().getStr(), "Editor");
	assert_eq!(getNames(&parsed.value, "editor").len(), 1);
	assert!(! hasDiagnostic(&parsed, "provider.missingField", Some("author")));

	let book = br#"{"message": {"type": "book", "container-title": ["A Series"]}}"#;
	assert_eq!(getText(&parseResponse(Provider::Crossref, book).unwrap().value, "series"), Some("A Series"));
}


#[test]
fn anEmptyCrossrefRecordIsReported() {
	let parsed = parseResponse(Provider::Crossref, br#"{"message": {"type": "peer-review", "title": [], "author": [{}]}}"#).unwrap();
	assert_eq!((parsed.value.getKey().getStr(), parsed.value.getEntryType().getStr()), ("Unknown", "misc"));
	assert!(parsed.value.getFields().isEmpty());
	assert!(hasDiagnostic(&parsed, "provider.unknownType", Some("type")));
	assert!(hasDiagnostic(&parsed, "provider.invalidName", Some("author")));
	for field in ["author", "title", "year", "doi"] {
		assert!(hasDiagnostic(&parsed, "provider.missingField", Some(field)), "{field}");
	}
}


#[test]
fn texCommandsAreReported() {
	let body = br#"{"message": {"type": "journal-article", "title": ["A $x$ \\input{secret}"]}}"#;
	let parsed = parseResponse(Provider::Crossref, body).unwrap();
	assert!(parsed.diagnostics.iter().any(|d| d.getCode() == "provider.tex" && d.getField() == Some("title")));
}


// --------------------------------------------------------------------------------------------- //
//                                           datacite                                            //
// --------------------------------------------------------------------------------------------- //


const dataCiteArticle: &str = r#"{"data": {"attributes": {
	"types": {"resourceTypeGeneral": "JournalArticle"},
	"creators": [
		{"familyName": "Doe", "givenName": "Jane", "name": "Doe, Jane", "nameType": "Personal"},
		{"name": "Placeholder Consortium", "nameType": "Organizational"},
		{"name": "Roe, Richard"},
		{"name": "Sample Group"}
	],
	"publicationYear": 2024,
	"titles": [{"title": "Sample DataCite entry"}],
	"container": {"title": "Journal of Testing", "volume": "12", "issue": "3", "firstPage": "10", "lastPage": "19"},
	"doi": "10.5555/example",
	"publisher": {"name": "Example Publisher"},
	"identifiers": [{"identifierType": "ISBN", "identifier": "placeholder-isbn"}],
	"subjects": [{"subject": "testing"}]
}}}"#;


#[test]
fn dataCiteArticleIsRead() {
	let parsed = parseResponse(Provider::DataCite, dataCiteArticle.as_bytes()).unwrap();
	let entry = &parsed.value;
	assert_eq!((entry.getKey().getStr(), entry.getEntryType().getStr()), ("Doe2024", "article"));
	for (field, value) in [("title", "Sample DataCite entry"), ("journal", "Journal of Testing"), ("publisher", "Example Publisher"), ("year", "2024"), ("volume", "12"), ("number", "3"), ("pages", "10-19"), ("doi", "10.5555/example"), ("isbn", "placeholder-isbn")] {
		assert_eq!(getText(entry, field), Some(value), "{field}");
	}
	let authors = getNames(entry, "author");
	assert!(matches!(&authors[1], Person::Literal(name) if name.getStr() == "Placeholder Consortium"));
	assert_eq!(getFamily(&authors[2]), ("Roe", Some("Richard")));
	assert!(matches!(&authors[3], Person::Literal(name) if name.getStr() == "Sample Group"));
	assert!(parsed.diagnostics.iter().any(|d| d.getCode() == "provider.dropped" && d.getMessage().contains("subjects")));
}


#[test]
fn dataCiteYearFallsBackToTheIssueDate() {
	let body = br#"{"data": {"attributes": {"creators": [{"name": "Solo, Sam"}], "dates": [{"date": "1999-01-01", "dateType": "Updated"}, {"date": "1998", "dateType": "Issued"}]}}}"#;
	let parsed = parseResponse(Provider::DataCite, body).unwrap();
	assert_eq!(parsed.value.getKey().getStr(), "Solo1998");
	assert!(hasDiagnostic(&parsed, "provider.yearFromDate", Some("year")));
}


// --------------------------------------------------------------------------------------------- //
//                                      fetching and errors                                      //
// --------------------------------------------------------------------------------------------- //


#[test]
fn fetchSendsOneRequestAndReportsAnotherDoi() {
	let transport = Canned::new(200, crossrefArticle);
	let parsed = fetch(&transport, Provider::Crossref, "10.5555/other", &RequestOptions::default()).unwrap();
	assert!(hasDiagnostic(&parsed, "provider.doiMismatch", Some("doi")));
	assert_eq!(transport.seen.borrow().len(), 1);
}


#[test]
fn fetchRefusesAFailedStatus() {
	let failing = Canned::new(404, "Resource not found.");
	assert_eq!(fetch(&failing, Provider::DataCite, "10.5555/x", &RequestOptions::default()), Err(ProviderError::Status(404)));
}


#[test]
fn malformedResponsesAreErrors() {
	assert!(matches!(parseResponse(Provider::Crossref, b"{"), Err(ProviderError::InvalidJson(_))));
	assert_eq!(parseResponse(Provider::Crossref, br#"{"status": "ok"}"#), Err(ProviderError::MissingObject("message")));
	assert_eq!(parseResponse(Provider::DataCite, br#"{"data": {}}"#), Err(ProviderError::MissingObject("data.attributes")));
}


#[test]
fn providersAreNamed() {
	assert_eq!(" DataCite ".parse(), Ok(Provider::DataCite));
	assert_eq!("ads".parse::<Provider>(), Err(ProviderError::UnknownProvider("ads".to_owned())));
}


// --------------------------------------------------------------------------------------------- //
