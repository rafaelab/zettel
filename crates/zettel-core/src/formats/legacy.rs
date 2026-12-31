//! The layout written by Zettel.jl 2.x, shared by JSON and YAML: a bare array of
//! `{key, type, fields}` objects (or one such object), with names as strings
//! (docs/design/model.md section 4.3).
//!
//! Zettel.jl 2.x accepts a name array only in [`PERSON_FIELDS`], so other name lists are
//! written as one string, and it rejects a file with a repeated key, so none is written.

use std::collections::HashSet;

use super::json::{Node, Reader, Writer, entry_head};
use crate::names::{
    NameListBuilder, NameOptions, format_name, is_collaboration_field, parse_name_list, spell_name,
    split_names,
};
use crate::{Bibliography, Diagnostic, Failure, FieldValue, NameList, Person, Severity};

/// The fields, spelt exactly so, in which Zettel.jl 2.x reads a name array
/// (`_personFieldNames` in its `src/entry.jl`).
const PERSON_FIELDS: [&str; 6] = [
    "author",
    "editor",
    "translator",
    "collaboration",
    "externalauthor",
    "collaborationauthor",
];

pub(super) fn read_entries(
    reader: &mut Reader<'_>,
    items: &[Node],
    bibliography: &mut Bibliography,
) {
    for (i, node) in items.iter().enumerate() {
        if let Some(entry) = reader.read_entry(i, node) {
            bibliography.push(entry);
        }
    }
}

/// A name list under construction, reporting to the document reader.
#[derive(Default)]
pub(super) struct Names(NameListBuilder);

impl Names {
    pub(super) fn push(&mut self, reader: &mut Reader<'_>, person: Person) {
        self.0.push(person, &mut report(reader));
    }

    pub(super) fn others(&mut self, reader: &mut Reader<'_>) {
        self.0.others(&mut report(reader));
    }

    /// Reads one item of a name array, which is one name.
    pub(super) fn read_item(
        &mut self,
        reader: &mut Reader<'_>,
        field: &str,
        text: &str,
    ) -> Option<()> {
        let options = name_options(reader);
        self.0.read_item(field, text, options, &mut report(reader))
    }

    pub(super) fn finish(self) -> NameList {
        self.0.finish()
    }
}

/// Name strings of JSON and YAML are free text, so an ambiguous one is reported.
fn name_options(reader: &Reader<'_>) -> NameOptions {
    NameOptions {
        permissive: reader.options.permissive,
        warn_ambiguous: true,
    }
}

fn report(reader: &mut Reader<'_>) -> impl FnMut(Severity, &'static str, String) {
    |severity, code, message| match severity {
        Severity::Error => reader.error(code, message),
        _ => reader.warn(code, message),
    }
}

/// Reads a name field given as one string, with names separated by `and`.
pub(super) fn read_name_line(reader: &mut Reader<'_>, field: &str, line: &str) -> Option<NameList> {
    let options = name_options(reader);
    parse_name_list(field, line, options, report(reader))
}

/// Writes the bare array. Whatever the layout cannot hold is a loss.
pub(super) fn write(writer: &mut Writer<'_>) -> Result<Node, Failure> {
    let bibliography = writer.bibliography;
    let has_macros = !bibliography.strings().is_empty()
        || bibliography
            .entries()
            .iter()
            .flat_map(|e| e.fields().iter())
            .any(|(_, v)| matches!(v, FieldValue::Expression(_)));
    if has_macros {
        let message = "macros are expanded and `strings` is omitted".to_owned();
        if writer.expand {
            writer.note(Diagnostic::new(
                "convert.lossMacros",
                Severity::Info,
                message,
            ));
        } else {
            writer.lose("convert.lossMacros", message, None);
        }
    }
    for (present, code, what) in [
        (
            !bibliography.preambles().is_empty(),
            "convert.lossPreambles",
            "`@preamble`",
        ),
        (
            !bibliography.comments().is_empty(),
            "convert.lossComments",
            "`@comment`",
        ),
        (
            !bibliography.extensions().is_empty(),
            "convert.lossExtensions",
            "`extensions`",
        ),
    ] {
        if present {
            writer.lose(code, format!("Zettel.jl files cannot hold {what}"), None);
        }
    }

    let mut keys = HashSet::new();
    for entry in bibliography.entries() {
        let key = entry.key().as_str();
        if !keys.insert(key) {
            let message = format!("the key {key:?} is repeated: Zettel.jl rejects such a file");
            writer.refuse("convert.duplicateKey", message, key);
        }
    }

    let mut entries = Vec::with_capacity(bibliography.entries().len());
    for entry in bibliography.entries() {
        let key = entry.key().as_str();
        if !entry.extensions().is_empty() {
            let message = "Zettel.jl files cannot hold `extensions`".to_owned();
            writer.lose("convert.lossExtensions", message, Some(key));
        }
        let mut fields = Vec::with_capacity(entry.fields().len());
        for (field, value) in entry.fields().iter() {
            let node = match value {
                FieldValue::Names(list) => {
                    let collaboration = is_collaboration_field(field);
                    let mut names = Vec::new();
                    for person in list.names() {
                        let text = format_name(person, collaboration).unwrap_or_else(|| {
                            let text = spell_name(person);
                            writer.lose(
                                "convert.lossName",
                                format!("{field}: the name {text:?} would be read differently"),
                                Some(key),
                            );
                            text
                        });
                        names.push(text);
                    }
                    if list.is_truncated() {
                        names.push("others".to_owned());
                    }
                    // Zettel.jl joins an array into this line.
                    let line = names.join(" and ");
                    if !names.is_empty() && split_names(&line) != names {
                        writer.lose(
                            "convert.lossName",
                            format!("{field}: the names run together when joined by `and`"),
                            Some(key),
                        );
                    }
                    if PERSON_FIELDS.contains(&field) {
                        Node::Array(names.into_iter().map(Node::String).collect())
                    } else {
                        Node::String(line)
                    }
                }
                FieldValue::Expression(_) if PERSON_FIELDS.contains(&field) => {
                    let line = writer.resolve(value)?;
                    let names = split_names(&line).into_iter().filter(|n| !n.is_empty());
                    Node::Array(names.map(Node::string).collect())
                }
                _ => Node::String(writer.resolve(value)?),
            };
            fields.push((field.to_owned(), node));
        }
        let mut members = entry_head(entry);
        members.push(("fields", Node::Object(fields)));
        entries.push(Node::object(members));
    }
    Ok(Node::Array(entries))
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::path::Path;

    use super::super::json::{parse, render};
    use super::*;
    use crate::names::parse_name;
    use crate::{LossPolicy, MacroMode, ParseOptions, Parsed, Profile, RenderOptions};

    const LEGACY: &str = r#"[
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

    fn read(text: &str) -> Bibliography {
        parse(text.as_bytes(), &ParseOptions::default())
            .unwrap()
            .value
    }

    fn legacy_options() -> RenderOptions {
        RenderOptions {
            profile: Profile::ZettelJl2,
            ..RenderOptions::default()
        }
    }

    fn person(
        family: &str,
        given: Option<&str>,
        prefix: Option<&str>,
        suffix: Option<&str>,
    ) -> Person {
        Person::personal(
            family,
            given.map(str::to_owned),
            prefix.map(str::to_owned),
            suffix.map(str::to_owned),
        )
        .unwrap()
    }

    fn name(text: &str) -> Person {
        parse_name(text, false).unwrap()
    }

    #[test]
    fn zettel_jl_output_is_reproduced_byte_for_byte() {
        let out = render(&read(LEGACY), &legacy_options()).unwrap();
        assert_eq!(String::from_utf8(out.value).unwrap(), LEGACY);
    }

    #[test]
    fn single_entry_and_name_line() {
        let text = r#"{"key": "a", "type": "misc",
            "fields": {"author": "Doe, J. and {Barnes and Noble} AND others", "editor": ""}}"#;
        let bibliography = read(text);
        let entry = &bibliography.entries()[0];
        let expected = NameList::new(
            vec![
                person("Doe", Some("J."), None, None),
                Person::literal("Barnes and Noble").unwrap(),
            ],
            true,
        );
        assert_eq!(entry.get("author"), Some(&expected.into()));
        assert_eq!(entry.get("editor"), Some(&NameList::default().into()));
    }

    #[test]
    fn names_are_reported_when_ambiguous() {
        let text = r#"[{"key": "a", "type": "misc",
            "fields": {"author": ["LIGO Scientific Collaboration"]}}]"#;
        let parsed = parse(text.as_bytes(), &ParseOptions::default()).unwrap();
        assert_eq!(parsed.diagnostics[0].code(), "name.ambiguous");
        assert_eq!(parsed.diagnostics[0].entry(), Some("a"));
    }

    fn permissive(text: &str) -> Parsed<Bibliography> {
        let options = ParseOptions {
            permissive: true,
            ..ParseOptions::default()
        };
        parse(text.as_bytes(), &options).unwrap()
    }

    fn codes(diagnostics: &[Diagnostic]) -> Vec<&'static str> {
        diagnostics.iter().map(Diagnostic::code).collect()
    }

    fn authors(bibliography: &Bibliography) -> &NameList {
        match bibliography.entries()[0].get("author") {
            Some(FieldValue::Names(list)) => list,
            other => panic!("{other:?}"),
        }
    }

    fn with_authors(authors: &str) -> String {
        format!(r#"[{{"key": "a", "type": "misc", "fields": {{"author": {authors}}}}}]"#)
    }

    #[test]
    fn array_item_with_and_is_one_literal_name() {
        for item in ["Barnes and Noble", "and Sons", "Smith AND"] {
            let text = with_authors(&format!(r#"["{item}"]"#));
            let parsed = parse(text.as_bytes(), &ParseOptions::default()).unwrap();
            assert_eq!(codes(&parsed.diagnostics), ["name.separatorInItem"]);
            assert_eq!(
                authors(&parsed.value).names(),
                [Person::literal(item).unwrap()]
            );
            let out = render(&parsed.value, &legacy_options()).unwrap().value;
            let out = String::from_utf8(out).unwrap();
            assert!(out.contains(&format!("\"{{{item}}}\"")), "{out}");
        }
    }

    #[test]
    fn names_outside_the_zettel_jl_fields_are_written_as_one_string() {
        let text = r#"{"schemaVersion": 1, "nameFields": ["advisor"],
            "entries": [{"key": "a", "type": "misc", "fields":
            {"Author": [{"family": "Doe", "given": "J."}, {"others": true}],
             "advisor": [{"literal": "Barnes and Noble"}],
             "editor": [{"family": "Roe"}]}}]}"#;
        let options = ParseOptions {
            name_fields: ["author", "editor", "advisor"].into_iter().collect(),
            ..ParseOptions::default()
        };
        let bibliography = parse(text.as_bytes(), &options).unwrap().value;
        let out = render(&bibliography, &legacy_options()).unwrap().value;
        let out = String::from_utf8(out).unwrap();
        assert!(out.contains(r#""Author": "Doe, J. and others""#), "{out}");
        assert!(out.contains(r#""advisor": "{Barnes and Noble}""#), "{out}");
        assert!(out.contains("\"editor\": [\n"), "{out}");
        assert_eq!(parse(out.as_bytes(), &options).unwrap().value, bibliography);
    }

    #[test]
    fn repeated_keys_are_never_written() {
        let text = r#"[{"key": "a", "type": "misc", "fields": {}},
                       {"key": "a", "type": "misc", "fields": {}}]"#;
        let options = RenderOptions {
            allow_loss: LossPolicy::AllowAll,
            ..legacy_options()
        };
        let failure = render(&read(text), &options).unwrap_err();
        assert_eq!(codes(&failure.diagnostics), ["convert.duplicateKey"]);
    }

    #[test]
    fn permissive_reading_repairs_keys_and_empty_names() {
        let text = r#"[{"key": "a b,{c}", "type": "misc", "fields": {"author": [", John"]}},
            {"key": "", "type": "misc", "fields": {"author": "Doe, J. and , John"}},
            {"key": "c", "type": "misc", "fields": {"author":
                [{"family": "", "given": "John"}, {"literal": " "}]}}]"#;
        assert!(parse(text.as_bytes(), &ParseOptions::default()).is_err());
        let parsed = permissive(text);
        let entries = parsed.value.entries();
        let keys: Vec<_> = entries.iter().map(|e| e.key().as_str()).collect();
        assert_eq!(keys, ["a_b__c_", "entry1", "c"]);
        let john = Person::literal(", John").unwrap();
        assert_eq!(authors(&parsed.value).names(), std::slice::from_ref(&john));
        let expected = NameList::new(vec![john], false);
        assert_eq!(entries[2].get("author"), Some(&expected.into()));
        for code in ["model.invalidKey", "model.emptyName"] {
            assert!(codes(&parsed.diagnostics).contains(&code), "{code}");
        }
        let out = render(&parsed.value, &legacy_options()).unwrap().value;
        assert_eq!(read(std::str::from_utf8(&out).unwrap()), parsed.value);
    }

    #[test]
    fn permissive_reading_repairs_types_and_field_names() {
        let text = r#"[{"key": "a", "type": "my type", "fields":
                {"a b": "1", "a_b": "2", "A=B": "3", "": "4", "author ": "Doe, J.",
                 "j": {"concat": [{"macro": "x y"}]}}},
            {"key": "b", "type": "String", "fields": {}},
            {"key": "c", "type": "", "fields": {}}]"#;
        assert!(parse(text.as_bytes(), &ParseOptions::default()).is_err());
        let parsed = permissive(text);
        let entries = parsed.value.entries();
        let kinds: Vec<_> = entries.iter().map(|e| e.entry_type().as_str()).collect();
        assert_eq!(kinds, ["my_type", "String_", "misc"]);
        let fields: Vec<_> = entries[0].fields().iter().map(|(n, _)| n).collect();
        assert_eq!(fields, ["a_b_2", "a_b", "A_B_3", "field", "author", "j"]);
        assert_eq!(authors(&parsed.value).names(), [name("Doe, J.")]);
        for code in [
            "model.invalidEntryType",
            "model.emptyEntryType",
            "model.invalidFieldName",
            "model.emptyFieldName",
            "model.invalidMacroName",
        ] {
            assert!(codes(&parsed.diagnostics).contains(&code), "{code}");
        }
        let out = render(&parsed.value, &RenderOptions::default()).unwrap();
        let again = parse(&out.value, &ParseOptions::default()).unwrap();
        assert_eq!(again.value, parsed.value);
    }

    #[test]
    fn permissive_reading_keeps_a_person_marked_others() {
        let text = with_authors(r#"[{"others": true, "family": "Doe"}]"#);
        assert!(parse(text.as_bytes(), &ParseOptions::default()).is_err());
        let parsed = permissive(&text);
        assert_eq!(codes(&parsed.diagnostics), ["schema.unknownMember"]);
        let doe = person("Doe", None, None, None);
        assert_eq!(authors(&parsed.value).names(), [doe]);
    }

    #[test]
    fn losses_block_unless_allowed() {
        let text = r#"{"schemaVersion": 1,
            "strings": [{"name": "jn", "value": "J"}], "comments": ["c"],
            "entries": [{"key": "a", "type": "misc", "extensions": {"x": 1},
                "fields": {"journal": {"concat": [{"macro": "jn"}]},
                           "author": [{"prefix": "Van", "family": "X", "given": "Y"}]}}]}"#;
        let bibliography = read(text);
        let failure = render(&bibliography, &legacy_options()).unwrap_err();
        let codes: BTreeSet<_> = failure.diagnostics.iter().map(Diagnostic::code).collect();
        let expected = [
            "convert.lossComments",
            "convert.lossExtensions",
            "convert.lossMacros",
            "convert.lossName",
        ];
        assert_eq!(codes, BTreeSet::from(expected));

        let options = RenderOptions {
            allow_loss: LossPolicy::AllowAll,
            macros: MacroMode::Expand,
            ..legacy_options()
        };
        let out = render(&bibliography, &options).unwrap();
        let out = String::from_utf8(out.value).unwrap();
        assert!(out.contains("\"journal\": \"J\""), "{out}");
        assert!(out.contains("\"Van X, Y\""), "{out}");
    }

    /// The Zettel.jl JSON files copied into `fixtures/`, as far as they are present: all
    /// are read, and both profiles reach a fixed point.
    #[test]
    fn fixtures_are_read_and_reach_a_fixed_point() {
        let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures");
        let cases = std::fs::read_dir(fixtures.join("cases"))
            .into_iter()
            .flatten()
            .filter_map(Result::ok)
            .flat_map(|case| ["input.json", "library.json"].map(|f| case.path().join(f)));
        let data = fixtures.join("data/references.json");
        for path in cases.chain([data]).filter(|path| path.is_file()) {
            let bibliography = read(&std::fs::read_to_string(&path).unwrap());
            for options in [RenderOptions::default(), legacy_options()] {
                let first = render(&bibliography, &options).unwrap().value;
                let again = parse(&first, &ParseOptions::default()).unwrap().value;
                assert_eq!(again, bibliography, "{}", path.display());
                assert_eq!(render(&again, &options).unwrap().value, first);
            }
        }
    }

    #[test]
    fn example_data_of_zettel_jl_is_reproduced() {
        let path =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/data/references.json");
        let Ok(text) = std::fs::read_to_string(path) else {
            return;
        };
        let out = render(&read(&text), &legacy_options()).unwrap().value;
        assert_eq!(String::from_utf8(out).unwrap().trim_end(), text.trim_end());
    }
}
