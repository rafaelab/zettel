//! BibTeX: lossless parser, lowering to the model, and writer. Not implemented yet.

mod writer;

pub(crate) use writer::render;

use crate::{Bibliography, Failure, ParseOptions, Parsed};

/// Lossless syntax tree of a BibTeX file.
#[derive(Debug)]
#[non_exhaustive]
pub struct SourceDocument {}

/// Parses BibTeX for source-preserving editing.
pub fn parse_source(_input: &[u8]) -> Result<SourceDocument, Failure> {
    Err(Failure::not_implemented("source-preserving BibTeX parsing"))
}

pub(crate) fn parse(
    _input: &[u8],
    _options: &ParseOptions,
) -> Result<Parsed<Bibliography>, Failure> {
    Err(Failure::not_implemented("reading BibTeX"))
}
