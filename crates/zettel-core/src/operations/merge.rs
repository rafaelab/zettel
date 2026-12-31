//! Concatenation of bibliographies, with a stated policy for keys that collide.
//!
//! What an input means is kept: an `@string` name that another input defines differently, or uses without defining, is renamed.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use serde::{Deserialize, Serialize};

use super::keys::{KeySet, isGeneratedKey, nextAvailableKey};
use super::shared::{Collapsed, Keep, KeyChange, Prefer, collapse, failure, info, referenceFields, references, rewriteReferences, setField, warning};
use crate::model::Expansion;
use crate::{Bibliography, CitationKey, Diagnostic, Entry, Failure, FieldValue, Piece, StringDefinition};

/// What to do with entries whose keys are equal ignoring case, which BibTeX does not tell apart. Entries with the same key and content, whose `crossref` and `xdata` targets are also identical, become one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ConflictPolicy {
	/// Fail, naming the keys.
	Error,
	/// Keep the first entry and drop the others.
	KeepFirst,
	/// Keep the last entry and drop the others.
	KeepLast,
	/// Keep every entry, giving the later ones new keys.
	Rename,
	/// Unite the fields. Values that differ are an error unless `prefer` says which to keep.
	Combine,
}

/// The result of [`merge`]. Positions count the entries of all inputs in order.
///
/// # Fields
/// - `bibliography`: the joined entries, with the renamed keys and rewritten references.
/// - `removed`: the entries dropped, or changed by combining, as they were; exact repetitions are not listed.
/// - `renamed`: the keys that were changed, with the positions of their entries.
/// - `diagnostics`: the warnings and notes raised while merging.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Merged {
	pub bibliography: Bibliography,
	pub removed: Vec<Entry>,
	pub renamed: Vec<KeyChange>,
	pub diagnostics: Vec<Diagnostic>,
}

/// The names of the macros that `value` refers to, in the order they appear.
///
/// # Inputs
/// - `value`: the field value to scan.
///
/// # Output
/// Returns the macro names as written. A value that is not an expression has none.
fn macroNames(value: &FieldValue) -> impl Iterator<Item = &str> {
	let pieces = match value {
		FieldValue::Expression(e) => e.pieces(),
		_ => &[],
	};
	pieces.iter().filter_map(|p| match p {
		Piece::Macro(name) => Some(name.as_str()),
		Piece::Text(_) => None,
	})
}

/// The month macros predefined by the standard styles.
const monthNames: [&str; 12] = ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"];

/// The macros that `bibliography` refers to and does not itself define there.
///
/// A `@string` value counts only the macros that are not defined before it. Fields and preambles count the macros that are not defined anywhere in the bibliography. A `month` field whose text is a lower-case abbreviation such as `jan` counts as the macro of that name.
///
/// # Inputs
/// - `bibliography`: the bibliography to scan.
///
/// # Output
/// Returns the free macro names, in lowercase.
fn freeMacros(bibliography: &Bibliography) -> HashSet<String> {
	let mut defined = HashSet::new();
	let mut free = HashSet::new();
	for definition in bibliography.strings() {
		for name in macroNames(definition.value()) {
			let name = name.to_ascii_lowercase();
			if !defined.contains(&name) {
				free.insert(name);
			}
		}
		defined.insert(definition.name().to_ascii_lowercase());
	}
	let fields = || bibliography.entries().iter().flat_map(|e| e.fields().iter());
	let values = fields().map(|(_, v)| v).chain(bibliography.preambles());
	// `month = jan` is read as the text `jan`, and written as the macro again.
	let months = fields().filter(|(name, _)| name.eq_ignore_ascii_case("month")).filter_map(|(_, v)| v.asText()).filter(|text| monthNames.contains(text));
	for name in values.flat_map(macroNames).chain(months) {
		let name = name.to_ascii_lowercase();
		if !defined.contains(&name) {
			free.insert(name);
		}
	}
	free
}

/// `value` with the macros renamed as `names` says, by lower-case name.
///
/// # Inputs
/// - `value`: the field value or preamble to rewrite.
/// - `names`: the new names, keyed by the lowercase old name.
///
/// # Output
/// Returns `value` unchanged if it is not an expression. Otherwise returns the expression with each macro whose lowercase name is in `names` renamed, and the others kept.
///
/// # Errors
/// Returns [`Failure`] if the rewritten pieces do not form a valid expression.
fn renamedMacros(value: &FieldValue, names: &HashMap<String, String>) -> Result<FieldValue, Failure> {
	let FieldValue::Expression(expression) = value else {
		return Ok(value.clone());
	};
	let pieces = expression
		.pieces()
		.iter()
		.map(|p| match p {
			Piece::Macro(name) => Piece::Macro(names.get(&name.to_ascii_lowercase()).unwrap_or(name).clone()),
			Piece::Text(text) => Piece::Text(text.clone()),
		})
		.collect();
	FieldValue::fromPieces(pieces).map_err(|e| Diagnostic::from(e).into())
}

/// The inputs as one bibliography, in which every reference to a macro means what it meant in its input, and the input of every entry.
///
/// A `@string` that another input defines differently, or uses without defining, is written under a new name `{name}_{n}`, and a warning is added to `diagnostics`. A `@string` that repeats an earlier one is not written again. Repeated preambles and comments are left out, with a note. Extensions that differ between inputs are overwritten under [`Prefer::Last`], kept under [`Prefer::First`], and are an error when `prefer` is `None`.
///
/// # Inputs
/// - `inputs`: the bibliographies to join, in order.
/// - `prefer`: which extension value to keep when inputs differ, or `None` to refuse such a difference.
/// - `diagnostics`: the list that receives the warnings and notes.
///
/// # Output
/// Returns the joined bibliography and, for each of its entries, the index of the input it came from.
///
/// # Errors
/// Returns [`Failure`] if a macro expression cannot be rebuilt, a definition or preamble is invalid, or an extension differs between inputs and `prefer` is `None`.
fn concatenate(inputs: &[Bibliography], prefer: Option<Prefer>, diagnostics: &mut Vec<Diagnostic>) -> Result<(Bibliography, Vec<usize>), Failure> {
	let free: Vec<HashSet<String>> = inputs.iter().map(freeMacros).collect();
	let mut taken: HashSet<String> = free.iter().flatten().cloned().collect();
	taken.extend(inputs.iter().flat_map(Bibliography::strings).map(|d| d.name().to_ascii_lowercase()));

	let mut out = Bibliography::new();
	let mut origin = Vec::new();
	// The definitions written so far, by the name they had in their input.
	let mut written: HashMap<String, Vec<StringDefinition>> = HashMap::new();
	for (i, input) in inputs.iter().enumerate() {
		let mut names: HashMap<String, String> = HashMap::new();
		for definition in input.strings() {
			let folded = definition.name().to_ascii_lowercase();
			let value = renamedMacros(definition.value(), &names)?;
			let usedElsewhere = free.iter().enumerate().any(|(j, f)| j != i && f.contains(&folded));
			let same = written.get(&folded).and_then(|list| list.iter().find(|d| *d.value() == value));
			if let Some(existing) = same {
				names.insert(folded, existing.name().to_owned());
				continue;
			}
			let clashes = usedElsewhere || written.contains_key(&folded);
			let name = if clashes {
				let new = (2..).map(|n| format!("{}_{n}", definition.name())).find(|n| !taken.contains(&n.to_ascii_lowercase())).unwrap_or_default();
				taken.insert(new.to_ascii_lowercase());
				let message = format!(
					"input {}: the macro {:?} is renamed {new:?}, as another input gives the \
                     name a different meaning",
					i + 1,
					definition.name()
				);
				diagnostics.push(warning("merge.renamedMacro", message));
				new
			} else {
				definition.name().to_owned()
			};
			names.insert(folded.clone(), name.clone());
			let definition = StringDefinition::new(name, value).map_err(Diagnostic::from)?;
			out.pushString(definition.clone()).map_err(Diagnostic::from)?;
			written.entry(folded).or_default().push(definition);
		}

		// Only the preambles of earlier inputs count as repetitions.
		let preambles = out.preambles().len();
		for value in input.preambles() {
			let value = renamedMacros(value, &names)?;
			if out.preambles()[..preambles].contains(&value) {
				diagnostics.push(info("merge.repeatedPreamble", "a repeated preamble is left out"));
			} else {
				out.pushPreamble(value).map_err(Diagnostic::from)?;
			}
		}
		let comments = out.comments().len();
		for comment in input.comments() {
			if out.comments()[..comments].contains(comment) {
				diagnostics.push(info("merge.repeatedComment", "a repeated comment is left out"));
			} else {
				out.commentsMut().push(comment.clone());
			}
		}
		for (name, value) in input.extensions() {
			match out.extensions().get(name) {
				Some(old) if old != value => match prefer {
					Some(side) => {
						let message = format!("`extensions.{name}` differs between inputs");
						diagnostics.push(warning("merge.extensionOverridden", message));
						if side == Prefer::Last {
							out.extensionsMut().insert(name.clone(), value.clone());
						}
					}
					None => {
						return Err(failure("merge.extensionConflict", format!("`extensions.{name}` differs between inputs: set `prefer`")));
					}
				},
				_ => {
					out.extensionsMut().insert(name.clone(), value.clone());
				}
			}
		}
		for entry in input.entries() {
			let mut entry = entry.clone();
			let changed: Vec<(String, FieldValue)> = entry.fields().iter().filter(|(_, v)| matches!(v, FieldValue::Expression(_))).map(|(n, v)| Ok((n.to_owned(), renamedMacros(v, &names)?))).collect::<Result<_, Failure>>()?;
			for (name, value) in changed {
				setField(&mut entry, &name, value)?;
			}
			out.push(entry);
			origin.push(i);
		}
	}
	Ok((out, origin))
}

/// How far a difference is followed up a chain of references.
const maxReferenceDepth: usize = 32;

/// A number for each entry, the same for two entries exactly when they have the same key, type, fields in any order, and extensions, and their `crossref` and `xdata` targets are the same in that sense too. A key names the entries of the input of the referring entry, and those of every input where that input has none.
///
/// The numbers are refined in rounds, until a round splits no class, or until [`maxReferenceDepth`] rounds have passed. After that, an entry with references is given a number of its own.
///
/// # Inputs
/// - `all`: the joined bibliography.
/// - `origin`: the input index of each entry of `all`.
///
/// # Output
/// Returns one class number for each entry of `all`, in the same order.
fn classes(all: &Bibliography, origin: &[usize]) -> Vec<usize> {
	let entries = all.entries();
	let mut ids = HashMap::new();
	let mut class: Vec<usize> = entries
		.iter()
		.map(|e| {
			let fields: BTreeMap<String, String> = e.fields().iter().map(|(n, v)| (n.to_ascii_lowercase(), format!("{v:?}"))).collect();
			let shallow = format!("{:?} {} {:?} {fields:?}", e.key(), e.entryType().asStr().to_ascii_lowercase(), e.extensions());
			let next = ids.len();
			*ids.entry(shallow).or_insert(next)
		})
		.collect();
	let mut count = ids.len();

	// By input and lower-case key; `None` stands for every input.
	let mut named: HashMap<(Option<usize>, String), Vec<usize>> = HashMap::new();
	for (i, entry) in entries.iter().enumerate() {
		let key = entry.key().asStr().to_lowercase();
		named.entry((Some(origin[i]), key.clone())).or_default().push(i);
		named.entry((None, key)).or_default().push(i);
	}
	let mut total = Expansion::default();
	let targets: Vec<Vec<(Option<usize>, String)>> = entries
		.iter()
		.enumerate()
		.map(|(i, entry)| {
			referenceFields
				.into_iter()
				.flat_map(|field| references(all, entry, field, &mut total))
				.map(|key| {
					let local = (Some(origin[i]), key.to_lowercase());
					if named.contains_key(&local) { local } else { (None, local.1) }
				})
				.collect()
		})
		.collect();

	for _ in 0..maxReferenceDepth {
		// Each set of target classes gets a number, computed once however often it is named.
		let mut sets: HashMap<Vec<usize>, usize> = HashMap::new();
		let mut ofName: HashMap<&(Option<usize>, String), usize> = HashMap::new();
		let mut refined = HashMap::new();
		let next: Vec<usize> = (0..entries.len())
			.map(|i| {
				let parents: Vec<Option<usize>> = targets[i]
					.iter()
					.map(|name| {
						let found = named.get(name)?;
						Some(*ofName.entry(name).or_insert_with(|| {
							let mut set: Vec<usize> = found.iter().map(|&j| class[j]).collect();
							set.sort_unstable();
							set.dedup();
							let next = sets.len();
							*sets.entry(set).or_insert(next)
						}))
					})
					.collect();
				let next = refined.len();
				*refined.entry((class[i], parents)).or_insert(next)
			})
			.collect();
		// Refinement only splits classes, so an equal number means that it is done.
		let done = refined.len() == count;
		count = refined.len();
		class = next;
		if done {
			return class;
		}
	}
	// Chains too long to compare: an entry with references is like no other.
	for (i, targets) in targets.iter().enumerate() {
		if !targets.is_empty() {
			class[i] = count + i;
		}
	}
	class
}

/// A free key for a later entry: the first free suffix from `a` for a generated key, and otherwise a number, from `next` on, which is moved past the number taken.
///
/// # Inputs
/// - `old`: the key of the entry being renamed.
/// - `taken`: the keys already in use.
/// - `next`: the first number to try for a key that is not generated. It is updated to the number after the one taken.
///
/// # Output
/// Returns the next free generated key with the same base and year, or else `old` followed by `_` and a free number.
///
/// # Errors
/// Returns [`Failure`] if the new key is not a valid citation key.
fn newKey(old: &str, taken: &KeySet, next: &mut usize) -> Result<CitationKey, Failure> {
	if isGeneratedKey(old) {
		let (base, rest) = old.split_at(old.len() - 5);
		if let Ok(key) = nextAvailableKey(base, &rest[..4], taken) {
			return Ok(key);
		}
	}
	let number = (*next..).find(|n| !taken.contains(&format!("{old}_{n}"))).unwrap_or_default();
	*next = number + 1;
	CitationKey::new(format!("{old}_{number}")).map_err(|e| Diagnostic::from(e).into())
}

/// Joins the inputs in order. `prefer` settles differences under [`ConflictPolicy::Combine`] and between document extensions.
///
/// Entries with the same key and content, whose `crossref` and `xdata` targets are also identical, become one. Entries whose keys are equal ignoring case are then handled by `policy`.
///
/// # Inputs
/// - `inputs`: the bibliographies to join, in order.
/// - `policy`: what to do with different entries that share a key.
/// - `prefer`: which value to keep when inputs differ, under [`ConflictPolicy::Combine`] and for extensions, or `None` to refuse a difference.
///
/// # Output
/// Returns the joined bibliography with the removed entries, the renamed keys and the diagnostics.
///
/// # Errors
/// Returns [`Failure`] if `policy` is [`ConflictPolicy::Error`] and different entries share a key, if `policy` is [`ConflictPolicy::Combine`] and values differ with no `prefer`, or if the inputs cannot be joined.
pub fn merge(inputs: &[Bibliography], policy: ConflictPolicy, prefer: Option<Prefer>) -> Result<Merged, Failure> {
	let mut diagnostics = Vec::new();
	let (mut all, origin) = concatenate(inputs, prefer, &mut diagnostics)?;

	let mut keys: HashMap<String, Vec<usize>> = HashMap::new();
	for (i, entry) in all.entries().iter().enumerate() {
		let key = entry.key().asStr().to_lowercase();
		keys.entry(key).or_default().push(i);
	}
	let mut groups: Vec<Vec<usize>> = keys.into_values().filter(|g| g.len() > 1).collect();
	groups.sort();

	// Exact repetitions first: dropping one loses nothing.
	// Each repetition, with the entry that it repeats.
	let mut repeated: BTreeMap<usize, usize> = BTreeMap::new();
	let class = if groups.is_empty() { Vec::new() } else { classes(&all, &origin) };
	// The positions of each group, repetitions included.
	let members = groups.clone();
	for group in &mut groups {
		let entries = all.entries();
		let mut distinct: Vec<usize> = Vec::new();
		let mut firstOf: HashMap<usize, usize> = HashMap::new();
		for &i in group.iter() {
			let first = *firstOf.entry(class[i]).or_insert(i);
			if first != i {
				repeated.insert(i, first);
				let message = format!("entry {i} repeats entry {first} and is left out");
				diagnostics.push(info("merge.identical", message).inEntry(entries[i].key().asStr()));
			} else {
				distinct.push(i);
			}
		}
		*group = distinct;
	}

	let conflicting: Vec<&Vec<usize>> = groups.iter().filter(|g| g.len() > 1).collect();
	let mut renamed = Vec::new();
	let mut removed = Vec::new();
	let keep = match policy {
		ConflictPolicy::Error if !conflicting.is_empty() => {
			let list: Vec<&str> = conflicting.iter().map(|g| all.entries()[g[0]].key().asStr()).collect();
			return Err(failure("merge.conflict", format!("different entries share the keys {}: choose a conflict policy", list.join(", "))));
		}
		ConflictPolicy::Error => None,
		ConflictPolicy::KeepFirst => Some(Keep::First),
		ConflictPolicy::KeepLast => Some(Keep::Last),
		ConflictPolicy::Combine => Some(Keep::Combine(prefer)),
		ConflictPolicy::Rename => {
			let mut taken = KeySet::fromBibliography(&all);
			// By input: old lower-case key to new key.
			let mut changes: HashMap<usize, HashMap<String, String>> = HashMap::new();
			let mut cursors: HashMap<String, usize> = HashMap::new();
			for (group, members) in groups.iter().zip(&members) {
				for &i in &group[1..] {
					let old = all.entries()[i].key().to_string();
					let cursor = cursors.entry(old.to_lowercase()).or_insert(2);
					let new = newKey(&old, &taken, cursor)?;
					taken.insert(new.asStr());
					let message = format!("input {}: {old:?} is renamed {new}", origin[i] + 1);
					diagnostics.push(warning("merge.renamed", message).inEntry(new.asStr()));
					renamed.push(KeyChange { position: i, from: old, to: new.to_string() });
					all.entriesMut()[i].setKey(new);
				}
				// References within an input follow its entry of the key, unless the input has several, repetitions of other inputs' entries included.
				let mut named: BTreeMap<usize, BTreeSet<usize>> = BTreeMap::new();
				for &i in members {
					let kept = repeated.get(&i).copied().unwrap_or(i);
					named.entry(origin[i]).or_default().insert(kept);
				}
				let old = all.entries()[group[0]].key().to_string();
				for (input, kept) in named {
					match Vec::from_iter(kept)[..] {
						[kept] => {
							let new = all.entries()[kept].key().to_string();
							if new.to_lowercase() != old.to_lowercase() {
								changes.entry(input).or_default().insert(old.to_lowercase(), new);
							}
						}
						_ => {
							let message = format!(
								"input {}: references to {old:?} are ambiguous and left as they \
                                 are",
								input + 1
							);
							diagnostics.push(warning("merge.ambiguousReference", message));
						}
					}
				}
			}
			let context = all.clone();
			for (i, entry) in all.entriesMut().iter_mut().enumerate() {
				if let Some(changes) = changes.get(&origin[i]) {
					rewriteReferences(&context, entry, changes, &mut diagnostics)?;
				}
			}
			None
		}
	};

	// Drop the repetitions, and map the groups to the positions that remain.
	// A dropped entry maps to the position of the next kept entry.
	let mut position = Vec::with_capacity(origin.len());
	let mut original = Vec::new();
	for i in 0..origin.len() {
		position.push(original.len());
		if !repeated.contains_key(&i) {
			original.push(i);
		}
	}
	let mut index = 0;
	all.entriesMut().retain(|_| {
		index += 1;
		!repeated.contains_key(&(index - 1))
	});
	if let Some(keep) = keep {
		let groups: Vec<Vec<usize>> = groups.iter().filter(|g| g.len() > 1).map(|g| g.iter().map(|&i| position[i]).collect()).collect();
		let Collapsed { entries, removed: dropped, replaced } = collapse(&all, &groups, keep, &mut diagnostics)?;
		*all.entriesMut() = entries;
		removed = dropped;
		renamed.extend(replaced.into_iter().map(|c| KeyChange { position: original[c.position], ..c }));
	}
	Ok(Merged { bibliography: all, removed, renamed, diagnostics })
}
