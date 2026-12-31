//! YAML reader and writer. Not implemented yet.

use crate::{Bibliography, Failure, ParseOptions, Parsed, RenderOptions};

pub(crate) fn parse(
    _input: &[u8],
    _options: &ParseOptions,
) -> Result<Parsed<Bibliography>, Failure> {
    Err(Failure::not_implemented("reading YAML"))
}

pub(crate) fn render(
    _bibliography: &Bibliography,
    _options: &RenderOptions,
) -> Result<Parsed<Vec<u8>>, Failure> {
    Err(Failure::not_implemented("writing YAML"))
}
