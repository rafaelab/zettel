//! Handler of `fetch`: one entry from a DOI provider, written as a bibliography.

use zettel_core::operations::execute::{FormatName, Input, NoOptions, Operation, Request, execute};
use zettel_core::{Bibliography, Failure, Format, RenderOptions, Severity, render};
use zettel_providers::{RequestOptions, Transport};

use super::Session;
use super::job::{Destination, refuseInPlace, writeOptions, writeTo};
use crate::files;
use crate::cli::FetchArgs;


// --------------------------------------------------------------------------------------------- //
//
/// Handles `fetch`.
/// Without `--to` or an output name with a known extension, the output is BibTeX.
///
/// An existing output file is replaced, not appended to.
///
/// # Inputs
/// - `args`: the parsed `fetch` arguments.
/// - `transport`: what sends the request.
/// - `session`: receives the diagnostics of the provider and of the conversion.
///
/// # Output
/// Returns `Ok(())` after the entry has been written, or after an error has been recorded in `session`.
///
/// # Errors
/// Returns [Failure] when `--in-place` is given, when the entry cannot be retrieved, or when it cannot be written.
pub fn fetch(args: &FetchArgs, transport: &dyn Transport, session: &mut Session) -> Result<(), Failure> {
	refuseInPlace(&args.write)?;
	let path = args.write.output.as_ref().filter(|path| ! files::isDash(path));
	let format = args.write.to.or_else(|| path.and_then(|path| files::formatOfPath(path))).unwrap_or(FormatName::Bibtex);
	let destination = path.map_or(Destination::Stdout, |path| Destination::File { path: path.clone(), inPlace: false });

	let fetched = zettel_providers::fetch(transport, args.provider, &args.doi, &RequestOptions::default())?;
	session.diagnostics.extend(fetched.diagnostics);

	let mut bibliography = Bibliography::new();
	bibliography.push(fetched.value);
	let json = render(&bibliography, Format::Json, &RenderOptions::default())?;
	// A JSON document of the core is UTF-8.
	let data = String::from_utf8_lossy(&json.value).into_owned();
	let mut request = Request::new(Operation::Render(NoOptions::default()), vec![Input { format: FormatName::Json, data }]);
	request.output = writeOptions(&args.write, format);

	let response = execute(&request)?;
	let failed = response.diagnostics.iter().any(|d| d.getSeverity() == Severity::Error);
	session.diagnostics.extend(response.diagnostics);
	if failed {
		return Ok(());
	}
	return writeTo(&destination, response.output.unwrap_or_default().as_bytes());
}


// --------------------------------------------------------------------------------------------- //
//                                             tests                                             //
// --------------------------------------------------------------------------------------------- //


#[cfg(test)]
mod tests {
	use std::path::PathBuf;

	use clap::Parser;
	use zettel_providers::{HttpRequest, HttpResponse, TransportError};

	use super::*;
	use crate::cli::{Cli, Command};

	/// Answers every request with one synthetic Crossref record.
	struct Recorded;

	impl Transport for Recorded {
		fn get(&self, _: &HttpRequest) -> Result<HttpResponse, TransportError> {
			let body = br#"{"message": {"type": "journal-article", "DOI": "10.5555/x", "title": ["T"], "article-number": "012345", "author": [{"family": "Doe"}], "issued": {"date-parts": [[2001]]}}}"#;
			return Ok(HttpResponse { status: 200, body: body.to_vec() });
		}
	}

	#[test]
	fn outputWithoutAKnownFormatIsBibtex() {
		for output in ["-".to_owned(), std::env::temp_dir().join(format!("zettel-fetch-{}.txt", std::process::id())).display().to_string()] {
			let cli = Cli::try_parse_from(["zettel", "fetch", "10.5555/x", "-o", &output]).unwrap();
			let Command::Fetch(args) = cli.command else { panic!("not fetch") };
			fetch(&args, &Recorded, &mut Session::default()).unwrap();
			if output != "-" {
				assert!(std::fs::read_to_string(&output).unwrap().starts_with("@article"));
				let _ = std::fs::remove_file(&output);
			}
		}
	}

	#[test]
	fn fetchedEntryIsWritten() {
		let path: PathBuf = std::env::temp_dir().join(format!("zettel-fetch-{}.bib", std::process::id()));
		let cli = Cli::try_parse_from(["zettel".as_ref(), "fetch".as_ref(), "10.5555/x".as_ref(), "-o".as_ref(), path.as_os_str()]).unwrap();
		let Command::Fetch(args) = cli.command else { panic!("not fetch") };
		fetch(&args, &Recorded, &mut Session::default()).unwrap();
		let written = std::fs::read_to_string(&path).unwrap();
		let _ = std::fs::remove_file(&path);
		assert!(written.contains("@article{Doe2001,") && written.contains("012345") && written.contains("eid"), "{written}");
	}
}


// --------------------------------------------------------------------------------------------- //
