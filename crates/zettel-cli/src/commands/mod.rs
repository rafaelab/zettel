//! The subcommands.
//! Each handler turns its arguments into one core request, or into a few of them for the `.aux` and `.bbl` files, and leaves the rest to `job`.

#[cfg(feature = "fetch")]
pub mod add;
mod auxFile;
mod bibliography;
mod change;
mod editing;
#[cfg(feature = "fetch")]
pub mod fetch;
mod job;

use zettel_core::{Diagnostic, Failure};

use crate::cli::{Cli, Command};


// --------------------------------------------------------------------------------------------- //
//
/// What a run has reported so far, and the file that its locations refer to.
///
/// `diagnostics` holds what has been reported, in order.
/// `source` is the single input file, when there is one, for the locations of diagnostics.
#[derive(Debug, Default)]
pub struct Session {
	pub diagnostics: Vec<Diagnostic>,
	pub source: Option<String>,
}


impl Session {
	/// Records `diagnostic` in the session.
	///
	/// # Inputs
	/// - `diagnostic`: the diagnostic to add, after those already recorded.
	pub fn push(&mut self, diagnostic: Diagnostic) {
		self.diagnostics.push(diagnostic);
	}
}


// --------------------------------------------------------------------------------------------- //
//
/// Carries out the subcommand of `cli`.
///
/// # Inputs
/// - `cli`: the parsed command line, whose subcommand is run.
/// - `session`: receives the diagnostics of the run.
///
/// # Output
/// Returns the result of the handler of the subcommand.
///
/// # Errors
/// Returns the [Failure] of the handler when the subcommand fails.
pub fn dispatch(cli: &Cli, session: &mut Session) -> Result<(), Failure> {
	return match &cli.command {
		Command::Convert(args) => bibliography::convert(args, session),
		Command::Validate(args) => bibliography::validate(args, session),
		Command::Normalise(args) => bibliography::normalise(args, session),
		Command::Sort(args) => bibliography::sort(args, session),
		Command::Search(args) => bibliography::search(args, session),
		Command::Get(args) => bibliography::get(args, session),
		Command::Merge(args) => bibliography::merge(args, session),
		Command::Duplicates(args) => bibliography::runDuplicates(args, session),
		Command::Deduplicate(args) => bibliography::deduplicate(args, session),
		Command::Keys(args) => bibliography::runKeys(args, session),
		Command::Aux(args) => auxFile::runAux(args, session),
		Command::Bbl(args) => auxFile::runBbl(args, session),
		Command::Cited(args) => auxFile::runCited(args, session),
		Command::BblKeys(args) => auxFile::runBblKeys(args, session),
		Command::Remove(args) => change::remove(args, session),
		Command::Rename(args) => change::rename(args, session),
		#[cfg(feature = "fetch")]
		Command::Fetch(args) => fetch::fetch(args, &crate::transport::Http::new(), session),
		#[cfg(feature = "fetch")]
		Command::Add(args) => add::add(args, &crate::transport::Http::new(), add::readScixToken(), session),
	};
}


// --------------------------------------------------------------------------------------------- //
