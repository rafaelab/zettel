//! DOI metadata from Crossref and DataCite, ported from `src/dataSources.jl` of Zettel.jl.
//!
//! The crate has no HTTP client and does no network access. It has three separate steps:
//!
//! 1. [`buildRequest`] gives the URL and headers of the request;
//! 2. a [`Transport`], supplied by the caller, sends it;
//! 3. [`parseResponse`] turns the body of the answer into an [`Entry`].
//!
//! [`fetch`] runs the three in order. No contact address or other personal data is sent, and no environment variable is read.
//!
//! Text is kept as the provider gives it, apart from trimming and the decoding of XML character references. Journal names, months, and field order are not normalised.

#![forbid(unsafe_code)]

mod crossref;
mod datacite;
mod record;
mod request;

use std::str::FromStr;

use thiserror::Error;
use zettel_core::{Diagnostic, Entry, Failure, ModelError, Parsed, Severity};

pub use request::{HttpRequest, HttpResponse, RequestOptions, Transport, TransportError, buildRequest, cleanDoi};

/// A source of DOI metadata.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Provider {
	Crossref,
	DataCite,
}

impl Provider {
	/// The supported providers.
	pub const all: [Self; 2] = [Self::Crossref, Self::DataCite];

	/// The name of the provider, in lower case.
	///
	/// # Output
	/// Returns `"crossref"` or `"datacite"`.
	pub fn name(self) -> &'static str {
		match self {
			Self::Crossref => "crossref",
			Self::DataCite => "datacite",
		}
	}
}

impl FromStr for Provider {
	type Err = ProviderError;

	fn from_str(name: &str) -> Result<Self, ProviderError> {
		Self::all.into_iter().find(|p| p.name().eq_ignore_ascii_case(name.trim())).ok_or_else(|| ProviderError::UnknownProvider(name.to_owned()))
	}
}

/// Why no entry could be obtained.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ProviderError {
	#[error("unsupported DOI source {0:?}: the supported ones are crossref and datacite")]
	UnknownProvider(String),
	#[error("{0:?} is not a DOI")]
	InvalidDoi(String),
	#[error("the value of the header {0} holds a control character or a non-ASCII character")]
	InvalidHeader(&'static str),
	#[error(transparent)]
	Transport(#[from] TransportError),
	#[error("the request failed with HTTP status {0}")]
	Status(u16),
	#[error("the response is not valid JSON: {0}")]
	InvalidJson(String),
	#[error("the response has no object `{0}`")]
	MissingObject(&'static str),
	#[error(transparent)]
	Model(#[from] ModelError),
}

impl ProviderError {
	/// Stable diagnostic code of this error.
	///
	/// # Output
	/// Returns the code of the variant, such as `provider.invalidDoi`. A model error keeps its own code.
	pub fn code(&self) -> &'static str {
		match self {
			Self::UnknownProvider(_) => "provider.unknownProvider",
			Self::InvalidDoi(_) => "provider.invalidDoi",
			Self::InvalidHeader(_) => "provider.invalidHeader",
			Self::Transport(_) => "provider.transport",
			Self::Status(_) => "provider.status",
			Self::InvalidJson(_) => "provider.invalidJson",
			Self::MissingObject(_) => "provider.missingObject",
			Self::Model(error) => error.code(),
		}
	}
}

impl From<ProviderError> for Failure {
	fn from(error: ProviderError) -> Self {
		Diagnostic::new(error.code(), Severity::Error, error.to_string()).into()
	}
}

/// Reads the body of a provider's response.
///
/// # Inputs
/// - `provider`: the provider that answered.
/// - `body`: the bytes of the response body.
///
/// # Output
/// Returns the entry, with a diagnostic for everything missing, dropped, or interpreted. The citation key is the first family name followed by the year; it is not checked for uniqueness.
///
/// # Errors
/// Returns [`ProviderError::InvalidJson`] or [`ProviderError::MissingObject`] for a body that is not a record of the provider.
pub fn parseResponse(provider: Provider, body: &[u8]) -> Result<Parsed<Entry>, ProviderError> {
	let document: serde_json::Value = serde_json::from_slice(body).map_err(|e| ProviderError::InvalidJson(e.to_string()))?;
	match provider {
		Provider::Crossref => crossref::parse(&document),
		Provider::DataCite => datacite::parse(&document),
	}
}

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
	if let Some(found) = parsed.value.get("doi").and_then(|v| v.asText())
		&& !found.eq_ignore_ascii_case(asked)
	{
		let message = format!("asked for the DOI {asked:?}, but the record has {found:?}");
		parsed.diagnostics.push(Diagnostic::new("provider.doiMismatch", Severity::Warning, message).inEntry(parsed.value.key().asStr()).inField("doi"));
	}
	Ok(parsed)
}
