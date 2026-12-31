//! The JSON reader and writer (docs/design/model.md section 4).
//!
//! Use [`parse`](crate::parse) and [`render`](crate::render) with [`Format::Json`](crate::Format::Json).
//! There is nothing else here to call.
//!
//! Two layouts are read, and either can be written, as [`Profile`] says.
//!
//! - Version 1, the default: an object with `schemaVersion` that holds the whole bibliography. `schemas/zettel-v1.schema.json` in the repository describes it.
//! - The layout of Zettel.jl 2.x: a bare list of entries. It holds less than version 1.
//!
//! The layouts are defined on `Node`, an internal tree that does not depend on the format and that keeps member order and repeated members.
//! The YAML reader builds the same tree, and the YAML writer emits it, so the two formats cannot drift apart.

use std::cell::Cell;
use std::collections::{BTreeSet, HashSet};
use std::fmt;

use serde::de::{Deserialize, Deserializer, MapAccess, SeqAccess, Visitor};
use serde::ser::{Serialize, SerializeMap, Serializer};
use serde_json::{Map, Number, Value, ser::PrettyFormatter};

use super::legacy;
use crate::model::{Expansion, isBibtexName, isReservedType, repairBibtexName};
use crate::{Bibliography, CitationKey, Diagnostic, Entry, EntryType, Expression, Extensions, Failure, FieldValue, Location, LossPolicy, MacroMode, ModelError, NameFields, NameList, ParseOptions, Parsed, Person, Piece, Profile, RenderOptions, Severity, StringDefinition};


// --------------------------------------------------------------------------------------------- //
//
/// Schema version of the version 1 layout.
const currentSchemaVersion: u64 = 1;
/// Member of `extensions` that receives unknown members in permissive mode.
const unknownDocument: &str = "zettel.unknown";


// --------------------------------------------------------------------------------------------- //
//                                         document tree                                         //
// --------------------------------------------------------------------------------------------- //


/// A value of a JSON or YAML document.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Node {
	Null,
	Bool(bool),
	Number(Number),
	String(String),
	/// A scalar whose type is not fixed by its spelling, as a plain YAML scalar.
	/// String positions take `text`, the literal source; other positions take `resolved`.
	Plain {
		text: String,
		resolved: Value,
	},
	Array(Vec<Node>),
	Object(Vec<(String, Node)>),
}

impl Node {
	/// Builds a [`Node::String`] from text.
	///
	/// # Inputs
	/// - `text`: the text of the string.
	///
	/// # Output
	/// Returns the string node holding `text`.
	pub(super) fn buildString(text: impl Into<String>) -> Self {
		return Self::String(text.into());
	}

	/// Builds a [`Node::Object`] from members, kept in the order given.
	///
	/// # Inputs
	/// - `members`: pairs of member name and value.
	///
	/// # Output
	/// Returns the object node holding `members`.
	pub(super) fn buildObject<'a>(members: impl IntoIterator<Item = (&'a str, Node)>) -> Self {
		return Self::Object(members.into_iter().map(|(name, value)| (name.to_owned(), value)).collect());
	}
}

impl From<&Value> for Node {
	fn from(value: &Value) -> Self {
		return match value {
			Value::Null => Self::Null,
			Value::Bool(b) => Self::Bool(*b),
			Value::Number(n) => Self::Number(n.clone()),
			Value::String(s) => Self::String(s.clone()),
			Value::Array(items) => Self::Array(items.iter().map(Self::from).collect()),
			Value::Object(members) => Self::Object(members.iter().map(|(name, value)| (name.clone(), Self::from(value))).collect()),
		};
	}
}

impl Serialize for Node {
	fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
		return match self {
			Self::Null => serializer.serialize_unit(),
			Self::Bool(b) => serializer.serialize_bool(*b),
			Self::Number(n) => n.serialize(serializer),
			Self::String(s) => serializer.serialize_str(s),
			Self::Plain { resolved, .. } => resolved.serialize(serializer),
			Self::Array(items) => serializer.collect_seq(items),
			Self::Object(members) => {
				let mut map = serializer.serialize_map(Some(members.len()))?;
				for (name, value) in members {
					map.serialize_entry(name, value)?;
				}
				map.end()
			}
		};
	}
}

impl<'de> Deserialize<'de> for Node {
	fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
		return deserializer.deserialize_any(VisitorNode);
	}
}


// --------------------------------------------------------------------------------------------- //
//
/// Visitor that builds a [`Node`] from any JSON value, keeping member order and repeated members.
struct VisitorNode;

impl<'de> Visitor<'de> for VisitorNode {
	type Value = Node;

	fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
		return f.write_str("a JSON value");
	}

	fn visit_unit<E>(self) -> Result<Node, E> {
		return Ok(Node::Null);
	}

	fn visit_bool<E>(self, value: bool) -> Result<Node, E> {
		return Ok(Node::Bool(value));
	}

	fn visit_i64<E>(self, value: i64) -> Result<Node, E> {
		return Ok(Node::Number(value.into()));
	}

	fn visit_u64<E>(self, value: u64) -> Result<Node, E> {
		return Ok(Node::Number(value.into()));
	}

	fn visit_f64<E: serde::de::Error>(self, value: f64) -> Result<Node, E> {
		return Number::from_f64(value).map(Node::Number).ok_or_else(|| E::custom("the number is not finite"));
	}

	fn visit_str<E>(self, value: &str) -> Result<Node, E> {
		return Ok(Node::buildString(value));
	}

	fn visit_string<E>(self, value: String) -> Result<Node, E> {
		return Ok(Node::String(value));
	}

	fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Node, A::Error> {
		let mut items = Vec::new();
		while let Some(item) = seq.next_element()? {
			items.push(item);
		}
		return Ok(Node::Array(items));
	}

	fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Node, A::Error> {
		let mut members = Vec::new();
		while let Some(member) = map.next_entry()? {
			members.push(member);
		}
		return Ok(Node::Object(members));
	}
}


// --------------------------------------------------------------------------------------------- //
//                                      reading and writing                                      //
// --------------------------------------------------------------------------------------------- //


/// Parses JSON text in either layout into a [`Bibliography`].
///
/// A byte order mark is dropped.
/// The input must be UTF-8 and well-formed JSON, and an integer that `i64` and `u64` cannot hold is refused, because serde_json would round it.
///
/// # Inputs
/// - `input`: the bytes of the document.
/// - `options`: how strictly the document is read.
///
/// # Output
/// Returns the bibliography with the diagnostics of the reading.
///
/// # Errors
/// Returns [`Failure`] if the input is not UTF-8, is not well-formed JSON, holds an integer out of range, or does not read under `options`.
pub(crate) fn parse(input: &[u8], options: &ParseOptions) -> Result<Parsed<Bibliography>, Failure> {
	// A byte order mark is accepted and dropped.
	let input = input.strip_prefix(b"\xef\xbb\xbf").unwrap_or(input);
	if let Err(error) = std::str::from_utf8(input) {
		return Err(Diagnostic::new("encoding.notUtf8", Severity::Error, "the input is not valid UTF-8").attachLocation(Location::buildFromOffset(input, error.valid_up_to())).into());
	}
	let node: Node = serde_json::from_slice(input).map_err(|error| {
		let lineStart: usize = input.split_inclusive(|&b| b == b'\n').take(error.line().saturating_sub(1)).map(<[u8]>::len).sum();
		let offset = lineStart + error.column().saturating_sub(1);
		return Diagnostic::new("json.syntax", Severity::Error, error.to_string()).attachLocation(Location::buildFromOffset(input, offset));
	})?;
	// serde_json turns such an integer into the nearest floating-point number.
	if let Some(offset) = _findOversizedInteger(input) {
		return Err(Diagnostic::new("json.integerOutOfRange", Severity::Error, "the integer does not fit in 64 bits and would be rounded: write it as a string").attachLocation(Location::buildFromOffset(input, offset)).into());
	}
	return parseNode(&node, options);
}


/// Finds the first integer outside the ranges of `i64` and `u64`.
///
/// `input` must be well-formed JSON.
/// Strings are skipped, so digits inside them are not checked.
///
/// # Inputs
/// - `input`: the bytes of a well-formed JSON document.
///
/// # Output
/// Returns the position of that integer in `input`, or `None` when every integer fits.
fn _findOversizedInteger(input: &[u8]) -> Option<usize> {
	let mut i = 0;
	while i < input.len() {
		match input[i] {
			b'"' => {
				i += 1;
				while i < input.len() && input[i] != b'"' {
					i += if input[i] == b'\\' { 2 } else { 1 };
				}
				i += 1;
			}
			b'-' | b'0' ..= b'9' => {
				let start = i;
				while i < input.len() && matches!(input[i], b'-' | b'+' | b'.' | b'e' | b'E' | b'0' ..= b'9') {
					i += 1;
				}
				let token = std::str::from_utf8(&input[start .. i]).ok()?;
				if ! token.contains(['.', 'e', 'E']) && token.parse::<i64>().is_err() && token.parse::<u64>().is_err() {
					return Some(start);
				}
			}
			_ => i += 1,
		}
	}
	return None;
}


// --------------------------------------------------------------------------------------------- //
//
/// Renders a bibliography as JSON in the layout of `options.profile`.
///
/// The output is pretty-printed with tab indentation and ends with a newline.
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
	let mut out = Vec::new();
	let formatter = PrettyFormatter::with_indent(b"\t");
	let mut serializer = serde_json::Serializer::with_formatter(&mut out, formatter);
	value.serialize(&mut serializer).map_err(|error| Diagnostic::new("json.write", Severity::Error, error.to_string()))?;
	out.push(b'\n');
	return Ok(Parsed { value: out, diagnostics });
}


// --------------------------------------------------------------------------------------------- //
//
/// Parses JSON Lines, one entry object per line, into a [`Bibliography`].
///
/// An entry is read in either layout, and may carry `extensions`; blank lines are skipped.
/// The input is read as lines when its first line that is not blank is an object by itself.
/// Anything else is read as one JSON document, by [`parse`], as Zettel.jl writes its `.jsonl` files.
///
/// # Inputs
/// - `input`: the bytes of the file.
/// - `options`: how strictly the file is read.
///
/// # Output
/// Returns the bibliography with the diagnostics of the reading, each located at its line.
///
/// # Errors
/// Returns [`Failure`] if the input is not UTF-8, a line is not well-formed JSON or holds an integer out of range, or an entry does not read under `options`.
pub(crate) fn parseLines(input: &[u8], options: &ParseOptions) -> Result<Parsed<Bibliography>, Failure> {
	let text = input.strip_prefix(b"\xef\xbb\xbf").unwrap_or(input);
	if let Err(error) = std::str::from_utf8(text) {
		return Err(Diagnostic::new("encoding.notUtf8", Severity::Error, "the input is not valid UTF-8").attachLocation(Location::buildFromOffset(text, error.valid_up_to())).into());
	}
	let Some(lines) = _splitLines(text) else {
		return parse(input, options);
	};
	let mut reader = Reader::new(options);
	reader.lines = true;
	let mut bibliography = Bibliography::new();
	for (i, (offset, node)) in lines.into_iter().enumerate() {
		let location = Location::buildFromOffset(text, offset);
		let node = node.map_err(|(column, message)| Diagnostic::new("json.syntax", Severity::Error, message).attachLocation(Location::buildFromOffset(text, offset + column)))?;
		let start = reader.diagnostics.len();
		if let Some(entry) = reader.readEntry(i, &node) {
			bibliography.push(entry);
		}
		for diagnostic in &mut reader.diagnostics[start ..] {
			*diagnostic = diagnostic.clone().attachLocation(location);
		}
	}
	// Every line is well-formed, so their integers can be checked together.
	if let Some(offset) = _findOversizedInteger(text) {
		return Err(Diagnostic::new("json.integerOutOfRange", Severity::Error, "the integer does not fit in 64 bits and would be rounded: write it as a string").attachLocation(Location::buildFromOffset(text, offset)).into());
	}
	let mut diagnostics = reader.diagnostics;
	if diagnostics.iter().any(|d| d.getSeverity() == Severity::Error) {
		return Err(Failure { diagnostics });
	}
	diagnostics.extend(bibliography.findCollisions());
	return Ok(Parsed { value: bibliography, diagnostics });
}


/// One line of a JSON Lines file: its byte offset, and its value or the column and message of its syntax error.
type Line = (usize, Result<Node, (usize, String)>);


/// Splits `input` into its lines that are not blank, and parses each one.
///
/// # Inputs
/// - `input`: the bytes of the file, without a byte order mark.
///
/// # Output
/// Returns the lines, or `None` when the first of them is not an object by itself, so that the input is not JSON Lines.
/// A file without lines is JSON Lines without entries.
fn _splitLines(input: &[u8]) -> Option<Vec<Line>> {
	let mut lines = Vec::new();
	let mut offset = 0;
	for line in input.split_inclusive(|&b| b == b'\n') {
		if ! line.iter().all(u8::is_ascii_whitespace) {
			let node: Result<Node, _> = serde_json::from_slice(line);
			if lines.is_empty() && ! matches!(node, Ok(Node::Object(_))) {
				return None;
			}
			lines.push((offset, node.map_err(|error| (error.column().saturating_sub(1), error.to_string()))));
		}
		offset += line.len();
	}
	return Some(lines);
}


// --------------------------------------------------------------------------------------------- //
//
/// Detects the layout of a JSON Lines file.
///
/// Entries with a name field given as text are of the Zettel.jl layout, and any others of version 1.
/// An input that is one JSON document has the layout that [`detectProfile`] gives, unless it is a single entry.
///
/// # Inputs
/// - `input`: the bytes of the file.
///
/// # Output
/// Returns the layout, or `None` when the input is neither JSON Lines nor JSON.
pub(crate) fn detectLinesProfile(input: &[u8]) -> Option<Profile> {
	let text = input.strip_prefix(b"\xef\xbb\xbf").unwrap_or(input);
	let Some(lines) = _splitLines(text) else {
		return detectProfile(input);
	};
	if let [(_, Ok(Node::Object(members)))] = &lines[..]
		&& findMember(members, "schemaVersion").is_some()
	{
		return Some(Profile::Version1);
	}
	let names = NameFields::default();
	let isText = |node: &Node| matches!(node, Node::String(_) | Node::Plain { .. });
	let hasNameText = lines.iter().any(|(_, line)| {
		let Ok(Node::Object(members)) = line else { return false };
		let Some(Node::Object(fields)) = findMember(members, "fields") else { return false };
		return fields.iter().any(|(name, value)| names.hasName(name) && (isText(value) || matches!(value, Node::Array(items) if items.iter().any(isText))));
	});
	return Some(if hasNameText { Profile::ZettelJl2 } else { Profile::Version1 });
}


// --------------------------------------------------------------------------------------------- //
//
/// Renders a bibliography as JSON Lines: one compact entry object per line, in the layout of `options.profile`.
///
/// Macros are expanded, and what belongs to the whole document rather than to an entry is a loss.
///
/// # Inputs
/// - `bibliography`: the bibliography to write.
/// - `options`: the layout, macro handling, and loss policy of the output.
///
/// # Output
/// Returns the UTF-8 bytes of the file, with the diagnostics of the conversion.
///
/// # Errors
/// Returns [`Failure`] if the conversion is blocked, or if serialisation fails.
pub(crate) fn renderLines(bibliography: &Bibliography, options: &RenderOptions) -> Result<Parsed<Vec<u8>>, Failure> {
	let mut writer = Writer { bibliography, policy: &options.allowLoss, expand: options.macros == MacroMode::Expand, expansion: Cell::default(), diagnostics: Vec::new(), blocked: false };
	let entries = match options.profile {
		Profile::Version1 => writer.writeLines(),
		Profile::ZettelJl2 => legacy::write(&mut writer).map(|node| match node {
			Node::Array(entries) => entries,
			other => vec![other],
		}),
	}?;
	let Writer { mut diagnostics, blocked, .. } = writer;
	if blocked {
		return Err(Failure { diagnostics });
	}
	diagnostics.extend(bibliography.findCollisions());
	let mut out = Vec::new();
	for entry in &entries {
		serde_json::to_writer(&mut out, entry).map_err(|error| Diagnostic::new("json.write", Severity::Error, error.to_string()))?;
		out.push(b'\n');
	}
	return Ok(Parsed { value: out, diagnostics });
}


// --------------------------------------------------------------------------------------------- //
//
/// Determines the layout that [`parseNode`] reads `node` in.
///
/// An object with `schemaVersion` is version 1.
/// Anything else is read as the Zettel.jl layout.
///
/// # Inputs
/// - `node`: the root of a document.
///
/// # Output
/// Returns [`Profile::Version1`] or [`Profile::ZettelJl2`].
pub(super) fn getLayout(node: &Node) -> Profile {
	return match node {
		Node::Object(members) if findMember(members, "schemaVersion").is_some() => Profile::Version1,
		_ => Profile::ZettelJl2,
	};
}


// --------------------------------------------------------------------------------------------- //
//
/// Detects the layout of a JSON document.
///
/// The document is parsed into a [`Node`] and then passed to [`layout`].
/// A byte order mark is dropped, as in [`parse`].
///
/// # Inputs
/// - `input`: the bytes of the document.
///
/// # Output
/// Returns the layout, or `None` when the input is not well-formed JSON.
pub(crate) fn detectProfile(input: &[u8]) -> Option<Profile> {
	let input = input.strip_prefix(b"\xef\xbb\xbf").unwrap_or(input);
	return serde_json::from_slice(input).ok().map(|node| getLayout(&node));
}


// --------------------------------------------------------------------------------------------- //
//
/// Reads a document in the version 1 layout or in the Zettel.jl layout.
///
/// A root array, or an object with `key`, `type` and `fields` but no `schemaVersion`, is read as entries of the Zettel.jl layout.
/// An object with `schemaVersion` is read as version 1.
/// Any other shape is an error.
/// Collisions between entries are added to the diagnostics after reading.
///
/// # Inputs
/// - `node`: the root value of the document.
/// - `options`: how strictly the document is read.
///
/// # Output
/// Returns the bibliography with the diagnostics of the reading.
///
/// # Errors
/// Returns [`Failure`] with all diagnostics if any of them is an error.
pub(super) fn parseNode(node: &Node, options: &ParseOptions) -> Result<Parsed<Bibliography>, Failure> {
	let mut reader = Reader::new(options);
	let mut bibliography = Bibliography::new();
	match node {
		Node::Array(items) => legacy::readEntries(&mut reader, items, &mut bibliography),
		Node::Object(members) => {
			let has = |name| findMember(members, name).is_some();
			if let Some(version) = findMember(members, "schemaVersion") {
				reader.readDocument(version, members, &mut bibliography);
			} else if has("key") && has("type") && has("fields") {
				legacy::readEntries(&mut reader, std::slice::from_ref(node), &mut bibliography);
			} else {
				reader.reportUnknownShape();
			}
		}
		_ => reader.reportUnknownShape(),
	}
	let mut diagnostics = reader.diagnostics;
	if diagnostics.iter().any(|d| d.getSeverity() == Severity::Error) {
		return Err(Failure { diagnostics });
	}
	diagnostics.extend(bibliography.findCollisions());
	return Ok(Parsed { value: bibliography, diagnostics });
}


// --------------------------------------------------------------------------------------------- //
//
/// Converts a bibliography to a document tree in the layout of `options.profile`.
///
/// Collisions between entries are added to the diagnostics of the conversion.
///
/// # Inputs
/// - `bibliography`: the bibliography to convert.
/// - `options`: the layout, macro handling, and loss policy of the output.
///
/// # Output
/// Returns the root [`Node`] with the diagnostics of the conversion.
///
/// # Errors
/// Returns [`Failure`] with all diagnostics if a loss or refusal blocks the conversion.
pub(super) fn encodeNode(bibliography: &Bibliography, options: &RenderOptions) -> Result<Parsed<Node>, Failure> {
	let mut writer = Writer { bibliography, policy: &options.allowLoss, expand: options.macros == MacroMode::Expand, expansion: Cell::default(), diagnostics: Vec::new(), blocked: false };
	let node = match options.profile {
		Profile::Version1 => writer.writeDocument(),
		Profile::ZettelJl2 => legacy::write(&mut writer),
	}?;
	let Writer { mut diagnostics, blocked, .. } = writer;
	if blocked {
		return Err(Failure { diagnostics });
	}
	diagnostics.extend(bibliography.findCollisions());
	return Ok(Parsed { value: node, diagnostics });
}


// --------------------------------------------------------------------------------------------- //
//
/// Finds the value of the first member called `name`.
///
/// # Inputs
/// - `members`: the members of an object, in order.
/// - `name`: the member name to look for.
///
/// # Output
/// Returns the value of the first member with that name, or `None` when there is none.
fn findMember<'a>(members: &'a [(String, Node)], name: &str) -> Option<&'a Node> {
	return members.iter().find(|(n, _)| n == name).map(|(_, v)| v);
}


// --------------------------------------------------------------------------------------------- //
//                                            reader                                             //
// --------------------------------------------------------------------------------------------- //


/// State of one reading: the diagnostics, and where in the document they arise.
///
/// # Fields
/// - `options`: how strictly the document is read.
/// - `diagnostics`: every diagnostic reported so far.
/// - `entry`: key of the entry being read, for the diagnostics.
/// - `field`: name of the field being read, for the diagnostics.
/// - `unknown`: unknown members of the current entry or document, by path.
/// - `versioned`: whether the document is of version 1, which is read as its schema says.
/// - `lines`: whether the input is JSON Lines, whose entries may carry `extensions`.
/// - `nameFields`: the fields whose values are name lists.
pub(super) struct Reader<'a> {
	pub(super) options: &'a ParseOptions,
	diagnostics: Vec<Diagnostic>,
	entry: Option<String>,
	pub(super) field: Option<String>,
	unknown: Vec<(String, Value)>,
	versioned: bool,
	lines: bool,
	nameFields: NameFields,
}

impl<'a> Reader<'a> {
	/// Starts a reading with no diagnostics, and the name fields of `options`.
	///
	/// # Inputs
	/// - `options`: how strictly the document is read.
	///
	/// # Output
	/// Returns a reader at the start of a document, not yet known to be of version 1.
	fn new(options: &'a ParseOptions) -> Self {
		return Self { options, diagnostics: Vec::new(), entry: None, field: None, unknown: Vec::new(), versioned: false, lines: false, nameFields: options.nameFields.clone() };
	}

	/// Accepts, in permissive mode only, what the schema of version 1 forbids and the legacy layouts allow.
	///
	/// Outside version 1 every value is read.
	/// In version 1 a value of the wrong type is an error, or a warning in permissive mode.
	///
	/// # Inputs
	/// - `what`: the value being read, for the message.
	/// - `expected`: the type that the schema requires.
	/// - `found`: the node that was read.
	///
	/// # Output
	/// Returns whether to read the value.
	/// `false` means an error was reported.
	fn acceptsLeniently(&mut self, what: &str, expected: &str, found: &Node) -> bool {
		if ! self.versioned {
			return true;
		}
		if ! self.options.permissive {
			self.reportWrongType(what, expected, found);
			return false;
		}
		self.warn("schema.invalidType", format!("{what} should be {expected}: it is read as in a legacy file"));
		return true;
	}

	/// Records a diagnostic, located at the current entry and field.
	///
	/// # Inputs
	/// - `code`: the stable code of the diagnostic.
	/// - `severity`: how serious the diagnostic is.
	/// - `message`: the text shown to the user.
	pub(super) fn report(&mut self, code: &'static str, severity: Severity, message: String) {
		let mut diagnostic = Diagnostic::new(code, severity, message);
		if let Some(entry) = &self.entry {
			diagnostic = diagnostic.attachEntry(entry.clone());
		}
		if let Some(field) = &self.field {
			diagnostic = diagnostic.attachField(field.clone());
		}
		self.diagnostics.push(diagnostic);
	}

	/// Records an error, located at the current entry and field.
	///
	/// # Inputs
	/// - `code`: the stable code of the error.
	/// - `message`: the text shown to the user.
	pub(super) fn reportError(&mut self, code: &'static str, message: impl Into<String>) {
		self.report(code, Severity::Error, message.into());
	}

	/// Records a warning, located at the current entry and field.
	///
	/// # Inputs
	/// - `code`: the stable code of the warning.
	/// - `message`: the text shown to the user.
	pub(super) fn warn(&mut self, code: &'static str, message: impl Into<String>) {
		self.report(code, Severity::Warning, message.into());
	}

	/// Unwraps the result of a model constructor, reporting its error.
	///
	/// # Inputs
	/// - `result`: the result of a model constructor.
	///
	/// # Output
	/// Returns the value, or `None` when `result` is an error, which is then reported.
	pub(super) fn takeModelResult<T>(&mut self, result: Result<T, ModelError>) -> Option<T> {
		return result.map_err(|e| self.reportError(e.getCode(), e.to_string())).ok();
	}

	/// Reports that the root of the document has none of the accepted shapes.
	fn reportUnknownShape(&mut self) {
		self.reportError(
			"schema.unknownShape",
			"expected an object with `schemaVersion`, an array of entries, or one entry \
             object with `key`, `type`, and `fields`",
		);
	}

	/// Reports a value of the wrong type, naming the type that was found.
	///
	/// # Inputs
	/// - `what`: the value that has the wrong type, for the message.
	/// - `expected`: the type that the value must have.
	/// - `found`: the node that was read.
	fn reportWrongType(&mut self, what: &str, expected: &str, found: &Node) {
		let found = match found {
			Node::Null => "null (write \"\" for an empty value)",
			Node::Plain { resolved, .. } if resolved.is_null() => "null (write \"\" for an empty value)",
			Node::Bool(_) => "a boolean",
			Node::Number(_) => "a number",
			Node::String(_) | Node::Plain { .. } => "a string",
			Node::Array(_) => "an array",
			Node::Object(_) => "an object",
		};
		self.reportError("schema.invalidType", format!("{what} must be {expected}, not {found}"));
	}

	/// Returns the items of an array, reporting an error when `node` is not one.
	///
	/// # Inputs
	/// - `what`: the value that should be an array, for the message.
	/// - `node`: the node to read.
	///
	/// # Output
	/// Returns the items, or `None` after reporting the wrong type.
	fn getArray<'n>(&mut self, what: &str, node: &'n Node) -> Option<&'n [Node]> {
		return match node {
			Node::Array(items) => Some(items),
			_ => {
				self.reportWrongType(what, "an array", node);
				None
			}
		};
	}

	/// Returns the members of an object, reporting repeated names.
	///
	/// # Inputs
	/// - `what`: the value that should be an object, for the message.
	/// - `node`: the node to read.
	///
	/// # Output
	/// Returns the members in order, or `None` after reporting the wrong type.
	fn getObject<'n>(&mut self, what: &str, node: &'n Node) -> Option<&'n [(String, Node)]> {
		let Node::Object(members) = node else {
			self.reportWrongType(what, "an object", node);
			return None;
		};
		self.checkUnique(what, members);
		return Some(members);
	}

	/// Reports every member name that repeats an earlier one.
	///
	/// # Inputs
	/// - `what`: the object that holds the members, for the message.
	/// - `members`: the members in order.
	fn checkUnique(&mut self, what: &str, members: &[(String, Node)]) {
		let mut seen = HashSet::new();
		for (name, _) in members {
			if ! seen.insert(name) {
				self.reportError("schema.duplicateMember", format!("the member {name:?} of {what} is repeated"));
			}
		}
	}

	/// Returns the value of the member `name`, reporting an error when it is missing.
	///
	/// # Inputs
	/// - `what`: the object that should hold the member, for the message.
	/// - `members`: the members of that object.
	/// - `name`: the member name that is required.
	///
	/// # Output
	/// Returns the value, or `None` after reporting the missing member.
	fn getRequired<'n>(&mut self, what: &str, members: &'n [(String, Node)], name: &str) -> Option<&'n Node> {
		let found = findMember(members, name);
		if found.is_none() {
			self.reportError("schema.missingMember", format!("{what} has no `{name}`"));
		}
		return found;
	}

	/// Handles every member not named in `known`, which is an error when strict.
	///
	/// In permissive mode each such member is converted with [`Reader::convertToJson`] and kept in `unknown`, with a warning, so that it is moved to `extensions` later.
	/// A member whose value cannot be converted is skipped, as its error is already reported.
	///
	/// # Inputs
	/// - `path`: the path of `members`, prefixed to the names kept in `unknown`.
	/// - `members`: the members of an object.
	/// - `known`: the member names that are read elsewhere.
	fn collectUnknown(&mut self, path: &str, members: &[(String, Node)], known: &[&str]) {
		for (name, value) in members {
			if known.contains(&name.as_str()) {
				continue;
			}
			let message = format!("unknown member {:?}", format!("{path}{name}"));
			if ! self.options.permissive {
				self.reportError("schema.unknownMember", message);
			} else if let Some(value) = self.convertToJson(value) {
				self.warn("schema.unknownMember", message + ": moved to `extensions`");
				self.unknown.push((format!("{path}{name}"), value));
			}
		}
	}

	/// Converts any tree to a JSON value, as `extensions` hold it.
	///
	/// # Inputs
	/// - `node`: the tree to convert.
	///
	/// # Output
	/// Returns the JSON value, or `None` when an object in the tree repeats a member name, which is then reported.
	fn convertToJson(&mut self, node: &Node) -> Option<Value> {
		return Some(match node {
			Node::Null => Value::Null,
			Node::Bool(b) => Value::Bool(*b),
			Node::Number(n) => Value::Number(n.clone()),
			Node::String(s) => Value::String(s.clone()),
			Node::Plain { resolved, .. } => resolved.clone(),
			Node::Array(items) => Value::Array(items.iter().map(|item| self.convertToJson(item)).collect::<Option<_>>()?),
			Node::Object(_) => {
				let members = self.getObject("an object in `extensions`", node)?;
				let mut map = Map::new();
				for (name, value) in members {
					map.insert(name.clone(), self.convertToJson(value)?);
				}
				Value::Object(map)
			}
		});
	}

	/// Reads the `extensions` member, if present, into `target`.
	///
	/// # Inputs
	/// - `members`: the members of the entry or document.
	/// - `target`: the extensions to fill.
	fn readExtensions(&mut self, members: &[(String, Node)], target: &mut Extensions) {
		let Some(node) = findMember(members, "extensions") else {
			return;
		};
		let Some(members) = self.getObject("`extensions`", node) else {
			return;
		};
		for (name, value) in members {
			if let Some(value) = self.convertToJson(value) {
				target.insert(name.clone(), value);
			}
		}
	}

	/// Moves the collected unknown members into `zettel.unknown` of `target`.
	///
	/// A path that is already there, or a `zettel.unknown` that is not an object, is an error and the member is lost.
	///
	/// # Inputs
	/// - `target`: the extensions of the entry or document.
	fn keepUnknown(&mut self, target: &mut Extensions) {
		if self.unknown.is_empty() {
			return;
		}
		let kept = target.entry(unknownDocument.to_owned()).or_insert_with(|| Value::Object(Map::new()));
		let mut clashes = Vec::new();
		for (path, value) in std::mem::take(&mut self.unknown) {
			match kept.as_object_mut() {
				Some(map) if ! map.contains_key(&path) => {
					map.insert(path, value);
				}
				_ => clashes.push(path),
			}
		}
		for path in clashes {
			self.reportError("schema.duplicateMember", format!("`extensions.{unknownDocument}` cannot also hold {path:?}"));
		}
	}

	/// Reads a string; no other type is converted.
	///
	/// # Inputs
	/// - `what`: the value that should be a string, for the message.
	/// - `node`: the node to read.
	///
	/// # Output
	/// Returns the text, or `None` after reporting the wrong type.
	/// A plain scalar counts with its source text, unless it resolves to null.
	fn readString(&mut self, what: &str, node: &Node) -> Option<String> {
		return match node {
			Node::String(s) => Some(s.clone()),
			Node::Plain { text, resolved } if ! resolved.is_null() => Some(text.clone()),
			_ => {
				self.reportWrongType(what, "a string", node);
				None
			}
		};
	}

	/// Reads text or a concatenation.
	///
	/// A node that is not an object is read as text.
	/// An object must hold a `concat` array, whose items are text or objects with a `macro` name.
	///
	/// # Inputs
	/// - `what`: the value being read, for the message.
	/// - `path`: the path of the value, for the names kept in `unknown`.
	/// - `node`: the node to read.
	///
	/// # Output
	/// Returns the text or the expression, or `None` after reporting the error.
	fn readText(&mut self, what: &str, path: &str, node: &Node) -> Option<FieldValue> {
		if ! matches!(node, Node::Object(_)) {
			return self._readScalar(what, node).map(FieldValue::Text);
		}
		let members = self.getObject(what, node)?;
		self.collectUnknown(path, members, &["concat"]);
		let concat = self.getRequired(what, members, "concat")?;
		let mut pieces = Vec::new();
		for (i, item) in self.getArray("`concat`", concat)?.iter().enumerate() {
			if let Node::Object(_) = item {
				let members = self.getObject("a macro reference", item)?;
				self.collectUnknown(&format!("{path}concat[{i}]."), members, &["macro"]);
				let name = self.getRequired("a macro reference", members, "macro")?;
				let mut name = self.readString("`macro`", name)?;
				if self.isRepairingNames() && ! isBibtexName(&name) {
					let repaired = repairBibtexName(&name, "macro");
					let code = if name.is_empty() { "model.emptyMacroName" } else { "model.invalidMacroName" };
					self.warn(code, format!("macro {name:?} is renamed {repaired:?}"));
					name = repaired;
				}
				pieces.push(Piece::Macro(name));
			} else {
				pieces.push(Piece::Text(self._readScalar("a concatenated piece", item)?));
			}
		}
		let expression = Expression::new(pieces);
		return self.takeModelResult(expression).map(FieldValue::Expression);
	}

	/// Reads a string.
	/// Outside strict version 1 an integer is converted to decimal, with a diagnostic.
	///
	/// # Inputs
	/// - `what`: the value that should be a string, for the message.
	/// - `node`: the node to read.
	///
	/// # Output
	/// Returns the text, or `None` after reporting the wrong type.
	fn _readScalar(&mut self, what: &str, node: &Node) -> Option<String> {
		return match node {
			Node::Number(n) if (n.is_i64() || n.is_u64()) && (! self.versioned || self.options.permissive) => {
				let text = n.to_string();
				self.warn("schema.numberConverted", format!("the integer {text} is read as a string"));
				Some(text)
			}
			_ => self.readString(what, node),
		};
	}

	/// Deals with a person object that the model rejects: an error when strict, and otherwise a literal name made of its parts, or nothing if these are all blank.
	///
	/// # Inputs
	/// - `list`: the name list under construction.
	/// - `error`: why the model rejected the person.
	/// - `text`: the literal name to keep, when permissive.
	///
	/// # Output
	/// Returns `None` when strict, after reporting the error.
	/// Otherwise returns `Some(())`.
	fn keepLiteral(&mut self, list: &mut legacy::Names, error: ModelError, text: &str) -> Option<()> {
		if ! self.options.permissive {
			return self.takeModelResult(Err(error));
		}
		let code = error.getCode();
		if text == "others" {
			self.warn(code, format!("{error}: read as a truncated list"));
			list.markTruncated(self);
		} else if let Ok(person) = Person::buildLiteral(text) {
			self.warn(code, format!("{error}: {text:?} is kept as a literal name"));
			list.push(self, person);
		} else {
			self.warn("name.skipped", format!("{error}: the name is skipped"));
		}
		return Some(());
	}

	/// Checks whether names that BibTeX cannot write are repaired, as in permissive legacy reading.
	///
	/// # Output
	/// Returns `true` when the reading is permissive and the document is not version 1.
	fn isRepairingNames(&self) -> bool {
		return self.options.permissive && ! self.versioned;
	}

	/// Reads one entry object, of either layout.
	/// `extensions` exists only in version 1.
	///
	/// Clears the entry and field names, sets aside the unknown members of the enclosing document while the entry is read, and restores them afterwards.
	///
	/// # Inputs
	/// - `position`: index of the entry in its array, used for a generated key.
	/// - `node`: the entry object.
	///
	/// # Output
	/// Returns the entry, or `None` when it cannot be read, after reporting the error.
	pub(super) fn readEntry(&mut self, position: usize, node: &Node) -> Option<Entry> {
		let what = format!("entry {position}");
		self.entry = None;
		self.field = None;
		let outer = std::mem::take(&mut self.unknown);
		let entry = self._readEntryObject(position, &what, node);
		self.unknown = outer;
		self.entry = None;
		self.field = None;
		return entry;
	}

	/// Reads one entry object: its `key`, `type` and `fields`, then its `extensions` and unknown members.
	///
	/// # Inputs
	/// - `position`: index of the entry in its array, used for a generated key.
	/// - `what`: the entry, for the messages.
	/// - `node`: the entry object.
	///
	/// # Output
	/// Returns the entry, or `None` when `key`, `type` or `fields` cannot be read.
	fn _readEntryObject(&mut self, position: usize, what: &str, node: &Node) -> Option<Entry> {
		let members = self.getObject(what, node)?;
		let key = self.getRequired(what, members, "key")?;
		let key = self.readString("`key`", key)?;
		self.entry = Some(key.clone());
		let key = self._readKey(position, key);
		let entryType = self.getRequired(what, members, "type")?;
		let entryType = self.readString("`type`", entryType)?;
		let entryType = self._readEntryType(entryType);
		let mut entry = Entry::new(key?, entryType?);

		let fields = self.getRequired(what, members, "fields")?;
		let membersOfFields = self.getObject("`fields`", fields)?;
		for (name, value) in membersOfFields {
			self.field = Some(name.clone());
			let name = self._repairFieldName(name, &entry, membersOfFields);
			// An exact repetition is already reported as a repeated member.
			if entry.getFields().iter().any(|(n, _)| n == name) {
				continue;
			}
			if let Some(value) = self._readValue(&name, value) {
				let added = entry.addWith(name, value, &self.nameFields);
				self.takeModelResult(added);
			}
		}
		self.field = None;

		let known: &[&str] = if self.versioned || self.lines {
			self.readExtensions(members, entry.getExtensionsMut());
			&["key", "type", "fields", "extensions"]
		} else {
			&["key", "type", "fields"]
		};
		self.collectUnknown("", members, known);
		self.keepUnknown(entry.getExtensionsMut());
		return Some(entry);
	}

	/// Reads a citation key.
	/// Permissive reading replaces what a key cannot hold by `_`.
	///
	/// The key is trimmed and forbidden characters become `_`; an empty result becomes `entry` followed by the position.
	/// Each repair is reported as a warning.
	///
	/// # Inputs
	/// - `position`: index of the entry in its array, used for a generated key.
	/// - `text`: the key as written.
	///
	/// # Output
	/// Returns the key, or `None` when it is invalid and not read permissively, after reporting the error.
	fn _readKey(&mut self, position: usize, text: String) -> Option<CitationKey> {
		let error = match CitationKey::new(text.clone()) {
			Ok(key) => return Some(key),
			Err(error) => error,
		};
		if ! self.options.permissive {
			return self.takeModelResult(Err(error));
		}
		let isForbidden = |c: char| c.is_whitespace() || matches!(c, ',' | '{' | '}' | '\u{feff}');
		let mut repaired = text.trim().replace(isForbidden, "_");
		if repaired.is_empty() {
			repaired = format!("entry{position}");
		}
		self.entry = Some(repaired.clone());
		self.warn(error.getCode(), format!("the key {text:?} is replaced by {repaired:?}"));
		let key = CitationKey::new(repaired);
		return self.takeModelResult(key);
	}

	/// Reads an entry type, repairing it when the reading is permissive legacy reading.
	///
	/// A repaired type is the result of `repairBibtexName` with `misc` as the fallback, with a trailing `_` added when it is reserved.
	/// The repair is reported as a warning.
	///
	/// # Inputs
	/// - `name`: the entry type as written.
	///
	/// # Output
	/// Returns the entry type, or `None` when it is invalid, after reporting the error.
	fn _readEntryType(&mut self, mut name: String) -> Option<EntryType> {
		let mut result = EntryType::new(name.clone());
		if self.isRepairingNames()
			&& let Err(error) = &result
		{
			let mut repaired = repairBibtexName(&name, "misc");
			if isReservedType(&repaired) {
				repaired.push('_');
			}
			std::mem::swap(&mut name, &mut repaired);
			let message = format!("entry type {repaired:?} is replaced by {name:?}");
			self.warn(error.getCode(), message);
			result = EntryType::new(name);
		}
		return self.takeModelResult(result);
	}

	/// Returns the name under which a field is kept.
	/// A repaired name is made unlike those of the other `members`.
	///
	/// If the repaired name is taken, a numeric suffix `_2`, `_3`, and so on is added until the name is free in `entry` and among `members`.
	/// The repair is reported as a warning.
	///
	/// # Inputs
	/// - `name`: the field name as written.
	/// - `entry`: the entry read so far, which must not gain a clashing name.
	/// - `members`: the members of the `fields` object.
	///
	/// # Output
	/// Returns the name under which the field is kept.
	fn _repairFieldName(&mut self, name: &str, entry: &Entry, members: &[(String, Node)]) -> String {
		if ! self.isRepairingNames() || isBibtexName(name) {
			return name.to_owned();
		}
		let base = repairBibtexName(name, "field");
		let isTaken = |candidate: &str| entry.get(candidate).is_some() || members.iter().any(|(other, _)| other.eq_ignore_ascii_case(candidate));
		let mut repaired = base.clone();
		let mut n = 1;
		while isTaken(&repaired) {
			n += 1;
			repaired = format!("{base}_{n}");
		}
		let code = if name.is_empty() { "model.emptyFieldName" } else { "model.invalidFieldName" };
		self.warn(code, format!("field {name:?} is renamed {repaired:?}"));
		return repaired;
	}

	/// Reads the value of the field `name` as a name list or as text.
	///
	/// An array is a name list in a name field and an error elsewhere.
	/// Text in a name field is read as a name line when it is not empty, which needs leniency.
	///
	/// # Inputs
	/// - `name`: the name of the field.
	/// - `node`: the node holding the value.
	///
	/// # Output
	/// Returns the field value, or `None` after reporting the error.
	fn _readValue(&mut self, name: &str, node: &Node) -> Option<FieldValue> {
		let isName = self.nameFields.hasName(name);
		let path = format!("fields.{name}.");
		return match node {
			Node::Array(items) if isName => self._readNames(name, items).map(FieldValue::Names),
			Node::Array(_) => {
				let error = ModelError::UnexpectedNames(name.to_owned());
				self.takeModelResult(Err(error))
			}
			_ => match self.readText("a field value", &path, node)? {
				FieldValue::Text(line) if isName => {
					if ! line.is_empty() && ! self.acceptsLeniently("a name field", "a name array", node) {
						return None;
					}
					legacy::readNameLine(self, name, &line).map(FieldValue::Names)
				}
				value => Some(value),
			},
		};
	}

	/// Reads a name array of person objects and, as Zettel.jl writes them, strings.
	///
	/// An object with `others` and neither `family` nor `literal` marks the list as truncated; with either, it is read as a person and `others` is an unknown member.
	/// A `literal` object is a literal name.
	/// Other objects are personal names.
	/// Strings are read as names when leniency allows.
	///
	/// # Inputs
	/// - `field`: the name of the field, for the messages.
	/// - `items`: the items of the array.
	///
	/// # Output
	/// Returns the name list, or `None` when an item is refused.
	fn _readNames(&mut self, field: &str, items: &[Node]) -> Option<NameList> {
		let mut list = legacy::Names::default();
		for (i, item) in items.iter().enumerate() {
			if let Node::Object(_) = item {
				let members = self.getObject("a person", item)?;
				let path = format!("fields.{field}[{i}].");
				let has = |name| findMember(members, name).is_some();
				// A person that also carries `others` is kept as a person, and `others` is an unknown member of it.
				if has("others") && ! has("family") && ! has("literal") {
					self.collectUnknown(&path, members, &["others"]);
					match findMember(members, "others") {
						Some(Node::Bool(true)) => list.markTruncated(self),
						Some(Node::Plain { resolved, .. }) if resolved == &Value::Bool(true) => {
							list.markTruncated(self);
						}
						_ => self.reportError("schema.invalidType", "`others` must be true"),
					}
				} else if has("literal") {
					self.collectUnknown(&path, members, &["literal"]);
					let name = self.readString("`literal`", findMember(members, "literal")?)?;
					match Person::buildLiteral(name.clone()) {
						Ok(person) => list.push(self, person),
						Err(error) => self.keepLiteral(&mut list, error, &name)?,
					}
				} else {
					self._readPerson(&mut list, &path, members)?;
				}
			} else if self.acceptsLeniently("a name", "an object", item) {
				let text = self.readString("a name", item)?;
				list.readItem(self, field, &text)?;
			}
		}
		return Some(list.finish());
	}

	/// Reads a personal name object, with `family` and optional `prefix`, `suffix` and `given`.
	///
	/// A person the model accepts is pushed onto `list`.
	/// One it rejects is kept as a literal name made of its parts, through [`Reader::keepLiteral`].
	///
	/// # Inputs
	/// - `list`: the name list under construction.
	/// - `path`: the path of the person, for the names kept in `unknown`.
	/// - `members`: the members of the person object.
	///
	/// # Output
	/// Returns `None` when a member is missing or has the wrong type, or when the error is refused.
	/// Otherwise returns `Some(())`.
	fn _readPerson(&mut self, list: &mut legacy::Names, path: &str, members: &[(String, Node)]) -> Option<()> {
		self.collectUnknown(path, members, &["prefix", "family", "suffix", "given"]);
		let family = self.getRequired("a person", members, "family")?;
		let family = self.readString("`family`", family)?;
		let mut getOptional = |name| match findMember(members, name) {
			Some(node) => self.readString(name, node).map(Some),
			None => Some(None),
		};
		let prefix = getOptional("prefix")?;
		let suffix = getOptional("suffix")?;
		let given = getOptional("given")?;
		match Person::buildPersonal(family.clone(), given.clone(), prefix.clone(), suffix.clone()) {
			Ok(person) => list.push(self, person),
			Err(error) => {
				let isFilled = |part: &String| ! part.trim().is_empty();
				let head: Vec<_> = prefix.into_iter().chain([family]).filter(isFilled).collect();
				let mut text = head.join(" ");
				for part in [suffix, given].into_iter().flatten().filter(isFilled) {
					text = format!("{text}, {part}");
				}
				self.keepLiteral(list, error, &text)?;
			}
		}
		return Some(());
	}

	/// Reads a version 1 document from its root members, after checking `schemaVersion`.
	///
	/// Reads `nameFields`, `strings`, `preambles`, `comments` and `entries` into `bibliography`, then `extensions` and the unknown members.
	/// A version other than 1 is reported and nothing else is read.
	///
	/// # Inputs
	/// - `version`: the value of `schemaVersion`.
	/// - `members`: the members of the root object.
	/// - `bibliography`: the bibliography to fill.
	fn readDocument(&mut self, version: &Node, members: &[(String, Node)], bibliography: &mut Bibliography) {
		// JSON Schema does not tell `1.0` from `1`.
		let number = match version {
			Node::Number(n) => n.as_f64(),
			Node::Plain { resolved, .. } => resolved.as_f64(),
			_ => None,
		};
		let current = currentSchemaVersion as f64;
		match number {
			Some(n) if n == current => {}
			Some(n) if n > current && n.fract() == 0.0 => {
				return self.reportError("schema.unsupportedVersion", format!("schema version {n} is newer than {currentSchemaVersion}"));
			}
			_ => {
				return self.reportError("schema.invalidVersion", "`schemaVersion` must be a positive integer");
			}
		}
		self.checkUnique("the document", members);
		self.versioned = true;
		self.nameFields = NameFields::default();

		let getOptional = |reader: &mut Self, name: &str| match findMember(members, name) {
			Some(node) => reader.getArray(name, node).unwrap_or_default().to_vec(),
			None => Vec::new(),
		};
		for node in &getOptional(self, "nameFields") {
			if let Some(name) = self.readString("a name field", node) {
				if isBibtexName(&name) {
					self.nameFields.insert(&name);
				} else {
					let error = ModelError::InvalidFieldName(name);
					self.takeModelResult::<()>(Err(error));
				}
			}
		}
		for (i, node) in getOptional(self, "strings").iter().enumerate() {
			let what = "a string definition";
			let path = format!("strings[{i}].");
			let Some(members) = self.getObject(what, node) else {
				continue;
			};
			self.collectUnknown(&path, members, &["name", "value"]);
			let name = self.getRequired(what, members, "name").and_then(|n| self.readString("`name`", n));
			let value = self.getRequired(what, members, "value").and_then(|v| self.readText("`value`", &format!("{path}value."), v));
			if let (Some(name), Some(value)) = (name, value)
				&& let Some(definition) = self.takeModelResult(StringDefinition::new(name, value))
			{
				let pushed = bibliography.pushString(definition);
				self.takeModelResult(pushed);
			}
		}
		for (i, node) in getOptional(self, "preambles").iter().enumerate() {
			if let Some(value) = self.readText("a preamble", &format!("preambles[{i}]."), node) {
				let pushed = bibliography.pushPreamble(value);
				self.takeModelResult(pushed);
			}
		}
		for node in &getOptional(self, "comments") {
			if let Some(comment) = self.readString("a comment", node) {
				bibliography.getCommentsMut().push(comment);
			}
		}
		if let Some(entries) = self.getRequired("the document", members, "entries") {
			for (i, node) in self.getArray("`entries`", entries).unwrap_or_default().iter().enumerate() {
				if let Some(entry) = self.readEntry(i, node) {
					bibliography.push(entry);
				}
			}
		}
		self.readExtensions(members, bibliography.getExtensionsMut());
		self.collectUnknown("", members, &["schemaVersion", "nameFields", "strings", "preambles", "comments", "entries", "extensions"]);
		self.keepUnknown(bibliography.getExtensionsMut());
	}
}


// --------------------------------------------------------------------------------------------- //
//                                            writer                                             //
// --------------------------------------------------------------------------------------------- //


/// State of one writing: the loss policy and what it has stopped.
///
/// # Fields
/// - `bibliography`: the bibliography being written.
/// - `policy`: which losses the caller allows.
/// - `expand`: whether macros are expanded rather than written as `strings` and concatenations.
/// - `expansion`: what macro expansion has used, over the whole document.
/// - `diagnostics`: every diagnostic reported so far.
/// - `blocked`: whether a loss or refusal has stopped the conversion.
pub(super) struct Writer<'a> {
	pub(super) bibliography: &'a Bibliography,
	policy: &'a LossPolicy,
	pub(super) expand: bool,
	expansion: Cell<Expansion>,
	diagnostics: Vec<Diagnostic>,
	blocked: bool,
}

impl Writer<'_> {
	/// Records a data loss, which blocks the conversion unless the policy allows it.
	///
	/// An allowed loss is a warning.
	/// A loss that is not allowed is an error, and it blocks the conversion.
	///
	/// # Inputs
	/// - `code`: the stable code of the loss.
	/// - `message`: the text shown to the user.
	/// - `entry`: key of the entry that loses data, if the loss is in an entry.
	pub(super) fn lose(&mut self, code: &'static str, message: String, entry: Option<&str>) {
		let allowed = self.policy.accepts(code);
		self.blocked |= ! allowed;
		let severity = if allowed { Severity::Warning } else { Severity::Error };
		let diagnostic = Diagnostic::new(code, severity, message);
		self.diagnostics.push(match entry {
			Some(key) => diagnostic.attachEntry(key),
			None => diagnostic,
		});
	}

	/// Stops the conversion whatever the loss policy: the output would be unusable.
	///
	/// # Inputs
	/// - `code`: the stable code of the refusal.
	/// - `message`: the text shown to the user.
	/// - `entry`: key of the entry that cannot be written.
	pub(super) fn refuse(&mut self, code: &'static str, message: String, entry: &str) {
		self.blocked = true;
		let diagnostic = Diagnostic::new(code, Severity::Error, message);
		self.diagnostics.push(diagnostic.attachEntry(entry));
	}

	/// Records a diagnostic that does not stop the conversion.
	///
	/// # Inputs
	/// - `diagnostic`: the diagnostic to keep.
	pub(super) fn note(&mut self, diagnostic: Diagnostic) {
		self.diagnostics.push(diagnostic);
	}

	/// Records the losses of a format that holds only a list of entries: macros, `@preamble`, `@comment`, and document `extensions`.
	///
	/// Expanded macros are only noted.
	///
	/// # Inputs
	/// - `holder`: the files that cannot hold these parts, for the messages.
	pub(super) fn loseDocumentParts(&mut self, holder: &str) {
		let bibliography = self.bibliography;
		let hasMacros = ! bibliography.getStrings().is_empty() || bibliography.getEntries().iter().flat_map(|e| e.getFields().iter()).any(|(_, v)| matches!(v, FieldValue::Expression(_)));
		if hasMacros {
			let message = "macros are expanded and `strings` is omitted".to_owned();
			if self.expand {
				self.note(Diagnostic::new("convert.lossMacros", Severity::Info, message));
			} else {
				self.lose("convert.lossMacros", message, None);
			}
		}
		for (present, code, what) in [(! bibliography.getPreambles().is_empty(), "convert.lossPreambles", "`@preamble`"), (! bibliography.getComments().is_empty(), "convert.lossComments", "`@comment`"), (! bibliography.getExtensions().is_empty(), "convert.lossExtensions", "`extensions`")] {
			if present {
				self.lose(code, format!("{holder} cannot hold {what}"), None);
			}
		}
	}

	/// Writes the entries of version 1 for JSON Lines, with macros expanded.
	///
	/// # Output
	/// Returns one object node per entry.
	///
	/// # Errors
	/// Returns [`Failure`] if a value cannot be resolved.
	fn writeLines(&mut self) -> Result<Vec<Node>, Failure> {
		self.loseDocumentParts("JSON Lines files");
		self.expand = true;
		let extra = self._getExtraNameFields();
		let mut nameFields = NameFields::default();
		for name in &extra {
			nameFields.insert(name);
		}
		if ! extra.is_empty() {
			let list = extra.into_iter().collect::<Vec<_>>().join(",");
			self.note(Diagnostic::new("convert.nameFields", Severity::Info, format!("JSON Lines files cannot declare name fields: read this one with the name fields {list}")));
		}
		return self._writeEntries(&nameFields);
	}

	/// Returns the text of a field value, with its macros expanded within the bibliography.
	///
	/// The expansion count is kept in `expansion`, over the whole document.
	///
	/// # Inputs
	/// - `value`: the field value to resolve.
	///
	/// # Output
	/// Returns the resolved text.
	///
	/// # Errors
	/// Returns [`Failure`] with the diagnostic of the failed resolution.
	pub(super) fn resolve(&self, value: &FieldValue) -> Result<String, Failure> {
		let mut total = self.expansion.get();
		let line = self.bibliography.resolveWithin(value, &mut total);
		self.expansion.set(total);
		return line.map_err(|e| Diagnostic::from(e).into());
	}

	/// Writes a text value of version 1, which is a string or a concatenation.
	///
	/// An unexpanded expression is written as a `concat` object.
	/// Any other text is written as a resolved string.
	///
	/// # Inputs
	/// - `value`: the text value to write.
	///
	/// # Output
	/// Returns the string or `concat` node.
	///
	/// # Errors
	/// Returns [`Failure`] if the value cannot be resolved.
	fn writeText(&self, value: &FieldValue) -> Result<Node, Failure> {
		return match value {
			FieldValue::Expression(expression) if ! self.expand => {
				let pieces = expression.pieces().iter().map(|piece| match piece {
					Piece::Text(s) => Node::buildString(s),
					Piece::Macro(name) => Node::buildObject([("macro", Node::buildString(name))]),
				});
				Ok(Node::buildObject([("concat", Node::Array(pieces.collect()))]))
			}
			_ => self.resolve(value).map(Node::String),
		};
	}

	/// Writes a version 1 document from the bibliography.
	///
	/// Writes `schemaVersion`, then `nameFields` for any extra name fields, `strings` unless macros are expanded, `preambles`, `comments`, `entries`, and `extensions`.
	///
	/// # Output
	/// Returns the root object node.
	///
	/// # Errors
	/// Returns [`Failure`] if a value cannot be resolved.
	fn writeDocument(&mut self) -> Result<Node, Failure> {
		let bibliography = self.bibliography;
		let mut members = vec![("schemaVersion", Node::Number(currentSchemaVersion.into()))];

		let extra = self._getExtraNameFields();
		let mut nameFields = NameFields::default();
		for name in &extra {
			nameFields.insert(name);
		}
		if ! extra.is_empty() {
			let extra = extra.iter().map(Node::buildString).collect();
			members.push(("nameFields", Node::Array(extra)));
		}

		let hasMacros = ! bibliography.getStrings().is_empty() || bibliography.getPreambles().iter().chain(bibliography.getEntries().iter().flat_map(|e| e.getFields().iter().map(|(_, v)| v))).any(|v| matches!(v, FieldValue::Expression(_)));
		if self.expand && hasMacros {
			// Requested explicitly, hence reported and never blocked.
			self.note(Diagnostic::new("convert.lossMacros", Severity::Info, "macros are expanded and `strings` is omitted"));
		}
		if ! self.expand && ! bibliography.getStrings().is_empty() {
			let strings = bibliography.getStrings().iter().map(|definition| Ok(Node::buildObject([("name", Node::buildString(definition.getName())), ("value", self.writeText(definition.getValue())?)]))).collect::<Result<_, Failure>>()?;
			members.push(("strings", Node::Array(strings)));
		}
		if ! bibliography.getPreambles().is_empty() {
			let preambles = bibliography.getPreambles().iter().map(|v| self.writeText(v)).collect::<Result<_, _>>()?;
			members.push(("preambles", Node::Array(preambles)));
		}
		if ! bibliography.getComments().is_empty() {
			let comments = bibliography.getComments().iter().map(Node::buildString);
			members.push(("comments", Node::Array(comments.collect())));
		}
		let entries = self._writeEntries(&nameFields)?;
		members.push(("entries", Node::Array(entries)));
		if ! bibliography.getExtensions().is_empty() {
			members.push(("extensions", writeExtensions(bibliography.getExtensions())));
		}
		return Ok(Node::buildObject(members));
	}

	/// Writes the entries in the version 1 layout.
	///
	/// # Inputs
	/// - `nameFields`: the fields that the document declares as name fields.
	///
	/// # Output
	/// Returns one object node per entry.
	///
	/// # Errors
	/// Returns [`Failure`] if a value cannot be resolved.
	fn _writeEntries(&mut self, nameFields: &NameFields) -> Result<Vec<Node>, Failure> {
		let bibliography = self.bibliography;
		return bibliography
			.getEntries()
			.iter()
			.map(|entry| {
				let mut members = getEntryHead(entry);
				let key = entry.getKey().getStr();
				let fields = entry
					.getFields()
					.iter()
					.map(|(name, value)| {
						let node = self._writeValue(name, value, nameFields, key)?;
						return Ok((name.to_owned(), node));
					})
					.collect::<Result<_, Failure>>()?;
				members.push(("fields", Node::Object(fields)));
				if ! entry.getExtensions().is_empty() {
					members.push(("extensions", writeExtensions(entry.getExtensions())));
				}
				return Ok(Node::buildObject(members));
			})
			.collect::<Result<_, Failure>>();
	}

	/// Writes the value of a field, which is a name field or not as the document declares.
	///
	/// A name list is written as an array of people.
	/// Text in a name field is refused, and an expanded macro in a name field is resolved and split into names, with its diagnostics kept.
	///
	/// # Inputs
	/// - `name`: the name of the field.
	/// - `value`: the field value.
	/// - `nameFields`: the fields that the document declares as name fields.
	/// - `key`: key of the entry, for the diagnostics.
	///
	/// # Output
	/// Returns the node for the field value.
	///
	/// # Errors
	/// Returns [`Failure`] if the value cannot be resolved.
	fn _writeValue(&mut self, name: &str, value: &FieldValue, nameFields: &NameFields, key: &str) -> Result<Node, Failure> {
		let isName = nameFields.hasName(name);
		return match value {
			FieldValue::Names(list) => Ok(writePeople(list)),
			FieldValue::Text(_) if isName => {
				let message = format!("{name}: version 1 cannot hold text in a name field");
				self.refuse("convert.textInNameField", message, key);
				self.writeText(value)
			}
			// Expanded, the macros of a name field leave names to be split.
			FieldValue::Expression(_) if isName && self.expand => {
				let line = self.resolve(value)?;
				let options = ParseOptions { permissive: true, ..ParseOptions::default() };
				let mut reader = Reader::new(&options);
				reader.entry = Some(key.to_owned());
				reader.field = Some(name.to_owned());
				let list = legacy::readNameLine(&mut reader, name, &line);
				self.blocked |= reader.diagnostics.iter().any(|d| d.getSeverity() == Severity::Error);
				self.diagnostics.append(&mut reader.diagnostics);
				Ok(writePeople(&list.unwrap_or_default()))
			}
			_ => self.writeText(value),
		};
	}

	/// Collects the name fields beyond the standard ones that hold names.
	///
	/// # Output
	/// Returns the lowercased names of the fields that hold a name list and are not standard name fields, in sorted order.
	fn _getExtraNameFields(&self) -> BTreeSet<String> {
		let standard = NameFields::default();
		return self.bibliography.getEntries().iter().flat_map(|e| e.getFields().iter()).filter(|(name, v)| matches!(v, FieldValue::Names(_)) && ! standard.hasName(name)).map(|(name, _)| name.to_ascii_lowercase()).collect();
	}
}


// --------------------------------------------------------------------------------------------- //
//
/// Builds the `key` and `type` members, common to both layouts.
///
/// # Inputs
/// - `entry`: the entry to describe.
///
/// # Output
/// Returns the `key` and `type` members, in that order.
pub(super) fn getEntryHead<'a>(entry: &Entry) -> Vec<(&'a str, Node)> {
	return vec![("key", Node::buildString(entry.getKey().getStr())), ("type", Node::buildString(entry.getEntryType().getStr()))];
}


// --------------------------------------------------------------------------------------------- //
//
/// Writes extensions as an object with the same members.
///
/// # Inputs
/// - `extensions`: the extensions to write.
///
/// # Output
/// Returns the object node, in the order of `extensions`.
fn writeExtensions(extensions: &Extensions) -> Node {
	return Node::Object(extensions.iter().map(|(name, value)| (name.clone(), Node::from(value))).collect());
}


// --------------------------------------------------------------------------------------------- //
//
/// Writes a name array of version 1.
///
/// A truncated list ends with an `others` object.
///
/// # Inputs
/// - `list`: the name list to write.
///
/// # Output
/// Returns an array node with one object per person.
fn writePeople(list: &NameList) -> Node {
	let mut people: Vec<Node> = list.getNames().iter().map(_writePerson).collect();
	if list.isTruncated() {
		people.push(Node::buildObject([("others", Node::Bool(true))]));
	}
	return Node::Array(people);
}


/// Writes one person as a version 1 name object.
///
/// A literal name is written as `literal`.
/// A personal name is written with its present parts, from `prefix`, `family`, `suffix` and `given`.
///
/// # Inputs
/// - `person`: the person to write.
///
/// # Output
/// Returns the object node.
fn _writePerson(person: &Person) -> Node {
	return match person {
		Person::Literal(name) => Node::buildObject([("literal", Node::buildString(name.getStr()))]),
		Person::Personal(name) => {
			let parts = [("prefix", name.getPrefix()), ("family", Some(name.getFamily())), ("suffix", name.getSuffix()), ("given", name.getGiven())];
			Node::buildObject(parts.into_iter().filter_map(|(member, part)| Some((member, Node::buildString(part?)))))
		}
	};
}


// --------------------------------------------------------------------------------------------- //
//                                             tests                                             //
// --------------------------------------------------------------------------------------------- //


#[cfg(test)]
mod tests {
	use super::*;


// --------------------------------------------------------------------------------------------- //
//                                            helpers                                            //
// --------------------------------------------------------------------------------------------- //


	const schemaText: &str = include_str!("../../../../schemas/zettel-v1.schema.json");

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
}


// --------------------------------------------------------------------------------------------- //
