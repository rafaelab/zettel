//! The bibliography: ordered entries and document-level data.

use std::collections::{HashMap, HashSet};

use thiserror::Error;

use super::value::checkMacroName;
use super::{Entry, Extensions, FieldValue, Piece};
use crate::{Diagnostic, ModelError, Severity};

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

/// What the expansions of one conversion have used so far.
///
/// `bytes` counts the output produced so far, and `steps` counts the pieces processed so far.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Expansion {
	bytes: usize,
	steps: usize,
}

/// The month macros predefined by the standard styles, with their expansions there.
const monthNames: [(&str, &str); 12] = [("jan", "January"), ("feb", "February"), ("mar", "March"), ("apr", "April"), ("may", "May"), ("jun", "June"), ("jul", "July"), ("aug", "August"), ("sep", "September"), ("oct", "October"), ("nov", "November"), ("dec", "December")];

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
		Ok(Self { name, value })
	}

	/// The macro name, as written.
	///
	/// # Output
	/// Returns the name.
	pub fn name(&self) -> &str {
		&self.name
	}

	/// The value of the definition.
	///
	/// # Output
	/// Returns the value.
	pub fn value(&self) -> &FieldValue {
		&self.value
	}
}

/// Failure to find exactly one entry with a key.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum LookupError {
	#[error("no entry has the key {0:?}")]
	NotFound(String),
	#[error("the key {key:?} is ambiguous: entries at positions {positions:?}")]
	Ambiguous { key: String, positions: Vec<usize> },
}

/// An ordered sequence of entries, in which keys may repeat.
///
/// # Fields
/// - `entries`: the entries, in order. Keys may repeat.
/// - `strings`: the `@string` definitions, in order.
/// - `preambles`: the `@preamble` values, in order.
/// - `comments`: the bodies of the `@comment` blocks.
/// - `extensions`: namespaced data for the whole document, which BibTeX cannot express.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Bibliography {
	entries: Vec<Entry>,
	strings: Vec<StringDefinition>,
	preambles: Vec<FieldValue>,
	comments: Vec<String>,
	extensions: Extensions,
}

impl Bibliography {
	/// An empty bibliography.
	///
	/// # Output
	/// Returns the bibliography.
	pub fn new() -> Self {
		Self::default()
	}

	/// The entries, in order.
	///
	/// # Output
	/// Returns the entries as a slice.
	pub fn entries(&self) -> &[Entry] {
		&self.entries
	}

	/// Returns the entries for changing.
	///
	/// Entries may be added, removed, and reordered freely.
	///
	/// # Output
	/// Returns the entries, for changing.
	pub fn entriesMut(&mut self) -> &mut Vec<Entry> {
		&mut self.entries
	}

	/// Appends an entry. Its key is kept even when it repeats another key.
	///
	/// # Inputs
	/// - `entry`: the entry to append.
	pub fn push(&mut self, entry: Entry) {
		self.entries.push(entry);
	}

	/// Positions of the entries whose key is exactly `key`.
	///
	/// # Inputs
	/// - `key`: the key to find.
	///
	/// # Output
	/// Returns the positions, in order, which is empty when no entry has the key.
	pub fn positions(&self, key: &str) -> Vec<usize> {
		self.entries.iter().enumerate().filter(|(_, e)| e.key().asStr() == key).map(|(i, _)| i).collect()
	}

	/// Returns the only entry with this key. An ambiguous key is an error.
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
		match self.positions(key)[..] {
			[] => Err(LookupError::NotFound(key.to_owned())),
			[i] => Ok(&self.entries[i]),
			ref positions => Err(LookupError::Ambiguous { key: key.to_owned(), positions: positions.to_vec() }),
		}
	}

	/// The `@string` definitions, in order.
	///
	/// # Output
	/// Returns the definitions as a slice.
	pub fn strings(&self) -> &[StringDefinition] {
		&self.strings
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
		Ok(())
	}

	/// The `@preamble` values, in order.
	///
	/// # Output
	/// Returns the values as a slice.
	pub fn preambles(&self) -> &[FieldValue] {
		&self.preambles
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
		Ok(())
	}

	/// Bodies of the `@comment` blocks.
	///
	/// # Output
	/// Returns the bodies as a slice.
	pub fn comments(&self) -> &[String] {
		&self.comments
	}

	/// Bodies of the `@comment` blocks, for changing.
	///
	/// # Output
	/// Returns the bodies, for changing.
	pub fn commentsMut(&mut self) -> &mut Vec<String> {
		&mut self.comments
	}

	/// The namespaced data of the whole document.
	///
	/// # Output
	/// Returns the extensions.
	pub fn extensions(&self) -> &Extensions {
		&self.extensions
	}

	/// The namespaced data of the whole document, for changing.
	///
	/// # Output
	/// Returns the extensions, for changing.
	pub fn extensionsMut(&mut self) -> &mut Extensions {
		&mut self.extensions
	}

	/// The expanded text of a value.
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
		self.resolveWithin(value, &mut Expansion::default())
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
					let found = self.strings[..visible].iter().position(|d| d.name.eq_ignore_ascii_case(name));
					match found.map(|i| (i, &self.strings[i].value)) {
						Some((i, FieldValue::Expression(e))) => {
							work.extend(e.pieces().iter().rev().map(|p| (p, i)));
							""
						}
						Some((_, value)) => value.asText().ok_or(ModelError::NotText)?,
						None => monthNames.iter().find(|(m, _)| m.eq_ignore_ascii_case(name)).map(|&(_, full)| full).ok_or_else(|| ModelError::UndefinedMacro(name.clone()))?,
					}
				}
			};

			if steps + work.len() > maxExpansionSteps || out.len() + text.len() > maxExpansionBytes || total.steps + steps + work.len() > maxTotalSteps || total.bytes + out.len() + text.len() > maxTotalBytes {
				return Err(ModelError::ExpansionLimit);
			}
			out.push_str(text);
		}

		total.bytes += out.len();
		total.steps += steps;
		Ok(out)
	}

	/// Reports repeated keys and keys that differ only in case.
	///
	/// A key that repeats an earlier key is reported as `model.duplicateKey`. A key that differs only in case from the key first seen with the same lower-case form is reported as `model.keyCaseCollision`.
	///
	/// # Output
	/// Returns one warning for each entry so reported, in entry order.
	pub fn collisions(&self) -> Vec<Diagnostic> {
		let mut found = Vec::new();
		let mut keys = HashSet::new();
		let mut folded = HashMap::new();
		for entry in &self.entries {
			let key = entry.key().asStr();
			// Unicode lowercasing also flags pairs that classic BibTeX, being 8-bit, might tell apart.
			let first = *folded.entry(key.to_lowercase()).or_insert(key);
			let report = if !keys.insert(key) {
				Some(("model.duplicateKey", format!("the key {key:?} is repeated")))
			} else if first != key {
				Some(("model.keyCaseCollision", format!("the keys {first:?} and {key:?} differ only in case")))
			} else {
				None
			};
			if let Some((code, message)) = report {
				found.push(Diagnostic::new(code, Severity::Warning, message).inEntry(key));
			}
		}
		found
	}
}

#[cfg(test)]
mod tests {
	use super::super::{CitationKey, EntryType, NameList};
	use super::*;

	/// A bibliography of `misc` entries with the given keys.
	///
	/// # Inputs
	/// - `keys`: the keys of the entries, in order.
	///
	/// # Output
	/// Returns the bibliography.
	fn withKeys(keys: &[&str]) -> Bibliography {
		let mut bibliography = Bibliography::new();
		for key in keys {
			bibliography.push(Entry::new(CitationKey::new(*key).unwrap(), EntryType::new("misc").unwrap()));
		}
		bibliography
	}

	/// A value that concatenates the named macros.
	///
	/// # Inputs
	/// - `names`: the macro names, in order.
	///
	/// # Output
	/// Returns the field value, which is an expression.
	fn macros(names: &[&str]) -> FieldValue {
		let pieces = names.iter().map(|&n| Piece::Macro(n.into())).collect();
		FieldValue::fromPieces(pieces).unwrap()
	}

	#[test]
	fn duplicateKeysAreKeptAndNeverPicked() {
		let bibliography = withKeys(&["a", "b", "a", "B"]);
		assert_eq!(bibliography.entries().len(), 4);
		assert_eq!(bibliography.get("a"), Err(LookupError::Ambiguous { key: "a".into(), positions: vec![0, 2] }));
		assert_eq!(bibliography.get("b").unwrap().key().asStr(), "b");
		assert!(bibliography.get("c").is_err());
		let codes: Vec<_> = bibliography.collisions().iter().map(|d| d.code()).collect();
		assert_eq!(codes, ["model.duplicateKey", "model.keyCaseCollision"]);
	}

	/// Defines a macro, panicking if the definition is rejected.
	///
	/// # Inputs
	/// - `bibliography`: the bibliography to add the definition to.
	/// - `name`: the macro name.
	/// - `value`: the text or expression of the definition.
	fn define(bibliography: &mut Bibliography, name: &str, value: impl Into<FieldValue>) {
		let definition = StringDefinition::new(name, value).unwrap();
		bibliography.pushString(definition).unwrap();
	}

	#[test]
	fn macrosResolveInDefinitionOrder() {
		let mut bibliography = Bibliography::new();
		define(&mut bibliography, "jn", "Example Journal");
		define(&mut bibliography, "full", macros(&["jn", "Jan"]));
		assert_eq!(bibliography.resolve(&macros(&["Full"])), Ok("Example JournalJanuary".into()));
	}

	#[test]
	fn aMacroIsDefinedOnce() {
		let mut bibliography = Bibliography::new();
		define(&mut bibliography, "j", "First");
		let second = StringDefinition::new("J", "Second").unwrap();
		assert_eq!(bibliography.pushString(second), Err(ModelError::RedefinedMacro("J".into())));
		assert_eq!(bibliography.resolve(&macros(&["j"])), Ok("First".into()));
		assert!(StringDefinition::new("a#b", "x").is_err());
	}

	#[test]
	fn undefinedAndSelfReferringMacrosFail() {
		let mut bibliography = Bibliography::new();
		define(&mut bibliography, "x", macros(&["x"]));
		assert_eq!(bibliography.resolve(&macros(&["x"])), Err(ModelError::UndefinedMacro("x".into())));
	}

	#[test]
	fn exponentialExpansionIsBounded() {
		// Empty text grows the work, not the output; "y" grows both.
		for seed in ["", "y"] {
			let mut bibliography = Bibliography::new();
			define(&mut bibliography, "m0", seed);
			for i in 1..40 {
				let previous = format!("m{}", i - 1);
				let value = macros(&[&previous, &previous]);
				define(&mut bibliography, &format!("m{i}"), value);
			}
			assert_eq!(bibliography.resolve(&macros(&["m39"])), Err(ModelError::ExpansionLimit));
		}
	}

	#[test]
	fn documentValuesAreText() {
		let names = FieldValue::Names(NameList::default());
		assert!(StringDefinition::new("a", names.clone()).is_err());
		assert!(Bibliography::new().pushPreamble(names).is_err());
		assert!(StringDefinition::new("", "x").is_err());
	}
}
