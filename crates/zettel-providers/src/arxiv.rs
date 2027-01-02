//! The arXiv API, which answers with an Atom feed (<https://info.arxiv.org/help/api/user-manual.html>).
//!
//! The feed is read by a small reader of its own, which knows elements, attributes, character references, comments, and `CDATA`.
//! It refuses a document type declaration, so that no entity can be defined.

use zettel_core::{Parsed, Severity, WorkId};

use crate::record::{Draft, Report, buildLiteral, decodeReferences, getProse, splitName};
use crate::{LookupError, Record, Source};


// --------------------------------------------------------------------------------------------- //
//
/// How deep the elements of a feed may be nested.
const maxDepth: usize = 32;


// --------------------------------------------------------------------------------------------- //
//                                            records                                            //
// --------------------------------------------------------------------------------------------- //


/// Reads a feed with the paper asked for.
///
/// The entry is a `misc`, as in the BibTeX that arXiv gives.
/// Its year is that of the first version, which the identifier belongs to.
/// Its `eprint` holds a version only if one was asked for.
///
/// # Inputs
/// - `asked`: the identifier asked for.
/// - `body`: the bytes of the feed.
///
/// # Output
/// Returns the record and its diagnostics.
///
/// # Errors
/// Returns [`LookupError::NotFound`] for a feed without an entry, [`LookupError::Refused`] for an error that the service reports as an entry, and [`LookupError::InvalidFeed`] for anything that is not a feed.
pub(crate) fn parse(asked: &WorkId, body: &[u8]) -> Result<Parsed<Record>, LookupError> {
	let text = std::str::from_utf8(body).map_err(|_| LookupError::InvalidFeed("it is not UTF-8"))?;
	let feed = _parseXml(text).map_err(LookupError::InvalidFeed)?;
	if feed.name != "feed" {
		return Err(LookupError::InvalidFeed("it has no element `feed`"));
	}
	let Some(paper) = feed.find("entry") else {
		return Err(LookupError::NotFound(Source::Arxiv, asked.clone()));
	};
	let address = paper.getText("id").unwrap_or_default();
	if address.contains("/api/errors") {
		return Err(LookupError::Refused(paper.getText("summary").unwrap_or_else(|| "no reason is given".to_owned())));
	}
	let Some(found) = WorkId::parseArxiv(&address) else {
		return Err(LookupError::InvalidFeed("the entry has no arXiv identifier"));
	};

	let mut draft = Draft::new("misc", Report::default());
	let mut authors = Vec::new();
	for name in paper.children.iter().filter(|e| e.name == "author").filter_map(|e| e.getText("name")) {
		authors.extend(splitName(&name, "author").or_else(|| buildLiteral(name, "author", &mut draft.report)));
	}
	if ! authors.is_empty() {
		draft.report.add(Severity::Info, "provider.parsedName", "author", "arXiv gives each name in one piece: they were split by the rules of BibTeX");
	}
	draft.addPeople("author", authors);

	let title = paper.getText("title").map(Into::into);
	let title = getProse(title.as_ref(), "title", &mut draft.report);
	draft.addText("title", title);
	draft.addText("year", paper.getText("published").and_then(|date| date.get(.. 4).filter(|y| y.bytes().all(|b| b.is_ascii_digit())).map(str::to_owned)));
	draft.addText("doi", paper.getText("arxiv:doi"));
	let WorkId::Arxiv { id, .. } = &found else { return Err(LookupError::InvalidFeed("the entry has no arXiv identifier")) };
	let isVersioned = matches!(asked, WorkId::Arxiv { version: Some(_), .. });
	draft.addText("eprint", Some(if isVersioned { found.to_string() } else { id.clone() }));
	draft.addText("archiveprefix", Some("arXiv".to_owned()));
	draft.addText("primaryclass", paper.find("arxiv:primary_category").and_then(|e| e.getAttribute("term")));
	if let Some(reference) = paper.getText("arxiv:journal_ref") {
		draft.report.add(Severity::Info, "provider.dropped", "journal", format!("the journal reference {reference:?} is not split into fields: the DOI of the article gives them"));
	}

	let parsed = draft.finishWith(&["title", "year"]).map_err(LookupError::Provider)?;
	return Ok(Parsed { value: Record { entry: parsed.value, aliases: vec![found] }, diagnostics: parsed.diagnostics });
}


// --------------------------------------------------------------------------------------------- //
//                                              XML                                              //
// --------------------------------------------------------------------------------------------- //


/// An element of a feed.
///
/// # Fields
/// - `name`: its name, with the prefix as written.
/// - `attributes`: the text between the name and the end of the tag.
/// - `text`: its own text, decoded.
/// - `children`: the elements in it, in order.
#[derive(Debug, Default)]
struct Element {
	name: String,
	attributes: String,
	text: String,
	children: Vec<Element>,
}


impl Element {
	/// Finds the first child called `name`.
	///
	/// # Inputs
	/// - `name`: the name, with its prefix.
	///
	/// # Output
	/// Returns the child, if there is one.
	fn find(&self, name: &str) -> Option<&Self> {
		return self.children.iter().find(|e| e.name == name);
	}

	/// Gets the text of the first child called `name`, with its white space compressed.
	///
	/// # Inputs
	/// - `name`: the name, with its prefix.
	///
	/// # Output
	/// Returns the text, or `None` when there is no such child or it is blank.
	fn getText(&self, name: &str) -> Option<String> {
		let text = self.find(name)?.text.split_whitespace().collect::<Vec<_>>().join(" ");
		return (! text.is_empty()).then_some(text);
	}

	/// Gets the value of an attribute.
	///
	/// # Inputs
	/// - `name`: the name of the attribute.
	///
	/// # Output
	/// Returns the decoded value, or `None` when there is no such attribute.
	fn getAttribute(&self, name: &str) -> Option<String> {
		let mut rest = self.attributes.as_str();
		while let Some((key, after)) = rest.split_once('=') {
			let after = after.trim_start();
			let quote = after.chars().next().filter(|c| matches!(c, '"' | '\''))?;
			let (value, next) = after[1 ..].split_once(quote)?;
			if key.trim() == name {
				return Some(decodeReferences(value));
			}
			rest = next;
		}
		return None;
	}
}


/// Reads an XML document.
///
/// # Inputs
/// - `text`: the document.
///
/// # Output
/// Returns its root element.
///
/// # Errors
/// Returns what is wrong, for a document that is not well formed, is nested too deeply, or declares a document type.
fn _parseXml(text: &str) -> Result<Element, &'static str> {
	// The first holds the root once it is closed.
	let mut open = vec![Element::default()];
	let mut rest = text.trim_start_matches('\u{feff}');
	while let Some(start) = rest.find('<') {
		let last = open.len() - 1;
		open[last].text.push_str(&decodeReferences(&rest[.. start]));
		rest = &rest[start ..];

		if let Some(after) = rest.strip_prefix("<!--") {
			rest = after.split_once("-->").ok_or("a comment is not closed")?.1;
		} else if let Some(after) = rest.strip_prefix("<![CDATA[") {
			let (data, next) = after.split_once("]]>").ok_or("a CDATA section is not closed")?;
			open[last].text.push_str(data);
			rest = next;
		} else if let Some(after) = rest.strip_prefix("<?") {
			rest = after.split_once("?>").ok_or("an instruction is not closed")?.1;
		} else if rest.starts_with("<!") {
			return Err("it declares a document type");
		} else if let Some(after) = rest.strip_prefix("</") {
			let (name, next) = after.split_once('>').ok_or("a tag is not closed")?;
			if last == 0 || open[last].name != name.trim_end() {
				return Err("the tags do not match");
			}
			let element = open.remove(last);
			open[last - 1].children.push(element);
			rest = next;
		} else {
			let end = _findTagEnd(rest).ok_or("a tag is not closed")?;
			let inside = &rest[1 .. end];
			let (inside, isEmpty) = inside.strip_suffix('/').map_or((inside, false), |inside| (inside, true));
			let (name, attributes) = inside.split_once(char::is_whitespace).unwrap_or((inside, ""));
			let element = Element { name: name.to_owned(), attributes: attributes.to_owned(), ..Element::default() };
			if isEmpty {
				open[last].children.push(element);
			} else if open.len() > maxDepth {
				return Err("its elements are nested too deeply");
			} else {
				open.push(element);
			}
			rest = &rest[end + 1 ..];
		}
	}
	let (Some(mut document), true) = (open.pop(), open.is_empty()) else {
		return Err("an element is not closed");
	};
	return if document.children.len() == 1 { Ok(document.children.remove(0)) } else { Err("it has no single root element") };
}


/// Finds the `>` that ends the tag at the start of `text`, which may hold others in quotes.
///
/// # Inputs
/// - `text`: the text, which starts with `<`.
///
/// # Output
/// Returns the offset of the `>`, or `None` when the tag does not end.
fn _findTagEnd(text: &str) -> Option<usize> {
	let mut quote = None;
	for (i, c) in text.char_indices() {
		match (quote, c) {
			(None, '>') => return Some(i),
			(None, '"' | '\'') => quote = Some(c),
			(Some(q), _) if q == c => quote = None,
			_ => {}
		}
	}
	return None;
}


// --------------------------------------------------------------------------------------------- //
//                                             tests                                             //
// --------------------------------------------------------------------------------------------- //


#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn xmlIsRead() {
		let root = _parseXml("<?xml version='1.0'?><!-- <x> --><a b='1>2' c = \"&amp;\"> t&lt;<d/><![CDATA[<e>]]><d f=''>u</d></a>\n").unwrap();
		assert_eq!((root.name.as_str(), root.text.as_str(), root.children.len()), ("a", " t<<e>", 2));
		assert_eq!((root.getAttribute("b").as_deref(), root.getAttribute("c").as_deref(), root.getAttribute("d")), (Some("1>2"), Some("&"), None));
		assert_eq!(root.children[1].text, "u");
	}

	#[test]
	fn whatIsNotWellFormedIsRefused() {
		let deep = "<a>".repeat(100);
		for text in ["", "text", "<a>", "<a></b>", "</a>", "<a", "<a b='>", "<!DOCTYPE a [<!ENTITY x 'y'>]><a>&x;</a>", "<a/><b/>", "<!-- ", "<a><![CDATA[</a>", &deep] {
			assert!(_parseXml(text).is_err(), "{text:.40}");
		}
	}
}


// --------------------------------------------------------------------------------------------- //
