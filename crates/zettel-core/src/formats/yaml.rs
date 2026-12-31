//! The YAML reader and writer (docs/design/model.md section 4.4).
//!
//! Use [`parse`](crate::parse) and [`render`](crate::render) with [`Format::Yaml`](crate::Format::Yaml).
//! There is nothing else here to call.
//!
//! YAML holds the same two layouts as JSON, described in [`json`](super::json).
//! The reader builds the tree that the JSON code works on, and the writer emits it.
//!
//! Values keep the spelling that they have in the file.
//! This is why reading uses the parser of serde-saphyr (`serde_saphyr::granit_parser`) rather than its typed deserializer.
//! The typed deserializer resolves plain scalars with YAML 1.1 rules: `no` becomes `false`, `01` becomes `1.0`, and `1.10` becomes `1.1`.
//! It also loses the source text, which the model needs, because a plain scalar in a string position is its literal text.
//! Writing uses serde-saphyr's serializer, which double-quotes strings.

use std::borrow::Cow;

use serde::Serialize;
use serde::ser::{SerializeMap, SerializeSeq, Serializer};
use serde_json::{Number, Value};
use serde_saphyr::DoubleQuoted;
use serde_saphyr::granit_parser::{Event, Parser, ScalarStyle, Span, StrInput, Tag};

use super::json::{Node, parseNode, getLayout, encodeNode};
use crate::{Bibliography, Diagnostic, Failure, Location, ParseOptions, Parsed, Profile, RenderOptions, Severity};


// --------------------------------------------------------------------------------------------- //
//
/// Deepest nesting of collections, as serde_json allows.
const maxDepth: usize = 128;

/// The namespace of the YAML core tags, and the tag of a string.
const coreTag: &str = "tag:yaml.org,2002:";


// --------------------------------------------------------------------------------------------- //
//                                      reading and writing                                      //
// --------------------------------------------------------------------------------------------- //


/// Parses YAML text in either layout into a [`Bibliography`].
///
/// A byte order mark is dropped.
/// The text is parsed into a [`Node`] by [`Tree`], then read by [`parseNode`].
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
	let text = std::str::from_utf8(input).map_err(|error| Diagnostic::new("encoding.notUtf8", Severity::Error, "the input is not valid UTF-8").attachLocation(Location::buildFromOffset(input, error.valid_up_to())))?;
	let mut tree = Tree::new(text);
	let node = tree.readDocument()?;
	let mut parsed = parseNode(&node, options)?;
	parsed.diagnostics.extend(tree.reportComments());
	return Ok(parsed);
}


// --------------------------------------------------------------------------------------------- //
//
/// Detects the layout of a YAML document.
///
/// The document is parsed into a [`Node`] and then passed to [`layout`].
/// A byte order mark is dropped, as in [`parse`].
///
/// # Inputs
/// - `input`: the bytes of the document.
///
/// # Output
/// Returns the layout, or `None` when the input is not UTF-8 or the document cannot be parsed into a [`Node`].
pub(crate) fn detectProfile(input: &[u8]) -> Option<Profile> {
	let input = input.strip_prefix(b"\xef\xbb\xbf").unwrap_or(input);
	let text = std::str::from_utf8(input).ok()?;
	let mut tree = Tree::new(text);
	return tree.readDocument().ok().map(|node| getLayout(&node));
}


// --------------------------------------------------------------------------------------------- //
//
/// Renders a bibliography as YAML in the layout of `options.profile`.
///
/// The tree from [`encodeNode`] is serialised with every string double-quoted.
/// A final newline is added when missing.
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
	let Parsed { value, diagnostics } = encodeNode(bibliography, options)?;
	let mut text = serde_saphyr::to_string(&Quoted(&value)).map_err(|error| Diagnostic::new("yaml.write", Severity::Error, error.to_string()))?;
	if ! text.ends_with('\n') {
		text.push('\n');
	}
	return Ok(Parsed { value: text.into_bytes(), diagnostics });
}


// --------------------------------------------------------------------------------------------- //
//                                            parser                                             //
// --------------------------------------------------------------------------------------------- //


/// A reader that turns the events of one YAML document into a [`Node`], refusing what the model cannot hold: anchors, aliases, tags other than `!!str`, merge keys, complex keys, several documents, numbers that JSON cannot express, and deeper nesting than `maxDepth`.
///
/// `text` is the source, which locates errors.
/// `events` is the event stream of the parser.
/// `comments` counts the comments passed over, and `firstComment` is the byte offset of the first.
struct Tree<'a> {
	text: &'a str,
	events: Parser<'a, StrInput<'a>>,
	comments: usize,
	firstComment: Option<usize>,
}

impl<'a> Tree<'a> {
	/// Returns a reader at the start of `text`.
	fn new(text: &'a str) -> Self {
		return Self { text, events: Parser::new_from_str(text), comments: 0, firstComment: None };
	}

	/// Reports the comments that reading passed over, since the bibliography does not hold them.
	///
	/// # Output
	/// Returns one `yaml.lossComment` diagnostic, located at the first comment, or `None` when there was none.
	fn reportComments(&self) -> Option<Diagnostic> {
		let at = self.firstComment?;
		let message = match self.comments {
			1 => "the comment is not kept".to_owned(),
			n => format!("the {n} comments are not kept"),
		};
		return Some(Diagnostic::new("yaml.lossComment", Severity::Info, message).attachLocation(Location::buildFromOffset(self.text.as_bytes(), at)));
	}

	/// Reads the single YAML document of the input.
	///
	/// # Output
	/// Returns the root node.
	/// An empty stream gives [`Node::Null`].
	///
	/// # Errors
	/// Returns [`Failure`] if the stream holds more than one document, or the document is malformed or refused.
	fn readDocument(&mut self) -> Result<Node, Failure> {
		let mut root = None;
		loop {
			let (event, span) = self.getNextEvent()?;
			match event {
				Event::StreamStart { .. } | Event::DocumentEnd { .. } => {}
				Event::StreamEnd { .. } => return Ok(root.unwrap_or(Node::Null)),
				Event::DocumentStart { .. } => {
					if root.is_some() {
						return Err(self.buildFailure("yaml.multipleDocuments", "the input holds more than one YAML document", getOffset(&span)));
					}
					let (event, span) = self.getNextEvent()?;
					root = Some(self._readNode(event, span, 0)?);
				}
				_ => return Err(self.buildUnexpectedError(&span)),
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
	fn _readNode(&mut self, event: Event<'a>, span: Span, depth: usize) -> Result<Node, Failure> {
		return match event {
			Event::Scalar { value, style, anchor_id, tag, .. } => {
				let at = getOffset(&span);
				self.checkAnchor(anchor_id, at)?;
				let stringTag = self.checkTag(tag.as_deref(), at)?;
				self._readScalar(value, style, stringTag, at)
			}
			Event::SequenceStart { anchor_id, tag, .. } => {
				let at = getOffset(&span);
				self.checkAnchor(anchor_id, at)?;
				self.checkTag(tag.as_deref(), at)?;
				self._checkDepth(depth, at)?;
				let mut items = Vec::new();
				loop {
					let (event, span) = self.getNextEvent()?;
					if let Event::SequenceEnd { .. } = event {
						return Ok(Node::Array(items));
					}
					items.push(self._readNode(event, span, depth + 1)?);
				}
			}
			Event::Alias { .. } | Event::UnresolvedAlias { .. } => Err(self.buildAliasError(&span)),
			Event::MappingStart { anchor_id, tag, .. } => {
				let at = getOffset(&span);
				self.checkAnchor(anchor_id, at)?;
				self.checkTag(tag.as_deref(), at)?;
				self._checkDepth(depth, at)?;
				let mut members = Vec::new();
				loop {
					let (event, span) = self.getNextEvent()?;
					if let Event::MappingEnd { .. } = event {
						return Ok(Node::Object(members));
					}
					let name = self._readKey(event, &span)?;
					let (event, span) = self.getNextEvent()?;
					members.push((name, self._readNode(event, span, depth + 1)?));
				}
			}
			_ => Err(self.buildUnexpectedError(&span)),
		};
	}

	/// Reads a mapping key, a scalar whose text is its name.
	/// Merge keys are refused.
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
	fn _readKey(&mut self, event: Event<'a>, span: &Span) -> Result<String, Failure> {
		if let Event::Alias { .. } | Event::UnresolvedAlias { .. } = event {
			return Err(self.buildAliasError(span));
		}
		let Event::Scalar { value, style, anchor_id, tag, .. } = event else {
			return Err(self.buildFailure("yaml.complexKey", "a mapping key must be a scalar", getOffset(span)));
		};
		let at = getOffset(span);
		self.checkAnchor(anchor_id, at)?;
		let stringTag = self.checkTag(tag.as_deref(), at)?;
		if matches!(style, ScalarStyle::Plain { .. }) && ! stringTag && value == "<<" {
			return Err(self.buildFailure("yaml.mergeKey", "merge keys (`<<`) are not accepted", at));
		}
		return Ok(value.into_owned());
	}

	/// Builds the node of a scalar.
	///
	/// A quoted or block scalar, or one tagged `!!str`, is a string.
	/// A plain scalar keeps its text and its resolved value, as a [`Node::Plain`], unless its number cannot be held.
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
	fn _readScalar(&self, value: Cow<'a, str>, style: ScalarStyle, stringTag: bool, at: usize) -> Result<Node, Failure> {
		if ! matches!(style, ScalarStyle::Plain { .. }) || stringTag {
			return Ok(Node::String(value.into_owned()));
		}
		return match resolveScalar(&value) {
			Ok(resolved) => Ok(Node::Plain { text: value.into_owned(), resolved }),
			Err(ErrorScalarNumber::IntegerOutOfRange) => Err(self.buildFailure(
				"yaml.integerOutOfRange",
				format!(
					"the integer {value} does not fit in 64 bits and would be rounded: \
                     write it in quotes"
				),
				at,
			)),
			Err(ErrorScalarNumber::NonFinite) => Err(self.buildFailure(
				"yaml.nonFiniteFloat",
				format!(
					"{value} is not a finite number, which JSON cannot express: \
                     write it in quotes"
				),
				at,
			)),
		};
	}

	/// Refuses a collection that is nested too deeply.
	///
	/// # Inputs
	/// - `depth`: how many collections enclose the new one.
	/// - `at`: byte offset of the new collection, for errors.
	///
	/// # Output
	/// Returns `Ok(())` when `depth` is below `maxDepth`, and otherwise the failure to report.
	fn _checkDepth(&self, depth: usize, at: usize) -> Result<(), Failure> {
		if depth >= maxDepth {
			return Err(self.buildFailure("yaml.nestingTooDeep", format!("collections are nested more than {maxDepth} levels deep"), at));
		}
		return Ok(());
	}

	/// Returns the next event that is not a comment, counting the comments passed over.
	///
	/// # Output
	/// Returns the event and its span.
	///
	/// # Errors
	/// Returns [`Failure`] if the parser fails, or if the stream ends early.
	fn getNextEvent(&mut self) -> Result<(Event<'a>, Span), Failure> {
		loop {
			match self.events.next() {
				Some(Ok((Event::Comment { .. }, span))) => {
					self.comments += 1;
					self.firstComment.get_or_insert(getOffset(&span));
				}
				Some(Ok(item)) => return Ok(item),
				Some(Err(error)) => {
					let offset = error.marker().byte_offset().unwrap_or(0);
					return Err(self.buildFailure("yaml.syntax", error.info(), offset));
				}
				None => {
					let end = self.text.len();
					return Err(self.buildFailure("yaml.syntax", "the document ends early", end));
				}
			}
		}
	}

	/// Refuses an alias.
	///
	/// # Inputs
	/// - `span`: the span of the alias.
	///
	/// # Output
	/// Returns the failure to report.
	fn buildAliasError(&self, span: &Span) -> Failure {
		return self.buildFailure("yaml.alias", "aliases are not accepted", getOffset(span));
	}

	/// Refuses an anchor.
	/// An anchor id of zero means that the node has no anchor.
	///
	/// # Inputs
	/// - `anchorId`: the anchor id reported by the parser.
	/// - `at`: byte offset of the node, for errors.
	///
	/// # Output
	/// Returns `Ok(())` when there is no anchor, and otherwise the failure to report.
	fn checkAnchor(&self, anchorId: usize, at: usize) -> Result<(), Failure> {
		if anchorId == 0 {
			return Ok(());
		}
		return Err(self.buildFailure("yaml.anchor", "anchors are not accepted", at));
	}

	/// Checks whether the node has the `!!str` tag.
	/// Any other tag is refused.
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
	fn checkTag(&self, tag: Option<&Tag>, at: usize) -> Result<bool, Failure> {
		return match tag {
			None => Ok(false),
			Some(tag) if tag.handle() == coreTag && tag.suffix() == "str" => Ok(true),
			Some(_) => Err(self.buildFailure("yaml.tag", "only the `!!str` tag is accepted; other tags are not", at)),
		};
	}

	/// Refuses an event that does not fit the structure of a document.
	///
	/// # Inputs
	/// - `span`: the span of the event.
	///
	/// # Output
	/// Returns the failure to report.
	fn buildUnexpectedError(&self, span: &Span) -> Failure {
		return self.buildFailure("yaml.syntax", "the document has an unexpected structure", getOffset(span));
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
	fn buildFailure(&self, code: &'static str, message: impl Into<String>, at: usize) -> Failure {
		return Diagnostic::new(code, Severity::Error, message).attachLocation(Location::buildFromOffset(self.text.as_bytes(), at)).into();
	}
}


// --------------------------------------------------------------------------------------------- //
//
/// Returns the byte offset where `span` starts.
///
/// # Inputs
/// - `span`: the span to locate.
///
/// # Output
/// Returns the start offset, or zero when the parser gives none.
fn getOffset(span: &Span) -> usize {
	return span.start.byte_offset().unwrap_or(0);
}


// --------------------------------------------------------------------------------------------- //
//                                         plain scalars                                         //
// --------------------------------------------------------------------------------------------- //


/// Why a plain scalar cannot be read as a number.
enum ErrorScalarNumber {
	IntegerOutOfRange,
	NonFinite,
}


// --------------------------------------------------------------------------------------------- //
//
/// Resolves the value of a plain scalar under the YAML 1.2 core schema.
/// Its text is used in string positions, so this serves only `schemaVersion`, `others`, the null test, and extension values.
/// Numbers that JSON cannot hold are refused, as the JSON reader refuses them.
///
/// # Inputs
/// - `text`: the text of the plain scalar.
///
/// # Output
/// Returns the resolved value.
/// Plain text that is no other type resolves to a string.
///
/// # Errors
/// Returns [`ErrorScalarNumber::IntegerOutOfRange`] for an integer that does not fit in 64 bits, and [`ErrorScalarNumber::NonFinite`] for an infinite or NaN float, or a float that overflows.
fn resolveScalar(text: &str) -> Result<Value, ErrorScalarNumber> {
	match text {
		"" | "~" | "null" | "Null" | "NULL" => return Ok(Value::Null),
		"true" | "True" | "TRUE" => return Ok(Value::Bool(true)),
		"false" | "False" | "FALSE" => return Ok(Value::Bool(false)),
		".inf" | ".Inf" | ".INF" | "+.inf" | "+.Inf" | "+.INF" | "-.inf" | "-.Inf" | "-.INF" | ".nan" | ".NaN" | ".NAN" => return Err(ErrorScalarNumber::NonFinite),
		_ => {}
	}
	let parseInRadix = |digits: &str, base: u32| (! digits.is_empty() && digits.chars().all(|c| c.is_digit(base))).then(|| u64::from_str_radix(digits, base).map_err(|_| ErrorScalarNumber::IntegerOutOfRange));
	if let Some(value) = text.strip_prefix("0o").and_then(|d| parseInRadix(d, 8)) {
		return value.map(Value::from);
	}
	if let Some(value) = text.strip_prefix("0x").and_then(|d| parseInRadix(d, 16)) {
		return value.map(Value::from);
	}
	let unsigned = text.strip_prefix(['+', '-']).unwrap_or(text);
	if isDigits(unsigned) {
		return match text.parse::<i64>() {
			Ok(value) => Ok(Value::from(value)),
			Err(_) => text.parse::<u64>().map(Value::from).map_err(|_| ErrorScalarNumber::IntegerOutOfRange),
		};
	}
	if _isFloat(unsigned) {
		let value: f64 = text.parse().map_err(|_| ErrorScalarNumber::NonFinite)?;
		return Number::from_f64(value).map(Value::Number).ok_or(ErrorScalarNumber::NonFinite);
	}
	return Ok(Value::String(text.to_owned()));
}


/// Checks whether `text` is an unsigned float in the YAML core schema form.
///
/// The form is `\.[0-9]+|[0-9]+(\.[0-9]*)?` followed by an optional `[eE][-+]?[0-9]+`, unsigned.
///
/// # Inputs
/// - `text`: the text to test, without a sign.
///
/// # Output
/// Returns `true` when `text` has that form.
fn _isFloat(text: &str) -> bool {
	let (mantissa, exponent) = match text.find(['e', 'E']) {
		Some(i) => (&text[.. i], Some(&text[i + 1 ..])),
		None => (text, None),
	};
	let mantissaOk = match mantissa.split_once('.') {
		Some(("", fraction)) => isDigits(fraction),
		Some((whole, fraction)) => isDigits(whole) && (fraction.is_empty() || isDigits(fraction)),
		None => isDigits(mantissa),
	};
	let exponentOk = exponent.is_none_or(|e| {
		let digits = e.strip_prefix(['+', '-']).unwrap_or(e);
		return isDigits(digits);
	});
	return mantissaOk && exponentOk;
}


// --------------------------------------------------------------------------------------------- //
//
/// Checks whether `text` is one or more ASCII digits.
///
/// # Inputs
/// - `text`: the text to test.
///
/// # Output
/// Returns `false` for the empty text.
fn isDigits(text: &str) -> bool {
	return ! text.is_empty() && text.bytes().all(|b| b.is_ascii_digit());
}


// --------------------------------------------------------------------------------------------- //
//                                            output                                             //
// --------------------------------------------------------------------------------------------- //


/// Serialises a [`Node`] with every string double-quoted.
///
/// The wrapped node is the one serialised, and its strings and keys are written with [`DoubleQuoted`].
struct Quoted<'a>(&'a Node);

impl Serialize for Quoted<'_> {
	fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
		return match self.0 {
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
		};
	}
}


// --------------------------------------------------------------------------------------------- //
//                                             tests                                             //
// --------------------------------------------------------------------------------------------- //


#[cfg(test)]
mod tests {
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
}


// --------------------------------------------------------------------------------------------- //
