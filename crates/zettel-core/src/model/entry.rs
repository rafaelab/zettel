//! Entries, citation keys, entry types, and fields.

use std::collections::BTreeSet;
use std::fmt;

use super::{Extensions, FieldValue};
use crate::ModelError;

/// A citation key: non-empty, without white space, comma, or brace. Compared exactly.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct CitationKey(String);

impl CitationKey {
    pub fn new(key: impl Into<String>) -> Result<Self, ModelError> {
        let key = key.into();
        // U+FEFF counts as white space in the regular expressions of JSON Schema.
        let forbidden = |c: char| c.is_whitespace() || matches!(c, ',' | '{' | '}' | '\u{feff}');
        if key.is_empty() || key.contains(forbidden) {
            Err(ModelError::InvalidKey(key))
        } else {
            Ok(Self(key))
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for CitationKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Whether `c` cannot occur in an entry type, field name, or macro name: white space,
/// control characters, and what BibTeX excludes from identifiers.
fn ends_name(c: char) -> bool {
    c.is_whitespace() || c.is_control() || c == '\u{feff}' || "\"#%'(),={}".contains(c)
}

/// Whether BibTeX reads `name` back as one identifier, which cannot begin with a digit.
pub(crate) fn is_bibtex_name(name: &str) -> bool {
    !name.is_empty() && !name.starts_with(|c: char| c.is_ascii_digit()) && !name.contains(ends_name)
}

/// The nearest name that [`is_bibtex_name`] accepts, or `fallback` for a blank one.
pub(crate) fn repair_bibtex_name(name: &str, fallback: &str) -> String {
    let mut repaired = name.trim().replace(ends_name, "_");
    if repaired.is_empty() {
        return fallback.to_owned();
    }
    if repaired.starts_with(|c: char| c.is_ascii_digit()) {
        repaired.insert(0, '_');
    }
    repaired
}

/// Whether `name` opens a BibTeX block that is not an entry.
pub(crate) fn is_reserved_type(name: &str) -> bool {
    ["comment", "string", "preamble"]
        .iter()
        .any(|reserved| name.eq_ignore_ascii_case(reserved))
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
    const ALL: [(&'static str, Self); 14] = [
        ("article", Self::Article),
        ("book", Self::Book),
        ("booklet", Self::Booklet),
        ("conference", Self::Conference),
        ("inbook", Self::Inbook),
        ("incollection", Self::Incollection),
        ("inproceedings", Self::Inproceedings),
        ("manual", Self::Manual),
        ("mastersthesis", Self::Mastersthesis),
        ("misc", Self::Misc),
        ("phdthesis", Self::Phdthesis),
        ("proceedings", Self::Proceedings),
        ("techreport", Self::Techreport),
        ("unpublished", Self::Unpublished),
    ];
}

/// An entry type, stored as spelt. Any name that BibTeX can write is accepted, except
/// `comment`, `string`, and `preamble`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct EntryType(String);

impl EntryType {
    pub fn new(name: impl Into<String>) -> Result<Self, ModelError> {
        let name = name.into();
        if name.is_empty() {
            Err(ModelError::EmptyEntryType)
        } else if !is_bibtex_name(&name) || is_reserved_type(&name) {
            Err(ModelError::InvalidEntryType(name))
        } else {
            Ok(Self(name))
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The standard type this names, ignoring ASCII case; `None` for a custom type.
    pub fn known(&self) -> Option<KnownType> {
        KnownType::ALL
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case(&self.0))
            .map(|&(_, known)| known)
    }
}

/// The set of fields that hold person names, compared ignoring ASCII case.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NameFields(BTreeSet<String>);

impl Default for NameFields {
    fn default() -> Self {
        [
            "author",
            "editor",
            "translator",
            "collaboration",
            "externalauthor",
            "collaborationauthor",
        ]
        .into_iter()
        .collect()
    }
}

impl<S: AsRef<str>> FromIterator<S> for NameFields {
    fn from_iter<I: IntoIterator<Item = S>>(names: I) -> Self {
        Self(
            names
                .into_iter()
                .map(|n| n.as_ref().to_ascii_lowercase())
                .collect(),
        )
    }
}

impl NameFields {
    /// Adds a field to the set.
    pub fn insert(&mut self, name: &str) {
        self.0.insert(name.to_ascii_lowercase());
    }

    pub fn contains(&self, name: &str) -> bool {
        self.0.contains(&name.to_ascii_lowercase())
    }

    /// Checks that a field called `name` may hold `value`.
    fn check(&self, name: &str, value: &FieldValue) -> Result<(), ModelError> {
        match value {
            _ if name.is_empty() => Err(ModelError::EmptyFieldName),
            _ if !is_bibtex_name(name) => Err(ModelError::InvalidFieldName(name.to_owned())),
            FieldValue::Text(_) if self.contains(name) => {
                Err(ModelError::NamesExpected(name.to_owned()))
            }
            FieldValue::Names(_) if !self.contains(name) => {
                Err(ModelError::UnexpectedNames(name.to_owned()))
            }
            _ => Ok(()),
        }
    }
}

/// Ordered fields, unique under ASCII case folding. Changed only through [`Entry`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Fields(Vec<(String, FieldValue)>);

impl Fields {
    fn position(&self, name: &str) -> Option<usize> {
        self.0
            .iter()
            .position(|(n, _)| n.eq_ignore_ascii_case(name))
    }

    pub fn get(&self, name: &str) -> Option<&FieldValue> {
        self.position(name).map(|i| &self.0[i].1)
    }

    /// Names, as spelt, and values in their order.
    pub fn iter(&self) -> impl ExactSizeIterator<Item = (&str, &FieldValue)> {
        self.0.iter().map(|(n, v)| (n.as_str(), v))
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// One bibliographic record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    key: CitationKey,
    entry_type: EntryType,
    fields: Fields,
    extensions: Extensions,
}

impl Entry {
    /// An entry without fields.
    pub fn new(key: CitationKey, entry_type: EntryType) -> Self {
        Self {
            key,
            entry_type,
            fields: Fields::default(),
            extensions: Extensions::new(),
        }
    }

    pub fn key(&self) -> &CitationKey {
        &self.key
    }

    pub fn set_key(&mut self, key: CitationKey) {
        self.key = key;
    }

    pub fn entry_type(&self) -> &EntryType {
        &self.entry_type
    }

    pub fn set_entry_type(&mut self, entry_type: EntryType) {
        self.entry_type = entry_type;
    }

    pub fn fields(&self) -> &Fields {
        &self.fields
    }

    /// The value of a field, ignoring the ASCII case of its name.
    pub fn get(&self, name: &str) -> Option<&FieldValue> {
        self.fields.get(name)
    }

    /// Appends a new field, as a reader does; a repeated name is an error.
    pub fn add(
        &mut self,
        name: impl Into<String>,
        value: impl Into<FieldValue>,
    ) -> Result<(), ModelError> {
        self.add_with(name, value, &NameFields::default())
    }

    /// [`Entry::add`] with a configured set of name fields.
    pub fn add_with(
        &mut self,
        name: impl Into<String>,
        value: impl Into<FieldValue>,
        name_fields: &NameFields,
    ) -> Result<(), ModelError> {
        let (name, value) = (name.into(), value.into());
        name_fields.check(&name, &value)?;
        if self.fields.position(&name).is_some() {
            return Err(ModelError::DuplicateField(name));
        }
        self.fields.0.push((name, value));
        Ok(())
    }

    /// Replaces the value of a field, keeping its position and spelling, or appends the
    /// field. Returns the previous value.
    pub fn set(
        &mut self,
        name: impl Into<String>,
        value: impl Into<FieldValue>,
    ) -> Result<Option<FieldValue>, ModelError> {
        self.set_with(name, value, &NameFields::default())
    }

    /// [`Entry::set`] with a configured set of name fields.
    pub fn set_with(
        &mut self,
        name: impl Into<String>,
        value: impl Into<FieldValue>,
        name_fields: &NameFields,
    ) -> Result<Option<FieldValue>, ModelError> {
        let (name, value) = (name.into(), value.into());
        name_fields.check(&name, &value)?;
        match self.fields.position(&name) {
            Some(i) => Ok(Some(std::mem::replace(&mut self.fields.0[i].1, value))),
            None => {
                self.fields.0.push((name, value));
                Ok(None)
            }
        }
    }

    pub fn remove(&mut self, name: &str) -> Option<FieldValue> {
        self.fields
            .position(name)
            .map(|i| self.fields.0.remove(i).1)
    }

    pub fn extensions(&self) -> &Extensions {
        &self.extensions
    }

    pub fn extensions_mut(&mut self) -> &mut Extensions {
        &mut self.extensions
    }
}

#[cfg(test)]
mod tests {
    use super::super::NameList;
    use super::*;

    fn entry() -> Entry {
        Entry::new(
            CitationKey::new("a2026").unwrap(),
            EntryType::new("article").unwrap(),
        )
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
    fn entry_type_keeps_spelling() {
        let kind = EntryType::new("ARTICLE").unwrap();
        assert_eq!(kind.as_str(), "ARTICLE");
        assert_eq!(kind.known(), Some(KnownType::Article));
        assert_eq!(EntryType::new("dataset").unwrap().known(), None);
        assert!(EntryType::new("").is_err());
    }

    #[test]
    fn names_that_bibtex_cannot_write_are_rejected() {
        let bad = [
            "a b",
            "a\tb",
            "a{",
            "a}",
            "a=b",
            "a,b",
            "a#b",
            "a\"b",
            "a'b",
            "a%b",
            "a(",
            "a)",
            "1a",
            "a\u{85}b",
            "a\u{feff}",
            "a\0",
        ];
        for name in bad {
            assert_eq!(
                EntryType::new(name),
                Err(ModelError::InvalidEntryType(name.into()))
            );
            assert_eq!(
                entry().add(name, ""),
                Err(ModelError::InvalidFieldName(name.into()))
            );
            assert!(is_bibtex_name(&repair_bibtex_name(name, "x")), "{name:?}");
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
    fn field_names_are_unique_ignoring_case() {
        let mut entry = entry();
        entry.add("Title", "A").unwrap();
        entry.add("year", "2026").unwrap();
        assert_eq!(
            entry.add("title", "B"),
            Err(ModelError::DuplicateField("title".into()))
        );
        assert_eq!(entry.set("TITLE", "C"), Ok(Some("A".into())));
        let names: Vec<_> = entry.fields().iter().map(|(n, _)| n).collect();
        assert_eq!(names, ["Title", "year"]);
        assert_eq!(entry.remove("tItLe"), Some("C".into()));
        assert_eq!(entry.fields().len(), 1);
    }

    #[test]
    fn empty_is_not_absent() {
        let mut entry = entry();
        entry.add("note", "").unwrap();
        assert_eq!(entry.get("note"), Some(&"".into()));
        assert_eq!(entry.get("annote"), None);
        assert_eq!(entry.add("", "x"), Err(ModelError::EmptyFieldName));
    }

    #[test]
    fn only_name_fields_hold_names() {
        let mut entry = entry();
        let names = NameList::default();
        assert!(entry.add("Author", "Doe, J.").is_err());
        assert!(entry.add("title", names.clone()).is_err());
        entry.add("Author", names.clone()).unwrap();
        assert!(entry.set("author", "Doe, J.").is_err());

        let custom: NameFields = ["Advisor"].into_iter().collect();
        entry.add_with("advisor", names, &custom).unwrap();
    }
}
