//! Removing entries from a library by their keys.
//!
//! [`planRemoval`] changes nothing: it returns a [`Removal`] with the [`Edit`]s for [`SourceDocument::edit`](crate::SourceDocument::edit), which drop the entries and leave the rest of a file as it is.
//!
//! An entry that another names in its `crossref` or `xdata` field is not removed unless [`RemoveOptions::force`] says so.

use std::collections::BTreeSet;

use serde::Serialize;

use super::shared::{buildFailure, buildWarning, getReferences};
use crate::formats::bibtex::Edit;
use crate::model::Expansion;
use crate::{Bibliography, Failure, Parsed};


// --------------------------------------------------------------------------------------------- //
//                                          input, output                                        //
// --------------------------------------------------------------------------------------------- //


/// Options of [`planRemoval`].
///
/// # Fields
/// - `force`: remove entries although others refer to them.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RemoveOptions {
	pub force: bool,
}


// --------------------------------------------------------------------------------------------- //
//
/// An entry to be removed.
///
/// # Fields
/// - `position`: its position in the library.
/// - `key`: its citation key.
/// - `referencedBy`: the keys of the remaining entries that refer to it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Removed {
	pub position: usize,
	pub key: String,
	pub referencedBy: Vec<String>,
}


// --------------------------------------------------------------------------------------------- //
//
/// What removing entries would do.
///
/// # Fields
/// - `removed`: the entries, in the order of the library.
/// - `edits`: the changes, which are not serialised.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Removal {
	pub removed: Vec<Removed>,
	#[serde(skip)]
	pub edits: Vec<Edit>,
}


// --------------------------------------------------------------------------------------------- //
//                                            planning                                           //
// --------------------------------------------------------------------------------------------- //


/// Plans the removal of the entries with the given keys.
///
/// # Inputs
/// - `bibliography`: the library.
///   It is not changed.
/// - `keys`: the citation keys, matched exactly; a repeated key counts once.
/// - `options`: whether to remove entries that others refer to.
///
/// # Output
/// Returns the [`Removal`], with a warning for each reference that it leaves without a target.
///
/// # Errors
/// Returns [`Failure`], and plans nothing, when a key names no entry or several, or when a remaining entry refers to one of them and `force` is not set.
pub fn planRemoval(bibliography: &Bibliography, keys: &[String], options: &RemoveOptions) -> Result<Parsed<Removal>, Failure> {
	let mut positions = BTreeSet::new();
	for key in keys {
		match bibliography.getPositions(key)[..] {
			[position] => positions.insert(position),
			[] => return Err(buildFailure("remove.noSuchKey", format!("there is no entry with the key {key:?}"))),
			_ => return Err(buildFailure("remove.ambiguousKey", format!("several entries have the key {key:?}: give them different keys first, or use deduplicate"))),
		};
	}

	let mut total = Expansion::default();
	let mut removed = Vec::new();
	let mut diagnostics = Vec::new();
	for &position in &positions {
		let key = bibliography.getEntries()[position].getKey().to_string();
		let mut referencedBy = Vec::new();
		for (i, entry) in bibliography.getEntries().iter().enumerate() {
			if positions.contains(&i) {
				continue;
			}
			let refers = ["crossref", "xdata"].into_iter().any(|field| getReferences(bibliography, entry, field, &mut total).iter().any(|name| name.to_lowercase() == key.to_lowercase()));
			if refers {
				referencedBy.push(entry.getKey().to_string());
			}
		}
		if ! referencedBy.is_empty() {
			let message = format!("{key:?} is referred to by {}", referencedBy.join(", "));
			if ! options.force {
				return Err(buildFailure("remove.referenced", format!("{message}: remove those entries too, or force the removal")));
			}
			diagnostics.push(buildWarning("remove.dangling", format!("{message}, which now refer to nothing")).attachEntry(key.as_str()));
		}
		removed.push(Removed { position, key, referencedBy });
	}

	let edits = positions.into_iter().map(|entry| Edit::Remove { entry }).collect();
	return Ok(Parsed { value: Removal { removed, edits }, diagnostics });
}


// --------------------------------------------------------------------------------------------- //
