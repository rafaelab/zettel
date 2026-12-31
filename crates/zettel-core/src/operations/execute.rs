//! The request and response protocol behind `zettelExecute` and the CLI.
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
//!                "allowLoss": [], "texAccents": false}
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
//! The first three write no bibliography and take no `output` member. No file is read: `aux` and `bbl` are file contents, and `files` gives those that `\@input` names.
//!
//! `search` and `get` keep the `@string` definitions, preambles, and comments, so that their output stands alone.
//! Positions count from 0; `merge` counts through all inputs.
//! `removed` is a version 1 JSON document holding every entry that `merge` or `deduplicate` dropped or changed by combining, as it was; only the exact repetitions that `merge` leaves out are not listed there.
//!
//! BibTeX output is canonical.
//! `render` of one BibTeX input to BibTeX reformats the file: `%` lines, other text outside commands, and `@comment` blocks are kept, the blocks stay in their order (except that a `crossref` parent moves after its children), and no loss of free text is reported; see [`SourceDocument::format`](crate::SourceDocument::format).
//! Every other operation that writes BibTeX does not keep free text, and reading reports it.
//!
//! The response is `{"protocolVersion", "output", "report", "diagnostics"}`, where absent parts are left out and a diagnostic is `{"code", "severity", "message", "location", "entry", "field"}`.
//! A request that produces no result gives a [`Failure`], written by [`failureToJson`] as `{"protocolVersion", "diagnostics"}`.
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
use super::shared::{KeyChange, Prefer, failure, info, references};
use super::sort::{SortOptions, sort};
use super::validate::validate;
use crate::formats::bibtex::reformat;
use crate::latex::{AuxData, Style, parseAux, parseBblKeys, renderBbl};
use crate::model::Expansion;
use crate::{Bibliography, Diagnostic, Entry, Failure, Format, LossPolicy, MacroMode, ParseOptions, Profile, RenderOptions, Severity, parse, render};

/// The version of the protocol.
pub const currentProtocolVersion: u32 = 1;

/// Name of a [`Format`] in a request.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FormatName {
	Bibtex,
	Json,
	Yaml,
}

impl From<FormatName> for Format {
	fn from(name: FormatName) -> Self {
		match name {
			FormatName::Bibtex => Self::Bibtex,
			FormatName::Json => Self::Json,
			FormatName::Yaml => Self::Yaml,
		}
	}
}

/// A bibliography to read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Input {
	pub format: FormatName,
	pub data: String,
}

/// How inputs are read.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct ReadOptions {
	pub permissive: bool,
	/// Name fields besides the standard ones.
	pub nameFields: Vec<String>,
}

/// Name of a [`Profile`] in a request.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ProfileName {
	#[default]
	Version1,
	ZettelJl2,
}

/// Name of a [`MacroMode`] in a request.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MacroName {
	#[default]
	Keep,
	Expand,
}

/// The data losses that writing may incur.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum AllowLoss {
	/// The string `all`.
	All(AllName),
	Codes(BTreeSet<String>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AllName {
	All,
}

impl Default for AllowLoss {
	fn default() -> Self {
		Self::Codes(BTreeSet::new())
	}
}

/// How the result is written.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct WriteOptions {
	pub format: Option<FormatName>,
	pub profile: ProfileName,
	pub macros: MacroName,
	pub allowLoss: AllowLoss,
	pub texAccents: bool,
}

impl WriteOptions {
	fn renderOptions(&self) -> RenderOptions {
		RenderOptions {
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
		}
	}
}

/// The options of an operation that has none.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NoOptions {}

/// Which entry `get` returns: exactly one of the two.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct GetOptions {
	pub key: Option<String>,
	pub position: Option<usize>,
}

/// Options of `merge`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MergeOptions {
	pub policy: ConflictPolicy,
	#[serde(default)]
	pub prefer: Option<Prefer>,
}

/// Options of `deduplicate`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeduplicateOptions {
	pub policy: DuplicatePolicy,
	#[serde(default)]
	pub prefer: Option<Prefer>,
	#[serde(default)]
	pub threshold: Option<f64>,
}

/// Options of `parseAux`: the text of the main `.aux` file, and the files that it includes with `\@input`, by the name written there.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AuxOptions {
	pub aux: String,
	#[serde(default)]
	pub files: BTreeMap<String, String>,
}

/// A bibliography style by name, `auto` for that of the `.aux` file, or one's own.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum StyleChoice {
	Name(String),
	Custom(Style),
}

/// Options of `renderBbl`: those of `parseAux`, and the style, by default `auto`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BblOptions {
	pub aux: String,
	#[serde(default)]
	pub files: BTreeMap<String, String>,
	#[serde(default)]
	pub style: Option<StyleChoice>,
}

/// Options of `parseBbl` and `extractCited`: the text of a `.bbl` file.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BblKeyOptions {
	pub bbl: String,
}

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

/// A request to [`execute`].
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

fn fromValue<T: DeserializeOwned>(value: Value) -> Result<T, String> {
	serde_json::from_value(value).map_err(|e| e.to_string())
}

impl TryFrom<RawRequest> for Request {
	type Error = String;

	fn try_from(raw: RawRequest) -> Result<Self, String> {
		let options = raw.options.unwrap_or_else(|| Value::Object(Map::new()));
		let operation = Map::from_iter([("operation".to_owned(), Value::String(raw.operation)), ("options".to_owned(), options)]);
		Ok(Self { protocolVersion: raw.protocolVersion, operation: fromValue(Value::Object(operation))?, inputs: raw.inputs, parse: raw.parse, output: raw.output })
	}
}

impl Request {
	/// A request of the current version with default options.
	pub fn new(operation: Operation, inputs: Vec<Input>) -> Self {
		Self { protocolVersion: currentProtocolVersion, operation, inputs, parse: ReadOptions::default(), output: WriteOptions::default() }
	}

	/// Reads a request from its JSON form.
	pub fn fromJson(json: &[u8]) -> Result<Self, Failure> {
		serde_json::from_slice(json).map_err(|e| failure("request.invalid", e.to_string()))
	}
}

/// An entry named in a report.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct EntryRef {
	pub position: usize,
	pub key: String,
}

/// What an operation found or did, besides its output.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct Report {
	/// Whether `validate` found no error.
	#[serde(skip_serializing_if = "Option::is_none")]
	pub valid: Option<bool>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub matches: Option<Vec<EntryRef>>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub groups: Option<Vec<DuplicateGroup>>,
	/// A version 1 JSON document of the entries that were dropped or combined.
	#[serde(skip_serializing_if = "Option::is_none")]
	pub removed: Option<String>,
	/// Keys that changed, for the user to update citations.
	#[serde(skip_serializing_if = "Vec::is_empty")]
	pub renamed: Vec<KeyChange>,
	/// What `parseAux` read.
	#[serde(skip_serializing_if = "Option::is_none")]
	pub aux: Option<AuxData>,
	/// The keys of a `.bbl` file.
	#[serde(skip_serializing_if = "Option::is_none")]
	pub keys: Option<Vec<String>>,
	/// The cited keys that `renderBbl` found in the libraries.
	#[serde(skip_serializing_if = "Option::is_none")]
	pub used: Option<Vec<String>>,
	/// The keys that `renderBbl` or `extractCited` did not find.
	#[serde(skip_serializing_if = "Option::is_none")]
	pub absent: Option<Vec<String>>,
}

/// The result of [`execute`].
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

fn isDefault(report: &Report) -> bool {
	*report == Report::default()
}

impl Response {
	pub fn toJson(&self) -> Vec<u8> {
		// Strings, numbers, and maps with string keys cannot fail to serialise.
		serde_json::to_vec(self).unwrap_or_default()
	}
}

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

#[derive(Serialize)]
struct LocationView {
	offset: usize,
	line: usize,
	column: usize,
}

fn serializeDiagnostics<S: Serializer>(diagnostics: &[Diagnostic], serializer: S) -> Result<S::Ok, S::Error> {
	let mut sequence = serializer.serialize_seq(Some(diagnostics.len()))?;
	for d in diagnostics {
		sequence.serialize_element(&DiagnosticView {
			code: d.code(),
			severity: match d.severity() {
				Severity::Info => "info",
				Severity::Warning => "warning",
				Severity::Error => "error",
			},
			message: d.message(),
			location: d.location().map(|l| LocationView { offset: l.offset(), line: l.line(), column: l.column() }),
			entry: d.entry(),
			field: d.field(),
		})?;
	}
	sequence.end()
}

/// The JSON form of a failed request.
pub fn failureToJson(failure: &Failure) -> Vec<u8> {
	#[derive(Serialize)]
	#[serde(rename_all = "camelCase")]
	struct View<'a> {
		protocolVersion: u32,
		#[serde(serialize_with = "serializeDiagnostics")]
		diagnostics: &'a [Diagnostic],
	}
	serde_json::to_vec(&View { protocolVersion: currentProtocolVersion, diagnostics: &failure.diagnostics }).unwrap_or_default()
}

/// Key collisions are reported once, for the result, and not by every stage.
fn isCollision(d: &Diagnostic) -> bool {
	matches!(d.code(), "model.duplicateKey" | "model.keyCaseCollision")
}

/// `d` with the number of its input in the message.
fn inInput(d: &Diagnostic, number: usize) -> Diagnostic {
	let message = format!("input {number}: {}", d.message());
	let mut out = Diagnostic::new(d.code(), d.severity(), message);
	if let Some(location) = d.location() {
		out = out.at(location);
	}
	if let Some(entry) = d.entry() {
		out = out.inEntry(entry);
	}
	if let Some(field) = d.field() {
		out = out.inField(field);
	}
	out
}

fn parseOptions(request: &Request) -> ParseOptions {
	let mut options = ParseOptions { permissive: request.parse.permissive, ..ParseOptions::default() };
	for name in &request.parse.nameFields {
		options.nameFields.insert(name);
	}
	options
}

fn read(request: &Request, diagnostics: &mut Vec<Diagnostic>) -> Result<Vec<Bibliography>, Failure> {
	let options = parseOptions(request);
	let several = request.inputs.len() > 1;
	let number = |list: Vec<Diagnostic>, i: usize| -> Vec<Diagnostic> {
		let list = list.into_iter().filter(|d| !isCollision(d));
		if several { list.map(|d| inInput(&d, i + 1)).collect() } else { list.collect() }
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
	Ok(bibliographies)
}

/// `bibliography` with only the entries at `positions`.
fn subset(bibliography: &Bibliography, positions: &[usize], diagnostics: &mut Vec<Diagnostic>) -> (Bibliography, Vec<EntryRef>) {
	let entries: Vec<Entry> = positions.iter().map(|&i| bibliography.entries()[i].clone()).collect();
	let found: Vec<EntryRef> = positions.iter().zip(&entries).map(|(&position, e)| EntryRef { position, key: e.key().to_string() }).collect();
	let keys: BTreeSet<String> = found.iter().map(|r| r.key.to_lowercase()).collect();
	let mut total = Expansion::default();
	for entry in &entries {
		for parent in references(bibliography, entry, "crossref", &mut total) {
			if !keys.contains(&parent.to_lowercase()) {
				let message = format!("the `crossref` parent {parent:?} is not in the output");
				diagnostics.push(info("search.parentOmitted", message).inEntry(entry.key().asStr()));
			}
		}
	}
	let mut out = bibliography.clone();
	*out.entriesMut() = entries;
	(out, found)
}

/// The position of the one entry that `options` name.
fn locate(bibliography: &Bibliography, options: &GetOptions) -> Result<usize, Failure> {
	match (&options.key, options.position) {
		(Some(key), None) => match bibliography.positions(key)[..] {
			[i] => Ok(i),
			[] => Err(failure("get.notFound", format!("no entry has the key {key:?}"))),
			_ => Err(failure("get.notUnique", bibliography.get(key).err().map_or_else(String::new, |e| e.to_string()))),
		},
		(None, Some(i)) if i < bibliography.entries().len() => Ok(i),
		(None, Some(i)) => Err(failure("get.notFound", format!("there is no entry at position {i}"))),
		_ => Err(failure("request.invalid", "give exactly one of `key` and `position`")),
	}
}

/// The version 1 document of `entries`, with the definitions of `context`.
fn document(context: &Bibliography, entries: Vec<Entry>) -> Result<Option<String>, Failure> {
	if entries.is_empty() {
		return Ok(None);
	}
	let mut removed = context.clone();
	*removed.entriesMut() = entries;
	let written = render(&removed, Format::Json, &RenderOptions::default())?;
	Ok(Some(String::from_utf8_lossy(&written.value).into_owned()))
}

fn check(request: &Request) -> Result<(), Failure> {
	if request.protocolVersion != currentProtocolVersion {
		return Err(failure("request.unsupportedVersion", format!("the protocol version is {currentProtocolVersion}")));
	}
	let count = request.inputs.len();
	let (fits, expected) = match request.operation {
		Operation::Merge(_) | Operation::RenderBbl(_) => (count > 0, "at least one input"),
		Operation::ParseAux(_) | Operation::ParseBbl(_) => (count == 0, "no input"),
		_ => (count == 1, "one input"),
	};
	if !fits {
		return Err(failure("request.inputCount", format!("the operation takes {expected}, not {count}")));
	}
	let writesNoBibliography = matches!(request.operation, Operation::ParseAux(_) | Operation::RenderBbl(_) | Operation::ParseBbl(_));
	if writesNoBibliography && request.output != WriteOptions::default() {
		return Err(failure("request.invalid", "the operation writes no bibliography: leave `output` out"));
	}
	if matches!(request.operation, Operation::Render(_)) && request.output.format.is_none() {
		return Err(failure("request.invalid", "`render` needs `output.format`"));
	}
	let threshold = match &request.operation {
		Operation::Duplicates(o) => Some(o.threshold),
		Operation::Deduplicate(o) => o.threshold,
		_ => None,
	};
	if threshold.is_some_and(|t| !(0.0..=1.0).contains(&t)) {
		return Err(failure("request.invalid", "`threshold` is from 0 to 1"));
	}
	Ok(())
}

/// The bibliography to write, if any.
fn operate(operation: &Operation, mut inputs: Vec<Bibliography>, report: &mut Report, diagnostics: &mut Vec<Diagnostic>) -> Result<Option<Bibliography>, Failure> {
	if let Operation::Merge(options) = operation {
		let merged = merge(&inputs, options.policy, options.prefer)?;
		diagnostics.extend(merged.diagnostics);
		report.removed = document(&merged.bibliography, merged.removed)?;
		report.renamed = merged.renamed;
		return Ok(Some(merged.bibliography));
	}
	// `check` has made sure that there is one input.
	let mut bibliography = inputs.pop().unwrap_or_default();
	match operation {
		Operation::Parse(_) | Operation::Render(_) | Operation::Merge(_) => {}
		// `latexOperation` carries these out.
		Operation::ParseAux(_) | Operation::RenderBbl(_) | Operation::ParseBbl(_) => {
			return Ok(None);
		}
		Operation::ExtractCited(options) => {
			let mut positions = Vec::new();
			let mut absent = Vec::new();
			for key in parseBblKeys(&options.bbl)? {
				match bibliography.positions(&key)[..] {
					[] => absent.push(key),
					// As in `renderBbl`, the last of repeated keys is used.
					[.., i] => positions.push(i),
				}
			}
			let (out, found) = subset(&bibliography, &positions, diagnostics);
			report.matches = Some(found);
			report.absent = Some(absent);
			return Ok(Some(out));
		}
		Operation::Validate(_) => {
			// `validate` reports these itself, with entry and field.
			diagnostics.retain(|d| d.code() != "bibtex.undefinedMacro");
			let found = validate(&bibliography);
			report.valid = Some(found.iter().all(|d| d.severity() != Severity::Error));
			diagnostics.extend(found);
			return Ok(None);
		}
		Operation::Normalise(options) => {
			diagnostics.extend(normalise(&mut bibliography, options)?);
		}
		Operation::Sort(options) => diagnostics.extend(sort(&mut bibliography, options)),
		Operation::Search(options) => {
			let positions = search(&bibliography, options);
			let (out, found) = subset(&bibliography, &positions, diagnostics);
			report.matches = Some(found);
			return Ok(Some(out));
		}
		Operation::Get(options) => {
			let position = locate(&bibliography, options)?;
			let (out, found) = subset(&bibliography, &[position], diagnostics);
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
			report.removed = document(&bibliography, done.removed)?;
			report.renamed = done.replaced;
			bibliography = done.bibliography;
		}
		Operation::GenerateKeys(options) => {
			let (changes, found) = generateKeys(&mut bibliography, options)?;
			diagnostics.extend(found);
			report.renamed = changes;
		}
	}
	Ok(Some(bibliography))
}

fn resolver(files: &BTreeMap<String, String>) -> impl FnMut(&str) -> Option<String> {
	|name| files.get(name).cloned()
}

/// The operations whose result is not a bibliography.
fn latexOperation(operation: &Operation, inputs: &[Bibliography], report: &mut Report, diagnostics: &mut Vec<Diagnostic>) -> Result<Option<String>, Failure> {
	match operation {
		Operation::ParseAux(options) => {
			let parsed = parseAux(&options.aux, resolver(&options.files))?;
			diagnostics.extend(parsed.diagnostics);
			report.aux = Some(parsed.value);
		}
		Operation::ParseBbl(options) => report.keys = Some(parseBblKeys(&options.bbl)?),
		Operation::RenderBbl(options) => {
			let parsed = parseAux(&options.aux, resolver(&options.files))?;
			diagnostics.extend(parsed.diagnostics.into_iter().filter(|d| d.code() != "aux.biblatex"));
			let aux = parsed.value;
			let style = match &options.style {
				Some(StyleChoice::Custom(style)) => *style,
				choice => {
					let mut name = match choice {
						Some(StyleChoice::Name(name)) => name.trim(),
						_ => "auto",
					};
					if name.eq_ignore_ascii_case("auto") {
						name = aux.bibstyle.as_deref().filter(|s| !s.is_empty()).unwrap_or("plain");
					}
					Style::named(name).ok_or_else(|| {
						let message = format!("unknown style {name:?}; the styles are {}", Style::nameList.join(", "));
						failure("bbl.unknownStyle", message)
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
	Ok(None)
}

/// Carries out one request. It reads and writes no file.
pub fn execute(request: &Request) -> Result<Response, Failure> {
	check(request)?;
	if let (Operation::Render(_), [input], Some(FormatName::Bibtex)) = (&request.operation, &request.inputs[..], request.output.format)
		&& input.format == FormatName::Bibtex
	{
		let written = reformat(input.data.as_bytes(), &parseOptions(request), &request.output.renderOptions())?;
		return Ok(Response {
			protocolVersion: currentProtocolVersion,
			output: Some(String::from_utf8_lossy(&written.value).into_owned()),
			report: Report::default(),
			diagnostics: written.diagnostics,
		});
	}

	let mut diagnostics = Vec::new();
	let inputs = read(request, &mut diagnostics)?;

	let format = request.output.format.unwrap_or(match request.operation {
		Operation::Parse(_) => FormatName::Json,
		// Operations without an input write no bibliography.
		_ => request.inputs.first().map_or(FormatName::Bibtex, |i| i.format),
	});
	let mut report = Report::default();
	// A failure carries what was reported before it.
	let with = |mut earlier: Vec<Diagnostic>, failed: Failure| {
		earlier.extend(failed.diagnostics);
		Failure { diagnostics: earlier }
	};
	if matches!(request.operation, Operation::ParseAux(_) | Operation::RenderBbl(_) | Operation::ParseBbl(_)) {
		let done = latexOperation(&request.operation, &inputs, &mut report, &mut diagnostics);
		return match done {
			Ok(output) => Ok(Response { protocolVersion: currentProtocolVersion, output, report, diagnostics }),
			Err(failed) => Err(with(diagnostics, failed)),
		};
	}
	let result = match operate(&request.operation, inputs, &mut report, &mut diagnostics) {
		Ok(result) => result,
		Err(failed) => return Err(with(diagnostics, failed)),
	};

	let output = match result {
		Some(bibliography) => {
			let written = render(&bibliography, format.into(), &request.output.renderOptions());
			match written {
				Ok(written) => {
					diagnostics.extend(written.diagnostics.into_iter().filter(|d| !isCollision(d)));
					diagnostics.extend(bibliography.collisions());
					Some(String::from_utf8_lossy(&written.value).into_owned())
				}
				Err(failed) => return Err(with(diagnostics, failed)),
			}
		}
		None => None,
	};
	Ok(Response { protocolVersion: currentProtocolVersion, output, report, diagnostics })
}

#[cfg(test)]
mod tests;
