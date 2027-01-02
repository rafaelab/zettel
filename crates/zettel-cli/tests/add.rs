//! Tests of `add` on files, with saved responses in place of the network.

#![cfg(feature = "fetch")]

use std::cell::Cell;
use std::fs;
use std::path::PathBuf;

use clap::Parser;
use zettel_cli::cli::{Cli, Command};
use zettel_cli::commands::Session;
use zettel_cli::commands::add::add;
use zettel_cli::exit::Status;
use zettel_providers::{HttpRequest, HttpResponse, Transport, TransportError};


// --------------------------------------------------------------------------------------------- //
//                                             setup                                             //
// --------------------------------------------------------------------------------------------- //


const crossref: &[u8] = include_bytes!("../../zettel-providers/tests/data/crossref-einstein1905.json");
const arxiv: &[u8] = include_bytes!("../../zettel-providers/tests/data/arxiv-1207.7214.xml");
const arxivUnknown: &[u8] = include_bytes!("../../zettel-providers/tests/data/arxiv-unknown.xml");
const scix: &[u8] = include_bytes!("../../zettel-providers/tests/data/scix-article.json");

const einstein: &str = "10.1002/andp.19053221004";


/// A library with what a rewriting of the whole file would change: comments, macros, spacing, a repeated field, and an odd order.
const library: &str = r#"% My library: do not reorder.
@string{adp = "Annalen der Physik"}

@comment{ jabref-meta: databaseType:bibtex; }

@Article { myEinstein,
   title   = "Zur Elektrodynamik bewegter K{\"o}rper" ,
   AUTHOR  = {Einstein, A.},
   journal = adp,
   year    = 1905,
   volume  = {322},  number = {10},
   pages   = {891--921},
   publisher = {Wiley},
   url     = {https://doi.org/10.1002/andp.19053221004},
   doi     = {https://doi.org/10.1002/ANDP.19053221004}
}

% a comment
Some text between the entries.
@book{other, title = {One}, title = {Two}, author = {Doe, J.}, year = 2000, publisher = {P}}
"#;


/// A file of one test, removed when it ends.
struct Library(PathBuf);

impl Library {
	/// Writes `text` to a new file, named after the test.
	fn new(name: &str, text: &str) -> Self {
		let path = std::env::temp_dir().join(format!("zettel-add-{}-{name}.bib", std::process::id()));
		fs::write(&path, text).unwrap();
		return Self(path);
	}

	/// Reads the file.
	fn read(&self) -> String {
		return fs::read_to_string(&self.0).unwrap();
	}

	/// Runs `add` on the file with `options`, and gives the exit status and the codes reported.
	fn add(&self, transport: &dyn Transport, options: &[&str]) -> (Status, Vec<String>) {
		let mut session = Session::default();
		let arguments = ["zettel", "add", self.0.to_str().unwrap()];
		let cli = Cli::try_parse_from(arguments.iter().chain(options)).unwrap();
		let Command::Add(args) = cli.command else { panic!("not add") };
		let failed = match add(&args, transport, Some("token".to_owned()), &mut session) {
			Ok(()) => false,
			Err(failure) => {
				session.diagnostics.extend(failure.diagnostics);
				true
			}
		};
		return (Status::computeStatus(&session.diagnostics, failed), session.diagnostics.iter().map(|d| d.getCode().to_owned()).collect());
	}
}

impl Drop for Library {
	fn drop(&mut self) {
		let _ = fs::remove_file(&self.0);
	}
}


/// Answers every request with one body, and counts them.
struct Saved(&'static [u8], Cell<usize>);

impl Saved {
	fn new(body: &'static [u8]) -> Self {
		return Self(body, Cell::new(0));
	}
}

impl Transport for Saved {
	fn get(&self, _: &HttpRequest) -> Result<HttpResponse, TransportError> {
		self.1.set(self.1.get() + 1);
		return Ok(HttpResponse { status: 200, body: self.0.to_vec() });
	}
}


// --------------------------------------------------------------------------------------------- //
//                                       preview and update                                      //
// --------------------------------------------------------------------------------------------- //


#[test]
fn aPreviewLeavesTheFileAlone() {
	let file = Library::new("preview", library);
	let modified = fs::metadata(&file.0).unwrap().modified().unwrap();
	for options in [&[einstein][..], &[einstein, "--json"], &[einstein, "--replace-field", "pages"]] {
		assert_eq!(file.add(&Saved::new(crossref), options).0, Status::Success);
	}
	assert_eq!(file.read(), library);
	assert_eq!(fs::metadata(&file.0).unwrap().modified().unwrap(), modified);
}


#[test]
fn anUpdateChangesOnlyItsField() {
	let file = Library::new("update", library);
	assert_eq!(file.add(&Saved::new(crossref), &[einstein, "--in-place"]).0, Status::Success);
	let updated = file.read();
	// Only the missing ISSN is added; the page range, which is written differently, is kept.
	let start = library.bytes().zip(updated.bytes()).take_while(|(a, b)| a == b).count();
	let end = library.bytes().rev().zip(updated.bytes().rev()).take_while(|(a, b)| a == b).count().min(library.len() - start);
	let (removed, added) = (&library[start .. library.len() - end], &updated[start .. updated.len() - end]);
	assert_eq!(removed, "");
	assert!(added.contains("issn") && added.contains("0003-3804") && added.matches('=').count() == 1, "{added:?}");

	// Again: nothing changes, and nothing is written.
	let modified = fs::metadata(&file.0).unwrap().modified().unwrap();
	assert_eq!(file.add(&Saved::new(crossref), &[einstein, "--in-place"]).0, Status::Success);
	assert_eq!(file.read(), updated);
	assert_eq!(fs::metadata(&file.0).unwrap().modified().unwrap(), modified);

	// A value of the library gives way only on request.
	assert_eq!(file.add(&Saved::new(crossref), &[einstein, "--in-place", "--replace-field", "pages"]).0, Status::Success);
	assert_eq!(file.read(), updated.replace("891--921", "891-921"));
}


#[test]
fn aFileThatChangesMeanwhileIsNotOverwritten() {
	/// Saves another version of the file while the request is under way.
	struct Editor<'a>(&'a Library);
	impl Transport for Editor<'_> {
		fn get(&self, _: &HttpRequest) -> Result<HttpResponse, TransportError> {
			fs::write(&self.0.0, "% new\n").unwrap();
			return Ok(HttpResponse { status: 200, body: crossref.to_vec() });
		}
	}
	let file = Library::new("race", library);
	let (status, codes) = file.add(&Editor(&file), &[einstein, "--in-place"]);
	assert_eq!((status, codes.last().unwrap().as_str()), (Status::Io, "cli.io.changed"));
	assert_eq!(file.read(), "% new\n");
}


// --------------------------------------------------------------------------------------------- //
//                                     new entries and choices                                   //
// --------------------------------------------------------------------------------------------- //


#[test]
fn aNewEntryIsAppendedWithAFreeKey() {
	let taken = "% head\n@book{einstein1905a, title = {Something else}, author = {Einstein, A.}, year = 1905, publisher = {P}}\n";
	let file = Library::new("new", taken);
	assert_eq!(file.add(&Saved::new(crossref), &[einstein, "--in-place"]).0, Status::Success);
	let once = file.read();
	assert!(once.starts_with(taken) && once.contains("@article{einstein1905b,"), "{once}");
	assert!(! once.contains("score") && ! once.contains("is-referenced-by-count"), "{once}");
	// The same work in another form of its DOI, even as a new entry, is found again.
	for options in [&["https://doi.org/10.1002/ANDP.19053221004", "--in-place"][..], &[einstein, "--new", "--in-place"]] {
		assert_eq!(file.add(&Saved::new(crossref), options).0, Status::Success);
		assert_eq!(file.read(), once);
	}
}


#[test]
fn aProbableMatchWaitsForAChoice() {
	let alike = "@article{mine, title = {Zur Elektrodynamik bewegter Körper}, author = {Einstein, A.}, year = 1905}\n";
	let file = Library::new("choice", alike);
	let (status, codes) = file.add(&Saved::new(crossref), &[einstein]);
	assert_eq!((status, codes.last().unwrap().as_str()), (Status::Success, "add.needsChoice"));
	let (status, codes) = file.add(&Saved::new(crossref), &[einstein, "--in-place"]);
	assert_eq!((status, codes.last().unwrap().as_str()), (Status::InvalidData, "add.needsChoice"));
	assert_eq!(file.read(), alike);

	assert_eq!(file.add(&Saved::new(crossref), &[einstein, "--key", "mine", "--in-place"]).0, Status::Success);
	assert!(file.read().starts_with("@article{mine,") && file.read().contains(einstein));

	let file = Library::new("choice-new", alike);
	assert_eq!(file.add(&Saved::new(crossref), &[einstein, "--new", "--in-place"]).0, Status::Success);
	assert!(file.read().starts_with(alike) && file.read().contains("@article{einstein1905a,"));
}


#[test]
fn otherProvidersAddEntriesToo() {
	let file = Library::new("providers", "");
	assert_eq!(file.add(&Saved::new(arxiv), &["https://arxiv.org/abs/1207.7214", "--in-place"]).0, Status::Success);
	assert_eq!(file.add(&Saved::new(scix), &["https://scixplorer.org/abs/2024JTst....7..123D/abstract", "--in-place"]).0, Status::Success);
	let text = file.read();
	assert!(text.contains("eprint = {1207.7214}") && text.contains("10.5555/sample"), "{text}");
	// The preprint of a work that is there is an update of its entry, by any identifier that the record names.
	assert_eq!(file.add(&Saved::new(scix), &["2024JTst....7..123D", "--in-place"]).0, Status::Success);
	assert_eq!(file.read(), text);
}


// --------------------------------------------------------------------------------------------- //
//                                             errors                                            //
// --------------------------------------------------------------------------------------------- //


#[test]
fn whatCannotWorkIsToldBeforeAnyRequest() {
	let file = Library::new("usage", library);
	let transport = Saved::new(crossref);
	assert_eq!(file.add(&transport, &["nonsense"]).0, Status::Usage);
	let (status, codes) = file.add(&transport, &["1207.7214", "--provider", "crossref"]);
	assert_eq!((status, codes.last().unwrap().as_str()), (Status::Usage, "provider.wrongSource"));
	for (name, options) in [("-", &["--in-place"][..]), ("refs.json", &[])] {
		let cli = Cli::try_parse_from(["zettel", "add", name, einstein].iter().chain(options)).unwrap();
		let Command::Add(args) = cli.command else { panic!("not add") };
		let failure = add(&args, &transport, None, &mut Session::default()).unwrap_err();
		assert_eq!(failure.diagnostics[0].getCode(), "cli.usage");
	}
	assert_eq!(transport.1.get(), 0);
	assert!(Cli::try_parse_from(["zettel", "add", "x.bib", einstein, "--key", "a", "--new"]).is_err());
	assert!(Cli::try_parse_from(["zettel", "add", "x.bib", einstein, "--provider", "inspire"]).is_err());
}


#[test]
fn failuresLeaveTheFileAlone() {
	let file = Library::new("errors", library);
	for (body, options, status, code) in [
		(arxivUnknown, &["2501.99999", "--in-place"][..], Status::Io, "provider.notFound"),
		(crossref, &[einstein, "--in-place", "--key", "none"], Status::InvalidData, "add.noSuchKey"),
		(crossref, &[einstein, "--in-place", "--replace-field", "month"], Status::InvalidData, "add.noSuchField"),
		// The record is not the one asked for.
		(crossref, &["10.5555/other", "--in-place"], Status::InvalidData, "add.needsChoice"),
	] {
		let (found, codes) = file.add(&Saved::new(body), options);
		assert_eq!((found, codes.last().unwrap().as_str()), (status, code));
		assert_eq!(file.read(), library);
	}

	let cli = Cli::try_parse_from(["zettel".as_ref(), "add".as_ref(), file.0.as_os_str(), "2024JTst....7..123D".as_ref()]).unwrap();
	let Command::Add(args) = cli.command else { panic!("not add") };
	let failure = add(&args, &Saved::new(scix), None, &mut Session::default()).unwrap_err();
	assert!(failure.diagnostics[0].getCode() == "provider.missingToken" && failure.diagnostics[0].getMessage().contains("SCIX_TOKEN"));
}


// --------------------------------------------------------------------------------------------- //
