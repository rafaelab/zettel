//! Typed views of the identifiers held in the fields of an entry.

use super::Entry;


// --------------------------------------------------------------------------------------------- //
//                                          identifiers                                          //
// --------------------------------------------------------------------------------------------- //


/// The kind of an [`Identifier`].
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Scheme {
	/// The `doi` field.
	Doi,
	/// An `eprint` from arXiv.
	Arxiv,
	/// The `isbn` field.
	Isbn,
	/// The `issn` field.
	Issn,
	/// The `adsurl` field.
	Ads,
	/// An `eprint` from the archive named here, as spelt.
	Other(String),
}


// --------------------------------------------------------------------------------------------- //
//
/// An identifier, with its value as stored.
///
/// `scheme` is the kind of identifier, and `value` is its text as stored.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Identifier {
	scheme: Scheme,
	value: String,
}

impl Identifier {
	/// Returns the kind of identifier.
	///
	/// # Output
	/// Returns the scheme.
	pub fn getScheme(&self) -> &Scheme {
		return &self.scheme;
	}

	/// Returns the text of the identifier, as stored.
	///
	/// # Output
	/// Returns the value.
	pub fn getValue(&self) -> &str {
		return &self.value;
	}

	/// Returns the form of the value that is used for comparison.
	///
	/// DOIs are in lower case and without a `doi.org` or `dx.doi.org` URL prefix.
	/// ISBNs have no hyphens or spaces and are in upper case.
	/// Everything else is unchanged.
	///
	/// # Output
	/// Returns the normalised value as text.
	pub fn getNormalised(&self) -> String {
		match self.scheme {
			Scheme::Doi => {
				let doi = self.value.to_ascii_lowercase();
				let prefixes = ["https://doi.org/", "http://doi.org/", "https://dx.doi.org/", "http://dx.doi.org/"];
				let bare = prefixes.iter().find_map(|prefix| doi.strip_prefix(prefix));
				return bare.unwrap_or(&doi).to_owned();
			}
			Scheme::Isbn => return self.value.chars().filter(|&c| c != '-' && c != ' ').map(|c| c.to_ascii_uppercase()).collect(),
			_ => return self.value.clone(),
		}
	}
}


// --------------------------------------------------------------------------------------------- //
//
impl Entry {
	/// Collects the identifiers held in the fields of this entry.
	///
	/// The fields read are `doi`, `eprint`, `isbn`, `issn`, and `adsurl`.
	/// An `eprint` is read as arXiv unless `archivePrefix`, or else `eprinttype`, names another archive.
	/// Their syntax is not checked.
	///
	/// # Output
	/// Returns the identifiers of the fields that are present and non-empty, in the order `doi`, `eprint`, `isbn`, `issn`, `adsurl`.
	pub fn identifiers(&self) -> Vec<Identifier> {
		let text = |name| self.get(name).and_then(|v| v.getTextValue()).filter(|s| ! s.is_empty());
		let archive = text("archiveprefix").or_else(|| text("eprinttype"));
		let eprint = match archive {
			Some(a) if ! a.eq_ignore_ascii_case("arxiv") => Scheme::Other(a.to_owned()),
			_ => Scheme::Arxiv,
		};
		let fields = [("doi", Scheme::Doi), ("eprint", eprint), ("isbn", Scheme::Isbn), ("issn", Scheme::Issn), ("adsurl", Scheme::Ads)];
		let build = |(name, scheme)| Some(Identifier { scheme, value: text(name)?.to_owned() });
		return fields.into_iter().filter_map(build).collect();
	}
}


// --------------------------------------------------------------------------------------------- //
//                                             tests                                             //
// --------------------------------------------------------------------------------------------- //


#[cfg(test)]
#[path = "../../tests/unit/model/identifier.rs"]
mod tests;


// --------------------------------------------------------------------------------------------- //
