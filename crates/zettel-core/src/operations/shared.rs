//! What the operations share: comparison text, field editing, cross-references, and the resolution of competing entries.

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};
use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

use crate::model::Expansion;
use crate::names::spellName;
use crate::tex::decodeTex;
use crate::{Bibliography, Diagnostic, Entry, Failure, FieldValue, ModelError, NameFields, Person, Piece, Severity};


// --------------------------------------------------------------------------------------------- //
//                                             types                                             //
// --------------------------------------------------------------------------------------------- //


/// Fields whose values are keys of other entries.
pub(super) const referenceFields: [&str; 2] = ["crossref", "xdata"];


// --------------------------------------------------------------------------------------------- //
//
/// Which of two conflicting values `combine` keeps.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Prefer {
	First,
	Last,
}


// --------------------------------------------------------------------------------------------- //
//
/// A key that no longer names what it did: citations of `from` should cite `to`.
///
/// # Fields
/// - `position`: position of the entry in the input of the operation.
/// - `from`: the key that the entry had.
/// - `to`: the key that citations should use instead.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct KeyChange {
	pub position: usize,
	pub from: String,
	pub to: String,
}


// --------------------------------------------------------------------------------------------- //
//                                          diagnostics                                          //
// --------------------------------------------------------------------------------------------- //


/// Makes a diagnostic of warning severity.
///
/// # Inputs
/// - `code`: stable identifier of the kind of diagnostic.
/// - `message`: text describing the diagnostic.
///
/// # Output
/// Returns a [`Diagnostic`] with [`Severity::Warning`].
pub(super) fn buildWarning(code: &'static str, message: impl Into<String>) -> Diagnostic {
	return Diagnostic::new(code, Severity::Warning, message);
}


// --------------------------------------------------------------------------------------------- //
//
/// Makes a diagnostic of information severity.
///
/// # Inputs
/// - `code`: stable identifier of the kind of diagnostic.
/// - `message`: text describing the diagnostic.
///
/// # Output
/// Returns a [`Diagnostic`] with [`Severity::Info`].
pub(super) fn buildInfo(code: &'static str, message: impl Into<String>) -> Diagnostic {
	return Diagnostic::new(code, Severity::Info, message);
}


// --------------------------------------------------------------------------------------------- //
//
/// Makes a failure carrying one diagnostic of error severity.
///
/// # Inputs
/// - `code`: stable identifier of the kind of error.
/// - `message`: text describing the error.
///
/// # Output
/// Returns a [`Failure`] holding the [`Diagnostic`] with [`Severity::Error`].
pub(super) fn buildFailure(code: &'static str, message: impl Into<String>) -> Failure {
	return Diagnostic::new(code, Severity::Error, message).into();
}


// --------------------------------------------------------------------------------------------- //
//                                        comparison text                                        //
// --------------------------------------------------------------------------------------------- //


/// Text without TeX markup braces, in NFC.
///
/// # Inputs
/// - `text`: TeX text, as written in a field.
///
/// # Output
/// Returns the text decoded by [`decodeTex`], without `{` and `}`, in Unicode NFC.
pub(super) fn decodePlain(text: &str) -> String {
	return decodeTex(text).chars().filter(|&c| c != '{' && c != '}').nfc().collect();
}


// --------------------------------------------------------------------------------------------- //
//
/// [`decodePlain`] text without diacritics and in lower case, for comparison.
///
/// # Inputs
/// - `text`: TeX text, as written in a field.
///
/// # Output
/// Returns the [`decodePlain`] text, decomposed and with combining marks removed, in lower case.
pub(super) fn fold(text: &str) -> String {
	return decodePlain(text).nfd().filter(|&c| ! is_combining_mark(c)).collect::<String>().to_lowercase();
}


// --------------------------------------------------------------------------------------------- //
//
/// The words of [`fold`], separated by single spaces.
///
/// # Inputs
/// - `text`: TeX text, as written in a field.
///
/// # Output
/// Returns the non-empty runs of alphanumeric characters of [`fold`], joined by single spaces.
pub(super) fn foldWords(text: &str) -> String {
	return fold(text).split(|c: char| ! c.is_alphanumeric()).filter(|w| ! w.is_empty()).collect::<Vec<_>>().join(" ");
}


// --------------------------------------------------------------------------------------------- //
//
/// The surname of a person with its particles, or a literal name.
///
/// # Inputs
/// - `person`: the name to read.
///
/// # Output
/// Returns the literal name as written, or the family name preceded by its prefix when there is one.
pub(super) fn getSurname(person: &Person) -> String {
	return match person {
		Person::Literal(name) => name.getStr().to_owned(),
		Person::Personal(name) => match name.getPrefix() {
			Some(prefix) if ! prefix.is_empty() => format!("{prefix} {}", name.getFamily()),
			_ => name.getFamily().to_owned(),
		},
	};
}


// --------------------------------------------------------------------------------------------- //
//
/// `prefix family, suffix, given`.
///
/// # Inputs
/// - `person`: the name to format.
///
/// # Output
/// Returns the literal name as written, or the [`getSurname`] followed by the suffix and the given names, each present part separated by `, `.
pub(super) fn formatLastFirst(person: &Person) -> String {
	return match person {
		Person::Literal(name) => name.getStr().to_owned(),
		Person::Personal(name) => [Some(getSurname(person).as_str()), name.getSuffix(), name.getGiven()].into_iter().flatten().collect::<Vec<_>>().join(", "),
	};
}


// --------------------------------------------------------------------------------------------- //
//
/// `given prefix family suffix`.
///
/// # Inputs
/// - `person`: the name to format.
///
/// # Output
/// Returns the literal name as written, or the given names, the [`getSurname`], and the suffix, each present part separated by a space.
pub(super) fn formatFirstLast(person: &Person) -> String {
	return match person {
		Person::Literal(name) => name.getStr().to_owned(),
		Person::Personal(name) => [name.getGiven(), Some(&getSurname(person)), name.getSuffix()].into_iter().flatten().collect::<Vec<_>>().join(" "),
	};
}


// --------------------------------------------------------------------------------------------- //
//                                     fields and references                                     //
// --------------------------------------------------------------------------------------------- //


/// The text of a value.
/// An expression that cannot be expanded gives its pieces, with macro names in place of their values.
///
/// Names are spelt one by one and joined with ` and `, with `others` added when the list is truncated.
///
/// # Inputs
/// - `bibliography`: bibliography that holds the macros of `value`.
/// - `value`: the field value to read.
/// - `total`: expansion state passed on to [`Bibliography::resolveWithin`].
///
/// # Output
/// Returns the text of `value`.
pub(super) fn getValueText(bibliography: &Bibliography, value: &FieldValue, total: &mut Expansion) -> String {
	return match value {
		FieldValue::Text(text) => text.clone(),
		FieldValue::Names(list) => {
			let mut names: Vec<String> = list.getNames().iter().map(spellName).collect();
			if list.isTruncated() {
				names.push("others".to_owned());
			}
			names.join(" and ")
		}
		FieldValue::Expression(expression) => bibliography.resolveWithin(value, total).unwrap_or_else(|_| {
			expression
				.pieces()
				.iter()
				.map(|p| match p {
					Piece::Text(s) | Piece::Macro(s) => s.as_str(),
				})
				.collect()
		}),
	};
}


// --------------------------------------------------------------------------------------------- //
//
/// The text of the field `name`, if the entry has it.
///
/// # Inputs
/// - `bibliography`: bibliography that holds the macros of the field.
/// - `entry`: the entry to read.
/// - `name`: name of the field.
/// - `total`: expansion state passed on to [`getValueText`].
///
/// # Output
/// Returns `Some` with the text of the field, or `None` when the entry lacks it.
pub(super) fn getFieldText(bibliography: &Bibliography, entry: &Entry, name: &str, total: &mut Expansion) -> Option<String> {
	return entry.get(name).map(|v| getValueText(bibliography, v, total));
}


// --------------------------------------------------------------------------------------------- //
//
/// [`Entry::set`] for a value taken from another entry.
///
/// # Inputs
/// - `entry`: the entry to change.
/// - `name`: name of the field to set.
/// - `value`: the value to store.
///
/// # Output
/// Returns nothing on success.
///
/// # Errors
/// Returns [`Failure`] when the entry rejects the value, converting the [`ModelError`].
pub(super) fn setField(entry: &mut Entry, name: &str, value: FieldValue) -> Result<(), Failure> {
	let nameFields = _getNameFields(name, &value);
	entry.setWith(name, value, &nameFields).map_err(|e: ModelError| Diagnostic::from(e))?;
	return Ok(());
}


/// The set of name fields under which `value` may be stored in the field `name`, whatever set the entry was read with.
///
/// # Inputs
/// - `name`: name of the field.
/// - `value`: the value to store.
///
/// # Output
/// Returns a set holding `name` when `value` is a name list, and an empty set otherwise.
fn _getNameFields(name: &str, value: &FieldValue) -> NameFields {
	let names = matches!(value, FieldValue::Names(_)).then_some(name);
	return names.into_iter().collect();
}


// --------------------------------------------------------------------------------------------- //
//
/// The keys that a `crossref` or `xdata` field of `entry` names.
///
/// # Inputs
/// - `bibliography`: bibliography that holds the macros of the field.
/// - `entry`: the entry to read.
/// - `field`: name of the reference field, such as `crossref`.
/// - `total`: expansion state passed on to [`getValueText`].
///
/// # Output
/// Returns the non-empty keys of the comma-separated list, trimmed.
/// The list is empty when the field is missing or is a name list.
pub(super) fn getReferences(bibliography: &Bibliography, entry: &Entry, field: &str, total: &mut Expansion) -> Vec<String> {
	return match entry.get(field) {
		None | Some(FieldValue::Names(_)) => Vec::new(),
		Some(value) => getValueText(bibliography, value, total).split(',').map(str::trim).filter(|k| ! k.is_empty()).map(str::to_owned).collect(),
	};
}


// --------------------------------------------------------------------------------------------- //
//
/// Rewrites the references of `entry` as `renamed` says, by lower-case key.
///
/// Each [`referenceFields`] field is read, and any key found in `renamed` is replaced.
/// A reported change is added to `diagnostics`, and the field is set again.
///
/// # Inputs
/// - `bibliography`: bibliography that holds the macros of the fields.
/// - `entry`: the entry to change.
/// - `renamed`: new key for each old key, both in lower case.
/// - `diagnostics`: receives a message for each field that changes.
///
/// # Output
/// Returns nothing on success; `entry` holds the new references.
///
/// # Errors
/// Returns [`Failure`] when a changed field cannot be set again.
pub(super) fn rewriteReferences(bibliography: &Bibliography, entry: &mut Entry, renamed: &HashMap<String, String>, diagnostics: &mut Vec<Diagnostic>) -> Result<(), Failure> {
	let mut total = Expansion::default();
	for field in referenceFields {
		let mut keys = getReferences(bibliography, entry, field, &mut total);
		let mut changed = false;
		for key in &mut keys {
			if let Some(new) = renamed.get(&key.to_lowercase())
				&& key != new
			{
				new.clone_into(key);
				changed = true;
			}
		}
		if changed {
			let value = keys.join(",");
			let message = format!("`{field}` now names {value:?}");
			diagnostics.push(buildInfo("references.rewritten", message).attachEntry(entry.getKey().getStr()).attachField(field));
			setField(entry, field, value.into())?;
		}
	}
	return Ok(());
}


// --------------------------------------------------------------------------------------------- //
//                                       competing entries                                       //
// --------------------------------------------------------------------------------------------- //


/// How one entry is made of several that compete.
#[derive(Debug, Clone, Copy)]
pub(super) enum Keep {
	First,
	Last,
	/// The union of the fields.
	/// Values that differ are an error unless one side is preferred.
	Combine(Option<Prefer>),
}


// --------------------------------------------------------------------------------------------- //
//
/// The result of [`collapse`].
///
/// # Fields
/// - `entries`: the entries that remain, in their order.
/// - `removed`: the entries that were dropped or absorbed, as they were.
/// - `replaced`: the key changes of the removed entries.
pub(super) struct Collapsed {
	pub entries: Vec<Entry>,
	pub removed: Vec<Entry>,
	pub replaced: Vec<KeyChange>,
}


// --------------------------------------------------------------------------------------------- //
//
/// Makes one entry of each group of positions in `bibliography`.
/// Groups are disjoint, ascending, and of two or more.
/// References to a key that disappears are rewritten.
///
/// The survivor of a group is its first position, or its last for [`Keep::Last`].
/// For [`Keep::Combine`] the survivor takes the union of the group, and a survivor that changes is listed as removed.
/// Each other entry of a group is removed, and a key is renamed only when no remaining entry has it.
///
/// # Inputs
/// - `bibliography`: bibliography to collapse.
///   It is not changed.
/// - `groups`: positions of the entries of each group.
/// - `keep`: which entry of each group survives, and how the groups are combined.
/// - `diagnostics`: receives a warning for each removed entry, and the messages of the rewritten references.
///
/// # Output
/// Returns the [`Collapsed`] entries, with the removed entries and the key changes.
///
/// # Errors
/// Returns [`Failure`] with a `combine.conflict` error for each group whose entries differ with no preference, or when a field cannot be combined or rewritten.
pub(super) fn collapse(bibliography: &Bibliography, groups: &[Vec<usize>], keep: Keep, diagnostics: &mut Vec<Diagnostic>) -> Result<Collapsed, Failure> {
	let entries = bibliography.getEntries();
	let mut slots: Vec<Option<Entry>> = entries.iter().cloned().map(Some).collect();
	let mut removed = Vec::new();
	let mut changes: Vec<(usize, usize)> = Vec::new();
	let mut errors = Vec::new();
	for group in groups {
		let survivor = match keep {
			Keep::First | Keep::Combine(_) => group[0],
			Keep::Last => group[group.len() - 1],
		};
		if let Keep::Combine(prefer) = keep {
			let mut out = entries[survivor].clone();
			for &i in &group[1..] {
				match _combine(&out, &entries[i], prefer, diagnostics)? {
					Ok(entry) => out = entry,
					Err(fields) => errors.push(
						Diagnostic::new(
							"combine.conflict",
							Severity::Error,
							format!(
								"entries {:?} and {:?} differ in {}: prefer `first` or `last`, \
                                 or keep one",
								out.getKey().getStr(),
								entries[i].getKey().getStr(),
								fields.join(", ")
							),
						)
						.attachEntry(out.getKey().getStr()),
					),
				}
			}
			if out != entries[survivor] {
				removed.push(entries[survivor].clone());
			}
			slots[survivor] = Some(out);
		}
		for &i in group.iter().filter(|&&i| i != survivor) {
			slots[i] = None;
			removed.push(entries[i].clone());
			changes.push((i, survivor));
			let message = format!("entry {i} ({:?}) is removed in favour of entry {survivor} ({:?})", entries[i].getKey().getStr(), entries[survivor].getKey().getStr());
			diagnostics.push(buildWarning("resolve.removed", message).attachEntry(entries[i].getKey().getStr()));
		}
	}
	if ! errors.is_empty() {
		return Err(Failure { diagnostics: errors });
	}

	let remaining: HashSet<String> = slots.iter().flatten().map(|e| e.getKey().getStr().to_lowercase()).collect();
	let mut renamed = HashMap::new();
	let mut replaced = Vec::new();
	for (from, to) in changes {
		let old = entries[from].getKey().getStr();
		let new = entries[to].getKey().getStr();
		if old == new {
			continue;
		}
		replaced.push(KeyChange { position: from, from: old.to_owned(), to: new.to_owned() });
		let folded = old.to_lowercase();
		// A key that another entry still has keeps its meaning.
		if ! remaining.contains(&folded) || folded == new.to_lowercase() {
			renamed.insert(folded, new.to_owned());
		}
	}
	let mut out: Vec<Entry> = slots.into_iter().flatten().collect();
	for entry in &mut out {
		rewriteReferences(bibliography, entry, &renamed, diagnostics)?;
	}
	return Ok(Collapsed { entries: out, removed, replaced });
}


/// The union of `first` and `second`, with the key of `first`.
///
/// Fields that only `second` has are added.
/// Where both have a value and they differ, `prefer` decides which is kept, with a warning for the one overridden.
/// Without a preference, the differing names are reported as conflicts.
/// Extensions are merged in the same way.
///
/// # Inputs
/// - `first`: the entry that is kept, with its key.
/// - `second`: the entry whose fields are added.
/// - `prefer`: which side wins a difference, or `None` to report it.
/// - `diagnostics`: receives a warning for each value overridden by `prefer`.
///
/// # Output
/// Returns `Ok(Ok(entry))` with the union, or `Ok(Err(conflicts))` with the names of the entry types, fields, or extensions that differ with no preference.
///
/// # Errors
/// Returns the outer [`Failure`] when a field cannot be set.
fn _combine(first: &Entry, second: &Entry, prefer: Option<Prefer>, diagnostics: &mut Vec<Diagnostic>) -> Result<Result<Entry, Vec<String>>, Failure> {
	let mut out = first.clone();
	let mut conflicts = Vec::new();
	let mut overridden = |what: &str, diagnostics: &mut Vec<Diagnostic>| match prefer {
		None => conflicts.push(what.to_owned()),
		Some(side) => {
			let side = match side {
				Prefer::First => "first",
				Prefer::Last => "last",
			};
			let message = format!("`{what}` differs between {:?} and {:?}: the {side} value is kept", first.getKey().getStr(), second.getKey().getStr());
			diagnostics.push(buildWarning("combine.overridden", message).attachEntry(first.getKey().getStr()));
		}
	};
	let last = prefer == Some(Prefer::Last);
	if ! first.getEntryType().getStr().eq_ignore_ascii_case(second.getEntryType().getStr()) {
		overridden("type", diagnostics);
		if last {
			out.setEntryType(second.getEntryType().clone());
		}
	}
	for (name, value) in second.getFields().iter() {
		match first.get(name) {
			None => setField(&mut out, name, value.clone())?,
			Some(old) if old == value => {}
			Some(_) => {
				overridden(name, diagnostics);
				if last {
					setField(&mut out, name, value.clone())?;
				}
			}
		}
	}
	for (name, value) in second.getExtensions() {
		match first.getExtensions().get(name) {
			Some(old) if old == value => {}
			old => {
				if old.is_some() {
					overridden(&format!("extensions.{name}"), diagnostics);
				}
				if old.is_none() || last {
					out.getExtensionsMut().insert(name.clone(), value.clone());
				}
			}
		}
	}
	return Ok(if conflicts.is_empty() { Ok(out) } else { Err(conflicts) });
}


// --------------------------------------------------------------------------------------------- //
