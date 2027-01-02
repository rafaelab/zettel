//! Identifiers of a work as people write them: a DOI, an arXiv identifier, or a SciX bibcode, bare, with a prefix, or as a web address.

use std::fmt;

use super::{Entry, Identifier, Scheme};


// --------------------------------------------------------------------------------------------- //
//                                           constants                                           //
// --------------------------------------------------------------------------------------------- //


/// The start, in lower case, of the DOIs that arXiv registers for its own papers.
const arxivDoiPrefix: &str = "10.48550/arxiv.";


// --------------------------------------------------------------------------------------------- //
//                                          identifiers                                          //
// --------------------------------------------------------------------------------------------- //


/// An identifier that names one work, in its normalised form.
///
/// Two forms of one identifier, such as `doi:10.1000/ABC` and `https://doi.org/10.1000/abc`, give equal values.
/// A DOI that arXiv registers for a paper of its own, `10.48550/arXiv.…`, is read as the arXiv identifier.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum WorkId {
	/// A DOI, in lower case and without prefix.
	Doi(String),
	/// An arXiv identifier without prefix or subject class, such as `1207.7214` or `hep-th/9711200`, and its version, if one is given.
	Arxiv { id: String, version: Option<u32> },
	/// A SciX (formerly ADS) bibcode of 19 characters.
	Bibcode(String),
}


impl WorkId {
	/// Reads an identifier, whose kind is told from its form.
	///
	/// # Inputs
	/// - `text`: the identifier, bare, with a prefix such as `doi:` or `arXiv:`, or as an address at `doi.org`, `arxiv.org`, or `adsabs.harvard.edu`.
	///
	/// # Output
	/// Returns the identifier, or `None` when `text` has none of these forms.
	pub fn parse(text: &str) -> Option<Self> {
		return Self::parseDoi(text).or_else(|| Self::parseArxiv(text)).or_else(|| Self::parseBibcode(text));
	}

	/// Reads a DOI.
	///
	/// # Inputs
	/// - `text`: the DOI, bare, after `doi:`, or as an address at `doi.org`.
	///
	/// # Output
	/// Returns the DOI, or the arXiv identifier that it stands for, or `None` when `text` is not a DOI.
	pub fn parseDoi(text: &str) -> Option<Self> {
		let text = text.trim();
		let bare = stripPrefix(text, "doi:").unwrap_or(text).trim_start();
		let doi = match _stripHost(bare, &["doi.org", "dx.doi.org", "www.doi.org"]) {
			// In an address, `?` and `#` end the path; in a bare DOI they are ordinary characters.
			Some(path) => decodePercent(path.split(['?', '#']).next().unwrap_or_default()),
			None => bare.to_owned(),
		};
		// Some files escape the characters that TeX reserves, as in `10.1000/a\_b`.
		let doi = doi.replace('\\', "").to_ascii_lowercase();
		let (prefix, suffix) = doi.split_once('/')?;
		if ! prefix.starts_with("10.") || prefix.len() <= 3 || suffix.is_empty() || doi.contains(|c: char| c.is_whitespace() || c.is_control()) {
			return None;
		}
		if let Some(id) = doi.strip_prefix(arxivDoiPrefix)
			&& let Some(found) = _parseArxivNumber(id)
		{
			return Some(found);
		}
		return Some(Self::Doi(doi));
	}

	/// Reads an arXiv identifier, of the scheme in use since April 2007 or of the older one.
	///
	/// The subject class of an old identifier is dropped: `math.GT/0309136` is `math/0309136`.
	///
	/// # Inputs
	/// - `text`: the identifier, bare, after `arXiv:`, or as the address of its abstract, PDF, or HTML page.
	///
	/// # Output
	/// Returns the identifier, or `None` when `text` is not one.
	pub fn parseArxiv(text: &str) -> Option<Self> {
		let text = text.trim();
		if let Some(path) = _stripHost(text, &["arxiv.org", "www.arxiv.org", "export.arxiv.org"]) {
			let path = path.split(['?', '#']).next().unwrap_or_default();
			let number = ["abs/", "pdf/", "html/"].iter().find_map(|page| path.strip_prefix(page))?;
			let number = number.trim_end_matches('/');
			return _parseArxivNumber(number.strip_suffix(".pdf").unwrap_or(number));
		}
		return _parseArxivNumber(stripPrefix(text, "arxiv:").unwrap_or(text).trim_start());
	}

	/// Reads a SciX bibcode: 19 characters that start with a year, as in `1974AJ.....79..819H`.
	///
	/// # Inputs
	/// - `text`: the bibcode, bare, after `bibcode:`, or as the address of its abstract page at SciX or ADS.
	///   A `&` may be written `%26`, or `\&` as in BibTeX.
	///
	/// # Output
	/// Returns the bibcode, or `None` when `text` is not one.
	pub fn parseBibcode(text: &str) -> Option<Self> {
		let text = text.trim();
		let bare = match _stripHost(text, &["scixplorer.org", "www.scixplorer.org", "ui.adsabs.harvard.edu", "adsabs.harvard.edu"]) {
			Some(path) => path.strip_prefix('#').unwrap_or(path).strip_prefix("abs/")?.split(['/', '?', '#']).next()?,
			None => stripPrefix(text, "bibcode:").unwrap_or(text).trim_start(),
		};
		let code = decodePercent(bare).replace('\\', "");
		let hasForm = code.len() == 19 && code.bytes().take(4).all(|b| b.is_ascii_digit()) && code.bytes().all(|b| b.is_ascii_alphanumeric() || b".&+-:'".contains(&b));
		return hasForm.then_some(Self::Bibcode(code));
	}

	/// Gives the arXiv identifier that a bibcode of an arXiv paper holds, as in `2012arXiv1207.7214A`.
	///
	/// # Output
	/// Returns the arXiv identifier, or `None` for anything else, and for a paper under the older scheme.
	pub fn getArxivOfBibcode(&self) -> Option<Self> {
		let Self::Bibcode(code) = self else { return None };
		let number = code.get(4 .. 18)?.strip_prefix("arXiv")?;
		if number.contains('.') {
			return _parseArxivNumber(number);
		}
		// A number of five digits leaves no room for the full stop.
		return _parseArxivNumber(&format!("{}.{}", number.get(.. 4)?, number.get(4 ..)?));
	}

	/// Whether two identifiers are of one kind and name one work.
	///
	/// The version of an arXiv identifier is not compared.
	///
	/// # Inputs
	/// - `other`: the other identifier.
	///
	/// # Output
	/// Returns `true` when they name one work.
	pub fn isSameWork(&self, other: &Self) -> bool {
		return match (self, other) {
			(Self::Arxiv { id: a, .. }, Self::Arxiv { id: b, .. }) => a == b,
			_ => self == other,
		};
	}

	/// Gives the name of the kind of identifier.
	///
	/// # Output
	/// Returns `"doi"`, `"arxiv"`, or `"bibcode"`.
	pub fn getKind(&self) -> &'static str {
		return match self {
			Self::Doi(_) => "doi",
			Self::Arxiv { .. } => "arxiv",
			Self::Bibcode(_) => "bibcode",
		};
	}
}


impl fmt::Display for WorkId {
	fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
		return match self {
			Self::Doi(text) | Self::Bibcode(text) => f.write_str(text),
			Self::Arxiv { id, version: None } => f.write_str(id),
			Self::Arxiv { id, version: Some(version) } => write!(f, "{id}v{version}"),
		};
	}
}


impl Entry {
	/// Collects the identifiers of this entry that name one work: those of its `doi`, `eprint`, and `adsurl` fields, and of `bibcode`.
	///
	/// A field whose text does not have the form of its identifier is passed over.
	///
	/// # Output
	/// Returns the identifiers, without repeats, in that order.
	pub fn getWorkIds(&self) -> Vec<WorkId> {
		let read = |identifier: &Identifier| match identifier.getScheme() {
			Scheme::Doi => WorkId::parseDoi(&identifier.getNormalised()),
			Scheme::Arxiv => WorkId::parseArxiv(identifier.getValue()),
			Scheme::Ads => WorkId::parseBibcode(identifier.getValue()),
			_ => None,
		};
		let bibcode = self.get("bibcode").and_then(|v| v.getTextValue()).and_then(WorkId::parseBibcode);
		let mut found: Vec<WorkId> = Vec::new();
		for id in self.identifiers().iter().filter_map(read).chain(bibcode) {
			if ! found.contains(&id) {
				found.push(id);
			}
		}
		return found;
	}
}


// --------------------------------------------------------------------------------------------- //
//                                            helpers                                            //
// --------------------------------------------------------------------------------------------- //


/// Removes `prefix` from the start of `text`, ignoring ASCII case.
///
/// # Inputs
/// - `text`: the text.
/// - `prefix`: the prefix, in ASCII.
///
/// # Output
/// Returns the rest, or `None` when `text` does not start with `prefix`.
fn stripPrefix<'a>(text: &'a str, prefix: &str) -> Option<&'a str> {
	let head = text.get(.. prefix.len())?;
	return head.eq_ignore_ascii_case(prefix).then(|| &text[prefix.len() ..]);
}


/// Removes the scheme and the host of a web address.
///
/// # Inputs
/// - `text`: the address, with or without `http://` or `https://`.
/// - `hosts`: the hosts to accept.
///
/// # Output
/// Returns what follows the `/` after the host, or `None` when `text` is not an address at one of `hosts`.
fn _stripHost<'a>(text: &'a str, hosts: &[&str]) -> Option<&'a str> {
	let rest = stripPrefix(text, "https://").or_else(|| stripPrefix(text, "http://")).unwrap_or(text);
	let (host, path) = rest.split_once('/')?;
	return hosts.iter().any(|h| h.eq_ignore_ascii_case(host)).then_some(path);
}


/// Replaces each `%XX` of `text` by its byte.
///
/// # Inputs
/// - `text`: the text to decode.
///
/// # Output
/// Returns the decoded text, or `text` itself when the result would not be UTF-8.
fn decodePercent(text: &str) -> String {
	let bytes = text.as_bytes();
	let mut out = Vec::with_capacity(bytes.len());
	let mut i = 0;
	while i < bytes.len() {
		let digit = |at: usize| bytes.get(at).and_then(|&b| char::from(b).to_digit(16));
		if bytes[i] == b'%'
			&& let (Some(high), Some(low)) = (digit(i + 1), digit(i + 2))
		{
			out.extend(u8::try_from(16 * high + low));
			i += 3;
		} else {
			out.push(bytes[i]);
			i += 1;
		}
	}
	return String::from_utf8(out).unwrap_or_else(|_| text.to_owned());
}


/// Reads an arXiv identifier without prefix.
///
/// # Inputs
/// - `text`: `YYMM.NNNN`, `YYMM.NNNNN`, `archive/YYMMNNN`, or `archive.XX/YYMMNNN`, possibly with a version such as `v2`.
///
/// # Output
/// Returns the identifier, or `None` when `text` has none of these forms.
fn _parseArxivNumber(text: &str) -> Option<WorkId> {
	let isNumber = |s: &str| ! s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
	let text = text.to_ascii_lowercase();
	let (bare, version) = match text.rsplit_once('v') {
		Some((head, v)) if isNumber(v) => (head, Some(v.parse().ok().filter(|&v| v > 0)?)),
		_ => (text.as_str(), None),
	};
	let isMonth = |s: &str| s.get(2 .. 4).is_some_and(|m| ("01" ..= "12").contains(&m));
	let id = if let Some((archive, number)) = bare.split_once('/') {
		let archive = archive.split('.').next().unwrap_or_default();
		let isArchive = ! archive.is_empty() && archive.bytes().all(|b| b.is_ascii_lowercase() || b == b'-');
		(isArchive && number.len() == 7 && isNumber(number) && isMonth(number)).then(|| format!("{archive}/{number}"))?
	} else {
		let (month, number) = bare.split_once('.')?;
		(month.len() == 4 && isNumber(month) && isMonth(month) && matches!(number.len(), 4 | 5) && isNumber(number)).then(|| bare.to_owned())?
	};
	return Some(WorkId::Arxiv { id, version });
}


// --------------------------------------------------------------------------------------------- //
//                                             tests                                             //
// --------------------------------------------------------------------------------------------- //


#[cfg(test)]
mod tests {
	use super::super::{CitationKey, EntryType};
	use super::*;

	/// Makes an arXiv identifier.
	fn makeArxiv(id: &str, version: Option<u32>) -> Option<WorkId> {
		return Some(WorkId::Arxiv { id: id.to_owned(), version });
	}

	#[test]
	fn formsOfOneDoiAreEqual() {
		let expected = Some(WorkId::Doi("10.1000/abc(1)".to_owned()));
		for text in ["10.1000/ABC(1)", " doi: 10.1000/abc(1) ", "DOI:https://doi.org/10.1000/abc(1)", "http://dx.doi.org/10.1000/ABC%281%29", "https://www.doi.org/10.1000/abc(1)", "doi.org/10.1000/abc(1)", "https://doi.org/10.1000/abc(1)?x=1", r"10.1000/abc\(1\)"] {
			assert_eq!(WorkId::parse(text), expected, "{text}");
		}
		for text in ["", "10.1000", "10.1000/", "10./x", "11.1000/x", "10.1000/a b", "https://example.org/10.1000/x"] {
			assert_eq!(WorkId::parse(text), None, "{text}");
		}
	}

	#[test]
	fn formsOfOneArxivIdentifierAreEqual() {
		for text in ["1207.7214", "arXiv:1207.7214", "ARXIV: 1207.7214", "https://arxiv.org/abs/1207.7214", "http://www.arxiv.org/pdf/1207.7214.pdf", "arxiv.org/html/1207.7214", "10.48550/arXiv.1207.7214", "https://doi.org/10.48550/ARXIV.1207.7214"] {
			assert_eq!(WorkId::parse(text), makeArxiv("1207.7214", None), "{text}");
		}
		for text in ["1207.7214v2", "https://arxiv.org/pdf/1207.7214v2", "https://arxiv.org/abs/1207.7214v2#x"] {
			assert_eq!(WorkId::parse(text), makeArxiv("1207.7214", Some(2)), "{text}");
		}
		assert_eq!(WorkId::parse("hep-th/9711200v3"), makeArxiv("hep-th/9711200", Some(3)));
		assert_eq!(WorkId::parse("https://arxiv.org/abs/math.GT/0309136"), makeArxiv("math/0309136", None));
		for text in ["1213.0001", "1207.721", "1207.721455", "1207.7214v", "1207.7214v0", "hep-th/971120", "https://arxiv.org/list/hep-th"] {
			assert_eq!(WorkId::parse(text), None, "{text}");
		}
	}

	#[test]
	fn formsOfOneBibcodeAreEqual() {
		let expected = Some(WorkId::Bibcode("2015A&A...577A..42B".to_owned()));
		for text in ["2015A&A...577A..42B", "bibcode:2015A&A...577A..42B", "https://ui.adsabs.harvard.edu/abs/2015A%26A...577A..42B/abstract", "http://adsabs.harvard.edu/abs/2015A&A...577A..42B", "https://ui.adsabs.harvard.edu/#abs/2015A%26A...577A..42B/abstract", r"https://ui.adsabs.harvard.edu/abs/2015A\&A...577A..42B"] {
			assert_eq!(WorkId::parse(text), expected, "{text}");
		}
		for text in ["1974AJ.....79..819", "abcdAJ.....79..819H", "1974AJ....\"79..819H", "https://ui.adsabs.harvard.edu/search/q=star"] {
			assert_eq!(WorkId::parse(text), None, "{text}");
		}
	}

	#[test]
	fn bibcodesOfArxivPapersHoldTheIdentifier() {
		let read = |code: &str| WorkId::parseBibcode(code).unwrap().getArxivOfBibcode();
		assert_eq!(read("2012arXiv1207.7214A"), makeArxiv("1207.7214", None));
		assert_eq!(read("2015arXiv150100001S"), makeArxiv("1501.00001", None));
		assert_eq!(read("1974AJ.....79..819H"), None);
	}

	#[test]
	fn entriesGiveTheirIdentifiers() {
		let mut entry = Entry::new(CitationKey::new("k").unwrap(), EntryType::new("misc").unwrap());
		for (name, value) in [("doi", "https://doi.org/10.1000/X"), ("eprint", "arXiv:1207.7214v1"), ("adsurl", "http://adsabs.harvard.edu/abs/1974AJ.....79..819H"), ("bibcode", "1974AJ.....79..819H")] {
			entry.add(name, value).unwrap();
		}
		let found: Vec<String> = entry.getWorkIds().iter().map(ToString::to_string).collect();
		assert_eq!(found, ["10.1000/x", "1207.7214v1", "1974AJ.....79..819H"]);
		entry.set("archiveprefix", "HAL").unwrap();
		assert_eq!(entry.getWorkIds().len(), 2);
	}
}


// --------------------------------------------------------------------------------------------- //
