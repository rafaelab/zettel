//! Canonical and source-preserving BibTeX output. Not implemented yet.

use crate::{Bibliography, Failure, Parsed, RenderOptions};

pub(crate) fn render(
    _bibliography: &Bibliography,
    _options: &RenderOptions,
) -> Result<Parsed<Vec<u8>>, Failure> {
    Err(Failure::not_implemented("writing BibTeX"))
}
