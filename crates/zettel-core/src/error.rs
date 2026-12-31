//! Errors and diagnostics.

use std::fmt;

use thiserror::Error;

/// Violation of a model invariant.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ModelError {
    #[error(
        "invalid citation key {0:?}: it must be non-empty, without whitespace, commas, or braces"
    )]
    InvalidKey(String),
    #[error("the entry type is empty")]
    EmptyEntryType,
    #[error("entry type {0:?} cannot be written in BibTeX")]
    InvalidEntryType(String),
    #[error("a field name is empty")]
    EmptyFieldName,
    #[error("field name {0:?} cannot be written in BibTeX")]
    InvalidFieldName(String),
    #[error("field {0:?} is already present (names are compared ignoring ASCII case)")]
    DuplicateField(String),
    #[error("field {0:?} is a name field: it takes a name list or an expression")]
    NamesExpected(String),
    #[error("field {0:?} is not a name field: it cannot take a name list")]
    UnexpectedNames(String),
    #[error("a name list is not a text value")]
    NotText,
    #[error("the family name or literal name is empty")]
    EmptyName,
    #[error("`others` is not a person: it marks a truncated name list")]
    OthersIsNotAPerson,
    #[error("name part {0:?} contains the separator `and` outside braces")]
    NameSeparator(String),
    #[error("a macro name is empty")]
    EmptyMacroName,
    #[error("macro name {0:?} cannot be written in BibTeX")]
    InvalidMacroName(String),
    #[error("macro {0:?} is already defined (names are compared ignoring ASCII case)")]
    RedefinedMacro(String),
    #[error("an expression needs at least one macro")]
    NoMacro,
    #[error("macro {0:?} is not defined")]
    UndefinedMacro(String),
    #[error("macro expansion exceeds the size limit")]
    ExpansionLimit,
}

impl ModelError {
    /// Stable diagnostic code of this error.
    pub fn code(&self) -> &'static str {
        match self {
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
        }
    }
}

/// How serious a diagnostic is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Severity {
    Info,
    Warning,
    Error,
}

/// A position in textual input.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Location {
    offset: usize,
    line: usize,
    column: usize,
}

impl Location {
    /// For a reader that keeps its own line index.
    pub(crate) fn new(offset: usize, line: usize, column: usize) -> Self {
        Self {
            offset,
            line,
            column,
        }
    }

    /// Locates the byte `offset` of `input`. Lines and columns start at 1, and columns
    /// count Unicode scalar values. An offset past the end is clamped to the end.
    ///
    /// The cost is linear in `offset`.
    pub fn from_offset(input: &[u8], offset: usize) -> Self {
        let offset = offset.min(input.len());
        let before = &input[..offset];
        let line = 1 + before.iter().filter(|&&b| b == b'\n').count();
        let start = before
            .iter()
            .rposition(|&b| b == b'\n')
            .map_or(0, |i| i + 1);
        // Every byte of UTF-8 that is not a continuation byte starts a scalar value.
        let column = 1 + before[start..]
            .iter()
            .filter(|&&b| b & 0b1100_0000 != 0b1000_0000)
            .count();
        Self {
            offset,
            line,
            column,
        }
    }

    /// Byte offset, which is authoritative.
    pub fn offset(&self) -> usize {
        self.offset
    }

    pub fn line(&self) -> usize {
        self.line
    }

    pub fn column(&self) -> usize {
        self.column
    }
}

/// A structured report about input or a conversion.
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
    /// A diagnostic without a location. `code` is part of the versioned contract.
    pub fn new(code: &'static str, severity: Severity, message: impl Into<String>) -> Self {
        Self {
            code,
            severity,
            message: message.into(),
            location: None,
            entry: None,
            field: None,
        }
    }

    pub fn at(mut self, location: Location) -> Self {
        self.location = Some(location);
        self
    }

    pub fn in_entry(mut self, key: impl Into<String>) -> Self {
        self.entry = Some(key.into());
        self
    }

    pub fn in_field(mut self, name: impl Into<String>) -> Self {
        self.field = Some(name.into());
        self
    }

    pub fn code(&self) -> &'static str {
        self.code
    }

    pub fn severity(&self) -> Severity {
        self.severity
    }

    pub fn message(&self) -> &str {
        &self.message
    }

    pub fn location(&self) -> Option<Location> {
        self.location
    }

    pub fn entry(&self) -> Option<&str> {
        self.entry.as_deref()
    }

    pub fn field(&self) -> Option<&str> {
        self.field.as_deref()
    }
}

impl From<ModelError> for Diagnostic {
    fn from(error: ModelError) -> Self {
        Self::new(error.code(), Severity::Error, error.to_string())
    }
}

/// A value together with the diagnostics raised while producing it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Parsed<T> {
    pub value: T,
    pub diagnostics: Vec<Diagnostic>,
}

/// An operation that produced no value, with the reasons.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failure {
    pub diagnostics: Vec<Diagnostic>,
}

impl Failure {
    pub(crate) fn not_implemented(what: &str) -> Self {
        Diagnostic::new(
            "core.notImplemented",
            Severity::Error,
            format!("{what} is not implemented yet"),
        )
        .into()
    }
}

impl From<Diagnostic> for Failure {
    fn from(diagnostic: Diagnostic) -> Self {
        Self {
            diagnostics: vec![diagnostic],
        }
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
        Ok(())
    }
}

impl std::error::Error for Failure {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn location_counts_lines_and_scalar_values() {
        let input = "a\nKö x".as_bytes();
        let location = Location::from_offset(input, input.len() - 1);
        assert_eq!((location.line(), location.column()), (2, 4));
        assert_eq!(Location::from_offset(input, 0).column(), 1);
        assert_eq!(Location::from_offset(input, 999).offset(), input.len());
    }
}
