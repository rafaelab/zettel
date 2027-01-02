//! Renaming one entry of a library: a new citation key, chosen by you.
//!
//! [`planRename`] changes nothing: it returns a [`Rename`] with the [`Edit`]s for [`SourceDocument::edit`](crate::SourceDocument::edit).
//! The `crossref` and `xdata` fields that name the entry are rewritten with it.
//! Citations in your `.tex` files are not touched.
//!
//! For keys made by rule, see [`rekey`](super::rekey).

use std::collections::HashMap;

use serde::Serialize;

use super::keys::checkForcedKey;
use super::shared::{buildFailure, rewriteReferences};
use crate::formats::bibtex::Edit;
use crate::{Bibliography, Failure, Parsed};


// --------------------------------------------------------------------------------------------- //
//                                             output                                            //
// --------------------------------------------------------------------------------------------- //


/// What renaming an entry would do.
///
/// # Fields
/// - `position`: the position of the entry in the library.
/// - `from`: its key.
/// - `to`: the new key.
/// - `references`: the keys of the entries whose references are rewritten.
/// - `edits`: the changes, which are not serialised; none when the key is already `to`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Rename {
	pub position: usize,
	pub from: String,
	pub to: String,
	pub references: Vec<String>,
	#[serde(skip)]
	pub edits: Vec<Edit>,
}


// --------------------------------------------------------------------------------------------- //
//                                            planning                                           //
// --------------------------------------------------------------------------------------------- //


/// Plans the change of one citation key.
///
/// # Inputs
/// - `bibliography`: the library.
///   It is not changed.
/// - `from`: the key of the entry, matched exactly.
/// - `to`: the new key.
///
/// # Output
/// Returns the [`Rename`], with a note for each reference that is rewritten.
///
/// # Errors
/// Returns [`Failure`] when `from` names no entry or several, when `to` is not a usable key, or when another entry has it, ignoring case.
pub fn planRename(bibliography: &Bibliography, from: &str, to: &str) -> Result<Parsed<Rename>, Failure> {
	let position = match bibliography.getPositions(from)[..] {
		[position] => position,
		[] => return Err(buildFailure("rename.noSuchKey", format!("there is no entry with the key {from:?}"))),
		_ => return Err(buildFailure("rename.ambiguousKey", format!("several entries have the key {from:?}: use deduplicate, or edit the file"))),
	};
	let key = checkForcedKey(to).map_err(|error| buildFailure("rename.invalidKey", error.to_string()))?;
	let to = key.to_string();
	let lower = to.to_lowercase();
	if bibliography.getEntries().iter().enumerate().any(|(i, e)| i != position && e.getKey().getStr().to_lowercase() == lower) {
		return Err(buildFailure("rename.keyTaken", format!("the key {to:?} is in use")));
	}

	let mut plan = Rename { position, from: from.to_owned(), to, references: Vec::new(), edits: Vec::new() };
	let mut diagnostics = Vec::new();
	if plan.from == plan.to {
		return Ok(Parsed { value: plan, diagnostics });
	}
	plan.edits.push(Edit::SetKey { entry: position, key });

	// A reference ignores case, so one to a key shared in that sense would be ambiguous.
	let old = from.to_lowercase();
	let isShared = bibliography.getEntries().iter().filter(|e| e.getKey().getStr().to_lowercase() == old).count() > 1;
	if isShared {
		return Ok(Parsed { value: plan, diagnostics });
	}
	let renamed = HashMap::from([(old, plan.to.clone())]);
	for (i, entry) in bibliography.getEntries().iter().enumerate() {
		let mut changed = entry.clone();
		rewriteReferences(bibliography, &mut changed, &renamed, &mut diagnostics)?;
		let mut isChanged = false;
		for (name, value) in changed.getFields().iter() {
			if entry.get(name) != Some(value) {
				plan.edits.push(Edit::SetField { entry: i, name: name.to_owned(), value: value.clone() });
				isChanged = true;
			}
		}
		if isChanged {
			plan.references.push(if i == position { plan.to.clone() } else { entry.getKey().to_string() });
		}
	}
	return Ok(Parsed { value: plan, diagnostics });
}


// --------------------------------------------------------------------------------------------- //
//                                             tests                                             //
// --------------------------------------------------------------------------------------------- //


#[cfg(test)]
mod tests {
	use super::*;
	use crate::{ParseOptions, RenderOptions, parseSource};

	const library: &str = "% mine\n@Book{ whole , title = {W}, year = 2000}\n\n@incollection{part,\n  title = {P},  crossref = {Whole}}\n@misc{other, title = {O}}\n";

	/// Renames an entry of [`library`], and gives the text or the code of the error.
	fn rename(from: &str, to: &str) -> Result<String, String> {
		let document = parseSource(library.as_bytes()).unwrap();
		let lowered = document.lower(&ParseOptions::default()).unwrap().value;
		let plan = planRename(&lowered.bibliography, from, to).map_err(|f| f.diagnostics[0].getCode().to_owned())?;
		let out = document.edit(&lowered, &plan.value.edits, &RenderOptions::default()).unwrap().value;
		return Ok(String::from_utf8(out).unwrap());
	}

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
}


// --------------------------------------------------------------------------------------------- //
