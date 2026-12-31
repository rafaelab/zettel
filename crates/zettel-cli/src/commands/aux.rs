//! Handlers of the `.aux` and `.bbl` subcommands.
//!
//! The core parses the text of each file; this module finds the files. A `.aux` file's `\@input` files are read beside it, and the `\bibdata` libraries are looked up beside it as `.json`, `.yaml`, `.yml`, then `.bib`, the first that exists being used.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use zettel_core::latex::AuxData;
use zettel_core::operations::execute::{AuxOptions, BblKeyOptions, BblOptions, Operation, ReadOptions, Request, StyleChoice, WriteOptions, execute};
use zettel_core::{Diagnostic, Failure};

use super::Session;
use super::job::{Job, Sink, Source, bibliographyJob, readOptions, refuseInPlace, run, sources, textDestination, writeStdout};
use crate::cli::{AuxArgs, BblArgs, BblKeysArgs, CitedArgs};
use crate::diagnostics::failure;
use crate::files;

/// The extensions that a `\bibdata` name may stand for, in the order of lookup.
const libraryExtensions: [&str; 4] = ["json", "yaml", "yml", "bib"];

/// A `.aux` file, with the files that it includes.
struct Aux {
	text: String,
	/// The `\@input` files that were found, by the name written in the `.aux` file.
	files: BTreeMap<String, String>,
	/// Every file that was read, the `.aux` file first.
	read: Vec<PathBuf>,
	data: AuxData,
	diagnostics: Vec<Diagnostic>,
}

/// Reads the `.aux` file at `path`, and the files it includes, as far as they exist. Included files are found by the core's own reading, so files that they include are resolved too.
fn load(path: &Path) -> Result<Aux, Failure> {
	let text = files::readText(path)?;
	let dir = files::parentDir(path);
	let mut included = BTreeMap::new();
	let mut read = vec![path.to_path_buf()];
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
		if !found {
			return Ok(Aux { text, files: included, read, data, diagnostics: response.diagnostics });
		}
	}
}

/// The library that `\bibdata{name}` names, beside the `.aux` file in `dir`. A name that has a known extension is first taken as the file name itself.
fn libraryFor(dir: &Path, name: &str) -> Result<PathBuf, Failure> {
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
	Err(failure("cli.io.missingLibrary", format!("no library for \\bibdata{{{name}}}: none of {} exists in {}", looked.join(", "), dir.display())))
}

/// `aux`: prints what the `.aux` file cites and names, as JSON.
pub fn aux(args: &AuxArgs, session: &mut Session) -> Result<(), Failure> {
	let loaded = load(&args.aux)?;
	session.diagnostics.extend(loaded.diagnostics);
	let mut text = serde_json::to_string_pretty(&serde_json::json!({ "aux": loaded.data })).unwrap_or_default();
	text.push('\n');
	writeStdout(text.as_bytes())
}

/// `bbl`: writes the `.bbl` file of a `.aux` file, from its libraries.
pub fn bbl(args: &BblArgs, session: &mut Session) -> Result<(), Failure> {
	let loaded = load(&args.aux)?;
	session.diagnostics.extend(loaded.diagnostics.iter().cloned());
	let dir = files::parentDir(&args.aux);
	let paths = loaded.data.bibdata.iter().map(|name| libraryFor(&dir, name)).collect::<Result<Vec<PathBuf>, Failure>>()?;
	let sources: Vec<Source> = sources(&paths, None)?;
	let style = args.style.clone().map(StyleChoice::Name);
	let operation = Operation::RenderBbl(BblOptions { aux: loaded.text, files: loaded.files, style });
	let default = args.aux.with_extension("bbl");
	let job = Job {
		operation,
		sources,
		read: readOptions(&args.parse),
		write: WriteOptions::default(),
		sink: Sink::Text(textDestination(args.output.as_ref(), default)),
		keepLayout: false,
		alsoRead: loaded.read,
	};
	run(job, session)
}

/// `cited`: the entries of a library that a `.bbl` file cites, in citation order.
pub fn cited(args: &CitedArgs, session: &mut Session) -> Result<(), Failure> {
	refuseInPlace(&args.write)?;
	let bbl = files::readText(&args.bbl)?;
	let sources = sources(std::slice::from_ref(&args.library), args.read.from)?;
	let mut job = bibliographyJob(Operation::ExtractCited(BblKeyOptions { bbl }), sources, &args.read, &args.write, None)?;
	job.alsoRead.push(args.bbl.clone());
	run(job, session)
}

/// `bbl-keys`: the citation keys of a `.bbl` file, as JSON.
pub fn bblKeys(args: &BblKeysArgs, session: &mut Session) -> Result<(), Failure> {
	let bbl = files::readText(&args.bbl)?;
	let job = Job {
		operation: Operation::ParseBbl(BblKeyOptions { bbl }),
		sources: Vec::new(),
		read: ReadOptions::default(),
		write: WriteOptions::default(),
		sink: Sink::Report,
		keepLayout: false,
		alsoRead: vec![args.bbl.clone()],
	};
	run(job, session)
}
