//! The format-independent bibliography model (docs/design/model.md section 3).
//!
//! Construction never normalises content.

mod bibliography;
mod date;
mod entry;
mod identifier;
mod person;
mod value;

pub(crate) use bibliography::Expansion;
pub use bibliography::{Bibliography, LookupError, StringDefinition};
pub use date::PartialDate;
pub use entry::{CitationKey, Entry, EntryType, Fields, KnownType, NameFields};
pub(crate) use entry::{is_bibtex_name, is_reserved_type, repair_bibtex_name};
pub use identifier::{Identifier, Scheme};
pub use person::{LiteralName, NameList, Person, PersonalName};
pub use value::{Expression, FieldValue, Piece};

/// Namespaced data that BibTeX cannot express, such as `"zettel.provenance"`.
pub type Extensions = std::collections::BTreeMap<String, serde_json::Value>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extension_floats_are_read_to_the_nearest_double() {
        // Both are off by one unit in the last place without `float_roundtrip`.
        for text in ["31.245270191439438", "51.248178375505404"] {
            let read: Extensions = serde_json::from_str(&format!(r#"{{"x": {text}}}"#)).unwrap();
            assert_eq!(read["x"].as_f64(), Some(text.parse().unwrap()), "{text}");
        }
    }
}
