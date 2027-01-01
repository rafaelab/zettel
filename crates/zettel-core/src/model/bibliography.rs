//! The bibliography: ordered entries and document-level data.

use std::collections::{HashMap, HashSet};

use thiserror::Error;

use super::value::checkMacroName;
use super::{Entry, Extensions, FieldValue, Piece};
use crate::{Diagnostic, ModelError, Severity};


// --------------------------------------------------------------------------------------------- //
//                                        macro expansion                                        //
// --------------------------------------------------------------------------------------------- //


/// The most bytes that one value may expand to.
///
/// Bounds on macro expansion, so that nested definitions cannot exhaust memory or time.
const maxExpansionBytes: usize = 1 << 24;
/// The most steps that one value's expansion may take, counting each piece.
const maxExpansionSteps: usize = 1 << 20;
/// Bounds on all the expansions of one conversion together: the most bytes they may produce.
const maxTotalBytes: usize = 1 << 26;
/// The most steps that all the expansions of one conversion may take together.
const maxTotalSteps: usize = 1 << 24;


// --------------------------------------------------------------------------------------------- //
//
/// What the expansions of one conversion have used so far.
///
/// `bytes` counts the output produced so far, and `steps` counts the pieces processed so far.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Expansion {
	bytes: usize,
	steps: usize,
}


// --------------------------------------------------------------------------------------------- //
//
/// The month macros predefined by the standard styles, with their expansions there.
const monthNames: [(&str, &str); 12] = [("jan", "January"), ("feb", "February"), ("mar", "March"), ("apr", "April"), ("may", "May"), ("jun", "June"), ("jul", "July"), ("aug", "August"), ("sep", "September"), ("oct", "October"), ("nov", "November"), ("dec", "December")];


// --------------------------------------------------------------------------------------------- //
//                                     definitions and errors                                    //
// --------------------------------------------------------------------------------------------- //


/// An `@string` definition.
///
/// `name` is the macro name, as written, and `value` is its text or expression.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StringDefinition {
	name: String,
	value: FieldValue,
}

impl StringDefinition {
	/// Creates an `@string` definition, checking its name and value.
	///
	/// The name must be one that BibTeX can write, and the value must be text or an expression.
	///
	/// # Inputs
	/// - `name`: the macro name.
	/// - `value`: the text or expression of the definition.
	///
	/// # Output
	/// Returns the definition.
	///
	/// # Errors
	/// Returns the error of `checkMacroName` when `name` is not a valid macro name, and [`ModelError::NotText`] when `value` is names.
	pub fn new(name: impl Into<String>, value: impl Into<FieldValue>) -> Result<Self, ModelError> {
		let (name, value) = (name.into(), value.into());
		checkMacroName(&name)?;
		if matches!(value, FieldValue::Names(_)) {
			return Err(ModelError::NotText);
		}
		return Ok(Self { name, value });
	}

	/// Returns the macro name, as written.
	///
	/// # Output
	/// Returns the name.
	pub fn getName(&self) -> &str {
		return &self.name;
	}

	/// Returns the value of the definition.
	///
	/// # Output
	/// Returns the value.
	pub fn getValue(&self) -> &FieldValue {
		return &self.value;
	}
}


// --------------------------------------------------------------------------------------------- //
//
/// Failure to find exactly one entry with a key.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum LookupError {
	/// No entry has the key, which is held here.
	#[error("no entry has the key {0:?}")]
	NotFound(String),
	/// Several entries share `key`, at the listed `positions`.
	#[error("the key {key:?} is ambiguous: entries at positions {positions:?}")]
	Ambiguous { key: String, positions: Vec<usize> },
}


// --------------------------------------------------------------------------------------------- //
//                                          bibliography                                         //
// --------------------------------------------------------------------------------------------- //


/// An ordered sequence of entries, in which keys may repeat.
///
/// # Fields
/// - `entries`: the entries, in order.
///   Keys may repeat.
/// - `strings`: the `@string` definitions, in order.
/// - `preambles`: the `@preamble` values, in order.
/// - `comments`: the bodies of the `@comment` blocks.
/// - `extensions`: namespaced data for the whole document, which BibTeX cannot express.
/// - `utf8Source`: whether the BibTeX that was read typed some letters in UTF-8.
///   It only chooses how BibTeX output spells accents, so two bibliographies that differ in it are equal.
#[derive(Debug, Clone, Default)]
pub struct Bibliography {
	entries: Vec<Entry>,
	strings: Vec<StringDefinition>,
	preambles: Vec<FieldValue>,
	comments: Vec<String>,
	extensions: Extensions,
	utf8Source: bool,
}


impl PartialEq for Bibliography {
	fn eq(&self, other: &Self) -> bool {
		return self.entries == other.entries && self.strings == other.strings && self.preambles == other.preambles && self.comments == other.comments && self.extensions == other.extensions;
	}
}


impl Eq for Bibliography {}


impl Bibliography {
	/// Creates an empty bibliography.
	///
	/// # Output
	/// Returns the bibliography.
	pub fn new() -> Self {
		return Self::default();
	}

	/// Whether the BibTeX that was read typed some letters in UTF-8, as `é`.
	///
	/// BibTeX output then keeps them in UTF-8, unless [`crate::RenderOptions::texAccents`] says otherwise.
	///
	/// # Output
	/// Returns `false` for a bibliography read from JSON or YAML, or built by hand.
	pub fn isUtf8Source(&self) -> bool {
		return self.utf8Source;
	}

	/// Records how the source spelled its letters.
	///
	/// # Inputs
	/// - `utf8Source`: whether some letters were typed in UTF-8.
	pub(crate) fn setUtf8Source(&mut self, utf8Source: bool) {
		self.utf8Source = utf8Source;
	}

	/// Returns the entries, in order.
	///
	/// # Output
	/// Returns the entries as a slice.
	pub fn getEntries(&self) -> &[Entry] {
		return &self.entries;
	}

	/// Returns the entries for changing.
	///
	/// Entries may be added, removed, and reordered freely.
	///
	/// # Output
	/// Returns the entries, for changing.
	pub fn getEntriesMut(&mut self) -> &mut Vec<Entry> {
		return &mut self.entries;
	}

	/// Appends an entry.
	///
	/// Its key is kept even when it repeats another key.
	///
	/// # Inputs
	/// - `entry`: the entry to append.
	pub fn push(&mut self, entry: Entry) {
		self.entries.push(entry);
	}

	/// Returns the positions of the entries whose key is exactly `key`.
	///
	/// # Inputs
	/// - `key`: the key to find.
	///
	/// # Output
	/// Returns the positions, in order, which is empty when no entry has the key.
	pub fn getPositions(&self, key: &str) -> Vec<usize> {
		let matching = self.entries.iter().enumerate().filter(|(_, e)| e.getKey().getStr() == key);
		return matching.map(|(i, _)| i).collect();
	}

	/// Returns the only entry with this key.
	///
	/// An ambiguous key is an error.
	///
	/// # Inputs
	/// - `key`: the key to find.
	///
	/// # Output
	/// Returns the entry with the key.
	///
	/// # Errors
	/// Returns [`LookupError::NotFound`] when no entry has `key`, and [`LookupError::Ambiguous`] when several do.
	pub fn get(&self, key: &str) -> Result<&Entry, LookupError> {
		return match self.getPositions(key)[..] {
			[] => Err(LookupError::NotFound(key.to_owned())),
			[i] => Ok(&self.entries[i]),
			ref positions => Err(LookupError::Ambiguous { key: key.to_owned(), positions: positions.to_vec() }),
		};
	}

	/// Returns the `@string` definitions, in order.
	///
	/// # Output
	/// Returns the definitions as a slice.
	pub fn getStrings(&self) -> &[StringDefinition] {
		return &self.strings;
	}

	/// Appends an `@string` definition.
	/// A second definition of a name, ignoring ASCII case, is an error: a definition holds for the whole document, so it would change what the earlier references mean.
	///
	/// # Inputs
	/// - `definition`: the definition to append.
	///
	/// # Errors
	/// Returns [`ModelError::RedefinedMacro`] when a definition of the same name already exists.
	pub fn pushString(&mut self, definition: StringDefinition) -> Result<(), ModelError> {
		let repeated = |d: &StringDefinition| d.name.eq_ignore_ascii_case(&definition.name);
		if self.strings.iter().any(repeated) {
			return Err(ModelError::RedefinedMacro(definition.name));
		}
		self.strings.push(definition);
		return Ok(());
	}

	/// Returns the `@preamble` values, in order.
	///
	/// # Output
	/// Returns the values as a slice.
	pub fn getPreambles(&self) -> &[FieldValue] {
		return &self.preambles;
	}

	/// Appends an `@preamble`, which must be text or an expression.
	///
	/// # Inputs
	/// - `value`: the text or expression of the preamble.
	///
	/// # Errors
	/// Returns [`ModelError::NotText`] when `value` is names.
	pub fn pushPreamble(&mut self, value: impl Into<FieldValue>) -> Result<(), ModelError> {
		let value = value.into();
		if matches!(value, FieldValue::Names(_)) {
			return Err(ModelError::NotText);
		}
		self.preambles.push(value);
		return Ok(());
	}

	/// Returns the bodies of the `@comment` blocks.
	///
	/// # Output
	/// Returns the bodies as a slice.
	pub fn getComments(&self) -> &[String] {
		return &self.comments;
	}

	/// Returns the bodies of the `@comment` blocks, for changing.
	///
	/// # Output
	/// Returns the bodies, for changing.
	pub fn getCommentsMut(&mut self) -> &mut Vec<String> {
		return &mut self.comments;
	}

	/// Returns the namespaced data of the whole document.
	///
	/// # Output
	/// Returns the extensions.
	pub fn getExtensions(&self) -> &Extensions {
		return &self.extensions;
	}

	/// Returns the namespaced data of the whole document, for changing.
	///
	/// # Output
	/// Returns the extensions, for changing.
	pub fn getExtensionsMut(&mut self) -> &mut Extensions {
		return &mut self.extensions;
	}

	/// Computes the expanded text of a value.
	///
	/// Macro names are matched ignoring ASCII case.
	/// A definition sees only those before it, so that expansion always terminates.
	/// The month macros are predefined, and a defined macro takes precedence over them.
	///
	/// # Inputs
	/// - `value`: the value to expand.
	///
	/// # Output
	/// Returns the expanded text.
	///
	/// # Errors
	/// Returns [`ModelError::NotText`] for names, [`ModelError::UndefinedMacro`] for a macro that is not defined, and [`ModelError::ExpansionLimit`] when a bound is exceeded.
	pub fn resolve(&self, value: &FieldValue) -> Result<String, ModelError> {
		return self.resolveWithin(value, &mut Expansion::default());
	}

	/// Expands a value like [`Bibliography::resolve`], counting against the bounds that `total` shares between the values of one conversion.
	///
	/// `total` is updated only when the expansion succeeds.
	///
	/// # Inputs
	/// - `value`: the value to expand.
	/// - `total`: what the expansions of the conversion have used so far.
	///
	/// # Output
	/// Returns the expanded text.
	///
	/// # Errors
	/// Returns the errors of [`Bibliography::resolve`].
	pub(crate) fn resolveWithin(&self, value: &FieldValue, total: &mut Expansion) -> Result<String, ModelError> {
		let mut out = String::new();
		// Work list of (value, number of definitions visible to it), last item first.
		let mut work = Vec::new();
		match value {
			FieldValue::Text(s) => return Ok(s.clone()),
			FieldValue::Names(_) => return Err(ModelError::NotText),
			FieldValue::Expression(e) => {
				work.extend(e.pieces().iter().rev().map(|p| (p, self.strings.len())));
			}
		}
		let mut steps = 0;
		while let Some((piece, visible)) = work.pop() {
			steps += 1;
			let text = match piece {
				Piece::Text(s) => s.as_str(),
				Piece::Macro(name) => {
					let found = self.strings[.. visible].iter().position(|d| d.name.eq_ignore_ascii_case(name));
					match found.map(|i| (i, &self.strings[i].value)) {
						Some((i, FieldValue::Expression(e))) => {
							work.extend(e.pieces().iter().rev().map(|p| (p, i)));
							""
						}
						Some((_, value)) => value.getTextValue().ok_or(ModelError::NotText)?,
						None => monthNames.iter().find(|(m, _)| m.eq_ignore_ascii_case(name)).map(|&(_, full)| full).ok_or_else(|| ModelError::UndefinedMacro(name.clone()))?,
					}
				}
			};

			let stepsNeeded = steps + work.len();
			let bytesNeeded = out.len() + text.len();
			let exceedsValueBounds = stepsNeeded > maxExpansionSteps || bytesNeeded > maxExpansionBytes;
			let exceedsTotalBounds = total.steps + stepsNeeded > maxTotalSteps || total.bytes + bytesNeeded > maxTotalBytes;
			if exceedsValueBounds || exceedsTotalBounds {
				return Err(ModelError::ExpansionLimit);
			}
			out.push_str(text);
		}

		total.bytes += out.len();
		total.steps += steps;
		return Ok(out);
	}

	/// Reports repeated keys and keys that differ only in case.
	///
	/// A key that repeats an earlier key is reported as `model.duplicateKey`.
	/// A key that differs only in case from the key first seen with the same lower-case form is reported as `model.keyCaseCollision`.
	///
	/// # Output
	/// Returns one warning for each entry so reported, in entry order.
	pub fn findCollisions(&self) -> Vec<Diagnostic> {
		let mut found = Vec::new();
		let mut keys = HashSet::new();
		let mut folded = HashMap::new();
		for entry in &self.entries {
			let key = entry.getKey().getStr();
			// Unicode lowercasing also flags pairs that classic BibTeX, being 8-bit, might tell apart.
			let first = *folded.entry(key.to_lowercase()).or_insert(key);
			let report = if ! keys.insert(key) {
				Some(("model.duplicateKey", format!("the key {key:?} is repeated")))
			} else if first != key {
				Some(("model.keyCaseCollision", format!("the keys {first:?} and {key:?} differ only in case")))
			} else {
				None
			};
			if let Some((code, message)) = report {
				found.push(Diagnostic::new(code, Severity::Warning, message).attachEntry(key));
			}
		}
		return found;
	}
}


// --------------------------------------------------------------------------------------------- //
//                                             tests                                             //
// --------------------------------------------------------------------------------------------- //


#[cfg(test)]
mod tests {
	use super::super::{CitationKey, EntryType, NameList};
	use super::*;

	/// Creates a bibliography of `misc` entries with the given keys.
	///
	/// # Inputs
	/// - `keys`: the keys of the entries, in order.
	///
	/// # Output
	/// Returns the bibliography.
	fn makeBibliography(keys: &[&str]) -> Bibliography {
		let mut bibliography = Bibliography::new();
		for key in keys {
			bibliography.push(Entry::new(CitationKey::new(*key).unwrap(), EntryType::new("misc").unwrap()));
		}
		return bibliography;
	}

	/// Creates a value that concatenates the named macros.
	///
	/// # Inputs
	/// - `names`: the macro names, in order.
	///
	/// # Output
	/// Returns the field value, which is an expression.
	fn makeExpression(names: &[&str]) -> FieldValue {
		let pieces = names.iter().map(|&n| Piece::Macro(n.into())).collect();
		return FieldValue::fromPieces(pieces).unwrap();
	}

	#[test]
	fn duplicateKeysAreKeptAndNeverPicked() {
		let bibliography = makeBibliography(&["a", "b", "a", "B"]);
		assert_eq!(bibliography.getEntries().len(), 4);
		assert_eq!(bibliography.get("a"), Err(LookupError::Ambiguous { key: "a".into(), positions: vec![0, 2] }));
		assert_eq!(bibliography.get("b").unwrap().getKey().getStr(), "b");
		assert_eq!(bibliography.get("c"), Err(LookupError::NotFound("c".into())));
		let codes: Vec<_> = bibliography.findCollisions().iter().map(|d| d.getCode()).collect();
		assert_eq!(codes, ["model.duplicateKey", "model.keyCaseCollision"]);
	}

	/// Defines a macro, panicking if the definition is rejected.
	///
	/// # Inputs
	/// - `bibliography`: the bibliography to add the definition to.
	/// - `name`: the macro name.
	/// - `value`: the text or expression of the definition.
	fn makeDefinition(bibliography: &mut Bibliography, name: &str, value: impl Into<FieldValue>) {
		let definition = StringDefinition::new(name, value).unwrap();
		bibliography.pushString(definition).unwrap();
	}

	#[test]
	fn macrosResolveInDefinitionOrder() {
		let mut bibliography = Bibliography::new();
		makeDefinition(&mut bibliography, "jn", "Example Journal");
		makeDefinition(&mut bibliography, "full", makeExpression(&["jn", "Jan"]));
		assert_eq!(bibliography.resolve(&makeExpression(&["Full"])), Ok("Example JournalJanuary".into()));
	}

	#[test]
	fn aMacroIsDefinedOnce() {
		let mut bibliography = Bibliography::new();
		makeDefinition(&mut bibliography, "j", "First");
		let second = StringDefinition::new("J", "Second").unwrap();
		assert_eq!(bibliography.pushString(second), Err(ModelError::RedefinedMacro("J".into())));
		assert_eq!(bibliography.resolve(&makeExpression(&["j"])), Ok("First".into()));
		assert_eq!(StringDefinition::new("a#b", "x"), Err(ModelError::InvalidMacroName("a#b".into())));
	}

	#[test]
	fn undefinedAndSelfReferringMacrosFail() {
		let mut bibliography = Bibliography::new();
		makeDefinition(&mut bibliography, "x", makeExpression(&["x"]));
		assert_eq!(bibliography.resolve(&makeExpression(&["x"])), Err(ModelError::UndefinedMacro("x".into())));
	}

	#[test]
	fn exponentialExpansionIsBounded() {
		// Empty text grows the work, not the output; "y" grows both.
		for seed in ["", "y"] {
			let mut bibliography = Bibliography::new();
			makeDefinition(&mut bibliography, "m0", seed);
			for i in 1 .. 40 {
				let previous = format!("m{}", i - 1);
				let value = makeExpression(&[&previous, &previous]);
				makeDefinition(&mut bibliography, &format!("m{i}"), value);
			}
			assert_eq!(bibliography.resolve(&makeExpression(&["m39"])), Err(ModelError::ExpansionLimit));
		}
	}

	#[test]
	fn documentValuesAreText() {
		let names = FieldValue::Names(NameList::default());
		assert_eq!(StringDefinition::new("a", names.clone()), Err(ModelError::NotText));
		assert_eq!(Bibliography::new().pushPreamble(names), Err(ModelError::NotText));
		assert_eq!(StringDefinition::new("", "x"), Err(ModelError::EmptyMacroName));
	}
}


// --------------------------------------------------------------------------------------------- //
