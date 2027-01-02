//! Tests of `src/operations/deduplicate.rs` that need its private items: a child module of it, compiled with the crate.

use super::*;
use crate::{Format, ParseOptions, parse};

#[test]
fn collaborationsAreComparedByTheirWholeName() {
	let text = "@article{a, author = {CMS Collaboration}, title = {A measurement}, year = {2024}}\n\
			@article{b, author = {{CMS Collaboration}}, title = {A measurement}, year = {2024}}\n\
			@article{c, author = {ATLAS Collaboration}, title = {A measurement}, year = {2024}}";
	let bibliography = parse(text.as_bytes(), Format::Bibtex, &ParseOptions::default()).unwrap().value;
	let groups = findDuplicates(&bibliography, &DetectOptions::default());
	assert_eq!(groups.len(), 1, "{groups:?}");
	assert_eq!(groups[0].keys.len(), 2, "{groups:?}");
}


// --------------------------------------------------------------------------------------------- //
