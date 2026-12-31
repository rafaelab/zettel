//! The layout written by Zettel.jl 2.x, shared by JSON and YAML: a bare array of
//! `{key, type, fields}` objects (or one such object), with names as strings
//! (docs/design/model.md section 4.3).
//!
//! Zettel.jl 2.x accepts a name array only in [`PERSON_FIELDS`], so other name lists are
//! written as one string, and it rejects a file with a repeated key, so none is written.
//!
//! The name parsing here follows BibTeX's three forms. It serves only name strings, and
//! can move to [`crate::names`] once that module exists.

use std::collections::HashSet;

use super::json::{Node, Reader, Writer, entry_head};
use crate::{
    Bibliography, Diagnostic, Failure, FieldValue, ModelError, NameList, Person, PersonalName,
    Severity,
};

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

/// A name list under construction.
#[derive(Default)]
pub(super) struct Names {
    people: Vec<Person>,
    truncated: bool,
}

impl Names {
    pub(super) fn push(&mut self, reader: &mut Reader<'_>, person: Person) {
        if self.truncated {
            reader.error("name.othersNotLast", "`others` must be the last name");
        }
        self.people.push(person);
    }

    pub(super) fn others(&mut self, reader: &mut Reader<'_>) {
        if self.truncated {
            reader.error("name.othersNotLast", "`others` must be the last name");
        }
        self.truncated = true;
    }

    /// Reads one item of a name array. It is one name even if it holds `and`, which
    /// then makes it a literal name.
    pub(super) fn read_item(
        &mut self,
        reader: &mut Reader<'_>,
        field: &str,
        text: &str,
    ) -> Option<()> {
        let text = text.trim();
        if !has_bare_and(text) {
            return self.read(reader, field, text);
        }
        reader.warn(
            "name.separatorInItem",
            format!("{text:?} holds `and` outside braces: it is kept as one literal name"),
        );
        let person = reader.model(Person::literal(text))?;
        self.push(reader, person);
        Some(())
    }

    /// Reads one name string of the field `field`.
    pub(super) fn read(&mut self, reader: &mut Reader<'_>, field: &str, text: &str) -> Option<()> {
        let text = text.trim();
        if text.is_empty() {
            reader.warn("name.empty", "an empty name is skipped");
        } else if text == "others" {
            self.others(reader);
        } else {
            let collaboration = is_collaboration(field);
            if !collaboration && is_ambiguous(text) {
                reader.warn(
                    "name.ambiguous",
                    format!("{text:?} has no comma: it is read as `First von Last`"),
                );
            }
            match read_name(text, collaboration) {
                Ok(person) => self.push(reader, person),
                Err(error) => {
                    let (code, message) = match error {
                        NameError::TooManyCommas => (
                            "name.tooManyCommas",
                            format!("{text:?} has more than two commas"),
                        ),
                        NameError::Model(error) => (error.code(), format!("{text:?}: {error}")),
                    };
                    if !reader.options.permissive {
                        reader.error(code, message);
                        return None;
                    }
                    reader.warn(code, message + ": kept as a literal name");
                    let person = reader.model(Person::literal(text))?;
                    self.push(reader, person);
                }
            }
        }
        Some(())
    }

    pub(super) fn finish(self) -> NameList {
        NameList::new(self.people, self.truncated)
    }
}

/// Reads a name field given as one string, with names separated by `and`.
pub(super) fn read_name_line(reader: &mut Reader<'_>, field: &str, line: &str) -> Option<NameList> {
    let mut names = Names::default();
    if !line.trim().is_empty() {
        for part in split_names(line) {
            names.read(reader, field, part)?;
        }
    }
    Some(names.finish())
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
                    let collaboration = is_collaboration(field);
                    let mut names = Vec::new();
                    for person in list.names() {
                        let text = format_name(person, collaboration).unwrap_or_else(|| {
                            let text = unfaithful(person);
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

fn is_collaboration(field: &str) -> bool {
    ["collaboration", "collaborationauthor"]
        .iter()
        .any(|name| field.eq_ignore_ascii_case(name))
}

/// Byte positions of the characters of `text` outside braces.
fn top_level(text: &str) -> impl Iterator<Item = (usize, char)> {
    let mut depth = 0_usize;
    text.char_indices().filter(move |&(_, c)| {
        match c {
            '{' => depth += 1,
            '}' => {
                depth = depth.saturating_sub(1);
                return false;
            }
            _ => {}
        }
        depth == 0
    })
}

/// Splits at the word `and`, in any case, between white space outside braces.
fn split_names(line: &str) -> Vec<&str> {
    let bytes = line.as_bytes();
    let mut parts = Vec::new();
    let mut start = 0;
    for (i, c) in top_level(line) {
        let separator = i >= start
            && c.is_ascii_whitespace()
            && bytes
                .get(i + 1..i + 4)
                .is_some_and(|w| w.eq_ignore_ascii_case(b"and"))
            && bytes.get(i + 4).is_some_and(u8::is_ascii_whitespace);
        if separator {
            parts.push(line[start..i].trim());
            // The white space after `and` may also open the next separator.
            start = i + 4;
        }
    }
    parts.push(line[start..].trim());
    parts
}

/// Whether `text` holds the word `and` outside braces, at either end or between words.
fn has_bare_and(text: &str) -> bool {
    split_names(&format!(" {text} ")).len() > 1
}

/// Whether `inner` is a single command with at most one argument, as in `\O`, `\'E`, or
/// `\v{S}`.
fn is_lone_command(inner: &str) -> bool {
    let Some(rest) = inner.strip_prefix('\\') else {
        return false;
    };
    let length = match rest.find(|c: char| !c.is_ascii_alphabetic()) {
        // A command of one character that is not a letter, such as `\'`.
        Some(0) => rest.chars().next().map_or(0, char::len_utf8),
        Some(length) => length,
        None => rest.len(),
    };
    let argument = rest[length..].trim();
    let group = argument.starts_with('{')
        && top_level(argument).next().is_none()
        && argument.ends_with('}');
    group || argument.chars().count() <= 1
}

/// The content of a name wholly enclosed in one pair of braces. A lone command group,
/// such as `{\O}`, is a letter and not protection.
fn braced(text: &str) -> Option<&str> {
    let inner = text.strip_prefix('{')?.strip_suffix('}')?;
    let mut depth = 0_usize;
    for c in inner.chars() {
        match c {
            '{' => depth += 1,
            '}' => depth = depth.checked_sub(1)?,
            _ => {}
        }
    }
    (depth == 0 && !is_lone_command(inner)).then_some(inner)
}

fn has_comma(text: &str) -> bool {
    top_level(text).any(|(_, c)| c == ',')
}

/// Words separated by white space or ties outside braces, as byte ranges.
fn words(text: &str) -> Vec<(usize, usize)> {
    let mut words = Vec::new();
    let mut start = 0;
    let separators = top_level(text).filter(|&(_, c)| c.is_whitespace() || c == '~');
    for (i, c) in separators.chain([(text.len(), ' ')]) {
        if i > start {
            words.push((start, i));
        }
        start = i + c.len_utf8();
    }
    words
}

/// Whether a name string can be split in more than one reasonable way.
fn is_ambiguous(text: &str) -> bool {
    braced(text).is_none() && !has_comma(text) && words(text).len() > 1
}

/// Whether BibTeX counts the word as lower case, which marks the "von" part: the first
/// letter outside braces decides, or that of a `{\command ...}` group.
fn is_lower(word: &str) -> bool {
    let mut depth = 0_usize;
    let chars = word.char_indices();
    for (i, c) in chars {
        match c {
            '{' if depth == 0 && word[i + 1..].starts_with('\\') => {
                return command_is_lower(&word[i + 2..]);
            }
            '{' => depth += 1,
            '}' => depth = depth.saturating_sub(1),
            _ if depth == 0 && c.is_alphabetic() => return c.is_lowercase(),
            _ => {}
        }
    }
    false
}

/// The case of the group that follows `{\`.
fn command_is_lower(group: &str) -> bool {
    let length = group
        .find(|c: char| !c.is_ascii_alphabetic())
        .unwrap_or(group.len());
    let (command, argument) = group.split_at(length);
    match command {
        "i" | "j" | "oe" | "ae" | "aa" | "o" | "l" | "ss" => true,
        "OE" | "AE" | "AA" | "O" | "L" => false,
        _ => argument
            .chars()
            .take_while(|&c| c != '}')
            .find(|c| c.is_alphabetic())
            .is_some_and(char::is_lowercase),
    }
}

enum NameError {
    TooManyCommas,
    Model(ModelError),
}

/// Reads one trimmed, non-empty name string.
fn read_name(text: &str, collaboration: bool) -> Result<Person, NameError> {
    if let Some(inner) = braced(text) {
        return Person::literal(inner).map_err(NameError::Model);
    }
    if collaboration && !has_comma(text) {
        return Person::literal(text).map_err(NameError::Model);
    }
    let mut parts = Vec::new();
    let mut start = 0;
    for (i, _) in top_level(text).filter(|&(_, c)| c == ',') {
        parts.push(text[start..i].trim());
        start = i + 1;
    }
    parts.push(text[start..].trim());

    let (given, prefix, family, suffix) = match parts[..] {
        [name] => {
            let words = words(name);
            let span =
                |from: usize, to: usize| (from < to).then(|| &name[words[from].0..words[to - 1].1]);
            let n = words.len();
            let lower = |&(a, b): &(usize, usize)| is_lower(&name[a..b]);
            let before_last = &words[..n.saturating_sub(1)];
            let (von, last) = match before_last.iter().position(lower) {
                Some(first) => {
                    let end = before_last.iter().rposition(lower).unwrap_or(first);
                    (first, end + 1)
                }
                None => (n.saturating_sub(1), n.saturating_sub(1)),
            };
            (span(0, von), span(von, last), span(last, n), None)
        }
        [von_last, .., given] if parts.len() <= 3 => {
            let words = words(von_last);
            let span = |from: usize, to: usize| {
                (from < to).then(|| &von_last[words[from].0..words[to - 1].1])
            };
            let n = words.len();
            let last = words[..n.saturating_sub(1)]
                .iter()
                .rposition(|&(a, b)| is_lower(&von_last[a..b]))
                .map_or(0, |i| i + 1);
            let suffix = (parts.len() == 3).then(|| parts[1]);
            (Some(given), span(0, last), span(last, n), suffix)
        }
        _ => return Err(NameError::TooManyCommas),
    };
    let owned = |part: Option<&str>| part.filter(|p| !p.is_empty()).map(str::to_owned);
    Person::personal(
        family.unwrap_or_default(),
        owned(given),
        owned(prefix),
        owned(suffix),
    )
    .map_err(NameError::Model)
}

/// The `von Last, Jr, First` spelling of a personal name.
fn join_parts(name: &PersonalName) -> String {
    let mut text = match name.prefix() {
        Some(prefix) if !prefix.is_empty() => format!("{prefix} {}", name.family()),
        _ => name.family().to_owned(),
    };
    let suffix = name.suffix().filter(|s| !s.is_empty());
    let given = name.given().filter(|s| !s.is_empty());
    match (suffix, given) {
        (Some(suffix), Some(given)) => text = format!("{text}, {suffix}, {given}"),
        (Some(suffix), None) => text = format!("{text}, {suffix},"),
        (None, Some(given)) => text = format!("{text}, {given}"),
        (None, None) => {}
    }
    text
}

/// A spelling that reads back as `person`, if there is one. A literal name is braced
/// only if it would otherwise be read differently.
fn format_name(person: &Person, collaboration: bool) -> Option<String> {
    let (candidates, expected) = match person {
        Person::Literal(name) => {
            let name = name.as_str();
            ([name.to_owned(), format!("{{{name}}}")], person.clone())
        }
        Person::Personal(name) => {
            let text = join_parts(name);
            let owned = |part: Option<&str>| part.filter(|p| !p.is_empty()).map(str::to_owned);
            let expected = Person::personal(
                name.family(),
                owned(name.given()),
                owned(name.prefix()),
                owned(name.suffix()),
            )
            .ok()?;
            // A trailing comma keeps several words together as the family name.
            ([text.clone(), format!("{text},")], expected)
        }
    };
    candidates.into_iter().find(|text| {
        text.trim() == text
            && text != "others"
            && split_names(text).len() == 1
            && !has_bare_and(text)
            && read_name(text, collaboration).is_ok_and(|read| read == expected)
    })
}

/// What is written, when loss is allowed, for a name without a faithful spelling.
fn unfaithful(person: &Person) -> String {
    match person {
        Person::Literal(name) => format!("{{{}}}", name.as_str()),
        Person::Personal(name) => join_parts(name),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::path::Path;

    use super::super::json::{parse, render};
    use super::*;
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
        name_in(text, false)
    }

    fn name_in(text: &str, collaboration: bool) -> Person {
        read_name(text, collaboration).ok().unwrap()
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
    fn bibtex_name_forms() {
        let waals = person("Waals", Some("Johannes D."), Some("van der"), None);
        assert_eq!(name("Johannes D. van der Waals"), waals);
        assert_eq!(name("van der Waals, Johannes D."), waals);
        assert_eq!(
            name("Ford, Jr., Henry"),
            person("Ford", Some("Henry"), None, Some("Jr."))
        );
        assert_eq!(
            name("Charles Louis de la Vall{\\'e}e Poussin"),
            person(
                "Vall{\\'e}e Poussin",
                Some("Charles Louis"),
                Some("de la"),
                None
            )
        );
        assert_eq!(name("Einstein"), person("Einstein", None, None, None));
        assert_eq!(
            name("{\\O}rsted, H. C."),
            person("{\\O}rsted", Some("H. C."), None, None)
        );
        assert_eq!(
            name("{Pierre Auger Collaboration}"),
            Person::literal("Pierre Auger Collaboration").unwrap()
        );
        assert!(read_name("a, b, c, d", false).is_err());
    }

    #[test]
    fn names_are_reported_when_ambiguous() {
        let text = r#"[{"key": "a", "type": "misc",
            "fields": {"author": ["LIGO Scientific Collaboration"]}}]"#;
        let parsed = parse(text.as_bytes(), &ParseOptions::default()).unwrap();
        assert_eq!(parsed.diagnostics[0].code(), "name.ambiguous");
        assert_eq!(parsed.diagnostics[0].entry(), Some("a"));
    }

    #[test]
    fn written_names_read_back() {
        let people = [
            person("Waals", Some("J."), Some("van der"), None),
            person("Ford", Some("H."), None, Some("Jr.")),
            person("Ford", None, None, Some("III")),
            person("Van Beethoven", None, None, None),
            Person::literal("Pierre Auger Collaboration").unwrap(),
            Person::literal("Barnes and Noble").unwrap(),
            Person::literal("NASA").unwrap(),
            Person::literal("{CMS}").unwrap(),
        ];
        for collaboration in [false, true] {
            for p in &people {
                let text = format_name(p, collaboration).unwrap();
                assert_eq!(&name_in(&text, collaboration), p, "{text}");
            }
        }
        assert_eq!(
            format_name(&people[6], true).as_deref(),
            Some("NASA"),
            "braces only where needed"
        );
        let odd = person("Beethoven", Some("L."), Some("Van"), None);
        assert_eq!(format_name(&odd, false), None);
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
    fn only_a_lone_command_group_is_not_protection() {
        let school = Person::literal("\\'Ecole Polytechnique").unwrap();
        assert_eq!(name("{\\'Ecole Polytechnique}"), school);
        assert_eq!(
            format_name(&school, false).as_deref(),
            Some("{\\'Ecole Polytechnique}")
        );
        for lone in ["{\\O}", "{\\'E}", "{\\'{E}}", "{\\v S}", "{\\v{S}}"] {
            assert_eq!(name(lone), person(lone, None, None, None), "{lone}");
        }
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
