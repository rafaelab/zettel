//! Tests of `src/model/workId.rs` that need its private items: a child module of it, compiled with the crate.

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


// --------------------------------------------------------------------------------------------- //
