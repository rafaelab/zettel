//! The HTTP client behind `fetch` and `add`: the [Transport] of the providers, on `ureq`.

use std::time::Duration;
use zettel_providers::{HttpRequest, HttpResponse, Transport, TransportError};


// --------------------------------------------------------------------------------------------- //
//
/// The longest time that one request may take, redirects included.
const timeout: Duration = Duration::from_secs(30);


/// The largest answer that is read, in bytes.
const bodyLimit: u64 = 16 * 1024 * 1024;


/// The number of redirects that are followed for a request without a secret header.
const redirects: u32 = 5;


// --------------------------------------------------------------------------------------------- //
//
/// Sends requests over HTTPS.
///
/// `httpsOnly` refuses plain HTTP.
/// Only the tests clear it.
pub struct Http {
	httpsOnly: bool,
}


impl Http {
	/// A client that uses HTTPS only.
	///
	/// # Output
	/// Returns the client.
	/// The proxy variables of the environment apply.
	pub fn new() -> Self {
		return Self { httpsOnly: true };
	}
}


impl Default for Http {
	fn default() -> Self {
		return Self::new();
	}
}


impl Transport for Http {
	fn get(&self, request: &HttpRequest) -> Result<HttpResponse, TransportError> {
		// `ureq` would forward headers of our own to another host, so a request with one follows no redirect.
		let public = request.headers.iter().all(|(name, _)| matches!(*name, "User-Agent" | "Accept"));
		let agent: ureq::Agent = ureq::Agent::config_builder().timeout_global(Some(timeout)).https_only(self.httpsOnly).http_status_as_error(false).max_redirects(if public { redirects } else { 0 }).max_redirects_will_error(false).build().into();

		let mut call = agent.get(&request.url);
		for (name, value) in &request.headers {
			call = call.header(*name, value);
		}
		let failed = |error: ureq::Error| TransportError(error.to_string());
		let mut response = call.call().map_err(failed)?;
		let status = response.status().as_u16();
		let body = response.body_mut().with_config().limit(bodyLimit).read_to_vec().map_err(failed)?;
		return Ok(HttpResponse { status, body });
	}
}


// --------------------------------------------------------------------------------------------- //
//                                             tests                                             //
// --------------------------------------------------------------------------------------------- //


#[cfg(test)]
#[path = "../tests/unit/transport.rs"]
mod tests;


// --------------------------------------------------------------------------------------------- //
