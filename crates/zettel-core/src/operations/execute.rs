//! One function for every operation: the request and response protocol behind the `zettel` program and the C function `zettelExecute`.
//!
//! Use it when the operation is chosen while your program runs, or when requests arrive as JSON.
//! To call one operation from Rust, its own module (see [`operations`](super)) is more direct.
//!
//! Start at [`Request`]: build one with [`Request::new`], or read its JSON form with [`Request::parseJson`].
//! Then call [`execute()`](execute()), which returns a [`Response`].
//!
//! # The request
//!
//! A request reads one bibliography, or several to merge, does one operation, and writes the result in the requested format.
//! It is a JSON object:
//!
//! ```json
//! {
//!     "protocolVersion": 1,
//!     "operation": "sort",
//!     "options": {"by": ["year", "author"], "descending": true},
//!     "inputs": [{"format": "bibtex", "data": "@misc{a, year = 2026}"}],
//!     "parse": {"permissive": false, "nameFields": ["advisor"]},
//!     "output": {"format": "json", "profile": "version1", "macros": "keep",
//!                "allowLoss": [], "texAccents": null}
//! }
//! ```
//!
//! `options`, `parse`, and `output` and each of their members may be left out, except where an operation requires an option.
//! Unknown members are errors.
//! Formats are `bibtex`, `json`, and `yaml`; `profile` is `version1` or `zettelJl2`; `macros` is `keep` or `expand`; `allowLoss` is `"all"` or a list of diagnostic codes.
//! The output format is that of the first input, except `json` for `parse`; `render` requires it.
//!
//! | `operation` | `options` | `output` of the response | `report` |
//! |---|---|---|---|
//! | `parse`, `render` | none | the bibliography | |
//! | `validate` | none | none | `valid` |
//! | `normalise` | `journals`, `months` (`abbreviation`, `number`), `fieldOrder`, `dropEmpty` | the bibliography | |
//! | `sort` | `by`, `descending` | the bibliography | |
//! | `search` | `terms` (`text`, `field`), `entryType`, `exact`, `caseSensitive` | the matches | `matches` |
//! | `get` | `key` or `position` | that entry | `matches` |
//! | `merge` | `policy` (required: `error`, `keepFirst`, `keepLast`, `rename`, `combine`), `prefer` (`first`, `last`) | the merged bibliography | `removed`, `renamed` |
//! | `duplicates` | `threshold` | none | `groups` |
//! | `deduplicate` | `policy` (required: `error`, `keepFirst`, `keepLast`, `combine`), `prefer`, `threshold` | the bibliography | `groups`, `removed`, `renamed` |
//! | `generateKeys` | `scope` (`nonConforming`, `all`), `positions`, `forcedKey`, `reserved` | the bibliography | `renamed` |
//! | `parseAux` | `aux`, `files` (required: `aux`); no input | none | `aux` |
//! | `renderBbl` | `aux`, `files`, `style`; the inputs are the libraries | the `.bbl` text | `used`, `absent` |
//! | `parseBbl` | `bbl` (required); no input | none | `keys` |
//! | `extractCited` | `bbl` (required) | the cited entries, in citation order | `matches`, `absent` |
//!
//! `parseAux`, `renderBbl`, and `parseBbl` write no bibliography and take no `output` member.
//! No file is read: `aux` and `bbl` are file contents, and `files` gives those that `\@input` names.
//!
//! `search` and `get` keep the `@string` definitions, preambles, and comments, so that their output stands alone.
//! Positions count from 0; `merge` counts through all inputs.
//! `removed` is a version 1 JSON document holding every entry that `merge` or `deduplicate` dropped or changed by combining, as it was; only the exact repetitions that `merge` leaves out are not listed there.
//!
//! BibTeX output is canonical.
//! `render` of one BibTeX input to BibTeX reformats the file: `%` lines, other text outside commands, and `@comment` blocks are kept, the blocks stay in their order (except that a `crossref` parent moves after its children), and no loss of free text is reported; see [`SourceDocument::format`](crate::SourceDocument::format).
//! Every other operation that writes BibTeX does not keep free text, and reading reports it.
//!
//! # The response
//!
//! The response is `{"protocolVersion", "output", "report", "diagnostics"}`, where absent parts are left out and a diagnostic is `{"code", "severity", "message", "location", "entry", "field"}`.
//! A request that produces no result gives a [`Failure`], written by [`encodeFailure`] as `{"protocolVersion", "diagnostics"}`.
//! Codes beginning with `request.` mean that the request itself is wrong.

use std::collections::{BTreeMap, BTreeSet};

use serde::de::DeserializeOwned;
use serde::ser::{SerializeSeq, Serializer};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::deduplicate::{DetectOptions, DuplicateGroup, DuplicatePolicy, deduplicate, findDuplicates};
use super::merge::{ConflictPolicy, merge};
use super::normalise::{NormaliseOptions, normalise};
use super::rekey::{KeyOptions, generateKeys};
use super::search::{SearchOptions, search};
use super::shared::{KeyChange, Prefer, buildFailure, buildInfo, getReferences};
use super::sort::{SortOptions, sort};
use super::validate::validate;
use crate::formats::bibtex::reformat;
use crate::latex::{AuxData, Style, parseAux, parseBblKeys, renderBbl};
use crate::model::Expansion;
use crate::{Bibliography, Diagnostic, Entry, Failure, Format, LossPolicy, MacroMode, ParseOptions, Profile, RenderOptions, Severity, parse, render};


// --------------------------------------------------------------------------------------------- //
//                                       names in requests                                       //
// --------------------------------------------------------------------------------------------- //


/// The version of the protocol.
pub const currentProtocolVersion: u32 = 1;


// --------------------------------------------------------------------------------------------- //
//
/// Name of a [`Format`] in a request.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FormatName {
	Bibtex,
	Json,
	Jsonl,
	Yaml,
}


impl From<FormatName> for Format {
	fn from(name: FormatName) -> Self {
		return match name {
			FormatName::Bibtex => Self::Bibtex,
			FormatName::Json => Self::Json,
			FormatName::Jsonl => Self::Jsonl,
			FormatName::Yaml => Self::Yaml,
		};
	}
}


// --------------------------------------------------------------------------------------------- //
//
/// A bibliography to read.
///
/// `format` is the format of `data`, which holds the text itself.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Input {
	pub format: FormatName,
	pub data: String,
}


// --------------------------------------------------------------------------------------------- //
//
/// How inputs are read.
///
/// `permissive` repairs what can be repaired, as in [`ParseOptions`], and `nameFields` lists the name fields besides the standard ones.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct ReadOptions {
	pub permissive: bool,
	pub nameFields: Vec<String>,
}


// --------------------------------------------------------------------------------------------- //
//
/// Name of a [`Profile`] in a request.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ProfileName {
	#[default]
	Version1,
	ZettelJl2,
}


// --------------------------------------------------------------------------------------------- //
//
/// Name of a [`MacroMode`] in a request.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MacroName {
	#[default]
	Keep,
	Expand,
}


// --------------------------------------------------------------------------------------------- //
//
/// The data losses that writing may incur.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum AllowLoss {
	/// The string `all`.
	All(AllName),
	Codes(BTreeSet<String>),
}


/// The string `all`, as a value of [`AllowLoss`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AllName {
	All,
}


impl Default for AllowLoss {
	fn default() -> Self {
		return Self::Codes(BTreeSet::new());
	}
}


// --------------------------------------------------------------------------------------------- //
//
/// How the result is written.
///
/// # Fields
/// - `format`: output format; when absent, that of the first input is used, except `json` for `parse`.
/// - `profile`: shape of JSON and YAML output, as a [`ProfileName`].
/// - `macros`: treatment of `@string` macros on output, as a [`MacroName`].
/// - `allowLoss`: data losses that writing may incur, as an [`AllowLoss`].
/// - `texAccents`: whether non-ASCII letters are written as TeX commands in BibTeX output.
///   When absent, they are, unless a BibTeX input typed letters in UTF-8 (see [`RenderOptions::texAccents`]).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct WriteOptions {
	pub format: Option<FormatName>,
	pub profile: ProfileName,
	pub macros: MacroName,
	pub allowLoss: AllowLoss,
	pub texAccents: Option<bool>,
}


impl WriteOptions {
	/// The [`RenderOptions`] that these options stand for.
	///
	/// # Output
	/// Returns the profile, macro mode, loss policy, and TeX accent setting of `self`, with the names mapped to their [`Profile`], [`MacroMode`], and [`LossPolicy`] values.
	fn buildRenderOptions(&self) -> RenderOptions {
		return RenderOptions {
			profile: match self.profile {
				ProfileName::Version1 => Profile::Version1,
				ProfileName::ZettelJl2 => Profile::ZettelJl2,
			},
			macros: match self.macros {
				MacroName::Keep => MacroMode::Keep,
				MacroName::Expand => MacroMode::Expand,
			},
			allowLoss: match &self.allowLoss {
				AllowLoss::All(_) => LossPolicy::AllowAll,
				AllowLoss::Codes(codes) => LossPolicy::Allow(codes.clone()),
			},
			texAccents: self.texAccents,
		};
	}
}


// --------------------------------------------------------------------------------------------- //
//                                  operations and their options                                 //
// --------------------------------------------------------------------------------------------- //


/// The options of an operation that has none.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NoOptions {}


// --------------------------------------------------------------------------------------------- //
//
/// Which entry `get` returns: exactly one of the two.
///
/// `key` is the citation key of the entry, and `position` is its index, counted from 0.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct GetOptions {
	pub key: Option<String>,
	pub position: Option<usize>,
}


// --------------------------------------------------------------------------------------------- //
//
/// Options of `merge`.
///
/// `policy` is required and says how entries that compete for one place are resolved.
/// `prefer` is optional.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MergeOptions {
	pub policy: ConflictPolicy,
	#[serde(default)]
	pub prefer: Option<Prefer>,
}


// --------------------------------------------------------------------------------------------- //
//
/// Options of `deduplicate`.
///
/// # Fields
/// - `policy`: required; how duplicate entries are resolved.
/// - `prefer`: optional preference between the duplicates.
/// - `threshold`: optional similarity threshold, from 0 to 1; when absent, the default of [`DetectOptions`] is kept.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeduplicateOptions {
	pub policy: DuplicatePolicy,
	#[serde(default)]
	pub prefer: Option<Prefer>,
	#[serde(default)]
	pub threshold: Option<f64>,
}


// --------------------------------------------------------------------------------------------- //
//
/// Options of `parseAux`.
///
/// `aux` is the text of the main `.aux` file, and `files` holds the files that it includes with `\@input`, by the name written there.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AuxOptions {
	pub aux: String,
	#[serde(default)]
	pub files: BTreeMap<String, String>,
}


// --------------------------------------------------------------------------------------------- //
//
/// A bibliography style by name, `auto` for that of the `.aux` file, or one's own.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum StyleChoice {
	Name(String),
	Custom(Style),
}


// --------------------------------------------------------------------------------------------- //
//
/// Options of `renderBbl`: those of `parseAux`, and the style, by default `auto`.
///
/// # Fields
/// - `aux`: text of the main `.aux` file, as in [`AuxOptions`].
/// - `files`: files that the `.aux` file includes with `\@input`, by the name written there.
/// - `style`: the bibliography style, or `None` for `auto`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BblOptions {
	pub aux: String,
	#[serde(default)]
	pub files: BTreeMap<String, String>,
	#[serde(default)]
	pub style: Option<StyleChoice>,
}


// --------------------------------------------------------------------------------------------- //
//
/// Options of `parseBbl` and `extractCited`: the text of a `.bbl` file.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BblKeyOptions {
	pub bbl: String,
}


// --------------------------------------------------------------------------------------------- //
//
/// What a request does.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "operation", content = "options", rename_all = "camelCase")]
pub enum Operation {
	Parse(NoOptions),
	Render(NoOptions),
	Validate(NoOptions),
	Normalise(NormaliseOptions),
	Sort(SortOptions),
	Search(SearchOptions),
	Get(GetOptions),
	Merge(MergeOptions),
	Duplicates(DetectOptions),
	Deduplicate(DeduplicateOptions),
	GenerateKeys(KeyOptions),
	ParseAux(AuxOptions),
	RenderBbl(BblOptions),
	ParseBbl(BblKeyOptions),
	ExtractCited(BblKeyOptions),
}


// --------------------------------------------------------------------------------------------- //
//                                            requests                                           //
// --------------------------------------------------------------------------------------------- //


/// A request to [`execute`].
///
/// # Fields
/// - `protocolVersion`: version of the protocol, which must be [`currentProtocolVersion`].
/// - `operation`: the operation, with its options, flattened into the request.
/// - `inputs`: the bibliographies to read.
/// - `parse`: how the inputs are read.
/// - `output`: how the result is written.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "RawRequest", rename_all = "camelCase")]
pub struct Request {
	pub protocolVersion: u32,
	#[serde(flatten)]
	pub operation: Operation,
	pub inputs: Vec<Input>,
	pub parse: ReadOptions,
	pub output: WriteOptions,
}


/// A request as written, where `options` may be absent.
///
/// # Fields
/// - `protocolVersion`: version of the protocol.
/// - `operation`: name of the operation, which selects how `options` is read.
/// - `options`: options of the operation, or `None` when they are left out.
/// - `inputs`: the bibliographies to read.
/// - `parse`: how the inputs are read; left out means the defaults.
/// - `output`: how the result is written; left out means the defaults.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct RawRequest {
	protocolVersion: u32,
	operation: String,
	#[serde(default)]
	options: Option<Value>,
	inputs: Vec<Input>,
	#[serde(default)]
	parse: ReadOptions,
	#[serde(default)]
	output: WriteOptions,
}


impl TryFrom<RawRequest> for Request {
	type Error = String;

	fn try_from(raw: RawRequest) -> Result<Self, String> {
		let options = raw.options.unwrap_or_else(|| Value::Object(Map::new()));
		let operation = Map::from_iter([("operation".to_owned(), Value::String(raw.operation)), ("options".to_owned(), options)]);
		return Ok(Self { protocolVersion: raw.protocolVersion, operation: _readValue(Value::Object(operation))?, inputs: raw.inputs, parse: raw.parse, output: raw.output });
	}
}


impl Request {
	/// A request of the current version with default options.
	///
	/// # Inputs
	/// - `operation`: the operation to carry out.
	/// - `inputs`: the bibliographies to read.
	///
	/// # Output
	/// Returns a request with [`currentProtocolVersion`], default read and write options, and the given operation and inputs.
	pub fn new(operation: Operation, inputs: Vec<Input>) -> Self {
		return Self { protocolVersion: currentProtocolVersion, operation, inputs, parse: ReadOptions::default(), output: WriteOptions::default() };
	}

	/// Reads a request from its JSON form.
	///
	/// # Inputs
	/// - `json`: the request as UTF-8 JSON bytes.
	///
	/// # Output
	/// Returns the parsed [`Request`].
	///
	/// # Errors
	/// Returns a [`Failure`] with the code `request.invalid` when `json` is not a valid request.
	pub fn parseJson(json: &[u8]) -> Result<Self, Failure> {
		return serde_json::from_slice(json).map_err(|e| buildFailure("request.invalid", e.to_string()));
	}
}


/// Deserialises `value` into a `T`.
///
/// # Inputs
/// - `value`: the JSON value to read.
///
/// # Output
/// Returns the deserialised value.
///
/// # Errors
/// Returns the message of the `serde_json` error when `value` does not have the shape of `T`.
fn _readValue<T: DeserializeOwned>(value: Value) -> Result<T, String> {
	return serde_json::from_value(value).map_err(|e| e.to_string());
}


// --------------------------------------------------------------------------------------------- //
//                                           responses                                           //
// --------------------------------------------------------------------------------------------- //


/// An entry named in a report.
///
/// `position` counts from 0, and `key` is the citation key of the entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct EntryRef {
	pub position: usize,
	pub key: String,
}


// --------------------------------------------------------------------------------------------- //
//
/// What an operation found or did, besides its output.
///
/// # Fields
/// - `valid`: whether `validate` found no error.
/// - `matches`: the entries that `search`, `get`, or `extractCited` selected, with their positions.
/// - `groups`: the groups of duplicate entries that `duplicates` or `deduplicate` found.
/// - `removed`: a version 1 JSON document of the entries that were dropped or combined.
/// - `renamed`: keys that changed, for the user to update citations.
/// - `aux`: what `parseAux` read.
/// - `keys`: the keys of a `.bbl` file.
/// - `used`: the cited keys that `renderBbl` found in the libraries.
/// - `absent`: the keys that `renderBbl` or `extractCited` did not find.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct Report {
	#[serde(skip_serializing_if = "Option::is_none")]
	pub valid: Option<bool>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub matches: Option<Vec<EntryRef>>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub groups: Option<Vec<DuplicateGroup>>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub removed: Option<String>,
	#[serde(skip_serializing_if = "Vec::is_empty")]
	pub renamed: Vec<KeyChange>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub aux: Option<AuxData>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub keys: Option<Vec<String>>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub used: Option<Vec<String>>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub absent: Option<Vec<String>>,
}


// --------------------------------------------------------------------------------------------- //
//
/// The result of [`execute`].
///
/// # Fields
/// - `protocolVersion`: version of the protocol.
/// - `output`: the written bibliography or text, if the operation produces one.
/// - `report`: what the operation found or did, as a [`Report`].
/// - `diagnostics`: every diagnostic raised while reading and carrying out the request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct Response {
	pub protocolVersion: u32,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub output: Option<String>,
	#[serde(skip_serializing_if = "isDefault")]
	pub report: Report,
	#[serde(serialize_with = "serializeDiagnostics")]
	pub diagnostics: Vec<Diagnostic>,
}


impl Response {
	/// The JSON form of the response.
	///
	/// # Output
	/// Returns the response serialised as JSON bytes, or an empty vector if serialisation fails.
	pub fn encodeJson(&self) -> Vec<u8> {
		// Strings, numbers, and maps with string keys cannot fail to serialise.
		return serde_json::to_vec(self).unwrap_or_default();
	}
}


/// Whether `report` has nothing in it, so that it is left out of the JSON.
///
/// # Inputs
/// - `report`: the report to test.
///
/// # Output
/// Returns `true` when `report` equals [`Report::default`].
fn isDefault(report: &Report) -> bool {
	return *report == Report::default();
}


// --------------------------------------------------------------------------------------------- //
//
/// The JSON form of a [`Diagnostic`], with its severity as a word.
///
/// # Fields
/// - `code`: code of the diagnostic.
/// - `severity`: `info`, `warning`, or `error`.
/// - `message`: text of the diagnostic.
/// - `location`: place in the input, left out when there is none.
/// - `entry`: key of the entry concerned, left out when there is none.
/// - `field`: name of the field concerned, left out when there is none.
#[derive(Serialize)]
struct DiagnosticView<'a> {
	code: &'a str,
	severity: &'a str,
	message: &'a str,
	#[serde(skip_serializing_if = "Option::is_none")]
	location: Option<LocationView>,
	#[serde(skip_serializing_if = "Option::is_none")]
	entry: Option<&'a str>,
	#[serde(skip_serializing_if = "Option::is_none")]
	field: Option<&'a str>,
}


/// The JSON form of a [`Location`](crate::Location), with its byte offset, line, and column.
#[derive(Serialize)]
struct LocationView {
	offset: usize,
	line: usize,
	column: usize,
}


// --------------------------------------------------------------------------------------------- //
//
/// Serialises `diagnostics` as a JSON array, each one as a [`DiagnosticView`].
///
/// # Inputs
/// - `diagnostics`: the diagnostics to serialise.
/// - `serializer`: the serde serializer to write to.
///
/// # Output
/// Returns the serializer's result after the whole array has been written.
///
/// # Errors
/// Returns the serializer's error when a sequence element or the end of the sequence cannot be written.
fn serializeDiagnostics<S: Serializer>(diagnostics: &[Diagnostic], serializer: S) -> Result<S::Ok, S::Error> {
	let mut sequence = serializer.serialize_seq(Some(diagnostics.len()))?;
	for d in diagnostics {
		sequence.serialize_element(&DiagnosticView {
			code: d.getCode(),
			severity: match d.getSeverity() {
				Severity::Info => "info",
				Severity::Warning => "warning",
				Severity::Error => "error",
			},
			message: d.getMessage(),
			location: d.getLocation().map(|l| LocationView { offset: l.getOffset(), line: l.getLine(), column: l.getColumn() }),
			entry: d.getEntry(),
			field: d.getField(),
		})?;
	}
	return sequence.end();
}


// --------------------------------------------------------------------------------------------- //
//
/// The JSON form of a failed request.
///
/// # Inputs
/// - `failure`: the failure whose diagnostics are written.
///
/// # Output
/// Returns the JSON bytes of `{"protocolVersion", "diagnostics"}`, or an empty vector if serialisation fails.
pub fn encodeFailure(failure: &Failure) -> Vec<u8> {
	/// The JSON layout of a failure: the protocol version and the diagnostics.
	#[derive(Serialize)]
	#[serde(rename_all = "camelCase")]
	struct View<'a> {
		protocolVersion: u32,
		#[serde(serialize_with = "serializeDiagnostics")]
		diagnostics: &'a [Diagnostic],
	}
	return serde_json::to_vec(&View { protocolVersion: currentProtocolVersion, diagnostics: &failure.diagnostics }).unwrap_or_default();
}


// --------------------------------------------------------------------------------------------- //
//                                           execution                                           //
// --------------------------------------------------------------------------------------------- //


/// Carries out one request.
/// It reads and writes no file.
///
/// The request is checked first, then its inputs are read and the operation is carried out.
/// A `render` of one BibTeX input to BibTeX reformats the input instead, as described in the module documentation.
///
/// # Inputs
/// - `request`: the request to carry out.
///
/// # Output
/// Returns the [`Response`], with the output, report, and diagnostics of the operation.
///
/// # Errors
/// Returns a [`Failure`] when the request is malformed, an input cannot be parsed, or the operation or the writing fails.
/// The failure carries the diagnostics reported before it.
pub fn execute(request: &Request) -> Result<Response, Failure> {
	_checkRequest(request)?;
	if let (Operation::Render(_), [input], Some(FormatName::Bibtex)) = (&request.operation, &request.inputs[..], request.output.format)
		&& input.format == FormatName::Bibtex
	{
		let written = reformat(input.data.as_bytes(), &buildParseOptions(request), &request.output.buildRenderOptions())?;
		return Ok(Response { protocolVersion: currentProtocolVersion, output: Some(String::from_utf8_lossy(&written.value).into_owned()), report: Report::default(), diagnostics: written.diagnostics });
	}

	let mut diagnostics = Vec::new();
	let inputs = _readInputs(request, &mut diagnostics)?;

	let format = request.output.format.unwrap_or(match request.operation {
		Operation::Parse(_) => FormatName::Json,
		// Operations without an input write no bibliography.
		_ => request.inputs.first().map_or(FormatName::Bibtex, |i| i.format),
	});
	let mut report = Report::default();
	// A failure carries what was reported before it.
	let with = |mut earlier: Vec<Diagnostic>, failed: Failure| {
		earlier.extend(failed.diagnostics);
		return Failure { diagnostics: earlier };
	};
	if matches!(request.operation, Operation::ParseAux(_) | Operation::RenderBbl(_) | Operation::ParseBbl(_)) {
		let done = _operateLatex(&request.operation, &inputs, &mut report, &mut diagnostics);
		return match done {
			Ok(output) => Ok(Response { protocolVersion: currentProtocolVersion, output, report, diagnostics }),
			Err(failed) => Err(with(diagnostics, failed)),
		};
	}
	let result = match _operate(&request.operation, inputs, &mut report, &mut diagnostics) {
		Ok(result) => result,
		Err(failed) => return Err(with(diagnostics, failed)),
	};

	let output = match result {
		Some(bibliography) => {
			let written = render(&bibliography, format.into(), &request.output.buildRenderOptions());
			match written {
				Ok(written) => {
					diagnostics.extend(written.diagnostics.into_iter().filter(|d| ! isCollision(d)));
					diagnostics.extend(bibliography.findCollisions());
					Some(String::from_utf8_lossy(&written.value).into_owned())
				}
				Err(failed) => return Err(with(diagnostics, failed)),
			}
		}
		None => None,
	};
	return Ok(Response { protocolVersion: currentProtocolVersion, output, report, diagnostics });
}


/// Checks that `request` is well formed before it is carried out.
///
/// The checks are, in order: the protocol version, the number of inputs for the operation, that `output` is left out for operations that write no bibliography, that `render` has an output format, and that a threshold lies from 0 to 1.
///
/// # Inputs
/// - `request`: the request to check.
///
/// # Output
/// Returns `()` when every check passes.
///
/// # Errors
/// Returns a [`Failure`] with the code `request.unsupportedVersion`, `request.inputCount`, or `request.invalid`, according to the first check that fails.
fn _checkRequest(request: &Request) -> Result<(), Failure> {
	if request.protocolVersion != currentProtocolVersion {
		return Err(buildFailure("request.unsupportedVersion", format!("the protocol version is {currentProtocolVersion}")));
	}
	let count = request.inputs.len();
	let (fits, expected) = match request.operation {
		Operation::Merge(_) | Operation::RenderBbl(_) => (count > 0, "at least one input"),
		Operation::ParseAux(_) | Operation::ParseBbl(_) => (count == 0, "no input"),
		_ => (count == 1, "one input"),
	};
	if ! fits {
		return Err(buildFailure("request.inputCount", format!("the operation takes {expected}, not {count}")));
	}
	let writesNoBibliography = matches!(request.operation, Operation::ParseAux(_) | Operation::RenderBbl(_) | Operation::ParseBbl(_));
	if writesNoBibliography && request.output != WriteOptions::default() {
		return Err(buildFailure("request.invalid", "the operation writes no bibliography: leave `output` out"));
	}
	if matches!(request.operation, Operation::Render(_)) && request.output.format.is_none() {
		return Err(buildFailure("request.invalid", "`render` needs `output.format`"));
	}
	let threshold = match &request.operation {
		Operation::Duplicates(o) => Some(o.threshold),
		Operation::Deduplicate(o) => o.threshold,
		_ => None,
	};
	if threshold.is_some_and(|t| ! (0.0 ..= 1.0).contains(&t)) {
		return Err(buildFailure("request.invalid", "`threshold` is from 0 to 1"));
	}
	return Ok(());
}


/// Carries out an operation on the bibliographies that it reads.
///
/// Operations that write no bibliography, and those handled by [`_operateLatex`], return `None`.
/// The report and the diagnostics are updated in place.
///
/// # Inputs
/// - `operation`: the operation to carry out.
/// - `inputs`: the bibliographies read from the request.
///   The last one is the working bibliography, except for `merge`, which uses all of them.
/// - `report`: receives what the operation found or did.
/// - `diagnostics`: receives the diagnostics raised by the operation.
///
/// # Output
/// Returns the bibliography to write, or `None` when the operation writes none.
///
/// # Errors
/// Returns the [`Failure`] of the operation when it cannot be carried out.
/// The caller keeps the diagnostics reported before it.
fn _operate(operation: &Operation, mut inputs: Vec<Bibliography>, report: &mut Report, diagnostics: &mut Vec<Diagnostic>) -> Result<Option<Bibliography>, Failure> {
	if let Operation::Merge(options) = operation {
		let merged = merge(&inputs, options.policy, options.prefer)?;
		diagnostics.extend(merged.diagnostics);
		report.removed = _writeDocument(&merged.bibliography, merged.removed)?;
		report.renamed = merged.renamed;
		return Ok(Some(merged.bibliography));
	}
	// `_checkRequest` has made sure that there is one input.
	let mut bibliography = inputs.pop().unwrap_or_default();
	match operation {
		Operation::Parse(_) | Operation::Render(_) | Operation::Merge(_) => {}
		// `_operateLatex` carries these out.
		Operation::ParseAux(_) | Operation::RenderBbl(_) | Operation::ParseBbl(_) => {
			return Ok(None);
		}
		Operation::ExtractCited(options) => {
			let mut positions = Vec::new();
			let mut absent = Vec::new();
			for key in parseBblKeys(&options.bbl)? {
				match bibliography.getPositions(&key)[..] {
					[] => absent.push(key),
					// As in `renderBbl`, the last of repeated keys is used.
					[.., i] => positions.push(i),
				}
			}
			let (out, found) = _selectSubset(&bibliography, &positions, diagnostics);
			report.matches = Some(found);
			report.absent = Some(absent);
			return Ok(Some(out));
		}
		Operation::Validate(_) => {
			// `validate` reports these itself, with entry and field.
			diagnostics.retain(|d| d.getCode() != "bibtex.undefinedMacro");
			let mut found = validate(&bibliography);
			if diagnostics.iter().any(Diagnostic::isSkippedInput) {
				found.push(Diagnostic::new("validate.skippedInput", Severity::Error, "part of the input was not read (see the warnings): the file is not valid"));
			}
			report.valid = Some(found.iter().all(|d| d.getSeverity() != Severity::Error));
			diagnostics.extend(found);
			return Ok(None);
		}
		Operation::Normalise(options) => {
			diagnostics.extend(normalise(&mut bibliography, options)?);
		}
		Operation::Sort(options) => diagnostics.extend(sort(&mut bibliography, options)),
		Operation::Search(options) => {
			let positions = search(&bibliography, options);
			let (out, found) = _selectSubset(&bibliography, &positions, diagnostics);
			report.matches = Some(found);
			return Ok(Some(out));
		}
		Operation::Get(options) => {
			let position = _locateEntry(&bibliography, options)?;
			let (out, found) = _selectSubset(&bibliography, &[position], diagnostics);
			report.matches = Some(found);
			return Ok(Some(out));
		}
		Operation::Duplicates(options) => {
			report.groups = Some(findDuplicates(&bibliography, options));
			return Ok(None);
		}
		Operation::Deduplicate(options) => {
			let mut detect = DetectOptions::default();
			if let Some(threshold) = options.threshold {
				detect.threshold = threshold;
			}
			let done = deduplicate(&bibliography, &detect, options.policy, options.prefer)?;
			diagnostics.extend(done.diagnostics);
			report.groups = Some(done.groups);
			report.removed = _writeDocument(&bibliography, done.removed)?;
			report.renamed = done.replaced;
			bibliography = done.bibliography;
		}
		Operation::GenerateKeys(options) => {
			let (changes, found) = generateKeys(&mut bibliography, options)?;
			diagnostics.extend(found);
			report.renamed = changes;
		}
	}
	return Ok(Some(bibliography));
}


/// `bibliography` with only the entries at `positions`.
///
/// Where an entry's `crossref` parent is left out of the result, an `search.parentOmitted` info diagnostic is pushed onto `diagnostics`.
///
/// # Inputs
/// - `bibliography`: the bibliography to select from.
/// - `positions`: the positions of the entries to keep, in the order wanted in the result.
/// - `diagnostics`: receives the info diagnostics about omitted parents.
///
/// # Output
/// Returns the bibliography with those entries, together with an [`EntryRef`] for each kept entry.
fn _selectSubset(bibliography: &Bibliography, positions: &[usize], diagnostics: &mut Vec<Diagnostic>) -> (Bibliography, Vec<EntryRef>) {
	let entries: Vec<Entry> = positions.iter().map(|&i| bibliography.getEntries()[i].clone()).collect();
	let found: Vec<EntryRef> = positions.iter().zip(&entries).map(|(&position, e)| EntryRef { position, key: e.getKey().to_string() }).collect();
	let keys: BTreeSet<String> = found.iter().map(|r| r.key.to_lowercase()).collect();
	let mut total = Expansion::default();
	for entry in &entries {
		for parent in getReferences(bibliography, entry, "crossref", &mut total) {
			if ! keys.contains(&parent.to_lowercase()) {
				let message = format!("the `crossref` parent {parent:?} is not in the output");
				diagnostics.push(buildInfo("search.parentOmitted", message).attachEntry(entry.getKey().getStr()));
			}
		}
	}
	let mut out = bibliography.clone();
	*out.getEntriesMut() = entries;
	return (out, found);
}


/// The position of the one entry that `options` name.
///
/// # Inputs
/// - `bibliography`: the bibliography to search.
/// - `options`: the key or the position of the entry; exactly one must be given.
///
/// # Output
/// Returns the position of the entry, counted from 0.
///
/// # Errors
/// Returns a [`Failure`] with the code `get.notFound` when no entry has the key or the position is out of range, `get.notUnique` when the key names more than one entry, and `request.invalid` when both or neither of `key` and `position` are given.
fn _locateEntry(bibliography: &Bibliography, options: &GetOptions) -> Result<usize, Failure> {
	return match (&options.key, options.position) {
		(Some(key), None) => match bibliography.getPositions(key)[..] {
			[i] => Ok(i),
			[] => Err(buildFailure("get.notFound", format!("no entry has the key {key:?}"))),
			_ => Err(buildFailure("get.notUnique", bibliography.get(key).err().map_or_else(String::new, |e| e.to_string()))),
		},
		(None, Some(i)) if i < bibliography.getEntries().len() => Ok(i),
		(None, Some(i)) => Err(buildFailure("get.notFound", format!("there is no entry at position {i}"))),
		_ => Err(buildFailure("request.invalid", "give exactly one of `key` and `position`")),
	};
}


/// The version 1 document of `entries`, with the definitions of `context`.
///
/// # Inputs
/// - `context`: the bibliography whose `@string` definitions and preambles are kept in the document.
/// - `entries`: the entries to write.
///
/// # Output
/// Returns `None` when `entries` is empty, and otherwise the JSON text of the version 1 document.
///
/// # Errors
/// Returns the [`Failure`] of [`render`] when the JSON cannot be written.
fn _writeDocument(context: &Bibliography, entries: Vec<Entry>) -> Result<Option<String>, Failure> {
	if entries.is_empty() {
		return Ok(None);
	}
	let mut removed = context.clone();
	*removed.getEntriesMut() = entries;
	let written = render(&removed, Format::Json, &RenderOptions::default())?;
	return Ok(Some(String::from_utf8_lossy(&written.value).into_owned()));
}


/// The operations whose result is not a bibliography.
///
/// These are `parseAux`, `parseBbl`, and `renderBbl`.
/// The report and the diagnostics are updated in place.
///
/// # Inputs
/// - `operation`: the operation to carry out.
///   Other operations are left alone.
/// - `inputs`: the bibliographies read from the request, used by `renderBbl`.
/// - `report`: receives what the operation found or did.
/// - `diagnostics`: receives the diagnostics raised by the operation.
///
/// # Output
/// Returns the text that `renderBbl` produces, or `None` for the other operations and for `parseAux` and `parseBbl`.
///
/// # Errors
/// Returns the [`Failure`] of the operation when it cannot be carried out, including `bbl.unknownStyle` when the requested style is not known.
fn _operateLatex(operation: &Operation, inputs: &[Bibliography], report: &mut Report, diagnostics: &mut Vec<Diagnostic>) -> Result<Option<String>, Failure> {
	match operation {
		Operation::ParseAux(options) => {
			let parsed = parseAux(&options.aux, _buildResolver(&options.files))?;
			diagnostics.extend(parsed.diagnostics);
			report.aux = Some(parsed.value);
		}
		Operation::ParseBbl(options) => report.keys = Some(parseBblKeys(&options.bbl)?),
		Operation::RenderBbl(options) => {
			let parsed = parseAux(&options.aux, _buildResolver(&options.files))?;
			diagnostics.extend(parsed.diagnostics.into_iter().filter(|d| d.getCode() != "aux.biblatex"));
			let aux = parsed.value;
			let style = match &options.style {
				Some(StyleChoice::Custom(style)) => *style,
				choice => {
					let mut name = match choice {
						Some(StyleChoice::Name(name)) => name.trim(),
						_ => "auto",
					};
					if name.eq_ignore_ascii_case("auto") {
						name = aux.bibstyle.as_deref().filter(|s| ! s.is_empty()).unwrap_or("plain");
					}
					Style::findByName(name).ok_or_else(|| {
						let message = format!("unknown style {name:?}; the styles are {}", Style::nameList.join(", "));
						return buildFailure("bbl.unknownStyle", message);
					})?
				}
			};
			let libraries: Vec<&Bibliography> = inputs.iter().collect();
			let done = renderBbl(&aux, &libraries, style)?;
			diagnostics.extend(done.diagnostics);
			report.used = Some(done.value.used);
			report.absent = Some(done.value.absent);
			return Ok(Some(done.value.text));
		}
		_ => {}
	}
	return Ok(None);
}


/// Looks up the files that `\@input` names, by the name written there.
///
/// # Inputs
/// - `files`: the files of the request, by name.
///
/// # Output
/// Returns a function that gives a copy of the contents of a named file, or `None` when the name is not in `files`.
fn _buildResolver(files: &BTreeMap<String, String>) -> impl FnMut(&str) -> Option<String> {
	return |name| files.get(name).cloned();
}


/// Reads every input of `request`, in order.
///
/// Collision diagnostics are left out here, since the result reports them.
/// When there are several inputs, each diagnostic message is prefixed with the number of its input.
///
/// # Inputs
/// - `request`: the request whose inputs are read.
/// - `diagnostics`: receives the diagnostics of the inputs read, and those of a failed input.
///
/// # Output
/// Returns the bibliographies, one for each input, in the order of the inputs.
///
/// # Errors
/// Returns a [`Failure`] at the first input that cannot be parsed.
/// Its diagnostics are those collected so far, including those of that input.
fn _readInputs(request: &Request, diagnostics: &mut Vec<Diagnostic>) -> Result<Vec<Bibliography>, Failure> {
	let options = buildParseOptions(request);
	let several = request.inputs.len() > 1;
	let number = |list: Vec<Diagnostic>, i: usize| -> Vec<Diagnostic> {
		let list = list.into_iter().filter(|d| ! isCollision(d));
		return if several { list.map(|d| _prefixInput(&d, i + 1)).collect() } else { list.collect() };
	};
	let mut bibliographies = Vec::new();
	for (i, input) in request.inputs.iter().enumerate() {
		match parse(input.data.as_bytes(), input.format.into(), &options) {
			Ok(parsed) => {
				diagnostics.extend(number(parsed.diagnostics, i));
				bibliographies.push(parsed.value);
			}
			Err(failed) => {
				diagnostics.extend(number(failed.diagnostics, i));
				return Err(Failure { diagnostics: std::mem::take(diagnostics) });
			}
		}
	}
	return Ok(bibliographies);
}


/// `d` with the number of its input in the message.
///
/// # Inputs
/// - `d`: the diagnostic to copy.
/// - `number`: the one-based number of the input that `d` concerns.
///
/// # Output
/// Returns a copy of `d` whose message starts with `input {number}: `, keeping its code, severity, location, entry, and field.
fn _prefixInput(d: &Diagnostic, number: usize) -> Diagnostic {
	let message = format!("input {number}: {}", d.getMessage());
	let mut out = Diagnostic::new(d.getCode(), d.getSeverity(), message);
	if let Some(location) = d.getLocation() {
		out = out.attachLocation(location);
	}
	if let Some(entry) = d.getEntry() {
		out = out.attachEntry(entry);
	}
	if let Some(field) = d.getField() {
		out = out.attachField(field);
	}
	return out;
}


// --------------------------------------------------------------------------------------------- //
//
/// Key collisions are reported once, for the result, and not by every stage.
///
/// # Inputs
/// - `d`: the diagnostic to test.
///
/// # Output
/// Returns `true` when the code of `d` is `model.duplicateKey` or `model.keyCaseCollision`.
fn isCollision(d: &Diagnostic) -> bool {
	return matches!(d.getCode(), "model.duplicateKey" | "model.keyCaseCollision");
}


// --------------------------------------------------------------------------------------------- //
//
/// The [`ParseOptions`] of the request's `parse` member.
///
/// # Inputs
/// - `request`: the request whose read options are used.
///
/// # Output
/// Returns the permissive flag and the name fields of `request.parse`.
fn buildParseOptions(request: &Request) -> ParseOptions {
	let mut options = ParseOptions { permissive: request.parse.permissive, ..ParseOptions::default() };
	for name in &request.parse.nameFields {
		options.nameFields.insert(name);
	}
	return options;
}


// --------------------------------------------------------------------------------------------- //
//                                             tests                                             //
// --------------------------------------------------------------------------------------------- //


#[cfg(test)]
#[path = "../../tests/unit/operations/execute.rs"]
mod tests;


// --------------------------------------------------------------------------------------------- //
