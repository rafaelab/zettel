//! The path shared by the commands that run one core request: resolving the inputs and the output, refusing to overwrite an input, reading, executing, and writing.
//!
//! Nothing is written when the response carries an error.
//! An input is replaced only by `--in-place`; any other existing file named as an output is overwritten.
//! The `--removed` file is written first, and the output only if that succeeds.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use zettel_core::operations::execute::{AllowLoss, FormatName, Input, Operation, ProfileName, ReadOptions, Request, WriteOptions, execute};
use zettel_core::{Diagnostic, Failure, Profile, Severity};

use super::Session;
use crate::cli::{ParseArgs, ReadArgs, WriteArgs};
use crate::diagnostics::{buildFailure, buildNote, buildUsageFailure};
use crate::files;


// --------------------------------------------------------------------------------------------- //
//                                             types                                             //
// --------------------------------------------------------------------------------------------- //


/// An input: a path (or `-`) and the format it is read as.
///
/// `path` is the file, or `-` for standard input, and `format` is how it is read.
#[derive(Debug, Clone)]
pub struct Source {
	pub path: PathBuf,
	pub format: FormatName,
}


// --------------------------------------------------------------------------------------------- //
//
/// Where a result is written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Destination {
	Stdout,
	/// A file; `inPlace` when the file is one of the inputs, which the command replaces.
	File {
		path: PathBuf,
		inPlace: bool,
	},
}


// --------------------------------------------------------------------------------------------- //
//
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


// --------------------------------------------------------------------------------------------- //
//
/// One core request, with what to read and where to write.
///
/// # Fields
/// - `operation`: the core operation to run.
/// - `sources`: the inputs that are read for the request.
/// - `read`: the options that read the inputs.
/// - `write`: the options that write the result.
/// - `sink`: what is done with the response.
/// - `keepLayout`: whether JSON and YAML output keeps the layout of the single input.
/// - `alsoRead`: the files that the operation reads besides `sources`, for the overwrite check.
pub struct Job {
	pub operation: Operation,
	pub sources: Vec<Source>,
	pub read: ReadOptions,
	pub write: WriteOptions,
	pub sink: Sink,
	pub keepLayout: bool,
	pub alsoRead: Vec<PathBuf>,
}


// --------------------------------------------------------------------------------------------- //
//                                        preparing a job                                        //
// --------------------------------------------------------------------------------------------- //


/// Resolves each path to a format: `from` when given, otherwise its extension.
///
/// # Inputs
/// - `paths`: the input paths, or `-` for standard input.
/// - `from`: the format of every input, when given.
///
/// # Output
/// Returns one [Source] per path, in the same order.
///
/// # Errors
/// Returns [Failure] with a usage error when standard input is named more than once, or when the format of a path cannot be told.
pub fn resolveSources(paths: &[PathBuf], from: Option<FormatName>) -> Result<Vec<Source>, Failure> {
	if paths.iter().filter(|p| files::isDash(p)).count() > 1 {
		return Err(buildUsageFailure("standard input can be read only once"));
	}
	return paths
		.iter()
		.map(|path| {
			let format = from.or_else(|| files::formatOfPath(path)).ok_or_else(|| buildUsageFailure(format!("cannot tell the format of {}: give --from bib, json, jsonl, or yaml", files::display(path))))?;
			return Ok(Source { path: path.clone(), format });
		})
		.collect();
}


// --------------------------------------------------------------------------------------------- //
//
/// Where a bibliography goes, and in which format.
///
/// With `--in-place` the single input is replaced and keeps its format.
/// With `-o` the format is `--to`, or else the extension of the output name.
/// Without either, the result goes to standard output in `--to`, or else in the format of the input.
///
/// # Inputs
/// - `write`: the output options of the command.
/// - `sources`: the resolved inputs.
///
/// # Output
/// Returns the [Destination] and the [FormatName] of the result.
///
/// # Errors
/// Returns [Failure] with a usage error when `--in-place` does not name exactly one input that is not standard input, when `--in-place` is combined with a different `--to`, when the output format cannot be told, or when there is no input format.
pub fn getBibliographyDestination(write: &WriteArgs, sources: &[Source]) -> Result<(Destination, FormatName), Failure> {
	if write.inPlace {
		let [source] = sources else {
			return Err(buildUsageFailure("--in-place needs exactly one input file"));
		};
		if files::isDash(&source.path) {
			return Err(buildUsageFailure("--in-place cannot replace standard input"));
		}
		if write.to.is_some_and(|to| to != source.format) {
			return Err(buildUsageFailure("--in-place keeps the format of the input: leave out --to"));
		}
		let destination = Destination::File { path: source.path.clone(), inPlace: true };
		return Ok((destination, source.format));
	}
	return match &write.output {
		Some(path) if ! files::isDash(path) => {
			let format = write.to.or_else(|| files::formatOfPath(path)).ok_or_else(|| buildUsageFailure(format!("cannot tell the format of {}: give --to bib, json, jsonl, or yaml", path.display())))?;
			let destination = Destination::File { path: path.clone(), inPlace: false };
			Ok((destination, format))
		}
		_ => {
			let format = write.to.or_else(|| sources.first().map(|s| s.format)).ok_or_else(|| buildUsageFailure("no input format: give --to"))?;
			Ok((Destination::Stdout, format))
		}
	};
}


// --------------------------------------------------------------------------------------------- //
//
/// Refuses `--in-place` for a command that selects entries: the others would be lost.
///
/// # Inputs
/// - `write`: the output options of the command.
///
/// # Output
/// Returns `Ok(())` when `--in-place` is not given.
///
/// # Errors
/// Returns [Failure] with a usage error when `--in-place` is given.
pub fn refuseInPlace(write: &WriteArgs) -> Result<(), Failure> {
	if write.inPlace {
		return Err(buildUsageFailure("--in-place would drop the entries that are not selected: use -o"));
	}
	return Ok(());
}


// --------------------------------------------------------------------------------------------- //
//
/// The options that read a bibliography.
///
/// # Inputs
/// - `parse`: the parsing options given on the command line.
///
/// # Output
/// Returns the [ReadOptions] with the permissive flag and the name fields of `parse`.
pub fn readOptions(parse: &ParseArgs) -> ReadOptions {
	return ReadOptions { permissive: parse.permissive, nameFields: parse.nameFields.clone() };
}


// --------------------------------------------------------------------------------------------- //
//
/// The options that write a bibliography in `format`.
///
/// The loss codes in `--allow-loss` are passed on, except that the code `all` accepts every loss.
///
/// # Inputs
/// - `write`: the output options of the command.
/// - `format`: the format of the output.
///
/// # Output
/// Returns the [WriteOptions] for `format`, with the profile, macro handling, loss policy, and TeX accents of `write`.
pub fn writeOptions(write: &WriteArgs, format: FormatName) -> WriteOptions {
	use zettel_core::operations::execute::AllName;
	let allowLoss = if write.allowLoss.iter().any(|code| code == "all") { AllowLoss::All(AllName::All) } else { AllowLoss::Codes(write.allowLoss.iter().cloned().collect()) };
	return WriteOptions { format: Some(format), profile: write.profile.map(Into::into).unwrap_or_default(), macros: write.macros.into(), allowLoss, texAccents: (write.texAccents || write.utf8).then_some(write.texAccents) };
}


// --------------------------------------------------------------------------------------------- //
//
/// A job that writes a bibliography.
///
/// The job sets `keepLayout` when `--in-place` is given without `--profile`.
///
/// # Inputs
/// - `operation`: the core operation to run.
/// - `sources`: the resolved inputs.
/// - `read`: the reading options of the command.
/// - `write`: the output options of the command.
/// - `removed`: the file for the removed entries, when one is given.
///
/// # Output
/// Returns the [Job] that writes the result to the destination chosen by [getBibliographyDestination].
///
/// # Errors
/// Returns [Failure] when the destination cannot be chosen, as [getBibliographyDestination] reports.
pub fn buildBibliographyJob(operation: Operation, sources: Vec<Source>, read: &ReadArgs, write: &WriteArgs, removed: Option<PathBuf>) -> Result<Job, Failure> {
	let (destination, format) = getBibliographyDestination(write, &sources)?;
	return Ok(Job { operation, sources, read: readOptions(&read.parse), write: writeOptions(write, format), sink: Sink::Bibliography { destination, removed }, keepLayout: write.inPlace && write.profile.is_none(), alsoRead: Vec::new() });
}


// --------------------------------------------------------------------------------------------- //
//
/// A job whose response is a report, printed as JSON.
///
/// # Inputs
/// - `operation`: the core operation to run.
/// - `sources`: the resolved inputs.
/// - `read`: the parsing options of the command.
///
/// # Output
/// Returns the [Job] with the [Sink::Report] sink and default write options.
pub fn buildReportJob(operation: Operation, sources: Vec<Source>, read: &ParseArgs) -> Job {
	return Job { operation, sources, read: readOptions(read), write: WriteOptions::default(), sink: Sink::Report, keepLayout: false, alsoRead: Vec::new() };
}


// --------------------------------------------------------------------------------------------- //
//                                         running a job                                         //
// --------------------------------------------------------------------------------------------- //


/// Carries out `job`, and writes or prints its result if it has no error.
///
/// A report is printed even when the response carries an error.
/// Any other sink writes nothing in that case.
/// The diagnostics of the response are added to `session`, and the location of a single input is recorded there for them.
///
/// # Inputs
/// - `job`: the request to run, with its inputs, outputs, and sink.
/// - `session`: receives the diagnostics of the run and the name of the single input.
///
/// # Output
/// Returns `Ok(())` after the result has been written or printed.
///
/// # Errors
/// Returns [Failure] when an output would overwrite an input, when an input cannot be read, when the core rejects the request, or when a write or print fails.
pub fn run(job: Job, session: &mut Session) -> Result<(), Failure> {
	if let [only] = job.sources.as_slice() {
		session.source = Some(files::display(&only.path));
	}
	let reads: Vec<&Path> = job.sources.iter().map(|s| s.path.as_path()).chain(job.alsoRead.iter().map(PathBuf::as_path)).collect();
	_checkOutputs(&job.sink, &reads)?;

	let inputs = job.sources.iter().map(|s| Ok(Input { format: s.format, data: files::readText(&s.path)? })).collect::<Result<Vec<Input>, Failure>>()?;
	// Only `extractCited` leaves its absent keys without a diagnostic of the core.
	let cites = matches!(job.operation, Operation::ExtractCited(_));
	let mut request = Request::new(job.operation, inputs);
	request.parse = job.read;
	request.output = job.write;
	if job.keepLayout
		&& let [input] = &request.inputs[..]
		&& zettel_core::detectProfile(input.data.as_bytes(), input.format.into()) == Some(Profile::ZettelJl2)
	{
		request.output.profile = ProfileName::ZettelJl2;
	}

	// Reformatting BibTeX keeps the text that it cannot read, but not what reading leaves out.
	let reformats = matches!(request.operation, Operation::Render(_)) && matches!(&request.inputs[..], [input] if input.format == FormatName::Bibtex) && request.output.format == Some(FormatName::Bibtex);
	let response = execute(&request)?;
	session.diagnostics.extend(response.diagnostics.iter().cloned());
	if matches!(job.sink, Sink::Bibliography { destination: Destination::File { inPlace: true, .. }, .. }) {
		_refuseDiscarding(&response.diagnostics, &request.output.allowLoss, reformats)?;
	}
	let failed = response.diagnostics.iter().any(|d| d.getSeverity() == Severity::Error);
	if cites {
		for key in response.report.absent.iter().flatten() {
			let message = format!("the cited key {key:?} is in no library");
			session.push(buildNote("cli.absent", Severity::Warning, message));
		}
	}

	return match job.sink {
		Sink::Report => _printReport(&response.report),
		// An error means that nothing is written, whatever the operation.
		_ if failed => Ok(()),
		Sink::Bibliography { destination, removed } => {
			for change in &response.report.renamed {
				let message = format!("citations to {:?} should now use {:?} (entry at position {})", change.from, change.to, change.position);
				session.push(buildNote("cli.renamed", Severity::Info, message));
			}
			// First, so that no entry is dropped unless the record of it is written.
			if let Some(path) = removed {
				match &response.report.removed {
					Some(document) if files::isDash(&path) => writeStdout(document.as_bytes())?,
					Some(document) => writeFile(&path, document.as_bytes())?,
					None => {
						let message = format!("no entry was removed, so {} is not written", path.display());
						session.push(buildNote("cli.noRemoved", Severity::Info, message));
					}
				}
			}
			writeTo(&destination, response.output.unwrap_or_default().as_bytes())
		}
		Sink::Text(destination) => writeTo(&destination, response.output.unwrap_or_default().as_bytes()),
	};
}


/// Refuses to replace an input of which something was not read, unless `--allow-loss` names each such loss.
///
/// # Inputs
/// - `diagnostics`: those of the response.
/// - `allowed`: the losses that the user accepts.
/// - `reformats`: whether the source text is reformatted, which keeps the text that cannot be read (`bibtex.syntax`).
///
/// # Output
/// Returns `Ok(())` when nothing that was skipped is refused.
///
/// # Errors
/// Returns [Failure] with the code `convert.inPlaceLoss`, naming the lines and the codes to allow.
fn _refuseDiscarding(diagnostics: &[Diagnostic], allowed: &AllowLoss, reformats: bool) -> Result<(), Failure> {
	let refused: Vec<&Diagnostic> = diagnostics
		.iter()
		.filter(|d| d.isDiscardingInput())
		.filter(|d| ! (reformats && d.getCode() == "bibtex.syntax"))
		.filter(|d| match allowed {
			AllowLoss::All(_) => false,
			AllowLoss::Codes(codes) => ! codes.iter().any(|code| code == d.getCode()),
		})
		.collect();
	if refused.is_empty() {
		return Ok(());
	}
	let mut lines: Vec<String> = refused.iter().filter_map(|d| d.getLocation()).map(|l| l.getLine().to_string()).collect();
	lines.dedup();
	let codes: BTreeSet<&str> = refused.iter().map(|d| d.getCode()).collect();
	let place = if lines.is_empty() { String::new() } else { format!(" (see line {})", lines.join(", ")) };
	let message = format!("nothing is written: --in-place would delete what is not kept{place}. Repair the file, write to another with -o, or accept the loss with --allow-loss {}", codes.into_iter().collect::<Vec<_>>().join(","));
	return Err(buildFailure("convert.inPlaceLoss", message));
}


/// Prints a report as pretty JSON on standard output.
///
/// # Inputs
/// - `report`: the report to print.
///
/// # Output
/// Returns `Ok(())` after the JSON and a final newline are written.
///
/// # Errors
/// Returns [Failure] when standard output cannot be written.
fn _printReport(report: &zettel_core::operations::execute::Report) -> Result<(), Failure> {
	// A report of plain data cannot fail to serialise.
	let mut text = serde_json::to_string_pretty(report).unwrap_or_default();
	text.push('\n');
	return writeStdout(text.as_bytes());
}


/// Refuses an output that names an input, unless it replaces that input by `--in-place`, and refuses `--removed` when it names the output or an input.
///
/// # Inputs
/// - `sink`: what the run writes, with its destination and the `--removed` file.
/// - `reads`: every file that the run reads, standard input excepted.
///
/// # Output
/// Returns `Ok(())` when no output conflicts with an input or with the other output.
///
/// # Errors
/// Returns [Failure] with a usage error when an output would overwrite an input or the other output, or when standard output would take both the result and the `--removed` entries.
fn _checkOutputs(sink: &Sink, reads: &[&Path]) -> Result<(), Failure> {
	let (destination, removed) = match sink {
		Sink::Bibliography { destination, removed } => (Some(destination), removed.as_deref()),
		Sink::Text(destination) => (Some(destination), None),
		Sink::Report => (None, None),
	};
	let mut written: Vec<&Path> = Vec::new();
	if let Some(Destination::File { path, inPlace: false }) = destination {
		_refuseInput(path, reads)?;
		written.push(path);
	}
	if let Some(path) = removed {
		if files::isDash(path) {
			if destination == Some(&Destination::Stdout) {
				return Err(buildUsageFailure("standard output cannot take both the result and the --removed entries"));
			}
			return Ok(());
		}
		_refuseInput(path, reads)?;
		if written.iter().any(|w| files::isSameFile(w, path)) {
			return Err(buildUsageFailure(format!("{} is both the output and the --removed file", path.display())));
		}
	}
	return Ok(());
}


/// Refuses `path` when it names one of the files that are read.
///
/// # Inputs
/// - `path`: the output file to check.
/// - `reads`: the files that the run reads, standard input excepted.
///
/// # Output
/// Returns `Ok(())` when `path` names none of `reads`.
///
/// # Errors
/// Returns [Failure] with a usage error that suggests a different output or `--in-place`.
fn _refuseInput(path: &Path, reads: &[&Path]) -> Result<(), Failure> {
	let mut filesRead = reads.iter().filter(|read| ! files::isDash(read));
	if filesRead.any(|read| files::isSameFile(read, path)) {
		return Err(buildUsageFailure(format!("refusing to overwrite the input {}: name another output, or use --in-place", path.display())));
	}
	return Ok(());
}


// --------------------------------------------------------------------------------------------- //
//                                        writing results                                        //
// --------------------------------------------------------------------------------------------- //


/// Prints `bytes` on standard output, for commands whose result is JSON built by the CLI.
///
/// # Inputs
/// - `bytes`: the bytes to print.
///
/// # Output
/// Returns `Ok(())` once the bytes are written and flushed.
///
/// # Errors
/// Returns [Failure] with the code `cli.io.write` when standard output cannot be written.
pub fn writeStdout(bytes: &[u8]) -> Result<(), Failure> {
	return files::writeStdout(bytes).map_err(|error| buildFailure("cli.io.write", format!("cannot write to standard output: {error}")));
}


// --------------------------------------------------------------------------------------------- //
//
/// Writes `bytes` to the file at `path`, replacing it atomically.
///
/// # Inputs
/// - `path`: the file to write.
/// - `bytes`: the contents to write.
///
/// # Output
/// Returns `Ok(())` once the file has been replaced.
///
/// # Errors
/// Returns [Failure] with the code `cli.io.write` when the file cannot be written.
fn writeFile(path: &Path, bytes: &[u8]) -> Result<(), Failure> {
	return files::writeAtomic(path, bytes).map_err(|error| buildFailure("cli.io.write", format!("cannot write {}: {error}", path.display())));
}


// --------------------------------------------------------------------------------------------- //
//
/// Writes `bytes` to `destination`, which is standard output or a file.
///
/// # Inputs
/// - `destination`: where the bytes go.
/// - `bytes`: the contents to write.
///
/// # Output
/// Returns `Ok(())` once the bytes are written.
///
/// # Errors
/// Returns [Failure] when standard output or the file cannot be written.
pub fn writeTo(destination: &Destination, bytes: &[u8]) -> Result<(), Failure> {
	return match destination {
		Destination::Stdout => writeStdout(bytes),
		Destination::File { path, .. } => writeFile(path, bytes),
	};
}


// --------------------------------------------------------------------------------------------- //
//
/// The destination of a text result: `output` when given (`-` is standard output), and otherwise the file `default`.
///
/// # Inputs
/// - `output`: the path given with `-o`, when there is one.
/// - `default`: the file to write when `output` is not given.
///
/// # Output
/// Returns the [Destination] of the text result.
pub fn getTextDestination(output: Option<&PathBuf>, default: PathBuf) -> Destination {
	return match output {
		Some(path) if ! files::isDash(path) => Destination::File { path: path.clone(), inPlace: false },
		Some(_) => Destination::Stdout,
		None => Destination::File { path: default, inPlace: false },
	};
}


// --------------------------------------------------------------------------------------------- //
