//! Assigns generated citation keys to the entries of a bibliography.

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};

use super::keys::{KeySet, checkForcedKey, generateKey, isGeneratedKey, yearToken};
use super::shared::{KeyChange, failure, rewriteReferences, warning};
use crate::{Bibliography, Diagnostic, Failure};

/// Which entries receive a new key.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Scope {
	/// Those whose key does not have the generated form, as in `smith2024a`.
	#[default]
	NonConforming,
	All,
}

/// Options of [`generateKeys`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct KeyOptions {
	pub scope: Scope,
	/// The entries to consider, by position; `scope` does not apply to them.
	pub positions: Option<Vec<usize>>,
	/// This key instead of a generated one. Needs `positions` with one position, or a bibliography of one entry.
	pub forcedKey: Option<String>,
	/// Keys in use elsewhere, such as those of the library the entries will join.
	pub reserved: Vec<String>,
}

/// Changes keys in place and rewrites the `crossref` and `xdata` fields that name them. An entry without a four-digit year keeps its key, with a warning. A key in use, ignoring case, is never assigned.
pub fn generateKeys(bibliography: &mut Bibliography, options: &KeyOptions) -> Result<(Vec<KeyChange>, Vec<Diagnostic>), Failure> {
	let count = bibliography.entries().len();
	let selected: Vec<usize> = match &options.positions {
		Some(positions) => {
			if let Some(i) = positions.iter().find(|&&i| i >= count) {
				return Err(failure("key.noSuchEntry", format!("there is no entry at position {i}")));
			}
			let mut positions = positions.clone();
			positions.sort_unstable();
			positions.dedup();
			positions
		}
		None => (0..count).filter(|&i| options.forcedKey.is_some() || options.scope == Scope::All || !isGeneratedKey(bibliography.entries()[i].key().asStr())).collect(),
	};
	if options.forcedKey.is_some() && selected.len() != 1 {
		return Err(failure("key.forcedNeedsOneEntry", "a forced key applies to exactly one entry"));
	}

	let mut diagnostics = Vec::new();
	let mut eligible = Vec::new();
	for &i in &selected {
		let entry = &bibliography.entries()[i];
		if options.forcedKey.is_none()
			&& let Err(error) = yearToken(entry, bibliography)
		{
			diagnostics.push(warning("key.notGenerated", error.to_string()).inEntry(entry.key().asStr()));
		} else {
			eligible.push(i);
		}
	}
	let regenerated: HashSet<usize> = eligible.iter().copied().collect();
	let mut taken = KeySet::default();
	for key in &options.reserved {
		taken.insert(key);
	}
	for (i, entry) in bibliography.entries().iter().enumerate() {
		if !regenerated.contains(&i) {
			taken.insert(entry.key().asStr());
		}
	}

	let original = bibliography.clone();
	let mut changes = Vec::new();
	for i in eligible {
		let entry = &original.entries()[i];
		let key = match &options.forcedKey {
			Some(forced) => {
				let key = checkForcedKey(forced).map_err(|e| failure("key.invalid", e.to_string()))?;
				if taken.contains(key.asStr()) {
					return Err(failure("key.taken", format!("the key {key} is in use")));
				}
				key
			}
			None => generateKey(entry, &original, &taken).map_err(|e| failure("key.notGenerated", e.to_string()))?,
		};
		taken.insert(key.asStr());
		if key != *entry.key() {
			changes.push(KeyChange { position: i, from: entry.key().to_string(), to: key.to_string() });
			bibliography.entriesMut()[i].setKey(key);
		}
	}

	let mut uses: HashMap<String, usize> = HashMap::new();
	for entry in original.entries() {
		*uses.entry(entry.key().asStr().to_lowercase()).or_default() += 1;
	}
	let mut renamed = HashMap::new();
	for change in &changes {
		let old = change.from.to_lowercase();
		if uses[&old] == 1 {
			renamed.insert(old, change.to.clone());
		} else {
			let message = format!("{:?} was the key of several entries: references to it are left as they are", change.from);
			diagnostics.push(warning("key.ambiguousReference", message).inEntry(&change.to));
		}
	}
	for entry in bibliography.entriesMut() {
		rewriteReferences(&original, entry, &renamed, &mut diagnostics)?;
	}
	Ok((changes, diagnostics))
}
