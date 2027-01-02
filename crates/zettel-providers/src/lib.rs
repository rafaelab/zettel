//! Gets the description of a publication from its DOI, its permanent identifier, by asking Crossref or DataCite.
//! The code is ported from `src/dataSources.jl` of Zettel.jl.
//!
//! The crate does not connect to the network itself, and contains no HTTP client.
//! You supply the part that does, so the rest can be used and tested without a connection.
//! The work has three steps:
//!
//! 1. [`buildRequest`] gives the address (URL) and the headers of the request;
//! 2. a [`Transport`], which the caller provides, sends it and returns the answer;
//! 3. [`parseResponse`] turns the body of the answer into an [`Entry`].
//!
//! [`fetch`] runs the three in order, and is what most callers need.
//! It also warns when the record names another DOI than the one asked for.
//!
//! [`lookup()`] does the same for any identifier of a work: a DOI, an arXiv identifier, or a SciX bibcode.
//! It asks the [`Source`] that holds identifiers of that kind, and also returns the other identifiers that the source names.
//!
//! No contact address or other personal data is added to a request, and the crate reads no environment variable.
//! A caller may add a Crossref Plus token through [`RequestOptions`], and gives the token that SciX requires through [`LookupOptions`].
//!
//! Text is kept as the provider gives it, apart from trimming spaces and decoding XML character references such as `&amp;`.
//! Journal names, months, and field order are therefore not made uniform; `zettel normalise` can tidy months and field order afterwards.
//! The citation key of an entry is the first family name followed by the year, and it may clash with a key that you already have.

#![forbid(unsafe_code)]

mod arxiv;
mod crossref;
mod datacite;
mod lookup;
mod record;
mod scix;
mod request;

use std::str::FromStr;

use thiserror::Error;
use zettel_core::{Diagnostic, Entry, Failure, ModelError, Parsed, Severity};

pub use lookup::{LookupError, LookupOptions, Record, Source, buildLookup, lookup, parseLookup};
pub use request::{HttpRequest, HttpResponse, RequestOptions, Transport, TransportError, buildRequest, cleanDoi};


// --------------------------------------------------------------------------------------------- //
//                                           providers                                           //
// --------------------------------------------------------------------------------------------- //


/// A source of DOI metadata.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Provider {
	/// The works endpoint of Crossref.
	Crossref,
	/// The DOIs endpoint of DataCite.
	DataCite,
}

impl Provider {
	/// The supported providers.
	pub const all: [Self; 2] = [Self::Crossref, Self::DataCite];

	/// Gives the name of the provider, in lower case.
	///
	/// # Output
	/// Returns `"crossref"` or `"datacite"`.
	pub fn getName(self) -> &'static str {
		return match self {
			Self::Crossref => "crossref",
			Self::DataCite => "datacite",
		};
	}
}

impl FromStr for Provider {
	type Err = ProviderError;

	fn from_str(name: &str) -> Result<Self, ProviderError> {
		let found = Self::all.into_iter().find(|p| p.getName().eq_ignore_ascii_case(name.trim()));
		return found.ok_or_else(|| ProviderError::UnknownProvider(name.to_owned()));
	}
}


// --------------------------------------------------------------------------------------------- //
//                                            errors                                             //
// --------------------------------------------------------------------------------------------- //


/// Why no entry could be obtained.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ProviderError {
	/// The name is not that of a supported provider.
	#[error("unsupported DOI source {0:?}: the supported ones are crossref and datacite")]
	UnknownProvider(String),
	/// The text is not a DOI.
	#[error("{0:?} is not a DOI")]
	InvalidDoi(String),
	/// The value of the named header is not printable ASCII.
	#[error("the value of the header {0} holds a control character or a non-ASCII character")]
	InvalidHeader(&'static str),
	/// The request got no HTTP answer.
	#[error(transparent)]
	Transport(#[from] TransportError),
	/// The answer has an HTTP status other than 200.
	#[error("the request failed with HTTP status {0}")]
	Status(u16),
	/// The body of the response is not valid JSON.
	#[error("the response is not valid JSON: {0}")]
	InvalidJson(String),
	/// The response lacks the named object.
	#[error("the response has no object `{0}`")]
	MissingObject(&'static str),
	/// The data model refuses the entry.
	#[error(transparent)]
	Model(#[from] ModelError),
}

impl ProviderError {
	/// Gives the stable diagnostic code of this error.
	///
	/// # Output
	/// Returns the code of the variant, such as `provider.invalidDoi`.
	/// A model error keeps its own code.
	pub fn getCode(&self) -> &'static str {
		return match self {
			Self::UnknownProvider(_) => "provider.unknownProvider",
			Self::InvalidDoi(_) => "provider.invalidDoi",
			Self::InvalidHeader(_) => "provider.invalidHeader",
			Self::Transport(_) => "provider.transport",
			Self::Status(_) => "provider.status",
			Self::InvalidJson(_) => "provider.invalidJson",
			Self::MissingObject(_) => "provider.missingObject",
			Self::Model(error) => error.getCode(),
		};
	}
}

impl From<ProviderError> for Failure {
	fn from(error: ProviderError) -> Self {
		return Diagnostic::new(error.getCode(), Severity::Error, error.to_string()).into();
	}
}


// --------------------------------------------------------------------------------------------- //
//                                           fetching                                            //
// --------------------------------------------------------------------------------------------- //


/// Reads the body of a provider's response.
///
/// # Inputs
/// - `provider`: the provider that answered.
/// - `body`: the bytes of the response body.
///
/// # Output
/// Returns the entry, with a diagnostic for everything missing, dropped, or interpreted.
/// The citation key is the first family name followed by the year; it is not checked for uniqueness.
///
/// # Errors
/// Returns [`ProviderError::InvalidJson`] or [`ProviderError::MissingObject`] for a body that is not a record of the provider.
pub fn parseResponse(provider: Provider, body: &[u8]) -> Result<Parsed<Entry>, ProviderError> {
	let document: serde_json::Value = serde_json::from_slice(body).map_err(|e| ProviderError::InvalidJson(e.to_string()))?;
	return match provider {
		Provider::Crossref => crossref::parse(&document),
		Provider::DataCite => datacite::parse(&document),
	};
}


// --------------------------------------------------------------------------------------------- //
//
/// Fetches the entry of a DOI through `transport`.
///
/// # Inputs
/// - `transport`: what sends the request.
/// - `provider`: the provider to ask.
/// - `doi`: the DOI, as accepted by [`cleanDoi`].
/// - `options`: user agent and Crossref Plus token.
///
/// # Output
/// Returns the entry and diagnostics of [`parseResponse`], with `provider.doiMismatch` when the record names another DOI than the one asked for.
///
/// # Errors
/// Returns the errors of [`buildRequest`] and [`parseResponse`], [`ProviderError::Transport`] when the request could not be sent, and [`ProviderError::Status`] for a status other than 200.
pub fn fetch(transport: &dyn Transport, provider: Provider, doi: &str, options: &RequestOptions) -> Result<Parsed<Entry>, ProviderError> {
	let request = buildRequest(provider, doi, options)?;
	let response = transport.get(&request)?;
	if response.status != 200 {
		return Err(ProviderError::Status(response.status));
	}

	let mut parsed = parseResponse(provider, &response.body)?;
	let asked = cleanDoi(doi)?;
	if let Some(found) = parsed.value.get("doi").and_then(|v| v.getTextValue())
		&& ! found.eq_ignore_ascii_case(asked)
	{
		let message = format!("asked for the DOI {asked:?}, but the record has {found:?}");
		let mismatch = Diagnostic::new("provider.doiMismatch", Severity::Warning, message);
		parsed.diagnostics.push(mismatch.attachEntry(parsed.value.getKey().getStr()).attachField("doi"));
	}
	return Ok(parsed);
}


// --------------------------------------------------------------------------------------------- //
