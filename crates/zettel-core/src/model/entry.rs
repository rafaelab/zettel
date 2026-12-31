//! Entries, citation keys, entry types, and fields.

use std::collections::BTreeSet;
use std::fmt;

use super::{Extensions, FieldValue};
use crate::ModelError;

/// A citation key: non-empty, without white space, comma, or brace. Compared exactly.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct CitationKey(String);

impl CitationKey {
	/// Creates a citation key.
	///
	/// # Inputs
	/// - `key`: the key text.
	///
	/// # Output
	/// Returns the key.
	///
	/// # Errors
	/// Returns [`ModelError::InvalidKey`] when `key` is empty or contains white space, a comma, a brace, or U+FEFF.
	pub fn new(key: impl Into<String>) -> Result<Self, ModelError> {
		let key = key.into();
		// U+FEFF counts as white space in the regular expressions of JSON Schema.
		let forbidden = |c: char| c.is_whitespace() || matches!(c, ',' | '{' | '}' | '\u{feff}');
		if key.is_empty() || key.contains(forbidden) { Err(ModelError::InvalidKey(key)) } else { Ok(Self(key)) }
	}

	/// The key as text.
	///
	/// # Output
	/// Returns the key text.
	pub fn asStr(&self) -> &str {
		&self.0
	}
}

impl fmt::Display for CitationKey {
	fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
		f.write_str(&self.0)
	}
}

/// Whether `c` cannot occur in an entry type, field name, or macro name: white space, control characters, and what BibTeX excludes from identifiers.
///
/// # Inputs
/// - `c`: the character to check.
///
/// # Output
/// Returns `true` for such a character.
fn endsName(c: char) -> bool {
	c.is_whitespace() || c.is_control() || c == '\u{feff}' || "\"#%'(),={}".contains(c)
}

/// Whether BibTeX reads `name` back as one identifier, which cannot begin with a digit.
///
/// # Inputs
/// - `name`: the name to check.
///
/// # Output
/// Returns `true` when `name` is not empty, does not begin with a digit, and holds no character that [`endsName`] matches.
pub(crate) fn isBibtexName(name: &str) -> bool {
	!name.is_empty() && !name.starts_with(|c: char| c.is_ascii_digit()) && !name.contains(endsName)
}

/// The nearest name that [`isBibtexName`] accepts, or `fallback` for a blank one.
///
/// The name is trimmed, each character that [`endsName`] matches becomes `_`, and a leading digit gets a `_` in front.
///
/// # Inputs
/// - `name`: the name to repair.
/// - `fallback`: the name to use when `name` is blank.
///
/// # Output
/// Returns the repaired name.
pub(crate) fn repairBibtexName(name: &str, fallback: &str) -> String {
	let mut repaired = name.trim().replace(endsName, "_");
	if repaired.is_empty() {
		return fallback.to_owned();
	}
	if repaired.starts_with(|c: char| c.is_ascii_digit()) {
		repaired.insert(0, '_');
	}
	repaired
}

/// Whether `name` opens a BibTeX block that is not an entry.
///
/// # Inputs
/// - `name`: the name to check.
///
/// # Output
/// Returns `true` for `comment`, `string`, or `preamble`, ignoring ASCII case.
pub(crate) fn isReservedType(name: &str) -> bool {
	["comment", "string", "preamble"].iter().any(|reserved| name.eq_ignore_ascii_case(reserved))
}

/// The entry types of the standard BibTeX styles.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum KnownType {
	Article,
	Book,
	Booklet,
	Conference,
	Inbook,
	Incollection,
	Inproceedings,
	Manual,
	Mastersthesis,
	Misc,
	Phdthesis,
	Proceedings,
	Techreport,
	Unpublished,
}

impl KnownType {
	/// Each standard type with the name it is written as, in alphabetical order.
	const allVariants: [(&'static str, Self); 14] = [("article", Self::Article), ("book", Self::Book), ("booklet", Self::Booklet), ("conference", Self::Conference), ("inbook", Self::Inbook), ("incollection", Self::Incollection), ("inproceedings", Self::Inproceedings), ("manual", Self::Manual), ("mastersthesis", Self::Mastersthesis), ("misc", Self::Misc), ("phdthesis", Self::Phdthesis), ("proceedings", Self::Proceedings), ("techreport", Self::Techreport), ("unpublished", Self::Unpublished)];
}

/// An entry type, stored as spelt.
/// Any name that BibTeX can write is accepted, except `comment`, `string`, and `preamble`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct EntryType(String);

impl EntryType {
	/// Creates an entry type, stored as spelt.
	///
	/// # Inputs
	/// - `name`: the type name.
	///
	/// # Output
	/// Returns the entry type.
	///
	/// # Errors
	/// Returns [`ModelError::EmptyEntryType`] when `name` is empty, and [`ModelError::InvalidEntryType`] when BibTeX cannot write it or it is reserved (see `isReservedType`).
	pub fn new(name: impl Into<String>) -> Result<Self, ModelError> {
		let name = name.into();
		if name.is_empty() {
			Err(ModelError::EmptyEntryType)
		} else if !isBibtexName(&name) || isReservedType(&name) {
			Err(ModelError::InvalidEntryType(name))
		} else {
			Ok(Self(name))
		}
	}

	/// The type as spelt.
	///
	/// # Output
	/// Returns the type name.
	pub fn asStr(&self) -> &str {
		&self.0
	}

	/// Returns the standard type this names, ignoring ASCII case.
	///
	/// # Output
	/// Returns `Some` with the standard type, or `None` for a custom type.
	pub fn known(&self) -> Option<KnownType> {
		KnownType::allVariants.iter().find(|(name, _)| name.eq_ignore_ascii_case(&self.0)).map(|&(_, known)| known)
	}
}

/// The set of fields that hold person names, compared ignoring ASCII case.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NameFields(BTreeSet<String>);

impl Default for NameFields {
	fn default() -> Self {
		["author", "editor", "translator", "collaboration", "externalauthor", "collaborationauthor"].into_iter().collect()
	}
}

impl<S: AsRef<str>> FromIterator<S> for NameFields {
	fn from_iter<I: IntoIterator<Item = S>>(names: I) -> Self {
		Self(names.into_iter().map(|n| n.as_ref().to_ascii_lowercase()).collect())
	}
}

impl NameFields {
	/// Adds a field to the set, stored in lower case.
	///
	/// # Inputs
	/// - `name`: the field name.
	pub fn insert(&mut self, name: &str) {
		self.0.insert(name.to_ascii_lowercase());
	}

	/// Whether a field is in the set, ignoring ASCII case.
	///
	/// # Inputs
	/// - `name`: the field name.
	///
	/// # Output
	/// Returns `true` when `name` is in the set.
	pub fn contains(&self, name: &str) -> bool {
		self.0.contains(&name.to_ascii_lowercase())
	}

	/// Checks that a field called `name` may hold `value`.
	///
	/// # Inputs
	/// - `name`: the field name.
	/// - `value`: the value the field is to hold.
	///
	/// # Errors
	/// Returns [`ModelError::EmptyFieldName`] for an empty name, [`ModelError::InvalidFieldName`] when BibTeX cannot write it, [`ModelError::NamesExpected`] for text in a name field, and [`ModelError::UnexpectedNames`] for names in a field that is not one.
	fn check(&self, name: &str, value: &FieldValue) -> Result<(), ModelError> {
		match value {
			_ if name.is_empty() => Err(ModelError::EmptyFieldName),
			_ if !isBibtexName(name) => Err(ModelError::InvalidFieldName(name.to_owned())),
			FieldValue::Text(_) if self.contains(name) => Err(ModelError::NamesExpected(name.to_owned())),
			FieldValue::Names(_) if !self.contains(name) => Err(ModelError::UnexpectedNames(name.to_owned())),
			_ => Ok(()),
		}
	}
}

/// Ordered fields, unique under ASCII case folding. Changed only through [`Entry`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[allow(clippy::len_without_is_empty)]
pub struct Fields(Vec<(String, FieldValue)>);

impl Fields {
	/// The index of the field called `name`, ignoring ASCII case.
	///
	/// # Inputs
	/// - `name`: the field name.
	///
	/// # Output
	/// Returns `Some` with the index, or `None` when there is no such field.
	fn position(&self, name: &str) -> Option<usize> {
		self.0.iter().position(|(n, _)| n.eq_ignore_ascii_case(name))
	}

	/// The value of the field `name`, ignoring ASCII case.
	///
	/// # Inputs
	/// - `name`: the field name.
	///
	/// # Output
	/// Returns `Some` with the value, or `None` when there is no such field.
	pub fn get(&self, name: &str) -> Option<&FieldValue> {
		self.position(name).map(|i| &self.0[i].1)
	}

	/// Iterates over the fields, as name and value pairs.
	///
	/// Names, as spelt, and values in their order.
	///
	/// # Output
	/// Returns an iterator of `(name, value)` pairs, in order.
	pub fn iter(&self) -> impl ExactSizeIterator<Item = (&str, &FieldValue)> {
		self.0.iter().map(|(n, v)| (n.as_str(), v))
	}

	/// The number of fields.
	///
	/// # Output
	/// Returns the number of fields.
	pub fn len(&self) -> usize {
		self.0.len()
	}

	/// Whether there are no fields.
	///
	/// # Output
	/// Returns `true` when there are no fields.
	pub fn isEmpty(&self) -> bool {
		self.0.is_empty()
	}
}

/// One bibliographic record.
///
/// # Fields
/// - `key`: the citation key.
/// - `entryType`: the entry type, as spelt.
/// - `fields`: the fields, in order, unique under ASCII case folding.
/// - `extensions`: namespaced data that BibTeX cannot express.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
	key: CitationKey,
	entryType: EntryType,
	fields: Fields,
	extensions: Extensions,
}

impl Entry {
	/// An entry without fields.
	///
	/// # Inputs
	/// - `key`: the citation key.
	/// - `entryType`: the entry type.
	///
	/// # Output
	/// Returns the entry.
	pub fn new(key: CitationKey, entryType: EntryType) -> Self {
		Self { key, entryType, fields: Fields::default(), extensions: Extensions::new() }
	}

	/// The citation key.
	///
	/// # Output
	/// Returns the key.
	pub fn key(&self) -> &CitationKey {
		&self.key
	}

	/// Replaces the citation key.
	///
	/// # Inputs
	/// - `key`: the new key.
	pub fn setKey(&mut self, key: CitationKey) {
		self.key = key;
	}

	/// The entry type.
	///
	/// # Output
	/// Returns the entry type.
	pub fn entryType(&self) -> &EntryType {
		&self.entryType
	}

	/// Replaces the entry type.
	///
	/// # Inputs
	/// - `entryType`: the new entry type.
	pub fn setEntryType(&mut self, entryType: EntryType) {
		self.entryType = entryType;
	}

	/// The fields of this entry.
	///
	/// # Output
	/// Returns the fields.
	pub fn fields(&self) -> &Fields {
		&self.fields
	}

	/// The value of a field, ignoring the ASCII case of its name.
	///
	/// # Inputs
	/// - `name`: the field name.
	///
	/// # Output
	/// Returns `Some` with the value, or `None` when there is no such field.
	pub fn get(&self, name: &str) -> Option<&FieldValue> {
		self.fields.get(name)
	}

	/// Appends a new field, as a reader does; a repeated name is an error. The name fields are those of [`NameFields::default`].
	///
	/// # Inputs
	/// - `name`: the field name.
	/// - `value`: the value of the field.
	///
	/// # Errors
	/// Returns the errors of `NameFields::check`, and [`ModelError::DuplicateField`] when the name is already present.
	pub fn add(&mut self, name: impl Into<String>, value: impl Into<FieldValue>) -> Result<(), ModelError> {
		self.addWith(name, value, &NameFields::default())
	}

	/// Appends a new field, like [`Entry::add`], with a configured set of name fields.
	///
	/// # Inputs
	/// - `name`: the field name.
	/// - `value`: the value of the field.
	/// - `nameFields`: the fields that hold person names.
	///
	/// # Errors
	/// Returns the errors of `NameFields::check`, and [`ModelError::DuplicateField`] when the name is already present.
	pub fn addWith(&mut self, name: impl Into<String>, value: impl Into<FieldValue>, nameFields: &NameFields) -> Result<(), ModelError> {
		let (name, value) = (name.into(), value.into());
		nameFields.check(&name, &value)?;
		if self.fields.position(&name).is_some() {
			return Err(ModelError::DuplicateField(name));
		}
		self.fields.0.push((name, value));
		Ok(())
	}

	/// Replaces the value of a field, keeping its position and spelling, or appends the field. Returns the previous value. The name fields are those of [`NameFields::default`].
	///
	/// # Inputs
	/// - `name`: the field name.
	/// - `value`: the new value of the field.
	///
	/// # Output
	/// Returns `Some` with the previous value when the field was replaced, and `None` when it was appended.
	///
	/// # Errors
	/// Returns the errors of `NameFields::check`.
	pub fn set(&mut self, name: impl Into<String>, value: impl Into<FieldValue>) -> Result<Option<FieldValue>, ModelError> {
		self.setWith(name, value, &NameFields::default())
	}

	/// Replaces or appends a field, like [`Entry::set`], with a configured set of name fields.
	///
	/// # Inputs
	/// - `name`: the field name.
	/// - `value`: the new value of the field.
	/// - `nameFields`: the fields that hold person names.
	///
	/// # Output
	/// Returns `Some` with the previous value when the field was replaced, and `None` when it was appended.
	///
	/// # Errors
	/// Returns the errors of `NameFields::check`.
	pub fn setWith(&mut self, name: impl Into<String>, value: impl Into<FieldValue>, nameFields: &NameFields) -> Result<Option<FieldValue>, ModelError> {
		let (name, value) = (name.into(), value.into());
		nameFields.check(&name, &value)?;
		match self.fields.position(&name) {
			Some(i) => Ok(Some(std::mem::replace(&mut self.fields.0[i].1, value))),
			None => {
				self.fields.0.push((name, value));
				Ok(None)
			}
		}
	}

	/// Removes the field called `name`, ignoring ASCII case, and returns its value.
	///
	/// # Inputs
	/// - `name`: the field name.
	///
	/// # Output
	/// Returns `Some` with the removed value, or `None` when there is no such field.
	pub fn remove(&mut self, name: &str) -> Option<FieldValue> {
		self.fields.position(name).map(|i| self.fields.0.remove(i).1)
	}

	/// The namespaced data of this entry.
	///
	/// # Output
	/// Returns the extensions.
	pub fn extensions(&self) -> &Extensions {
		&self.extensions
	}

	/// The namespaced data of this entry, for changing.
	///
	/// # Output
	/// Returns the extensions, for changing.
	pub fn extensionsMut(&mut self) -> &mut Extensions {
		&mut self.extensions
	}
}

#[cfg(test)]
mod tests {
	use super::super::NameList;
	use super::*;

	/// An empty `article` entry with the key `a2026`.
	///
	/// # Output
	/// Returns the entry.
	fn entry() -> Entry {
		Entry::new(CitationKey::new("a2026").unwrap(), EntryType::new("article").unwrap())
	}

	#[test]
	fn keys() {
		for bad in ["", "a b", "a,b", "a{", "}", "a\n", "a\u{a0}b"] {
			assert!(CitationKey::new(bad).is_err(), "{bad:?}");
		}
		assert!(CitationKey::new("Körper:2026/x_y").is_ok());
		assert_ne!(CitationKey::new("A"), CitationKey::new("a"));
	}

	#[test]
	fn entryTypeKeepsSpelling() {
		let kind = EntryType::new("ARTICLE").unwrap();
		assert_eq!(kind.asStr(), "ARTICLE");
		assert_eq!(kind.known(), Some(KnownType::Article));
		assert_eq!(EntryType::new("dataset").unwrap().known(), None);
		assert!(EntryType::new("").is_err());
	}

	#[test]
	fn namesThatBibtexCannotWriteAreRejected() {
		let bad = ["a b", "a\tb", "a{", "a}", "a=b", "a,b", "a#b", "a\"b", "a'b", "a%b", "a(", "a)", "1a", "a\u{85}b", "a\u{feff}", "a\0"];
		for name in bad {
			assert_eq!(EntryType::new(name), Err(ModelError::InvalidEntryType(name.into())));
			assert_eq!(entry().add(name, ""), Err(ModelError::InvalidFieldName(name.into())));
			assert!(isBibtexName(&repairBibtexName(name, "x")), "{name:?}");
		}
		for name in ["comment", "STRING", "Preamble"] {
			assert!(EntryType::new(name).is_err(), "{name}");
			assert!(entry().add(name, "").is_ok(), "{name}");
		}
		for name in ["a1", "x-y:z_w.v+", "Körper", "@a", "a\\b"] {
			assert!(entry().add(name, "").is_ok(), "{name:?}");
		}
	}

	#[test]
	fn fieldNamesAreUniqueIgnoringCase() {
		let mut entry = entry();
		entry.add("Title", "A").unwrap();
		entry.add("year", "2026").unwrap();
		assert_eq!(entry.add("title", "B"), Err(ModelError::DuplicateField("title".into())));
		assert_eq!(entry.set("TITLE", "C"), Ok(Some("A".into())));
		let names: Vec<_> = entry.fields().iter().map(|(n, _)| n).collect();
		assert_eq!(names, ["Title", "year"]);
		assert_eq!(entry.remove("tItLe"), Some("C".into()));
		assert_eq!(entry.fields().len(), 1);
	}

	#[test]
	fn emptyIsNotAbsent() {
		let mut entry = entry();
		entry.add("note", "").unwrap();
		assert_eq!(entry.get("note"), Some(&"".into()));
		assert_eq!(entry.get("annote"), None);
		assert_eq!(entry.add("", "x"), Err(ModelError::EmptyFieldName));
	}

	#[test]
	fn onlyNameFieldsHoldNames() {
		let mut entry = entry();
		let names = NameList::default();
		assert!(entry.add("Author", "Doe, J.").is_err());
		assert!(entry.add("title", names.clone()).is_err());
		entry.add("Author", names.clone()).unwrap();
		assert!(entry.set("author", "Doe, J.").is_err());

		let custom: NameFields = ["Advisor"].into_iter().collect();
		entry.addWith("advisor", names, &custom).unwrap();
	}
}
