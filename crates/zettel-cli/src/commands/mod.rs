//! The subcommands. Each handler turns its arguments into one core request, or into a few of them for the `.aux` and `.bbl` files, and leaves the rest to `job`.

mod aux;
mod bibliography;
#[cfg(feature = "fetch")]
mod fetch;
mod job;

use zettel_core::{Diagnostic, Failure};

use crate::cli::{Cli, Command};

/// What a run has reported so far, and the file that its locations refer to.
///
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
	match &cli.command {
		Command::Convert(args) => bibliography::convert(args, session),
		Command::Validate(args) => bibliography::validate(args, session),
		Command::Normalise(args) => bibliography::normalise(args, session),
		Command::Sort(args) => bibliography::sort(args, session),
		Command::Search(args) => bibliography::search(args, session),
		Command::Get(args) => bibliography::get(args, session),
		Command::Merge(args) => bibliography::merge(args, session),
		Command::Duplicates(args) => bibliography::duplicates(args, session),
		Command::Deduplicate(args) => bibliography::deduplicate(args, session),
		Command::Keys(args) => bibliography::keys(args, session),
		Command::Aux(args) => aux::aux(args, session),
		Command::Bbl(args) => aux::bbl(args, session),
		Command::Cited(args) => aux::cited(args, session),
		Command::BblKeys(args) => aux::bblKeys(args, session),
		#[cfg(feature = "fetch")]
		Command::Fetch(args) => fetch::fetch(args, &crate::transport::Http::new(), session),
	}
}
