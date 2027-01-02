//! Tests of `src/arxiv.rs` that need its private items: a child module of it, compiled with the crate.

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


// --------------------------------------------------------------------------------------------- //
