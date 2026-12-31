//! The work of [`zettelBuildDoiRequest`](crate::zettelBuildDoiRequest) and [`zettelParseDoiResponse`](crate::zettelParseDoiResponse): reading their request and asking `zettel-providers`.
//!
//! Nothing here uses the network: the caller sends the request and gives the answer back.
//! No message repeats the value of a member of the request other than `provider` and `doi`, so that a token cannot reach a diagnostic.

use serde_json::{Value, json};
use zettel_core::{Bibliography, Failure, Format, RenderOptions, render};
use zettel_providers::{HttpRequest, HttpResponse, Provider, RequestOptions, Transport, TransportError, buildRequest, fetch};

use crate::{Outcome, buildRefusal};


// --------------------------------------------------------------------------------------------- //
//                                             types                                             //
// --------------------------------------------------------------------------------------------- //


/// A request about one DOI.
///
/// # Fields
/// - `provider`: the provider to ask.
/// - `doi`: the DOI, as given.
/// - `options`: user agent and Crossref Plus token.
struct DoiRequest {
	provider: Provider,
	doi: String,
	options: RequestOptions,
}

impl DoiRequest {
	/// Reads the JSON object `{"provider", "doi", "userAgent"?, "plusToken"?}`.
	///
	/// An optional member may be `null`, which counts as absent.
	///
	/// # Inputs
	/// - `json`: the bytes of the object.
	///
	/// # Output
	/// Returns the request.
	///
	/// # Errors
	/// Returns `request.invalid` when `json` is not such an object, and `provider.unknownProvider` for a provider that is not supported, as a [`Failure`].
	fn parseJson(json: &[u8]) -> Result<Self, Failure> {
		// A syntax error of `serde_json` gives a place and repeats nothing of the text.
		let document: Value = serde_json::from_slice(json).map_err(|error| buildRefusal("request.invalid", error.to_string()))?;
		let Value::Object(mut members) = document else {
			return Err(buildRefusal("request.invalid", "the request is not a JSON object"));
		};
		let mut take = |name: &str| match members.remove(name) {
			None | Some(Value::Null) => Ok(None),
			Some(Value::String(text)) => Ok(Some(text)),
			Some(_) => Err(buildRefusal("request.invalid", format!("the member `{name}` is not a string"))),
		};
		let (provider, doi) = (take("provider")?, take("doi")?);
		let options = RequestOptions { userAgent: take("userAgent")?, plusToken: take("plusToken")? };
		if ! members.is_empty() {
			return Err(buildRefusal("request.invalid", "unknown member: the members are provider, doi, userAgent, and plusToken"));
		}
		let Some(provider) = provider else {
			return Err(buildRefusal("request.invalid", "the member `provider` is missing"));
		};
		let Some(doi) = doi else {
			return Err(buildRefusal("request.invalid", "the member `doi` is missing"));
		};
		return Ok(Self { provider: provider.parse()?, doi, options });
	}
}


// --------------------------------------------------------------------------------------------- //
//
/// A [`Transport`] that sends nothing and gives the answer that the caller already has.
///
/// # Fields
/// - `status`: the HTTP status of the answer.
/// - `body`: the bytes of its body.
struct Replay<'a> {
	status: u16,
	body: &'a [u8],
}

impl Transport for Replay<'_> {
	fn get(&self, _: &HttpRequest) -> Result<HttpResponse, TransportError> {
		return Ok(HttpResponse { status: self.status, body: self.body.to_vec() });
	}
}


// --------------------------------------------------------------------------------------------- //
//                                           operations                                          //
// --------------------------------------------------------------------------------------------- //


/// Builds the HTTP request that the caller has to send.
///
/// # Inputs
/// - `request`: the DOI request, as JSON.
///
/// # Output
/// Returns the JSON object `{"url", "headers": [[name, value], ...]}` and no diagnostics.
/// The headers hold the token, if one was given.
///
/// # Errors
/// Returns the [`Failure`] of reading `request` or of [`buildRequest`].
pub(crate) fn computeRequest(request: &[u8]) -> Outcome {
	let DoiRequest { provider, doi, options } = DoiRequest::parseJson(request)?;
	let built = buildRequest(provider, &doi, &options)?;
	let output = json!({"url": built.url, "headers": built.headers});
	return Ok((output.to_string().into_bytes(), Vec::new()));
}


// --------------------------------------------------------------------------------------------- //
//
/// Reads the answer of a provider and writes its entry as the `fetch` command does.
///
/// # Inputs
/// - `request`: the DOI request, as JSON.
/// - `status`: the HTTP status of the answer.
/// - `body`: the bytes of its body.
///
/// # Output
/// Returns a version 1 JSON document with one entry, and the diagnostics.
///
/// # Errors
/// Returns the [`Failure`] of reading `request`, of [`fetch`], or of writing the entry.
pub(crate) fn computeEntry(request: &[u8], status: u16, body: &[u8]) -> Outcome {
	let DoiRequest { provider, doi, options } = DoiRequest::parseJson(request)?;
	let fetched = fetch(&Replay { status, body }, provider, &doi, &options)?;

	let mut bibliography = Bibliography::new();
	bibliography.push(fetched.value);
	let written = render(&bibliography, Format::Json, &RenderOptions::default())?;
	let mut diagnostics = fetched.diagnostics;
	diagnostics.extend(written.diagnostics);
	return Ok((written.value, diagnostics));
}


// --------------------------------------------------------------------------------------------- //
