//! Assigns generated citation keys to the entries of a bibliography.

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};

use super::keys::{KeySet, baseToken, checkForcedKey, generateKey, isGeneratedKey, yearToken};
use super::shared::{KeyChange, failure, rewriteReferences, warning};
use crate::{Bibliography, CitationKey, Diagnostic, Entry, Failure};

/// Which entries receive a new key.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Scope {
	/// Those whose key does not have the generated form, as in `smith2024a`.
	#[default]
	NonConforming,
	/// Every entry, including those whose key already has the generated form.
	All,
}

/// Options of [`generateKeys`].
///
/// # Fields
/// - `scope`: which entries are considered when `positions` is `None`. It does not apply to `positions`, and a `forcedKey` considers every entry.
/// - `positions`: the entries to consider, by position.
/// - `forcedKey`: this key instead of a generated one. Needs `positions` with one position, or a bibliography of one entry.
/// - `reserved`: keys in use elsewhere, such as those of the library the entries will join.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct KeyOptions {
	pub scope: Scope,
	pub positions: Option<Vec<usize>>,
	pub forcedKey: Option<String>,
	pub reserved: Vec<String>,
}

/// Changes keys in place and rewrites the `crossref` and `xdata` fields that name them. An entry without a four-digit year keeps its key, with a warning. A key in use, ignoring case, is never assigned.
///
/// An entry whose key already has its base token and year, ignoring case, keeps it (in lowercase), so that the suffixes of a group do not move between its entries. A generated key is never the old key of another entry, which would make existing citations point to a different work. A key that was shared by several entries is changed, but references to it are left as they are, with a warning.
///
/// # Inputs
/// - `bibliography`: the bibliography whose keys are changed in place.
/// - `options`: the entries to consider, the forced key if any, and the keys reserved elsewhere.
///
/// # Output
/// Returns the list of key changes, with the position and old and new key of each, and the warnings raised.
///
/// # Errors
/// Returns [`Failure`] if a position is out of range, a forced key is given for other than one entry, the forced key is invalid or in use, a key cannot be generated, or the references cannot be rewritten. On error, the bibliography may be left with some keys changed and references not rewritten.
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
	// Keys that stay are reserved.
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
	// The keys that entries keep, up to case. A shared key goes to the first entry that it suits.
	let mut retained = HashMap::new();
	// What a generated key must avoid: besides `taken`, every old key.
	let mut used = taken.clone();
	if options.forcedKey.is_none() {
		for &i in &eligible {
			let entry = &original.entries()[i];
			let key = entry.key().asStr().to_lowercase();
			if !taken.contains(&key) && suits(&key, entry, &original) {
				taken.insert(&key);
				used.insert(&key);
				retained.insert(i, key);
			}
		}
		for &i in &eligible {
			used.insert(original.entries()[i].key().asStr());
		}
	}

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
			None => match retained.get(&i) {
				Some(kept) => CitationKey::new(kept.as_str()).map_err(|e| failure("key.invalid", e.to_string()))?,
				None => generateKey(entry, &original, &used).map_err(|e| failure("key.notGenerated", e.to_string()))?,
			},
		};
		used.insert(key.asStr());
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

/// Whether `key`, in lowercase, is a generated key with the base token and year of `entry`.
///
/// # Inputs
/// - `key`: the key to test.
/// - `entry`: the entry that it is the key of.
/// - `bibliography`: the bibliography that resolves macros in the entry.
///
/// # Output
/// Returns `true` when a regenerated key could differ from `key` only in its suffix.
fn suits(key: &str, entry: &Entry, bibliography: &Bibliography) -> bool {
	let Ok(year) = yearToken(entry, bibliography) else {
		return false;
	};
	isGeneratedKey(key) && key[..key.len() - 1] == format!("{}{year}", baseToken(entry, bibliography))
}
