//! Diagnostics of the command line: the CLI's own errors, and their printing on standard error in text or JSON form.
//!
//! The CLI's codes begin with `cli.`: `cli.usage`, `cli.io.read`, `cli.io.write`, `cli.io.changed`, `cli.io.missingLibrary`, `cli.notUtf8`, `cli.renamed`, `cli.absent`, and `cli.noRemoved`.
//! Codes that the core reports are passed on unchanged.

use std::io::{self, IsTerminal, Write};

use zettel_core::operations::execute::encodeFailure;
use zettel_core::{Diagnostic, Failure, Severity};

use crate::cli::DiagnosticsMode;
use crate::files::hasWrittenStdout;


// --------------------------------------------------------------------------------------------- //
//                                      building diagnostics                                     //
// --------------------------------------------------------------------------------------------- //


/// A failure with one error diagnostic.
///
/// # Inputs
/// - `code`: the diagnostic code, such as `cli.io.write`.
/// - `message`: the text that explains the error.
///
/// # Output
/// Returns a [Failure] that holds one error [Diagnostic] with `code` and `message`.
pub fn buildFailure(code: &'static str, message: impl Into<String>) -> Failure {
	return Failure::from(Diagnostic::new(code, Severity::Error, message));
}


// --------------------------------------------------------------------------------------------- //
//
/// An invocation that the user got wrong (exit status 2).
///
/// # Inputs
/// - `message`: the text that explains what was wrong.
///
/// # Output
/// Returns a [Failure] whose error has the code `cli.usage`.
pub fn buildUsageFailure(message: impl Into<String>) -> Failure {
	return buildFailure("cli.usage", message);
}


// --------------------------------------------------------------------------------------------- //
//
/// A diagnostic of the given severity without a location.
///
/// # Inputs
/// - `code`: the diagnostic code.
/// - `severity`: how serious the diagnostic is.
/// - `message`: the text of the diagnostic.
///
/// # Output
/// Returns the [Diagnostic], with no location.
pub fn buildNote(code: &'static str, severity: Severity, message: impl Into<String>) -> Diagnostic {
	return Diagnostic::new(code, severity, message);
}


// --------------------------------------------------------------------------------------------- //
//                                            printing                                           //
// --------------------------------------------------------------------------------------------- //


/// Writes `diagnostics` to standard error.
/// `source` names the file that their locations refer to, when there is one.
/// On a terminal, an empty line separates text diagnostics from a result on standard output.
///
/// # Inputs
/// - `diagnostics`: the diagnostics to write, in order.
/// - `mode`: whether to write one text line per diagnostic, or one JSON object.
/// - `source`: the file that the locations refer to, when there is one.
pub fn print(diagnostics: &[Diagnostic], mode: DiagnosticsMode, source: Option<&str>) {
	let mut stderr = io::stderr().lock();
	match mode {
		DiagnosticsMode::Text => {
			if ! diagnostics.is_empty() && hasWrittenStdout() && io::stdout().is_terminal() && stderr.is_terminal() {
				let _ = writeln!(stderr);
			}
			for d in diagnostics {
				// A closed standard error cannot be reported anywhere.
				let _ = writeln!(stderr, "{}", _formatLine(d, source));
			}
		}
		DiagnosticsMode::Json => {
			let failure = Failure { diagnostics: diagnostics.to_vec() };
			let _ = stderr.write_all(&encodeFailure(&failure));
			let _ = writeln!(stderr);
		}
	}
}


/// One line of text: the place, the severity and code, the message, and the entry or field, when there are any.
///
/// # Inputs
/// - `d`: the diagnostic to format.
/// - `source`: the file that the location refers to, when there is one.
///
/// # Output
/// Returns the line, with the place (`file:line:column`, or `line:column` without a file, or nothing without a location), the severity and code, the message, and then `entry` and `field` in parentheses when they are set.
fn _formatLine(d: &Diagnostic, source: Option<&str>) -> String {
	let severity = match d.getSeverity() {
		Severity::Info => "info",
		Severity::Warning => "warning",
		Severity::Error => "error",
	};
	let place = match (d.getLocation(), source) {
		(Some(at), Some(file)) => format!("{file}:{}:{}: ", at.getLine(), at.getColumn()),
		(Some(at), None) => format!("{}:{}: ", at.getLine(), at.getColumn()),
		(None, _) => String::new(),
	};
	let mut text = format!("{place}{severity}[{}]: {}", d.getCode(), d.getMessage());
	let mut within = Vec::new();
	if let Some(entry) = d.getEntry() {
		within.push(format!("entry {entry}"));
	}
	if let Some(field) = d.getField() {
		within.push(format!("field {field}"));
	}
	if ! within.is_empty() {
		text.push_str(&format!(" ({})", within.join(", ")));
	}
	return text;
}


// --------------------------------------------------------------------------------------------- //
