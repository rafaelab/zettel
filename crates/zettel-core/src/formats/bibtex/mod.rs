//! BibTeX: lossless parser, lowering to the model, and writer.
//!
//! [`parse_source`] gives a [`SourceDocument`], the file as written;
//! [`SourceDocument::lower`] gives the semantic model of it, with the block each item
//! comes from.
//!
//! # Contract with the writer
//!
//! A [`SourceDocument`] owns the input text and divides it into [`Block`]s, which are
//! contiguous and cover every byte. All offsets are byte offsets into that text and lie
//! on character boundaries. Whatever no range names (white space, `@`, `=`, `#`, the
//! delimiters) is read from the text between the ranges.
//!
//! - **Unmodified output** is [`SourceDocument::text`].
//! - **Editing** is replacing disjoint ranges of the text, applied from the end so that
//!   the earlier offsets stay valid, and parsing the result again. Every byte outside the
//!   ranges is then unchanged.
//!     - Set a field: replace `field.value.span()`.
//!     - Remove a field: remove `field.span()` and the white space before it.
//!     - Add a field: insert before `entry.close`, after adding a comma to the last
//!       field if its `comma` is `None` (or after the key if there are no fields and
//!       `key_comma` is `None`).
//!     - Rename a key: replace `entry.key`. Remove an entry: remove `block.span`.
//! - **Model to source**: [`Lowered::entries`] maps each entry and field to its block and
//!   raw field. [`Lowered::renamed`] lists the macros whose name in the model is not the
//!   one in the file; a value written into the file must use the file's name. A new value
//!   that refers to a macro must stand below its definition.
//! - **Canonical output** from a document: the model has no free text, so a writer that
//!   keeps it takes it from the [`BlockKind::Free`] blocks.
//!
//! What lowering changes, and a writer must therefore undo or respect:
//!
//! - Entry types and field names are lower case.
//! - White space is compressed, and field values are trimmed.
//! - Text fields (see `is_tex_field`) and names are TeX-decoded by
//!   [`decode_bibtex`](crate::tex::decode_bibtex). Other fields, preambles, comments, the
//!   definitions that these or name fields use, and the text in a name field that refers
//!   to a macro are as written. A writer escapes `&`, `%`, `#`, and `_`
//!   only in decoded text, only outside math and verbatim arguments such as that of
//!   `\url`, and only if not escaped already.
//! - `month = jan` is the text `"jan"`. It is written bare only if the document does not
//!   define `jan` above it.
//! - Commas that end a name are dropped.
//! - A name list is parsed from the TeX and then decoded, so a part may start with a
//!   brace group such as `{Ö}`, which BibTeX skips when it looks for the case of a word.

mod lexer;
mod lower;
mod parser;
#[cfg(test)]
mod tests;
mod writer;

use std::ops::Range;

pub use lower::{EntrySource, Lowered, Renamed};
pub use parser::{Block, BlockKind, Part, PartKind, RawEntry, RawField, Value};
pub use writer::Edit;
pub(crate) use writer::render;

use crate::{Bibliography, Diagnostic, Failure, Location, ParseOptions, Parsed, Severity};

/// The month macros predefined by the standard styles.
const MONTHS: [&str; 12] = [
    "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
];

/// Fields whose values are TeX text, besides the name fields. All others, such as `doi`,
/// `url`, `file`, `eprint`, and unknown fields, are verbatim.
const TEX_FIELDS: [&str; 37] = [
    "abstract",
    "addendum",
    "address",
    "annotation",
    "annote",
    "booksubtitle",
    "booktitle",
    "chapter",
    "edition",
    "eventtitle",
    "howpublished",
    "institution",
    "issue",
    "issuetitle",
    "journal",
    "journalsubtitle",
    "journaltitle",
    "key",
    "keywords",
    "language",
    "location",
    "maintitle",
    "month",
    "note",
    "number",
    "organization",
    "pages",
    "publisher",
    "school",
    "series",
    "shorttitle",
    "subtitle",
    "title",
    "titleaddon",
    "type",
    "venue",
    "volume",
];

/// Whether the field holds TeX text, which the reader decodes and a writer escapes.
fn is_tex_field(name: &str) -> bool {
    TEX_FIELDS.iter().any(|f| f.eq_ignore_ascii_case(name))
}

/// A BibTeX file as written: its text and the blocks that cover it.
#[derive(Debug, Clone)]
pub struct SourceDocument {
    text: String,
    blocks: Vec<Block>,
    /// Offsets of the line starts, and the number of characters before every
    /// [`CHUNK`]th byte, so that locating an offset takes bounded time.
    lines: Vec<usize>,
    chars: Vec<usize>,
}

const CHUNK: usize = 256;

fn count_chars(bytes: &[u8]) -> usize {
    // Every byte of UTF-8 that is not a continuation byte starts a scalar value.
    bytes
        .iter()
        .filter(|&&b| b & 0b1100_0000 != 0b1000_0000)
        .count()
}

impl SourceDocument {
    fn new(text: String, blocks: Vec<Block>) -> Self {
        let bytes = text.as_bytes();
        let newlines = bytes.iter().enumerate().filter(|&(_, &b)| b == b'\n');
        let lines = std::iter::once(0)
            .chain(newlines.map(|(i, _)| i + 1))
            .collect();
        let mut chars = vec![0];
        let mut total = 0;
        for chunk in bytes.chunks(CHUNK) {
            total += count_chars(chunk);
            chars.push(total);
        }
        Self {
            text,
            blocks,
            lines,
            chars,
        }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn blocks(&self) -> &[Block] {
        &self.blocks
    }

    /// The text of a range of one of the blocks.
    pub fn slice(&self, range: Range<usize>) -> &str {
        &self.text[range]
    }

    /// The line and column of a byte offset.
    pub fn location(&self, offset: usize) -> Location {
        let offset = offset.min(self.text.len());
        let line = self.lines.partition_point(|&start| start <= offset);
        let before = |at: usize| {
            let chunk = at / CHUNK;
            self.chars[chunk] + count_chars(&self.text.as_bytes()[chunk * CHUNK..at])
        };
        let column = 1 + before(offset) - before(self.lines[line - 1]);
        Location::new(offset, line, column)
    }

    /// The bibliography that the document describes, and where each item of it is.
    pub fn lower(&self, options: &ParseOptions) -> Result<Parsed<Lowered>, Failure> {
        lower::lower(self, options, Vec::new())
    }
}

/// Builds the syntax tree, with a diagnostic of the given severity for each syntax error.
fn read(input: &[u8], severity: Severity) -> Result<(SourceDocument, Vec<Diagnostic>), Failure> {
    let text = std::str::from_utf8(input).map_err(|error| {
        let message = "the input is not UTF-8";
        Diagnostic::new("bibtex.encoding", Severity::Error, message)
            .at(Location::from_offset(input, error.valid_up_to()))
    })?;
    let tree = parser::parse(text);
    let document = SourceDocument::new(text.to_owned(), tree.blocks);
    let report = |code, severity, message: &str, at| {
        Diagnostic::new(code, severity, message).at(document.location(at))
    };
    let mut diagnostics: Vec<Diagnostic> = tree
        .errors
        .iter()
        .map(|e| report("bibtex.syntax", severity, e.message, e.at))
        .collect();
    diagnostics.extend(tree.open_comments.iter().map(|&at| {
        let message = "the group of this `@comment` is never closed: only the word is skipped";
        report("bibtex.unclosedComment", Severity::Warning, message, at)
    }));
    // An error whatever the reading: entries must not go missing unnoticed.
    diagnostics.extend(tree.stopped.map(|at| {
        let message = format!(
            "too many syntax errors: reading stopped after {}, and nothing below this point, \
             entries included, was read",
            parser::MAX_ERRORS
        );
        report("bibtex.tooManyErrors", Severity::Error, &message, at)
    }));
    Ok((document, diagnostics))
}

/// Parses BibTeX for source-preserving editing. A syntax error is a failure; what the
/// model cannot hold, such as a repeated field, is not checked until lowering.
pub fn parse_source(input: &[u8]) -> Result<SourceDocument, Failure> {
    let (document, diagnostics) = read(input, Severity::Error)?;
    if diagnostics.iter().any(|d| d.severity() == Severity::Error) {
        Err(Failure { diagnostics })
    } else {
        Ok(document)
    }
}

pub(crate) fn parse(input: &[u8], options: &ParseOptions) -> Result<Parsed<Bibliography>, Failure> {
    let severity = if options.permissive {
        // The unparsed text is skipped, and each skip reported.
        Severity::Warning
    } else {
        Severity::Error
    };
    let (document, diagnostics) = read(input, severity)?;
    let parsed = lower::lower(&document, options, diagnostics)?;
    Ok(Parsed {
        value: parsed.value.bibliography,
        diagnostics: parsed.diagnostics,
    })
}
