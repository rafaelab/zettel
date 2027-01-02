//! Tests of `src/model/identifier.rs` that need its private items: a child module of it, compiled with the crate.

use super::super::{CitationKey, EntryType};
use super::*;

#[test]
fn viewsLeaveTheStoredTextAlone() {
	let mut entry = Entry::new(CitationKey::new("k").unwrap(), EntryType::new("misc").unwrap());
	entry.add("DOI", "https://doi.org/10.1/AbC--d").unwrap();
	entry.add("eprint", "2601.00001").unwrap();
	entry.add("archivePrefix", "arXiv").unwrap();
	entry.add("isbn", "0-000-0000x-0").unwrap();
	entry.add("issn", "").unwrap();

	let found = entry.identifiers();
	let schemes: Vec<_> = found.iter().map(|i| i.getScheme().clone()).collect();
	assert_eq!(schemes, [Scheme::Doi, Scheme::Arxiv, Scheme::Isbn]);
	assert_eq!(found[0].getValue(), "https://doi.org/10.1/AbC--d");
	assert_eq!(found[0].getNormalised(), "10.1/abc--d");
	assert_eq!(found[2].getNormalised(), "00000000X0");

	entry.set("archivePrefix", "HAL").unwrap();
	assert_eq!(*entry.identifiers()[1].getScheme(), Scheme::Other("HAL".into()));
}


// --------------------------------------------------------------------------------------------- //
