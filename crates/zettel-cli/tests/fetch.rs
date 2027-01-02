//! Tests of `fetch`, with a saved response in place of the network.

#![cfg(feature = "fetch")]

use std::path::PathBuf;

use clap::Parser;
use zettel_cli::cli::{Cli, Command};
use zettel_cli::commands::Session;
use zettel_cli::commands::fetch::fetch;
use zettel_providers::{HttpRequest, HttpResponse, Transport, TransportError};


// --------------------------------------------------------------------------------------------- //
//                                             setup                                             //
// --------------------------------------------------------------------------------------------- //


/// Answers every request with one synthetic Crossref record.
struct Recorded;

impl Transport for Recorded {
	fn get(&self, _: &HttpRequest) -> Result<HttpResponse, TransportError> {
		let body = br#"{"message": {"type": "journal-article", "DOI": "10.5555/x", "title": ["T"], "article-number": "012345", "author": [{"family": "Doe"}], "issued": {"date-parts": [[2001]]}}}"#;
		return Ok(HttpResponse { status: 200, body: body.to_vec() });
	}
}


// --------------------------------------------------------------------------------------------- //
//                                             tests                                             //
// --------------------------------------------------------------------------------------------- //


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


// --------------------------------------------------------------------------------------------- //
