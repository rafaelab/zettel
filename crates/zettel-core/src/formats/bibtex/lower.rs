//! Lowering of the syntax tree to the model.

use std::collections::{HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};

use super::parser::{BlockKind, PartKind, RawEntry, Value};
use super::{SourceDocument, isTexField, monthNames};
use crate::model::{isBibtexName, isReservedType, repairBibtexName};
use crate::names::{NameOptions, parseBibtexNameList};
use crate::tex::{MathContext, decodeBibtex, decodeBibtexIn, encodeTex, endsWithAccentCommand, findMathContexts, getVerbatimArgument, scanMath};
use crate::{Bibliography, CitationKey, Diagnostic, Entry, EntryType, Failure, FieldValue, ModelError, NameList, ParseOptions, Parsed, Person, Piece, Severity, StringDefinition};


// --------------------------------------------------------------------------------------------- //
//                                             limits                                            //
// --------------------------------------------------------------------------------------------- //


/// Bounds on what the model stores as a list and searches linearly.
const maxFields: usize = 10_000;
/// The most `@string` definitions that are read; the rest are ignored.
const maxDefinitions: usize = 1 << 16;


// --------------------------------------------------------------------------------------------- //
//                                        lowered document                                       //
// --------------------------------------------------------------------------------------------- //


/// A bibliography together with the blocks it was read from.
///
/// # Fields
/// - `bibliography`: the model, holding the entries, definitions, preambles, and comments that were read.
/// - `entries`: one item for each of `bibliography.getEntries()`, in the same order.
///   The same holds for the next three members and the corresponding lists of the bibliography.
/// - `strings`: the index into [`SourceDocument::getBlocks`] of each `@string` definition held by the bibliography.
/// - `preambles`: the index into [`SourceDocument::getBlocks`] of each `@preamble` held by the bibliography.
/// - `comments`: the index into [`SourceDocument::getBlocks`] of each `@comment` held by the bibliography.
/// - `renamed`: definitions whose name in the model differs from that in the file, in file order.
/// - `document`: identifies the text of the document, so that editing can refuse another one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lowered {
	pub bibliography: Bibliography,
	pub entries: Vec<EntrySource>,
	pub strings: Vec<usize>,
	pub preambles: Vec<usize>,
	pub comments: Vec<usize>,
	pub renamed: Vec<Renamed>,
	pub(super) document: u64,
}


// --------------------------------------------------------------------------------------------- //
//
/// Where an entry was read from.
///
/// `block` is the index into [`SourceDocument::getBlocks`].
/// `fields` holds, for each field of the entry in order, its index into [`RawEntry::fields`](super::RawEntry::fields).
/// Ignored repeats have no index.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EntrySource {
	pub block: usize,
	pub fields: Vec<usize>,
}


// --------------------------------------------------------------------------------------------- //
//
/// An `@string` definition that the model calls something else.
///
/// From the block after it up to the next renamed definition of `from`, references spelt `from` in the file (ignoring ASCII case) are the macro `to` of the model.
///
/// # Fields
/// - `block`: index of the definition into [`SourceDocument::getBlocks`].
/// - `from`: the name of the macro as written in the file.
/// - `to`: the name of the macro in the model.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Renamed {
	pub block: usize,
	pub from: String,
	pub to: String,
}


// --------------------------------------------------------------------------------------------- //
//
/// Hashes the text of a document, to tell whether editing is given the same text.
///
/// # Inputs
/// - `text`: the text of the document.
///
/// # Output
/// Returns the hash of `text` from [`DefaultHasher`], which makes no promise of stability across Rust releases.
pub(super) fn fingerprint(text: &str) -> u64 {
	let mut hasher = DefaultHasher::new();
	text.hash(&mut hasher);
	return hasher.finish();
}


// --------------------------------------------------------------------------------------------- //
//                                         lowering state                                        //
// --------------------------------------------------------------------------------------------- //


/// Where a value stands, which decides how its text is treated.
///
/// A [`Place::Field`] is the value of an entry field, a [`Place::Definition`] the value of an `@string`, and a [`Place::Preamble`] the value of a `@preamble`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Place {
	Field,
	Definition,
	Preamble,
}


// --------------------------------------------------------------------------------------------- //
//
/// The macro names, all in ASCII lower case except the values of `current`.
///
/// # Fields
/// - `taken`: every name defined or referred to anywhere, and every new name.
/// - `current`: the model name of those that differ from the source.
/// - `defined`: the names, in ASCII lower case, that a `@string` definition has given a meaning so far.
/// - `used`: names whose meaning a later definition must not change.
/// - `nextSuffix`: the next suffix to try for each base name, in ASCII lower case.
#[derive(Default)]
struct Macros {
	taken: HashSet<String>,
	current: HashMap<String, String>,
	defined: HashSet<String>,
	used: HashSet<String>,
	nextSuffix: HashMap<String, usize>,
}

impl Macros {
	/// Makes a new macro name from `base`, by appending `_2`, `_3`, and so on.
	///
	/// The name is recorded in `taken`, so that it is not returned again.
	///
	/// # Inputs
	/// - `base`: the name to extend.
	///
	/// # Output
	/// Returns the first name of the form `base_n`, with `n` from the next suffix for `base`, that is not already taken.
	fn buildFreshName(&mut self, base: &str) -> String {
		let n = self.nextSuffix.entry(base.to_ascii_lowercase()).or_insert(2);
		loop {
			let name = format!("{base}_{n}");
			*n += 1;
			if self.taken.insert(name.to_ascii_lowercase()) {
				return name;
			}
		}
	}
}


// --------------------------------------------------------------------------------------------- //
//
/// Checks whether `name` is the abbreviation of a month, such as `jan`, ignoring ASCII case.
///
/// # Inputs
/// - `name`: the name to test.
///
/// # Output
/// Returns `true` if `name` is one of the month macros in `monthNames`.
fn isMonth(name: &str) -> bool {
	return monthNames.iter().any(|m| m.eq_ignore_ascii_case(name));
}


// --------------------------------------------------------------------------------------------- //
//
/// The state of one lowering, from the blocks of a document to the model.
///
/// # Fields
/// - `document`: the document being lowered.
/// - `options`: the reading options.
/// - `diagnostics`: the diagnostics found so far, in the order they were found.
/// - `macros`: the macro names, and how each has been renamed.
/// - `undecoded`: macros whose definitions are not TeX-decoded: see [`_collectUndecodedMacros`].
/// - `out`: the model being built, with the block of each item.
struct Lowering<'a> {
	document: &'a SourceDocument,
	options: &'a ParseOptions,
	diagnostics: Vec<Diagnostic>,
	macros: Macros,
	undecoded: HashSet<String>,
	out: Lowered,
}

impl Lowering<'_> {
	/// Records a diagnostic at the line and column of a byte offset.
	///
	/// # Inputs
	/// - `diagnostic`: the diagnostic to record.
	/// - `at`: the byte offset that the diagnostic refers to.
	fn report(&mut self, diagnostic: Diagnostic, at: usize) {
		self.diagnostics.push(diagnostic.attachLocation(self.document.getLocation(at)));
	}

	/// Builds the diagnostic for something that strict reading rejects and permissive reading repairs.
	///
	/// # Inputs
	/// - `code`: the code of the diagnostic.
	/// - `message`: the description of the problem and of the repair.
	///
	/// # Output
	/// Returns a warning under permissive reading, and an error otherwise.
	fn buildRepair(&self, code: &'static str, message: String) -> Diagnostic {
		let severity = if self.options.permissive { Severity::Warning } else { Severity::Error };
		return Diagnostic::new(code, severity, message);
	}

	/// Records a [`ModelError`] at a byte offset.
	///
	/// # Inputs
	/// - `error`: the error from the model.
	/// - `at`: the byte offset that the error refers to.
	fn reportModelError(&mut self, error: ModelError, at: usize) {
		self.report(error.into(), at);
	}

	/// Collects every macro name in the document, and chooses a safe name for each one that the model cannot hold.
	///
	/// This fills `macros.taken`, and `macros.current` for the names that are replaced.
	/// Each replacement is reported as a diagnostic.
	fn _collectMacroNames(&mut self) {
		let text = self.document.getText();
		let mut names: Vec<(usize, &str)> = Vec::new();
		for block in self.document.getBlocks() {
			let values: Vec<&Value> = match &block.kind {
				BlockKind::Preamble { value } => vec![value],
				BlockKind::String { name, value } => {
					names.push((name.start, &text[name.clone()]));
					vec![value]
				}
				BlockKind::Entry(entry) => entry.fields.iter().map(|f| &f.value).collect(),
				_ => continue,
			};
			for part in values.iter().flat_map(|v| &v.parts) {
				if part.kind == PartKind::Macro {
					names.push((part.span.start, &text[part.span.clone()]));
				}
			}
		}
		self.macros.taken = names.iter().map(|(_, n)| n.to_ascii_lowercase()).collect();
		for (at, name) in names {
			let folded = name.to_ascii_lowercase();
			if isBibtexName(name) || self.macros.current.contains_key(&folded) {
				continue;
			}
			let mut safe = repairBibtexName(name, "macro");
			if ! self.macros.taken.insert(safe.to_ascii_lowercase()) {
				safe = self.macros.buildFreshName(&safe);
			}
			let message = format!("{name:?} is not a macro name; permissive reading uses {safe:?}");
			let diagnostic = self.buildRepair("model.invalidMacroName", message);
			self.report(diagnostic, at);
			self.macros.current.insert(folded, safe);
		}
	}

	/// Turns the operands of a value into pieces, with each macro given its model name.
	///
	/// The text is not yet compressed or decoded.
	/// A reference to an undefined macro is recorded as used, except (for a non-month) in a definition; month names are recorded everywhere and give no warning.
	///
	/// # Inputs
	/// - `value`: the value to convert.
	/// - `place`: where the value stands.
	///
	/// # Output
	/// Returns one [`Piece`] for each operand, in order.
	fn buildPieces(&mut self, value: &Value, place: Place) -> Vec<Piece> {
		let text = self.document.getText();
		return value
			.parts
			.iter()
			.map(|part| {
				let content = &text[part.getContent()];
				if part.kind != PartKind::Macro {
					return Piece::Text(content.to_owned());
				}
				let folded = content.to_ascii_lowercase();
				let current = self.macros.current.get(&folded);
				let name = current.map_or(content, String::as_str).to_owned();
				if ! self.macros.defined.contains(&folded) {
					if isMonth(&folded) {
						self.macros.used.insert(folded);
					} else {
						// A reference in a definition sees earlier ones only, also in the model, so a later definition cannot change it.
						if place != Place::Definition {
							self.macros.used.insert(folded);
						}
						let message = format!("macro {content:?} is not defined here");
						let diagnostic = Diagnostic::new("bibtex.undefinedMacro", Severity::Warning, message);
						self.report(diagnostic, part.span.start);
					}
				}
				return Piece::Macro(name);
			})
			.collect();
	}

	/// Builds the value of a field or definition that holds text.
	///
	/// Outside preambles, white space is compressed.
	/// The text of a field is also trimmed at its ends, since BibTeX trims fields but not definitions.
	/// A value with no macro is joined into one piece first, so that white space is compressed across its parts.
	/// Empty text pieces are dropped when a macro is present.
	///
	/// # Inputs
	/// - `pieces`: the pieces of the value, from [`Lowering::buildPieces`].
	/// - `place`: where the value stands.
	/// - `decode`: whether the text pieces are TeX-decoded.
	/// - `at`: the byte offset of the value, for diagnostics.
	///
	/// # Output
	/// Returns the [`FieldValue`], or `None` if the model cannot hold it.
	/// In that case the error is recorded.
	fn buildTextValue(&mut self, mut pieces: Vec<Piece>, place: Place, decode: bool, at: usize) -> Option<FieldValue> {
		let hasMacro = pieces.iter().any(|p| matches!(p, Piece::Macro(_)));
		if place != Place::Preamble {
			if ! hasMacro {
				// Join first, so that white space is compressed across the parts.
				let joined: String = pieces
					.iter()
					.map(|p| match p {
						Piece::Text(s) | Piece::Macro(s) => s.as_str(),
					})
					.collect();
				pieces = vec![Piece::Text(joined)];
			}
			let last = pieces.len().saturating_sub(1);
			for (i, piece) in pieces.iter_mut().enumerate() {
				let Piece::Text(text) = piece else { continue };
				*text = compress(text);
				// BibTeX trims the values of fields, not those of definitions.
				if place == Place::Field {
					if i == 0 {
						*text = text.trim_start_matches(' ').to_owned();
					}
					if i == last {
						*text = text.trim_end_matches(' ').to_owned();
					}
				}
			}
			if decode {
				decodePieces(&mut pieces);
			}
			if hasMacro {
				pieces.retain(|p| ! matches!(p, Piece::Text(s) if s.is_empty()));
			}
		}
		match FieldValue::fromPieces(pieces) {
			Ok(value) => return Some(value),
			Err(error) => {
				self.reportModelError(error, at);
				return None;
			}
		}
	}

	/// Reports the text outside entries, which the model does not hold.
	///
	/// Nothing is reported for white space or a byte-order mark alone.
	/// Otherwise the report is an information diagnostic at the first character that is not white space.
	///
	/// # Inputs
	/// - `at`: the byte offset where `text` starts.
	/// - `text`: the free text of the block.
	fn _reportFreeText(&mut self, at: usize, text: &str) {
		let trimmed = text.trim_start_matches(|c: char| c.is_whitespace() || c == '\u{feff}');
		if ! trimmed.is_empty() {
			let message = "text outside entries is not part of the bibliography".to_owned();
			let diagnostic = Diagnostic::new("bibtex.lossFreeText", Severity::Info, message);
			self.report(diagnostic, at + (text.len() - trimmed.len()));
		}
	}

	/// Records the body of a `@comment`, and reports one that may hold an entry.
	///
	/// A `@comment` without a balanced group has no body, and is not recorded.
	///
	/// # Inputs
	/// - `index`: index of the block in [`SourceDocument::getBlocks`].
	/// - `at`: the byte offset of the block.
	/// - `body`: the byte range of the group's content, or `None` if there is no balanced group.
	fn _lowerComment(&mut self, index: usize, at: usize, body: Option<std::ops::Range<usize>>) {
		let Some(body) = body else { return };
		let body = self.document.getText()[body].to_owned();
		if body.contains('@') && body.contains('{') {
			let message = "`@comment` holds what may be an entry; it is not read, though classic \
							BibTeX would read it";
			let diagnostic = Diagnostic::new("bibtex.commentedEntry", Severity::Info, message);
			self.report(diagnostic, at);
		}
		self.out.bibliography.getCommentsMut().push(body);
		self.out.comments.push(index);
	}

	/// Adds a `@preamble` to the bibliography.
	///
	/// # Inputs
	/// - `index`: index of the block in [`SourceDocument::getBlocks`].
	/// - `value`: the value of the preamble.
	fn _lowerPreamble(&mut self, index: usize, value: &Value) {
		let at = value.getSpan().start;
		let pieces = self.buildPieces(value, Place::Preamble);
		if let Some(value) = self.buildTextValue(pieces, Place::Preamble, false, at) {
			match self.out.bibliography.pushPreamble(value) {
				Ok(()) => self.out.preambles.push(index),
				Err(error) => self.reportModelError(error, at),
			}
		}
	}

	/// Adds an `@string` definition to the bibliography, renaming it if the name already has a meaning.
	///
	/// The value is read before the name is given its meaning, so a reference to the same name inside the value refers to the old one.
	/// A definition whose name is already defined, or already used, gets a fresh name, which is reported with a warning.
	/// Past [`maxDefinitions`] definitions, the rest is ignored with a diagnostic.
	///
	/// # Inputs
	/// - `index`: index of the block in [`SourceDocument::getBlocks`].
	/// - `at`: the byte offset of the macro name.
	/// - `spelt`: the macro name as written in the file.
	/// - `value`: the value of the definition.
	fn _lowerDefinition(&mut self, index: usize, at: usize, spelt: &str, value: &Value) {
		if self.out.strings.len() >= maxDefinitions {
			let message = format!("more than {maxDefinitions} `@string` definitions");
			let diagnostic = self.buildRepair("bibtex.limit", message + ": the rest is ignored");
			self.report(diagnostic, at);
			return;
		}
		let folded = spelt.to_ascii_lowercase();
		// The value is read first: a reference to this name in it means the old one.
		let pieces = self.buildPieces(value, Place::Definition);
		let decode = ! self.undecoded.contains(&folded);
		let value = self.buildTextValue(pieces, Place::Definition, decode, value.getSpan().start);

		let current = self.macros.current.get(&folded);
		let mut name = current.map_or(spelt, String::as_str).to_owned();
		if self.macros.defined.contains(&folded) || self.macros.used.contains(&folded) {
			let base = if isBibtexName(spelt) { spelt.to_owned() } else { name };
			name = self.macros.buildFreshName(&base);
			let message = format!(
				"macro {spelt:?} already has a meaning above: this definition and the later \
					references are renamed {name:?}"
			);
			let diagnostic = Diagnostic::new("bibtex.redefinedMacro", Severity::Warning, message);
			self.report(diagnostic, at);
			self.macros.current.insert(folded.clone(), name.clone());
		}
		self.macros.defined.insert(folded);
		if name != spelt {
			self.out.renamed.push(Renamed { block: index, from: spelt.to_owned(), to: name.clone() });
		}
		let Some(value) = value else { return };
		match StringDefinition::new(name, value).and_then(|d| self.out.bibliography.pushString(d)) {
			Ok(()) => self.out.strings.push(index),
			Err(error) => self.reportModelError(error, at),
		}
	}

	/// Adds an entry to the bibliography, with the fields that the model keeps.
	///
	/// An entry whose key or type the model rejects is dropped, unless permissive reading repairs it.
	/// An invalid field name is repaired, and a repeated field keeps its first value.
	/// A field whose value the model rejects is dropped.
	/// Only the fields kept are recorded in the [`EntrySource`].
	///
	/// # Inputs
	/// - `index`: index of the block in [`SourceDocument::getBlocks`].
	/// - `raw`: the entry as written.
	fn _lowerEntry(&mut self, index: usize, raw: &RawEntry) {
		let text = self.document.getText();
		let Some(key) = self._buildKey(&text[raw.key.clone()], raw.key.start) else {
			return;
		};
		let entryType = self._buildEntryType(&text[raw.entryType.clone()], raw.entryType.start);
		let Some(entryType) = entryType else { return };
		let mut entry = Entry::new(key.clone(), entryType);
		let mut sources = Vec::new();

		let mut names: HashSet<String> = raw.fields.iter().map(|f| text[f.name.clone()].to_ascii_lowercase()).collect();
		let mut added: HashSet<String> = HashSet::new();
		for (i, field) in raw.fields.iter().enumerate() {
			let at = field.name.start;
			let spelt = &text[field.name.clone()];
			let mut name = spelt.to_ascii_lowercase();
			let start = self.diagnostics.len();
			if added.len() >= maxFields {
				let message = format!("more than {maxFields} fields: the rest is ignored");
				let diagnostic = self.buildRepair("bibtex.limit", message);
				self.report(diagnostic.attachEntry(key.getStr()), at);
				break;
			}
			if ! isBibtexName(&name) {
				let base = repairBibtexName(&name, "field");
				let mut safe = base.clone();
				let mut n = 1;
				while names.contains(&safe) {
					n += 1;
					safe = format!("{base}_{n}");
				}
				names.insert(safe.clone());
				let message = format!("{spelt:?} is not a field name; it is read as {safe:?}");
				let diagnostic = self.buildRepair("model.invalidFieldName", message);
				self.report(diagnostic.attachEntry(key.getStr()), at);
				name = safe;
			}
			if added.contains(&name) {
				// BibTeX, too, keeps the first.
				let message = format!("field {name:?} is repeated: the first one is kept");
				let diagnostic = self.buildRepair("model.duplicateField", message);
				self.report(diagnostic.attachEntry(key.getStr()).attachField(name), at);
				continue;
			}
			let value = self._buildFieldValue(&name, &field.value);
			// Name the entry and field in what was reported about the value.
			for diagnostic in &mut self.diagnostics[start..] {
				if diagnostic.getEntry().is_none() {
					*diagnostic = diagnostic.clone().attachEntry(key.getStr()).attachField(name.as_str());
				}
			}
			let Some(value) = value else { continue };
			match entry.addWith(name.as_str(), value, &self.options.nameFields) {
				Ok(()) => {
					added.insert(name);
					sources.push(i);
				}
				Err(error) => self.reportModelError(error, at),
			}
		}
		self.out.bibliography.push(entry);
		self.out.entries.push(EntrySource { block: index, fields: sources });
	}

	/// Builds the citation key of an entry.
	///
	/// Under strict reading, a key the model rejects is an error.
	/// Under permissive reading, each white space, `,`, `{`, `}`, and byte-order mark in it becomes `_`, and an empty key becomes `entry` followed by the number of entries so far.
	/// The replacement is reported as a warning.
	///
	/// # Inputs
	/// - `text`: the key as written.
	/// - `at`: the byte offset of the key.
	///
	/// # Output
	/// Returns the [`CitationKey`], or `None` if the key is rejected, or if the replacement is still not a valid key.
	fn _buildKey(&mut self, text: &str, at: usize) -> Option<CitationKey> {
		let error = match CitationKey::new(text) {
			Ok(key) => return Some(key),
			Err(error) => error,
		};
		if ! self.options.permissive {
			self.reportModelError(error, at);
			return None;
		}
		let forbidden = |c: char| c.is_whitespace() || matches!(c, ',' | '{' | '}' | '\u{feff}');
		let mut safe = text.replace(forbidden, "_");
		if safe.is_empty() {
			safe = format!("entry{}", self.out.entries.len());
		}
		let message = format!("the key {text:?} is replaced by {safe:?}");
		let diagnostic = Diagnostic::new(error.getCode(), Severity::Warning, message);
		self.report(diagnostic.attachEntry(safe.as_str()), at);
		return CitationKey::new(safe).ok();
	}

	/// Builds the type of an entry, ignoring ASCII case.
	///
	/// Under strict reading, a type the model rejects is an error.
	/// Under permissive reading, the type is repaired, with `_` appended if it is a reserved name, and the replacement is reported as a warning.
	///
	/// # Inputs
	/// - `spelt`: the entry type as written, without `@`.
	/// - `at`: the byte offset of the type.
	///
	/// # Output
	/// Returns the [`EntryType`], or `None` if the type is rejected, or if the repaired type is still not valid.
	fn _buildEntryType(&mut self, spelt: &str, at: usize) -> Option<EntryType> {
		let name = spelt.to_ascii_lowercase();
		let error = match EntryType::new(name.as_str()) {
			Ok(kind) => return Some(kind),
			Err(error) => error,
		};
		if ! self.options.permissive {
			self.reportModelError(error, at);
			return None;
		}
		let mut safe = repairBibtexName(&name, "misc");
		if isReservedType(&safe) {
			safe.push('_');
		}
		let message = format!("entry type {spelt:?} is replaced by {safe:?}");
		self.report(Diagnostic::new(error.getCode(), Severity::Warning, message), at);
		return EntryType::new(safe).ok();
	}

	/// Builds the value of a field.
	///
	/// In the `month` field, a bare month abbreviation not defined above is stored as text, so that it is written bare again.
	/// Name fields are split before they are decoded, since braces affect the split.
	///
	/// # Inputs
	/// - `name`: the field name, in ASCII lower case.
	/// - `value`: the value as written.
	///
	/// # Output
	/// Returns the [`FieldValue`], or `None` if the model cannot hold it.
	/// The problem is recorded.
	fn _buildFieldValue(&mut self, name: &str, value: &Value) -> Option<FieldValue> {
		let at = value.getSpan().start;
		// A bare month abbreviation is stored as text, and written bare again.
		if name == "month"
			&& let [part] = &value.parts[..]
			&& part.kind == PartKind::Macro
		{
			let month = self.document.getText()[part.span.clone()].to_ascii_lowercase();
			if isMonth(&month) && ! self.macros.defined.contains(&month) {
				self.macros.used.insert(month.clone());
				return Some(FieldValue::Text(month));
			}
		}
		let pieces = self.buildPieces(value, Place::Field);
		if ! self.options.nameFields.hasName(name) {
			return self.buildTextValue(pieces, Place::Field, isTexField(name), at);
		}
		// Name strings are split before they are decoded, since braces affect the split.
		match self.buildTextValue(pieces, Place::Field, false, at)? {
			FieldValue::Text(line) => return self._buildNameList(name, &line, at),
			expression => return Some(expression),
		}
	}

	/// Splits the text of a name field into its names, and decodes them.
	///
	/// # Inputs
	/// - `field`: the name of the field.
	/// - `line`: the text of the field, before decoding.
	/// - `at`: the byte offset of the value, for diagnostics.
	///
	/// # Output
	/// Returns the [`NameList`] as a [`FieldValue`], or `None` if the name list cannot be parsed.
	/// The problems of parsing are recorded as diagnostics at `at`.
	fn _buildNameList(&mut self, field: &str, line: &str, at: usize) -> Option<FieldValue> {
		let options = NameOptions { permissive: self.options.permissive, warnAmbiguous: false };
		let location = self.document.getLocation(at);
		let diagnostics = &mut self.diagnostics;
		let list = parseBibtexNameList(field, line, options, |severity, code, message| {
			diagnostics.push(Diagnostic::new(code, severity, message).attachLocation(location));
		})?;
		let people = list.getNames().iter().map(decodePerson).collect();
		return Some(NameList::new(people, list.isTruncated()).into());
	}
}


// --------------------------------------------------------------------------------------------- //
//                                            lowering                                           //
// --------------------------------------------------------------------------------------------- //


/// Lowers a document to the model, with the diagnostics of the reading before it.
///
/// The blocks are visited in file order, so a reference sees only the definitions above it.
///
/// # Inputs
/// - `document`: the document to lower.
/// - `options`: the reading options.
/// - `diagnostics`: the diagnostics of the reading, which come first in the result.
///
/// # Output
/// Returns the [`Lowered`] bibliography, with all the diagnostics.
///
/// # Errors
/// Returns [Failure] with all the diagnostics if any of them has error severity.
pub(super) fn lower(document: &SourceDocument, options: &ParseOptions, diagnostics: Vec<Diagnostic>) -> Result<Parsed<Lowered>, Failure> {
	let mut lowering = Lowering { document, options, diagnostics, macros: Macros::default(), undecoded: _collectUndecodedMacros(document, options), out: Lowered { bibliography: Bibliography::new(), entries: Vec::new(), strings: Vec::new(), preambles: Vec::new(), comments: Vec::new(), renamed: Vec::new(), document: fingerprint(document.getText()) } };
	lowering._collectMacroNames();
	lowering.out.bibliography.setUtf8Source(_typesAccents(document, options));
	for (index, block) in document.getBlocks().iter().enumerate() {
		let at = block.span.start;
		match &block.kind {
			BlockKind::Free => lowering._reportFreeText(at, &document.getText()[block.span.clone()]),
			BlockKind::Comment { body } => lowering._lowerComment(index, at, body.clone()),
			BlockKind::Preamble { value } => lowering._lowerPreamble(index, value),
			BlockKind::String { name, value } => {
				lowering._lowerDefinition(index, name.start, &document.getText()[name.clone()], value);
			}
			BlockKind::Entry(entry) => lowering._lowerEntry(index, entry),
			BlockKind::Malformed => {}
		}
	}
	let Lowering { mut diagnostics, out, .. } = lowering;
	diagnostics.extend(out.bibliography.findCollisions());
	if diagnostics.iter().any(|d| d.getSeverity() == Severity::Error) {
		return Err(Failure { diagnostics });
	}
	return Ok(Parsed { value: out, diagnostics });
}

/// Whether the document types in UTF-8 some letter that could have been written as a TeX command.
///
/// Only the values that BibTeX output would convert count: the TeX fields, the name fields, and the `@string` definitions.
/// Keys, comments, other fields such as URLs, and mathematics are written back as they are, so they say nothing about the choice.
///
/// # Inputs
/// - `document`: the document to scan.
/// - `options`: the reading options, which give the name fields.
///
/// # Output
/// Returns `true` if there is such a letter.
fn _typesAccents(document: &SourceDocument, options: &ParseOptions) -> bool {
	let text = document.getText();
	let typed = |value: &Value| _hasTypedLetter(&text[value.getSpan()]);
	return document.getBlocks().iter().any(|block| match &block.kind {
		BlockKind::String { value, .. } => typed(value),
		BlockKind::Entry(entry) => entry.fields.iter().any(|field| {
			let name = &text[field.name.clone()];
			return (isTexField(name) || options.nameFields.hasName(name)) && typed(&field.value);
		}),
		_ => false,
	});
}


/// Whether the TeX of one value types a letter that has a command.
/// Letters in mathematics, in verbatim arguments, and in the place of the argument of an accent are left as typed by the writer, and do not count.
///
/// # Inputs
/// - `value`: the value as written, with its delimiters.
///
/// # Output
/// Returns `true` if there is such a letter.
fn _hasTypedLetter(value: &str) -> bool {
	if value.is_ascii() {
		return false;
	}
	let chars: Vec<char> = value.chars().collect();
	let math = scanMath(&chars, MathContext::default()).math;
	let mut before = String::with_capacity(value.len());
	let mut verbatim = 0 .. 0;
	for (i, &c) in chars.iter().enumerate() {
		if c == '\\' && let Some(argument) = getVerbatimArgument(&chars, i) {
			verbatim = argument;
		}
		if c.is_alphabetic() && ! c.is_ascii() && ! math[i] && ! verbatim.contains(&i) && ! endsWithAccentCommand(&before) && encodeTex(c.encode_utf8(&mut [0; 4])).starts_with('\\') {
			return true;
		}
		before.push(c);
	}
	return false;
}


// --------------------------------------------------------------------------------------------- //
//
/// Finds the macros that are used, directly or through other definitions, where TeX decoding would change their meaning.
///
/// These are the macros of a preamble, of a name field, or of a field that is not TeX-decoded.
/// Decoding their definitions would change TeX code, how a name splits, or a URL.
///
/// # Inputs
/// - `document`: the document to scan.
/// - `options`: the reading options, which give the name fields.
///
/// # Output
/// Returns the names of those macros, in ASCII lower case.
fn _collectUndecodedMacros(document: &SourceDocument, options: &ParseOptions) -> HashSet<String> {
	let text = document.getText();
	let mut found = HashSet::new();
	let add = |value: &Value, found: &mut HashSet<String>| {
		for part in value.parts.iter().filter(|p| p.kind == PartKind::Macro) {
			found.insert(text[part.span.clone()].to_ascii_lowercase());
		}
	};
	// References point backwards, so one pass in reverse follows the definitions.
	for block in document.getBlocks().iter().rev() {
		match &block.kind {
			BlockKind::Preamble { value } => add(value, &mut found),
			BlockKind::String { name, value } => {
				if found.contains(&text[name.clone()].to_ascii_lowercase()) {
					add(value, &mut found);
				}
			}
			BlockKind::Entry(entry) => {
				for field in &entry.fields {
					let name = text[field.name.clone()].to_ascii_lowercase();
					if options.nameFields.hasName(&name) || ! isTexField(&name) {
						add(&field.value, &mut found);
					}
				}
			}
			_ => {}
		}
	}
	return found;
}


// --------------------------------------------------------------------------------------------- //
//                                            decoding                                           //
// --------------------------------------------------------------------------------------------- //


/// Replaces each run of white space with one space, as in BibTeX.
///
/// # Inputs
/// - `text`: the text to compress.
///
/// # Output
/// Returns the text with every run of ASCII white space replaced by a single space.
pub(super) fn compress(text: &str) -> String {
	let mut out = String::with_capacity(text.len());
	let mut space = false;
	for c in text.chars() {
		let isSpace = c.is_ascii_whitespace();
		if ! isSpace {
			out.push(c);
		} else if ! space {
			out.push(' ');
		}
		space = isSpace;
	}
	return out;
}


// --------------------------------------------------------------------------------------------- //
//
/// Decodes the TeX in each part of a name.
/// A tie between the words of a part of a personal name is read as the space that BibTeX takes it for.
///
/// # Inputs
/// - `person`: the name to decode.
///
/// # Output
/// Returns the name with its parts decoded.
/// If the decoded parts do not make a valid name, returns a copy of `person` as it was.
pub(super) fn decodePerson(person: &Person) -> Person {
	let decoded = match person {
		Person::Literal(name) => Person::buildLiteral(decodeBibtex(name.getStr())),
		Person::Personal(name) => {
			let decode = |part: &str| decodeBibtex(&_spaceTies(part));
			Person::buildPersonal(decode(name.getFamily()), name.getGiven().map(decode), name.getPrefix().map(decode), name.getSuffix().map(decode))
		}
	};
	return decoded.unwrap_or_else(|_| person.clone());
}


/// Replaces each tie outside braces by a space, unless a backslash makes it the tilde accent.
///
/// # Inputs
/// - `part`: one part of a name, with its TeX.
///
/// # Output
/// Returns the part with its words separated by spaces.
fn _spaceTies(part: &str) -> String {
	let mut depth = 0_usize;
	let mut previous = ' ';
	let mut out = String::with_capacity(part.len());
	for c in part.chars() {
		match c {
			'{' => depth += 1,
			'}' => depth = depth.saturating_sub(1),
			_ => {}
		}
		out.push(if c == '~' && depth == 0 && previous != '\\' { ' ' } else { c });
		previous = c;
	}
	return out;
}


// --------------------------------------------------------------------------------------------- //
//
/// Decodes the text pieces of one value, whose math may run from one piece to another.
///
/// The math contexts are found across all the text pieces together, so a math span that starts in one piece and ends in another is decoded as math.
///
/// # Inputs
/// - `pieces`: the pieces of the value, which are decoded in place.
///   Macros are left as they are.
pub(super) fn decodePieces(pieces: &mut [Piece]) {
	let texts: Vec<&str> = pieces
		.iter()
		.filter_map(|p| match p {
			Piece::Text(text) => Some(text.as_str()),
			Piece::Macro(_) => None,
		})
		.collect();
	let mut contexts = findMathContexts(&texts).into_iter();
	for piece in pieces {
		if let Piece::Text(text) = piece
			&& let Some(context) = contexts.next()
		{
			*text = decodeBibtexIn(text, context);
		}
	}
}


// --------------------------------------------------------------------------------------------- //
