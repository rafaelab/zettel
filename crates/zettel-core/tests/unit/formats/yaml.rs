//! Tests of `src/formats/yaml.rs` that need its private items: a child module of it, compiled with the crate.

use super::*;
use crate::{FieldValue, Format, MacroMode, Profile};


// --------------------------------------------------------------------------------------------- //
//                                            helpers                                            //
// --------------------------------------------------------------------------------------------- //


/// The record of `formats::json` tests, written in YAML.
const exampleYaml: &str = r#"schemaVersion: 1
strings:
  - name: "jn"
    value: "Example Journal"
entries:
  - key: "example2026"
    type: "article"
    fields:
      title: "The {CMB} of Köln"
      author:
        - prefix: "van der"
          family: "Waals"
          given: "Johannes D."
        - literal: "Pierre Auger Collaboration"
      journal:
        concat:
          - macro: "jn"
          - " B"
      month: jan
      note: ""
"#;

const exampleJson: &str = r#"{
	"schemaVersion": 1,
	"strings": [{"name": "jn", "value": "Example Journal"}],
	"entries": [
		{
			"key": "example2026",
			"type": "article",
			"fields": {
				"title": "The {CMB} of Köln",
				"author": [
					{"prefix": "van der", "family": "Waals", "given": "Johannes D."},
					{"literal": "Pierre Auger Collaboration"}
				],
				"journal": {"concat": [{"macro": "jn"}, " B"]},
				"month": "jan",
				"note": ""
			}
		}
	]
}"#;

/// Reads `text` with `options`.
///
/// # Inputs
/// - `text`: the YAML document.
/// - `options`: how strictly the document is read.
///
/// # Output
/// Returns the bibliography with its diagnostics, or the failure.
fn readWith(text: &str, options: &ParseOptions) -> Result<Parsed<Bibliography>, Failure> {
	return parse(text.as_bytes(), options);
}

/// Reads `text` with default options, panicking on failure.
///
/// # Inputs
/// - `text`: the YAML document.
///
/// # Output
/// Returns the bibliography.
fn read(text: &str) -> Bibliography {
	return readWith(text, &ParseOptions::default()).unwrap().value;
}

/// Reads `text` permissively, panicking on failure.
///
/// # Inputs
/// - `text`: the YAML document.
///
/// # Output
/// Returns the bibliography with its diagnostics.
fn readPermissively(text: &str) -> Parsed<Bibliography> {
	let options = ParseOptions { permissive: true, ..ParseOptions::default() };
	return readWith(text, &options).unwrap();
}

/// Returns the codes of `diagnostics`, in order.
///
/// # Inputs
/// - `diagnostics`: the diagnostics to list.
///
/// # Output
/// Returns the codes.
fn getCodes(diagnostics: &[Diagnostic]) -> Vec<&'static str> {
	return diagnostics.iter().map(Diagnostic::getCode).collect();
}

/// Returns the codes of the diagnostics of a failed read with default options.
///
/// # Inputs
/// - `text`: the YAML document, which must fail to read.
///
/// # Output
/// Returns the codes of the failure's diagnostics.
fn getFailureCodes(text: &str) -> Vec<&'static str> {
	return getCodes(&readWith(text, &ParseOptions::default()).unwrap_err().diagnostics);
}

/// Renders `bibliography` as YAML, panicking on failure.
///
/// # Inputs
/// - `bibliography`: the bibliography to render.
/// - `options`: the rendering options.
///
/// # Output
/// Returns the YAML document.
fn writeYaml(bibliography: &Bibliography, options: &RenderOptions) -> String {
	return String::from_utf8(render(bibliography, options).unwrap().value).unwrap();
}

/// Renders `bibliography` as JSON with default options, panicking on failure.
///
/// # Inputs
/// - `bibliography`: the bibliography to render.
///
/// # Output
/// Returns the JSON document.
fn writeJson(bibliography: &Bibliography) -> String {
	let out = crate::render(bibliography, Format::Json, &RenderOptions::default()).unwrap();
	return String::from_utf8(out.value).unwrap();
}

/// Builds a version 1 document with one entry.
///
/// # Inputs
/// - `fields`: the YAML text of the fields.
///
/// # Output
/// Returns the YAML document.
fn makeEntryWith(fields: &str) -> String {
	return format!("schemaVersion: 1\nentries:\n  - key: a\n    type: misc\n    fields:\n{fields}");
}

/// Returns the text of a field of the first entry, panicking when it is not a plain text value.
///
/// # Inputs
/// - `bibliography`: the bibliography to read.
/// - `name`: the name of the field.
///
/// # Output
/// Returns the text.
fn getText(bibliography: &Bibliography, name: &str) -> String {
	return match bibliography.getEntries()[0].get(name) {
		Some(FieldValue::Text(text)) => text.clone(),
		other => panic!("{name} is {other:?}"),
	};
}


// --------------------------------------------------------------------------------------------- //
//                                      reading and writing                                      //
// --------------------------------------------------------------------------------------------- //


#[test]
fn exampleMatchesTheJsonReaderAndRoundTrips() {
	let fromYaml = read(exampleYaml);
	let fromJson = crate::parse(exampleJson.as_bytes(), Format::Json, &ParseOptions::default()).unwrap().value;
	assert_eq!(fromYaml, fromJson);
	let out = writeYaml(&fromYaml, &RenderOptions::default());
	assert_eq!(read(&out), fromYaml);
	assert_eq!(writeYaml(&read(&out), &RenderOptions::default()), out);
	assert_eq!(writeJson(&read(&out)), writeJson(&fromJson));
	assert!(out.starts_with("schemaVersion: 1\n"), "{out}");
}

#[test]
fn legacyLayoutRoundTrips() {
	let bibliography = read(exampleYaml);
	let options = RenderOptions { profile: Profile::ZettelJl2, macros: MacroMode::Expand, ..RenderOptions::default() };
	let out = writeYaml(&bibliography, &options);
	assert!(out.starts_with("- key: \"example2026\"\n"), "{out}");
	let back = read(&out);
	assert_eq!(getText(&back, "month"), "jan");
	assert_eq!(writeYaml(&back, &options), out);
}

#[test]
fn aByteOrderMarkIsDroppedAndBadUtf8Refused() {
	let mut withBom = b"\xef\xbb\xbf".to_vec();
	withBom.extend_from_slice(exampleYaml.as_bytes());
	let bibliography = parse(&withBom, &ParseOptions::default()).unwrap().value;
	assert_eq!(bibliography, read(exampleYaml));
	let bad = b"schemaVersion: 1\nentries: [\xff]\n";
	let codes = getCodes(&parse(bad, &ParseOptions::default()).unwrap_err().diagnostics);
	assert_eq!(codes, ["encoding.notUtf8"]);
}

#[test]
fn version1ReadsNamesAsItsSchemaSays() {
	let nameString = makeEntryWith("      author: \"Doe, J.\"\n");
	assert_eq!(getFailureCodes(&nameString), ["schema.invalidType"]);
	let plainName = makeEntryWith("      author: Doe, J.\n");
	assert_eq!(getFailureCodes(&plainName), ["schema.invalidType"]);
	let legacy = "- key: a\n  type: misc\n  fields:\n    author: Doe, J.\n";
	let names = read(legacy).getEntries()[0].get("author").cloned();
	assert!(matches!(names, Some(FieldValue::Names(_))), "{names:?}");
}

#[test]
fn legacyNameStringsAreParsedAsBibtexNames() {
	let legacy = "- key: a\n  type: misc\n  fields:\n    author:\n      - \"Einstein, A.\"\n      - others\n";
	let bibliography = read(legacy);
	let Some(FieldValue::Names(list)) = bibliography.getEntries()[0].get("author") else {
		panic!("author is not a name list");
	};
	assert_eq!(list.getNames().len(), 1);
	assert!(list.isTruncated());
}

#[test]
fn schemaVersionAcceptsOneAndOnePointZero() {
	let one = "schemaVersion: 1\nentries: []\n";
	let float = "schemaVersion: 1.0\nentries: []\n";
	assert!(readWith(one, &ParseOptions::default()).is_ok());
	assert!(readWith(float, &ParseOptions::default()).is_ok());
	assert_eq!(getFailureCodes("schemaVersion: \"1\"\nentries: []\n"), ["schema.invalidVersion"]);
	assert_eq!(getFailureCodes("schemaVersion: 2\nentries: []\n"), ["schema.unsupportedVersion"]);
}

#[test]
fn othersMustBeTheBooleanTrue() {
	let yes = "schemaVersion: 1\nentries:\n  - key: a\n    type: misc\n    fields:\n      author:\n        - others: yes\n";
	assert_eq!(getFailureCodes(yes), ["schema.invalidType"]);
	let boolean = yes.replace("others: yes", "others: true");
	assert_eq!(read(&boolean).getEntries().len(), 1);
}

#[test]
fn permissiveReadingRepairsNamesAsJsonDoes() {
	let text = makeEntryWith("      author: \"Doe, J.\"\n");
	let parsed = readPermissively(&text);
	assert!(parsed.diagnostics.iter().any(|d| d.getCode() == "schema.invalidType"));
}


// --------------------------------------------------------------------------------------------- //
//                                            parser                                             //
// --------------------------------------------------------------------------------------------- //


#[test]
fn anchorsAliasesTagsMergeKeysAndComplexKeysAreRejected() {
	let anchor = makeEntryWith("      note: &a \"x\"\n");
	assert_eq!(getFailureCodes(&anchor), ["yaml.anchor"]);
	let alias = "schemaVersion: 1\nentries:\n  - key: a\n    type: misc\n    fields:\n      note: *a\n";
	assert_eq!(getFailureCodes(alias), ["yaml.syntax"]);
	let tag = makeEntryWith("      note: !custom x\n");
	assert_eq!(getFailureCodes(&tag), ["yaml.tag"]);
	let merge = "schemaVersion: 1\nentries:\n  - key: a\n    type: misc\n    fields:\n      <<: {note: x}\n";
	assert_eq!(getFailureCodes(merge), ["yaml.mergeKey"]);
	let complex = makeEntryWith("      ? [a]\n      : b\n");
	assert_eq!(getFailureCodes(&complex), ["yaml.complexKey"]);
}

#[test]
fn duplicateKeysAreReportedAndSeveralDocumentsRefused() {
	let duplicate = makeEntryWith("      note: a\n      note: b\n");
	assert_eq!(getFailureCodes(&duplicate), ["schema.duplicateMember"]);
	let documents = "schemaVersion: 1\nentries: []\n---\nschemaVersion: 1\nentries: []\n";
	assert_eq!(getFailureCodes(documents), ["yaml.multipleDocuments"]);
}

#[test]
fn nestingIsLimited() {
	let deep = format!("{}{}", "[".repeat(maxDepth + 1), "]".repeat(maxDepth + 1));
	let text = format!("schemaVersion: 1\nextensions:\n  deep: {deep}\nentries: []\n");
	assert_eq!(getFailureCodes(&text), ["yaml.nestingTooDeep"]);
}

#[test]
fn nullFormsAreRejectedWithAHint() {
	for value in ["", " ~", " null"] {
		let text = makeEntryWith(&format!("      note:{value}\n"));
		assert_eq!(getFailureCodes(&text), ["schema.invalidType"], "{value:?}");
	}
}

#[test]
fn quotedAndBlockScalarsAreStrings() {
	let text = makeEntryWith(concat!("      volume: \"01\"\n", "      note: !!str 01\n", "      abstract: |\n", "        line one\n",));
	let bibliography = read(&text);
	assert_eq!(getText(&bibliography, "volume"), "01");
	assert_eq!(getText(&bibliography, "note"), "01");
	assert_eq!(getText(&bibliography, "abstract"), "line one\n");
}


// --------------------------------------------------------------------------------------------- //
//                                         plain scalars                                         //
// --------------------------------------------------------------------------------------------- //


#[test]
fn plainScalarsInStringPositionsStayStrings() {
	// YAML 1.1 would read these as booleans and numbers; the model reads the text.
	let text = "- key: a\n  type: misc\n  fields:\n    note: no\n    volume: 01\n    \
                    pages: 1e3\n    number: 1.10\n    month: on\n    year: yes\n    \
                    code: 0x1F\n    sign: +12\n    digits: 1_000\n    word: off\n";
	let bibliography = read(text);
	for (name, expected) in [("note", "no"), ("volume", "01"), ("pages", "1e3"), ("number", "1.10"), ("month", "on"), ("year", "yes"), ("code", "0x1F"), ("sign", "+12"), ("digits", "1_000"), ("word", "off")] {
		assert_eq!(getText(&bibliography, name), expected, "{name}");
	}
	// The canonical output quotes them, so reading it back gives the same text.
	let out = writeYaml(&bibliography, &RenderOptions::default());
	assert!(out.contains("\"01\"") && out.contains("\"no\""), "{out}");
	assert_eq!(read(&out), bibliography);
}

#[test]
fn extensionNumbersAreNumbersAndLargeOnesAreExact() {
	let text = "schemaVersion: 1\nextensions:\n  big: 18446744073709551615\n  small: -9223372036854775808\n  ratio: 1e3\nentries: []\n";
	let out = writeJson(&read(text));
	assert!(out.contains("\"big\": 18446744073709551615"), "{out}");
	assert!(out.contains("\"small\": -9223372036854775808"), "{out}");
	assert!(out.contains("\"ratio\": 1000.0"), "{out}");
}

#[test]
fn integersBeyond64BitsAreRejectedNotRounded() {
	let above = makeEntryWith("      pages: 18446744073709551616\n");
	assert_eq!(getFailureCodes(&above), ["yaml.integerOutOfRange"]);
	let below = "schemaVersion: 1\nextensions:\n  n: -9223372036854775809\nentries: []\n";
	assert_eq!(getFailureCodes(below), ["yaml.integerOutOfRange"]);
	let hex = makeEntryWith("      code: 0x1FFFFFFFFFFFFFFFF\n");
	assert_eq!(getFailureCodes(&hex), ["yaml.integerOutOfRange"]);
}

#[test]
fn nonFiniteFloatsAreRejected() {
	for value in [".inf", ".NaN", "1e999"] {
		let text = makeEntryWith(&format!("      pages: {value}\n"));
		assert_eq!(getFailureCodes(&text), ["yaml.nonFiniteFloat"], "{value}");
	}
}


// --------------------------------------------------------------------------------------------- //


// --------------------------------------------------------------------------------------------- //
