//! BibTeX: reading `.bib` files, and writing them.
//!
//! If you want the entries of a file, or want to write a bibliography as BibTeX, use [`parse`](crate::parse) and [`render`](crate::render), and skip this module.
//!
//! Come here to change a file while leaving the rest of it as its author wrote it.
//! A `.bib` file holds more than the model does: the text between entries, the order of the blocks, the choice of braces or quotes.
//! So reading happens in two steps, and you can stop after the first.
//!
//! 1. [`parseSource`] gives a [`SourceDocument`]: the file as written, divided into [`Block`]s.
//! 2. [`SourceDocument::lower`] gives a [`Lowered`]: the model of that file, with the block that each item comes from.
//!    "Lowering" means this translation from the text as written to what it means.
//!
//! To write, give a list of [`Edit`]s to [`SourceDocument::edit`], which changes those places and no others, or call [`SourceDocument::format`] to lay out the whole file anew.
//!
//! Reading order: [`SourceDocument`], [`Block`], [`Lowered`], [`Edit`].
//! The rest of this page is the detail that you need when you write text into a file yourself.
//!
//! # Contract with the writer
//!
//! A [`SourceDocument`] owns the input text and divides it into [`Block`]s, which are contiguous and cover every byte.
//! All offsets are byte offsets into that text and lie on character boundaries.
//! Whatever no range names (white space, `@`, `=`, `#`, the delimiters) is read from the text between the ranges.
//!
//! - **Unmodified output** is [`SourceDocument::getText`].
//! - **Editing** is replacing disjoint ranges of the text, applied from the end so that the earlier offsets stay valid, and parsing the result again.
//!   Every byte outside the ranges is then unchanged.
//!     - Set a field: replace `field.value.getSpan()`.
//!     - Remove a field: remove `field.getSpan()` and the white space before it.
//!     - Add a field: insert before `entry.close`, after adding a comma to the last field if its `comma` is `None` (or after the key if there are no fields and `keyComma` is `None`).
//!     - Rename a key: replace `entry.key`.
//!       Remove an entry: remove `block.span`.
//! - **Model to source**: [`Lowered::entries`] maps each entry and field to its block and raw field.
//!   [`Lowered::renamed`] lists the macros whose name in the model is not the one in the file; a value written into the file must use the file's name.
//!   A new value that refers to a macro must stand below its definition.
//! - **Canonical output** from a document: the model has no free text, so [`SourceDocument::format`] takes it from the [`BlockKind::Free`] blocks.
//!
//! What lowering changes, and a writer must therefore undo or respect:
//!
//! - Entry types and field names are lower case.
//! - White space is compressed, and field values are trimmed.
//! - Text fields (see `isTexField`) and names are TeX-decoded by [`decodeBibtex`](crate::tex::decodeBibtex).
//!   Other fields, preambles, comments, the definitions that these or name fields use, and the text in a name field that refers to a macro are as written.
//!   A writer escapes `&`, `%`, `#`, and `_` only in decoded text, only outside math and verbatim arguments such as that of `\url`, and only if not escaped already.
//! - `month = jan` is the text `"jan"`.
//!   It is written bare only if the document does not define `jan` above it.
//! - Commas that end a name are dropped.
//! - A name list is parsed from the TeX and then decoded, so a part may start with a brace group such as `{Ö}`, which BibTeX skips when it looks for the case of a word.

mod lexer;
mod lower;
mod parser;
#[cfg(test)]
#[path = "../../../tests/unit/formats/bibtex.rs"]
mod tests;
mod writer;

use std::ops::Range;

pub use lower::{EntrySource, Lowered, Renamed};
pub use parser::{Block, BlockKind, Part, PartKind, RawEntry, RawField, Value};
pub use writer::Edit;
pub(crate) use writer::{moveParentsLast, reformat, render};

use crate::{Bibliography, Diagnostic, Failure, Location, ParseOptions, Parsed, Severity};


// --------------------------------------------------------------------------------------------- //
//                                           constants                                           //
// --------------------------------------------------------------------------------------------- //


/// The month macros predefined by the standard styles.
const monthNames: [&str; 12] = ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"];

/// Fields whose values are TeX text, besides the name fields.
///
/// All others, such as `doi`, `url`, `file`, `eprint`, and unknown fields, are verbatim.
const texFields: [&str; 37] = ["abstract", "addendum", "address", "annotation", "annote", "booksubtitle", "booktitle", "chapter", "edition", "eventtitle", "howpublished", "institution", "issue", "issuetitle", "journal", "journalsubtitle", "journaltitle", "key", "keywords", "language", "location", "maintitle", "month", "note", "number", "organization", "pages", "publisher", "school", "series", "shorttitle", "subtitle", "title", "titleaddon", "type", "venue", "volume"];

/// The number of bytes between the entries of [`SourceDocument::chars`].
const chunkSize: usize = 256;


// --------------------------------------------------------------------------------------------- //
//
/// Checks whether the field holds TeX text, which the reader decodes and a writer escapes.
///
/// The name is compared without regard to ASCII case.
///
/// # Inputs
/// - `name`: the field name, as written or lower-cased.
///
/// # Output
/// Returns `true` if `name` is one of the text fields in `texFields`.
pub(crate) fn isTexField(name: &str) -> bool {
	return texFields.iter().any(|f| f.eq_ignore_ascii_case(name));
}


// --------------------------------------------------------------------------------------------- //
//                                        source document                                        //
// --------------------------------------------------------------------------------------------- //


/// A BibTeX file as written: its text and the blocks that cover it.
///
/// # Fields
/// - `text`: the input, as written.
/// - `blocks`: the blocks that cover `text`, contiguous and in order.
/// - `lines`: offsets of the line starts, the first being `0`.
/// - `chars`: the number of characters before every `chunkSize`th byte, so that locating an offset takes bounded time.
#[derive(Debug, Clone)]
pub struct SourceDocument {
	text: String,
	blocks: Vec<Block>,
	lines: Vec<usize>,
	chars: Vec<usize>,
}

impl SourceDocument {
	/// Builds the index of lines and characters for a document.
	///
	/// # Inputs
	/// - `text`: the input, as written.
	/// - `blocks`: the blocks that cover `text`.
	///
	/// # Output
	/// Returns the document, with [`SourceDocument::lines`] and [`SourceDocument::chars`] filled in.
	fn new(text: String, blocks: Vec<Block>) -> Self {
		let bytes = text.as_bytes();
		let newlines = bytes.iter().enumerate().filter(|&(_, &b)| b == b'\n');
		let lines = std::iter::once(0).chain(newlines.map(|(i, _)| i + 1)).collect();
		let mut chars = vec![0];
		let mut total = 0;
		for chunk in bytes.chunks(chunkSize) {
			total += countChars(chunk);
			chars.push(total);
		}
		return Self { text, blocks, lines, chars };
	}

	/// Returns the input text, as written.
	///
	/// # Output
	/// Returns the text that the document was read from, unchanged.
	pub fn getText(&self) -> &str {
		return &self.text;
	}

	/// Returns the blocks that cover the text.
	///
	/// # Output
	/// Returns the blocks in order.
	/// They are contiguous and cover every byte of [`SourceDocument::getText`].
	pub fn getBlocks(&self) -> &[Block] {
		return &self.blocks;
	}

	/// Returns the text of a range of one of the blocks.
	///
	/// # Inputs
	/// - `range`: the byte range to read, normally the span of a block or of one of its parts.
	///
	/// # Output
	/// Returns the text in `range`.
	///
	/// # Panics
	/// Panics if the range is out of bounds or does not lie on character boundaries, as string slicing does.
	pub fn getSlice(&self, range: Range<usize>) -> &str {
		return &self.text[range];
	}

	/// Computes the line and column of a byte offset.
	///
	/// An offset past the end of the text is taken as the end of the text.
	/// Lines and columns are counted from 1, and the column counts characters rather than bytes.
	///
	/// # Inputs
	/// - `offset`: the byte offset to locate.
	///
	/// # Output
	/// Returns the [`Location`] of `offset`, with its line and column.
	pub fn getLocation(&self, offset: usize) -> Location {
		let offset = offset.min(self.text.len());
		let line = self.lines.partition_point(|&start| start <= offset);
		let before = |at: usize| {
			let chunk = at / chunkSize;
			return self.chars[chunk] + countChars(&self.text.as_bytes()[chunk * chunkSize .. at]);
		};
		let column = 1 + before(offset) - before(self.lines[line - 1]);
		return Location::new(offset, line, column);
	}

	/// Builds the bibliography that the document describes, and where each item of it is.
	///
	/// # Inputs
	/// - `options`: the reading options, such as whether the reading is permissive.
	///
	/// # Output
	/// Returns the lowered bibliography with the diagnostics of lowering.
	///
	/// # Errors
	/// Returns [Failure] if lowering, including the key collision checks, reports an error.
	pub fn lower(&self, options: &ParseOptions) -> Result<Parsed<Lowered>, Failure> {
		return lower::lower(self, options, Vec::new());
	}
}


/// Counts the characters in a slice of UTF-8 bytes.
///
/// # Inputs
/// - `bytes`: the UTF-8 bytes to count, which may start or end inside a character.
///
/// # Output
/// Returns the number of bytes that are not continuation bytes, which is the number of characters if `bytes` is whole characters.
fn countChars(bytes: &[u8]) -> usize {
	// Every byte of UTF-8 that is not a continuation byte starts a scalar value.
	return bytes.iter().filter(|&&b| b & 0b1100_0000 != 0b1000_0000).count();
}


// --------------------------------------------------------------------------------------------- //
//                                            parsing                                            //
// --------------------------------------------------------------------------------------------- //


/// Builds the syntax tree, with a diagnostic of the given severity for each syntax error.
///
/// # Inputs
/// - `input`: the raw bytes of the file, which must be UTF-8.
/// - `severity`: the severity of each syntax error reported.
///
/// # Output
/// Returns the [`SourceDocument`] of `input`, with the diagnostics of the reading.
/// Unclosed `@comment`s and the stop after too many errors are reported with their own severities.
///
/// # Errors
/// Returns [Failure] with a `bibtex.encoding` error at the first invalid UTF-8 byte if `input` is not UTF-8.
fn read(input: &[u8], severity: Severity) -> Result<(SourceDocument, Vec<Diagnostic>), Failure> {
	let text = std::str::from_utf8(input).map_err(|error| {
		let message = "the input is not UTF-8";
		return Diagnostic::new("bibtex.encoding", Severity::Error, message).attachLocation(Location::buildFromOffset(input, error.valid_up_to()));
	})?;
	let tree = parser::parse(text);
	let document = SourceDocument::new(text.to_owned(), tree.blocks);
	let report = |code, severity, message: &str, at| Diagnostic::new(code, severity, message).attachLocation(document.getLocation(at));
	let mut diagnostics: Vec<Diagnostic> = tree.errors.iter().map(|e| report("bibtex.syntax", severity, e.message, e.at)).collect();
	diagnostics.extend(tree.openComments.iter().map(|&at| {
		let message = "the group of this `@comment` is never closed: only the word is skipped";
		return report("bibtex.unclosedComment", Severity::Warning, message, at);
	}));
	// An error whatever the reading: entries must not go missing unnoticed.
	diagnostics.extend(tree.stopped.map(|at| {
		let message = format!(
			"too many syntax errors: reading stopped after {}, and nothing below this point, \
				entries included, was read",
			parser::maxErrors
		);
		return report("bibtex.tooManyErrors", Severity::Error, &message, at);
	}));
	return Ok((document, diagnostics));
}


// --------------------------------------------------------------------------------------------- //
//
/// Parses BibTeX for source-preserving editing.
///
/// A syntax error is a failure; what the model cannot hold, such as a repeated field, is not checked until lowering.
///
/// # Inputs
/// - `input`: the raw bytes of the file, which must be UTF-8.
///
/// # Output
/// Returns the [`SourceDocument`] of `input` if it has no syntax error.
///
/// # Errors
/// Returns [Failure] with the diagnostics of the reading if `input` is not UTF-8, has a syntax error, or stops after too many errors.
pub fn parseSource(input: &[u8]) -> Result<SourceDocument, Failure> {
	let (document, diagnostics) = read(input, Severity::Error)?;
	if diagnostics.iter().any(|d| d.getSeverity() == Severity::Error) {
		return Err(Failure { diagnostics });
	}
	return Ok(document);
}


// --------------------------------------------------------------------------------------------- //
//
/// Parses BibTeX into a bibliography, reporting problems as diagnostics.
///
/// Under permissive reading, a syntax error is a warning and the unparsed text is skipped.
/// Under strict reading, it is an error.
///
/// # Inputs
/// - `input`: the raw bytes of the file, which must be UTF-8.
/// - `options`: the reading options, such as whether the reading is permissive.
///
/// # Output
/// Returns the bibliography, with the diagnostics of the reading and of lowering.
///
/// # Errors
/// Returns [Failure] if the input is not UTF-8, or if lowering reports an error.
pub(crate) fn parse(input: &[u8], options: &ParseOptions) -> Result<Parsed<Bibliography>, Failure> {
	let severity = if options.permissive {
		// The unparsed text is skipped, and each skip reported.
		Severity::Warning
	} else {
		Severity::Error
	};
	let (document, diagnostics) = read(input, severity)?;
	let parsed = lower::lower(&document, options, diagnostics)?;
	return Ok(Parsed { value: parsed.value.bibliography, diagnostics: parsed.diagnostics });
}


// --------------------------------------------------------------------------------------------- //
