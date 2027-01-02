//! Tests of `src/model/entry.rs` that need its private items: a child module of it, compiled with the crate.

use super::super::NameList;
use super::*;

/// Creates an empty `article` entry with the key `a2026`.
///
/// # Output
/// Returns the entry.
fn makeEntry() -> Entry {
	return Entry::new(CitationKey::new("a2026").unwrap(), EntryType::new("article").unwrap());
}

#[test]
fn citationKeysAreCheckedAndCompareExactly() {
	for bad in ["", "a b", "a,b", "a{", "}", "a\n", "a\u{a0}b"] {
		assert_eq!(CitationKey::new(bad), Err(ModelError::InvalidKey(bad.into())), "{bad:?}");
	}
	assert!(CitationKey::new("Körper:2026/x_y").is_ok());
	assert_ne!(CitationKey::new("A"), CitationKey::new("a"));
}

#[test]
fn entryTypeKeepsSpelling() {
	let kind = EntryType::new("ARTICLE").unwrap();
	assert_eq!(kind.getStr(), "ARTICLE");
	assert_eq!(kind.getKnown(), Some(KnownType::Article));
	assert_eq!(EntryType::new("dataset").unwrap().getKnown(), None);
	assert_eq!(EntryType::new(""), Err(ModelError::EmptyEntryType));
}

#[test]
fn namesThatBibtexCannotWriteAreRejected() {
	let bad = ["a b", "a\tb", "a{", "a}", "a=b", "a,b", "a#b", "a\"b", "a'b", "a%b", "a(", "a)", "1a", "a\u{85}b", "a\u{feff}", "a\0"];
	for name in bad {
		assert_eq!(EntryType::new(name), Err(ModelError::InvalidEntryType(name.into())));
		assert_eq!(makeEntry().add(name, ""), Err(ModelError::InvalidFieldName(name.into())));
		assert!(isBibtexName(&repairBibtexName(name, "x")), "{name:?}");
	}
	for name in ["comment", "STRING", "Preamble"] {
		assert_eq!(EntryType::new(name), Err(ModelError::InvalidEntryType(name.into())), "{name}");
		assert!(makeEntry().add(name, "").is_ok(), "{name}");
	}
	for name in ["a1", "x-y:z_w.v+", "Körper", "@a", "a\\b"] {
		assert!(makeEntry().add(name, "").is_ok(), "{name:?}");
	}
}

#[test]
fn fieldNamesAreUniqueIgnoringCase() {
	let mut entry = makeEntry();
	entry.add("Title", "A").unwrap();
	entry.add("year", "2026").unwrap();
	assert_eq!(entry.add("title", "B"), Err(ModelError::DuplicateField("title".into())));
	assert_eq!(entry.set("TITLE", "C"), Ok(Some("A".into())));
	let names: Vec<_> = entry.getFields().iter().map(|(n, _)| n).collect();
	assert_eq!(names, ["title", "year"]);
	assert_eq!(entry.remove("tItLe"), Some("C".into()));
	assert_eq!(entry.getFields().len(), 1);
}

#[test]
fn anEmptyValueIsNotAnAbsentField() {
	let mut entry = makeEntry();
	entry.add("note", "").unwrap();
	assert_eq!(entry.get("note"), Some(&"".into()));
	assert_eq!(entry.get("annote"), None);
	assert_eq!(entry.add("", "x"), Err(ModelError::EmptyFieldName));
}

#[test]
fn onlyNameFieldsHoldNames() {
	let mut entry = makeEntry();
	let names = NameList::default();
	assert_eq!(entry.add("Author", "Doe, J."), Err(ModelError::NamesExpected("author".into())));
	assert_eq!(entry.add("title", names.clone()), Err(ModelError::UnexpectedNames("title".into())));
	entry.add("Author", names.clone()).unwrap();
	assert_eq!(entry.set("author", "Doe, J."), Err(ModelError::NamesExpected("author".into())));

	let custom: NameFields = ["Advisor"].into_iter().collect();
	entry.addWith("advisor", names, &custom).unwrap();
}


// --------------------------------------------------------------------------------------------- //
