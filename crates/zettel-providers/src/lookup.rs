//! Records by any identifier of a work, from the source that holds identifiers of its kind.

use std::fmt;
use std::str::FromStr;

use thiserror::Error;
use zettel_core::{Diagnostic, Entry, Failure, Parsed, Severity, WorkId};

use crate::request::{checkHeaderValue, defaultUserAgent, percentEncode};
use crate::{HttpRequest, Provider, ProviderError, RequestOptions, Transport, TransportError, arxiv, buildRequest, parseResponse, scix};


// --------------------------------------------------------------------------------------------- //
//                                           constants                                           //
// --------------------------------------------------------------------------------------------- //


/// The endpoint of the arXiv API, to which the identifier is appended.
const arxivApi: &str = "https://export.arxiv.org/api/query?max_results=1&id_list=";


/// The search endpoint of SciX, to which the encoded query is appended.
///
/// Two records are enough to see that a query is not unique.
const scixApi: &str = "https://api.scixplorer.org/v1/search/query?rows=2&fl=";


// --------------------------------------------------------------------------------------------- //
//                                            sources                                            //
// --------------------------------------------------------------------------------------------- //


/// A service that gives the record of a work.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
	/// A registry of DOIs.
	Doi(Provider),
	/// The arXiv API.
	Arxiv,
	/// The search API of the Astrophysics Data System, which requires a token.
	Scix,
}


impl Source {
	/// Every source.
	pub const all: [Self; 4] = [Self::Doi(Provider::Crossref), Self::Doi(Provider::DataCite), Self::Arxiv, Self::Scix];

	/// Gives the name of the source, in lower case.
	///
	/// # Output
	/// Returns `"crossref"`, `"datacite"`, `"arxiv"`, or `"scix"`.
	pub fn getName(self) -> &'static str {
		return match self {
			Self::Doi(provider) => provider.getName(),
			Self::Arxiv => "arxiv",
			Self::Scix => "scix",
		};
	}

	/// Chooses the source to ask for an identifier when the user names none.
	///
	/// # Inputs
	/// - `id`: the identifier.
	///
	/// # Output
	/// Returns Crossref for a DOI, arXiv for an arXiv identifier, and SciX for a bibcode.
	pub fn chooseFor(id: &WorkId) -> Self {
		return match id {
			WorkId::Doi(_) => Self::Doi(Provider::Crossref),
			WorkId::Arxiv { .. } => Self::Arxiv,
			WorkId::Bibcode(_) => Self::Scix,
		};
	}
}


impl FromStr for Source {
	type Err = LookupError;

	fn from_str(name: &str) -> Result<Self, LookupError> {
		let found = Self::all.into_iter().find(|s| s.getName().eq_ignore_ascii_case(name.trim()));
		return found.ok_or_else(|| LookupError::UnknownSource(name.to_owned()));
	}
}


// --------------------------------------------------------------------------------------------- //
//                                       options and results                                     //
// --------------------------------------------------------------------------------------------- //


/// What the caller may add to a lookup.
///
/// The [`Debug`](fmt::Debug) form hides the tokens.
///
/// # Fields
/// - `request`: user agent and Crossref Plus token.
/// - `scixToken`: the token of a SciX account, sent to SciX only.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct LookupOptions {
	pub request: RequestOptions,
	pub scixToken: Option<String>,
}


impl fmt::Debug for LookupOptions {
	fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
		let token = self.scixToken.as_ref().map(|_| "<redacted>");
		return f.debug_struct("LookupOptions").field("request", &self.request).field("scixToken", &token).finish();
	}
}


// --------------------------------------------------------------------------------------------- //
//
/// The record of a work.
///
/// # Fields
/// - `entry`: the record as an entry.
///   Its key is the first family name followed by the year, and is not checked for uniqueness.
/// - `aliases`: further identifiers that the source gives for the work, such as those of its preprint.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Record {
	pub entry: Entry,
	pub aliases: Vec<WorkId>,
}


// --------------------------------------------------------------------------------------------- //
//                                            errors                                             //
// --------------------------------------------------------------------------------------------- //


/// Why no record could be obtained.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum LookupError {
	/// An error that a DOI provider can give too.
	#[error(transparent)]
	Provider(#[from] ProviderError),
	/// The name is not that of a source.
	#[error("unsupported source {0:?}: the supported ones are crossref, datacite, arxiv, and scix")]
	UnknownSource(String),
	/// The source does not hold identifiers of this kind.
	#[error("{source} has no records by {kind} identifier: leave out the provider, or choose another", source = .0.getName(), kind = .1)]
	WrongSource(Source, &'static str),
	/// SciX answers only with a token.
	#[error("SciX requires the token of an account, and none was given")]
	MissingToken,
	/// The source has no record of the work.
	#[error("{source} has no record of {id}", source = .0.getName(), id = .1)]
	NotFound(Source, WorkId),
	/// The source has several records for one identifier.
	#[error("{source} has several records for {id}", source = .0.getName(), id = .1)]
	NotUnique(Source, WorkId),
	/// The source answered with a message in place of a record.
	#[error("the service refused the request: {0}")]
	Refused(String),
	/// The body of the response is not XML of the kind expected.
	#[error("the response is not a valid Atom feed: {0}")]
	InvalidFeed(&'static str),
}


impl LookupError {
	/// Gives the stable diagnostic code of this error.
	///
	/// # Output
	/// Returns the code, such as `provider.notFound`.
	pub fn getCode(&self) -> &'static str {
		return match self {
			Self::Provider(error) => error.getCode(),
			Self::UnknownSource(_) => "provider.unknownProvider",
			Self::WrongSource(..) => "provider.wrongSource",
			Self::MissingToken => "provider.missingToken",
			Self::NotFound(..) => "provider.notFound",
			Self::NotUnique(..) => "provider.notUnique",
			Self::Refused(_) => "provider.refused",
			Self::InvalidFeed(_) => "provider.invalidFeed",
		};
	}
}


impl From<TransportError> for LookupError {
	fn from(error: TransportError) -> Self {
		return Self::Provider(error.into());
	}
}


impl From<LookupError> for Failure {
	fn from(error: LookupError) -> Self {
		return Diagnostic::new(error.getCode(), Severity::Error, error.to_string()).into();
	}
}


// --------------------------------------------------------------------------------------------- //
//                                            lookups                                            //
// --------------------------------------------------------------------------------------------- //


/// Builds the request for the record of a work.
///
/// # Inputs
/// - `source`: the source to ask.
/// - `id`: the identifier.
///   The DOI of an arXiv paper, which DataCite holds, is made from its arXiv identifier.
/// - `options`: user agent and tokens.
///   A blank value counts as absent.
///
/// # Output
/// Returns the request.
///
/// # Errors
/// Returns [`LookupError::WrongSource`] for a source without identifiers of this kind, [`LookupError::MissingToken`] for SciX without a token, and the errors of [`buildRequest`].
pub fn buildLookup(source: Source, id: &WorkId, options: &LookupOptions) -> Result<HttpRequest, LookupError> {
	let userAgent = checkHeaderValue("User-Agent", options.request.userAgent.as_deref())?.unwrap_or(defaultUserAgent).to_owned();
	return match (source, id) {
		(Source::Doi(provider), WorkId::Doi(doi)) => Ok(buildRequest(provider, doi, &options.request)?),
		(Source::Doi(Provider::DataCite), WorkId::Arxiv { id, .. }) => Ok(buildRequest(Provider::DataCite, &format!("10.48550/arxiv.{id}"), &options.request)?),
		(Source::Arxiv, WorkId::Arxiv { .. }) => Ok(HttpRequest { url: format!("{arxivApi}{}", percentEncode(&id.to_string(), b"/")), headers: vec![("User-Agent", userAgent), ("Accept", "application/atom+xml".to_owned())] }),
		(Source::Scix, WorkId::Bibcode(code)) => {
			let token = checkHeaderValue("Authorization", options.scixToken.as_deref())?.ok_or(LookupError::MissingToken)?;
			let query = format!("bibcode:\"{code}\" OR alternate_bibcode:\"{code}\"");
			let url = format!("{scixApi}{}&q={}", scix::fieldList, percentEncode(&query, b""));
			Ok(HttpRequest { url, headers: vec![("User-Agent", userAgent), ("Accept", "application/json".to_owned()), ("Authorization", format!("Bearer {token}"))] })
		}
		_ => Err(LookupError::WrongSource(source, id.getKind())),
	};
}


// --------------------------------------------------------------------------------------------- //
//
/// Reads the body of a source's response.
///
/// # Inputs
/// - `source`: the source that answered.
/// - `id`: the identifier that was asked for.
/// - `body`: the bytes of the response body.
///
/// # Output
/// Returns the record, with a diagnostic for everything missing, dropped, or interpreted.
/// It is not checked that the record is the one asked for.
///
/// # Errors
/// Returns [`LookupError::NotFound`] when the source has no record, and the other errors for a body that holds no single record.
pub fn parseLookup(source: Source, id: &WorkId, body: &[u8]) -> Result<Parsed<Record>, LookupError> {
	return match source {
		Source::Doi(provider) => {
			let parsed = parseResponse(provider, body)?;
			Ok(Parsed { value: Record { entry: parsed.value, aliases: Vec::new() }, diagnostics: parsed.diagnostics })
		}
		Source::Arxiv => arxiv::parse(id, body),
		Source::Scix => scix::parse(id, body),
	};
}


// --------------------------------------------------------------------------------------------- //
//
/// Gets the record of a work through `transport`.
///
/// # Inputs
/// - `transport`: what sends the request.
/// - `source`: the source to ask.
/// - `id`: the identifier.
/// - `options`: user agent and tokens.
///
/// # Output
/// Returns the record and diagnostics of [`parseLookup`].
///
/// # Errors
/// Returns the errors of [`buildLookup`] and [`parseLookup`], [`ProviderError::Transport`] when the request could not be sent, and [`ProviderError::Status`] for a status other than 200.
pub fn lookup(transport: &dyn Transport, source: Source, id: &WorkId, options: &LookupOptions) -> Result<Parsed<Record>, LookupError> {
	let response = transport.get(&buildLookup(source, id, options)?)?;
	if response.status != 200 {
		return Err(ProviderError::Status(response.status).into());
	}
	return parseLookup(source, id, &response.body);
}


// --------------------------------------------------------------------------------------------- //
