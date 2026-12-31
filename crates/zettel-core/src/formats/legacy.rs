//! The layout written by Zettel.jl 2.x, shared by JSON and YAML: a bare array of `{key, type, fields}` objects (or one such object), with names as strings (docs/design/model.md section 4.3).
//!
//! Zettel.jl 2.x accepts a name array only in [`personFields`], so other name lists are written as one string.
//! It also rejects a file with a repeated key, so none is written.

use std::collections::HashSet;

use super::json::{Node, Reader, Writer, entryHead};
use crate::names::{NameListBuilder, NameOptions, formatName, isCollaborationField, parseNameList, spellName, splitNames};
use crate::{Bibliography, Diagnostic, Failure, FieldValue, NameList, Person, Severity};

/// The fields, spelt exactly so, in which Zettel.jl 2.x reads a name array (`_personFieldNames` in its `src/entry.jl`).
const personFields: [&str; 6] = ["author", "editor", "translator", "collaboration", "externalauthor", "collaborationauthor"];

/// Reads each entry of a Zettel.jl array into `bibliography`.
///
/// An entry that cannot be read is skipped, and its error is already reported to `reader`.
///
/// # Inputs
/// - `reader`: the reader that keeps the diagnostics.
/// - `items`: the entry objects, in order.
/// - `bibliography`: the bibliography to fill.
pub(super) fn readEntries(reader: &mut Reader<'_>, items: &[Node], bibliography: &mut Bibliography) {
	for (i, node) in items.iter().enumerate() {
		if let Some(entry) = reader.readEntry(i, node) {
			bibliography.push(entry);
		}
	}
}

/// A name list under construction, reporting to the document reader.
#[derive(Default)]
pub(super) struct Names(NameListBuilder);

impl Names {
	/// Adds a person to the list, reporting any problem to `reader`.
	///
	/// # Inputs
	/// - `reader`: the reader that keeps the diagnostics.
	/// - `person`: the person to add.
	pub(super) fn push(&mut self, reader: &mut Reader<'_>, person: Person) {
		self.0.push(person, &mut report(reader));
	}

	/// Marks the list as truncated by `others`, reporting any problem to `reader`.
	///
	/// # Inputs
	/// - `reader`: the reader that keeps the diagnostics.
	pub(super) fn others(&mut self, reader: &mut Reader<'_>) {
		self.0.others(&mut report(reader));
	}

	/// Reads one item of a name array, which is one name.
	///
	/// # Inputs
	/// - `reader`: the reader that keeps the diagnostics.
	/// - `field`: the name of the field, for the messages.
	/// - `text`: the item as written.
	///
	/// # Output
	/// Returns `Some(())` when the item is read. Returns `None` when it is refused, and the caller then stops reading the array.
	pub(super) fn readItem(&mut self, reader: &mut Reader<'_>, field: &str, text: &str) -> Option<()> {
		let options = nameOptions(reader);
		self.0.readItem(field, text, options, &mut report(reader))
	}

	/// Returns the name list built so far.
	///
	/// # Output
	/// Returns the list of the names pushed, with `others` if it was marked.
	pub(super) fn finish(self) -> NameList {
		self.0.finish()
	}
}

/// Name strings of JSON and YAML are free text, so an ambiguous one is reported.
///
/// # Inputs
/// - `reader`: the reader whose options apply.
///
/// # Output
/// Returns the name options, permissive when the reader is, with ambiguous names warned about.
fn nameOptions(reader: &Reader<'_>) -> NameOptions {
	NameOptions { permissive: reader.options.permissive, warnAmbiguous: true }
}

/// Routes the messages of the name parser to `reader`.
///
/// # Inputs
/// - `reader`: the reader that keeps the diagnostics.
///
/// # Output
/// Returns a callback that records an error as an error, and any other severity as a warning.
fn report(reader: &mut Reader<'_>) -> impl FnMut(Severity, &'static str, String) {
	|severity, code, message| match severity {
		Severity::Error => reader.error(code, message),
		_ => reader.warn(code, message),
	}
}

/// Reads a name field given as one string, with names separated by `and`.
///
/// # Inputs
/// - `reader`: the reader that keeps the diagnostics.
/// - `field`: the name of the field, for the messages.
/// - `line`: the text of the field.
///
/// # Output
/// Returns the name list, or `None` when the line cannot be read.
pub(super) fn readNameLine(reader: &mut Reader<'_>, field: &str, line: &str) -> Option<NameList> {
	let options = nameOptions(reader);
	parseNameList(field, line, options, report(reader))
}

/// Writes the bare array. Whatever the layout cannot hold is a loss.
///
/// Macros cause a loss unless they are expanded, and then only a note is kept. Preambles, comments and `extensions` each cause a loss. A repeated key is refused, because Zettel.jl rejects such a file. Name lists are written as arrays only in [`personFields`], and as one string otherwise, with `others` appended when the list is truncated. Losses are recorded on `writer`, and the conversion is blocked later by [`toNode`](super::json::toNode) unless the loss policy allows them.
///
/// # Inputs
/// - `writer`: the writer that keeps the diagnostics and the loss policy.
///
/// # Output
/// Returns the array of entry objects.
///
/// # Errors
/// Returns [`Failure`] if a value cannot be resolved.
pub(super) fn write(writer: &mut Writer<'_>) -> Result<Node, Failure> {
	let bibliography = writer.bibliography;
	let hasMacros = !bibliography.strings().is_empty() || bibliography.entries().iter().flat_map(|e| e.fields().iter()).any(|(_, v)| matches!(v, FieldValue::Expression(_)));
	if hasMacros {
		let message = "macros are expanded and `strings` is omitted".to_owned();
		if writer.expand {
			writer.note(Diagnostic::new("convert.lossMacros", Severity::Info, message));
		} else {
			writer.lose("convert.lossMacros", message, None);
		}
	}
	for (present, code, what) in [(!bibliography.preambles().is_empty(), "convert.lossPreambles", "`@preamble`"), (!bibliography.comments().is_empty(), "convert.lossComments", "`@comment`"), (!bibliography.extensions().is_empty(), "convert.lossExtensions", "`extensions`")] {
		if present {
			writer.lose(code, format!("Zettel.jl files cannot hold {what}"), None);
		}
	}

	let mut keys = HashSet::new();
	for entry in bibliography.entries() {
		let key = entry.key().asStr();
		if !keys.insert(key) {
			let message = format!("the key {key:?} is repeated: Zettel.jl rejects such a file");
			writer.refuse("convert.duplicateKey", message, key);
		}
	}

	let mut entries = Vec::with_capacity(bibliography.entries().len());
	for entry in bibliography.entries() {
		let key = entry.key().asStr();
		if !entry.extensions().is_empty() {
			let message = "Zettel.jl files cannot hold `extensions`".to_owned();
			writer.lose("convert.lossExtensions", message, Some(key));
		}
		let mut fields = Vec::with_capacity(entry.fields().len());
		for (field, value) in entry.fields().iter() {
			let node = match value {
				FieldValue::Names(list) => {
					let collaboration = isCollaborationField(field);
					let mut names = Vec::new();
					for person in list.names() {
						let text = formatName(person, collaboration).unwrap_or_else(|| {
							let text = spellName(person);
							writer.lose("convert.lossName", format!("{field}: the name {text:?} would be read differently"), Some(key));
							text
						});
						names.push(text);
					}
					if list.isTruncated() {
						names.push("others".to_owned());
					}
					// Zettel.jl joins an array into this line.
					let line = names.join(" and ");
					if !names.is_empty() && splitNames(&line) != names {
						writer.lose("convert.lossName", format!("{field}: the names run together when joined by `and`"), Some(key));
					}
					if personFields.contains(&field) { Node::Array(names.into_iter().map(Node::String).collect()) } else { Node::String(line) }
				}
				FieldValue::Expression(_) if personFields.contains(&field) => {
					let line = writer.resolve(value)?;
					let names = splitNames(&line).into_iter().filter(|n| !n.is_empty());
					Node::Array(names.map(Node::string).collect())
				}
				_ => Node::String(writer.resolve(value)?),
			};
			fields.push((field.to_owned(), node));
		}
		let mut members = entryHead(entry);
		members.push(("fields", Node::Object(fields)));
		entries.push(Node::object(members));
	}
	Ok(Node::Array(entries))
}

#[cfg(test)]
mod tests {
	use std::collections::BTreeSet;

	use super::super::json::{parse, render};
	use super::*;
	use crate::names::parseName;
	use crate::{LossPolicy, MacroMode, ParseOptions, Parsed, Profile, RenderOptions};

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
		parse(text.as_bytes(), &ParseOptions::default()).unwrap().value
	}

	/// Render options for the Zettel.jl layout, with the other options at their defaults.
	///
	/// # Output
	/// Returns the options.
	fn legacyOptions() -> RenderOptions {
		RenderOptions { profile: Profile::ZettelJl2, ..RenderOptions::default() }
	}

	/// A personal name built from its parts, panicking when the parts are invalid.
	///
	/// # Inputs
	/// - `family`: the family name.
	/// - `given`: the given names, if any.
	/// - `prefix`: the prefix, if any.
	/// - `suffix`: the suffix, if any.
	///
	/// # Output
	/// Returns the person.
	fn person(family: &str, given: Option<&str>, prefix: Option<&str>, suffix: Option<&str>) -> Person {
		Person::personal(family, given.map(str::to_owned), prefix.map(str::to_owned), suffix.map(str::to_owned)).unwrap()
	}

	/// Parses `text` as one BibTeX name, panicking on failure.
	///
	/// # Inputs
	/// - `text`: the name as written.
	///
	/// # Output
	/// Returns the person.
	fn name(text: &str) -> Person {
		parseName(text, false).unwrap()
	}

	#[test]
	fn zettelJlOutputIsReproducedByteForByte() {
		let out = render(&read(legacyInput), &legacyOptions()).unwrap();
		assert_eq!(String::from_utf8(out.value).unwrap(), legacyInput);
	}

	#[test]
	fn singleEntryAndNameLine() {
		let text = r#"{"key": "a", "type": "misc",
            "fields": {"author": "Doe, J. and {Barnes and Noble} AND others", "editor": ""}}"#;
		let bibliography = read(text);
		let entry = &bibliography.entries()[0];
		let expected = NameList::new(vec![person("Doe", Some("J."), None, None), Person::literal("Barnes and Noble").unwrap()], true);
		assert_eq!(entry.get("author"), Some(&expected.into()));
		assert_eq!(entry.get("editor"), Some(&NameList::default().into()));
	}

	#[test]
	fn namesAreReportedWhenAmbiguous() {
		let text = r#"[{"key": "a", "type": "misc",
            "fields": {"author": ["LIGO Scientific Collaboration"]}}]"#;
		let parsed = parse(text.as_bytes(), &ParseOptions::default()).unwrap();
		assert_eq!(parsed.diagnostics[0].code(), "name.ambiguous");
		assert_eq!(parsed.diagnostics[0].entry(), Some("a"));
	}

	/// Reads `text` permissively, panicking on failure.
	///
	/// # Inputs
	/// - `text`: the JSON document.
	///
	/// # Output
	/// Returns the bibliography with its diagnostics.
	fn permissive(text: &str) -> Parsed<Bibliography> {
		let options = ParseOptions { permissive: true, ..ParseOptions::default() };
		parse(text.as_bytes(), &options).unwrap()
	}

	/// The codes of `diagnostics`, in order.
	///
	/// # Inputs
	/// - `diagnostics`: the diagnostics to list.
	///
	/// # Output
	/// Returns the codes.
	fn codes(diagnostics: &[Diagnostic]) -> Vec<&'static str> {
		diagnostics.iter().map(Diagnostic::code).collect()
	}

	/// The `author` name list of the first entry, panicking when it is not one.
	///
	/// # Inputs
	/// - `bibliography`: the bibliography to read.
	///
	/// # Output
	/// Returns the name list.
	fn authors(bibliography: &Bibliography) -> &NameList {
		match bibliography.entries()[0].get("author") {
			Some(FieldValue::Names(list)) => list,
			other => panic!("{other:?}"),
		}
	}

	/// A Zettel.jl document with one entry whose `author` is `authors`.
	///
	/// # Inputs
	/// - `authors`: the JSON value of the `author` field.
	///
	/// # Output
	/// Returns the JSON document.
	fn withAuthors(authors: &str) -> String {
		format!(r#"[{{"key": "a", "type": "misc", "fields": {{"author": {authors}}}}}]"#)
	}

	#[test]
	fn arrayItemWithAndIsOneLiteralName() {
		for item in ["Barnes and Noble", "and Sons", "Smith AND"] {
			let text = withAuthors(&format!(r#"["{item}"]"#));
			let parsed = parse(text.as_bytes(), &ParseOptions::default()).unwrap();
			assert_eq!(codes(&parsed.diagnostics), ["name.separatorInItem"]);
			assert_eq!(authors(&parsed.value).names(), [Person::literal(item).unwrap()]);
			let out = render(&parsed.value, &legacyOptions()).unwrap().value;
			let out = String::from_utf8(out).unwrap();
			assert!(out.contains(&format!("\"{{{item}}}\"")), "{out}");
		}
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
		let out = render(&bibliography, &legacyOptions()).unwrap().value;
		let out = String::from_utf8(out).unwrap();
		assert!(out.contains(r#""Author": "Doe, J. and others""#), "{out}");
		assert!(out.contains(r#""advisor": "{Barnes and Noble}""#), "{out}");
		assert!(out.contains("\"editor\": [\n"), "{out}");
		assert_eq!(parse(out.as_bytes(), &options).unwrap().value, bibliography);
	}

	#[test]
	fn repeatedKeysAreNeverWritten() {
		let text = r#"[{"key": "a", "type": "misc", "fields": {}},
                       {"key": "a", "type": "misc", "fields": {}}]"#;
		let options = RenderOptions { allowLoss: LossPolicy::AllowAll, ..legacyOptions() };
		let failure = render(&read(text), &options).unwrap_err();
		assert_eq!(codes(&failure.diagnostics), ["convert.duplicateKey"]);
	}

	#[test]
	fn permissiveReadingRepairsKeysAndEmptyNames() {
		let text = r#"[{"key": "a b,{c}", "type": "misc", "fields": {"author": [", John"]}},
            {"key": "", "type": "misc", "fields": {"author": "Doe, J. and , John"}},
            {"key": "c", "type": "misc", "fields": {"author":
                [{"family": "", "given": "John"}, {"literal": " "}]}}]"#;
		assert!(parse(text.as_bytes(), &ParseOptions::default()).is_err());
		let parsed = permissive(text);
		let entries = parsed.value.entries();
		let keys: Vec<_> = entries.iter().map(|e| e.key().asStr()).collect();
		assert_eq!(keys, ["a_b__c_", "entry1", "c"]);
		let john = Person::literal(", John").unwrap();
		assert_eq!(authors(&parsed.value).names(), std::slice::from_ref(&john));
		let expected = NameList::new(vec![john], false);
		assert_eq!(entries[2].get("author"), Some(&expected.into()));
		for code in ["model.invalidKey", "model.emptyName"] {
			assert!(codes(&parsed.diagnostics).contains(&code), "{code}");
		}
		let out = render(&parsed.value, &legacyOptions()).unwrap().value;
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
		let parsed = permissive(text);
		let entries = parsed.value.entries();
		let kinds: Vec<_> = entries.iter().map(|e| e.entryType().asStr()).collect();
		assert_eq!(kinds, ["my_type", "String_", "misc"]);
		let fields: Vec<_> = entries[0].fields().iter().map(|(n, _)| n).collect();
		assert_eq!(fields, ["a_b_2", "a_b", "A_B_3", "field", "author", "j"]);
		assert_eq!(authors(&parsed.value).names(), [name("Doe, J.")]);
		for code in ["model.invalidEntryType", "model.emptyEntryType", "model.invalidFieldName", "model.emptyFieldName", "model.invalidMacroName"] {
			assert!(codes(&parsed.diagnostics).contains(&code), "{code}");
		}
		let out = render(&parsed.value, &RenderOptions::default()).unwrap();
		let again = parse(&out.value, &ParseOptions::default()).unwrap();
		assert_eq!(again.value, parsed.value);
	}

	#[test]
	fn permissiveReadingKeepsAPersonMarkedOthers() {
		let text = withAuthors(r#"[{"others": true, "family": "Doe"}]"#);
		assert!(parse(text.as_bytes(), &ParseOptions::default()).is_err());
		let parsed = permissive(&text);
		assert_eq!(codes(&parsed.diagnostics), ["schema.unknownMember"]);
		let doe = person("Doe", None, None, None);
		assert_eq!(authors(&parsed.value).names(), [doe]);
	}

	#[test]
	fn lossesBlockUnlessAllowed() {
		let text = r#"{"schemaVersion": 1,
            "strings": [{"name": "jn", "value": "J"}], "comments": ["c"],
            "entries": [{"key": "a", "type": "misc", "extensions": {"x": 1},
                "fields": {"journal": {"concat": [{"macro": "jn"}]},
                           "author": [{"prefix": "Van", "family": "X", "given": "Y"}]}}]}"#;
		let bibliography = read(text);
		let failure = render(&bibliography, &legacyOptions()).unwrap_err();
		let codes: BTreeSet<_> = failure.diagnostics.iter().map(Diagnostic::code).collect();
		let expected = ["convert.lossComments", "convert.lossExtensions", "convert.lossMacros", "convert.lossName"];
		assert_eq!(codes, BTreeSet::from(expected));

		let options = RenderOptions { allowLoss: LossPolicy::AllowAll, macros: MacroMode::Expand, ..legacyOptions() };
		let out = render(&bibliography, &options).unwrap();
		let out = String::from_utf8(out.value).unwrap();
		assert!(out.contains("\"journal\": \"J\""), "{out}");
		assert!(out.contains("\"Van X, Y\""), "{out}");
	}
}
