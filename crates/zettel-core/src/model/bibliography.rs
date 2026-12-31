//! The bibliography: ordered entries and document-level data.

use std::collections::{HashMap, HashSet};

use thiserror::Error;

use super::value::check_macro_name;
use super::{Entry, Extensions, FieldValue, Piece};
use crate::{Diagnostic, ModelError, Severity};

/// Bounds on macro expansion, so that nested definitions cannot exhaust memory or time.
const MAX_EXPANSION_BYTES: usize = 1 << 24;
const MAX_EXPANSION_STEPS: usize = 1 << 20;
/// Bounds on all the expansions of one conversion together.
const MAX_TOTAL_BYTES: usize = 1 << 26;
const MAX_TOTAL_STEPS: usize = 1 << 24;

/// What the expansions of one conversion have used so far.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Expansion {
    bytes: usize,
    steps: usize,
}

/// The month macros predefined by the standard styles, with their expansions there.
const MONTHS: [(&str, &str); 12] = [
    ("jan", "January"),
    ("feb", "February"),
    ("mar", "March"),
    ("apr", "April"),
    ("may", "May"),
    ("jun", "June"),
    ("jul", "July"),
    ("aug", "August"),
    ("sep", "September"),
    ("oct", "October"),
    ("nov", "November"),
    ("dec", "December"),
];

/// An `@string` definition.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StringDefinition {
    name: String,
    value: FieldValue,
}

impl StringDefinition {
    /// The name must be one that BibTeX can write, and the value must be text or an expression.
    pub fn new(name: impl Into<String>, value: impl Into<FieldValue>) -> Result<Self, ModelError> {
        let (name, value) = (name.into(), value.into());
        check_macro_name(&name)?;
        if matches!(value, FieldValue::Names(_)) {
            return Err(ModelError::NotText);
        }
        Ok(Self { name, value })
    }

    pub fn name(&self) -> &str {
        &self.name
    }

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
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Bibliography {
    entries: Vec<Entry>,
    strings: Vec<StringDefinition>,
    preambles: Vec<FieldValue>,
    comments: Vec<String>,
    extensions: Extensions,
}

impl Bibliography {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// Entries may be added, removed, and reordered freely.
    pub fn entries_mut(&mut self) -> &mut Vec<Entry> {
        &mut self.entries
    }

    pub fn push(&mut self, entry: Entry) {
        self.entries.push(entry);
    }

    /// Positions of the entries whose key is exactly `key`.
    pub fn positions(&self, key: &str) -> Vec<usize> {
        self.entries
            .iter()
            .enumerate()
            .filter(|(_, e)| e.key().as_str() == key)
            .map(|(i, _)| i)
            .collect()
    }

    /// The only entry with this key. An ambiguous key is an error.
    pub fn get(&self, key: &str) -> Result<&Entry, LookupError> {
        match self.positions(key)[..] {
            [] => Err(LookupError::NotFound(key.to_owned())),
            [i] => Ok(&self.entries[i]),
            ref positions => Err(LookupError::Ambiguous {
                key: key.to_owned(),
                positions: positions.to_vec(),
            }),
        }
    }

    pub fn strings(&self) -> &[StringDefinition] {
        &self.strings
    }

    /// Appends an `@string` definition. A second definition of a name, ignoring ASCII
    /// case, is an error: a definition holds for the whole document, so it would change
    /// what the earlier references mean.
    pub fn push_string(&mut self, definition: StringDefinition) -> Result<(), ModelError> {
        let repeated = |d: &StringDefinition| d.name.eq_ignore_ascii_case(&definition.name);
        if self.strings.iter().any(repeated) {
            return Err(ModelError::RedefinedMacro(definition.name));
        }
        self.strings.push(definition);
        Ok(())
    }

    pub fn preambles(&self) -> &[FieldValue] {
        &self.preambles
    }

    /// Appends an `@preamble`, which must be text or an expression.
    pub fn push_preamble(&mut self, value: impl Into<FieldValue>) -> Result<(), ModelError> {
        let value = value.into();
        if matches!(value, FieldValue::Names(_)) {
            return Err(ModelError::NotText);
        }
        self.preambles.push(value);
        Ok(())
    }

    /// Bodies of the `@comment` blocks.
    pub fn comments(&self) -> &[String] {
        &self.comments
    }

    pub fn comments_mut(&mut self) -> &mut Vec<String> {
        &mut self.comments
    }

    pub fn extensions(&self) -> &Extensions {
        &self.extensions
    }

    pub fn extensions_mut(&mut self) -> &mut Extensions {
        &mut self.extensions
    }

    /// The expanded text of a value.
    ///
    /// Macro names are matched ignoring ASCII case. A definition sees only those before
    /// it, so that expansion always terminates.
    /// The month macros are predefined.
    pub fn resolve(&self, value: &FieldValue) -> Result<String, ModelError> {
        self.resolve_within(value, &mut Expansion::default())
    }

    /// [`Bibliography::resolve`], counted against the bounds that `total` shares between
    /// the values of one conversion.
    pub(crate) fn resolve_within(
        &self,
        value: &FieldValue,
        total: &mut Expansion,
    ) -> Result<String, ModelError> {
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
                    let found = self.strings[..visible]
                        .iter()
                        .position(|d| d.name.eq_ignore_ascii_case(name));
                    match found.map(|i| (i, &self.strings[i].value)) {
                        Some((i, FieldValue::Expression(e))) => {
                            work.extend(e.pieces().iter().rev().map(|p| (p, i)));
                            ""
                        }
                        Some((_, value)) => value.as_text().ok_or(ModelError::NotText)?,
                        None => MONTHS
                            .iter()
                            .find(|(m, _)| m.eq_ignore_ascii_case(name))
                            .map(|&(_, full)| full)
                            .ok_or_else(|| ModelError::UndefinedMacro(name.clone()))?,
                    }
                }
            };
            if steps + work.len() > MAX_EXPANSION_STEPS
                || out.len() + text.len() > MAX_EXPANSION_BYTES
                || total.steps + steps + work.len() > MAX_TOTAL_STEPS
                || total.bytes + out.len() + text.len() > MAX_TOTAL_BYTES
            {
                return Err(ModelError::ExpansionLimit);
            }
            out.push_str(text);
        }
        total.bytes += out.len();
        total.steps += steps;
        Ok(out)
    }

    /// Reports repeated keys and keys that differ only in case.
    pub fn collisions(&self) -> Vec<Diagnostic> {
        let mut found = Vec::new();
        let mut keys = HashSet::new();
        let mut folded = HashMap::new();
        for entry in &self.entries {
            let key = entry.key().as_str();
            // Unicode lowercasing also flags pairs that classic BibTeX, being 8-bit,
            // might tell apart.
            let first = *folded.entry(key.to_lowercase()).or_insert(key);
            let report = if !keys.insert(key) {
                Some(("model.duplicateKey", format!("the key {key:?} is repeated")))
            } else if first != key {
                Some((
                    "model.keyCaseCollision",
                    format!("the keys {first:?} and {key:?} differ only in case"),
                ))
            } else {
                None
            };
            if let Some((code, message)) = report {
                found.push(Diagnostic::new(code, Severity::Warning, message).in_entry(key));
            }
        }
        found
    }
}

#[cfg(test)]
mod tests {
    use super::super::{CitationKey, EntryType, NameList};
    use super::*;

    fn with_keys(keys: &[&str]) -> Bibliography {
        let mut bibliography = Bibliography::new();
        for key in keys {
            bibliography.push(Entry::new(
                CitationKey::new(*key).unwrap(),
                EntryType::new("misc").unwrap(),
            ));
        }
        bibliography
    }

    fn macros(names: &[&str]) -> FieldValue {
        let pieces = names.iter().map(|&n| Piece::Macro(n.into())).collect();
        FieldValue::from_pieces(pieces).unwrap()
    }

    #[test]
    fn duplicate_keys_are_kept_and_never_picked() {
        let bibliography = with_keys(&["a", "b", "a", "B"]);
        assert_eq!(bibliography.entries().len(), 4);
        assert_eq!(
            bibliography.get("a"),
            Err(LookupError::Ambiguous {
                key: "a".into(),
                positions: vec![0, 2]
            })
        );
        assert_eq!(bibliography.get("b").unwrap().key().as_str(), "b");
        assert!(bibliography.get("c").is_err());
        let codes: Vec<_> = bibliography.collisions().iter().map(|d| d.code()).collect();
        assert_eq!(codes, ["model.duplicateKey", "model.keyCaseCollision"]);
    }

    fn define(bibliography: &mut Bibliography, name: &str, value: impl Into<FieldValue>) {
        let definition = StringDefinition::new(name, value).unwrap();
        bibliography.push_string(definition).unwrap();
    }

    #[test]
    fn macros_resolve_in_definition_order() {
        let mut bibliography = Bibliography::new();
        define(&mut bibliography, "jn", "Example Journal");
        define(&mut bibliography, "full", macros(&["jn", "Jan"]));
        assert_eq!(
            bibliography.resolve(&macros(&["Full"])),
            Ok("Example JournalJanuary".into())
        );
    }

    #[test]
    fn a_macro_is_defined_once() {
        let mut bibliography = Bibliography::new();
        define(&mut bibliography, "j", "First");
        let second = StringDefinition::new("J", "Second").unwrap();
        assert_eq!(
            bibliography.push_string(second),
            Err(ModelError::RedefinedMacro("J".into()))
        );
        assert_eq!(bibliography.resolve(&macros(&["j"])), Ok("First".into()));
        assert!(StringDefinition::new("a#b", "x").is_err());
    }

    #[test]
    fn undefined_and_self_referring_macros_fail() {
        let mut bibliography = Bibliography::new();
        define(&mut bibliography, "x", macros(&["x"]));
        assert_eq!(
            bibliography.resolve(&macros(&["x"])),
            Err(ModelError::UndefinedMacro("x".into()))
        );
    }

    #[test]
    fn exponential_expansion_is_bounded() {
        // Empty text grows the work, not the output; "y" grows both.
        for seed in ["", "y"] {
            let mut bibliography = Bibliography::new();
            define(&mut bibliography, "m0", seed);
            for i in 1..40 {
                let previous = format!("m{}", i - 1);
                let value = macros(&[&previous, &previous]);
                define(&mut bibliography, &format!("m{i}"), value);
            }
            assert_eq!(
                bibliography.resolve(&macros(&["m39"])),
                Err(ModelError::ExpansionLimit)
            );
        }
    }

    #[test]
    fn document_values_are_text() {
        let names = FieldValue::Names(NameList::default());
        assert!(StringDefinition::new("a", names.clone()).is_err());
        assert!(Bibliography::new().push_preamble(names).is_err());
        assert!(StringDefinition::new("", "x").is_err());
    }
}
