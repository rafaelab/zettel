//! Tests of `planRemoval` through the public interface, with the edits applied to a file in memory.

use zettel_core::operations::remove::{RemoveOptions, planRemoval};
use zettel_core::{ParseOptions, RenderOptions, parseSource};


// --------------------------------------------------------------------------------------------- //
//                                             setup                                             //
// --------------------------------------------------------------------------------------------- //


/// A library with comments, a macro, and a reference.
const library: &str = "% mine\n@string{p = {Press}}\n\n@book{whole, title = {W}, publisher = p, year = 2000}\n\n% about the part\n@incollection{part, title = {P}, crossref = {whole}}\n\n@misc{other, title = {O}}\n";

/// Removes `keys` from [`library`], and gives the text or the code of the error.
fn remove(keys: &[&str], force: bool) -> Result<String, String> {
	let document = parseSource(library.as_bytes()).unwrap();
	let lowered = document.lower(&ParseOptions::default()).unwrap().value;
	let keys: Vec<String> = keys.iter().map(|k| (*k).to_owned()).collect();
	let plan = planRemoval(&lowered.bibliography, &keys, &RemoveOptions { force }).map_err(|f| f.diagnostics[0].getCode().to_owned())?;
	let out = document.edit(&lowered, &plan.value.edits, &RenderOptions::default()).unwrap().value;
	return Ok(String::from_utf8(out).unwrap());
}


// --------------------------------------------------------------------------------------------- //
//                                             tests                                             //
// --------------------------------------------------------------------------------------------- //


#[test]
fn onlyTheNamedEntriesGo() {
	let out = remove(&["other", "other"], false).unwrap();
	assert_eq!(out.trim_end(), library.replace("@misc{other, title = {O}}\n", "").trim_end());
	let out = remove(&["whole", "part"], false).unwrap();
	assert!(out.contains("% mine") && out.contains("% about the part") && out.contains("@misc{other") && ! out.contains("crossref"), "{out}");
}


#[test]
fn aReferredEntryStaysUnlessForced() {
	assert_eq!(remove(&["whole"], false).unwrap_err(), "remove.referenced");
	assert!(! remove(&["whole"], true).unwrap().contains("@book"));
	assert_eq!(remove(&["other", "none"], false).unwrap_err(), "remove.noSuchKey");
}


// --------------------------------------------------------------------------------------------- //
