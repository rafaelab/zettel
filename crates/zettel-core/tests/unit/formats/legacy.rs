//! Tests of `src/formats/legacy.rs` that need its private items: a child module of it, compiled with the crate.

use std::collections::BTreeSet;

use super::super::json::{parse, render};
use super::*;
use crate::Diagnostic;
use crate::names::parseName;
use crate::{LossPolicy, MacroMode, ParseOptions, Parsed, Profile, RenderOptions};


// --------------------------------------------------------------------------------------------- //
//                                            helpers                                            //
// --------------------------------------------------------------------------------------------- //


const legacyInput: &str = r#"[
	{
		"key": "ligo2017a",
		"type": "article",
		"fields": {
			"collaboration": [
				"LIGO Scientific Collaboration",
				"Virgo Collaboration"
			],
			"author": [
				"Abbott, B. P.",
				"others"
			],
			"title": "Über die Krümmung",
			"year": "2017"
		}
	}
]
"#;

/// Reads `text` with default options, panicking on failure.
///
/// # Inputs
/// - `text`: the JSON document.
///
/// # Output
/// Returns the bibliography.
fn read(text: &str) -> Bibliography {
	return parse(text.as_bytes(), &ParseOptions::default()).unwrap().value;
}

/// Builds the render options for the Zettel.jl layout, with the other options at their defaults.
///
/// # Output
/// Returns the options.
fn makeLegacyOptions() -> RenderOptions {
	return RenderOptions { profile: Profile::ZettelJl2, ..RenderOptions::default() };
}

/// Builds a personal name from its parts, panicking when the parts are invalid.
///
/// # Inputs
/// - `family`: the family name.
/// - `given`: the given names, if any.
/// - `prefix`: the prefix, if any.
/// - `suffix`: the suffix, if any.
///
/// # Output
/// Returns the person.
fn makePerson(family: &str, given: Option<&str>, prefix: Option<&str>, suffix: Option<&str>) -> Person {
	return Person::buildPersonal(family, given.map(str::to_owned), prefix.map(str::to_owned), suffix.map(str::to_owned)).unwrap();
}

/// Parses `text` as one BibTeX name, panicking on failure.
///
/// # Inputs
/// - `text`: the name as written.
///
/// # Output
/// Returns the person.
fn makeName(text: &str) -> Person {
	return parseName(text, false).unwrap();
}

/// Reads `text` permissively, panicking on failure.
///
/// # Inputs
/// - `text`: the JSON document.
///
/// # Output
/// Returns the bibliography with its diagnostics.
fn readPermissively(text: &str) -> Parsed<Bibliography> {
	let options = ParseOptions { permissive: true, ..ParseOptions::default() };
	return parse(text.as_bytes(), &options).unwrap();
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

/// Returns the `author` name list of the first entry, panicking when it is not one.
///
/// # Inputs
/// - `bibliography`: the bibliography to read.
///
/// # Output
/// Returns the name list.
fn getAuthors(bibliography: &Bibliography) -> &NameList {
	return match bibliography.getEntries()[0].get("author") {
		Some(FieldValue::Names(list)) => list,
		other => panic!("{other:?}"),
	};
}

/// Builds a Zettel.jl document with one entry whose `author` is `authors`.
///
/// # Inputs
/// - `authors`: the JSON value of the `author` field.
///
/// # Output
/// Returns the JSON document.
fn makeDocumentWithAuthors(authors: &str) -> String {
	return format!(r#"[{{"key": "a", "type": "misc", "fields": {{"author": {authors}}}}}]"#);
}


// --------------------------------------------------------------------------------------------- //
//                                            reading                                            //
// --------------------------------------------------------------------------------------------- //


#[test]
fn singleEntryAndNameLine() {
	let text = r#"{"key": "a", "type": "misc",
            "fields": {"author": "Doe, J. and {Barnes and Noble} AND others", "editor": ""}}"#;
	let bibliography = read(text);
	let entry = &bibliography.getEntries()[0];
	let expected = NameList::new(vec![makePerson("Doe", Some("J."), None, None), Person::buildLiteral("Barnes and Noble").unwrap()], true);
	assert_eq!(entry.get("author"), Some(&expected.into()));
	assert_eq!(entry.get("editor"), Some(&NameList::default().into()));
}

#[test]
fn namesAreReportedWhenAmbiguous() {
	let text = r#"[{"key": "a", "type": "misc",
            "fields": {"author": ["Jane Roe"]}}]"#;
	let parsed = parse(text.as_bytes(), &ParseOptions::default()).unwrap();
	assert_eq!(parsed.diagnostics[0].getCode(), "name.ambiguous");
	assert_eq!(parsed.diagnostics[0].getEntry(), Some("a"));
}

#[test]
fn collaborationsAreReadWholeAndWrittenWithoutBraces() {
	let text = makeDocumentWithAuthors(r#"["CMS Collaboration", "The Telescope Array"]"#);
	let parsed = parse(text.as_bytes(), &ParseOptions::default()).unwrap();
	assert_eq!(getCodes(&parsed.diagnostics), Vec::<&str>::new());
	assert_eq!(getAuthors(&parsed.value).getNames(), [Person::buildLiteral("CMS Collaboration").unwrap(), Person::buildLiteral("The Telescope Array").unwrap()]);
	let out = render(&parsed.value, &makeLegacyOptions()).unwrap().value;
	let out = String::from_utf8(out).unwrap();
	assert!(out.contains(r#""CMS Collaboration""#) && out.contains(r#""The Telescope Array""#), "{out}");
}

#[test]
fn arrayItemWithAndIsOneLiteralName() {
	for item in ["Barnes and Noble", "and Sons", "Smith AND"] {
		let text = makeDocumentWithAuthors(&format!(r#"["{item}"]"#));
		let parsed = parse(text.as_bytes(), &ParseOptions::default()).unwrap();
		assert_eq!(getCodes(&parsed.diagnostics), ["name.separatorInItem"]);
		assert_eq!(getAuthors(&parsed.value).getNames(), [Person::buildLiteral(item).unwrap()]);
		let out = render(&parsed.value, &makeLegacyOptions()).unwrap().value;
		let out = String::from_utf8(out).unwrap();
		assert!(out.contains(&format!("\"{{{item}}}\"")), "{out}");
	}
}

#[test]
fn permissiveReadingRepairsKeysAndEmptyNames() {
	let text = r#"[{"key": "a b,{c}", "type": "misc", "fields": {"author": [", John"]}},
            {"key": "", "type": "misc", "fields": {"author": "Doe, J. and , John"}},
            {"key": "c", "type": "misc", "fields": {"author":
                [{"family": "", "given": "John"}, {"literal": " "}]}}]"#;
	assert!(parse(text.as_bytes(), &ParseOptions::default()).is_err());
	let parsed = readPermissively(text);
	let entries = parsed.value.getEntries();
	let keys: Vec<_> = entries.iter().map(|e| e.getKey().getStr()).collect();
	assert_eq!(keys, ["a_b__c_", "entry1", "c"]);
	let john = Person::buildLiteral(", John").unwrap();
	assert_eq!(getAuthors(&parsed.value).getNames(), std::slice::from_ref(&john));
	let expected = NameList::new(vec![john], false);
	assert_eq!(entries[2].get("author"), Some(&expected.into()));
	for code in ["model.invalidKey", "model.emptyName"] {
		assert!(getCodes(&parsed.diagnostics).contains(&code), "{code}");
	}
	let out = render(&parsed.value, &makeLegacyOptions()).unwrap().value;
	assert_eq!(read(std::str::from_utf8(&out).unwrap()), parsed.value);
}

#[test]
fn permissiveReadingRepairsTypesAndFieldNames() {
	let text = r#"[{"key": "a", "type": "my type", "fields":
                {"a b": "1", "a_b": "2", "A=B": "3", "": "4", "author ": "Doe, J.",
                 "j": {"concat": [{"macro": "x y"}]}}},
            {"key": "b", "type": "String", "fields": {}},
            {"key": "c", "type": "", "fields": {}}]"#;
	assert!(parse(text.as_bytes(), &ParseOptions::default()).is_err());
	let parsed = readPermissively(text);
	let entries = parsed.value.getEntries();
	let kinds: Vec<_> = entries.iter().map(|e| e.getEntryType().getStr()).collect();
	assert_eq!(kinds, ["my_type", "String_", "misc"]);
	let fields: Vec<_> = entries[0].getFields().iter().map(|(n, _)| n).collect();
	assert_eq!(fields, ["a_b_2", "a_b", "a_b_3", "field", "author", "j"]);
	assert_eq!(getAuthors(&parsed.value).getNames(), [makeName("Doe, J.")]);
	for code in ["model.invalidEntryType", "model.emptyEntryType", "model.invalidFieldName", "model.emptyFieldName", "model.invalidMacroName"] {
		assert!(getCodes(&parsed.diagnostics).contains(&code), "{code}");
	}
	let out = render(&parsed.value, &RenderOptions::default()).unwrap();
	let again = parse(&out.value, &ParseOptions::default()).unwrap();
	assert_eq!(again.value, parsed.value);
}

#[test]
fn permissiveReadingKeepsAPersonMarkedOthers() {
	let text = makeDocumentWithAuthors(r#"[{"others": true, "family": "Doe"}]"#);
	assert!(parse(text.as_bytes(), &ParseOptions::default()).is_err());
	let parsed = readPermissively(&text);
	assert_eq!(getCodes(&parsed.diagnostics), ["schema.unknownMember"]);
	let doe = makePerson("Doe", None, None, None);
	assert_eq!(getAuthors(&parsed.value).getNames(), [doe]);
}


// --------------------------------------------------------------------------------------------- //
//                                            writing                                            //
// --------------------------------------------------------------------------------------------- //


#[test]
fn zettelJlOutputIsReproducedByteForByte() {
	let out = render(&read(legacyInput), &makeLegacyOptions()).unwrap();
	assert_eq!(String::from_utf8(out.value).unwrap(), legacyInput);
}

#[test]
fn namesOutsideTheZettelJlFieldsAreWrittenAsOneString() {
	let text = r#"{"schemaVersion": 1, "nameFields": ["advisor"],
            "entries": [{"key": "a", "type": "misc", "fields":
            {"Author": [{"family": "Doe", "given": "J."}, {"others": true}],
             "advisor": [{"literal": "Barnes and Noble"}],
             "editor": [{"family": "Roe"}]}}]}"#;
	let options = ParseOptions { nameFields: ["author", "editor", "advisor"].into_iter().collect(), ..ParseOptions::default() };
	let bibliography = parse(text.as_bytes(), &options).unwrap().value;
	let out = render(&bibliography, &makeLegacyOptions()).unwrap().value;
	let out = String::from_utf8(out).unwrap();
	assert!(out.contains("\"author\": [\n"), "{out}");
	assert!(out.contains(r#""advisor": "{Barnes and Noble}""#), "{out}");
	assert!(out.contains("\"editor\": [\n"), "{out}");
	assert_eq!(parse(out.as_bytes(), &options).unwrap().value, bibliography);
}

#[test]
fn repeatedKeysAreNeverWritten() {
	let text = r#"[{"key": "a", "type": "misc", "fields": {}},
                       {"key": "a", "type": "misc", "fields": {}}]"#;
	let options = RenderOptions { allowLoss: LossPolicy::AllowAll, ..makeLegacyOptions() };
	let failure = render(&read(text), &options).unwrap_err();
	assert_eq!(getCodes(&failure.diagnostics), ["convert.duplicateKey"]);
}

#[test]
fn lossesBlockUnlessAllowed() {
	let text = r#"{"schemaVersion": 1,
            "strings": [{"name": "jn", "value": "J"}], "comments": ["c"],
            "entries": [{"key": "a", "type": "misc", "extensions": {"x": 1},
                "fields": {"journal": {"concat": [{"macro": "jn"}]},
                           "author": [{"prefix": "Van", "family": "X", "given": "Y"}]}}]}"#;
	let bibliography = read(text);
	let failure = render(&bibliography, &makeLegacyOptions()).unwrap_err();
	let codes: BTreeSet<_> = failure.diagnostics.iter().map(Diagnostic::getCode).collect();
	let expected = ["convert.lossComments", "convert.lossExtensions", "convert.lossMacros", "convert.lossName"];
	assert_eq!(codes, BTreeSet::from(expected));

	let options = RenderOptions { allowLoss: LossPolicy::AllowAll, macros: MacroMode::Expand, ..makeLegacyOptions() };
	let out = render(&bibliography, &options).unwrap();
	let out = String::from_utf8(out.value).unwrap();
	assert!(out.contains("\"journal\": \"J\""), "{out}");
	assert!(out.contains("\"Van X, Y\""), "{out}");
}


// --------------------------------------------------------------------------------------------- //


// --------------------------------------------------------------------------------------------- //
