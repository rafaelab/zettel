//! Request building, and the seam at which an HTTP client is plugged in.

use std::fmt;

use thiserror::Error;

use crate::{Provider, ProviderError};


// --------------------------------------------------------------------------------------------- //
//                                           constants                                           //
// --------------------------------------------------------------------------------------------- //


/// The endpoint of the Crossref works, to which the encoded DOI is appended.
const crossrefApi: &str = "https://api.crossref.org/works/";


// --------------------------------------------------------------------------------------------- //
//
/// The endpoint of the DataCite DOIs, to which the encoded DOI is appended.
const dataCiteApi: &str = "https://api.datacite.org/dois/";


// --------------------------------------------------------------------------------------------- //
//
/// The `User-Agent` sent by default.
///
/// It names the program only.
pub(crate) const defaultUserAgent: &str = concat!("zettel/", env!("CARGO_PKG_VERSION"));


// --------------------------------------------------------------------------------------------- //
//                                             types                                             //
// --------------------------------------------------------------------------------------------- //


/// What the caller may add to a request.
///
/// # Fields
/// - `userAgent`: replaces the default `User-Agent`.
/// - `plusToken`: Crossref Metadata Plus token, sent to Crossref only.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct RequestOptions {
	pub userAgent: Option<String>,
	pub plusToken: Option<String>,
}

impl fmt::Debug for RequestOptions {
	fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
		let token = self.plusToken.as_ref().map(|_| "<redacted>");
		return f.debug_struct("RequestOptions").field("userAgent", &self.userAgent).field("plusToken", &token).finish();
	}
}


// --------------------------------------------------------------------------------------------- //
//
/// An HTTP `GET` request, not yet sent.
///
/// The [`Debug`](fmt::Debug) form shows the names of the headers but only the values of `User-Agent` and `Accept`.
///
/// # Fields
/// - `url`: the absolute URL, already percent-encoded.
/// - `headers`: name and value of each header. They may hold a token.
#[derive(Clone, PartialEq, Eq)]
pub struct HttpRequest {
	pub url: String,
	pub headers: Vec<(&'static str, String)>,
}

impl fmt::Debug for HttpRequest {
	fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
		let headers: Vec<(&str, &str)> = self.headers.iter().map(|(name, value)| {
			let isShown = matches!(*name, "User-Agent" | "Accept");
			return (*name, if isShown { value.as_str() } else { "<redacted>" });
		}).collect();
		return f.debug_struct("HttpRequest").field("url", &self.url).field("headers", &headers).finish();
	}
}


// --------------------------------------------------------------------------------------------- //
//
/// The answer to an [`HttpRequest`].
///
/// # Fields
/// - `status`: the HTTP status code.
/// - `body`: the bytes of the body, with any content encoding removed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpResponse {
	pub status: u16,
	pub body: Vec<u8>,
}


// --------------------------------------------------------------------------------------------- //
//
/// A request that got no HTTP answer.
///
/// The field holds the reason.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("the request could not be sent: {0}")]
pub struct TransportError(pub String);


// --------------------------------------------------------------------------------------------- //
//
/// What sends requests.
///
/// This crate has no implementation that uses the network.
///
/// An implementation returns every HTTP answer as an [`HttpResponse`], whatever its status.
/// It should bound the time and the size of an answer, and it must not forward the headers to another host on a redirect.
pub trait Transport {
	/// Sends `request` with `GET`.
	///
	/// # Inputs
	/// - `request`: the request to send.
	///
	/// # Output
	/// Returns the answer.
	///
	/// # Errors
	/// Returns a [`TransportError`] when there is no answer.
	fn get(&self, request: &HttpRequest) -> Result<HttpResponse, TransportError>;
}


// --------------------------------------------------------------------------------------------- //
//                                           requests                                            //
// --------------------------------------------------------------------------------------------- //


/// Strips surrounding white space and a `doi:` or `doi.org` prefix from the DOI in `text`.
///
/// The prefix is compared ignoring ASCII case.
/// A DOI starts with `10.`, has a `/` with something on both sides, and holds no control character.
///
/// # Inputs
/// - `text`: the DOI, possibly with a prefix.
///
/// # Output
/// Returns the DOI, with its spelling unchanged.
///
/// # Errors
/// Returns [`ProviderError::InvalidDoi`] when what remains is not a DOI.
pub fn cleanDoi(text: &str) -> Result<&str, ProviderError> {
	let trimmed = text.trim();
	let prefixes = ["doi:", "https://doi.org/", "http://doi.org/", "https://dx.doi.org/", "http://dx.doi.org/"];
	let unprefixed = prefixes.iter().find_map(|prefix| {
		let head = trimmed.get(.. prefix.len())?;
		return head.eq_ignore_ascii_case(prefix).then(|| trimmed[prefix.len() ..].trim_start());
	});
	let doi = unprefixed.unwrap_or(trimmed);

	let hasBothParts = doi.split_once('/').is_some_and(|(prefix, suffix)| prefix.len() > 3 && ! suffix.is_empty());
	let hasControl = doi.chars().any(char::is_control);
	if ! doi.starts_with("10.") || ! hasBothParts || hasControl {
		return Err(ProviderError::InvalidDoi(text.to_owned()));
	}
	return Ok(doi);
}


// --------------------------------------------------------------------------------------------- //
//
/// Builds the request for the record of a DOI.
///
/// Crossref gets the DOI with its slashes encoded.
/// DataCite gets them as they are, unless a segment is `.` or `..`, which a client would otherwise resolve.
///
/// # Inputs
/// - `provider`: the provider to ask.
/// - `doi`: the DOI, as accepted by [`cleanDoi`].
/// - `options`: user agent and Crossref Plus token. A blank value counts as absent.
///
/// # Output
/// Returns the request.
///
/// # Errors
/// Returns [`ProviderError::InvalidDoi`] for text that is not a DOI, and [`ProviderError::InvalidHeader`] for a user agent or token that is not printable ASCII.
pub fn buildRequest(provider: Provider, doi: &str, options: &RequestOptions) -> Result<HttpRequest, ProviderError> {
	let doi = cleanDoi(doi)?;
	let url = match provider {
		Provider::Crossref => format!("{crossrefApi}{}", percentEncode(doi, b"")),
		Provider::DataCite => {
			let dotSegment = doi.split('/').any(|segment| segment == "." || segment == "..");
			let keep: &[u8] = if dotSegment { b"" } else { b"/" };
			format!("{dataCiteApi}{}", percentEncode(doi, keep))
		}
	};

	let userAgent = checkHeaderValue("User-Agent", options.userAgent.as_deref())?.unwrap_or(defaultUserAgent);
	let mut headers = vec![("User-Agent", userAgent.to_owned()), ("Accept", "application/json".to_owned())];
	if provider == Provider::Crossref
		&& let Some(token) = checkHeaderValue("Crossref-Plus-API-Token", options.plusToken.as_deref())?
	{
		// Zettel.jl sends the second name too, for compatibility.
		headers.push(("Crossref-Plus-API-Token", format!("Bearer {token}")));
		headers.push(("crossref-api-key", format!("Bearer {token}")));
	}
	return Ok(HttpRequest { url, headers });
}


/// Percent-encodes every byte of `text` but the unreserved characters of RFC 3986 and those in `keep`.
///
/// # Inputs
/// - `text`: the text to encode, taken as UTF-8.
/// - `keep`: further ASCII bytes to leave as they are.
///
/// # Output
/// Returns the encoded text.
pub(crate) fn percentEncode(text: &str, keep: &[u8]) -> String {
	let mut out = String::with_capacity(text.len());
	for byte in text.bytes() {
		if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) || keep.contains(&byte) {
			out.push(char::from(byte));
		} else {
			out.push_str(&format!("%{byte:02X}"));
		}
	}
	return out;
}


/// Checks a header value given by the caller.
///
/// # Inputs
/// - `name`: name of the header, for the error.
/// - `value`: the value, if any.
///
/// # Output
/// Returns the trimmed value, or `None` when it is absent or blank.
///
/// # Errors
/// Returns [`ProviderError::InvalidHeader`] when the value is not printable ASCII, so that it cannot add a header line.
pub(crate) fn checkHeaderValue<'a>(name: &'static str, value: Option<&'a str>) -> Result<Option<&'a str>, ProviderError> {
	let Some(value) = value.map(str::trim).filter(|v| ! v.is_empty()) else {
		return Ok(None);
	};
	if ! value.bytes().all(|b| b == b' ' || b.is_ascii_graphic()) {
		return Err(ProviderError::InvalidHeader(name));
	}
	return Ok(Some(value));
}


// --------------------------------------------------------------------------------------------- //
