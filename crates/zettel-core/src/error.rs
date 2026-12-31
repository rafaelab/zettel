//! Errors and diagnostics: how the crate tells you that something is wrong.
//!
//! A [`Diagnostic`] is one report.
//! It has a code that stays the same (such as `bibtex.syntax`), a [`Severity`], a message for people, and, where known, the [`Location`] in the input, the entry, and the field.
//! Act on the code, and show the message.
//!
//! Functions that read, write, or operate hand reports back in one of two ways.
//!
//! - [`Parsed`]: there is a result, and `diagnostics` lists what was noticed while producing it.
//! - [`Failure`]: there is no result, and `diagnostics` says why.
//!
//! [`ModelError`] is narrower: it is what you get when you build or change an entry in a way that the model does not allow, such as a key with a space in it.
//!
//! Reading order: [`Diagnostic`], then [`Parsed`] and [`Failure`], then [`ModelError`].
//!
//! Before you write over a file that was read, ask each diagnostic [`Diagnostic::isDiscardingInput`].
//! A `true` answer means that part of the file is not in the model, and would be lost.

use std::fmt;

use thiserror::Error;


// --------------------------------------------------------------------------------------------- //
//                                          model errors                                         //
// --------------------------------------------------------------------------------------------- //


/// Violation of a model invariant.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ModelError {
	/// The citation key is empty, or has whitespace, commas, or braces.
	#[error("invalid citation key {0:?}: it must be non-empty, without whitespace, commas, or braces")]
	InvalidKey(String),
	/// The entry type is empty.
	#[error("the entry type is empty")]
	EmptyEntryType,
	/// The entry type cannot be written in BibTeX.
	#[error("entry type {0:?} cannot be written in BibTeX")]
	InvalidEntryType(String),
	/// A field name is empty.
	#[error("a field name is empty")]
	EmptyFieldName,
	/// The field name cannot be written in BibTeX.
	#[error("field name {0:?} cannot be written in BibTeX")]
	InvalidFieldName(String),
	/// The field is already present, comparing names without ASCII case.
	#[error("field {0:?} is already present (names are compared ignoring ASCII case)")]
	DuplicateField(String),
	/// A name field was given something other than a name list or an expression.
	#[error("field {0:?} is a name field: it takes a name list or an expression")]
	NamesExpected(String),
	/// A field that is not a name field was given a name list.
	#[error("field {0:?} is not a name field: it cannot take a name list")]
	UnexpectedNames(String),
	/// A name list is not a text value.
	#[error("a name list is not a text value")]
	NotText,
	/// The family name or literal name is empty.
	#[error("the family name or literal name is empty")]
	EmptyName,
	/// `others` marks a truncated name list and is not a person.
	#[error("`others` is not a person: it marks a truncated name list")]
	OthersIsNotAPerson,
	/// A name part has the separator `and` outside braces.
	#[error("name part {0:?} contains the separator `and` outside braces")]
	NameSeparator(String),
	/// A macro name is empty.
	#[error("a macro name is empty")]
	EmptyMacroName,
	/// The macro name cannot be written in BibTeX.
	#[error("macro name {0:?} cannot be written in BibTeX")]
	InvalidMacroName(String),
	/// The macro is already defined, comparing names without ASCII case.
	#[error("macro {0:?} is already defined (names are compared ignoring ASCII case)")]
	RedefinedMacro(String),
	/// An expression has no macro.
	#[error("an expression needs at least one macro")]
	NoMacro,
	/// The macro is not defined.
	#[error("macro {0:?} is not defined")]
	UndefinedMacro(String),
	/// Macro expansion exceeds the size limit.
	#[error("macro expansion exceeds the size limit")]
	ExpansionLimit,
}


impl ModelError {
	/// Stable diagnostic code of this error.
	///
	/// # Output
	/// Returns the code of the variant, such as `model.invalidKey`, or `bibtex.undefinedMacro` for [`ModelError::UndefinedMacro`].
	pub fn getCode(&self) -> &'static str {
		return match self {
			Self::InvalidKey(_) => "model.invalidKey",
			Self::EmptyEntryType => "model.emptyEntryType",
			Self::InvalidEntryType(_) => "model.invalidEntryType",
			Self::EmptyFieldName => "model.emptyFieldName",
			Self::InvalidFieldName(_) => "model.invalidFieldName",
			Self::DuplicateField(_) => "model.duplicateField",
			Self::NamesExpected(_) => "model.namesExpected",
			Self::UnexpectedNames(_) => "model.unexpectedNames",
			Self::NotText => "model.notText",
			Self::EmptyName => "model.emptyName",
			Self::OthersIsNotAPerson => "model.othersIsNotAPerson",
			Self::NameSeparator(_) => "model.nameSeparator",
			Self::EmptyMacroName => "model.emptyMacroName",
			Self::InvalidMacroName(_) => "model.invalidMacroName",
			Self::RedefinedMacro(_) => "model.redefinedMacro",
			Self::NoMacro => "model.noMacro",
			Self::UndefinedMacro(_) => "bibtex.undefinedMacro",
			Self::ExpansionLimit => "bibtex.expansionLimit",
		};
	}
}


// --------------------------------------------------------------------------------------------- //
//                                          diagnostics                                          //
// --------------------------------------------------------------------------------------------- //


/// How serious a diagnostic is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Severity {
	/// Information.
	Info,
	/// A warning.
	Warning,
	/// An error.
	Error,
}


// --------------------------------------------------------------------------------------------- //
//
/// A position in textual input.
///
/// # Fields
/// - `offset`: byte offset, which is authoritative.
/// - `line`: line, starting at 1.
/// - `column`: column, starting at 1 and counting Unicode scalar values.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Location {
	offset: usize,
	line: usize,
	column: usize,
}


impl Location {
	/// A location from values that a reader has already computed, for a reader that keeps its own line index.
	///
	/// # Inputs
	/// - `offset`: byte offset.
	/// - `line`: line, starting at 1.
	/// - `column`: column, starting at 1.
	///
	/// # Output
	/// Returns the location with those values.
	pub(crate) fn new(offset: usize, line: usize, column: usize) -> Self {
		return Self { offset, line, column };
	}

	/// Locates the byte `offset` of `input`.
	///
	/// Lines and columns start at 1, and columns count Unicode scalar values.
	/// An offset past the end is clamped to the end.
	///
	/// The cost is linear in `offset`.
	///
	/// # Inputs
	/// - `input`: the bytes of the text, in UTF-8.
	/// - `offset`: the byte offset to locate.
	///
	/// # Output
	/// Returns the location of the byte, or of the end of `input` when `offset` is past it.
	pub fn buildFromOffset(input: &[u8], offset: usize) -> Self {
		let offset = offset.min(input.len());
		let before = &input[.. offset];
		let line = 1 + before.iter().filter(|&&b| b == b'\n').count();
		let start = before.iter().rposition(|&b| b == b'\n').map_or(0, |i| i + 1);
		// Every byte of UTF-8 that is not a continuation byte starts a scalar value.
		let column = 1 + before[start ..].iter().filter(|&&b| b & 0b1100_0000 != 0b1000_0000).count();
		return Self { offset, line, column };
	}

	/// Byte offset, which is authoritative.
	///
	/// # Output
	/// Returns the byte offset from the start of the input.
	pub fn getOffset(&self) -> usize {
		return self.offset;
	}

	/// Line of the location.
	///
	/// # Output
	/// Returns the line, starting at 1.
	pub fn getLine(&self) -> usize {
		return self.line;
	}

	/// Column of the location.
	///
	/// # Output
	/// Returns the column, starting at 1 and counting Unicode scalar values.
	pub fn getColumn(&self) -> usize {
		return self.column;
	}
}


// --------------------------------------------------------------------------------------------- //
//
/// A structured report about input or a conversion.
///
/// # Fields
/// - `code`: stable code, part of the versioned contract.
/// - `severity`: how serious the diagnostic is.
/// - `message`: human-readable description.
/// - `location`: where in the input the problem lies, if known.
/// - `entry`: citation key of the entry concerned, if any.
/// - `field`: name of the field concerned, if any.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagnostic {
	code: &'static str,
	severity: Severity,
	message: String,
	location: Option<Location>,
	entry: Option<String>,
	field: Option<String>,
}


impl Diagnostic {
	/// Creates a diagnostic without a location.
	///
	/// `code` is part of the versioned contract.
	///
	/// # Inputs
	/// - `code`: stable code of the diagnostic.
	/// - `severity`: how serious the diagnostic is.
	/// - `message`: human-readable description.
	///
	/// # Output
	/// Returns the diagnostic, with no location, entry, or field.
	pub fn new(code: &'static str, severity: Severity, message: impl Into<String>) -> Self {
		return Self { code, severity, message: message.into(), location: None, entry: None, field: None };
	}

	/// Sets the location of the diagnostic.
	///
	/// # Inputs
	/// - `location`: where in the input the problem lies.
	///
	/// # Output
	/// Returns the diagnostic with that location.
	pub fn attachLocation(mut self, location: Location) -> Self {
		self.location = Some(location);
		return self;
	}

	/// Sets the entry that the diagnostic concerns.
	///
	/// # Inputs
	/// - `key`: citation key of the entry.
	///
	/// # Output
	/// Returns the diagnostic with that entry.
	pub fn attachEntry(mut self, key: impl Into<String>) -> Self {
		self.entry = Some(key.into());
		return self;
	}

	/// Sets the field that the diagnostic concerns.
	///
	/// # Inputs
	/// - `name`: name of the field.
	///
	/// # Output
	/// Returns the diagnostic with that field.
	pub fn attachField(mut self, name: impl Into<String>) -> Self {
		self.field = Some(name.into());
		return self;
	}

	/// Whether writing the bibliography over its source would delete part of the input.
	///
	/// # Output
	/// Returns `true` for what the bibliography does not hold, which is text between BibTeX entries (`bibtex.lossFreeText`) and YAML comments (`yaml.lossComment`), and for what `isSkippedInput` covers.
	pub fn isDiscardingInput(&self) -> bool {
		return matches!(self.code, "bibtex.lossFreeText" | "yaml.lossComment") || self.isSkippedInput();
	}

	/// Whether reading left out something that was meant to be read. Only permissive reading gives such a diagnostic without failing.
	///
	/// # Output
	/// Returns `true` for a warning of skipped text (`bibtex.syntax`), a repeated field (`model.duplicateField`), an exceeded limit (`bibtex.limit`), or a skipped name (`name.skipped`).
	pub fn isSkippedInput(&self) -> bool {
		return self.severity == Severity::Warning && matches!(self.code, "bibtex.syntax" | "model.duplicateField" | "bibtex.limit" | "name.skipped");
	}

	/// Stable code of the diagnostic.
	///
	/// # Output
	/// Returns the code, which is part of the versioned contract.
	pub fn getCode(&self) -> &'static str {
		return self.code;
	}

	/// Severity of the diagnostic.
	///
	/// # Output
	/// Returns the [`Severity`].
	pub fn getSeverity(&self) -> Severity {
		return self.severity;
	}

	/// Human-readable description of the diagnostic.
	///
	/// # Output
	/// Returns the message.
	pub fn getMessage(&self) -> &str {
		return &self.message;
	}

	/// Location of the diagnostic in the input.
	///
	/// # Output
	/// Returns the [`Location`], or `None` when it is not known.
	pub fn getLocation(&self) -> Option<Location> {
		return self.location;
	}

	/// Citation key of the entry that the diagnostic concerns.
	///
	/// # Output
	/// Returns the key, or `None` when the diagnostic concerns no entry.
	pub fn getEntry(&self) -> Option<&str> {
		return self.entry.as_deref();
	}

	/// Name of the field that the diagnostic concerns.
	///
	/// # Output
	/// Returns the name, or `None` when the diagnostic concerns no field.
	pub fn getField(&self) -> Option<&str> {
		return self.field.as_deref();
	}
}


impl From<ModelError> for Diagnostic {
	fn from(error: ModelError) -> Self {
		return Self::new(error.getCode(), Severity::Error, error.to_string());
	}
}


// --------------------------------------------------------------------------------------------- //
//                                            results                                            //
// --------------------------------------------------------------------------------------------- //


/// A value together with the diagnostics raised while producing it.
///
/// `value` is the result, and `diagnostics` lists what was reported on the way to it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Parsed<T> {
	pub value: T,
	pub diagnostics: Vec<Diagnostic>,
}


// --------------------------------------------------------------------------------------------- //
//
/// An operation that produced no value, with the reasons.
///
/// `diagnostics` lists the reasons.
/// Its [`Display`](std::fmt::Display) form writes each one as `code: message`, separated by `; `.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failure {
	pub diagnostics: Vec<Diagnostic>,
}


impl From<Diagnostic> for Failure {
	fn from(diagnostic: Diagnostic) -> Self {
		return Self { diagnostics: vec![diagnostic] };
	}
}


impl fmt::Display for Failure {
	fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
		for (i, d) in self.diagnostics.iter().enumerate() {
			if i > 0 {
				f.write_str("; ")?;
			}
			write!(f, "{}: {}", d.code, d.message)?;
		}
		return Ok(());
	}
}


impl std::error::Error for Failure {}


// --------------------------------------------------------------------------------------------- //
//                                             tests                                             //
// --------------------------------------------------------------------------------------------- //


#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn locationCountsLinesAndScalarValues() {
		let input = "a\nKö x".as_bytes();
		let location = Location::buildFromOffset(input, input.len() - 1);
		assert_eq!((location.getLine(), location.getColumn()), (2, 4));
		assert_eq!(Location::buildFromOffset(input, 0).getColumn(), 1);
		assert_eq!(Location::buildFromOffset(input, 999).getOffset(), input.len());
	}
}


// --------------------------------------------------------------------------------------------- //
