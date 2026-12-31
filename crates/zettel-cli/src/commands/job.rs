//! The path shared by the commands that run one core request: resolving the inputs and the output, refusing to overwrite an input, reading, executing, and writing.
//!
//! Nothing is written when the response carries an error. An input is replaced only by `--in-place`; any other existing file named as an output is overwritten. The `--removed` file is written first, and the output only if that succeeds.

use std::path::{Path, PathBuf};

use zettel_core::operations::execute::{FormatName, Input, Operation, ProfileName, ReadOptions, Request, WriteOptions, execute};
use zettel_core::{Failure, Profile, Severity};

use super::Session;
use crate::cli::{ParseArgs, ReadArgs, WriteArgs};
use crate::diagnostics::{failure, note, usage};
use crate::files;

/// An input: a path (or `-`) and the format it is read as.
#[derive(Debug, Clone)]
pub struct Source {
	pub path: PathBuf,
	pub format: FormatName,
}

/// Where a result is written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Destination {
	Stdout,
	/// `inPlace` when the file is one of the inputs, which the command replaces.
	File {
		path: PathBuf,
		inPlace: bool,
	},
}

/// What a run does with its response.
#[derive(Debug, Clone)]
pub enum Sink {
	/// A bibliography, with the removed entries as a file when `removed` is given.
	Bibliography { destination: Destination, removed: Option<PathBuf> },
	/// Plain text, such as a `.bbl` file.
	Text(Destination),
	/// The report as JSON on standard output, for operations that write no bibliography.
	Report,
}

/// One core request, with what to read and where to write.
pub struct Job {
	pub operation: Operation,
	pub sources: Vec<Source>,
	pub read: ReadOptions,
	pub write: WriteOptions,
	pub sink: Sink,
	/// Whether JSON and YAML output keeps the layout of the single input.
	pub keepLayout: bool,
	/// Files that the operation reads besides `sources`, for the overwrite check.
	pub alsoRead: Vec<PathBuf>,
}

/// Resolves each path to a format: `from` when given, otherwise its extension.
pub fn sources(paths: &[PathBuf], from: Option<FormatName>) -> Result<Vec<Source>, Failure> {
	if paths.iter().filter(|p| files::isDash(p)).count() > 1 {
		return Err(usage("standard input can be read only once"));
	}
	paths
		.iter()
		.map(|path| {
			let format =
				from.or_else(|| files::formatOfPath(path)).ok_or_else(|| usage(format!("cannot tell the format of {}: give --from bib, json, or yaml", files::display(path))))?;
			Ok(Source { path: path.clone(), format })
		})
		.collect()
}

/// Where a bibliography goes, and in which format.
///
/// With `--in-place` the single input is replaced and keeps its format. With `-o` the format is `--to`, or else the extension of the output name. Without either, the result goes to standard output in `--to`, or else in the format of the input.
pub fn bibliographyDestination(write: &WriteArgs, sources: &[Source]) -> Result<(Destination, FormatName), Failure> {
	if write.inPlace {
		let [source] = sources else {
			return Err(usage("--in-place needs exactly one input file"));
		};
		if files::isDash(&source.path) {
			return Err(usage("--in-place cannot replace standard input"));
		}
		if write.to.is_some_and(|to| to != source.format) {
			return Err(usage("--in-place keeps the format of the input: leave out --to"));
		}
		let destination = Destination::File { path: source.path.clone(), inPlace: true };
		return Ok((destination, source.format));
	}
	match &write.output {
		Some(path) if !files::isDash(path) => {
			let format =
				write.to.or_else(|| files::formatOfPath(path)).ok_or_else(|| usage(format!("cannot tell the format of {}: give --to bib, json, or yaml", path.display())))?;
			let destination = Destination::File { path: path.clone(), inPlace: false };
			Ok((destination, format))
		}
		_ => {
			let format = write.to.or_else(|| sources.first().map(|s| s.format)).ok_or_else(|| usage("no input format: give --to"))?;
			Ok((Destination::Stdout, format))
		}
	}
}

/// Refuses `--in-place` for a command that selects entries: the others would be lost.
pub fn refuseInPlace(write: &WriteArgs) -> Result<(), Failure> {
	if write.inPlace {
		return Err(usage("--in-place would drop the entries that are not selected: use -o"));
	}
	Ok(())
}

/// The options that read a bibliography.
pub fn readOptions(parse: &ParseArgs) -> ReadOptions {
	ReadOptions { permissive: parse.permissive, nameFields: parse.nameFields.clone() }
}

/// The options that write a bibliography in `format`.
pub fn writeOptions(write: &WriteArgs, format: FormatName) -> WriteOptions {
	use zettel_core::operations::execute::{AllName, AllowLoss};
	let allowLoss = if write.allowLoss.iter().any(|code| code == "all") { AllowLoss::All(AllName::All) } else { AllowLoss::Codes(write.allowLoss.iter().cloned().collect()) };
	WriteOptions { format: Some(format), profile: write.profile.map(Into::into).unwrap_or_default(), macros: write.macros.into(), allowLoss, texAccents: write.texAccents }
}

/// A job that writes a bibliography.
pub fn bibliographyJob(operation: Operation, sources: Vec<Source>, read: &ReadArgs, write: &WriteArgs, removed: Option<PathBuf>) -> Result<Job, Failure> {
	let (destination, format) = bibliographyDestination(write, &sources)?;
	Ok(Job {
		operation,
		sources,
		read: readOptions(&read.parse),
		write: writeOptions(write, format),
		sink: Sink::Bibliography { destination, removed },
		keepLayout: write.inPlace && write.profile.is_none(),
		alsoRead: Vec::new(),
	})
}

/// A job whose response is a report, printed as JSON.
pub fn reportJob(operation: Operation, sources: Vec<Source>, read: &ParseArgs) -> Job {
	Job { operation, sources, read: readOptions(read), write: WriteOptions::default(), sink: Sink::Report, keepLayout: false, alsoRead: Vec::new() }
}

/// Carries out `job`, and writes or prints its result if it has no error.
pub fn run(job: Job, session: &mut Session) -> Result<(), Failure> {
	if let [only] = job.sources.as_slice() {
		session.source = Some(files::display(&only.path));
	}
	let reads: Vec<&Path> = job.sources.iter().map(|s| s.path.as_path()).chain(job.alsoRead.iter().map(PathBuf::as_path)).collect();
	checkOutputs(&job.sink, &reads)?;

	let inputs = job.sources.iter().map(|s| Ok(Input { format: s.format, data: files::readText(&s.path)? })).collect::<Result<Vec<Input>, Failure>>()?;
	// Only `extractCited` leaves its absent keys without a diagnostic of the core.
	let cites = matches!(job.operation, Operation::ExtractCited(_));
	let mut request = Request::new(job.operation, inputs);
	request.parse = job.read;
	request.output = job.write;
	if job.keepLayout
		&& let [input] = &request.inputs[..]
		&& zettel_core::profileOf(input.data.as_bytes(), input.format.into()) == Some(Profile::ZettelJl2)
	{
		request.output.profile = ProfileName::ZettelJl2;
	}

	let response = execute(&request)?;
	session.diagnostics.extend(response.diagnostics.iter().cloned());
	let failed = response.diagnostics.iter().any(|d| d.severity() == Severity::Error);
	if cites {
		for key in response.report.absent.iter().flatten() {
			let message = format!("the cited key {key:?} is in no library");
			session.push(note("cli.absent", Severity::Warning, message));
		}
	}

	match job.sink {
		Sink::Report => printReport(&response.report),
		// An error means that nothing is written, whatever the operation.
		_ if failed => Ok(()),
		Sink::Bibliography { destination, removed } => {
			for change in &response.report.renamed {
				let message = format!("citations to {:?} should now use {:?} (entry at position {})", change.from, change.to, change.position);
				session.push(note("cli.renamed", Severity::Info, message));
			}
			// First, so that no entry is dropped unless the record of it is written.
			if let Some(path) = removed {
				match &response.report.removed {
					Some(document) if files::isDash(&path) => writeStdout(document.as_bytes())?,
					Some(document) => writeFile(&path, document.as_bytes())?,
					None => {
						let message = format!("no entry was removed, so {} is not written", path.display());
						session.push(note("cli.noRemoved", Severity::Info, message));
					}
				}
			}
			writeTo(&destination, response.output.unwrap_or_default().as_bytes())
		}
		Sink::Text(destination) => writeTo(&destination, response.output.unwrap_or_default().as_bytes()),
	}
}

/// Prints a report as pretty JSON on standard output.
fn printReport(report: &zettel_core::operations::execute::Report) -> Result<(), Failure> {
	// A report of plain data cannot fail to serialise.
	let mut text = serde_json::to_string_pretty(report).unwrap_or_default();
	text.push('\n');
	writeStdout(text.as_bytes())
}

/// Prints `text` on standard output, for commands whose result is JSON built by the CLI.
pub fn writeStdout(bytes: &[u8]) -> Result<(), Failure> {
	files::writeStdout(bytes).map_err(|error| failure("cli.io.write", format!("cannot write to standard output: {error}")))
}

fn writeFile(path: &Path, bytes: &[u8]) -> Result<(), Failure> {
	files::writeAtomic(path, bytes).map_err(|error| failure("cli.io.write", format!("cannot write {}: {error}", path.display())))
}

fn writeTo(destination: &Destination, bytes: &[u8]) -> Result<(), Failure> {
	match destination {
		Destination::Stdout => writeStdout(bytes),
		Destination::File { path, .. } => writeFile(path, bytes),
	}
}

/// Refuses an output that names an input, unless it replaces that input by `--in-place`, and refuses `--removed` when it names the output or an input.
fn checkOutputs(sink: &Sink, reads: &[&Path]) -> Result<(), Failure> {
	let (destination, removed) = match sink {
		Sink::Bibliography { destination, removed } => (Some(destination), removed.as_deref()),
		Sink::Text(destination) => (Some(destination), None),
		Sink::Report => (None, None),
	};
	let mut written: Vec<&Path> = Vec::new();
	if let Some(Destination::File { path, inPlace: false }) = destination {
		refuseInput(path, reads)?;
		written.push(path);
	}
	if let Some(path) = removed {
		if files::isDash(path) {
			if destination == Some(&Destination::Stdout) {
				return Err(usage("standard output cannot take both the result and the --removed entries"));
			}
			return Ok(());
		}
		refuseInput(path, reads)?;
		if written.iter().any(|w| files::sameFile(w, path)) {
			return Err(usage(format!("{} is both the output and the --removed file", path.display())));
		}
	}
	Ok(())
}

fn refuseInput(path: &Path, reads: &[&Path]) -> Result<(), Failure> {
	let mut filesRead = reads.iter().filter(|read| !files::isDash(read));
	if filesRead.any(|read| files::sameFile(read, path)) {
		return Err(usage(format!("refusing to overwrite the input {}: name another output, or use --in-place", path.display())));
	}
	Ok(())
}

/// The destination of a text result: `output` when given (`-` is standard output), and otherwise the file `default`.
pub fn textDestination(output: Option<&PathBuf>, default: PathBuf) -> Destination {
	match output {
		Some(path) if !files::isDash(path) => Destination::File { path: path.clone(), inPlace: false },
		Some(_) => Destination::Stdout,
		None => Destination::File { path: default, inPlace: false },
	}
}
