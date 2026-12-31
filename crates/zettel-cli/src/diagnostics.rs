//! Diagnostics of the command line: the CLI's own errors, and their printing on standard error in text or JSON form.
//!
//! The CLI's codes begin with `cli.`: `cli.usage`, `cli.io.read`, `cli.io.write`, `cli.io.missingLibrary`, `cli.notUtf8`, `cli.renamed`, `cli.absent`, and `cli.noRemoved`.
//! Codes that the core reports are passed on unchanged.

use std::io::{self, Write};

use zettel_core::operations::execute::failureToJson;
use zettel_core::{Diagnostic, Failure, Severity};

use crate::cli::DiagnosticsMode;

/// A failure with one error diagnostic.
pub fn failure(code: &'static str, message: impl Into<String>) -> Failure {
	Failure::from(Diagnostic::new(code, Severity::Error, message))
}

/// An invocation that the user got wrong (exit status 2).
pub fn usage(message: impl Into<String>) -> Failure {
	failure("cli.usage", message)
}

/// A diagnostic of the given severity without a location.
pub fn note(code: &'static str, severity: Severity, message: impl Into<String>) -> Diagnostic {
	Diagnostic::new(code, severity, message)
}

/// Writes `diagnostics` to standard error. `source` names the file that their locations refer to, when there is one.
pub fn print(diagnostics: &[Diagnostic], mode: DiagnosticsMode, source: Option<&str>) {
	let mut stderr = io::stderr().lock();
	match mode {
		DiagnosticsMode::Text => {
			for d in diagnostics {
				// A closed standard error cannot be reported anywhere.
				let _ = writeln!(stderr, "{}", line(d, source));
			}
		}
		DiagnosticsMode::Json => {
			let failure = Failure { diagnostics: diagnostics.to_vec() };
			let _ = stderr.write_all(&failureToJson(&failure));
			let _ = writeln!(stderr);
		}
	}
}

/// One line of text: the place, the severity and code, the message, and the entry or field, when there are any.
fn line(d: &Diagnostic, source: Option<&str>) -> String {
	let severity = match d.severity() {
		Severity::Info => "info",
		Severity::Warning => "warning",
		Severity::Error => "error",
	};
	let place = match (d.location(), source) {
		(Some(at), Some(file)) => format!("{file}:{}:{}: ", at.line(), at.column()),
		(Some(at), None) => format!("{}:{}: ", at.line(), at.column()),
		(None, _) => String::new(),
	};
	let mut text = format!("{place}{severity}[{}]: {}", d.code(), d.message());
	let mut within = Vec::new();
	if let Some(entry) = d.entry() {
		within.push(format!("entry {entry}"));
	}
	if let Some(field) = d.field() {
		within.push(format!("field {field}"));
	}
	if !within.is_empty() {
		text.push_str(&format!(" ({})", within.join(", ")));
	}
	text
}
