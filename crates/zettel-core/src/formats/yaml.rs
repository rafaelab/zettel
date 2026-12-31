//! YAML reader and writer (docs/design/model.md section 4.4).
//! YAML holds the tree of the JSON layouts: the reader builds a [`Node`] and hands it to [`fromNode`], and the writer emits the result of [`toNode`].
//!
//! Reading uses the parser of serde-saphyr (`serde_saphyr::granit_parser`) rather than its typed deserializer.
//! The typed deserializer resolves plain scalars with YAML 1.1 rules: `no` becomes `false`, `01` becomes `1.0`, and `1.10` becomes `1.1`.
//! It also loses the source text, which the model needs, because a plain scalar in a string position is its literal text.
//! Writing uses serde-saphyr's serializer, which double-quotes strings.

use std::borrow::Cow;

use serde::Serialize;
use serde::ser::{SerializeMap, SerializeSeq, Serializer};
use serde_json::{Number, Value};
use serde_saphyr::DoubleQuoted;
use serde_saphyr::granit_parser::{Event, Parser, ScalarStyle, Span, StrInput, Tag};

use super::json::{Node, fromNode, layout, toNode};
use crate::{Bibliography, Diagnostic, Failure, Location, ParseOptions, Parsed, Profile, RenderOptions, Severity};

/// Deepest nesting of collections, as serde_json allows.
const maxDepth: usize = 128;

/// The namespace of the YAML core tags, and the tag of a string.
const coreTag: &str = "tag:yaml.org,2002:";

/// Parses YAML text in either layout into a [`Bibliography`].
///
/// A byte order mark is dropped. The text is parsed into a [`Node`] by [`Tree`], then read by [`fromNode`].
///
/// # Inputs
/// - `input`: the bytes of the document.
/// - `options`: how strictly the document is read.
///
/// # Output
/// Returns the bibliography with the diagnostics of the reading.
///
/// # Errors
/// Returns [`Failure`] if the input is not UTF-8, is not a YAML document the model can hold, or does not read under `options`.
pub(crate) fn parse(input: &[u8], options: &ParseOptions) -> Result<Parsed<Bibliography>, Failure> {
	// A byte order mark is accepted and dropped, as in JSON.
	let input = input.strip_prefix(b"\xef\xbb\xbf").unwrap_or(input);
	let text = std::str::from_utf8(input).map_err(|error| Diagnostic::new("encoding.notUtf8", Severity::Error, "the input is not valid UTF-8").at(Location::fromOffset(input, error.valid_up_to())))?;
	let node = Tree { text, events: Parser::new_from_str(text) }.document()?;
	fromNode(&node, options)
}

/// Detects the layout of a YAML document.
///
/// The document is parsed into a [`Node`] and then passed to [`layout`]. A byte order mark is dropped, as in [`parse`].
///
/// # Inputs
/// - `input`: the bytes of the document.
///
/// # Output
/// Returns the layout, or `None` when the input is not UTF-8 or the document cannot be parsed into a [`Node`].
pub(crate) fn profileOf(input: &[u8]) -> Option<Profile> {
	let input = input.strip_prefix(b"\xef\xbb\xbf").unwrap_or(input);
	let text = std::str::from_utf8(input).ok()?;
	let mut tree = Tree { text, events: Parser::new_from_str(text) };
	tree.document().ok().map(|node| layout(&node))
}

/// Renders a bibliography as YAML in the layout of `options.profile`.
///
/// The tree from [`toNode`] is serialised with every string double-quoted. A final newline is added when missing.
///
/// # Inputs
/// - `bibliography`: the bibliography to write.
/// - `options`: the layout, macro handling, and loss policy of the output.
///
/// # Output
/// Returns the UTF-8 bytes of the document, with the diagnostics of the conversion.
///
/// # Errors
/// Returns [`Failure`] if the conversion is blocked, or if serialisation fails.
pub(crate) fn render(bibliography: &Bibliography, options: &RenderOptions) -> Result<Parsed<Vec<u8>>, Failure> {
	let Parsed { value, diagnostics } = toNode(bibliography, options)?;
	let mut text = serde_saphyr::to_string(&Quoted(&value)).map_err(|error| Diagnostic::new("yaml.write", Severity::Error, error.to_string()))?;
	if !text.ends_with('\n') {
		text.push('\n');
	}
	Ok(Parsed { value: text.into_bytes(), diagnostics })
}

/// Turns the events of one YAML document into a [`Node`], refusing what the model cannot hold: anchors, aliases, tags other than `!!str`, merge keys, complex keys, several documents, numbers that JSON cannot express, and deeper nesting than `maxDepth`.
///
/// `text` is the source, which locates errors. `events` is the event stream of the parser.
struct Tree<'a> {
	text: &'a str,
	events: Parser<'a, StrInput<'a>>,
}

impl<'a> Tree<'a> {
	/// Reads the single YAML document of the input.
	///
	/// # Output
	/// Returns the root node. An empty stream gives [`Node::Null`].
	///
	/// # Errors
	/// Returns [`Failure`] if the stream holds more than one document, or the document is malformed or refused.
	fn document(&mut self) -> Result<Node, Failure> {
		let mut root = None;
		loop {
			let (event, span) = self.next()?;
			match event {
				Event::StreamStart { .. } | Event::DocumentEnd { .. } => {}
				Event::StreamEnd { .. } => return Ok(root.unwrap_or(Node::Null)),
				Event::DocumentStart { .. } => {
					if root.is_some() {
						return Err(self.fail("yaml.multipleDocuments", "the input holds more than one YAML document", offset(&span)));
					}
					let (event, span) = self.next()?;
					root = Some(self.node(event, span, 0)?);
				}
				_ => return Err(self.unexpected(&span)),
			}
		}
	}

	/// The next event that is not a comment.
	///
	/// # Output
	/// Returns the event and its span.
	///
	/// # Errors
	/// Returns [`Failure`] if the parser fails, or if the stream ends early.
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

	/// Builds the node that begins with `event`, reading the events of any collection it opens.
	///
	/// # Inputs
	/// - `event`: the event that begins the node.
	/// - `span`: the span of `event`.
	/// - `depth`: how many collections enclose the node.
	///
	/// # Output
	/// Returns the node.
	///
	/// # Errors
	/// Returns [`Failure`] for an alias, a refused anchor, tag or nesting, an unexpected event, or a refused scalar.
	fn node(&mut self, event: Event<'a>, span: Span, depth: usize) -> Result<Node, Failure> {
		match event {
			Event::Scalar { value, style, anchor_id, tag, .. } => {
				let at = offset(&span);
				self.anchor(anchor_id, at)?;
				let stringTag = self.tag(tag.as_deref(), at)?;
				self.scalar(value, style, stringTag, at)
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
	///
	/// # Inputs
	/// - `event`: the event of the key.
	/// - `span`: the span of `event`.
	///
	/// # Output
	/// Returns the text of the key, as written.
	///
	/// # Errors
	/// Returns [`Failure`] for an alias, a refused anchor or tag, a merge key, or a key that is not a scalar.
	fn key(&mut self, event: Event<'a>, span: &Span) -> Result<String, Failure> {
		if let Event::Alias { .. } | Event::UnresolvedAlias { .. } = event {
			return Err(self.alias(span));
		}
		let Event::Scalar { value, style, anchor_id, tag, .. } = event else {
			return Err(self.fail("yaml.complexKey", "a mapping key must be a scalar", offset(span)));
		};
		let at = offset(span);
		self.anchor(anchor_id, at)?;
		let stringTag = self.tag(tag.as_deref(), at)?;
		if matches!(style, ScalarStyle::Plain { .. }) && !stringTag && value == "<<" {
			return Err(self.fail("yaml.mergeKey", "merge keys (`<<`) are not accepted", at));
		}
		Ok(value.into_owned())
	}

	/// Builds the node of a scalar.
	///
	/// A quoted or block scalar, or one tagged `!!str`, is a string. A plain scalar keeps its text and its resolved value, as a [`Node::Plain`], unless its number cannot be held.
	///
	/// # Inputs
	/// - `value`: the text of the scalar.
	/// - `style`: how the scalar was written.
	/// - `stringTag`: whether the scalar carries the `!!str` tag.
	/// - `at`: byte offset of the scalar, for errors.
	///
	/// # Output
	/// Returns the node.
	///
	/// # Errors
	/// Returns [`Failure`] if a plain integer does not fit in 64 bits, or a plain float is not finite.
	fn scalar(&self, value: Cow<'a, str>, style: ScalarStyle, stringTag: bool, at: usize) -> Result<Node, Failure> {
		if !matches!(style, ScalarStyle::Plain { .. }) || stringTag {
			return Ok(Node::String(value.into_owned()));
		}
		match resolve(&value) {
			Ok(resolved) => Ok(Node::Plain { text: value.into_owned(), resolved }),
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

	/// Refuses an alias.
	///
	/// # Inputs
	/// - `span`: the span of the alias.
	///
	/// # Output
	/// Returns the failure to report.
	fn alias(&self, span: &Span) -> Failure {
		self.fail("yaml.alias", "aliases are not accepted", offset(span))
	}

	/// Refuses an anchor. An anchor id of zero means that the node has no anchor.
	///
	/// # Inputs
	/// - `anchorId`: the anchor id reported by the parser.
	/// - `at`: byte offset of the node, for errors.
	///
	/// # Output
	/// Returns `Ok(())` when there is no anchor, and otherwise the failure to report.
	fn anchor(&self, anchorId: usize, at: usize) -> Result<(), Failure> {
		if anchorId == 0 {
			return Ok(());
		}
		Err(self.fail("yaml.anchor", "anchors are not accepted", at))
	}

	/// Whether the node has the `!!str` tag. Any other tag is refused.
	///
	/// # Inputs
	/// - `tag`: the tag of the node, if it has one.
	/// - `at`: byte offset of the node, for errors.
	///
	/// # Output
	/// Returns `true` for `!!str`, and `false` when there is no tag.
	///
	/// # Errors
	/// Returns [`Failure`] for any other tag.
	fn tag(&self, tag: Option<&Tag>, at: usize) -> Result<bool, Failure> {
		match tag {
			None => Ok(false),
			Some(tag) if tag.handle() == coreTag && tag.suffix() == "str" => Ok(true),
			Some(_) => Err(self.fail("yaml.tag", "only the `!!str` tag is accepted; other tags are not", at)),
		}
	}

	/// Refuses a collection that is nested too deeply.
	///
	/// # Inputs
	/// - `depth`: how many collections enclose the new one.
	/// - `at`: byte offset of the new collection, for errors.
	///
	/// # Output
	/// Returns `Ok(())` when `depth` is below `maxDepth`, and otherwise the failure to report.
	fn nest(&self, depth: usize, at: usize) -> Result<(), Failure> {
		if depth >= maxDepth {
			return Err(self.fail("yaml.nestingTooDeep", format!("collections are nested more than {maxDepth} levels deep"), at));
		}
		Ok(())
	}

	/// Refuses an event that does not fit the structure of a document.
	///
	/// # Inputs
	/// - `span`: the span of the event.
	///
	/// # Output
	/// Returns the failure to report.
	fn unexpected(&self, span: &Span) -> Failure {
		self.fail("yaml.syntax", "the document has an unexpected structure", offset(span))
	}

	/// Builds an error diagnostic, located in the source.
	///
	/// # Inputs
	/// - `code`: the stable code of the error.
	/// - `message`: the text shown to the user.
	/// - `at`: byte offset in the source.
	///
	/// # Output
	/// Returns the failure holding the diagnostic.
	fn fail(&self, code: &'static str, message: impl Into<String>, at: usize) -> Failure {
		Diagnostic::new(code, Severity::Error, message).at(Location::fromOffset(self.text.as_bytes(), at)).into()
	}
}

/// The byte offset where `span` starts.
///
/// # Inputs
/// - `span`: the span to locate.
///
/// # Output
/// Returns the start offset, or zero when the parser gives none.
fn offset(span: &Span) -> usize {
	span.start.byte_offset().unwrap_or(0)
}

/// Why a plain scalar cannot be read as a number.
enum Refusal {
	IntegerOutOfRange,
	NonFinite,
}

/// The value of a plain scalar under the YAML 1.2 core schema.
/// Its text is used in string positions, so this serves only `schemaVersion`, `others`, the null test, and extension values.
/// Numbers that JSON cannot hold are refused, as the JSON reader refuses them.
///
/// # Inputs
/// - `text`: the text of the plain scalar.
///
/// # Output
/// Returns the resolved value. Plain text that is no other type resolves to a string.
///
/// # Errors
/// Returns [`Refusal::IntegerOutOfRange`] for an integer that does not fit in 64 bits, and [`Refusal::NonFinite`] for an infinite or NaN float, or a float that overflows.
fn resolve(text: &str) -> Result<Value, Refusal> {
	match text {
		"" | "~" | "null" | "Null" | "NULL" => return Ok(Value::Null),
		"true" | "True" | "TRUE" => return Ok(Value::Bool(true)),
		"false" | "False" | "FALSE" => return Ok(Value::Bool(false)),
		".inf" | ".Inf" | ".INF" | "+.inf" | "+.Inf" | "+.INF" | "-.inf" | "-.Inf" | "-.INF" | ".nan" | ".NaN" | ".NAN" => return Err(Refusal::NonFinite),
		_ => {}
	}
	let inRadix = |digits: &str, base: u32| (!digits.is_empty() && digits.chars().all(|c| c.is_digit(base))).then(|| u64::from_str_radix(digits, base).map_err(|_| Refusal::IntegerOutOfRange));
	if let Some(value) = text.strip_prefix("0o").and_then(|d| inRadix(d, 8)) {
		return value.map(Value::from);
	}
	if let Some(value) = text.strip_prefix("0x").and_then(|d| inRadix(d, 16)) {
		return value.map(Value::from);
	}
	let unsigned = text.strip_prefix(['+', '-']).unwrap_or(text);
	if isDigits(unsigned) {
		return match text.parse::<i64>() {
			Ok(value) => Ok(Value::from(value)),
			Err(_) => text.parse::<u64>().map(Value::from).map_err(|_| Refusal::IntegerOutOfRange),
		};
	}
	if isFloat(unsigned) {
		let value: f64 = text.parse().map_err(|_| Refusal::NonFinite)?;
		return Number::from_f64(value).map(Value::Number).ok_or(Refusal::NonFinite);
	}
	Ok(Value::String(text.to_owned()))
}

/// Whether `text` is one or more ASCII digits.
///
/// # Inputs
/// - `text`: the text to test.
///
/// # Output
/// Returns `false` for the empty text.
fn isDigits(text: &str) -> bool {
	!text.is_empty() && text.bytes().all(|b| b.is_ascii_digit())
}

/// Whether `text` is an unsigned float in the YAML core schema form.
///
/// The form is `\.[0-9]+|[0-9]+(\.[0-9]*)?` followed by an optional `[eE][-+]?[0-9]+`, unsigned.
///
/// # Inputs
/// - `text`: the text to test, without a sign.
///
/// # Output
/// Returns `true` when `text` has that form.
fn isFloat(text: &str) -> bool {
	let (mantissa, exponent) = match text.find(['e', 'E']) {
		Some(i) => (&text[..i], Some(&text[i + 1..])),
		None => (text, None),
	};
	let mantissaOk = match mantissa.split_once('.') {
		Some(("", fraction)) => isDigits(fraction),
		Some((whole, fraction)) => isDigits(whole) && (fraction.is_empty() || isDigits(fraction)),
		None => isDigits(mantissa),
	};
	let exponentOk = exponent.is_none_or(|e| {
		let digits = e.strip_prefix(['+', '-']).unwrap_or(e);
		isDigits(digits)
	});
	mantissaOk && exponentOk
}

/// Serialises a [`Node`] with every string double-quoted.
///
/// The wrapped node is the one serialised, and its strings and keys are written with [`DoubleQuoted`].
struct Quoted<'a>(&'a Node);

impl Serialize for Quoted<'_> {
	fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
		match self.0 {
			Node::Null => serializer.serialize_unit(),
			Node::Bool(b) => serializer.serialize_bool(*b),
			Node::Number(n) => n.serialize(serializer),
			Node::String(s) | Node::Plain { text: s, .. } => DoubleQuoted(s.as_str()).serialize(serializer),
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
		parse(text.as_bytes(), options)
	}

	/// Reads `text` with default options, panicking on failure.
	///
	/// # Inputs
	/// - `text`: the YAML document.
	///
	/// # Output
	/// Returns the bibliography.
	fn read(text: &str) -> Bibliography {
		readWith(text, &ParseOptions::default()).unwrap().value
	}

	/// Reads `text` permissively, panicking on failure.
	///
	/// # Inputs
	/// - `text`: the YAML document.
	///
	/// # Output
	/// Returns the bibliography with its diagnostics.
	fn permissive(text: &str) -> Parsed<Bibliography> {
		let options = ParseOptions { permissive: true, ..ParseOptions::default() };
		readWith(text, &options).unwrap()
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

	/// The codes of the diagnostics of a failed read with default options.
	///
	/// # Inputs
	/// - `text`: the YAML document, which must fail to read.
	///
	/// # Output
	/// Returns the codes of the failure's diagnostics.
	fn failure(text: &str) -> Vec<&'static str> {
		codes(&readWith(text, &ParseOptions::default()).unwrap_err().diagnostics)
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
		String::from_utf8(render(bibliography, options).unwrap().value).unwrap()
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
		String::from_utf8(out.value).unwrap()
	}

	/// A version 1 document with one entry whose fields are `fields` (YAML text).
	fn entryWith(fields: &str) -> String {
		format!("schemaVersion: 1\nentries:\n  - key: a\n    type: misc\n    fields:\n{fields}")
	}

	/// The text of a field, which must be a plain text value.
	fn textOf(bibliography: &Bibliography, name: &str) -> String {
		match bibliography.entries()[0].get(name) {
			Some(FieldValue::Text(text)) => text.clone(),
			other => panic!("{name} is {other:?}"),
		}
	}

	#[test]
	fn plainScalarsInStringPositionsStayStrings() {
		// YAML 1.1 would read these as booleans and numbers; the model reads the text.
		let text = "- key: a\n  type: misc\n  fields:\n    note: no\n    volume: 01\n    \
                    pages: 1e3\n    number: 1.10\n    month: on\n    year: yes\n    \
                    code: 0x1F\n    sign: +12\n    digits: 1_000\n    word: off\n";
		let bibliography = read(text);
		for (name, expected) in [("note", "no"), ("volume", "01"), ("pages", "1e3"), ("number", "1.10"), ("month", "on"), ("year", "yes"), ("code", "0x1F"), ("sign", "+12"), ("digits", "1_000"), ("word", "off")] {
			assert_eq!(textOf(&bibliography, name), expected, "{name}");
		}
		// The canonical output quotes them, so reading it back gives the same text.
		let out = writeYaml(&bibliography, &RenderOptions::default());
		assert!(out.contains("\"01\"") && out.contains("\"no\""), "{out}");
		assert_eq!(read(&out), bibliography);
	}

	#[test]
	fn quotedAndBlockScalarsAreStrings() {
		let text = entryWith(concat!("      volume: \"01\"\n", "      note: !!str 01\n", "      abstract: |\n", "        line one\n",));
		let bibliography = read(&text);
		assert_eq!(textOf(&bibliography, "volume"), "01");
		assert_eq!(textOf(&bibliography, "note"), "01");
		assert_eq!(textOf(&bibliography, "abstract"), "line one\n");
	}

	#[test]
	fn nullFormsAreRejectedWithAHint() {
		for value in ["", " ~", " null"] {
			let text = entryWith(&format!("      note:{value}\n"));
			assert_eq!(failure(&text), ["schema.invalidType"], "{value:?}");
		}
	}

	#[test]
	fn version1ReadsNamesAsItsSchemaSays() {
		let nameString = entryWith("      author: \"Doe, J.\"\n");
		assert_eq!(failure(&nameString), ["schema.invalidType"]);
		let plainName = entryWith("      author: Doe, J.\n");
		assert_eq!(failure(&plainName), ["schema.invalidType"]);
		let legacy = "- key: a\n  type: misc\n  fields:\n    author: Doe, J.\n";
		let names = read(legacy).entries()[0].get("author").cloned();
		assert!(matches!(names, Some(FieldValue::Names(_))), "{names:?}");
	}

	#[test]
	fn legacyNameStringsAreParsedAsBibtexNames() {
		let legacy = "- key: a\n  type: misc\n  fields:\n    author:\n      - \"Einstein, A.\"\n      - others\n";
		let bibliography = read(legacy);
		let Some(FieldValue::Names(list)) = bibliography.entries()[0].get("author") else {
			panic!("author is not a name list");
		};
		assert_eq!(list.names().len(), 1);
		assert!(list.isTruncated());
	}

	#[test]
	fn schemaVersionAcceptsOneAndOnePointZero() {
		let one = "schemaVersion: 1\nentries: []\n";
		let float = "schemaVersion: 1.0\nentries: []\n";
		assert!(readWith(one, &ParseOptions::default()).is_ok());
		assert!(readWith(float, &ParseOptions::default()).is_ok());
		assert_eq!(failure("schemaVersion: \"1\"\nentries: []\n"), ["schema.invalidVersion"]);
		assert_eq!(failure("schemaVersion: 2\nentries: []\n"), ["schema.unsupportedVersion"]);
	}

	#[test]
	fn othersMustBeTheBooleanTrue() {
		let yes = "schemaVersion: 1\nentries:\n  - key: a\n    type: misc\n    fields:\n      author:\n        - others: yes\n";
		assert_eq!(failure(yes), ["schema.invalidType"]);
		let boolean = yes.replace("others: yes", "others: true");
		assert_eq!(read(&boolean).entries().len(), 1);
	}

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
		assert_eq!(textOf(&back, "month"), "jan");
		assert_eq!(writeYaml(&back, &options), out);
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
		let above = entryWith("      pages: 18446744073709551616\n");
		assert_eq!(failure(&above), ["yaml.integerOutOfRange"]);
		let below = "schemaVersion: 1\nextensions:\n  n: -9223372036854775809\nentries: []\n";
		assert_eq!(failure(below), ["yaml.integerOutOfRange"]);
		let hex = entryWith("      code: 0x1FFFFFFFFFFFFFFFF\n");
		assert_eq!(failure(&hex), ["yaml.integerOutOfRange"]);
	}

	#[test]
	fn nonFiniteFloatsAreRejected() {
		for value in [".inf", ".NaN", "1e999"] {
			let text = entryWith(&format!("      pages: {value}\n"));
			assert_eq!(failure(&text), ["yaml.nonFiniteFloat"], "{value}");
		}
	}

	#[test]
	fn anchorsAliasesTagsMergeKeysAndComplexKeysAreRejected() {
		let anchor = entryWith("      note: &a \"x\"\n");
		assert_eq!(failure(&anchor), ["yaml.anchor"]);
		let alias = "schemaVersion: 1\nentries:\n  - key: a\n    type: misc\n    fields:\n      note: *a\n";
		assert_eq!(failure(alias), ["yaml.syntax"]);
		let tag = entryWith("      note: !custom x\n");
		assert_eq!(failure(&tag), ["yaml.tag"]);
		let merge = "schemaVersion: 1\nentries:\n  - key: a\n    type: misc\n    fields:\n      <<: {note: x}\n";
		assert_eq!(failure(merge), ["yaml.mergeKey"]);
		let complex = entryWith("      ? [a]\n      : b\n");
		assert_eq!(failure(&complex), ["yaml.complexKey"]);
	}

	#[test]
	fn duplicateKeysAreReportedAndSeveralDocumentsRefused() {
		let duplicate = entryWith("      note: a\n      note: b\n");
		assert_eq!(failure(&duplicate), ["schema.duplicateMember"]);
		let documents = "schemaVersion: 1\nentries: []\n---\nschemaVersion: 1\nentries: []\n";
		assert_eq!(failure(documents), ["yaml.multipleDocuments"]);
	}

	#[test]
	fn aByteOrderMarkIsDroppedAndBadUtf8Refused() {
		let mut withBom = b"\xef\xbb\xbf".to_vec();
		withBom.extend_from_slice(exampleYaml.as_bytes());
		let bibliography = parse(&withBom, &ParseOptions::default()).unwrap().value;
		assert_eq!(bibliography, read(exampleYaml));
		let bad = b"schemaVersion: 1\nentries: [\xff]\n";
		let codes = codes(&parse(bad, &ParseOptions::default()).unwrap_err().diagnostics);
		assert_eq!(codes, ["encoding.notUtf8"]);
	}

	#[test]
	fn nestingIsLimited() {
		let deep = format!("{}{}", "[".repeat(maxDepth + 1), "]".repeat(maxDepth + 1));
		let text = format!("schemaVersion: 1\nextensions:\n  deep: {deep}\nentries: []\n");
		assert_eq!(failure(&text), ["yaml.nestingTooDeep"]);
	}

	#[test]
	fn permissiveReadingRepairsNamesAsJsonDoes() {
		let text = entryWith("      author: \"Doe, J.\"\n");
		let parsed = permissive(&text);
		assert!(parsed.diagnostics.iter().any(|d| d.code() == "schema.invalidType"));
	}
}
