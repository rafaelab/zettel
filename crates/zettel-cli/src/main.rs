//! The `zettel` command-line interface: a thin layer over `zettel_core`.
//!
//! Diagnostics go to standard error, results to standard output or to the files named with `-o`, and the exit status is documented in `zettel --help`.

mod cli;
mod commands;
mod diagnostics;
mod exit;
mod files;

#[cfg(feature = "fetch")]
mod transport;

use std::process::ExitCode;

use clap::Parser;


// --------------------------------------------------------------------------------------------- //
//
/// Parses the command line, runs its subcommand, and prints the diagnostics to standard error.
///
/// # Output
/// Returns the exit status of the run, as [exit::Status] gives it from the diagnostics and whether the run failed.
fn main() -> ExitCode {
	let cli = cli::Cli::parse();
	let mut session = commands::Session::default();
	let failed = match commands::dispatch(&cli, &mut session) {
		Ok(()) => false,
		Err(failure) => {
			session.diagnostics.extend(failure.diagnostics);
			true
		}
	};
	let status = exit::Status::computeStatus(&session.diagnostics, failed);
	diagnostics::print(&session.diagnostics, cli.diagnostics, session.source.as_deref());
	return status.into();
}


// --------------------------------------------------------------------------------------------- //
