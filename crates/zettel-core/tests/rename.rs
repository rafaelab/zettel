//! Tests of `planRename` through the public interface, with the edits applied to a file in memory.

use zettel_core::operations::rename::planRename;
use zettel_core::{ParseOptions, RenderOptions, parseSource};


// --------------------------------------------------------------------------------------------- //
//                                             setup                                             //
// --------------------------------------------------------------------------------------------- //


/// A library with comments and a reference.
const library: &str = "% mine\n@Book{ whole , title = {W}, year = 2000}\n\n@incollection{part,\n  title = {P},  crossref = {Whole}}\n@misc{other, title = {O}}\n";

/// Renames an entry of [`library`], and gives the text or the code of the error.
fn rename(from: &str, to: &str) -> Result<String, String> {
	let document = parseSource(library.as_bytes()).unwrap();
	let lowered = document.lower(&ParseOptions::default()).unwrap().value;
	let plan = planRename(&lowered.bibliography, from, to).map_err(|f| f.diagnostics[0].getCode().to_owned())?;
	let out = document.edit(&lowered, &plan.value.edits, &RenderOptions::default()).unwrap().value;
	return Ok(String::from_utf8(out).unwrap());
}


// --------------------------------------------------------------------------------------------- //
//                                             tests                                             //
// --------------------------------------------------------------------------------------------- //


#[test]
fn theKeyAndItsReferencesChange() {
	let expected = library.replace("{ whole ,", "{ tome ,").replace("{Whole}", "{tome}");
	assert_eq!(rename("whole", "tome").unwrap(), expected);
	assert_eq!(rename("whole", "whole").unwrap(), library);
	assert!(rename("other", "Other").unwrap().contains("{Other,"));
}


#[test]
fn whatCannotBeAKeyIsRefused() {
	for (from, to, code) in [("none", "x", "rename.noSuchKey"), ("whole", "PART", "rename.keyTaken"), ("whole", "a b", "rename.invalidKey"), ("whole", "", "rename.invalidKey")] {
		assert_eq!(rename(from, to).unwrap_err(), code);
	}
}


// --------------------------------------------------------------------------------------------- //
