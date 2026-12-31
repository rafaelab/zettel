//! Handlers of the `.aux` and `.bbl` subcommands.
//!
//! The core parses the text of each file; this module finds the files.
//!
//! A `.aux` file's `\@input` files are read beside it, and the `\bibdata` libraries are looked up beside it as `.json`, `.yaml`, `.yml`, then `.bib`, the first that exists being used.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use zettel_core::latex::AuxData;
use zettel_core::operations::execute::{AuxOptions, BblKeyOptions, BblOptions, Operation, ReadOptions, Request, StyleChoice, WriteOptions, execute};
use zettel_core::{Diagnostic, Failure};

use super::Session;
use super::job::{Job, Sink, Source, buildBibliographyJob, readOptions, refuseInPlace, run, resolveSources, getTextDestination, writeStdout};
use crate::cli::{AuxArgs, BblArgs, BblKeysArgs, CitedArgs};
use crate::diagnostics::buildFailure;
use crate::files;


// --------------------------------------------------------------------------------------------- //
//
/// The extensions that a `\bibdata` name may stand for, in the order of lookup.
const libraryExtensions: [&str; 4] = ["json", "yaml", "yml", "bib"];


// --------------------------------------------------------------------------------------------- //
//
/// A `.aux` file, with the files that it includes.
///
/// # Fields
/// - `text`: the text of the `.aux` file.
/// - `files`: the `\@input` files that were found, by the name written in the `.aux` file.
/// - `read`: every file that was read, the `.aux` file first.
/// - `data`: what the core read in the `.aux` file.
/// - `diagnostics`: the diagnostics of the last reading by the core.
struct Aux {
	text: String,
	files: BTreeMap<String, String>,
	read: Vec<PathBuf>,
	data: AuxData,
	diagnostics: Vec<Diagnostic>,
}


/// Reads the `.aux` file at `path`, and the files it includes, as far as they exist.
/// Included files are found by the core's own reading, so files that they include are resolved too.
///
/// # Inputs
/// - `path`: the `.aux` file.
///   Its `\@input` files are read beside it.
///
/// # Output
/// Returns the text of the `.aux` file, the included files that were found, the paths read, and the core's data and diagnostics for the final text.
///
/// # Errors
/// Returns [Failure] when the `.aux` file cannot be read as text, when the core rejects the request, or when an included file exists but cannot be read.
fn load(path: &Path) -> Result<Aux, Failure> {
	let text = files::readText(path)?;
	let dir = files::getParentDir(path);
	let mut included = BTreeMap::new();
	let mut read = vec![path.to_path_buf()];
	// Parses again whenever new files were found, since they may include further files.
	loop {
		let request = Request::new(Operation::ParseAux(AuxOptions { aux: text.clone(), files: included.clone() }), Vec::new());
		let response = execute(&request)?;
		let data = response.report.aux.clone().unwrap_or_default();
		let mut found = false;
		for name in &data.missingInputs {
			if included.contains_key(name) {
				continue;
			}
			if let Some((path, contents)) = files::readIncluded(&dir, name)? {
				included.insert(name.clone(), contents);
				read.push(path);
				found = true;
			}
		}
		if ! found {
			return Ok(Aux { text, files: included, read, data, diagnostics: response.diagnostics });
		}
	}
}


// --------------------------------------------------------------------------------------------- //
//
/// Handles `aux`: prints what the `.aux` file cites and names, as JSON.
///
/// # Inputs
/// - `args`: the parsed `aux` arguments.
/// - `session`: receives the diagnostics of loading the file.
///
/// # Output
/// Returns `Ok(())` after writing `{"aux": ...}` to standard output.
///
/// # Errors
/// Returns [Failure] when the `.aux` file cannot be loaded, or when standard output cannot be written.
pub fn runAux(args: &AuxArgs, session: &mut Session) -> Result<(), Failure> {
	let loaded = load(&args.aux)?;
	session.diagnostics.extend(loaded.diagnostics);
	let mut text = serde_json::to_string_pretty(&serde_json::json!({ "aux": loaded.data })).unwrap_or_default();
	text.push('\n');
	return writeStdout(text.as_bytes());
}


// --------------------------------------------------------------------------------------------- //
//
/// Handles `bbl`: writes the `.bbl` file of a `.aux` file, from its libraries.
///
/// The libraries named by `\bibdata` are looked up beside the `.aux` file.
/// The `.bbl` goes to `-o` when given, and otherwise to the `.bbl` file beside the `.aux` file.
///
/// # Inputs
/// - `args`: the parsed `bbl` arguments.
/// - `session`: receives the diagnostics of the run.
///
/// # Output
/// Returns `Ok(())` after the job has run, whether it wrote the `.bbl` file or standard output.
///
/// # Errors
/// Returns [Failure] when the `.aux` file cannot be loaded, when a library named by `\bibdata` is missing, or when the job fails.
pub fn runBbl(args: &BblArgs, session: &mut Session) -> Result<(), Failure> {
	let loaded = load(&args.aux)?;
	session.diagnostics.extend(loaded.diagnostics.iter().cloned());
	let dir = files::getParentDir(&args.aux);
	let paths = loaded.data.bibdata.iter().map(|name| _findLibrary(&dir, name)).collect::<Result<Vec<PathBuf>, Failure>>()?;
	let sources: Vec<Source> = resolveSources(&paths, None)?;
	let style = args.style.clone().map(StyleChoice::Name);
	let operation = Operation::RenderBbl(BblOptions { aux: loaded.text, files: loaded.files, style });
	let default = args.aux.with_extension("bbl");
	let job = Job { operation, sources, read: readOptions(&args.parse), write: WriteOptions::default(), sink: Sink::Text(getTextDestination(args.output.as_ref(), default)), keepLayout: false, alsoRead: loaded.read };
	return run(job, session);
}


/// The library that `\bibdata{name}` names, beside the `.aux` file in `dir`.
///
/// A name that has a known extension is first taken as the file name itself.
///
/// # Inputs
/// - `dir`: directory containing the `.aux` file.
/// - `name`: the name given in `\bibdata`, with or without an extension.
///
/// # Output
/// Returns the first candidate that is a file: `name` itself when it has a known format, then `name` with each of `json`, `yaml`, `yml`, and `bib` in that order.
///
/// # Errors
/// Returns [Failure] with the code `cli.io.missingLibrary` when no candidate exists.
fn _findLibrary(dir: &Path, name: &str) -> Result<PathBuf, Failure> {
	let named = dir.join(name);
	if files::formatOfPath(&named).is_some() && named.is_file() {
		return Ok(named);
	}
	for extension in libraryExtensions {
		let path = dir.join(format!("{name}.{extension}"));
		if path.is_file() {
			return Ok(path);
		}
	}
	let looked: Vec<String> = libraryExtensions.iter().map(|extension| format!("{name}.{extension}")).collect();
	return Err(buildFailure("cli.io.missingLibrary", format!("no library for \\bibdata{{{name}}}: none of {} exists in {}", looked.join(", "), dir.display())));
}


// --------------------------------------------------------------------------------------------- //
//
/// Handles `cited`: the entries of a library that a `.bbl` file cites, in citation order.
///
/// # Inputs
/// - `args`: the parsed `cited` arguments.
/// - `session`: receives the diagnostics of the run.
///
/// # Output
/// Returns `Ok(())` after the job has run.
///
/// # Errors
/// Returns [Failure] when `--in-place` is given, when the `.bbl` file cannot be read, when the library cannot be read as a source, or when the job fails.
pub fn runCited(args: &CitedArgs, session: &mut Session) -> Result<(), Failure> {
	refuseInPlace(&args.write)?;
	let bbl = files::readText(&args.bbl)?;
	let sources = resolveSources(std::slice::from_ref(&args.library), args.read.from)?;
	let mut job = buildBibliographyJob(Operation::ExtractCited(BblKeyOptions { bbl }), sources, &args.read, &args.write, None)?;
	job.alsoRead.push(args.bbl.clone());
	return run(job, session);
}


// --------------------------------------------------------------------------------------------- //
//
/// Handles `bbl-keys`: prints the citation keys of a `.bbl` file, as JSON.
///
/// # Inputs
/// - `args`: the parsed `bbl-keys` arguments.
/// - `session`: receives the diagnostics of the run.
///
/// # Output
/// Returns `Ok(())` after the report has been printed.
///
/// # Errors
/// Returns [Failure] when the `.bbl` file cannot be read as text, or when the job fails.
pub fn runBblKeys(args: &BblKeysArgs, session: &mut Session) -> Result<(), Failure> {
	let bbl = files::readText(&args.bbl)?;
	let job = Job { operation: Operation::ParseBbl(BblKeyOptions { bbl }), sources: Vec::new(), read: ReadOptions::default(), write: WriteOptions::default(), sink: Sink::Report, keepLayout: false, alsoRead: vec![args.bbl.clone()] };
	return run(job, session);
}


// --------------------------------------------------------------------------------------------- //
