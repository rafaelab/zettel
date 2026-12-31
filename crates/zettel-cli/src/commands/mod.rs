//! The subcommands. Each handler turns its arguments into one core request, or into a few of them for the `.aux` and `.bbl` files, and leaves the rest to `job`.

mod aux;
mod bibliography;
mod job;

use zettel_core::{Diagnostic, Failure};

use crate::cli::{Cli, Command};

/// What a run has reported so far, and the file that its locations refer to.
#[derive(Debug, Default)]
pub struct Session {
	pub diagnostics: Vec<Diagnostic>,
	/// The single input file, when there is one, for the locations of diagnostics.
	pub source: Option<String>,
}

impl Session {
	pub fn push(&mut self, diagnostic: Diagnostic) {
		self.diagnostics.push(diagnostic);
	}
}

/// Carries out the subcommand of `cli`.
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
	}
}
