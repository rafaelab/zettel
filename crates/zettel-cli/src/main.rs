//! The `zettel` command-line interface: a thin layer over `zettel_core`.
//!
//! Diagnostics go to standard error, results to standard output or to the files named with `-o`, and the exit status is documented in `zettel --help`.

mod cli;
mod commands;
mod diagnostics;
mod exit;
mod files;

use std::process::ExitCode;

use clap::Parser;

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
	let status = exit::Status::of(&session.diagnostics, failed);
	diagnostics::print(&session.diagnostics, cli.diagnostics, session.source.as_deref());
	status.into()
}
