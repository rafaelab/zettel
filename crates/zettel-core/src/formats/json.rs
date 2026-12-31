//! JSON reader and writer, and the version 1 layout (docs/design/model.md section 4).
//!
//! The layouts are defined on [`Node`], a format-neutral tree that keeps member order and repeated members.
//! Another format reads by building a `Node` and calling [`fromNode`], and writes by emitting the result of [`toNode`].

use std::cell::Cell;
use std::collections::{BTreeSet, HashSet};
use std::fmt;

use serde::de::{Deserialize, Deserializer, MapAccess, SeqAccess, Visitor};
use serde::ser::{Serialize, SerializeMap, Serializer};
use serde_json::{Map, Number, Value, ser::PrettyFormatter};

use super::legacy;
use crate::model::{Expansion, isBibtexName, isReservedType, repairBibtexName};
use crate::{Bibliography, CitationKey, Diagnostic, Entry, EntryType, Expression, Extensions, Failure, FieldValue, Location, LossPolicy, MacroMode, ModelError, NameFields, NameList, ParseOptions, Parsed, Person, Piece, Profile, RenderOptions, Severity, StringDefinition};

const currentSchemaVersion: u64 = 1;
/// Member of `extensions` that receives unknown members in permissive mode.
const unknownDocument: &str = "zettel.unknown";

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
	pub(super) fn string(text: impl Into<String>) -> Self {
		Self::String(text.into())
	}

	/// Builds a [`Node::Object`] from members, kept in the order given.
	///
	/// # Inputs
	/// - `members`: pairs of member name and value.
	///
	/// # Output
	/// Returns the object node holding `members`.
	pub(super) fn object<'a>(members: impl IntoIterator<Item = (&'a str, Node)>) -> Self {
		Self::Object(members.into_iter().map(|(name, value)| (name.to_owned(), value)).collect())
	}
}

impl From<&Value> for Node {
	fn from(value: &Value) -> Self {
		match value {
			Value::Null => Self::Null,
			Value::Bool(b) => Self::Bool(*b),
			Value::Number(n) => Self::Number(n.clone()),
			Value::String(s) => Self::String(s.clone()),
			Value::Array(items) => Self::Array(items.iter().map(Self::from).collect()),
			Value::Object(members) => Self::Object(members.iter().map(|(name, value)| (name.clone(), Self::from(value))).collect()),
		}
	}
}

impl Serialize for Node {
	fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
		match self {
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
		}
	}
}

impl<'de> Deserialize<'de> for Node {
	fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
		deserializer.deserialize_any(NodeVisitor)
	}
}

/// Visitor that builds a [`Node`] from any JSON value, keeping member order and repeated members.
struct NodeVisitor;

impl<'de> Visitor<'de> for NodeVisitor {
	type Value = Node;

	fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
		f.write_str("a JSON value")
	}

	fn visit_unit<E>(self) -> Result<Node, E> {
		Ok(Node::Null)
	}

	fn visit_bool<E>(self, value: bool) -> Result<Node, E> {
		Ok(Node::Bool(value))
	}

	fn visit_i64<E>(self, value: i64) -> Result<Node, E> {
		Ok(Node::Number(value.into()))
	}

	fn visit_u64<E>(self, value: u64) -> Result<Node, E> {
		Ok(Node::Number(value.into()))
	}

	fn visit_f64<E: serde::de::Error>(self, value: f64) -> Result<Node, E> {
		Number::from_f64(value).map(Node::Number).ok_or_else(|| E::custom("the number is not finite"))
	}

	fn visit_str<E>(self, value: &str) -> Result<Node, E> {
		Ok(Node::string(value))
	}

	fn visit_string<E>(self, value: String) -> Result<Node, E> {
		Ok(Node::String(value))
	}

	fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Node, A::Error> {
		let mut items = Vec::new();
		while let Some(item) = seq.next_element()? {
			items.push(item);
		}
		Ok(Node::Array(items))
	}

	fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Node, A::Error> {
		let mut members = Vec::new();
		while let Some(member) = map.next_entry()? {
			members.push(member);
		}
		Ok(Node::Object(members))
	}
}

/// Parses JSON text in either layout into a [`Bibliography`].
///
/// A byte order mark is dropped. The input must be UTF-8 and well-formed JSON, and an integer that `i64` and `u64` cannot hold is refused, because serde_json would round it.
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
		return Err(Diagnostic::new("encoding.notUtf8", Severity::Error, "the input is not valid UTF-8").at(Location::fromOffset(input, error.valid_up_to())).into());
	}
	let node: Node = serde_json::from_slice(input).map_err(|error| {
		let lineStart: usize = input.split_inclusive(|&b| b == b'\n').take(error.line().saturating_sub(1)).map(<[u8]>::len).sum();
		let offset = lineStart + error.column().saturating_sub(1);
		Diagnostic::new("json.syntax", Severity::Error, error.to_string()).at(Location::fromOffset(input, offset))
	})?;
	// serde_json turns such an integer into the nearest floating-point number.
	if let Some(offset) = oversizedInteger(input) {
		return Err(Diagnostic::new("json.integerOutOfRange", Severity::Error, "the integer does not fit in 64 bits and would be rounded: write it as a string").at(Location::fromOffset(input, offset)).into());
	}
	fromNode(&node, options)
}

/// Finds the first integer outside the ranges of `i64` and `u64`.
///
/// `input` must be well-formed JSON. Strings are skipped, so digits inside them are not checked.
///
/// # Inputs
/// - `input`: the bytes of a well-formed JSON document.
///
/// # Output
/// Returns the position of that integer in `input`, or `None` when every integer fits.
fn oversizedInteger(input: &[u8]) -> Option<usize> {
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
			b'-' | b'0'..=b'9' => {
				let start = i;
				while i < input.len() && matches!(input[i], b'-' | b'+' | b'.' | b'e' | b'E' | b'0'..=b'9') {
					i += 1;
				}
				let token = std::str::from_utf8(&input[start..i]).ok()?;
				if !token.contains(['.', 'e', 'E']) && token.parse::<i64>().is_err() && token.parse::<u64>().is_err() {
					return Some(start);
				}
			}
			_ => i += 1,
		}
	}
	None
}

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
	let Parsed { value, diagnostics } = toNode(bibliography, options)?;
	let mut out = Vec::new();
	let formatter = PrettyFormatter::with_indent(b"\t");
	let mut serializer = serde_json::Serializer::with_formatter(&mut out, formatter);
	value.serialize(&mut serializer).map_err(|error| Diagnostic::new("json.write", Severity::Error, error.to_string()))?;
	out.push(b'\n');
	Ok(Parsed { value: out, diagnostics })
}

/// The layout that `fromNode` reads `node` in.
///
/// An object with `schemaVersion` is version 1. Anything else is read as the Zettel.jl layout.
///
/// # Inputs
/// - `node`: the root of a document.
///
/// # Output
/// Returns [`Profile::Version1`] or [`Profile::ZettelJl2`].
pub(super) fn layout(node: &Node) -> Profile {
	match node {
		Node::Object(members) if find(members, "schemaVersion").is_some() => Profile::Version1,
		_ => Profile::ZettelJl2,
	}
}

/// Detects the layout of a JSON document.
///
/// The document is parsed into a [`Node`] and then passed to [`layout`]. A byte order mark is dropped, as in [`parse`].
///
/// # Inputs
/// - `input`: the bytes of the document.
///
/// # Output
/// Returns the layout, or `None` when the input is not well-formed JSON.
pub(crate) fn profileOf(input: &[u8]) -> Option<Profile> {
	let input = input.strip_prefix(b"\xef\xbb\xbf").unwrap_or(input);
	serde_json::from_slice(input).ok().map(|node| layout(&node))
}

/// Reads a document in the version 1 layout or in the Zettel.jl layout.
///
/// A root array, or an object with `key`, `type` and `fields` but no `schemaVersion`, is read as entries of the Zettel.jl layout. An object with `schemaVersion` is read as version 1. Any other shape is an error. Collisions between entries are added to the diagnostics after reading.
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
pub(super) fn fromNode(node: &Node, options: &ParseOptions) -> Result<Parsed<Bibliography>, Failure> {
	let mut reader = Reader::new(options);
	let mut bibliography = Bibliography::new();
	match node {
		Node::Array(items) => legacy::readEntries(&mut reader, items, &mut bibliography),
		Node::Object(members) => {
			let has = |name| find(members, name).is_some();
			if let Some(version) = find(members, "schemaVersion") {
				reader.document(version, members, &mut bibliography);
			} else if has("key") && has("type") && has("fields") {
				legacy::readEntries(&mut reader, std::slice::from_ref(node), &mut bibliography);
			} else {
				reader.unknownShape();
			}
		}
		_ => reader.unknownShape(),
	}
	let mut diagnostics = reader.diagnostics;
	if diagnostics.iter().any(|d| d.severity() == Severity::Error) {
		return Err(Failure { diagnostics });
	}
	diagnostics.extend(bibliography.collisions());
	Ok(Parsed { value: bibliography, diagnostics })
}

/// The document tree in the layout of `options.profile`.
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
pub(super) fn toNode(bibliography: &Bibliography, options: &RenderOptions) -> Result<Parsed<Node>, Failure> {
	let mut writer = Writer { bibliography, policy: &options.allowLoss, expand: options.macros == MacroMode::Expand, expansion: Cell::default(), diagnostics: Vec::new(), blocked: false };
	let node = match options.profile {
		Profile::Version1 => writer.document(),
		Profile::ZettelJl2 => legacy::write(&mut writer),
	}?;
	let Writer { mut diagnostics, blocked, .. } = writer;
	if blocked {
		return Err(Failure { diagnostics });
	}
	diagnostics.extend(bibliography.collisions());
	Ok(Parsed { value: node, diagnostics })
}

/// The value of the first member called `name`.
///
/// # Inputs
/// - `members`: the members of an object, in order.
/// - `name`: the member name to look for.
///
/// # Output
/// Returns the value of the first member with that name, or `None` when there is none.
fn find<'a>(members: &'a [(String, Node)], name: &str) -> Option<&'a Node> {
	members.iter().find(|(n, _)| n == name).map(|(_, v)| v)
}

/// State of one reading: the diagnostics, and where in the document they arise.
///
/// # Fields
/// - `options`: how strictly the document is read.
/// - `diagnostics`: every diagnostic reported so far.
/// - `entry`: key of the entry being read, for the diagnostics.
/// - `field`: name of the field being read, for the diagnostics.
/// - `unknown`: unknown members of the current entry or document, by path.
/// - `versioned`: whether the document is of version 1, which is read as its schema says.
/// - `nameFields`: the fields whose values are name lists.
pub(super) struct Reader<'a> {
	pub(super) options: &'a ParseOptions,
	diagnostics: Vec<Diagnostic>,
	entry: Option<String>,
	pub(super) field: Option<String>,
	unknown: Vec<(String, Value)>,
	versioned: bool,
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
		Self { options, diagnostics: Vec::new(), entry: None, field: None, unknown: Vec::new(), versioned: false, nameFields: options.nameFields.clone() }
	}

	/// Accepts, in permissive mode only, what the schema of version 1 forbids and the legacy layouts allow.
	///
	/// Outside version 1 every value is read. In version 1 a value of the wrong type is an error, or a warning in permissive mode.
	///
	/// # Inputs
	/// - `what`: the value being read, for the message.
	/// - `expected`: the type that the schema requires.
	/// - `found`: the node that was read.
	///
	/// # Output
	/// Returns whether to read the value. `false` means an error was reported.
	fn leniency(&mut self, what: &str, expected: &str, found: &Node) -> bool {
		if !self.versioned {
			return true;
		}
		if !self.options.permissive {
			self.wrongType(what, expected, found);
			return false;
		}
		self.warn("schema.invalidType", format!("{what} should be {expected}: it is read as in a legacy file"));
		true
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
			diagnostic = diagnostic.inEntry(entry.clone());
		}
		if let Some(field) = &self.field {
			diagnostic = diagnostic.inField(field.clone());
		}
		self.diagnostics.push(diagnostic);
	}

	/// Records an error, located at the current entry and field.
	///
	/// # Inputs
	/// - `code`: the stable code of the error.
	/// - `message`: the text shown to the user.
	pub(super) fn error(&mut self, code: &'static str, message: impl Into<String>) {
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

	/// The value of a model constructor, or `None` with its error reported.
	///
	/// # Inputs
	/// - `result`: the result of a model constructor.
	///
	/// # Output
	/// Returns the value, or `None` when `result` is an error, which is then reported.
	pub(super) fn model<T>(&mut self, result: Result<T, ModelError>) -> Option<T> {
		result.map_err(|e| self.error(e.code(), e.to_string())).ok()
	}

	/// Reports that the root of the document has none of the accepted shapes.
	fn unknownShape(&mut self) {
		self.error(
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
	fn wrongType(&mut self, what: &str, expected: &str, found: &Node) {
		let found = match found {
			Node::Null => "null (write \"\" for an empty value)",
			Node::Plain { resolved, .. } if resolved.is_null() => "null (write \"\" for an empty value)",
			Node::Bool(_) => "a boolean",
			Node::Number(_) => "a number",
			Node::String(_) | Node::Plain { .. } => "a string",
			Node::Array(_) => "an array",
			Node::Object(_) => "an object",
		};
		self.error("schema.invalidType", format!("{what} must be {expected}, not {found}"));
	}

	/// The items of an array, or an error when `node` is not one.
	///
	/// # Inputs
	/// - `what`: the value that should be an array, for the message.
	/// - `node`: the node to read.
	///
	/// # Output
	/// Returns the items, or `None` after reporting the wrong type.
	fn array<'n>(&mut self, what: &str, node: &'n Node) -> Option<&'n [Node]> {
		match node {
			Node::Array(items) => Some(items),
			_ => {
				self.wrongType(what, "an array", node);
				None
			}
		}
	}

	/// The members of an object, with repeated names reported.
	///
	/// # Inputs
	/// - `what`: the value that should be an object, for the message.
	/// - `node`: the node to read.
	///
	/// # Output
	/// Returns the members in order, or `None` after reporting the wrong type.
	fn object<'n>(&mut self, what: &str, node: &'n Node) -> Option<&'n [(String, Node)]> {
		let Node::Object(members) = node else {
			self.wrongType(what, "an object", node);
			return None;
		};
		self.unique(what, members);
		Some(members)
	}

	/// Reports every member name that repeats an earlier one.
	///
	/// # Inputs
	/// - `what`: the object that holds the members, for the message.
	/// - `members`: the members in order.
	fn unique(&mut self, what: &str, members: &[(String, Node)]) {
		let mut seen = HashSet::new();
		for (name, _) in members {
			if !seen.insert(name) {
				self.error("schema.duplicateMember", format!("the member {name:?} of {what} is repeated"));
			}
		}
	}

	/// The value of the member `name`, or an error when it is missing.
	///
	/// # Inputs
	/// - `what`: the object that should hold the member, for the message.
	/// - `members`: the members of that object.
	/// - `name`: the member name that is required.
	///
	/// # Output
	/// Returns the value, or `None` after reporting the missing member.
	fn required<'n>(&mut self, what: &str, members: &'n [(String, Node)], name: &str) -> Option<&'n Node> {
		let found = find(members, name);
		if found.is_none() {
			self.error("schema.missingMember", format!("{what} has no `{name}`"));
		}
		found
	}

	/// Deals with every member not named in `known`: an error when strict.
	///
	/// In permissive mode each such member is converted with [`Reader::json`] and kept in `unknown`, with a warning, so that it is moved to `extensions` later. A member whose value cannot be converted is skipped, as its error is already reported.
	///
	/// # Inputs
	/// - `path`: the path of `members`, prefixed to the names kept in `unknown`.
	/// - `members`: the members of an object.
	/// - `known`: the member names that are read elsewhere.
	fn others(&mut self, path: &str, members: &[(String, Node)], known: &[&str]) {
		for (name, value) in members {
			if known.contains(&name.as_str()) {
				continue;
			}
			let message = format!("unknown member {:?}", format!("{path}{name}"));
			if !self.options.permissive {
				self.error("schema.unknownMember", message);
			} else if let Some(value) = self.json(value) {
				self.warn("schema.unknownMember", message + ": moved to `extensions`");
				self.unknown.push((format!("{path}{name}"), value));
			}
		}
	}

	/// Any tree as a JSON value, as `extensions` hold it.
	///
	/// # Inputs
	/// - `node`: the tree to convert.
	///
	/// # Output
	/// Returns the JSON value, or `None` when an object in the tree repeats a member name, which is then reported.
	fn json(&mut self, node: &Node) -> Option<Value> {
		Some(match node {
			Node::Null => Value::Null,
			Node::Bool(b) => Value::Bool(*b),
			Node::Number(n) => Value::Number(n.clone()),
			Node::String(s) => Value::String(s.clone()),
			Node::Plain { resolved, .. } => resolved.clone(),
			Node::Array(items) => Value::Array(items.iter().map(|item| self.json(item)).collect::<Option<_>>()?),
			Node::Object(_) => {
				let members = self.object("an object in `extensions`", node)?;
				let mut map = Map::new();
				for (name, value) in members {
					map.insert(name.clone(), self.json(value)?);
				}
				Value::Object(map)
			}
		})
	}

	/// Reads the `extensions` member, if present, into `target`.
	///
	/// # Inputs
	/// - `members`: the members of the entry or document.
	/// - `target`: the extensions to fill.
	fn extensions(&mut self, members: &[(String, Node)], target: &mut Extensions) {
		let Some(node) = find(members, "extensions") else {
			return;
		};
		let Some(members) = self.object("`extensions`", node) else {
			return;
		};
		for (name, value) in members {
			if let Some(value) = self.json(value) {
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
				Some(map) if !map.contains_key(&path) => {
					map.insert(path, value);
				}
				_ => clashes.push(path),
			}
		}
		for path in clashes {
			self.error("schema.duplicateMember", format!("`extensions.{unknownDocument}` cannot also hold {path:?}"));
		}
	}

	/// A string; no other type is converted.
	///
	/// # Inputs
	/// - `what`: the value that should be a string, for the message.
	/// - `node`: the node to read.
	///
	/// # Output
	/// Returns the text, or `None` after reporting the wrong type. A plain scalar counts with its source text, unless it resolves to null.
	fn string(&mut self, what: &str, node: &Node) -> Option<String> {
		match node {
			Node::String(s) => Some(s.clone()),
			Node::Plain { text, resolved } if !resolved.is_null() => Some(text.clone()),
			_ => {
				self.wrongType(what, "a string", node);
				None
			}
		}
	}

	/// A string. Outside strict version 1 an integer is converted to decimal, with a diagnostic.
	///
	/// # Inputs
	/// - `what`: the value that should be a string, for the message.
	/// - `node`: the node to read.
	///
	/// # Output
	/// Returns the text, or `None` after reporting the wrong type.
	fn scalar(&mut self, what: &str, node: &Node) -> Option<String> {
		match node {
			Node::Number(n) if (n.is_i64() || n.is_u64()) && (!self.versioned || self.options.permissive) => {
				let text = n.to_string();
				self.warn("schema.numberConverted", format!("the integer {text} is read as a string"));
				Some(text)
			}
			_ => self.string(what, node),
		}
	}

	/// Text or a concatenation.
	///
	/// A node that is not an object is read as text. An object must hold a `concat` array, whose items are text or objects with a `macro` name.
	///
	/// # Inputs
	/// - `what`: the value being read, for the message.
	/// - `path`: the path of the value, for the names kept in `unknown`.
	/// - `node`: the node to read.
	///
	/// # Output
	/// Returns the text or the expression, or `None` after reporting the error.
	fn text(&mut self, what: &str, path: &str, node: &Node) -> Option<FieldValue> {
		if !matches!(node, Node::Object(_)) {
			return self.scalar(what, node).map(FieldValue::Text);
		}
		let members = self.object(what, node)?;
		self.others(path, members, &["concat"]);
		let concat = self.required(what, members, "concat")?;
		let mut pieces = Vec::new();
		for (i, item) in self.array("`concat`", concat)?.iter().enumerate() {
			if let Node::Object(_) = item {
				let members = self.object("a macro reference", item)?;
				self.others(&format!("{path}concat[{i}]."), members, &["macro"]);
				let name = self.required("a macro reference", members, "macro")?;
				let mut name = self.string("`macro`", name)?;
				if self.repairsNames() && !isBibtexName(&name) {
					let repaired = repairBibtexName(&name, "macro");
					let code = if name.is_empty() { "model.emptyMacroName" } else { "model.invalidMacroName" };
					self.warn(code, format!("macro {name:?} is renamed {repaired:?}"));
					name = repaired;
				}
				pieces.push(Piece::Macro(name));
			} else {
				pieces.push(Piece::Text(self.scalar("a concatenated piece", item)?));
			}
		}
		let expression = Expression::new(pieces);
		self.model(expression).map(FieldValue::Expression)
	}

	/// The value of the field `name`, read as a name list or as text.
	///
	/// An array is a name list in a name field and an error elsewhere. Text in a name field is read as a name line when it is not empty, which needs leniency.
	///
	/// # Inputs
	/// - `name`: the name of the field.
	/// - `node`: the node holding the value.
	///
	/// # Output
	/// Returns the field value, or `None` after reporting the error.
	fn value(&mut self, name: &str, node: &Node) -> Option<FieldValue> {
		let isName = self.nameFields.contains(name);
		let path = format!("fields.{name}.");
		match node {
			Node::Array(items) if isName => self.names(name, items).map(FieldValue::Names),
			Node::Array(_) => {
				let error = ModelError::UnexpectedNames(name.to_owned());
				self.model(Err(error))
			}
			_ => match self.text("a field value", &path, node)? {
				FieldValue::Text(line) if isName => {
					if !line.is_empty() && !self.leniency("a name field", "a name array", node) {
						return None;
					}
					legacy::readNameLine(self, name, &line).map(FieldValue::Names)
				}
				value => Some(value),
			},
		}
	}

	/// A name array of person objects and, as Zettel.jl writes them, strings.
	///
	/// An object with `others` and neither `family` nor `literal` marks the list as truncated; with either, it is read as a person and `others` is an unknown member. A `literal` object is a literal name. Other objects are personal names. Strings are read as names when leniency allows.
	///
	/// # Inputs
	/// - `field`: the name of the field, for the messages.
	/// - `items`: the items of the array.
	///
	/// # Output
	/// Returns the name list, or `None` when an item is refused.
	fn names(&mut self, field: &str, items: &[Node]) -> Option<NameList> {
		let mut list = legacy::Names::default();
		for (i, item) in items.iter().enumerate() {
			if let Node::Object(_) = item {
				let members = self.object("a person", item)?;
				let path = format!("fields.{field}[{i}].");
				let has = |name| find(members, name).is_some();
				// A person that also carries `others` is kept as a person, and `others` is an unknown member of it.
				if has("others") && !has("family") && !has("literal") {
					self.others(&path, members, &["others"]);
					match find(members, "others") {
						Some(Node::Bool(true)) => list.others(self),
						Some(Node::Plain { resolved, .. }) if resolved == &Value::Bool(true) => {
							list.others(self);
						}
						_ => self.error("schema.invalidType", "`others` must be true"),
					}
				} else if has("literal") {
					self.others(&path, members, &["literal"]);
					let name = self.string("`literal`", find(members, "literal")?)?;
					match Person::literal(name.clone()) {
						Ok(person) => list.push(self, person),
						Err(error) => self.keepLiteral(&mut list, error, &name)?,
					}
				} else {
					self.person(&mut list, &path, members)?;
				}
			} else if self.leniency("a name", "an object", item) {
				let text = self.string("a name", item)?;
				list.readItem(self, field, &text)?;
			}
		}
		Some(list.finish())
	}

	/// Deals with a person object that the model rejects: an error when strict, and otherwise a literal name made of its parts, or nothing if these are all blank.
	///
	/// # Inputs
	/// - `list`: the name list under construction.
	/// - `error`: why the model rejected the person.
	/// - `text`: the literal name to keep, when permissive.
	///
	/// # Output
	/// Returns `None` when strict, after reporting the error. Otherwise returns `Some(())`.
	fn keepLiteral(&mut self, list: &mut legacy::Names, error: ModelError, text: &str) -> Option<()> {
		if !self.options.permissive {
			return self.model(Err(error));
		}
		let code = error.code();
		if text == "others" {
			self.warn(code, format!("{error}: read as a truncated list"));
			list.others(self);
		} else if let Ok(person) = Person::literal(text) {
			self.warn(code, format!("{error}: {text:?} is kept as a literal name"));
			list.push(self, person);
		} else {
			self.warn("name.skipped", format!("{error}: the name is skipped"));
		}
		Some(())
	}

	/// Reads a personal name object, with `family` and optional `prefix`, `suffix` and `given`.
	///
	/// A person the model accepts is pushed onto `list`. One it rejects is kept as a literal name made of its parts, through [`Reader::keepLiteral`].
	///
	/// # Inputs
	/// - `list`: the name list under construction.
	/// - `path`: the path of the person, for the names kept in `unknown`.
	/// - `members`: the members of the person object.
	///
	/// # Output
	/// Returns `None` when a member is missing or has the wrong type, or when the error is refused. Otherwise returns `Some(())`.
	fn person(&mut self, list: &mut legacy::Names, path: &str, members: &[(String, Node)]) -> Option<()> {
		self.others(path, members, &["prefix", "family", "suffix", "given"]);
		let family = self.required("a person", members, "family")?;
		let family = self.string("`family`", family)?;
		let mut optional = |name| match find(members, name) {
			Some(node) => self.string(name, node).map(Some),
			None => Some(None),
		};
		let prefix = optional("prefix")?;
		let suffix = optional("suffix")?;
		let given = optional("given")?;
		match Person::personal(family.clone(), given.clone(), prefix.clone(), suffix.clone()) {
			Ok(person) => list.push(self, person),
			Err(error) => {
				let filled = |part: &String| !part.trim().is_empty();
				let head: Vec<_> = prefix.into_iter().chain([family]).filter(filled).collect();
				let mut text = head.join(" ");
				for part in [suffix, given].into_iter().flatten().filter(filled) {
					text = format!("{text}, {part}");
				}
				self.keepLiteral(list, error, &text)?;
			}
		}
		Some(())
	}

	/// One entry object, of either layout. `extensions` exists only in version 1.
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
		let entry = self.entryObject(position, &what, node);
		self.unknown = outer;
		self.entry = None;
		self.field = None;
		entry
	}

	/// A citation key. Permissive reading replaces what a key cannot hold by `_`.
	///
	/// The key is trimmed and forbidden characters become `_`; an empty result becomes `entry` followed by the position. Each repair is reported as a warning.
	///
	/// # Inputs
	/// - `position`: index of the entry in its array, used for a generated key.
	/// - `text`: the key as written.
	///
	/// # Output
	/// Returns the key, or `None` when it is invalid and not read permissively, after reporting the error.
	fn key(&mut self, position: usize, text: String) -> Option<CitationKey> {
		let error = match CitationKey::new(text.clone()) {
			Ok(key) => return Some(key),
			Err(error) => error,
		};
		if !self.options.permissive {
			return self.model(Err(error));
		}
		let forbidden = |c: char| c.is_whitespace() || matches!(c, ',' | '{' | '}' | '\u{feff}');
		let mut repaired = text.trim().replace(forbidden, "_");
		if repaired.is_empty() {
			repaired = format!("entry{position}");
		}
		self.entry = Some(repaired.clone());
		self.warn(error.code(), format!("the key {text:?} is replaced by {repaired:?}"));
		let key = CitationKey::new(repaired);
		self.model(key)
	}

	/// Whether names that BibTeX cannot write are repaired: permissive legacy reading.
	///
	/// # Output
	/// Returns `true` when the reading is permissive and the document is not version 1.
	fn repairsNames(&self) -> bool {
		self.options.permissive && !self.versioned
	}

	/// Reads an entry type, repairing it when the reading is permissive legacy reading.
	///
	/// A repaired type is the result of `repairBibtexName` with `misc` as the fallback, with a trailing `_` added when it is reserved. The repair is reported as a warning.
	///
	/// # Inputs
	/// - `name`: the entry type as written.
	///
	/// # Output
	/// Returns the entry type, or `None` when it is invalid, after reporting the error.
	fn entryType(&mut self, mut name: String) -> Option<EntryType> {
		let mut result = EntryType::new(name.clone());
		if self.repairsNames()
			&& let Err(error) = &result
		{
			let mut repaired = repairBibtexName(&name, "misc");
			if isReservedType(&repaired) {
				repaired.push('_');
			}
			std::mem::swap(&mut name, &mut repaired);
			let message = format!("entry type {repaired:?} is replaced by {name:?}");
			self.warn(error.code(), message);
			result = EntryType::new(name);
		}
		self.model(result)
	}

	/// The name under which a field is kept. A repaired name is made unlike those of the other `members`.
	///
	/// If the repaired name is taken, a numeric suffix `_2`, `_3`, and so on is added until the name is free in `entry` and among `members`. The repair is reported as a warning.
	///
	/// # Inputs
	/// - `name`: the field name as written.
	/// - `entry`: the entry read so far, which must not gain a clashing name.
	/// - `members`: the members of the `fields` object.
	///
	/// # Output
	/// Returns the name under which the field is kept.
	fn fieldName(&mut self, name: &str, entry: &Entry, members: &[(String, Node)]) -> String {
		if !self.repairsNames() || isBibtexName(name) {
			return name.to_owned();
		}
		let base = repairBibtexName(name, "field");
		let taken = |candidate: &str| entry.get(candidate).is_some() || members.iter().any(|(other, _)| other.eq_ignore_ascii_case(candidate));
		let mut repaired = base.clone();
		let mut n = 1;
		while taken(&repaired) {
			n += 1;
			repaired = format!("{base}_{n}");
		}
		let code = if name.is_empty() { "model.emptyFieldName" } else { "model.invalidFieldName" };
		self.warn(code, format!("field {name:?} is renamed {repaired:?}"));
		repaired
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
	fn entryObject(&mut self, position: usize, what: &str, node: &Node) -> Option<Entry> {
		let members = self.object(what, node)?;
		let key = self.required(what, members, "key")?;
		let key = self.string("`key`", key)?;
		self.entry = Some(key.clone());
		let key = self.key(position, key);
		let entryType = self.required(what, members, "type")?;
		let entryType = self.string("`type`", entryType)?;
		let entryType = self.entryType(entryType);
		let mut entry = Entry::new(key?, entryType?);

		let fields = self.required(what, members, "fields")?;
		let membersOfFields = self.object("`fields`", fields)?;
		for (name, value) in membersOfFields {
			self.field = Some(name.clone());
			let name = self.fieldName(name, &entry, membersOfFields);
			// An exact repetition is already reported as a repeated member.
			if entry.fields().iter().any(|(n, _)| n == name) {
				continue;
			}
			if let Some(value) = self.value(&name, value) {
				let added = entry.addWith(name, value, &self.nameFields);
				self.model(added);
			}
		}
		self.field = None;

		let known: &[&str] = if self.versioned {
			self.extensions(members, entry.extensionsMut());
			&["key", "type", "fields", "extensions"]
		} else {
			&["key", "type", "fields"]
		};
		self.others("", members, known);
		self.keepUnknown(entry.extensionsMut());
		Some(entry)
	}

	/// Reads a version 1 document from its root members, after checking `schemaVersion`.
	///
	/// Reads `nameFields`, `strings`, `preambles`, `comments` and `entries` into `bibliography`, then `extensions` and the unknown members. A version other than 1 is reported and nothing else is read.
	///
	/// # Inputs
	/// - `version`: the value of `schemaVersion`.
	/// - `members`: the members of the root object.
	/// - `bibliography`: the bibliography to fill.
	fn document(&mut self, version: &Node, members: &[(String, Node)], bibliography: &mut Bibliography) {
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
				return self.error("schema.unsupportedVersion", format!("schema version {n} is newer than {currentSchemaVersion}"));
			}
			_ => {
				return self.error("schema.invalidVersion", "`schemaVersion` must be a positive integer");
			}
		}
		self.unique("the document", members);
		self.versioned = true;
		self.nameFields = NameFields::default();

		let optional = |reader: &mut Self, name: &str| match find(members, name) {
			Some(node) => reader.array(name, node).unwrap_or_default().to_vec(),
			None => Vec::new(),
		};
		for node in &optional(self, "nameFields") {
			if let Some(name) = self.string("a name field", node) {
				if isBibtexName(&name) {
					self.nameFields.insert(&name);
				} else {
					let error = ModelError::InvalidFieldName(name);
					self.model::<()>(Err(error));
				}
			}
		}
		for (i, node) in optional(self, "strings").iter().enumerate() {
			let what = "a string definition";
			let path = format!("strings[{i}].");
			let Some(members) = self.object(what, node) else {
				continue;
			};
			self.others(&path, members, &["name", "value"]);
			let name = self.required(what, members, "name").and_then(|n| self.string("`name`", n));
			let value = self.required(what, members, "value").and_then(|v| self.text("`value`", &format!("{path}value."), v));
			if let (Some(name), Some(value)) = (name, value)
				&& let Some(definition) = self.model(StringDefinition::new(name, value))
			{
				let pushed = bibliography.pushString(definition);
				self.model(pushed);
			}
		}
		for (i, node) in optional(self, "preambles").iter().enumerate() {
			if let Some(value) = self.text("a preamble", &format!("preambles[{i}]."), node) {
				let pushed = bibliography.pushPreamble(value);
				self.model(pushed);
			}
		}
		for node in &optional(self, "comments") {
			if let Some(comment) = self.string("a comment", node) {
				bibliography.commentsMut().push(comment);
			}
		}
		if let Some(entries) = self.required("the document", members, "entries") {
			for (i, node) in self.array("`entries`", entries).unwrap_or_default().iter().enumerate() {
				if let Some(entry) = self.readEntry(i, node) {
					bibliography.push(entry);
				}
			}
		}
		self.extensions(members, bibliography.extensionsMut());
		self.others("", members, &["schemaVersion", "nameFields", "strings", "preambles", "comments", "entries", "extensions"]);
		self.keepUnknown(bibliography.extensionsMut());
	}
}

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
	/// An allowed loss is a warning. A loss that is not allowed is an error, and it blocks the conversion.
	///
	/// # Inputs
	/// - `code`: the stable code of the loss.
	/// - `message`: the text shown to the user.
	/// - `entry`: key of the entry that loses data, if the loss is in an entry.
	pub(super) fn lose(&mut self, code: &'static str, message: String, entry: Option<&str>) {
		let allowed = self.policy.allows(code);
		self.blocked |= !allowed;
		let severity = if allowed { Severity::Warning } else { Severity::Error };
		let diagnostic = Diagnostic::new(code, severity, message);
		self.diagnostics.push(match entry {
			Some(key) => diagnostic.inEntry(key),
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
		self.diagnostics.push(diagnostic.inEntry(entry));
	}

	/// Records a diagnostic that does not stop the conversion.
	///
	/// # Inputs
	/// - `diagnostic`: the diagnostic to keep.
	pub(super) fn note(&mut self, diagnostic: Diagnostic) {
		self.diagnostics.push(diagnostic);
	}

	/// The text of a field value, with its macros expanded within the bibliography.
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
		line.map_err(|e| Diagnostic::from(e).into())
	}

	/// A text value of version 1: a string or a concatenation.
	///
	/// An unexpanded expression is written as a `concat` object. Any other text is written as a resolved string.
	///
	/// # Inputs
	/// - `value`: the text value to write.
	///
	/// # Output
	/// Returns the string or `concat` node.
	///
	/// # Errors
	/// Returns [`Failure`] if the value cannot be resolved.
	fn text(&self, value: &FieldValue) -> Result<Node, Failure> {
		match value {
			FieldValue::Expression(expression) if !self.expand => {
				let pieces = expression.pieces().iter().map(|piece| match piece {
					Piece::Text(s) => Node::string(s),
					Piece::Macro(name) => Node::object([("macro", Node::string(name))]),
				});
				Ok(Node::object([("concat", Node::Array(pieces.collect()))]))
			}
			_ => self.resolve(value).map(Node::String),
		}
	}

	/// The value of a field, which is a name field or not as the document declares.
	///
	/// A name list is written as an array of people. Text in a name field is refused, and an expanded macro in a name field is resolved and split into names, with its diagnostics kept.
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
	fn value(&mut self, name: &str, value: &FieldValue, nameFields: &NameFields, key: &str) -> Result<Node, Failure> {
		let isName = nameFields.contains(name);
		match value {
			FieldValue::Names(list) => Ok(people(list)),
			FieldValue::Text(_) if isName => {
				let message = format!("{name}: version 1 cannot hold text in a name field");
				self.refuse("convert.textInNameField", message, key);
				self.text(value)
			}
			// Expanded, the macros of a name field leave names to be split.
			FieldValue::Expression(_) if isName && self.expand => {
				let line = self.resolve(value)?;
				let options = ParseOptions { permissive: true, ..ParseOptions::default() };
				let mut reader = Reader::new(&options);
				reader.entry = Some(key.to_owned());
				reader.field = Some(name.to_owned());
				let list = legacy::readNameLine(&mut reader, name, &line);
				self.blocked |= reader.diagnostics.iter().any(|d| d.severity() == Severity::Error);
				self.diagnostics.append(&mut reader.diagnostics);
				Ok(people(&list.unwrap_or_default()))
			}
			_ => self.text(value),
		}
	}

	/// The name fields beyond the standard ones that hold names.
	///
	/// # Output
	/// Returns the lowercased names of the fields that hold a name list and are not standard name fields, in sorted order.
	fn extraNameFields(&self) -> BTreeSet<String> {
		let standard = NameFields::default();
		self.bibliography.entries().iter().flat_map(|e| e.fields().iter()).filter(|(name, v)| matches!(v, FieldValue::Names(_)) && !standard.contains(name)).map(|(name, _)| name.to_ascii_lowercase()).collect()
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
	fn document(&mut self) -> Result<Node, Failure> {
		let bibliography = self.bibliography;
		let mut members = vec![("schemaVersion", Node::Number(currentSchemaVersion.into()))];

		let extra = self.extraNameFields();
		let mut nameFields = NameFields::default();
		for name in &extra {
			nameFields.insert(name);
		}
		if !extra.is_empty() {
			let extra = extra.iter().map(Node::string).collect();
			members.push(("nameFields", Node::Array(extra)));
		}

		let hasMacros = !bibliography.strings().is_empty() || bibliography.preambles().iter().chain(bibliography.entries().iter().flat_map(|e| e.fields().iter().map(|(_, v)| v))).any(|v| matches!(v, FieldValue::Expression(_)));
		if self.expand && hasMacros {
			// Requested explicitly, hence reported and never blocked.
			self.note(Diagnostic::new("convert.lossMacros", Severity::Info, "macros are expanded and `strings` is omitted"));
		}
		if !self.expand && !bibliography.strings().is_empty() {
			let strings = bibliography.strings().iter().map(|definition| Ok(Node::object([("name", Node::string(definition.name())), ("value", self.text(definition.value())?)]))).collect::<Result<_, Failure>>()?;
			members.push(("strings", Node::Array(strings)));
		}
		if !bibliography.preambles().is_empty() {
			let preambles = bibliography.preambles().iter().map(|v| self.text(v)).collect::<Result<_, _>>()?;
			members.push(("preambles", Node::Array(preambles)));
		}
		if !bibliography.comments().is_empty() {
			let comments = bibliography.comments().iter().map(Node::string);
			members.push(("comments", Node::Array(comments.collect())));
		}
		let entries = bibliography
			.entries()
			.iter()
			.map(|entry| {
				let mut members = entryHead(entry);
				let key = entry.key().asStr();
				let fields = entry
					.fields()
					.iter()
					.map(|(name, value)| {
						let node = self.value(name, value, &nameFields, key)?;
						Ok((name.to_owned(), node))
					})
					.collect::<Result<_, Failure>>()?;
				members.push(("fields", Node::Object(fields)));
				if !entry.extensions().is_empty() {
					members.push(("extensions", extensions(entry.extensions())));
				}
				Ok(Node::object(members))
			})
			.collect::<Result<_, Failure>>()?;
		members.push(("entries", Node::Array(entries)));
		if !bibliography.extensions().is_empty() {
			members.push(("extensions", extensions(bibliography.extensions())));
		}
		Ok(Node::object(members))
	}
}

/// The `key` and `type` members, common to both layouts.
///
/// # Inputs
/// - `entry`: the entry to describe.
///
/// # Output
/// Returns the `key` and `type` members, in that order.
pub(super) fn entryHead<'a>(entry: &Entry) -> Vec<(&'a str, Node)> {
	vec![("key", Node::string(entry.key().asStr())), ("type", Node::string(entry.entryType().asStr()))]
}

/// Writes extensions as an object with the same members.
///
/// # Inputs
/// - `extensions`: the extensions to write.
///
/// # Output
/// Returns the object node, in the order of `extensions`.
fn extensions(extensions: &Extensions) -> Node {
	Node::Object(extensions.iter().map(|(name, value)| (name.clone(), Node::from(value))).collect())
}

/// A name array of version 1.
///
/// A truncated list ends with an `others` object.
///
/// # Inputs
/// - `list`: the name list to write.
///
/// # Output
/// Returns an array node with one object per person.
fn people(list: &NameList) -> Node {
	let mut people: Vec<Node> = list.names().iter().map(person).collect();
	if list.isTruncated() {
		people.push(Node::object([("others", Node::Bool(true))]));
	}
	Node::Array(people)
}

/// Writes one person as a version 1 name object.
///
/// A literal name is written as `literal`. A personal name is written with its present parts, from `prefix`, `family`, `suffix` and `given`.
///
/// # Inputs
/// - `person`: the person to write.
///
/// # Output
/// Returns the object node.
fn person(person: &Person) -> Node {
	match person {
		Person::Literal(name) => Node::object([("literal", Node::string(name.asStr()))]),
		Person::Personal(name) => {
			let parts = [("prefix", name.prefix()), ("family", Some(name.family())), ("suffix", name.suffix()), ("given", name.given())];
			Node::object(parts.into_iter().filter_map(|(member, part)| Some((member, Node::string(part?)))))
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;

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
		parse(text.as_bytes(), &ParseOptions::default()).unwrap().value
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
		String::from_utf8(render(bibliography, options).unwrap().value).unwrap()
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
	/// - `text`: the JSON document, which must fail to read.
	///
	/// # Output
	/// Returns the codes of the failure's diagnostics.
	fn failure(text: &str) -> Vec<&'static str> {
		codes(&parse(text.as_bytes(), &ParseOptions::default()).unwrap_err().diagnostics)
	}

	/// Whether `text` is valid against the version 1 JSON Schema.
	///
	/// # Inputs
	/// - `text`: the JSON document.
	///
	/// # Output
	/// Returns `true` when the schema accepts the document.
	fn valid(text: &str) -> bool {
		let schema = serde_json::from_str(schemaText).unwrap();
		let validator = jsonschema::validator_for(&schema).unwrap();
		validator.is_valid(&serde_json::from_str(text).unwrap())
	}

	/// A version 1 document with one entry, of type `misc`, whose fields are `fields`.
	///
	/// # Inputs
	/// - `fields`: the JSON object of the fields.
	///
	/// # Output
	/// Returns the JSON document.
	fn entryWith(fields: &str) -> String {
		format!(r#"{{"schemaVersion": 1, "entries": [{{"key": "a", "type": "misc", "fields": {fields}}}]}}"#)
	}

	#[test]
	fn exampleRoundTripsToACanonicalFixedPoint() {
		let bibliography = read(exampleDocument);
		let out = write(&bibliography, &RenderOptions::default());
		assert!(valid(&out), "{out}");
		assert_eq!(serde_json::from_str::<Value>(&out).unwrap(), serde_json::from_str::<Value>(exampleDocument).unwrap());
		assert_eq!(read(&out), bibliography);
		assert_eq!(write(&read(&out), &RenderOptions::default()), out);
		assert!(out.starts_with("{\n\t\"schemaVersion\": 1,\n\t\"strings\": [\n"));
		assert!(out.ends_with("}\n"));
	}

	#[test]
	fn memberOrderIsKept() {
		let out = write(&read(&entryWith(r#"{"year": "1", "Title": "t", "abc": ""}"#)), &RenderOptions::default());
		let [year, title, abc] = ["\"year\"", "\"Title\"", "\"abc\""].map(|n| out.find(n).unwrap());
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
		assert!(valid(&out), "{out}");
		assert_eq!(read(&out), read(text));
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

	#[test]
	fn integersAreConvertedOnlyOutsideStrictVersion1() {
		let versioned = entryWith(r#"{"year": 2026}"#);
		assert_eq!(failure(&versioned), ["schema.invalidType"]);
		let legacy = r#"[{"key": "a", "type": "misc", "fields": {"year": 2026}}]"#;
		let legacy = parse(legacy.as_bytes(), &ParseOptions::default()).unwrap();
		for parsed in [permissive(&versioned), legacy] {
			assert_eq!(codes(&parsed.diagnostics), ["schema.numberConverted"]);
			assert_eq!(parsed.value.entries()[0].get("year"), Some(&FieldValue::from("2026")));
		}
		for bad in ["2.5", "true", "null"] {
			let text = entryWith(&format!(r#"{{"year": {bad}}}"#));
			assert_eq!(failure(&text), ["schema.invalidType"], "{bad}");
		}
	}

	#[test]
	fn integersBeyond64BitsAreRejected() {
		let big = "123456789012345678901234567890";
		for number in [big, "-9223372036854775809"] {
			let text = format!(r#"{{"schemaVersion": 1, "entries": [], "extensions": {{"x": {number}}}}}"#);
			assert_eq!(failure(&text), ["json.integerOutOfRange"], "{number}");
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
			assert_eq!(failure(&entryWith(fields)), [code], "{fields}");
		}
		assert_eq!(failure(r#"{"schemaVersion": 2, "entries": []}"#), ["schema.unsupportedVersion"]);
		assert_eq!(failure(r#"{"entries": []}"#), ["schema.unknownShape"]);
		assert_eq!(failure("[]\n[]"), ["json.syntax"]);
		assert_eq!(codes(&parse(b"[\xff]", &ParseOptions::default()).unwrap_err().diagnostics), ["encoding.notUtf8"]);
	}

	#[test]
	fn duplicateKeysAreKeptAndReported() {
		let text = r#"[{"key": "a", "type": "misc", "fields": {}},
                       {"key": "a", "type": "misc", "fields": {}}]"#;
		let parsed = parse(text.as_bytes(), &ParseOptions::default()).unwrap();
		assert_eq!(parsed.value.entries().len(), 2);
		assert_eq!(codes(&parsed.diagnostics), ["model.duplicateKey"]);
	}

	#[test]
	fn unknownMembersAreErrorsOrKept() {
		let text = r#"{"schemaVersion": 1, "feilds": 1, "entries": [{"key": "a", "type": "misc",
            "fields": {"author": [{"family": "Doe", "nick": "d"}]}, "x": [2]}]}"#;
		assert_eq!(failure(text), ["schema.unknownMember"; 3]);
		let options = ParseOptions { permissive: true, ..ParseOptions::default() };
		let parsed = parse(text.as_bytes(), &options).unwrap();
		let entry = &parsed.value.entries()[0];
		assert_eq!(entry.extensions()[unknownDocument], serde_json::json!({"fields.author[0].nick": "d", "x": [2]}));
		assert_eq!(parsed.value.extensions()[unknownDocument], serde_json::json!({"feilds": 1}));
	}

	#[test]
	fn requestedExpansionIsReported() {
		let options = RenderOptions { macros: MacroMode::Expand, ..RenderOptions::default() };
		let parsed = render(&read(exampleDocument), &options).unwrap();
		assert_eq!(codes(&parsed.diagnostics), ["convert.lossMacros"]);
		let out = String::from_utf8(parsed.value).unwrap();
		assert!(out.contains(r#""journal": "Example Journal B""#), "{out}");
		assert!(!out.contains("strings") && valid(&out), "{out}");
	}

	/// Asserts that the schema and the strict reader give the same verdict.
	fn agree(text: &str, accepted: bool) {
		assert_eq!(valid(text), accepted, "schema: {text}");
		let parsed = parse(text.as_bytes(), &ParseOptions::default());
		assert_eq!(parsed.is_ok(), accepted, "core: {text}: {parsed:?}");
	}

	#[test]
	fn schemaAndCoreAgree() {
		for version in ["1", "1.0"] {
			agree(&format!(r#"{{"schemaVersion": {version}, "entries": []}}"#), true);
		}
		for version in ["1.5", "2", "\"1\""] {
			agree(&format!(r#"{{"schemaVersion": {version}, "entries": []}}"#), false);
		}
		for (key, accepted) in [("a", true), ("a\\u0085b", false), ("a\\ufeffb", false), ("a\\u00a0b", false), ("a\\n", false)] {
			let text = format!(r#"{{"schemaVersion": 1, "entries": [{{"key": "{key}", "type": "misc", "fields": {{}}}}]}}"#);
			agree(&text, accepted);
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
			agree(&entryWith(fields), accepted);
		}
		for (kind, accepted) in [("dataset", true), ("comments", true), ("Comment", false), ("STRING", false), ("preamble", false), ("a b", false), ("a}", false), ("", false)] {
			let text = format!(r#"{{"schemaVersion": 1, "entries": [{{"key": "a", "type": "{kind}", "fields": {{}}}}]}}"#);
			agree(&text, accepted);
		}
		for (members, accepted) in [(r#""strings": [{"name": "a b", "value": ""}]"#, false), (r#""strings": [{"name": "a", "value": 1}]"#, false), (r#""nameFields": ["advisor"]"#, true), (r#""nameFields": ["a b"]"#, false), (r#""nameFields": "advisor""#, false)] {
			let text = format!(r#"{{"schemaVersion": 1, {members}, "entries": []}}"#);
			agree(&text, accepted);
		}
	}

	#[test]
	fn macrosAreDefinedOnce() {
		let text = r#"{"schemaVersion": 1, "entries": [], "strings":
            [{"name": "j", "value": "First"}, {"name": "J", "value": "Second"}]}"#;
		assert_eq!(failure(text), ["model.redefinedMacro"]);
	}

	#[test]
	fn furtherNameFieldsAreListedAndReadBack() {
		let text = r#"{"schemaVersion": 1, "nameFields": ["advisor"], "entries": [
            {"key": "a", "type": "misc", "fields": {"Advisor": [{"family": "Doe"}]}}]}"#;
		assert!(valid(text));
		let bibliography = read(text);
		assert!(matches!(bibliography.entries()[0].get("advisor"), Some(FieldValue::Names(_))));
		let out = write(&bibliography, &RenderOptions::default());
		assert!(out.contains("\"nameFields\": [\n\t\t\"advisor\"\n"), "{out}");
		assert!(valid(&out), "{out}");
		assert_eq!(read(&out), bibliography);

		let standard = write(&read(exampleDocument), &RenderOptions::default());
		assert!(!standard.contains("nameFields"), "{standard}");
	}

	#[test]
	fn nameStringsAreReadOnlyPermissivelyInVersion1() {
		let text = entryWith(r#"{"editor": ["Doe, J.", "others"], "author": "Roe, R."}"#);
		assert_eq!(failure(&text), ["schema.invalidType"; 3]);
		let parsed = permissive(&text);
		assert_eq!(codes(&parsed.diagnostics), ["schema.invalidType"; 3]);
	}

	#[test]
	fn textInANameFieldIsNotWritten() {
		let mut entry = Entry::new(CitationKey::new("a").unwrap(), EntryType::new("misc").unwrap());
		let none: NameFields = std::iter::empty::<&str>().collect();
		entry.addWith("author", "Doe, J.", &none).unwrap();
		let mut bibliography = Bibliography::new();
		bibliography.push(entry);
		let failed = render(&bibliography, &RenderOptions::default()).unwrap_err();
		assert_eq!(codes(&failed.diagnostics), ["convert.textInNameField"]);
	}

	#[test]
	fn expandedMacrosOfANameFieldAreSplit() {
		let text = r#"{"schemaVersion": 1,
            "strings": [{"name": "d", "value": "Doe, J. and others"}],
            "entries": [{"key": "a", "type": "misc",
                "fields": {"author": {"concat": [{"macro": "d"}]}}}]}"#;
		let options = RenderOptions { macros: MacroMode::Expand, ..RenderOptions::default() };
		let out = write(&read(text), &options);
		assert!(valid(&out), "{out}");
		read(&out);
	}

	#[test]
	fn plainScalarsTakeTheirSourceText() {
		let plain = |text: &str, resolved: Value| Node::Plain { text: text.into(), resolved };
		let fields = Node::object([("volume", plain("1.10", serde_json::json!(1.1)))]);
		let entry = Node::object([("key", Node::string("a")), ("type", Node::string("misc")), ("fields", fields)]);
		let document = Node::object([("schemaVersion", plain("1", serde_json::json!(1))), ("entries", Node::Array(vec![entry]))]);
		let parsed = fromNode(&document, &ParseOptions::default()).unwrap();
		assert_eq!(parsed.value.entries()[0].get("volume"), Some(&FieldValue::from("1.10")));
	}
}
