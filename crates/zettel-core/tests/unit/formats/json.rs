//! Tests of `src/formats/json.rs` that need its private items: a child module of it, compiled with the crate.

use super::*;


// --------------------------------------------------------------------------------------------- //
//                                            helpers                                            //
// --------------------------------------------------------------------------------------------- //


const schemaText: &str = include_str!("../../../../../schemas/zettel-v1.schema.json");

/// The record of model.md section 2.2.
const exampleDocument: &str = r#"{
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

/// Renders `bibliography` as text, panicking on failure.
///
/// # Inputs
/// - `bibliography`: the bibliography to render.
/// - `options`: the rendering options.
///
/// # Output
/// Returns the rendered document.
fn write(bibliography: &Bibliography, options: &RenderOptions) -> String {
	return String::from_utf8(render(bibliography, options).unwrap().value).unwrap();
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
/// - `text`: the JSON document, which must fail to read.
///
/// # Output
/// Returns the codes of the failure's diagnostics.
fn getFailureCodes(text: &str) -> Vec<&'static str> {
	return getCodes(&parse(text.as_bytes(), &ParseOptions::default()).unwrap_err().diagnostics);
}

/// Checks whether `text` is valid against the version 1 JSON Schema.
///
/// # Inputs
/// - `text`: the JSON document.
///
/// # Output
/// Returns `true` when the schema accepts the document.
fn isValid(text: &str) -> bool {
	let schema = serde_json::from_str(schemaText).unwrap();
	let validator = jsonschema::validator_for(&schema).unwrap();
	return validator.is_valid(&serde_json::from_str(text).unwrap());
}

/// Builds a version 1 document with one entry, of type `misc`, whose fields are `fields`.
///
/// # Inputs
/// - `fields`: the JSON object of the fields.
///
/// # Output
/// Returns the JSON document.
fn makeEntryWith(fields: &str) -> String {
	return format!(r#"{{"schemaVersion": 1, "entries": [{{"key": "a", "type": "misc", "fields": {fields}}}]}}"#);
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

/// Asserts that the schema and the strict reader give the same verdict.
///
/// # Inputs
/// - `text`: the JSON document.
/// - `accepted`: whether both must accept it.
fn checkAgreement(text: &str, accepted: bool) {
	assert_eq!(isValid(text), accepted, "schema: {text}");
	let parsed = parse(text.as_bytes(), &ParseOptions::default());
	assert_eq!(parsed.is_ok(), accepted, "core: {text}: {parsed:?}");
}


// --------------------------------------------------------------------------------------------- //
//                                      reading and writing                                      //
// --------------------------------------------------------------------------------------------- //


#[test]
fn exampleRoundTripsToACanonicalFixedPoint() {
	let bibliography = read(exampleDocument);
	let out = write(&bibliography, &RenderOptions::default());
	assert!(isValid(&out), "{out}");
	assert_eq!(serde_json::from_str::<Value>(&out).unwrap(), serde_json::from_str::<Value>(exampleDocument).unwrap());
	assert_eq!(read(&out), bibliography);
	assert_eq!(write(&read(&out), &RenderOptions::default()), out);
	assert!(out.starts_with("{\n\t\"schemaVersion\": 1,\n\t\"strings\": [\n"));
	assert!(out.ends_with("}\n"));
}

#[test]
fn memberOrderIsKept() {
	let out = write(&read(&makeEntryWith(r#"{"year": "1", "Title": "t", "abc": ""}"#)), &RenderOptions::default());
	let [year, title, abc] = ["\"year\"", "\"title\"", "\"abc\""].map(|n| out.find(n).unwrap());
	assert!(year < title && title < abc, "{out}");
}

#[test]
fn wholeDocumentRoundTrips() {
	let text = r#"{
            "schemaVersion": 1,
            "preambles": ["\\newcommand{\\x}{}"],
            "comments": ["jabref-meta: x"],
            "entries": [{"key": "a", "type": "misc", "fields": {"editor": []},
                         "extensions": {"z": 1, "a": [null, 1.5, {"b": true}]}}],
            "extensions": {"zettel.provenance": "x"}
        }"#;
	let out = write(&read(text), &RenderOptions::default());
	assert!(isValid(&out), "{out}");
	assert_eq!(read(&out), read(text));
}

#[test]
fn requestedExpansionIsReported() {
	let options = RenderOptions { macros: MacroMode::Expand, ..RenderOptions::default() };
	let parsed = render(&read(exampleDocument), &options).unwrap();
	assert_eq!(getCodes(&parsed.diagnostics), ["convert.lossMacros"]);
	let out = String::from_utf8(parsed.value).unwrap();
	assert!(out.contains(r#""journal": "Example Journal B""#), "{out}");
	assert!(! out.contains("strings") && isValid(&out), "{out}");
}

#[test]
fn furtherNameFieldsAreListedAndReadBack() {
	let text = r#"{"schemaVersion": 1, "nameFields": ["advisor"], "entries": [
            {"key": "a", "type": "misc", "fields": {"Advisor": [{"family": "Doe"}]}}]}"#;
	assert!(isValid(text));
	let bibliography = read(text);
	assert!(matches!(bibliography.getEntries()[0].get("advisor"), Some(FieldValue::Names(_))));
	let out = write(&bibliography, &RenderOptions::default());
	assert!(out.contains("\"nameFields\": [\n\t\t\"advisor\"\n"), "{out}");
	assert!(isValid(&out), "{out}");
	assert_eq!(read(&out), bibliography);

	let standard = write(&read(exampleDocument), &RenderOptions::default());
	assert!(! standard.contains("nameFields"), "{standard}");
}

#[test]
fn textInANameFieldIsNotWritten() {
	let mut entry = Entry::new(CitationKey::new("a").unwrap(), EntryType::new("misc").unwrap());
	let none: NameFields = std::iter::empty::<&str>().collect();
	entry.addWith("author", "Doe, J.", &none).unwrap();
	let mut bibliography = Bibliography::new();
	bibliography.push(entry);
	let failed = render(&bibliography, &RenderOptions::default()).unwrap_err();
	assert_eq!(getCodes(&failed.diagnostics), ["convert.textInNameField"]);
}

#[test]
fn expandedMacrosOfANameFieldAreSplit() {
	let text = r#"{"schemaVersion": 1,
            "strings": [{"name": "d", "value": "Doe, J. and others"}],
            "entries": [{"key": "a", "type": "misc",
                "fields": {"author": {"concat": [{"macro": "d"}]}}}]}"#;
	let options = RenderOptions { macros: MacroMode::Expand, ..RenderOptions::default() };
	let out = write(&read(text), &options);
	assert!(isValid(&out), "{out}");
	read(&out);
}


// --------------------------------------------------------------------------------------------- //
//                                            reader                                             //
// --------------------------------------------------------------------------------------------- //


#[test]
fn integersAreConvertedOnlyOutsideStrictVersion1() {
	let versioned = makeEntryWith(r#"{"year": 2026}"#);
	assert_eq!(getFailureCodes(&versioned), ["schema.invalidType"]);
	let legacy = r#"[{"key": "a", "type": "misc", "fields": {"year": 2026}}]"#;
	let legacy = parse(legacy.as_bytes(), &ParseOptions::default()).unwrap();
	for parsed in [readPermissively(&versioned), legacy] {
		assert_eq!(getCodes(&parsed.diagnostics), ["schema.numberConverted"]);
		assert_eq!(parsed.value.getEntries()[0].get("year"), Some(&FieldValue::from("2026")));
	}
	for bad in ["2.5", "true", "null"] {
		let text = makeEntryWith(&format!(r#"{{"year": {bad}}}"#));
		assert_eq!(getFailureCodes(&text), ["schema.invalidType"], "{bad}");
	}
}

#[test]
fn integersBeyond64BitsAreRejected() {
	let big = "123456789012345678901234567890";
	for number in [big, "-9223372036854775809"] {
		let text = format!(r#"{{"schemaVersion": 1, "entries": [], "extensions": {{"x": {number}}}}}"#);
		assert_eq!(getFailureCodes(&text), ["json.integerOutOfRange"], "{number}");
	}
	let text = format!(
		r#"{{"schemaVersion": 1, "entries": [], "extensions":
                {{"a\"{big}": "{big}", "b": [18446744073709551615, -9223372036854775808, 1e30]}}}}"#
	);
	read(&text);
}

#[test]
fn invariantsAreChecked() {
	for (fields, code) in [(r#"{"a": "1", "a": "2"}"#, "schema.duplicateMember"), (r#"{"a": "1", "A": "2"}"#, "model.duplicateField"), (r#"{"title": []}"#, "model.unexpectedNames"), (r#"{"author": [{"others": true}, {"literal": "x"}]}"#, "name.othersNotLast"), (r#"{"note": {"concat": ["x"]}}"#, "model.noMacro"), (r#"{"author": [{"family": ""}]}"#, "model.emptyName")] {
		assert_eq!(getFailureCodes(&makeEntryWith(fields)), [code], "{fields}");
	}
	assert_eq!(getFailureCodes(r#"{"schemaVersion": 2, "entries": []}"#), ["schema.unsupportedVersion"]);
	assert_eq!(getFailureCodes(r#"{"entries": []}"#), ["schema.unknownShape"]);
	assert_eq!(getFailureCodes("[]\n[]"), ["json.syntax"]);
	assert_eq!(getCodes(&parse(b"[\xff]", &ParseOptions::default()).unwrap_err().diagnostics), ["encoding.notUtf8"]);
}

#[test]
fn duplicateKeysAreKeptAndReported() {
	let text = r#"[{"key": "a", "type": "misc", "fields": {}},
                       {"key": "a", "type": "misc", "fields": {}}]"#;
	let parsed = parse(text.as_bytes(), &ParseOptions::default()).unwrap();
	assert_eq!(parsed.value.getEntries().len(), 2);
	assert_eq!(getCodes(&parsed.diagnostics), ["model.duplicateKey"]);
}

#[test]
fn unknownMembersAreErrorsOrKept() {
	let text = r#"{"schemaVersion": 1, "feilds": 1, "entries": [{"key": "a", "type": "misc",
            "fields": {"author": [{"family": "Doe", "nick": "d"}]}, "x": [2]}]}"#;
	assert_eq!(getFailureCodes(text), ["schema.unknownMember"; 3]);
	let options = ParseOptions { permissive: true, ..ParseOptions::default() };
	let parsed = parse(text.as_bytes(), &options).unwrap();
	let entry = &parsed.value.getEntries()[0];
	assert_eq!(entry.getExtensions()[unknownDocument], serde_json::json!({"fields.author[0].nick": "d", "x": [2]}));
	assert_eq!(parsed.value.getExtensions()[unknownDocument], serde_json::json!({"feilds": 1}));
}

#[test]
fn schemaAndCoreAgree() {
	for version in ["1", "1.0"] {
		checkAgreement(&format!(r#"{{"schemaVersion": {version}, "entries": []}}"#), true);
	}
	for version in ["1.5", "2", "\"1\""] {
		checkAgreement(&format!(r#"{{"schemaVersion": {version}, "entries": []}}"#), false);
	}
	for (key, accepted) in [("a", true), ("a\\u0085b", false), ("a\\ufeffb", false), ("a\\u00a0b", false), ("a\\n", false)] {
		let text = format!(r#"{{"schemaVersion": 1, "entries": [{{"key": "{key}", "type": "misc", "fields": {{}}}}]}}"#);
		checkAgreement(&text, accepted);
	}
	for (fields, accepted) in [
		(r#"{"author": [{"literal": "\ufeff"}]}"#, true),
		(r#"{"author": [{"literal": " "}]}"#, false),
		(r#"{"author": [{"literal": "\u0085"}]}"#, false),
		(r#"{"author": [{"literal": "others"}]}"#, false),
		(r#"{"author": [{"family": "\t"}]}"#, false),
		(r#"{"author": [{"family": "others"}]}"#, false),
		(r#"{"author": [{"family": "others", "given": "J."}]}"#, true),
		(r#"{"editor": ["Doe, J.", "others"]}"#, false),
		(r#"{"AUTHOR": "Doe, J."}"#, false),
		(r#"{"author": " "}"#, false),
		(r#"{"author": ""}"#, true),
		(r#"{"author": {"concat": [{"macro": "x"}]}}"#, true),
		(r#"{"note": {"concat": ["x"]}}"#, false),
		(r#"{"title": []}"#, false),
		(r#"{"advisor": [{"literal": "x"}]}"#, false),
		(r#"{"year": 2026}"#, false),
		(r#"{"a b": ""}"#, false),
		(r#"{"a=b": ""}"#, false),
		(r#"{"a\"b": ""}"#, false),
		(r#"{"a#b": ""}"#, false),
		(r#"{"a{": ""}"#, false),
		(r#"{"a\u0085": ""}"#, false),
		(r#"{"1a": ""}"#, false),
		(r#"{"": ""}"#, false),
		(r#"{"string": "", "Körper-2": ""}"#, true),
		(r#"{"x": {"concat": [{"macro": "a,b"}]}}"#, false),
	] {
		checkAgreement(&makeEntryWith(fields), accepted);
	}
	for (kind, accepted) in [("dataset", true), ("comments", true), ("Comment", false), ("STRING", false), ("preamble", false), ("a b", false), ("a}", false), ("", false)] {
		let text = format!(r#"{{"schemaVersion": 1, "entries": [{{"key": "a", "type": "{kind}", "fields": {{}}}}]}}"#);
		checkAgreement(&text, accepted);
	}
	for (members, accepted) in [(r#""strings": [{"name": "a b", "value": ""}]"#, false), (r#""strings": [{"name": "a", "value": 1}]"#, false), (r#""nameFields": ["advisor"]"#, true), (r#""nameFields": ["a b"]"#, false), (r#""nameFields": "advisor""#, false)] {
		let text = format!(r#"{{"schemaVersion": 1, {members}, "entries": []}}"#);
		checkAgreement(&text, accepted);
	}
}

#[test]
fn macrosAreDefinedOnce() {
	let text = r#"{"schemaVersion": 1, "entries": [], "strings":
            [{"name": "j", "value": "First"}, {"name": "J", "value": "Second"}]}"#;
	assert_eq!(getFailureCodes(text), ["model.redefinedMacro"]);
}

#[test]
fn nameStringsAreReadOnlyPermissivelyInVersion1() {
	let text = makeEntryWith(r#"{"editor": ["Doe, J.", "others"], "author": "Roe, R."}"#);
	assert_eq!(getFailureCodes(&text), ["schema.invalidType"; 3]);
	let parsed = readPermissively(&text);
	assert_eq!(getCodes(&parsed.diagnostics), ["schema.invalidType"; 3]);
}

#[test]
fn plainScalarsTakeTheirSourceText() {
	let makePlain = |text: &str, resolved: Value| Node::Plain { text: text.into(), resolved };
	let fields = Node::buildObject([("volume", makePlain("1.10", serde_json::json!(1.1)))]);
	let entry = Node::buildObject([("key", Node::buildString("a")), ("type", Node::buildString("misc")), ("fields", fields)]);
	let document = Node::buildObject([("schemaVersion", makePlain("1", serde_json::json!(1))), ("entries", Node::Array(vec![entry]))]);
	let parsed = parseNode(&document, &ParseOptions::default()).unwrap();
	assert_eq!(parsed.value.getEntries()[0].get("volume"), Some(&FieldValue::from("1.10")));
}


// --------------------------------------------------------------------------------------------- //


// --------------------------------------------------------------------------------------------- //
