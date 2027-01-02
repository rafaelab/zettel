//! Exit statuses, and the mapping of diagnostics to them.

use std::process::ExitCode;

use zettel_core::{Diagnostic, Severity};


// --------------------------------------------------------------------------------------------- //
//                                         exit statuses                                         //
// --------------------------------------------------------------------------------------------- //


/// The exit status of the command.
/// The numbers are part of the documented interface.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Status {
	/// The operation succeeded and no error was reported.
	Success = 0,
	/// The input is invalid, or the operation found an error in it.
	InvalidData = 1,
	/// The invocation is malformed: a bad argument, or a request the core rejects.
	Usage = 2,
	/// The loss policy refuses the conversion.
	/// Use `--allow-loss` to accept the loss.
	Blocked = 3,
	/// A file cannot be read or written, or a provider cannot be reached, refuses, or does not know the work.
	Io = 4,
}


impl Status {
	/// The status of a run that reported `diagnostics`.
	/// `failed` tells whether the run returned a failure, which always has an error.
	///
	/// # Inputs
	/// - `diagnostics`: every diagnostic that the run reported.
	/// - `failed`: whether the run returned a [zettel_core::Failure].
	///
	/// # Output
	/// Returns the status of the first error, as [_classify] gives it.
	/// Without an error, returns `InvalidData` when `failed` is set, and `Success` otherwise.
	pub fn computeStatus(diagnostics: &[Diagnostic], failed: bool) -> Self {
		return match diagnostics.iter().find(|d| d.getSeverity() == Severity::Error) {
			Some(error) => _classify(error.getCode()),
			None if failed => Self::InvalidData,
			None => Self::Success,
		};
	}
}


/// The status that an error with `code` gives.
///
/// # Inputs
/// - `code`: the diagnostic code of the error.
///
/// # Output
/// Returns `Usage` for codes that begin with `request.` or `cli.usage` and for `provider.invalidDoi`, `provider.wrongSource` and `provider.missingToken`, `Io` for `cli.io`, `provider.transport`, `provider.status`, `provider.notFound` and `provider.refused`, `Blocked` for `convert.`, and `InvalidData` for any other code.
fn _classify(code: &str) -> Status {
	if code.starts_with("request.") || code.starts_with("cli.usage") || matches!(code, "provider.invalidDoi" | "provider.wrongSource" | "provider.missingToken") {
		return Status::Usage;
	} else if code.starts_with("cli.io") || matches!(code, "provider.transport" | "provider.status" | "provider.notFound" | "provider.refused") {
		return Status::Io;
	} else if code.starts_with("convert.") {
		return Status::Blocked;
	} else {
		return Status::InvalidData;
	}
}


// --------------------------------------------------------------------------------------------- //
//
impl From<Status> for ExitCode {
	fn from(status: Status) -> Self {
		return Self::from(status as u8);
	}
}


// --------------------------------------------------------------------------------------------- //
