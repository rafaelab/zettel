//! The model: a bibliography as data, whichever format it came from (docs/design/model.md section 3).
//!
//! The parts fit inside one another.
//!
//! - A [`Bibliography`] is an ordered list of entries, plus what belongs to the whole document: `@string` abbreviations, preambles, comments, and extensions.
//! - An [`Entry`] is one record: a [`CitationKey`], an [`EntryType`] (article, book, …), and [`Fields`] in order.
//! - A [`FieldValue`] is what a field holds: text, a list of names, or an [`Expression`] that refers to an `@string` abbreviation.
//! - A [`NameList`] holds [`Person`]s, which are personal names split into parts, or names kept whole, such as that of an institution.
//!
//! Two further types are read from the fields when you ask for them, and are not stored: [`PartialDate`] (see [`Entry::getDate`]) and [`Identifier`], such as a DOI or an arXiv number (see [`Entry::identifiers`]).
//!
//! A [`WorkId`] is an identifier that names one work, in a form that can be compared (see [`Entry::getWorkIds`]).
//!
//! Read them in that order, starting at [`Bibliography`].
//!
//! Nothing is normalised when you build these values: text stays as you give it, apart from the checks that each constructor states.
//! Keys may repeat within a bibliography, because real files have repeats that need to be seen before they can be fixed.
//! Field names may not repeat within an entry, and are compared without regard to case.

mod bibliography;
mod date;
mod entry;
mod identifier;
mod person;
mod value;
mod workId;

pub(crate) use bibliography::Expansion;
pub use bibliography::{Bibliography, LookupError, StringDefinition};
pub use date::PartialDate;
pub use entry::{CitationKey, Entry, EntryType, Fields, KnownType, NameFields};
pub(crate) use entry::{isBibtexName, isReservedType, repairBibtexName};
pub use identifier::{Identifier, Scheme};
pub use person::{LiteralName, NameList, Person, PersonalName};
pub use value::{Expression, FieldValue, Piece};
pub use workId::WorkId;


// --------------------------------------------------------------------------------------------- //
//
/// Namespaced data that BibTeX cannot express, such as `"zettel.provenance"`.
pub type Extensions = std::collections::BTreeMap<String, serde_json::Value>;


// --------------------------------------------------------------------------------------------- //
//                                             tests                                             //
// --------------------------------------------------------------------------------------------- //


#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn extensionFloatsAreReadToTheNearestDouble() {
		// Both are off by one unit in the last place without `float_roundtrip`.
		for text in ["31.245270191439438", "51.248178375505404"] {
			let read: Extensions = serde_json::from_str(&format!(r#"{{"x": {text}}}"#)).unwrap();
			assert_eq!(read["x"].as_f64(), Some(text.parse().unwrap()), "{text}");
		}
	}
}


// --------------------------------------------------------------------------------------------- //
