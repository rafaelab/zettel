//! Typed views of the identifiers held in the fields of an entry.

use super::Entry;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Scheme {
    Doi,
    Arxiv,
    Isbn,
    Issn,
    /// The `adsurl` field.
    Ads,
    /// An `eprint` from the archive named here, as spelt.
    Other(String),
}

/// An identifier, with its value as stored.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Identifier {
    scheme: Scheme,
    value: String,
}

impl Identifier {
    pub fn scheme(&self) -> &Scheme {
        &self.scheme
    }

    pub fn value(&self) -> &str {
        &self.value
    }

    /// The form used for comparison: DOIs in lower case and without a `doi.org` prefix,
    /// ISBNs without hyphens or spaces, and everything else unchanged.
    pub fn normalised(&self) -> String {
        match self.scheme {
            Scheme::Doi => {
                let doi = self.value.to_ascii_lowercase();
                [
                    "https://doi.org/",
                    "http://doi.org/",
                    "https://dx.doi.org/",
                    "http://dx.doi.org/",
                ]
                .iter()
                .find_map(|prefix| doi.strip_prefix(prefix))
                .unwrap_or(&doi)
                .to_owned()
            }
            Scheme::Isbn => self
                .value
                .chars()
                .filter(|&c| c != '-' && c != ' ')
                .map(|c| c.to_ascii_uppercase())
                .collect(),
            _ => self.value.clone(),
        }
    }
}

impl Entry {
    /// The non-empty identifiers of this entry. Their syntax is not checked.
    pub fn identifiers(&self) -> Vec<Identifier> {
        let text = |name| {
            self.get(name)
                .and_then(|v| v.as_text())
                .filter(|s| !s.is_empty())
        };
        let archive = text("archiveprefix").or_else(|| text("eprinttype"));
        let eprint = match archive {
            Some(a) if !a.eq_ignore_ascii_case("arxiv") => Scheme::Other(a.to_owned()),
            _ => Scheme::Arxiv,
        };
        [
            ("doi", Scheme::Doi),
            ("eprint", eprint),
            ("isbn", Scheme::Isbn),
            ("issn", Scheme::Issn),
            ("adsurl", Scheme::Ads),
        ]
        .into_iter()
        .filter_map(|(name, scheme)| {
            Some(Identifier {
                scheme,
                value: text(name)?.to_owned(),
            })
        })
        .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::super::{CitationKey, EntryType};
    use super::*;

    #[test]
    fn views_leave_the_stored_text_alone() {
        let mut entry = Entry::new(
            CitationKey::new("k").unwrap(),
            EntryType::new("misc").unwrap(),
        );
        entry.add("DOI", "https://doi.org/10.1/AbC--d").unwrap();
        entry.add("eprint", "2601.00001").unwrap();
        entry.add("archivePrefix", "arXiv").unwrap();
        entry.add("isbn", "0-000-0000x-0").unwrap();
        entry.add("issn", "").unwrap();

        let found = entry.identifiers();
        let schemes: Vec<_> = found.iter().map(|i| i.scheme().clone()).collect();
        assert_eq!(schemes, [Scheme::Doi, Scheme::Arxiv, Scheme::Isbn]);
        assert_eq!(found[0].value(), "https://doi.org/10.1/AbC--d");
        assert_eq!(found[0].normalised(), "10.1/abc--d");
        assert_eq!(found[2].normalised(), "00000000X0");

        entry.set("archivePrefix", "HAL").unwrap();
        assert_eq!(
            *entry.identifiers()[1].scheme(),
            Scheme::Other("HAL".into())
        );
    }
}
