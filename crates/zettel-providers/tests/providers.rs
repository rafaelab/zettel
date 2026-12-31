//! All responses here are synthetic: written by hand after the members that Zettel.jl reads, not recorded from Crossref or DataCite. No test uses the network.

use std::cell::RefCell;

use zettel_core::{Entry, FieldValue, Parsed, Person};
use zettel_providers::*;

/// Answers every request with the same status and body, and records the requests.
struct Canned {
	status: u16,
	body: &'static str,
	seen: RefCell<Vec<HttpRequest>>,
}

impl Canned {
	fn new(status: u16, body: &'static str) -> Self {
		Self { status, body, seen: RefCell::default() }
	}
}

impl Transport for Canned {
	fn get(&self, request: &HttpRequest) -> Result<HttpResponse, TransportError> {
		self.seen.borrow_mut().push(request.clone());
		Ok(HttpResponse { status: self.status, body: self.body.as_bytes().to_vec() })
	}
}

fn text<'a>(entry: &'a Entry, name: &str) -> Option<&'a str> {
	entry.get(name).and_then(FieldValue::asText)
}

fn names<'a>(entry: &'a Entry, field: &str) -> &'a [Person] {
	match entry.get(field) {
		Some(FieldValue::Names(list)) => list.names(),
		other => panic!("{field} is not a name list: {other:?}"),
	}
}

fn has(parsed: &Parsed<Entry>, code: &str, field: Option<&str>) -> bool {
	parsed.diagnostics.iter().any(|d| d.code() == code && d.field() == field)
}

fn family(person: &Person) -> (&str, Option<&str>) {
	match person {
		Person::Personal(name) => (name.family(), name.given()),
		Person::Literal(name) => (name.asStr(), None),
	}
}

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
fn headersHoldNoContactAddressAndHideTheToken() {
	let plain = buildRequest(Provider::Crossref, "10.5555/x", &RequestOptions::default()).unwrap();
	assert_eq!(plain.headers, [("User-Agent", concat!("Zettel/", env!("CARGO_PKG_VERSION")).to_owned()), ("Accept", "application/json".to_owned())]);
	assert!(!plain.url.contains('?'));

	let options = RequestOptions { userAgent: Some("Test/0".to_owned()), plusToken: Some("secret".to_owned()) };
	let crossref = buildRequest(Provider::Crossref, "10.5555/x", &options).unwrap();
	assert!(crossref.headers.contains(&("Crossref-Plus-API-Token", "Bearer secret".to_owned())));
	assert!(!format!("{crossref:?} {options:?}").contains("secret"));
	let dataCite = buildRequest(Provider::DataCite, "10.5555/x", &options).unwrap();
	assert_eq!(dataCite.headers.len(), 2);

	let injected = RequestOptions { userAgent: Some("a\r\nX: y".to_owned()), plusToken: None };
	assert_eq!(buildRequest(Provider::Crossref, "10.5555/x", &injected), Err(ProviderError::InvalidHeader("User-Agent")));
}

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
	assert_eq!((entry.key().asStr(), entry.entryType().asStr()), ("VanExample2001", "article"));
	let order: Vec<&str> = entry.fields().iter().map(|(name, _)| name).collect();
	assert_eq!(order, ["author", "title", "journal", "publisher", "year", "volume", "number", "doi", "url"]);
	assert_eq!(text(entry, "title"), Some("A <i>synthetic</i> title & more"));
	assert_eq!(text(entry, "doi"), Some("10.5555/synthetic&amp;1"));
	let authors = names(entry, "author");
	assert_eq!(family(&authors[0]), ("Van Example", Some("Ada B.")));
	assert!(matches!(&authors[0], Person::Personal(name) if name.suffix() == Some("Jr.")));
	assert!(matches!(&authors[1], Person::Literal(name) if name.asStr() == "Placeholder and Sample Collaboration"));
	assert!(has(&parsed, "provider.markup", Some("title")));
	assert!(has(&parsed, "provider.decodedReference", Some("title")));
	assert!(has(&parsed, "provider.extraValues", Some("title")));
	assert!(has(&parsed, "provider.dropped", Some("pages")));
	assert!(parsed.diagnostics.iter().all(|d| d.entry() == Some("VanExample2001")));
}

#[test]
fn crossrefContainersAndEditors() {
	let chapter = br#"{"message": {"type": "book-chapter", "container-title": ["A Book"], "editor": [{"family": "Editor", "given": "E."}]}}"#;
	let parsed = parseResponse(Provider::Crossref, chapter).unwrap();
	assert_eq!(text(&parsed.value, "booktitle"), Some("A Book"));
	assert_eq!(parsed.value.key().asStr(), "Editor");
	assert_eq!(names(&parsed.value, "editor").len(), 1);
	assert!(!has(&parsed, "provider.missingField", Some("author")));

	let book = br#"{"message": {"type": "book", "container-title": ["A Series"]}}"#;
	assert_eq!(text(&parseResponse(Provider::Crossref, book).unwrap().value, "series"), Some("A Series"));
}

#[test]
fn anEmptyCrossrefRecordIsReported() {
	let parsed = parseResponse(Provider::Crossref, br#"{"message": {"type": "peer-review", "title": [], "author": [{}]}}"#).unwrap();
	assert_eq!((parsed.value.key().asStr(), parsed.value.entryType().asStr()), ("Unknown", "misc"));
	assert!(parsed.value.fields().isEmpty());
	assert!(has(&parsed, "provider.unknownType", Some("type")));
	assert!(has(&parsed, "provider.invalidName", Some("author")));
	for field in ["author", "title", "year", "doi"] {
		assert!(has(&parsed, "provider.missingField", Some(field)), "{field}");
	}
}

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
	assert_eq!((entry.key().asStr(), entry.entryType().asStr()), ("Doe2024", "article"));
	for (field, value) in [("title", "Sample DataCite entry"), ("journal", "Journal of Testing"), ("publisher", "Example Publisher"), ("year", "2024"), ("volume", "12"), ("number", "3"), ("pages", "10-19"), ("doi", "10.5555/example"), ("isbn", "placeholder-isbn")] {
		assert_eq!(text(entry, field), Some(value), "{field}");
	}
	let authors = names(entry, "author");
	assert!(matches!(&authors[1], Person::Literal(name) if name.asStr() == "Placeholder Consortium"));
	assert_eq!(family(&authors[2]), ("Roe", Some("Richard")));
	assert!(matches!(&authors[3], Person::Literal(name) if name.asStr() == "Sample Group"));
	assert!(parsed.diagnostics.iter().any(|d| d.code() == "provider.dropped" && d.message().contains("subjects")));
}

#[test]
fn dataCiteYearFallsBackToTheIssueDate() {
	let body = br#"{"data": {"attributes": {"creators": [{"name": "Solo, Sam"}], "dates": [{"date": "1999-01-01", "dateType": "Updated"}, {"date": "1998", "dateType": "Issued"}]}}}"#;
	let parsed = parseResponse(Provider::DataCite, body).unwrap();
	assert_eq!(parsed.value.key().asStr(), "Solo1998");
	assert!(has(&parsed, "provider.yearFromDate", Some("year")));
}

#[test]
fn fetchSendsOneRequestAndChecksTheAnswer() {
	let transport = Canned::new(200, crossrefArticle);
	let parsed = fetch(&transport, Provider::Crossref, "10.5555/other", &RequestOptions::default()).unwrap();
	assert!(has(&parsed, "provider.doiMismatch", Some("doi")));
	assert_eq!(transport.seen.borrow().len(), 1);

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
	assert!("ads".parse::<Provider>().is_err());
}

#[test]
fn texCommandsAreReported() {
	let body = br#"{"message": {"type": "journal-article", "title": ["A $x$ \\input{secret}"]}}"#;
	let parsed = parseResponse(Provider::Crossref, body).unwrap();
	assert!(parsed.diagnostics.iter().any(|d| d.code() == "provider.tex" && d.field() == Some("title")));
}
