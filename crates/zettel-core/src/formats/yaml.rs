//! YAML reader and writer (docs/design/model.md section 4.4). YAML holds the tree of the
//! JSON layouts: the reader builds a [`Node`] and hands it to [`from_node`], and the
//! writer emits the result of [`to_node`].
//!
//! Reading uses the parser of serde-saphyr (`serde_saphyr::granit_parser`) rather than its
//! typed deserializer. The typed deserializer resolves plain scalars with YAML 1.1 rules:
//! `no` becomes `false`, `01` becomes `1.0`, and `1.10` becomes `1.1`. It also loses the
//! source text, which the model needs, because a plain scalar in a string position is its
//! literal text. Writing uses serde-saphyr's serializer, which double-quotes strings.

use std::borrow::Cow;

use serde::Serialize;
use serde::ser::{SerializeMap, SerializeSeq, Serializer};
use serde_json::{Number, Value};
use serde_saphyr::DoubleQuoted;
use serde_saphyr::granit_parser::{Event, Parser, ScalarStyle, Span, StrInput, Tag};

use super::json::{Node, from_node, to_node};
use crate::{
    Bibliography, Diagnostic, Failure, Location, ParseOptions, Parsed, RenderOptions, Severity,
};

/// Deepest nesting of collections, as serde_json allows.
const MAX_DEPTH: usize = 128;

/// The namespace of the YAML core tags, and the tag of a string.
const CORE_TAG: &str = "tag:yaml.org,2002:";

pub(crate) fn parse(input: &[u8], options: &ParseOptions) -> Result<Parsed<Bibliography>, Failure> {
    // A byte order mark is accepted and dropped, as in JSON.
    let input = input.strip_prefix(b"\xef\xbb\xbf").unwrap_or(input);
    let text = std::str::from_utf8(input).map_err(|error| {
        Diagnostic::new(
            "encoding.notUtf8",
            Severity::Error,
            "the input is not valid UTF-8",
        )
        .at(Location::from_offset(input, error.valid_up_to()))
    })?;
    let node = Tree {
        text,
        events: Parser::new_from_str(text),
    }
    .document()?;
    from_node(&node, options)
}

pub(crate) fn render(
    bibliography: &Bibliography,
    options: &RenderOptions,
) -> Result<Parsed<Vec<u8>>, Failure> {
    let Parsed { value, diagnostics } = to_node(bibliography, options)?;
    let mut text = serde_saphyr::to_string(&Quoted(&value))
        .map_err(|error| Diagnostic::new("yaml.write", Severity::Error, error.to_string()))?;
    if !text.ends_with('\n') {
        text.push('\n');
    }
    Ok(Parsed {
        value: text.into_bytes(),
        diagnostics,
    })
}

/// Turns the events of one YAML document into a [`Node`], refusing what the model cannot
/// hold: anchors, aliases, tags other than `!!str`, merge keys, complex keys, several
/// documents, numbers that JSON cannot express, and deeper nesting than `MAX_DEPTH`.
struct Tree<'a> {
    text: &'a str,
    events: Parser<'a, StrInput<'a>>,
}

impl<'a> Tree<'a> {
    fn document(&mut self) -> Result<Node, Failure> {
        let mut root = None;
        loop {
            let (event, span) = self.next()?;
            match event {
                Event::StreamStart { .. } | Event::DocumentEnd { .. } => {}
                Event::StreamEnd { .. } => return Ok(root.unwrap_or(Node::Null)),
                Event::DocumentStart { .. } => {
                    if root.is_some() {
                        return Err(self.fail(
                            "yaml.multipleDocuments",
                            "the input holds more than one YAML document",
                            offset(&span),
                        ));
                    }
                    let (event, span) = self.next()?;
                    root = Some(self.node(event, span, 0)?);
                }
                _ => return Err(self.unexpected(&span)),
            }
        }
    }

    /// The next event that is not a comment.
    fn next(&mut self) -> Result<(Event<'a>, Span), Failure> {
        loop {
            match self.events.next() {
                Some(Ok((Event::Comment { .. }, _))) => {}
                Some(Ok(item)) => return Ok(item),
                Some(Err(error)) => {
                    let offset = error.marker().byte_offset().unwrap_or(0);
                    return Err(self.fail("yaml.syntax", error.info(), offset));
                }
                None => {
                    let end = self.text.len();
                    return Err(self.fail("yaml.syntax", "the document ends early", end));
                }
            }
        }
    }

    fn node(&mut self, event: Event<'a>, span: Span, depth: usize) -> Result<Node, Failure> {
        match event {
            Event::Scalar {
                value,
                style,
                anchor_id,
                tag,
                ..
            } => {
                let at = offset(&span);
                self.anchor(anchor_id, at)?;
                let string_tag = self.tag(tag.as_deref(), at)?;
                self.scalar(value, style, string_tag, at)
            }
            Event::SequenceStart { anchor_id, tag, .. } => {
                let at = offset(&span);
                self.anchor(anchor_id, at)?;
                self.tag(tag.as_deref(), at)?;
                self.nest(depth, at)?;
                let mut items = Vec::new();
                loop {
                    let (event, span) = self.next()?;
                    if let Event::SequenceEnd { .. } = event {
                        return Ok(Node::Array(items));
                    }
                    items.push(self.node(event, span, depth + 1)?);
                }
            }
            Event::Alias { .. } | Event::UnresolvedAlias { .. } => Err(self.alias(&span)),
            Event::MappingStart { anchor_id, tag, .. } => {
                let at = offset(&span);
                self.anchor(anchor_id, at)?;
                self.tag(tag.as_deref(), at)?;
                self.nest(depth, at)?;
                let mut members = Vec::new();
                loop {
                    let (event, span) = self.next()?;
                    if let Event::MappingEnd { .. } = event {
                        return Ok(Node::Object(members));
                    }
                    let name = self.key(event, &span)?;
                    let (event, span) = self.next()?;
                    members.push((name, self.node(event, span, depth + 1)?));
                }
            }
            _ => Err(self.unexpected(&span)),
        }
    }

    /// A mapping key: a scalar whose text is its name. Merge keys are refused.
    fn key(&mut self, event: Event<'a>, span: &Span) -> Result<String, Failure> {
        if let Event::Alias { .. } | Event::UnresolvedAlias { .. } = event {
            return Err(self.alias(span));
        }
        let Event::Scalar {
            value,
            style,
            anchor_id,
            tag,
            ..
        } = event
        else {
            return Err(self.fail(
                "yaml.complexKey",
                "a mapping key must be a scalar",
                offset(span),
            ));
        };
        let at = offset(span);
        self.anchor(anchor_id, at)?;
        let string_tag = self.tag(tag.as_deref(), at)?;
        if matches!(style, ScalarStyle::Plain { .. }) && !string_tag && value == "<<" {
            return Err(self.fail("yaml.mergeKey", "merge keys (`<<`) are not accepted", at));
        }
        Ok(value.into_owned())
    }

    fn scalar(
        &self,
        value: Cow<'a, str>,
        style: ScalarStyle,
        string_tag: bool,
        at: usize,
    ) -> Result<Node, Failure> {
        if !matches!(style, ScalarStyle::Plain { .. }) || string_tag {
            return Ok(Node::String(value.into_owned()));
        }
        match resolve(&value) {
            Ok(resolved) => Ok(Node::Plain {
                text: value.into_owned(),
                resolved,
            }),
            Err(Refusal::IntegerOutOfRange) => Err(self.fail(
                "yaml.integerOutOfRange",
                format!(
                    "the integer {value} does not fit in 64 bits and would be rounded: \
                     write it in quotes"
                ),
                at,
            )),
            Err(Refusal::NonFinite) => Err(self.fail(
                "yaml.nonFiniteFloat",
                format!(
                    "{value} is not a finite number, which JSON cannot express: \
                     write it in quotes"
                ),
                at,
            )),
        }
    }

    fn alias(&self, span: &Span) -> Failure {
        self.fail("yaml.alias", "aliases are not accepted", offset(span))
    }

    fn anchor(&self, anchor_id: usize, at: usize) -> Result<(), Failure> {
        if anchor_id == 0 {
            return Ok(());
        }
        Err(self.fail("yaml.anchor", "anchors are not accepted", at))
    }

    /// Whether the node has the `!!str` tag. Any other tag is refused.
    fn tag(&self, tag: Option<&Tag>, at: usize) -> Result<bool, Failure> {
        match tag {
            None => Ok(false),
            Some(tag) if tag.handle() == CORE_TAG && tag.suffix() == "str" => Ok(true),
            Some(_) => Err(self.fail(
                "yaml.tag",
                "only the `!!str` tag is accepted; other tags are not",
                at,
            )),
        }
    }

    fn nest(&self, depth: usize, at: usize) -> Result<(), Failure> {
        if depth >= MAX_DEPTH {
            return Err(self.fail(
                "yaml.nestingTooDeep",
                format!("collections are nested more than {MAX_DEPTH} levels deep"),
                at,
            ));
        }
        Ok(())
    }

    fn unexpected(&self, span: &Span) -> Failure {
        self.fail(
            "yaml.syntax",
            "the document has an unexpected structure",
            offset(span),
        )
    }

    fn fail(&self, code: &'static str, message: impl Into<String>, at: usize) -> Failure {
        Diagnostic::new(code, Severity::Error, message)
            .at(Location::from_offset(self.text.as_bytes(), at))
            .into()
    }
}

fn offset(span: &Span) -> usize {
    span.start.byte_offset().unwrap_or(0)
}

/// Why a plain scalar cannot be read as a number.
enum Refusal {
    IntegerOutOfRange,
    NonFinite,
}

/// The value of a plain scalar under the YAML 1.2 core schema. Its text is used in string
/// positions, so this serves only `schemaVersion`, `others`, the null test, and extension
/// values. Numbers that JSON cannot hold are refused, as the JSON reader refuses them.
fn resolve(text: &str) -> Result<Value, Refusal> {
    match text {
        "" | "~" | "null" | "Null" | "NULL" => return Ok(Value::Null),
        "true" | "True" | "TRUE" => return Ok(Value::Bool(true)),
        "false" | "False" | "FALSE" => return Ok(Value::Bool(false)),
        ".inf" | ".Inf" | ".INF" | "+.inf" | "+.Inf" | "+.INF" | "-.inf" | "-.Inf" | "-.INF"
        | ".nan" | ".NaN" | ".NAN" => return Err(Refusal::NonFinite),
        _ => {}
    }
    let in_radix = |digits: &str, base: u32| {
        (!digits.is_empty() && digits.chars().all(|c| c.is_digit(base)))
            .then(|| u64::from_str_radix(digits, base).map_err(|_| Refusal::IntegerOutOfRange))
    };
    if let Some(value) = text.strip_prefix("0o").and_then(|d| in_radix(d, 8)) {
        return value.map(Value::from);
    }
    if let Some(value) = text.strip_prefix("0x").and_then(|d| in_radix(d, 16)) {
        return value.map(Value::from);
    }
    let unsigned = text.strip_prefix(['+', '-']).unwrap_or(text);
    if is_digits(unsigned) {
        return match text.parse::<i64>() {
            Ok(value) => Ok(Value::from(value)),
            Err(_) => text
                .parse::<u64>()
                .map(Value::from)
                .map_err(|_| Refusal::IntegerOutOfRange),
        };
    }
    if is_float(unsigned) {
        let value: f64 = text.parse().map_err(|_| Refusal::NonFinite)?;
        return Number::from_f64(value)
            .map(Value::Number)
            .ok_or(Refusal::NonFinite);
    }
    Ok(Value::String(text.to_owned()))
}

fn is_digits(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit())
}

/// `\.[0-9]+|[0-9]+(\.[0-9]*)?` followed by an optional `[eE][-+]?[0-9]+`, unsigned.
fn is_float(text: &str) -> bool {
    let (mantissa, exponent) = match text.find(['e', 'E']) {
        Some(i) => (&text[..i], Some(&text[i + 1..])),
        None => (text, None),
    };
    let mantissa_ok = match mantissa.split_once('.') {
        Some(("", fraction)) => is_digits(fraction),
        Some((whole, fraction)) => is_digits(whole) && (fraction.is_empty() || is_digits(fraction)),
        None => is_digits(mantissa),
    };
    let exponent_ok = exponent.is_none_or(|e| {
        let digits = e.strip_prefix(['+', '-']).unwrap_or(e);
        is_digits(digits)
    });
    mantissa_ok && exponent_ok
}

/// Serialises a [`Node`] with every string double-quoted.
struct Quoted<'a>(&'a Node);

impl Serialize for Quoted<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self.0 {
            Node::Null => serializer.serialize_unit(),
            Node::Bool(b) => serializer.serialize_bool(*b),
            Node::Number(n) => n.serialize(serializer),
            Node::String(s) | Node::Plain { text: s, .. } => {
                DoubleQuoted(s.as_str()).serialize(serializer)
            }
            Node::Array(items) => {
                let mut seq = serializer.serialize_seq(Some(items.len()))?;
                for item in items {
                    seq.serialize_element(&Quoted(item))?;
                }
                seq.end()
            }
            Node::Object(members) => {
                let mut map = serializer.serialize_map(Some(members.len()))?;
                for (name, value) in members {
                    map.serialize_entry(&DoubleQuoted(name.as_str()), &Quoted(value))?;
                }
                map.end()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{FieldValue, Format, MacroMode, Profile};

    /// The record of `formats::json` tests, written in YAML.
    const EXAMPLE_YAML: &str = r#"schemaVersion: 1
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

    const EXAMPLE_JSON: &str = r#"{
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

    fn read_with(text: &str, options: &ParseOptions) -> Result<Parsed<Bibliography>, Failure> {
        parse(text.as_bytes(), options)
    }

    fn read(text: &str) -> Bibliography {
        read_with(text, &ParseOptions::default()).unwrap().value
    }

    fn permissive(text: &str) -> Parsed<Bibliography> {
        let options = ParseOptions {
            permissive: true,
            ..ParseOptions::default()
        };
        read_with(text, &options).unwrap()
    }

    fn codes(diagnostics: &[Diagnostic]) -> Vec<&'static str> {
        diagnostics.iter().map(Diagnostic::code).collect()
    }

    fn failure(text: &str) -> Vec<&'static str> {
        codes(
            &read_with(text, &ParseOptions::default())
                .unwrap_err()
                .diagnostics,
        )
    }

    fn write_yaml(bibliography: &Bibliography, options: &RenderOptions) -> String {
        String::from_utf8(render(bibliography, options).unwrap().value).unwrap()
    }

    fn write_json(bibliography: &Bibliography) -> String {
        let out = crate::render(bibliography, Format::Json, &RenderOptions::default()).unwrap();
        String::from_utf8(out.value).unwrap()
    }

    /// A version 1 document with one entry whose fields are `fields` (YAML text).
    fn entry_with(fields: &str) -> String {
        format!("schemaVersion: 1\nentries:\n  - key: a\n    type: misc\n    fields:\n{fields}")
    }

    /// The text of a field, which must be a plain text value.
    fn text_of(bibliography: &Bibliography, name: &str) -> String {
        match bibliography.entries()[0].get(name) {
            Some(FieldValue::Text(text)) => text.clone(),
            other => panic!("{name} is {other:?}"),
        }
    }

    #[test]
    fn plain_scalars_in_string_positions_stay_strings() {
        // YAML 1.1 would read these as booleans and numbers; the model reads the text.
        let text = "- key: a\n  type: misc\n  fields:\n    note: no\n    volume: 01\n    \
                    pages: 1e3\n    number: 1.10\n    month: on\n    year: yes\n    \
                    code: 0x1F\n    sign: +12\n    digits: 1_000\n    word: off\n";
        let bibliography = read(text);
        for (name, expected) in [
            ("note", "no"),
            ("volume", "01"),
            ("pages", "1e3"),
            ("number", "1.10"),
            ("month", "on"),
            ("year", "yes"),
            ("code", "0x1F"),
            ("sign", "+12"),
            ("digits", "1_000"),
            ("word", "off"),
        ] {
            assert_eq!(text_of(&bibliography, name), expected, "{name}");
        }
        // The canonical output quotes them, so reading it back gives the same text.
        let out = write_yaml(&bibliography, &RenderOptions::default());
        assert!(out.contains("\"01\"") && out.contains("\"no\""), "{out}");
        assert_eq!(read(&out), bibliography);
    }

    #[test]
    fn quoted_and_block_scalars_are_strings() {
        let text = entry_with(concat!(
            "      volume: \"01\"\n",
            "      note: !!str 01\n",
            "      abstract: |\n",
            "        line one\n",
        ));
        let bibliography = read(&text);
        assert_eq!(text_of(&bibliography, "volume"), "01");
        assert_eq!(text_of(&bibliography, "note"), "01");
        assert_eq!(text_of(&bibliography, "abstract"), "line one\n");
    }

    #[test]
    fn null_forms_are_rejected_with_a_hint() {
        for value in ["", " ~", " null"] {
            let text = entry_with(&format!("      note:{value}\n"));
            assert_eq!(failure(&text), ["schema.invalidType"], "{value:?}");
        }
    }

    #[test]
    fn version_1_reads_names_as_its_schema_says() {
        let name_string = entry_with("      author: \"Doe, J.\"\n");
        assert_eq!(failure(&name_string), ["schema.invalidType"]);
        let plain_name = entry_with("      author: Doe, J.\n");
        assert_eq!(failure(&plain_name), ["schema.invalidType"]);
        let legacy = "- key: a\n  type: misc\n  fields:\n    author: Doe, J.\n";
        let names = read(legacy).entries()[0].get("author").cloned();
        assert!(matches!(names, Some(FieldValue::Names(_))), "{names:?}");
    }

    #[test]
    fn legacy_name_strings_are_parsed_as_bibtex_names() {
        let legacy = "- key: a\n  type: misc\n  fields:\n    author:\n      - \"Einstein, A.\"\n      - others\n";
        let bibliography = read(legacy);
        let Some(FieldValue::Names(list)) = bibliography.entries()[0].get("author") else {
            panic!("author is not a name list");
        };
        assert_eq!(list.names().len(), 1);
        assert!(list.is_truncated());
    }

    #[test]
    fn schema_version_accepts_one_and_one_point_zero() {
        let one = "schemaVersion: 1\nentries: []\n";
        let float = "schemaVersion: 1.0\nentries: []\n";
        assert!(read_with(one, &ParseOptions::default()).is_ok());
        assert!(read_with(float, &ParseOptions::default()).is_ok());
        assert_eq!(
            failure("schemaVersion: \"1\"\nentries: []\n"),
            ["schema.invalidVersion"]
        );
        assert_eq!(
            failure("schemaVersion: 2\nentries: []\n"),
            ["schema.unsupportedVersion"]
        );
    }

    #[test]
    fn others_must_be_the_boolean_true() {
        let yes = "schemaVersion: 1\nentries:\n  - key: a\n    type: misc\n    fields:\n      author:\n        - others: yes\n";
        assert_eq!(failure(yes), ["schema.invalidType"]);
        let boolean = yes.replace("others: yes", "others: true");
        assert_eq!(read(&boolean).entries().len(), 1);
    }

    #[test]
    fn example_matches_the_json_reader_and_round_trips() {
        let from_yaml = read(EXAMPLE_YAML);
        let from_json = crate::parse(
            EXAMPLE_JSON.as_bytes(),
            Format::Json,
            &ParseOptions::default(),
        )
        .unwrap()
        .value;
        assert_eq!(from_yaml, from_json);
        let out = write_yaml(&from_yaml, &RenderOptions::default());
        assert_eq!(read(&out), from_yaml);
        assert_eq!(write_yaml(&read(&out), &RenderOptions::default()), out);
        assert_eq!(write_json(&read(&out)), write_json(&from_json));
        assert!(out.starts_with("schemaVersion: 1\n"), "{out}");
    }

    #[test]
    fn legacy_layout_round_trips() {
        let bibliography = read(EXAMPLE_YAML);
        let options = RenderOptions {
            profile: Profile::ZettelJl2,
            macros: MacroMode::Expand,
            ..RenderOptions::default()
        };
        let out = write_yaml(&bibliography, &options);
        assert!(out.starts_with("- key: \"example2026\"\n"), "{out}");
        let back = read(&out);
        assert_eq!(text_of(&back, "month"), "jan");
        assert_eq!(write_yaml(&back, &options), out);
    }

    #[test]
    fn extension_numbers_are_numbers_and_large_ones_are_exact() {
        let text = "schemaVersion: 1\nextensions:\n  big: 18446744073709551615\n  small: -9223372036854775808\n  ratio: 1e3\nentries: []\n";
        let out = write_json(&read(text));
        assert!(out.contains("\"big\": 18446744073709551615"), "{out}");
        assert!(out.contains("\"small\": -9223372036854775808"), "{out}");
        assert!(out.contains("\"ratio\": 1000.0"), "{out}");
    }

    #[test]
    fn integers_beyond_64_bits_are_rejected_not_rounded() {
        let above = entry_with("      pages: 18446744073709551616\n");
        assert_eq!(failure(&above), ["yaml.integerOutOfRange"]);
        let below = "schemaVersion: 1\nextensions:\n  n: -9223372036854775809\nentries: []\n";
        assert_eq!(failure(below), ["yaml.integerOutOfRange"]);
        let hex = entry_with("      code: 0x1FFFFFFFFFFFFFFFF\n");
        assert_eq!(failure(&hex), ["yaml.integerOutOfRange"]);
    }

    #[test]
    fn non_finite_floats_are_rejected() {
        for value in [".inf", ".NaN", "1e999"] {
            let text = entry_with(&format!("      pages: {value}\n"));
            assert_eq!(failure(&text), ["yaml.nonFiniteFloat"], "{value}");
        }
    }

    #[test]
    fn anchors_aliases_tags_merge_keys_and_complex_keys_are_rejected() {
        let anchor = entry_with("      note: &a \"x\"\n");
        assert_eq!(failure(&anchor), ["yaml.anchor"]);
        let alias =
            "schemaVersion: 1\nentries:\n  - key: a\n    type: misc\n    fields:\n      note: *a\n";
        assert_eq!(failure(alias), ["yaml.syntax"]);
        let tag = entry_with("      note: !custom x\n");
        assert_eq!(failure(&tag), ["yaml.tag"]);
        let merge = "schemaVersion: 1\nentries:\n  - key: a\n    type: misc\n    fields:\n      <<: {note: x}\n";
        assert_eq!(failure(merge), ["yaml.mergeKey"]);
        let complex = entry_with("      ? [a]\n      : b\n");
        assert_eq!(failure(&complex), ["yaml.complexKey"]);
    }

    #[test]
    fn duplicate_keys_are_reported_and_several_documents_refused() {
        let duplicate = entry_with("      note: a\n      note: b\n");
        assert_eq!(failure(&duplicate), ["schema.duplicateMember"]);
        let documents = "schemaVersion: 1\nentries: []\n---\nschemaVersion: 1\nentries: []\n";
        assert_eq!(failure(documents), ["yaml.multipleDocuments"]);
    }

    #[test]
    fn a_byte_order_mark_is_dropped_and_bad_utf8_refused() {
        let mut with_bom = b"\xef\xbb\xbf".to_vec();
        with_bom.extend_from_slice(EXAMPLE_YAML.as_bytes());
        let bibliography = parse(&with_bom, &ParseOptions::default()).unwrap().value;
        assert_eq!(bibliography, read(EXAMPLE_YAML));
        let bad = b"schemaVersion: 1\nentries: [\xff]\n";
        let codes = codes(
            &parse(bad, &ParseOptions::default())
                .unwrap_err()
                .diagnostics,
        );
        assert_eq!(codes, ["encoding.notUtf8"]);
    }

    #[test]
    fn nesting_is_limited() {
        let deep = format!("{}{}", "[".repeat(MAX_DEPTH + 1), "]".repeat(MAX_DEPTH + 1));
        let text = format!("schemaVersion: 1\nextensions:\n  deep: {deep}\nentries: []\n");
        assert_eq!(failure(&text), ["yaml.nestingTooDeep"]);
    }

    #[test]
    fn permissive_reading_repairs_names_as_json_does() {
        let text = entry_with("      author: \"Doe, J.\"\n");
        let parsed = permissive(&text);
        assert!(
            parsed
                .diagnostics
                .iter()
                .any(|d| d.code() == "schema.invalidType")
        );
    }

    #[test]
    fn fixture_yaml_library_read_write_reaches_a_fixed_point() {
        // fixtures/cases/yaml-library-read-write: JSON input, YAML output, read back.
        let input = include_str!("../../../../fixtures/cases/yaml-library-read-write/input.json");
        let library = crate::parse(input.as_bytes(), Format::Json, &ParseOptions::default())
            .unwrap()
            .value;
        let out = write_yaml(&library, &RenderOptions::default());
        let back = read(&out);
        assert_eq!(back.entries().len(), 2);
        assert_eq!(back.entries()[0].key().as_str(), "Einstein1905");
        assert_eq!(back.entries()[1].key().as_str(), "Misner1973");
        assert_eq!(text_of(&back, "year"), "1905");
        assert_eq!(back, library);
    }

    #[test]
    fn fixture_sample_yaml_references_are_read() {
        // fixtures/cases/yaml-sample-fixture-references, on fixtures/data/references.yml.
        let input = include_str!("../../../../fixtures/data/references.yml");
        let bibliography = read(input);
        let keys: Vec<_> = bibliography
            .entries()
            .iter()
            .map(|e| e.key().as_str())
            .collect();
        assert!(keys.contains(&"einstein1905a"), "{keys:?}");
        assert!(keys.contains(&"friedmann1922a"), "{keys:?}");
        let einstein = &bibliography.entries()[0];
        assert_eq!(einstein.key().as_str(), "einstein1905a");
        assert_eq!(text_of(&bibliography, "journal"), "Annalen der Physik");
    }

    #[test]
    fn fixture_escaping_yaml_input_keeps_its_text() {
        // fixtures/cases/escaping-legacy-yaml-ampersand, the YAML half only: its checks
        // on the BibTeX output need the BibTeX reader and are not run here.
        let input =
            include_str!("../../../../fixtures/cases/escaping-legacy-yaml-ampersand/input.yml");
        let bibliography = read(input);
        let entry = &bibliography.entries()[0];
        assert_eq!(
            text_of(&bibliography, "title"),
            r"Gamma rays \& neutrinos & the $\gamma$-ray sky"
        );
        assert_eq!(
            text_of(&bibliography, "journal"),
            r"Astronomy \& Astrophysics"
        );
        assert_eq!(entry.key().as_str(), "legacy2020a");
    }
}
