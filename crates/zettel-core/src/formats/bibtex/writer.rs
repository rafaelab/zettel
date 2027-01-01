//! Canonical, reformatted, and source-preserving BibTeX output.
//!
//! Canonical output ([`render`]) writes a [`Bibliography`]: `@string`, `@preamble` and `@comment` blocks, then the entries, with every `crossref` parent after its children.
//! Reformatting a document ([`SourceDocument::format`]) writes the same blocks in the order of the file, and keeps the text outside them.
//! Source-preserving output ([`SourceDocument::edit`]) splices the text of the edited nodes into the file and leaves every other byte alone.
//!
//! Every value is checked against the reader as it is written, and the whole output is read back: a file that would say something else than the model is not produced.
//! Where [`RenderOptions::allowLoss`] allows a loss, the comparison is with the model after it.

use std::borrow::Cow;
use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap, HashSet};
use std::ops::Range;

use super::lower::{Lowered, compress, decodePerson, decodePieces, fingerprint};
use super::parser::{self, BlockKind, RawEntry};
use super::{SourceDocument, isTexField, monthNames};
use crate::model::Expansion;
use crate::names::{NameOptions, formatName, isCollaborationField, parseBibtexNameList, parseName, protectCollaborationsInPlace, spellName, splitNameList, splitNames, trimTrailingCommas};
use crate::tex::{MathContext, decodeBibtex, decodeBibtexIn, encodeTex, endsWithAccentCommand, findMathContexts, getVerbatimArgument, scanMath};
use crate::{Bibliography, CitationKey, Diagnostic, Entry, Failure, FieldValue, MacroMode, NameFields, NameList, ParseOptions, Parsed, Person, Piece, RenderOptions, Severity, StringDefinition};


// --------------------------------------------------------------------------------------------- //
//                                             edits                                             //
// --------------------------------------------------------------------------------------------- //


/// One change to a document.
/// Entries are addressed by their position in [`Bibliography::getEntries`] of the lowered document, whatever the other edits do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Edit {
	/// Replaces the value of a field, or adds the field at the end of the entry.
	SetField { entry: usize, name: String, value: FieldValue },
	/// Removes a field from an entry, and fails if the entry does not have it.
	RemoveField { entry: usize, name: String },
	/// Replaces the citation key of an entry.
	SetKey { entry: usize, key: CitationKey },
	/// Adds an entry at the end of the file.
	Append(Entry),
	/// Removes an entry from the file.
	Remove { entry: usize },
}


// --------------------------------------------------------------------------------------------- //
//                                        canonical output                                       //
// --------------------------------------------------------------------------------------------- //


/// Writes canonical BibTeX.
///
/// It writes the `@string`, `@preamble` and `@comment` blocks, then the entries, with every `crossref` parent after its children.
/// Losses are reported as diagnostics, and a loss that [`RenderOptions::allowLoss`] does not allow blocks the output.
///
/// # Inputs
/// - `bibliography`: the model to write.
/// - `options`: the rendering options, such as whether macros are kept or expanded.
///
/// # Output
/// Returns the BibTeX bytes, with the diagnostics raised while writing them.
///
/// # Errors
/// Returns [`Failure`] if a loss is not allowed, if `macros` is `Expand` and a macro cannot be expanded, or if the output does not read back as the model after the allowed losses.
pub(crate) fn render(bibliography: &Bibliography, options: &RenderOptions) -> Result<Parsed<Vec<u8>>, Failure> {
	let mut writer = Writer::new(options, bibliography.isUtf8Source());
	if ! bibliography.getExtensions().is_empty() {
		writer.lose("convert.lossExtensions", "BibTeX cannot hold `extensions`");
	}
	for entry in bibliography.getEntries() {
		if ! entry.getExtensions().is_empty() {
			writer.entry = Some(entry.getKey().to_string());
			writer.lose("convert.lossExtensions", "BibTeX cannot hold `extensions`");
		}
	}
	writer.entry = None;

	let bibliography = match options.macros {
		MacroMode::Keep => Cow::Borrowed(bibliography),
		MacroMode::Expand => Cow::Owned(writer.expandMacros(bibliography)?),
	};
	let order = moveParentsLast(&bibliography);
	if order.iter().enumerate().any(|(i, &j)| i != j) {
		writer.note("convert.reorderedCrossref", Severity::Info, "entries named by `crossref` are moved after the entries that name them");
	}

	let undecoded = getUndecodedMacros(&bibliography);
	writer.defined = bibliography.getStrings().iter().map(|d| d.getName().to_ascii_lowercase()).collect();

	let mut strings = Vec::new();
	for definition in bibliography.getStrings() {
		let folded = definition.getName().to_ascii_lowercase();
		let decoded = ! undecoded.contains(&folded);
		let value = writer.writeDefinition(definition.getValue(), decoded);
		writer.recordExpected(Slot::Macro(folded), || applyLosses(definition.getValue(), false));
		strings.push(format!("@string{{{} = {value}}}", definition.getName()));
	}
	let mut preambles = Vec::new();
	for (i, value) in bibliography.getPreambles().iter().enumerate() {
		preambles.push(format!("@preamble{{{}}}", writer.writePreamble(value)));
		writer.recordExpected(Slot::Preamble(i), || balancePreamble(value));
	}
	let mut comments = Vec::new();
	for (i, body) in bibliography.getComments().iter().enumerate() {
		match writer.writeComment(body) {
			Some(block) => comments.push(block),
			None => {
				writer.droppedComments.insert(i);
			}
		}
	}

	let mut blocks = Vec::new();
	blocks.extend((! strings.is_empty()).then(|| strings.join("\n")));
	blocks.extend((! preambles.is_empty()).then(|| preambles.join("\n")));
	blocks.extend(comments);
	for (position, &i) in order.iter().enumerate() {
		writer.position = position;
		blocks.push(writer.writeEntryBlock(&bibliography.getEntries()[i], "\n"));
	}
	let mut out = blocks.join("\n\n");
	if ! out.is_empty() {
		out.push('\n');
	}

	if writer.blocked {
		return Err(Failure { diagnostics: writer.diagnostics });
	}
	let entries: Vec<&Entry> = order.iter().map(|&i| &bibliography.getEntries()[i]).collect();
	writer.checkOutput(&out, &entries, &bibliography, false)?;
	writer.diagnostics.extend(bibliography.findCollisions());
	return Ok(Parsed { value: out.into_bytes(), diagnostics: writer.diagnostics });
}


// --------------------------------------------------------------------------------------------- //
//                                   source-preserving editing                                   //
// --------------------------------------------------------------------------------------------- //


impl SourceDocument {
	/// Makes `edits` to the file, and returns it.
	/// Only the edited fields, keys and entries are rewritten; without edits the result is [`SourceDocument::getText`] byte for byte.
	///
	/// `lowered` must be the result of [`SourceDocument::lower`] on this document.
	/// The options `texAccents` and `allowLoss` apply to the values that are written; `profile` and `macros` do not apply.
	///
	/// # Inputs
	/// - `lowered`: the lowering of this document, as [`SourceDocument::lower`] gives it.
	/// - `edits`: the changes to make, applied in order.
	/// - `options`: the rendering options, of which `texAccents` and `allowLoss` apply.
	///
	/// # Output
	/// Returns the edited file as bytes, with the diagnostics raised while writing the edited values.
	///
	/// # Errors
	/// With edits, returns [`Failure`] if `lowered` does not belong to this document, if an edit names a missing entry or a field that is not there, if a value cannot be set in its entry, or if the output does not read back as the edited model.
	pub fn edit(&self, lowered: &Lowered, edits: &[Edit], options: &RenderOptions) -> Result<Parsed<Vec<u8>>, Failure> {
		if edits.is_empty() {
			return Ok(Parsed { value: self.getText().as_bytes().to_vec(), diagnostics: Vec::new() });
		}
		if ! self.isSourceOf(lowered) {
			return Err(buildTargetError("`lowered` does not belong to this document"));
		}
		let original = &lowered.bibliography;
		let (kept, appended) = _applyEdits(original, edits)?;
		let newline = if self.getText().contains("\r\n") { "\r\n" } else { "\n" };
		let mut writer = Writer::new(options, lowered.bibliography.isUtf8Source());
		let mut splices: Vec<(Range<usize>, String)> = Vec::new();
		// The position among the entries that remain.
		let mut next = 0;

		for (i, source) in lowered.entries.iter().enumerate() {
			let block = &self.getBlocks()[source.block];
			let BlockKind::Entry(raw) = &block.kind else {
				return Err(buildTargetError("`lowered` does not belong to this document"));
			};
			let Some(entry) = &kept[i] else {
				splices.push((block.span.clone(), String::new()));
				continue;
			};
			writer.position = next;
			next += 1;
			let before = &original.getEntries()[i];
			if entry == before {
				continue;
			}
			writer.atBlock(self, lowered, source.block);
			writer.entry = Some(entry.getKey().to_string());
			if entry.getKey() != before.getKey() {
				splices.push((raw.key.clone(), entry.getKey().to_string()));
			}
			for ((name, old), &r) in before.getFields().iter().zip(&source.fields) {
				match entry.get(name) {
					None => self._removeField(raw, r, &mut splices),
					Some(new) if new != old => {
						let value = writer.writeField(name, new);
						splices.push((raw.fields[r].value.getSpan(), value));
					}
					Some(_) => {}
				}
			}
			let added: Vec<String> = entry.getFields().iter().filter(|(name, _)| before.get(name).is_none()).map(|(name, value)| format!("{name} = {}", writer.writeField(name, value))).collect();
			if ! added.is_empty() {
				self._insertFields(raw, before, &source.fields, entry, &added, &mut splices);
			}
		}

		let mut out = self.getText().to_owned();
		splices.sort_by_key(|(range, _)| Reverse((range.start, range.end)));
		for (range, text) in splices {
			out.replace_range(range, &text);
		}
		writer.atBlock(self, lowered, self.getBlocks().len());
		for entry in &appended {
			writer.entry = Some(entry.getKey().to_string());
			if ! entry.getExtensions().is_empty() {
				writer.lose("convert.lossExtensions", "BibTeX cannot hold `extensions`");
			}
			if ! out.is_empty() {
				if ! out.ends_with('\n') {
					out.push_str(newline);
				}
				out.push_str(newline);
			}
			writer.position = next;
			next += 1;
			out.push_str(&writer.writeEntryBlock(entry, newline));
			out.push_str(newline);
		}

		if writer.blocked {
			return Err(Failure { diagnostics: writer.diagnostics });
		}
		let entries: Vec<&Entry> = kept.iter().flatten().chain(&appended).collect();
		writer.checkOutput(&out, &entries, original, true)?;
		return Ok(Parsed { value: out.into_bytes(), diagnostics: writer.diagnostics });
	}

	/// Checks whether `lowered` was read from this text and still points into it.
	///
	/// The fingerprint of the text must match, and every entry of `lowered` must still refer to an entry block of this document with as many raw fields as it has.
	///
	/// # Inputs
	/// - `lowered`: the lowered document to check.
	///
	/// # Output
	/// Returns `true` if `lowered` can be used with this document.
	fn isSourceOf(&self, lowered: &Lowered) -> bool {
		let entries = lowered.bibliography.getEntries();
		return lowered.document == fingerprint(self.getText())
			&& lowered.entries.len() == entries.len()
			&& lowered.entries.iter().zip(entries).all(|(source, entry)| {
				matches!(
					self.getBlocks().get(source.block).map(|b| &b.kind),
					Some(BlockKind::Entry(raw))
						if source.fields.len() == entry.getFields().iter().count()
							&& source.fields.iter().all(|&r| r < raw.fields.len())
				)
			});
	}

	/// Removes the raw field `r`, and the ignored repeats of its name, which would otherwise take its place.
	///
	/// Each removal is a splice, which takes the white space before the field along with it.
	///
	/// # Inputs
	/// - `raw`: the entry as it is written in the file.
	/// - `r`: the index of the field in `raw.fields`.
	/// - `splices`: the replacements to make to the text, to which the removals are added.
	fn _removeField(&self, raw: &RawEntry, r: usize, splices: &mut Vec<(Range<usize>, String)>) {
		let name = self.getSlice(raw.fields[r].name.clone());
		for field in &raw.fields {
			if self.getSlice(field.name.clone()).eq_ignore_ascii_case(name) {
				let span = field.getSpan();
				let start = self.getText()[..span.start].trim_end().len();
				splices.push((start .. span.end, String::new()));
			}
		}
	}

	/// Adds `added` after the last field, laid out as that field is.
	///
	/// An entry without fields gets them after its key, on lines indented with a tab.
	/// A removed last field leaves the comma of the one before it.
	/// A trailing comma of the file is kept after the added fields.
	///
	/// # Inputs
	/// - `raw`: the entry as it is written in the file.
	/// - `before`: the entry as it was lowered.
	/// - `sources`: for each field of `before`, its index in `raw.fields`.
	/// - `after`: the entry after the edits.
	/// - `added`: the `name = value` texts to add, in order.
	/// - `splices`: the replacements to make to the text, to which the insertion is added.
	fn _insertFields(&self, raw: &RawEntry, before: &Entry, sources: &[usize], after: &Entry, added: &[String], splices: &mut Vec<(Range<usize>, String)>) {
		let text = self.getText();
		let newline = if text.contains("\r\n") { "\r\n" } else { "\n" };
		let (at, separator, lead) = match raw.fields.last() {
			Some(last) => {
				let line = text[..last.name.start].rfind('\n').map_or(0, |i| i + 1);
				let indent = &text[line .. last.name.start];
				let lead = if line > 0 && indent.trim().is_empty() { format!("{newline}{indent}") } else { " ".to_owned() };
				// A removed last field leaves the comma of the one before it.
				let name = self.getSlice(last.name.clone());
				let removed = before.getFields().iter().zip(sources).any(|((n, _), _)| n.eq_ignore_ascii_case(name) && after.get(n).is_none());
				let comma = last.comma.is_none() && ! removed;
				(last.getSpan().end, if comma { "," } else { "" }, lead)
			}
			None => {
				let (at, comma) = match raw.keyComma {
					Some(comma) => (comma + 1, ""),
					None => (raw.key.end, ","),
				};
				(at, comma, format!("{newline}\t"))
			}
		};
		let fields = added.join(&format!(",{lead}"));
		// Keep the trailing comma of a file that has one.
		let trailing = raw.fields.last().is_some_and(|f| f.comma.is_some());
		let trailing = if trailing { "," } else { "" };
		splices.push((at .. at, format!("{separator}{lead}{fields}{trailing}")));
	}
}


/// Applies the edits, and returns the entries after them, `None` for a removed one, and the appended entries.
///
/// The edits are applied in order.
/// A name list set on a field makes that field a name field for the later edits.
///
/// # Inputs
/// - `original`: the bibliography as it was lowered.
/// - `edits`: the changes to make.
///
/// # Output
/// Returns the entries by their position in `original`, `None` for those removed, and the entries to append at the end.
///
/// # Errors
/// Returns [`Failure`] if an edit names an entry that is missing or removed, if a field to remove is not there, or if a value cannot be set in its entry.
fn _applyEdits(original: &Bibliography, edits: &[Edit]) -> Result<(Vec<Option<Entry>>, Vec<Entry>), Failure> {
	let mut nameFields = getNameFields(original.getEntries());
	let mut kept: Vec<Option<Entry>> = original.getEntries().iter().cloned().map(Some).collect();
	let mut appended = Vec::new();
	let find = |kept: &mut Vec<Option<Entry>>, i: usize| -> Result<usize, Failure> {
		match kept.get(i) {
			Some(Some(_)) => Ok(i),
			_ => Err(buildTargetError(format!("there is no entry at position {i}"))),
		}
	};
	for edit in edits {
		match edit {
			Edit::SetField { entry, name, value } => {
				let i = find(&mut kept, *entry)?;
				if matches!(value, FieldValue::Names(_)) {
					nameFields.insert(name);
				}
				if let Some(entry) = &mut kept[i] {
					entry.setWith(name.as_str(), value.clone(), &nameFields).map_err(Diagnostic::from)?;
				}
			}
			Edit::RemoveField { entry, name } => {
				let i = find(&mut kept, *entry)?;
				if kept[i].as_mut().and_then(|e| e.remove(name)).is_none() {
					return Err(buildTargetError(format!("there is no field {name:?} to remove")));
				}
			}
			Edit::SetKey { entry, key } => {
				let i = find(&mut kept, *entry)?;
				if let Some(entry) = &mut kept[i] {
					entry.setKey(key.clone());
				}
			}
			Edit::Append(entry) => appended.push(entry.clone()),
			Edit::Remove { entry } => {
				let i = find(&mut kept, *entry)?;
				kept[i] = None;
			}
		}
	}
	return Ok((kept, appended));
}


// --------------------------------------------------------------------------------------------- //
//                                          reformatting                                         //
// --------------------------------------------------------------------------------------------- //


/// One part of a reformatted file, and where it stands in the source.
///
/// `part` says what the item is, and `span` is its byte range in the source text.
struct Item {
	part: Part,
	span: Range<usize>,
}


/// What an [`Item`] is.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Part {
	/// Text that is kept as it is: free text, an `@comment` without a group, and what could not be parsed.
	Raw,
	/// A `@string` definition, by its position in the bibliography.
	Definition(usize),
	/// A `@preamble`, by its position in the bibliography.
	Preamble(usize),
	/// A `@comment`, by its position in the bibliography.
	Comment(usize),
	/// An entry, by its position in the bibliography.
	Entry(usize),
}


// --------------------------------------------------------------------------------------------- //
//
impl SourceDocument {
	/// Reformats the file as canonical BibTeX that keeps its layout at the level of its blocks: `@string`, `@preamble`, `@comment`, and entries are rewritten as [`render`](crate::render) writes them, and stay in the order of the file.
	///
	/// Text outside commands, such as `%` lines, is kept, with LF line endings and without the blank lines around it; whether it stands on the line of a command, on the next one, or after a blank line is kept too.
	/// So are an `@comment` without a group and, after permissive reading, what could not be parsed.
	/// A byte-order mark is dropped.
	/// A `crossref` parent that precedes a child moves after its last child, with the text directly above it and on its closing line.
	/// Formatting the result again changes nothing.
	///
	/// `lowered` must be the result of [`SourceDocument::lower`] on this document.
	///
	/// # Inputs
	/// - `lowered`: the lowering of this document, as [`SourceDocument::lower`] gives it.
	/// - `options`: the rendering options, such as whether macros are kept or expanded.
	///
	/// # Output
	/// Returns the reformatted file as bytes, with the diagnostics raised while writing it.
	///
	/// # Errors
	/// Returns [`Failure`] if `lowered` does not belong to this document, if a loss is not allowed, if `macros` is `Expand` and a macro cannot be expanded, or if the output does not read back as the model after the allowed losses.
	pub fn format(&self, lowered: &Lowered, options: &RenderOptions) -> Result<Parsed<Vec<u8>>, Failure> {
		if ! self.isSourceOf(lowered) {
			return Err(buildTargetError("`lowered` does not belong to this document"));
		}
		let mut writer = Writer::new(options, lowered.bibliography.isUtf8Source());
		writer.permissiveRead = self.getBlocks().iter().any(|b| b.kind == BlockKind::Malformed);
		let bibliography = match options.macros {
			MacroMode::Keep => Cow::Borrowed(&lowered.bibliography),
			MacroMode::Expand => Cow::Owned(writer.expandMacros(&lowered.bibliography)?),
		};
		let order = moveParentsLast(&bibliography);
		if order.iter().enumerate().any(|(i, &j)| i != j) {
			writer.note("convert.reorderedCrossref", Severity::Info, "entries named by `crossref` are moved after the entries that name them");
		}

		// Expanded definitions are not in the bibliography, so their blocks are left out.
		let mut parts = vec![None; self.getBlocks().len()];
		let strings = lowered.strings.iter().take(bibliography.getStrings().len());
		for (i, &block) in strings.enumerate() {
			parts[block] = Some(Part::Definition(i));
		}
		for (i, &block) in lowered.preambles.iter().enumerate() {
			parts[block] = Some(Part::Preamble(i));
		}
		for (i, &block) in lowered.comments.iter().enumerate() {
			parts[block] = Some(Part::Comment(i));
		}
		for (i, source) in lowered.entries.iter().enumerate() {
			parts[source.block] = Some(Part::Entry(i));
		}
		let items = self._collectItems(&parts);
		let arranged = _arrange(self.getText(), &items, &order);

		let undecoded = getUndecodedMacros(&bibliography);
		let mut out = String::new();
		let mut previous = None;
		let mut position = 0;
		for (index, item) in arranged.into_iter().map(|i| (i, &items[i])) {
			let text = match item.part {
				Part::Raw => self.getText()[item.span.clone()].replace("\r\n", "\n"),
				Part::Definition(i) => {
					let definition = &bibliography.getStrings()[i];
					let folded = definition.getName().to_ascii_lowercase();
					let decoded = ! undecoded.contains(&folded);
					let value = writer.writeDefinition(definition.getValue(), decoded);
					writer.defined.insert(folded.clone());
					writer.recordExpected(Slot::Macro(folded), || applyLosses(definition.getValue(), false));
					format!("@string{{{} = {value}}}", definition.getName())
				}
				Part::Preamble(i) => {
					let value = &bibliography.getPreambles()[i];
					let block = format!("@preamble{{{}}}", writer.writePreamble(value));
					writer.recordExpected(Slot::Preamble(i), || balancePreamble(value));
					block
				}
				Part::Comment(i) => match writer.writeComment(&bibliography.getComments()[i]) {
					Some(block) => block,
					None => {
						writer.droppedComments.insert(i);
						continue;
					}
				},
				Part::Entry(i) => {
					writer.position = position;
					position += 1;
					writer.writeEntryBlock(&bibliography.getEntries()[i], "\n")
				}
			};
			if let Some((before, previous)) = previous {
				out.push_str(match (previous, item.part) {
					(Part::Raw, _) | (_, Part::Raw) => {
						let space = getGap(self.getText(), item.span.start);
						// Only what followed on the same line stays on it.
						if index == before + 1 || space.contains('\n') { space } else { "\n" }
					}
					(Part::Definition(_), Part::Definition(_)) | (Part::Preamble(_), Part::Preamble(_)) => "\n",
					_ => "\n\n",
				});
			}
			out.push_str(&text);
			previous = Some((index, item.part));
		}
		if ! out.is_empty() {
			out.push('\n');
		}

		if writer.blocked {
			return Err(Failure { diagnostics: writer.diagnostics });
		}
		let entries: Vec<&Entry> = order.iter().map(|&i| &bibliography.getEntries()[i]).collect();
		writer.checkOutput(&out, &entries, &bibliography, false)?;
		writer.diagnostics.extend(bibliography.findCollisions());
		return Ok(Parsed { value: out.into_bytes(), diagnostics: writer.diagnostics });
	}

	/// Collects the commands of `parts`, one for each block, and the stretches of text to keep between them.
	///
	/// # Inputs
	/// - `parts`: for each block of the document, the part it holds, or `None` for a block that is left out.
	///
	/// # Output
	/// Returns the items in the order of the file.
	/// Adjacent blocks of raw text make one item.
	fn _collectItems(&self, parts: &[Option<Part>]) -> Vec<Item> {
		let text = self.getText();
		let mut items = Vec::new();
		// Adjacent blocks of raw text are one stretch.
		let mut raw: Option<Range<usize>> = None;
		for (block, &part) in self.getBlocks().iter().zip(parts) {
			if matches!(block.kind, BlockKind::Free | BlockKind::Comment { body: None } | BlockKind::Malformed) {
				let start = raw.map_or(block.span.start, |r| r.start);
				raw = Some(start .. block.span.end);
				continue;
			}
			if let Some(range) = raw.take() {
				_pushRaw(text, range, &mut items);
			}
			if let Some(part) = part {
				let span = block.span.clone();
				items.push(Item { part, span });
			}
		}
		if let Some(range) = raw {
			_pushRaw(text, range, &mut items);
		}
		return items;
	}
}


/// Adds the text of `range` without the blank lines around it, if anything is left.
/// What stands on the line of the command before it is an item of its own, which goes where that command goes.
///
/// # Inputs
/// - `text`: the source text.
/// - `range`: the byte range of raw text to add, which may hold blank lines.
/// - `items`: the items to which the raw text is added.
fn _pushRaw(text: &str, range: Range<usize>, items: &mut Vec<Item>) {
	let blank = |c: char| c.is_ascii_whitespace() || c == '\u{feff}';
	let region = &text[range.clone()];
	let Some(first) = region.find(|c| ! blank(c)) else {
		return;
	};
	let first = range.start + first;
	let end = range.start + region.trim_end_matches(blank).len();
	// The first line keeps its indentation.
	let line = text[..first].rfind('\n').map_or(0, |i| i + 1);
	let start = if line > range.start {
		line
	} else if range.start == 0 {
		// After a byte-order mark, if there is one.
		text[..first].rfind('\u{feff}').map_or(0, |i| i + '\u{feff}'.len_utf8())
	} else {
		first
	};
	let part = Part::Raw;
	let trailing = range.start > 0 && line <= range.start;
	match text[start .. end].find('\n').filter(|_| trailing) {
		Some(newline) => {
			let head = start + text[start .. start + newline].trim_end_matches(blank).len();
			items.push(Item { part, span: start .. head });
			_pushRaw(text, start + newline .. end, items);
		}
		None => items.push(Item { part, span: start .. end }),
	}
}


/// Arranges the indices of `items` with the entries in the `order` of the bibliography.
/// An entry that moves takes the text attached to it along.
///
/// # Inputs
/// - `text`: the source text, used to count the blank lines between items.
/// - `items`: the items of the file, in their order in the file.
/// - `order`: the entries in the order they are to be written.
///
/// # Output
/// Returns the indices of `items` in the order they are to be written.
fn _arrange(text: &str, items: &[Item], order: &[usize]) -> Vec<usize> {
	let mut places = vec![0; order.len()];
	for (i, item) in items.iter().enumerate() {
		if let Part::Entry(entry) = item.part {
			places[entry] = i;
		}
	}
	// Each item goes to a place, and among those of one place by the rank of its entry.
	let mut at: Vec<(usize, usize, usize)> = (0 .. items.len()).map(|i| (i, 0, i)).collect();
	let mut place = 0;
	for (rank, &entry) in order.iter().enumerate() {
		let i = places[entry];
		// `moveParentsLast` only delays entries: to the latest place before them.
		place = place.max(i);
		at[i] = (place, rank, i);
		let lines = |j: usize| getGap(text, items[j].span.start).matches('\n').count();
		if i > 0 && items[i - 1].part == Part::Raw && lines(i) < 2 {
			at[i - 1] = (place, rank, i - 1);
		}
		if items.get(i + 1).is_some_and(|x| x.part == Part::Raw) && lines(i + 1) == 0 {
			at[i + 1] = (place, rank, i + 1);
		}
	}
	at.sort_unstable();
	return at.into_iter().map(|(_, _, i)| i).collect();
}


// --------------------------------------------------------------------------------------------- //
//
/// Reads BibTeX and reformats it with [`SourceDocument::format`].
/// The free text that lowering reports as lost is kept, so that report is left out.
///
/// # Inputs
/// - `input`: the BibTeX bytes to reformat.
/// - `parseOptions`: the options for reading and lowering the input.
/// - `options`: the rendering options.
///
/// # Output
/// Returns the reformatted bytes, with the diagnostics from reading, lowering and writing.
///
/// # Errors
/// Returns [`Failure`] if the input cannot be read or lowered, or if it cannot be formatted.
pub(crate) fn reformat(input: &[u8], parseOptions: &ParseOptions, options: &RenderOptions) -> Result<Parsed<Vec<u8>>, Failure> {
	let severity = if parseOptions.permissive { Severity::Warning } else { Severity::Error };
	let (document, diagnostics) = super::read(input, severity)?;
	let lowered = super::lower::lower(&document, parseOptions, diagnostics)?;
	let mut diagnostics = lowered.diagnostics;
	// The collisions are those of the result, which `format` reports.
	diagnostics.retain(|d| ! matches!(d.getCode(), "bibtex.lossFreeText" | "model.duplicateKey" | "model.keyCaseCollision"));
	match document.format(&lowered.value, options) {
		Ok(written) => {
			diagnostics.extend(written.diagnostics);
			return Ok(Parsed { value: written.value, diagnostics });
		}
		Err(failed) => {
			diagnostics.extend(failed.diagnostics);
			return Err(Failure { diagnostics });
		}
	}
}


// --------------------------------------------------------------------------------------------- //
//
/// Gets what separates the text at `start` from what precedes it: the white space as written if they share a line, and otherwise one line break, or a blank line.
///
/// # Inputs
/// - `text`: the source text.
/// - `start`: the byte offset of the text that follows the gap.
///
/// # Output
/// Returns the white space between the preceding text and `start`, or a single line break or blank line in its place.
fn getGap(text: &str, start: usize) -> &str {
	let before = text[..start].trim_end_matches(|c: char| c.is_ascii_whitespace());
	let space = &text[before.len() .. start];
	match space.matches('\n').count() {
		0 => return space,
		// An indented line of raw text starts after its line break.
		1 => return "\n",
		_ => return "\n\n",
	}
}


// --------------------------------------------------------------------------------------------- //
//                                         model queries                                         //
// --------------------------------------------------------------------------------------------- //


/// Builds the error for an edit or a document that cannot be used as asked.
///
/// # Inputs
/// - `message`: the description of the problem.
///
/// # Output
/// Returns a [`Failure`] with one error diagnostic, with the code `bibtex.editTarget`.
fn buildTargetError(message: impl Into<String>) -> Failure {
	return Diagnostic::new("bibtex.editTarget", Severity::Error, message).into();
}


// --------------------------------------------------------------------------------------------- //
//
/// Gets the standard name fields, and every field that holds a name list.
///
/// # Inputs
/// - `entries`: the entries whose fields are searched for name lists.
///
/// # Output
/// Returns the names of the name fields.
fn getNameFields<'a>(entries: impl IntoIterator<Item = &'a Entry>) -> NameFields {
	let mut fields = NameFields::default();
	for (name, value) in entries.into_iter().flat_map(|e| e.getFields().iter()) {
		if matches!(value, FieldValue::Names(_)) {
			fields.insert(name);
		}
	}
	return fields;
}


// --------------------------------------------------------------------------------------------- //
//
/// Gets the macros that the reader does not TeX-decode: those that a preamble, a name field or a verbatim field uses, directly or through other definitions.
///
/// # Inputs
/// - `bibliography`: the bibliography whose macros are examined.
///
/// # Output
/// Returns the names of those macros, in lower case.
fn getUndecodedMacros(bibliography: &Bibliography) -> HashSet<String> {
	let nameFields = getNameFields(bibliography.getEntries());
	let mut found = HashSet::new();
	let add = |value: &FieldValue, found: &mut HashSet<String>| {
		if let FieldValue::Expression(expression) = value {
			for piece in expression.pieces() {
				if let Piece::Macro(name) = piece {
					found.insert(name.to_ascii_lowercase());
				}
			}
		}
	};
	for value in bibliography.getPreambles() {
		add(value, &mut found);
	}
	for (name, value) in bibliography.getEntries().iter().flat_map(|e| e.getFields().iter()) {
		if nameFields.hasName(name) || ! isTexField(name) {
			add(value, &mut found);
		}
	}
	for definition in bibliography.getStrings().iter().rev() {
		if found.contains(&definition.getName().to_ascii_lowercase()) {
			add(definition.getValue(), &mut found);
		}
	}
	return found;
}


// --------------------------------------------------------------------------------------------- //
//
/// Computes the order of the entries with every `crossref` parent after its children, as classic BibTeX requires, and otherwise as close to the given order as that allows.
///
/// # Inputs
/// - `bibliography`: the bibliography whose entries are ordered.
///
/// # Output
/// Returns the indices of the entries in the new order.
/// Entries in a cycle of references keep their order and come last.
pub(crate) fn moveParentsLast(bibliography: &Bibliography) -> Vec<usize> {
	let entries = bibliography.getEntries();
	let mut keys: HashMap<String, Vec<usize>> = HashMap::new();
	for (i, entry) in entries.iter().enumerate() {
		let key = entry.getKey().getStr().to_ascii_lowercase();
		keys.entry(key).or_default().push(i);
	}
	let mut expansion = Expansion::default();
	let parents: Vec<&[usize]> = entries.iter().map(|entry| entry.get("crossref").and_then(|v| bibliography.resolveWithin(v, &mut expansion).ok()).and_then(|key| keys.get(&key.to_ascii_lowercase())).map_or(&[][..], Vec::as_slice)).collect();
	let mut waiting = vec![0_usize; entries.len()];
	for (child, list) in parents.iter().enumerate() {
		for &parent in list.iter().filter(|&&p| p != child) {
			waiting[parent] += 1;
		}
	}
	let mut ready: BinaryHeap<Reverse<usize>> = (0 .. entries.len()).filter(|&i| waiting[i] == 0).map(Reverse).collect();
	let mut order = Vec::with_capacity(entries.len());
	while let Some(Reverse(child)) = ready.pop() {
		order.push(child);
		for &parent in parents[child].iter().filter(|&&p| p != child) {
			waiting[parent] -= 1;
			if waiting[parent] == 0 {
				ready.push(Reverse(parent));
			}
		}
	}
	// Entries in a cycle of references keep their order.
	order.extend((0 .. entries.len()).filter(|&i| waiting[i] > 0));
	return order;
}


// --------------------------------------------------------------------------------------------- //
//                                         TeX and braces                                        //
// --------------------------------------------------------------------------------------------- //


/// Checks whether the braces of `text` balance, as BibTeX counts them: a backslash does not escape one.
///
/// # Inputs
/// - `text`: the text to check.
///
/// # Output
/// Returns `true` if every `{` has a matching `}`, and no `}` comes first.
fn isBalanced(text: &str) -> bool {
	return text.bytes()
		.try_fold(0_usize, |depth, b| match b {
			b'{' => Some(depth + 1),
			b'}' => depth.checked_sub(1),
			_ => Some(depth),
		})
		.is_some_and(|depth| depth == 0);
}


// --------------------------------------------------------------------------------------------- //
//
/// Removes from `text` its unmatched braces, and without a backslash that escaped one.
///
/// # Inputs
/// - `text`: the text to clean.
///
/// # Output
/// Returns the text with every unmatched brace removed, and with the backslash before it removed too when that backslash escapes it.
fn dropUnmatched(text: &str) -> String {
	let mut open = Vec::new();
	let mut unmatched = HashSet::new();
	for (i, b) in text.bytes().enumerate() {
		match b {
			b'{' => open.push(i),
			b'}' if open.pop().is_none() => {
				unmatched.insert(i);
			}
			_ => {}
		}
	}
	unmatched.extend(open);
	let mut out = String::with_capacity(text.len());
	for (i, c) in text.char_indices() {
		if unmatched.contains(&i) {
			if out.chars().rev().take_while(|&c| c == '\\').count() % 2 == 1 {
				out.pop();
			}
		} else {
			out.push(c);
		}
	}
	return out;
}


// --------------------------------------------------------------------------------------------- //
//
/// Quotes `text` as a part of a concatenation, or wraps it in braces where quotes would end it early.
///
/// # Inputs
/// - `text`: the text to quote.
///
/// # Output
/// Returns `text` in quotes, or in braces if it holds a `"` outside any group.
fn quoteText(text: &str) -> String {
	let mut depth = 0_usize;
	let ends = text.bytes().any(|b| {
		match b {
			b'{' => depth += 1,
			b'}' => depth = depth.saturating_sub(1),
			_ => {}
		}
		return b == b'"' && depth == 0;
	});
	if ends { return format!("{{{text}}}"); } else { return format!("\"{text}\""); }
}


// --------------------------------------------------------------------------------------------- //
//
/// How accented and other non-ASCII letters are written.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Accents {
	/// As UTF-8, which the reader takes as it is.
	Utf8,
	/// As TeX commands, those for letters in braces: `{\'e}`, `{\AA}`.
	Braced,
	/// As TeX commands without braces.
	Bare,
}


// --------------------------------------------------------------------------------------------- //
//
/// The choices of [`encode`] for accented letters and dashes.
///
/// `accents` says how accented letters are written, and `dashes` says whether `–` is written as `--` and `—` as `---`.
#[derive(Clone, Copy)]
struct Style {
	accents: Accents,
	dashes: bool,
}


// --------------------------------------------------------------------------------------------- //
//
/// Gets the TeX command for one character, if the reader reads it back as that character.
///
/// # Inputs
/// - `c`: the character to write.
///
/// # Output
/// Returns the command, which starts with a backslash, or `None` if there is none that reads back as `c`.
fn getTexCommand(c: char) -> Option<String> {
	let glyph = c.to_string();
	let command = encodeTex(&glyph);
	return (command.starts_with('\\') && decodeBibtex(&command) == glyph).then_some(command);
}


// --------------------------------------------------------------------------------------------- //
//
/// Escapes as `\$` every `$` in `text` that has no partner, without which TeX does not compile.
///
/// # Inputs
/// - `text`: the text to check.
/// - `context`: the math context in which the text is written.
///
/// # Output
/// Returns the text with the escapes added, or `None` if every `$` has a partner.
fn escapeUnmatched(text: &str, context: MathContext) -> Option<String> {
	let chars: Vec<char> = text.chars().collect();
	let unmatched = scanMath(&chars, context).unmatched;
	if unmatched.is_empty() {
		return None;
	}
	let mut unmatched = unmatched.into_iter().peekable();
	let mut out = String::with_capacity(text.len() + 1);
	for (i, c) in chars.into_iter().enumerate() {
		if unmatched.next_if_eq(&i).is_some() {
			out.push('\\');
		}
		out.push(c);
	}
	return Some(out);
}


// --------------------------------------------------------------------------------------------- //
//
/// Encodes a decoded value as TeX: `&`, `%`, `#` and `_` are escaped outside math and verbatim arguments, unless a backslash escapes them already.
/// `~` keeps its TeX meaning.
///
/// # Inputs
/// - `text`: the decoded text to encode.
/// - `style`: how accented letters and dashes are written.
/// - `context`: the math context of the text, which tells where `$` opens math.
///
/// # Output
/// Returns the TeX text, which the reader decodes back to `text` if the style allows it.
fn encode(text: &str, style: Style, context: MathContext) -> String {
	let chars: Vec<char> = text.chars().collect();
	let math = scanMath(&chars, context).math;
	let mut out = String::with_capacity(text.len());
	let mut verbatim = 0 .. 0;
	// The length of `out` after the last group written here, which is not a command that takes the next one.
	let mut group = 0;
	let mut i = 0;
	while i < chars.len() {
		if i == verbatim.start && ! verbatim.is_empty() {
			out.extend(&chars[verbatim.clone()]);
			i = verbatim.end;
			continue;
		}
		let c = chars[i];
		let inMath = math[i];
		i += 1;
		match c {
			'\\' => {
				if ! inMath && let Some(argument) = getVerbatimArgument(&chars, i - 1) {
					verbatim = argument;
				}
				out.push(c);
				if let Some(&escaped) = chars.get(i) {
					out.push(escaped);
					i += 1;
				}
			}
			_ if inMath => out.push(c),
			'&' | '%' | '#' | '_' => {
				out.push('\\');
				out.push(c);
			}
			'–' if style.dashes => out.push_str("--"),
			'—' if style.dashes => out.push_str("---"),
			_ if style.accents != Accents::Utf8 && ! c.is_ascii() && ! endsWithAccentCommand(&out) => match getTexCommand(c) {
				// A special character: BibTeX takes it as one letter, and changes its case as that of the letter.
				Some(command) if style.accents == Accents::Braced && c.is_alphabetic() && ! _acceptsArgument(&out[group ..]) => {
					out.push('{');
					// Inside the braces, the command needs no `{}` to end it.
					out.push_str(command.strip_suffix("{}").unwrap_or(&command));
					out.push('}');
					group = out.len();
				}
				Some(command) => out.push_str(&command),
				None => out.push(c),
			},
			_ => out.push(c),
		}
	}
	return out;
}


/// Checks whether a group after `before` may be the argument of a command, so that the reader keeps its braces.
///
/// Groups that close `before` are passed over: they are arguments only if what precedes them takes one.
///
/// # Inputs
/// - `before`: the text that comes before the group, from a place where no command is waiting for an argument.
///
/// # Output
/// Returns `true` if `before`, without the groups that close it, ends with a command name, with a bracket, with an unmatched brace, or with a control symbol such as `\'`.
fn _acceptsArgument(before: &str) -> bool {
	let mut before = before.trim_end();
	while before.ends_with('}') {
		let mut depth = 0_usize;
		let open = before.bytes().rposition(|b| {
			match b {
				b'}' => depth += 1,
				b'{' => depth = depth.saturating_sub(1),
				_ => {}
			}
			return depth == 0;
		});
		let Some(open) = open else {
			return true;
		};
		before = before[.. open].trim_end();
	}
	// A backslash starts a command only at the end of an odd run: `\\` is a line break, which takes no group.
	let isCommandStart = |text: &str| (text.len() - text.trim_end_matches('\\').len()) % 2 == 1;
	let word = before.trim_end_matches(|c: char| c.is_ascii_alphabetic());
	if word.len() < before.len() || before.ends_with('\\') {
		return isCommandStart(word);
	}
	let mut last = before.chars();
	return match last.next_back() {
		Some(']') => true,
		Some(_) => isCommandStart(last.as_str()),
		None => false,
	};
}


// --------------------------------------------------------------------------------------------- //
//                                             names                                             //
// --------------------------------------------------------------------------------------------- //


/// Applies `change` to every part of a person.
///
/// # Inputs
/// - `person`: the person to change.
/// - `change`: the function applied to each part of the name.
///
/// # Output
/// Returns the changed person, or `None` if the changed parts do not make a valid person.
fn mapPerson(person: &Person, change: impl Fn(&str) -> String) -> Option<Person> {
	return match person {
		Person::Literal(name) => Person::buildLiteral(change(name.getStr())),
		Person::Personal(name) => Person::buildPersonal(change(name.getFamily()), name.getGiven().map(&change), name.getPrefix().map(&change), name.getSuffix().map(&change)),
	}
	.ok();
}


// --------------------------------------------------------------------------------------------- //
//
/// Decodes `person` for comparison.
/// A particle that stands at the start of the family name, as Crossref and DataCite give it, is split off as BibTeX reads it.
///
/// # Inputs
/// - `person`: the person to decode.
///
/// # Output
/// Returns the decoded person, with its particle split off.
fn buildComparable(person: &Person) -> Person {
	return _splitParticle(decodePerson(person));
}


/// Splits the particle off the family name of a person without one, as BibTeX does: `de Gouvêa` is `de` and `Gouvêa`.
///
/// # Inputs
/// - `person`: the person whose family name may start with a particle.
///
/// # Output
/// Returns the person with the particle as its prefix, or `person` itself if there is none.
fn _splitParticle(person: Person) -> Person {
	let Person::Personal(name) = &person else {
		return person;
	};
	if name.getPrefix().is_some() || ! name.getFamily().starts_with(char::is_lowercase) {
		return person;
	}
	// A given name after the comma makes the reader take the first part as `von Last`.
	let Ok(Person::Personal(read)) = parseName(&format!("{}, X", name.getFamily()), false) else {
		return person;
	};
	let Some(prefix) = read.getPrefix() else {
		return person;
	};
	if format!("{prefix} {}", read.getFamily()) != name.getFamily() {
		return person;
	}
	let owned = |part: Option<&str>| part.map(str::to_owned);
	return Person::buildPersonal(read.getFamily(), owned(name.getGiven()), Some(prefix.to_owned()), owned(name.getSuffix())).unwrap_or(person);
}


// --------------------------------------------------------------------------------------------- //
//                                             losses                                            //
// --------------------------------------------------------------------------------------------- //


/// A value of the output, as compared when it is read back.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum Slot {
	/// The position of the entry in the output, and the name of the field in lower case.
	Field(usize, String),
	/// The name of the macro in lower case.
	Macro(String),
	/// The position of the `@preamble` among the preambles.
	Preamble(usize),
}


// --------------------------------------------------------------------------------------------- //
//
/// Compresses white space as BibTeX reads it.
///
/// # Inputs
/// - `text`: the text to collapse.
/// - `trimStart`: whether leading spaces are removed.
/// - `trimEnd`: whether trailing spaces are removed.
///
/// # Output
/// Returns the text with its white space compressed, and trimmed at the ends as asked.
fn collapseSpace(text: &str, trimStart: bool, trimEnd: bool) -> String {
	let mut out = compress(text);
	if trimStart {
		out = out.trim_start_matches(' ').to_owned();
	}
	if trimEnd {
		out = out.trim_end_matches(' ').to_owned();
	}
	return out;
}


// --------------------------------------------------------------------------------------------- //
//
/// Gets a value after the losses of white space and of unmatched braces.
///
/// # Inputs
/// - `value`: the value as it is in the model.
/// - `trim`: whether the value is that of a field, whose first and last pieces are trimmed.
///
/// # Output
/// Returns the value that BibTeX reads back.
/// Values other than text and expressions are returned unchanged.
fn applyLosses(value: &FieldValue, trim: bool) -> FieldValue {
	// Braces go first: dropping one can leave two spaces next to each other.
	let change = |text: &str, start, end| collapseSpace(&dropUnmatched(text), start, end);
	match value {
		FieldValue::Text(text) => return FieldValue::Text(change(text, trim, trim)),
		FieldValue::Expression(expression) => {
			let last = expression.pieces().len() - 1;
			let pieces = expression.pieces().iter().enumerate();
			let pieces = pieces.map(|(i, piece)| match piece {
				Piece::Text(text) => Piece::Text(change(text, trim && i == 0, trim && i == last)),
				other => other.clone(),
			});
			return FieldValue::fromPieces(pieces.collect()).unwrap_or_else(|_| value.clone());
		}
		other => return other.clone(),
	}
}


// --------------------------------------------------------------------------------------------- //
//
/// Gets a preamble after the loss of unmatched braces; its white space is kept.
///
/// # Inputs
/// - `value`: the preamble as it is in the model.
///
/// # Output
/// Returns the preamble without its unmatched braces.
/// Values other than text and expressions are returned unchanged.
fn balancePreamble(value: &FieldValue) -> FieldValue {
	match value {
		FieldValue::Text(text) => return FieldValue::Text(dropUnmatched(text)),
		FieldValue::Expression(expression) => {
			let pieces = expression.pieces().iter().map(|piece| match piece {
				Piece::Text(text) => Piece::Text(dropUnmatched(text)),
				other => other.clone(),
			});
			return FieldValue::fromPieces(pieces.collect()).unwrap_or_else(|_| value.clone());
		}
		other => return other.clone(),
	}
}


// --------------------------------------------------------------------------------------------- //
//                                             writer                                            //
// --------------------------------------------------------------------------------------------- //


/// Writes a bibliography as BibTeX, and checks the output against the model.
///
/// # Fields
/// - `options`: the rendering options, such as the allowed losses and whether TeX accents are written.
/// - `diagnostics`: the notes and losses raised while writing.
/// - `blocked`: whether a loss that is not allowed has been raised.
/// - `touched`: whether the value being written has had a loss.
/// - `unknown`: whether that loss leaves nothing to compare the value with.
/// - `adjusted`: what the values with a loss should read back as, `None` for any value.
/// - `droppedComments`: the positions of the comments that could not be written.
/// - `position`: the position in the output of the entry being written.
/// - `defined`: macros defined above the value being written, as spelt in the file, lower case.
/// - `fileNames`: for a macro that the model calls something else: its name in the file, by the lower-case model name.
/// - `entry`: the key of the entry being written, for the diagnostics.
/// - `field`: the name of the field being written, in lower case, for the diagnostics.
/// - `permissiveRead`: whether the output holds text that only permissive reading accepts.
struct Writer<'a> {
	options: &'a RenderOptions,
	texAccents: bool,
	diagnostics: Vec<Diagnostic>,
	blocked: bool,
	touched: bool,
	unknown: bool,
	adjusted: HashMap<Slot, Option<FieldValue>>,
	droppedComments: HashSet<usize>,
	position: usize,
	defined: HashSet<String>,
	fileNames: HashMap<String, String>,
	entry: Option<String>,
	field: Option<String>,
	permissiveRead: bool,
}


impl<'a> Writer<'a> {
	/// Creates a writer with no diagnostics, no losses and no macros known yet.
	///
	/// # Inputs
	/// - `options`: the rendering options.
	/// - `utf8Source`: [`Bibliography::isUtf8Source`] of what is written, which decides the accents when `options` does not.
	///
	/// # Output
	/// Returns the writer, ready for the first value.
	fn new(options: &'a RenderOptions, utf8Source: bool) -> Self {
		let texAccents = options.texAccents.unwrap_or(! utf8Source);
		return Self { options, texAccents, diagnostics: Vec::new(), blocked: false, touched: false, unknown: false, adjusted: HashMap::new(), droppedComments: HashSet::new(), position: 0, defined: HashSet::new(), fileNames: HashMap::new(), entry: None, field: None, permissiveRead: false };
	}

	/// Sets the macro names that are defined just above block `index` of a document.
	///
	/// The names that the model calls something else are set too, by the name each has in the file.
	///
	/// # Inputs
	/// - `document`: the document that is being edited or formatted.
	/// - `lowered`: the lowering of `document`.
	/// - `index`: the index of the block that is about to be written.
	fn atBlock(&mut self, document: &SourceDocument, lowered: &Lowered, index: usize) {
		self.defined = document.getBlocks()[..index]
			.iter()
			.filter_map(|b| match &b.kind {
				BlockKind::String { name, .. } => Some(document.getSlice(name.clone()).to_ascii_lowercase()),
				_ => None,
			})
			.collect();
		let mut current = HashMap::new();
		for renamed in lowered.renamed.iter().filter(|r| r.block < index) {
			current.insert(renamed.from.to_ascii_lowercase(), renamed);
		}
		self.fileNames = current.into_values().map(|r| (r.to.to_ascii_lowercase(), r.from.clone())).collect();
	}

	/// Records a diagnostic, with the entry and field being written, if any.
	///
	/// # Inputs
	/// - `code`: the code of the diagnostic.
	/// - `severity`: how serious the diagnostic is.
	/// - `message`: the description of the diagnostic.
	fn note(&mut self, code: &'static str, severity: Severity, message: impl Into<String>) {
		let mut diagnostic = Diagnostic::new(code, severity, message);
		if let Some(entry) = &self.entry {
			diagnostic = diagnostic.attachEntry(entry.clone());
		}
		if let Some(field) = &self.field {
			diagnostic = diagnostic.attachField(field.clone());
		}
		self.diagnostics.push(diagnostic);
	}

	/// Records a data loss, which blocks the output unless the policy allows it.
	///
	/// A loss of text or of a name leaves the value with nothing to compare it with, so it is not checked after the write.
	///
	/// # Inputs
	/// - `code`: the code of the loss, such as `convert.lossText`.
	/// - `message`: the description of the loss.
	fn lose(&mut self, code: &'static str, message: impl Into<String>) {
		let allowed = self.options.allowLoss.accepts(code);
		self.blocked |= ! allowed;
		self.touched = true;
		self.unknown |= matches!(code, "convert.lossText" | "convert.lossName");
		let severity = if allowed { Severity::Warning } else { Severity::Error };
		self.note(code, severity, message);
	}

	/// Ends the writing of a value, and stores what it should read back as if it had a loss.
	///
	/// Without a loss nothing is stored.
	/// After a loss that leaves nothing to compare, any value is accepted.
	///
	/// # Inputs
	/// - `slot`: where the value is in the output.
	/// - `expected`: the value that the reader should give, computed only when it is needed.
	fn recordExpected(&mut self, slot: Slot, expected: impl FnOnce() -> FieldValue) {
		if self.touched {
			let expected = (! self.unknown).then(expected);
			self.adjusted.insert(slot, expected);
		}
		(self.touched, self.unknown) = (false, false);
	}

	/// Gets the name of a macro in the file, which may differ from the name in the model.
	///
	/// # Inputs
	/// - `name`: the name of the macro in the model.
	///
	/// # Output
	/// Returns the name the macro has in the file, or `name` itself if it has the same name there.
	fn getMacroName(&self, name: &str) -> String {
		return self.fileNames.get(&name.to_ascii_lowercase()).map_or_else(|| name.to_owned(), Clone::clone);
	}

	/// Cleans text to white space as BibTeX reads it, and braces that it can read.
	///
	/// A loss is recorded if the white space changes.
	/// The braces are then balanced as [`Writer::balanceBraces`] does, and the white space that this brings together is compressed.
	///
	/// # Inputs
	/// - `text`: the text to clean.
	/// - `trimStart`: whether leading spaces are removed.
	/// - `trimEnd`: whether trailing spaces are removed.
	///
	/// # Output
	/// Returns the text as BibTeX reads it.
	fn cleanText(&mut self, text: &str, trimStart: bool, trimEnd: bool) -> String {
		let clean = collapseSpace(text, trimStart, trimEnd);
		if clean != text {
			let message = "BibTeX compresses white space and trims the values of fields";
			self.lose("convert.lossWhitespace", message);
		}
		let balanced = self.balanceBraces(clean);
		return collapseSpace(&balanced, trimStart, trimEnd);
	}

	/// Drops the unmatched braces of `text`, and records a loss if there were any.
	///
	/// # Inputs
	/// - `text`: the text to balance.
	///
	/// # Output
	/// Returns the text with balanced braces.
	fn balanceBraces(&mut self, text: String) -> String {
		if isBalanced(&text) {
			return text;
		}
		let message = "unbalanced braces cannot be written in BibTeX: they are dropped";
		self.lose("convert.lossBraces", message);
		return dropUnmatched(&text);
	}

	/// Writes the TeX of decoded text: the first spelling that the reader reads back.
	///
	/// The spellings are tried with dashes as `--` and `---` first, then without, and with accents as TeX commands before UTF-8, if `texAccents` is set.
	/// If none reads back as `text`, a loss is recorded and the UTF-8 spelling is returned.
	///
	/// # Inputs
	/// - `text`: the decoded text.
	/// - `context`: the math context of the text.
	///
	/// # Output
	/// Returns the TeX text.
	fn writeTex(&mut self, text: &str, context: MathContext) -> String {
		let escaped = escapeUnmatched(text, context);
		if escaped.is_some() {
			self.loseDollar();
		}
		let text = escaped.as_deref().unwrap_or(text);
		let target = decodeBibtexIn(text, context);
		let accents: &[Accents] = if self.texAccents { &[Accents::Braced, Accents::Bare, Accents::Utf8] } else { &[Accents::Utf8] };
		for dashes in [true, false] {
			for &accents in accents {
				let out = encode(text, Style { accents, dashes }, context);
				if isBalanced(&out) && decodeBibtexIn(&out, context) == target {
					if self.texAccents && ! out.is_ascii() {
						let message = "some characters have no TeX command: they stay UTF-8";
						self.note("convert.nonAscii", Severity::Info, message);
					}
					return out;
				}
			}
		}
		self.lose("convert.lossText", "the text would be read differently");
		let style = Style { accents: Accents::Utf8, dashes: false };
		return encode(text, style, context);
	}

	/// Reports the `$` that [`escapeUnmatched`] escaped: the reader keeps `\$`, so the value changes.
	fn loseDollar(&mut self) {
		let message = "a `$` without a partner does not compile: it is written `\\$`";
		self.lose("convert.lossText", message);
	}

	/// Writes the value of a field, with its delimiters.
	///
	/// A name list is written in braces.
	/// In the `month` field, a lower-case abbreviation (`jan` to `dec`) with no macro of that name is written bare.
	///
	/// # Inputs
	/// - `name`: the name of the field.
	/// - `value`: the value of the field.
	///
	/// # Output
	/// Returns the value as it is written in the file.
	fn writeField(&mut self, name: &str, value: &FieldValue) -> String {
		(self.touched, self.unknown) = (false, false);
		self.field = Some(name.to_ascii_lowercase());
		let folded = name.to_ascii_lowercase();
		let tex = isTexField(name) && ! NameFields::default().hasName(name);
		let out = match value {
			FieldValue::Names(list) => {
				if ! NameFields::default().hasName(name) {
					let message = "a BibTeX file does not say that this field holds names: \
						list it in `name_fields` to read it back";
					self.note("convert.undeclaredNameField", Severity::Warning, message);
				}
				format!("{{{}}}", self._writeNames(name, list))
			}
			FieldValue::Text(text) if folded == "month" && monthNames.contains(&text.as_str()) && ! self.defined.contains(text) => text.clone(),
			FieldValue::Text(text) => {
				let clean = self.cleanText(text, true, true);
				if tex { format!("{{{}}}", self.writeTex(&clean, MathContext::default())) } else { format!("{{{clean}}}") }
			}
			FieldValue::Expression(expression) => self.writeConcatenation(expression.pieces(), tex, true),
		};
		self.recordExpected(Slot::Field(self.position, folded), || applyLosses(value, true));
		self.field = None;
		return out;
	}

	/// Writes pieces joined by `#`.
	/// Text is encoded if `tex`; `trim` is for the value of a field.
	///
	/// # Inputs
	/// - `pieces`: the text and macro pieces of the value.
	/// - `tex`: whether the text is written as TeX.
	/// - `trim`: whether the value is that of a field, whose ends are trimmed.
	///
	/// # Output
	/// Returns macros by name and text quoted or in braces, joined by ` # `; empty text pieces are left out.
	/// Macros are written by their name in the file.
	fn writeConcatenation(&mut self, pieces: &[Piece], tex: bool, trim: bool) -> String {
		let last = pieces.len() - 1;
		let mut clean = Vec::new();
		for (i, piece) in pieces.iter().enumerate() {
			if let Piece::Text(text) = piece {
				clean.push(self.cleanText(text, trim && i == 0, trim && i == last));
			}
		}
		let texts: Vec<&str> = clean.iter().map(String::as_str).collect();
		let mut texts = clean.iter().zip(findMathContexts(&texts));
		let mut out = Vec::new();
		for piece in pieces {
			match piece {
				Piece::Macro(name) => out.push(self.getMacroName(name)),
				Piece::Text(original) => {
					let Some((text, context)) = texts.next() else {
						continue;
					};
					if original.is_empty() {
						continue;
					}
					let text = if tex { self.writeTex(text, context) } else { text.clone() };
					out.push(quoteText(&text));
				}
			}
		}
		return out.join(" # ");
	}

	/// Writes the value of a `@string` definition, with its delimiters.
	///
	/// # Inputs
	/// - `value`: the value of the definition.
	/// - `decoded`: whether the reader TeX-decodes the macro, so that its text is written as TeX.
	///
	/// # Output
	/// Returns the value as it is written in the file.
	fn writeDefinition(&mut self, value: &FieldValue, decoded: bool) -> String {
		(self.touched, self.unknown) = (false, false);
		match value {
			FieldValue::Expression(e) => return self.writeConcatenation(e.pieces(), decoded, false),
			_ => {
				let mut clean = self.cleanText(value.getTextValue().unwrap_or_default(), false, false);
				if decoded {
					clean = self.writeTex(&clean, MathContext::default());
				}
				return quoteText(&clean);
			}
		}
	}

	/// Writes a preamble, which is TeX code, as it is.
	///
	/// # Inputs
	/// - `value`: the preamble, as text, a macro, or pieces joined by `#`.
	///
	/// # Output
	/// Returns the value as it is written in the `@preamble`, with its text quoted.
	fn writePreamble(&mut self, value: &FieldValue) -> String {
		(self.touched, self.unknown) = (false, false);
		match value {
			FieldValue::Expression(expression) => {
				let parts: Vec<String> = expression
					.pieces()
					.iter()
					.map(|piece| match piece {
						Piece::Macro(name) => self.getMacroName(name),
						Piece::Text(text) => quoteText(&self.balanceBraces(text.clone())),
					})
					.collect();
				return parts.join(" # ");
			}
			_ => return quoteText(&self.balanceBraces(value.getTextValue().unwrap_or_default().to_owned())),
		}
	}

	/// Writes the `@comment` block, in the delimiters that give the body back.
	///
	/// Braces are tried first, then parentheses.
	/// A loss is recorded if neither gives the body back.
	///
	/// # Inputs
	/// - `body`: the text of the comment.
	///
	/// # Output
	/// Returns the `@comment` block, or `None` if neither delimiter reads back the body.
	fn writeComment(&mut self, body: &str) -> Option<String> {
		let found = [('{', '}'), ('(', ')')].iter().find_map(|(open, close)| {
			let block = format!("@comment{open}{body}{close}");
			let tree = parser::parse(&block);
			match &tree.blocks[..] {
				[only] => match &only.kind {
					BlockKind::Comment { body: Some(range) } if block[range.clone()] == *body => return Some(block.clone()),
					_ => return None,
				},
				_ => return None,
			}
		});
		if found.is_none() {
			let message = "a comment with unbalanced delimiters cannot be written: it is dropped";
			self.lose("convert.lossComments", message);
		}
		return found;
	}

	/// Writes a name list joined by `and`, with `others` if the list is truncated.
	///
	/// A loss is recorded if the names would run together when read back.
	///
	/// # Inputs
	/// - `field`: the name of the field that holds the list.
	/// - `list`: the names.
	///
	/// # Output
	/// Returns the names as they are written, without the braces around the field.
	fn _writeNames(&mut self, field: &str, list: &NameList) -> String {
		let collaboration = isCollaborationField(field);
		let texAccents = self.texAccents;
		let mut names = Vec::new();
		for person in list.getNames() {
			names.push(self._spellPerson(person, collaboration));
		}
		if list.isTruncated() {
			names.push("others".to_owned());
		}
		protectCollaborationsInPlace(field, &mut names);
		let line = names.join(" and ");
		if ! names.is_empty() && ! splitNameList(field, &line).iter().eq(names.iter()) {
			let message = "the names run together when joined by `and`";
			self.lose("convert.lossName", message);
		}
		if texAccents && ! line.is_ascii() {
			let message = "some characters have no TeX command: they stay UTF-8";
			self.note("convert.nonAscii", Severity::Info, message);
		}
		return line;
	}

	/// Writes the spelling of one name that the reader reads back as `person`.
	///
	/// The spelling is that of [`_findSpelling`].
	/// If there is none, a loss is recorded, and the name is written without its unmatched braces, with braces around a part that BibTeX would split.
	///
	/// # Inputs
	/// - `person`: the person to write.
	/// - `collaboration`: whether the name is that of a collaboration.
	///
	/// # Output
	/// Returns the spelling of the name.
	fn _spellPerson(&mut self, person: &Person, collaboration: bool) -> String {
		let texAccents = self.texAccents;
		// Each part of a name is read by itself.
		let part = |text: &str| escapeUnmatched(text, MathContext::default()).unwrap_or_else(|| text.to_owned());
		let escaped = mapPerson(person, part).filter(|escaped| escaped != person);
		if escaped.is_some() {
			self.loseDollar();
		}
		let person = escaped.as_ref().unwrap_or(person);
		if let Some(text) = _findSpelling(person, collaboration, texAccents) {
			return text;
		}
		let text = spellName(person);
		self.lose("convert.lossName", format!("the name {text:?} would be read differently"));
		// What is written instead keeps what it can: braces hold together a part that BibTeX would split.
		let cleaned = mapPerson(person, |part| dropUnmatched(&compress(part)));
		let braced = cleaned.as_ref().and_then(|p| mapPerson(p, _braceSplittable));
		let found = [cleaned, braced].into_iter().flatten().find_map(|p| _findSpelling(&p, collaboration, texAccents));
		return found.unwrap_or_else(|| dropUnmatched(&compress(&text)));
	}

	/// Writes the `@` block of an entry, with its key and fields, one field to a line.
	///
	/// The entry's key is noted for the diagnostics while its fields are written.
	///
	/// # Inputs
	/// - `entry`: the entry to write.
	/// - `newline`: the line break to write between the lines of the block.
	///
	/// # Output
	/// Returns the block, with the entry type in lower case and the field names in lower case.
	fn writeEntryBlock(&mut self, entry: &Entry, newline: &str) -> String {
		self.entry = Some(entry.getKey().to_string());
		let kind = entry.getEntryType().getStr().to_ascii_lowercase();
		let fields: Vec<String> = entry
			.getFields()
			.iter()
			.map(|(name, value)| {
				let value = self.writeField(name, value);
				return format!("\t{} = {value}", name.to_ascii_lowercase());
			})
			.collect();
		self.entry = None;
		let fields = fields.join(&format!(",{newline}"));
		let end = if fields.is_empty() { "" } else { newline };
		return format!("@{kind}{{{},{newline}{fields}{end}}}", entry.getKey());
	}

	/// Builds the bibliography without macros, which were asked to be expanded.
	///
	/// Each expanded field value is compressed and trimmed; preambles are not compressed.
	/// A name list is read again as a name list.
	///
	/// # Inputs
	/// - `source`: the bibliography whose macros are expanded.
	///
	/// # Output
	/// Returns the bibliography with its macros expanded and its `strings` omitted.
	///
	/// # Errors
	/// Returns [`Failure`] if a macro cannot be resolved, if an expanded name list cannot be read, or if an entry or preamble cannot be added.
	fn expandMacros(&mut self, source: &Bibliography) -> Result<Bibliography, Failure> {
		let nameFields = getNameFields(source.getEntries());
		let mut expansion = Expansion::default();
		let mut resolve = |value: &FieldValue| source.resolveWithin(value, &mut expansion).map_err(|e| Failure::from(Diagnostic::from(e)));
		let mut out = Bibliography::new();
		let mut expanded = ! source.getStrings().is_empty();
		for entry in source.getEntries() {
			let mut new = Entry::new(entry.getKey().clone(), entry.getEntryType().clone());
			for (name, value) in entry.getFields().iter() {
				let value = match value {
					FieldValue::Expression(_) => {
						expanded = true;
						// BibTeX compresses and trims what a field expands to.
						let line = collapseSpace(&resolve(value)?, true, true);
						if nameFields.hasName(name) {
							let options = NameOptions { permissive: true, warnAmbiguous: false };
							let list = parseBibtexNameList(name, &line, options, |_, _, _| {}).ok_or_else(|| buildTargetError("an expanded name list cannot be read"))?;
							let people = list.getNames().iter().map(decodePerson).collect();
							NameList::new(people, list.isTruncated()).into()
						} else {
							FieldValue::Text(line)
						}
					}
					other => other.clone(),
				};
				new.addWith(name, value, &nameFields).map_err(Diagnostic::from)?;
			}
			out.push(new);
		}
		for value in source.getPreambles() {
			expanded |= matches!(value, FieldValue::Expression(_));
			out.pushPreamble(resolve(value)?).map_err(Diagnostic::from)?;
		}
		out.getCommentsMut().extend_from_slice(source.getComments());
		if expanded {
			self.note("convert.lossMacros", Severity::Info, "macros are expanded and `strings` is omitted");
		}
		return Ok(out);
	}

	/// Reads `out` back, and checks it.
	/// It must say what `entries` and the document data of `rest` say, after the allowed losses.
	///
	/// # Inputs
	/// - `out`: the BibTeX text that was written.
	/// - `entries`: the entries that `out` should hold, in order.
	/// - `rest`: the strings, preambles and comments that `out` should hold.
	/// - `edited`: whether `out` is an edited file, whose field order is not compared.
	///
	/// # Output
	/// Returns `()` if the text reads back as expected.
	///
	/// # Errors
	/// Returns [`Failure`] if `out` does not parse, or if it reads back differently from what was expected.
	/// The diagnostic `convert.unfaithful` names the first statement that differs.
	fn checkOutput(&mut self, out: &str, entries: &[&Entry], rest: &Bibliography, edited: bool) -> Result<(), Failure> {
		let options = ParseOptions {
			// An edited file keeps whatever was wrong with it.
			permissive: edited || self.permissiveRead || ! self.adjusted.is_empty(),
			nameFields: getNameFields(entries.iter().copied()),
		};
		let read = super::parse(out.as_bytes(), &options)?.value;
		let mut expected = Bibliography::new();
		expected.getEntriesMut().extend(entries.iter().map(|&e| e.clone()));
		for definition in rest.getStrings() {
			expected.pushString(definition.clone()).map_err(Diagnostic::from)?;
		}
		let undecoded = getUndecodedMacros(&expected);
		let any = || FieldValue::from("");
		let afterLosses = |slot: &Slot| {
			let adjusted = self.adjusted.get(slot)?;
			return Some(adjusted.clone().unwrap_or_else(any));
		};
		let asRead = |slot: &Slot| matches!(self.adjusted.get(slot), Some(None)).then(any);
		let entries = expected.getEntries();
		let mut left = _buildStatements(&expected, entries, &undecoded, edited, afterLosses);
		let entries = read.getEntries();
		let mut right = _buildStatements(&read, entries, &undecoded, edited, asRead);
		for (i, value) in rest.getPreambles().iter().enumerate() {
			let value = afterLosses(&Slot::Preamble(i)).unwrap_or_else(|| value.clone());
			left.push(("@preamble".to_owned(), value));
		}
		for (i, value) in read.getPreambles().iter().enumerate() {
			let value = asRead(&Slot::Preamble(i)).unwrap_or_else(|| value.clone());
			right.push(("@preamble".to_owned(), value));
		}
		let comment = |c: &String| ("@comment".to_owned(), c.as_str().into());
		let written = rest.getComments().iter().enumerate();
		let written = written.filter(|(i, _)| ! self.droppedComments.contains(i));
		left.extend(written.map(|(_, c)| comment(c)));
		right.extend(read.getComments().iter().map(comment));
		if left == right {
			return Ok(());
		}
		let at = left.iter().zip(&right).position(|(a, b)| a != b);
		let at = at.unwrap_or(left.len().min(right.len()));
		let what = left.get(at).or_else(|| right.get(at));
		let what = what.map_or("", |(label, _)| label.as_str());
		let message = format!("BibTeX cannot say this: {what:?} would be read differently");
		self.diagnostics.push(Diagnostic::new("convert.unfaithful", Severity::Error, message));
		return Err(Failure { diagnostics: self.diagnostics.clone() });
	}
}


/// Finds the first spelling of a name that reads back as `person`.
///
/// The spellings are tried with each accent style.
///
/// # Inputs
/// - `person`: the person to spell.
/// - `collaboration`: whether the name is that of a collaboration.
/// - `texAccents`: whether accented letters are written as TeX commands where they can be.
///
/// # Output
/// Returns the spelling, or `None` if no candidate is one balanced name that reads back as `person`.
fn _findSpelling(person: &Person, collaboration: bool, texAccents: bool) -> Option<String> {
	let target = buildComparable(person);
	let person = &_splitParticle(person.clone());
	let accents: &[Accents] = if texAccents { &[Accents::Braced, Accents::Bare, Accents::Utf8] } else { &[Accents::Utf8] };
	for &accents in accents {
		let style = Style { accents, dashes: false };
		let found = mapPerson(person, |text| encode(text, style, MathContext::default())).map(_protectFamily).and_then(|p| _getSpelling(&p, collaboration)).filter(|text| isBalanced(text) && compress(text) == *text && trimTrailingCommas(text) == text && splitNames(text).len() == 1 && parseName(text, collaboration).is_ok_and(|read| buildComparable(&read) == target));
		if found.is_some() {
			return found;
		}
	}
	return None;
}


// --------------------------------------------------------------------------------------------- //
//
/// Writes as a special character the first letter of a family word that BibTeX would otherwise take for a particle.
///
/// BibTeX takes the case of a word from its first ASCII letter or special character.
/// In `Álvarez Gómez` it skips the `Á`, finds `l`, and reads `Álvarez` as `von`; in `{\'A}lvarez Gómez` it does not.
/// The last word is always part of the family name, so it is left as it is.
///
/// # Inputs
/// - `person`: the person, with its parts as they are to be written.
///
/// # Output
/// Returns the person with the family name protected, or `person` itself if nothing needs it.
fn _protectFamily(person: Person) -> Person {
	let Person::Personal(name) = &person else {
		return person;
	};
	let mut words: Vec<String> = name.getFamily().split(' ').map(str::to_owned).collect();
	let count = words.len();
	for word in words.iter_mut().take(count - 1) {
		let mut chars = word.chars();
		let Some(first) = chars.next() else {
			continue;
		};
		let rest = chars.as_str();
		let lower = rest.chars().find(char::is_ascii_alphabetic).is_some_and(|c| c.is_ascii_lowercase());
		if first.is_ascii() || ! first.is_uppercase() || ! lower {
			continue;
		}
		if let Some(command) = getTexCommand(first) {
			*word = format!("{{{}}}{rest}", command.strip_suffix("{}").unwrap_or(&command));
		}
	}
	let owned = |part: Option<&str>| part.map(str::to_owned);
	return Person::buildPersonal(words.join(" "), owned(name.getGiven()), owned(name.getPrefix()), owned(name.getSuffix())).unwrap_or(person);
}


// --------------------------------------------------------------------------------------------- //
//
/// Braces a name part that holds a comma or the word `and`.
///
/// # Inputs
/// - `part`: one part of a personal name.
///
/// # Output
/// Returns the part, in braces if BibTeX would split it.
fn _braceSplittable(part: &str) -> String {
	let splits = part.contains(',') || part.split_whitespace().any(|word| word.eq_ignore_ascii_case("and"));
	if splits { return format!("{{{part}}}"); } else { return part.to_owned(); }
}


// --------------------------------------------------------------------------------------------- //
//
/// Gets a spelling of a name that BibTeX reads as zettel does.
///
/// [`formatName`] ends a name without a given part in a comma where the family name has several words, or where there is a suffix.
/// BibTeX drops that comma and misreads the name.
/// Several words are joined by `{ }` instead, and an empty group stands for the given name of a suffixed one; [`parseName`] reads both back.
/// An empty given name also follows a single word that would be read as a collaboration.
///
/// A literal name outside a collaboration field is braced even where [`parseName`] would keep it whole without braces, because BibTeX would split it.
///
/// # Inputs
/// - `person`: the person to spell.
/// - `collaboration`: whether the name is that of a collaboration, which is spelt as a single group.
///
/// # Output
/// Returns a candidate spelling, or `None` if [`formatName`] gives none.
/// The caller must check that it reads back.
fn _getSpelling(person: &Person, collaboration: bool) -> Option<String> {
	if ! collaboration && let Person::Literal(name) = person {
		return Some(format!("{{{}}}", name.getStr()));
	}
	let text = formatName(person, collaboration)?;
	let Person::Personal(name) = person else {
		return Some(text);
	};
	if ! text.ends_with(',') {
		return Some(text);
	} else if name.getSuffix().is_some_and(|s| ! s.is_empty()) {
		return Some(format!("{text} {{}}"));
	} else {
		let mut depth = 0_usize;
		let mut joined = name.getPrefix().map_or_else(String::new, |prefix| format!("{prefix} "));
		for c in name.getFamily().chars() {
			match c {
				'{' => depth += 1,
				'}' => depth = depth.saturating_sub(1),
				_ => {}
			}
			if c == ' ' && depth == 0 {
				joined.push_str("{ }");
			} else {
				joined.push(c);
			}
		}
		let isLiteral = matches!(parseName(&joined, collaboration), Ok(Person::Literal(_)));
		return Some(if isLiteral { format!("{joined}, {{}}") } else { joined });
	}
}


/// Builds what a bibliography says, as labelled values in order, with TeX spellings unified.
/// The fields of an edited file keep their places, so their order is then not compared.
/// `replaced` gives the values to take instead of those of the bibliography.
///
/// # Inputs
/// - `bibliography`: the bibliography that holds the strings and the macro definitions.
/// - `entries`: the entries to state, whose positions name their fields in `replaced`.
/// - `undecoded`: the macros that the reader does not TeX-decode, in lower case.
/// - `anyFieldOrder`: whether the fields of each entry are sorted, so that their order is not compared.
/// - `replaced`: the values to take in place of those of the bibliography, by their slot.
///
/// # Output
/// Returns the statements as labels with their values, in order.
fn _buildStatements(bibliography: &Bibliography, entries: &[Entry], undecoded: &HashSet<String>, anyFieldOrder: bool, replaced: impl Fn(&Slot) -> Option<FieldValue>) -> Vec<(String, FieldValue)> {
	let value = |name: &str, value: &FieldValue, decoded: bool| match value {
		FieldValue::Text(text) if decoded => FieldValue::Text(decodeBibtex(text)),
		FieldValue::Names(list) => {
			let people = list.getNames().iter().map(buildComparable);
			NameList::new(people.collect(), list.isTruncated()).into()
		}
		FieldValue::Expression(expression) => {
			let pieces = expression.pieces();
			if let [Piece::Macro(month)] = pieces
				&& name == "month"
				&& monthNames.iter().any(|m| m.eq_ignore_ascii_case(month))
				&& ! bibliography.getStrings().iter().any(|d| d.getName().eq_ignore_ascii_case(month))
			{
				return FieldValue::Text(month.to_ascii_lowercase());
			}
			let mut pieces = pieces.to_vec();
			if decoded {
				decodePieces(&mut pieces);
			}
			pieces.retain(|p| ! matches!(p, Piece::Text(s) if s.is_empty()));
			FieldValue::fromPieces(pieces).unwrap_or_else(|_| value.clone())
		}
		other => other.clone(),
	};
	let mut out = Vec::new();
	for (i, entry) in entries.iter().enumerate() {
		let kind = entry.getEntryType().getStr().to_ascii_lowercase();
		out.push((format!("@{kind}{{{}", entry.getKey()), "".into()));
		let mut fields: Vec<_> = entry
			.getFields()
			.iter()
			.map(|(name, v)| {
				let name = name.to_ascii_lowercase();
				let other = replaced(&Slot::Field(i, name.clone()));
				let v = value(&name, other.as_ref().unwrap_or(v), isTexField(&name));
				return (name, v);
			})
			.collect();
		if anyFieldOrder {
			fields.sort_by(|a, b| a.0.cmp(&b.0));
		}
		out.extend(fields);
	}
	out.extend(bibliography.getStrings().iter().map(|d: &StringDefinition| {
		let decoded = ! undecoded.contains(&d.getName().to_ascii_lowercase());
		let label = format!("@string {}", d.getName());
		let other = replaced(&Slot::Macro(d.getName().to_ascii_lowercase()));
		return (label, value("", other.as_ref().unwrap_or(d.getValue()), decoded));
	}));
	return out;
}


// --------------------------------------------------------------------------------------------- //
//                                             tests                                             //
// --------------------------------------------------------------------------------------------- //


#[cfg(test)]
mod tests {
	use super::*;
	use crate::Profile;
	use crate::{Format, LossPolicy, parse, parseSource, render};


// --------------------------------------------------------------------------------------------- //
//                                             setup                                             //
// --------------------------------------------------------------------------------------------- //


	/// Makes the rendering options of most tests.
	///
	/// # Output
	/// Returns [`RenderOptions::default`] with UTF-8 accents.
	fn makeOptions() -> RenderOptions {
		return RenderOptions { texAccents: Some(false), ..RenderOptions::default() };
	}

	/// Makes the default rendering options, with TeX accents.
	///
	/// # Output
	/// Returns the options with `texAccents` set.
	fn makeAccentedOptions() -> RenderOptions {
		return RenderOptions { texAccents: Some(true), ..makeOptions() };
	}

	/// Reads `text` in `format` with the default options.
	///
	/// # Inputs
	/// - `text`: the bytes to read.
	/// - `format`: the format of `text`.
	///
	/// # Output
	/// Returns the bibliography that was read.
	///
	/// # Panics
	/// Panics if the text does not parse.
	fn readAs(text: &[u8], format: Format) -> Bibliography {
		return parse(text, format, &ParseOptions::default()).unwrap_or_else(|e| panic!("{e}\n{}", String::from_utf8_lossy(text))).value;
	}

	/// Renders `bibliography` in `format`.
	///
	/// # Inputs
	/// - `bibliography`: the model to render.
	/// - `format`: the format to render it in.
	/// - `options`: the rendering options.
	///
	/// # Output
	/// Returns the rendered text.
	///
	/// # Panics
	/// Panics if rendering fails.
	fn writeAs(bibliography: &Bibliography, format: Format, options: &RenderOptions) -> String {
		let out = render(bibliography, format, options).unwrap_or_else(|e| panic!("{e}"));
		return String::from_utf8(out.value).unwrap();
	}

	/// Reads `text` as BibTeX with the default options.
	///
	/// # Inputs
	/// - `text`: the BibTeX text.
	///
	/// # Output
	/// Returns the bibliography that was read.
	fn readBibtex(text: &str) -> Bibliography {
		return readAs(text.as_bytes(), Format::Bibtex);
	}

	/// Renders `bibliography` as BibTeX with the default options.
	///
	/// # Inputs
	/// - `bibliography`: the model to render.
	///
	/// # Output
	/// Returns the canonical BibTeX text.
	fn writeCanonical(bibliography: &Bibliography) -> String {
		return writeAs(bibliography, Format::Bibtex, &makeOptions());
	}

	/// Makes an entry of type `misc` with the given key and fields.
	///
	/// # Inputs
	/// - `key`: the citation key.
	/// - `fields`: the names and values of the fields, in order.
	///
	/// # Output
	/// Returns the entry.
	///
	/// # Panics
	/// Panics if the key or a field is invalid.
	fn makeEntry(key: &str, fields: &[(&str, FieldValue)]) -> Entry {
		let mut entry = Entry::new(CitationKey::new(key).unwrap(), crate::EntryType::new("misc").unwrap());
		for (name, value) in fields {
			entry.add(*name, value.clone()).unwrap();
		}
		return entry;
	}

	/// Makes a bibliography with one `misc` entry, with the key `k`.
	///
	/// # Inputs
	/// - `fields`: the names and values of the entry's fields, in order.
	///
	/// # Output
	/// Returns the bibliography.
	fn makeBibliography(fields: &[(&str, FieldValue)]) -> Bibliography {
		let mut bibliography = Bibliography::new();
		bibliography.push(makeEntry("k", fields));
		return bibliography;
	}

	/// Gets the codes of the diagnostics of a failure.
	///
	/// # Inputs
	/// - `failure`: the failure to inspect.
	///
	/// # Output
	/// Returns the codes, in the order of the diagnostics.
	fn getCodes(failure: &Failure) -> Vec<&'static str> {
		return failure.diagnostics.iter().map(Diagnostic::getCode).collect();
	}

	/// Makes the BibTeX files that the round-trip tests read.
	///
	/// # Output
	/// Returns the files, each with strings, a preamble, a comment, entries, a `crossref`, and awkward values.
	fn makeCorpus() -> Vec<String> {
		return vec![
			"% note\n@string{jn = \"Example Journal\"}\n@preamble{\"\\newcommand{\\x}{y}\" # jn}\n\
				@comment{jabref-meta: x}\n@ARTICLE{a, Title = \"The {CMB} of K{\\\"o}ln\",\n \
				author = {van der Waals, J. D. and {Pierre Auger Collaboration} and Ford, Jr., H. \
				and {\\\"O}zg{\\\"u}r, A. and {\\\"O}rn Berg, M. and others},\n journal = jn # \" B\",\n \
				month = jan, note = {}, pages = {1--2}, title2 = {a_b},\n \
				abstract = {$a_b$ \\& 5\\% \\url{x_y#z} a~b \\ss{}a {\\'E}cole \\'{e}}}\n\
				@misc{child, crossref = {parent}}\n@misc{parent, year = 2026}"
				.to_owned(),
		];
	}


// --------------------------------------------------------------------------------------------- //
//                                        canonical output                                       //
// --------------------------------------------------------------------------------------------- //


	#[test]
	fn theExampleOfTheModelRendersCanonically() {
		let bibliography = readBibtex("% checked by me\n@string{jn = \"Example Journal\"}\n\n@ARTICLE{example2026,\n\
			Title   = \"The {CMB} of K{\\\"o}ln\",\n\
			author  = {van der Waals, Johannes D. and {Pierre Auger Collaboration}},\n\
			journal = jn # \" B\",\n month   = jan,\n note    = {}\n}\n");
		let expected = "@string{jn = \"Example Journal\"}\n\n@article{example2026,\n\
			\ttitle = {The {CMB} of Köln},\n\
			\tauthor = {van der Waals, Johannes D. and {Pierre Auger Collaboration}},\n\
			\tjournal = jn # \" B\",\n\tmonth = jan,\n\tnote = {}\n}\n";
		assert_eq!(writeCanonical(&bibliography), expected);
	}

	/// BibTeX to model to BibTeX to model is stable, and so is the second rendering.
	#[test]
	fn roundTripsAreFixedPoints() {
		for file in makeCorpus() {
			for options in [makeOptions(), makeAccentedOptions()] {
				let first = writeAs(&readBibtex(&file), Format::Bibtex, &options);
				let second = readBibtex(&first);
				assert_eq!(writeAs(&second, Format::Bibtex, &options), first, "{file}");
				assert_eq!(readBibtex(&writeAs(&second, Format::Bibtex, &options)), second);
			}
		}
	}

	#[test]
	fn sixConversionsKeepTheModel() {
		for file in makeCorpus() {
			let start = readBibtex(&writeCanonical(&readBibtex(&file)));
			let json = writeAs(&start, Format::Json, &makeOptions());
			let yaml = writeAs(&start, Format::Yaml, &makeOptions());
			let fromJson = readAs(json.as_bytes(), Format::Json);
			let fromYaml = readAs(yaml.as_bytes(), Format::Yaml);
			assert_eq!(fromJson, start, "{file}");
			assert_eq!(fromYaml, start, "{file}");
			assert_eq!(writeAs(&fromJson, Format::Yaml, &makeOptions()), yaml);
			assert_eq!(writeAs(&fromYaml, Format::Json, &makeOptions()), json);
			assert_eq!(readBibtex(&writeCanonical(&fromJson)), start);
			assert_eq!(readBibtex(&writeCanonical(&fromYaml)), start);
		}
	}

	#[test]
	fn collaborationsAreBracedAndSurviveEveryFormat() {
		let start = readBibtex("@article{k, author = {CMS Collaboration and Doe, Jane}, editor = {The Telescope Array}, translator = {for the IceCube Collaboration}, collaboration = {ATLAS Collaboration}, year = {2024}}");
		let bibtex = writeCanonical(&start);
		for expected in ["author = {{CMS Collaboration} and Doe, Jane}", "editor = {{The Telescope Array}}", "translator = {{for the IceCube Collaboration}}", "collaboration = {ATLAS Collaboration}"] {
			assert!(bibtex.contains(expected), "{expected}\n{bibtex}");
		}
		assert_eq!(readBibtex(&bibtex), start);
		for format in [Format::Json, Format::Jsonl, Format::Yaml] {
			for profile in [Profile::Version1, Profile::ZettelJl2] {
				let options = RenderOptions { profile, ..makeOptions() };
				let text = writeAs(&start, format, &options);
				assert_eq!(readAs(text.as_bytes(), format), start, "{text}");
				if profile == Profile::ZettelJl2 {
					assert!(text.contains("CMS Collaboration") && ! text.contains("{CMS"), "{text}");
				}
			}
		}
	}

	#[test]
	fn sharedNounsSurviveEveryFormat() {
		let start = readBibtex("@article{k, author = {the ATLAS and CMS Collaborations}, collaboration = {LIGO Scientific and Virgo Collaborations}, year = {2024}}");
		let bibtex = writeCanonical(&start);
		for expected in ["author = {{ATLAS Collaboration} and {CMS Collaboration}}", "collaboration = {LIGO Scientific Collaboration and Virgo Collaboration}"] {
			assert!(bibtex.contains(expected), "{expected}\n{bibtex}");
		}
		assert_eq!(readBibtex(&bibtex), start);
		for format in [Format::Json, Format::Jsonl, Format::Yaml] {
			for profile in [Profile::Version1, Profile::ZettelJl2] {
				let options = RenderOptions { profile, ..makeOptions() };
				let text = writeAs(&start, format, &options);
				assert_eq!(readAs(text.as_bytes(), format), start, "{text}");
			}
		}
	}

	#[test]
	fn capitalsOfCollaborationsSurviveEveryFormat() {
		let start = readBibtex("@article{k, author = {The LIGO Scientific Collaboration, the VIRGO Collaboration, and the KAGRA Collaboration}, editor = {LHCb and the eROSITA Collaborations}, collaboration = {LIGO Scientific Collaboration, Virgo Collaboration}, year = {2024}}");
		let bibtex = writeCanonical(&start);
		for expected in ["author = {{LIGO Scientific Collaboration} and {VIRGO Collaboration} and {KAGRA Collaboration}}", "editor = {{LHCb Collaboration} and {eROSITA Collaboration}}", "collaboration = {LIGO Scientific Collaboration and Virgo Collaboration}"] {
			assert!(bibtex.contains(expected), "{expected}\n{bibtex}");
		}
		assert_eq!(readBibtex(&bibtex), start);
		for format in [Format::Json, Format::Jsonl, Format::Yaml] {
			for profile in [Profile::Version1, Profile::ZettelJl2] {
				let options = RenderOptions { profile, ..makeOptions() };
				let text = writeAs(&start, format, &options);
				assert_eq!(readAs(text.as_bytes(), format), start, "{text}");
			}
		}
	}

	#[test]
	fn literalNamesThatWouldBeRewrittenAreBraced() {
		for names in [["The A Collaboration", "The B Collaboration"], ["A Collaboration, B Collaboration", "C Collaboration"]] {
			for field in ["author", "collaboration"] {
				let people = names.map(|name| Person::buildLiteral(name).unwrap());
				let start = makeBibliography(&[(field, NameList::new(people.to_vec(), false).into())]);
				let bibtex = writeCanonical(&start);
				assert_eq!(readBibtex(&bibtex), start, "{bibtex}");
				let options = RenderOptions { profile: Profile::ZettelJl2, ..makeOptions() };
				let json = writeAs(&start, Format::Json, &options);
				assert_eq!(readAs(json.as_bytes(), Format::Json), start, "{json}");
			}
		}
	}

	#[test]
	fn pluralNamesAreBracedWhereTheirNounWouldBeShared() {
		for field in ["author", "collaboration"] {
			let names = ["ATLAS", "CMS Collaborations"].map(|name| Person::buildLiteral(name).unwrap());
			let start = makeBibliography(&[(field, NameList::new(names.to_vec(), false).into())]);
			let bibtex = writeCanonical(&start);
			assert!(bibtex.contains("{CMS Collaborations}"), "{bibtex}");
			assert_eq!(readBibtex(&bibtex), start, "{bibtex}");
			let options = RenderOptions { profile: Profile::ZettelJl2, ..makeOptions() };
			let json = writeAs(&start, Format::Json, &options);
			assert_eq!(readAs(json.as_bytes(), Format::Json), start, "{json}");
		}
	}

	#[test]
	fn personsNamedAsCollaborationsAreWrittenWithoutLoss() {
		for family in ["Virgo", "Smith Group"] {
			let person = Person::buildPersonal(family, None, None, None).unwrap();
			let start = makeBibliography(&[("author", NameList::new(vec![person], false).into())]);
			assert_eq!(readBibtex(&writeCanonical(&start)), start, "{family}");
		}
	}

	#[test]
	fn escapesOnlyWhereNeeded() {
		let title = r"a & b \& c 5% #1 x_y $p_1$ \url{a_b} a~b Köln – \\& {$_$}";
		let out = writeCanonical(&makeBibliography(&[("title", title.into())]));
		let expected = r"a \& b \& c 5\% \#1 x\_y $p_1$ \url{a_b} a~b Köln -- \\\& {$_$}";
		assert!(out.contains(&format!("title = {{{expected}}}")), "{out}");
		let out = writeCanonical(&makeBibliography(&[("url", "a_b&c%#--".into())]));
		assert!(out.contains("url = {a_b&c%#--}"), "{out}");
	}

	#[test]
	fn accentsAreWrittenAsTexCommands() {
		let bibliography = makeBibliography(&[("title", "Über Šarčević é É ß ~ “x” α".into())]);
		let out = writeAs(&bibliography, Format::Bibtex, &makeAccentedOptions());
		let expected = r#"{\"U}ber {\v{S}}ar{\v{c}}evi{\'c} {\'e} {\'E} {\ss} ~ “x” α"#;
		assert!(out.contains(expected), "{out}");
		let back = readBibtex(&out);
		assert_eq!(back, bibliography);
	}

	/// The spellings were checked with BibTeX 0.99e (TeX Live 2026).
	#[test]
	fn namesThatBibtexWouldMisreadAreRespelt() {
		let person = |family: &str, prefix: Option<&str>, suffix: Option<&str>| {
			let owned = |p: Option<&str>| p.map(str::to_owned);
			return Person::buildPersonal(family, None, owned(prefix), owned(suffix)).unwrap();
		};
		for (person, expected) in [(person("Van Beethoven", None, None), "Van{ }Beethoven"), (person("Ford", None, Some("III")), "Ford, III, {}"), (person("Örn Berg", None, None), r#"{\"O}rn{ }Berg"#)] {
			let names: FieldValue = NameList::new(vec![person], false).into();
			let bibliography = makeBibliography(&[("author", names)]);
			let out = writeCanonical(&bibliography);
			assert!(out.contains(&format!("author = {{{expected}}}")), "{out}");
			assert_eq!(readBibtex(&out), bibliography);
		}
	}

	/// BibTeX takes the case of `{\'A}` as that of its letter, and changes it only as it would change the letter.
	#[test]
	fn everyAccentedLetterIsASpecialCharacter() {
		let bibliography = makeBibliography(&[("title", "{LHC} École: Ångström, Østgård, éé".into())]);
		let out = writeAs(&bibliography, Format::Bibtex, &makeAccentedOptions());
		let expected = r#"{LHC} {\'E}cole: {\AA}ngstr{\"o}m, {\O}stg{\aa}rd, {\'e}{\'e}"#;
		assert!(out.contains(&format!("title = {{{expected}}}")), "{out}");
		assert_eq!(readBibtex(&out), bibliography);
	}

	/// Checked with BibTeX 0.99e: in `Álvarez Gómez, María` it reads `Álvarez` as `von`.
	#[test]
	fn familyWordsKeepTheirCapitalForBibtex() {
		let bibliography = readBibtex("@misc{k, author = {Álvarez Gómez, María and Østby Deglum, Anna and Gómez Álvarez, José}}");
		for (options, expected) in [(makeOptions(), r"{\'A}lvarez Gómez, María and {\O}stby Deglum, Anna and Gómez Álvarez, José"), (makeAccentedOptions(), r"{\'A}lvarez G{\'o}mez, Mar{\'i}a and {\O}stby Deglum, Anna and G{\'o}mez {\'A}lvarez, Jos{\'e}")] {
			let out = writeAs(&bibliography, Format::Bibtex, &options);
			assert!(out.contains(&format!("author = {{{expected}}}")), "{out}");
			assert_eq!(readBibtex(&out), bibliography);
		}
	}

	/// Crossref and DataCite give the particle as a part of the family name.
	#[test]
	fn particlesInTheFamilyNameAreNoLoss() {
		let people = [("de Gouvêa", "André"), ("van der Waals", "Johannes")].map(|(family, given)| Person::buildPersonal(family, Some(given.to_owned()), None, None).unwrap());
		let out = writeCanonical(&makeBibliography(&[("author", NameList::new(people.to_vec(), false).into())]));
		assert!(out.contains("author = {de Gouvêa, André and van der Waals, Johannes}"), "{out}");
		assert_eq!(writeCanonical(&readBibtex(&out)), out);
	}

	#[test]
	fn aLossyNameStillKeepsItsParts() {
		let person = Person::buildPersonal("Jones, Smith", Some("A, B".to_owned()), None, None).unwrap();
		let bibliography = makeBibliography(&[("author", NameList::new(vec![person], false).into())]);
		let failure = render(&bibliography, Format::Bibtex, &makeOptions()).unwrap_err();
		assert_eq!(getCodes(&failure), ["convert.lossName"]);
		let out = writeAs(&bibliography, Format::Bibtex, &makeAllowingOptions("convert.lossName"));
		assert!(out.contains("author = {{Jones, Smith}, {A, B}}"), "{out}");
	}

	#[test]
	fn droppedBracesLeaveNoDoubleSpaces() {
		for title in ["A } b { c", "a } $b$", "x \\{ y"] {
			let bibliography = makeBibliography(&[("title", title.into())]);
			let out = writeAs(&bibliography, Format::Bibtex, &makeAllowingOptions("convert.lossBraces"));
			assert!(! out.contains("  "), "{out}");
			readBibtex(&out);
		}
	}

	#[test]
	fn monthsAndMacrosAreWrittenFaithfully() {
		let text = "@string{jan = \"x\"}\n@misc{a, month = jan, note = {jan}}";
		let out = writeCanonical(&readBibtex(text));
		assert!(out.contains("month = jan") && readBibtex(&out) == readBibtex(text), "{out}");
		let mut defined = readBibtex("@string{jan = \"x\"}");
		defined.push(makeEntry("k", &[("month", "jan".into())]));
		assert!(writeCanonical(&defined).contains("month = {jan}"));
		assert!(writeCanonical(&makeBibliography(&[("month", "Jan".into())])).contains("month = {Jan}"));

		let expand = RenderOptions { macros: MacroMode::Expand, ..makeOptions() };
		let source = readBibtex("@string{a = \"Doe, J.\"}\n@misc{k, author = a, title = a # \" &\"}");
		let out = writeAs(&source, Format::Bibtex, &expand);
		assert_eq!(out, "@misc{k,\n\tauthor = {Doe, J.},\n\ttitle = {Doe, J. \\&}\n}\n");
	}

	#[test]
	fn parentsFollowChildren() {
		let text = "@misc{p, year = 1}\n@misc{x,}\n@misc{c, crossref = {P}}";
		let keys: Vec<_> = readBibtex(&writeCanonical(&readBibtex(text))).getEntries().iter().map(|e| e.getKey().to_string()).collect();
		assert_eq!(keys, ["x", "c", "p"]);
	}


// --------------------------------------------------------------------------------------------- //
//                                             losses                                            //
// --------------------------------------------------------------------------------------------- //


	#[test]
	fn lossesBlockUnlessAllowed() {
		let allow = RenderOptions { allowLoss: LossPolicy::AllowAll, ..makeOptions() };
		for (value, code) in [(r"a} b", "convert.lossBraces"), (r"set \{x", "convert.lossBraces"), ("a\n\nb", "convert.lossWhitespace"), (" a", "convert.lossWhitespace")] {
			for field in ["title", "url"] {
				let bibliography = makeBibliography(&[(field, value.into())]);
				let failure = render(&bibliography, Format::Bibtex, &makeOptions()).unwrap_err();
				assert_eq!(getCodes(&failure), [code], "{value:?}");
				let out = writeAs(&bibliography, Format::Bibtex, &allow);
				readBibtex(&out);
			}
		}
		let mut bibliography = Bibliography::new();
		bibliography.getCommentsMut().push("} {".to_owned());
		let failure = render(&bibliography, Format::Bibtex, &makeOptions()).unwrap_err();
		assert_eq!(getCodes(&failure), ["convert.lossComments"]);

		let mut extended = makeBibliography(&[]);
		extended.getExtensionsMut().insert("a".into(), 1.into());
		let failure = render(&extended, Format::Bibtex, &makeOptions()).unwrap_err();
		assert_eq!(getCodes(&failure), ["convert.lossExtensions"]);
	}

	/// Nothing that would read back differently is written.
	#[test]
	fn whatBibtexCannotSayIsRefused() {
		// A definition that uses a month before the month is redefined.
		let mut bibliography = Bibliography::new();
		for (name, value) in [("x", FieldValue::fromPieces(vec![Piece::Macro("jan".into())]).unwrap()), ("jan", "J".into())] {
			let definition = StringDefinition::new(name, value).unwrap();
			bibliography.pushString(definition).unwrap();
		}
		let failure = render(&bibliography, Format::Bibtex, &makeOptions()).unwrap_err();
		assert_eq!(getCodes(&failure), ["convert.unfaithful"]);
	}

	/// Makes the default options, with the loss `code` allowed.
	///
	/// # Inputs
	/// - `code`: the code of the loss to allow.
	///
	/// # Output
	/// Returns the options.
	fn makeAllowingOptions(code: &str) -> RenderOptions {
		return RenderOptions { allowLoss: LossPolicy::Allow([code.to_owned()].into()), ..makeOptions() };
	}

	/// Makes a value that is the macro `name`.
	///
	/// # Inputs
	/// - `name`: the name of the macro.
	///
	/// # Output
	/// Returns the value.
	fn makeMacroReference(name: &str) -> FieldValue {
		return FieldValue::fromPieces(vec![Piece::Macro(name.into())]).unwrap();
	}

	/// Adds the `@string` definition `name` to `bibliography`.
	///
	/// # Inputs
	/// - `bibliography`: the bibliography to add to.
	/// - `name`: the name of the macro.
	/// - `value`: the value of the macro.
	fn addDefinition(bibliography: &mut Bibliography, name: &str, value: FieldValue) {
		let definition = StringDefinition::new(name, value).unwrap();
		bibliography.pushString(definition).unwrap();
	}

	#[test]
	fn anAllowedLossDoesNotDisableTheReadBack() {
		let mut bibliography = Bibliography::new();
		addDefinition(&mut bibliography, "x", makeMacroReference("jan"));
		addDefinition(&mut bibliography, "jan", "J".into());
		bibliography.getExtensionsMut().insert("a".into(), 1.into());
		let allow = makeAllowingOptions("convert.lossExtensions");
		let failure = render(&bibliography, Format::Bibtex, &allow).unwrap_err();
		assert!(getCodes(&failure).contains(&"convert.unfaithful"));

		let text = "@string{j=\"x\"}\n@misc{a, t = j}\n@string{j=\"y\"}\n@misc{b, t = j}";
		let document = parseSource(text.as_bytes()).unwrap();
		let lowered = document.lower(&ParseOptions::default()).unwrap().value;
		let mut new = makeEntry("c", &[]);
		new.getExtensionsMut().insert("a".into(), 1.into());
		let edits = [Edit::SetField { entry: 1, name: "u".into(), value: makeMacroReference("j") }, Edit::Append(new)];
		let failure = document.edit(&lowered, &edits, &allow).unwrap_err();
		assert!(getCodes(&failure).contains(&"convert.unfaithful"));

		// A lost value does not excuse the rest.
		let mut bibliography = makeBibliography(&[("title", "a  b".into())]);
		addDefinition(&mut bibliography, "x", makeMacroReference("jan"));
		addDefinition(&mut bibliography, "jan", "J".into());
		let allow = makeAllowingOptions("convert.lossWhitespace");
		let failure = render(&bibliography, Format::Bibtex, &allow).unwrap_err();
		assert!(getCodes(&failure).contains(&"convert.unfaithful"));

		// Losses of every kind, each compared after it.
		let mut bibliography = makeBibliography(&[("title", " a}  b ".into()), ("note", makeMacroReference("x"))]);
		addDefinition(&mut bibliography, "x", " c} ".into());
		bibliography.pushPreamble("d}").unwrap();
		bibliography.getCommentsMut().push("} {".to_owned());
		bibliography.getCommentsMut().push("kept".to_owned());
		let allow = RenderOptions { allowLoss: LossPolicy::AllowAll, ..makeOptions() };
		writeAs(&bibliography, Format::Bibtex, &allow);
	}


// --------------------------------------------------------------------------------------------- //
//                                          math and TeX                                         //
// --------------------------------------------------------------------------------------------- //


	#[test]
	fn everyMathDelimiterIsMathToReaderAndWriter() {
		for title in [r"$$50 \% x$$", r"\(50 \% x\)", r"\[50 \& x\]", r"\cite{a_b} \doi{10.1/a_b%c} \label{a--b} \ref*{x_#}"] {
			let source = readBibtex(&format!("@misc{{k, title = {{{title}}}}}"));
			assert_eq!(source.getEntries()[0].get("title"), Some(&title.into()));
			let out = writeCanonical(&source);
			assert!(out.contains(&format!("title = {{{title}}}")), "{out}");
		}
		let out = writeCanonical(&makeBibliography(&[("title", r"\cite[a & b]{c_d} e_f".into())]));
		assert!(out.contains(r"\cite[a \& b]{c_d} e\_f"), "{out}");
	}

	#[test]
	fn anUnmatchedDelimiterIsOrdinaryText() {
		for (title, written) in [(r"\( 5 & more", r"\( 5 \& more"), (r"\[ 5 # more", r"\[ 5 \# more"), (r"{\( a_b} \)", r"{\( a\_b} \)")] {
			let source = readBibtex(&format!("@misc{{k, title = {{{title}}}}}"));
			let out = writeCanonical(&source);
			assert!(out.contains(&format!("title = {{{written}}}")), "{out}");
			assert_eq!(readBibtex(&out).getEntries(), source.getEntries());
		}
	}

	#[test]
	fn aLoneDollarIsNeverSilent() {
		for (title, written) in [(r"costs $5 & more", r"costs \$5 \& more"), (r"$$ 5 % $x_1$", r"\$\$ 5 \% $x_1$"), (r"{a $} b_c $d_e$", r"{a \$} b\_c $d_e$")] {
			let source = makeBibliography(&[("title", title.into())]);
			let failure = render(&source, Format::Bibtex, &makeOptions()).unwrap_err();
			assert_eq!(getCodes(&failure), ["convert.lossText"]);
			let out = writeAs(&source, Format::Bibtex, &makeAllowingOptions("convert.lossText"));
			assert!(out.contains(&format!("title = {{{written}}}")), "{out}");
		}
		let source = readBibtex("@misc{k, author = {Doe, A$}}");
		let failure = render(&source, Format::Bibtex, &makeOptions()).unwrap_err();
		assert_eq!(getCodes(&failure), ["convert.lossText"]);
		let out = writeAs(&source, Format::Bibtex, &makeAllowingOptions("convert.lossText"));
		assert!(out.contains(r"A\$"), "{out}");
		// Verbatim fields and arguments are not TeX text.
		let out = writeCanonical(&makeBibliography(&[("url", "a$b".into()), ("title", r"\url{a$b}".into())]));
		assert!(out.contains("{a$b}") && out.contains(r"\url{a$b}"), "{out}");
	}

	#[test]
	fn mathRunsAcrossPiecesForReaderAndWriter() {
		let text = "@misc{k, title = \"a_b $x--\" # jan # \" \\& y_1$ c--d\"}";
		let source = readBibtex(text);
		let pieces = vec![Piece::Text("a_b $x--".into()), Piece::Macro("jan".into()), Piece::Text(r" \& y_1$ c–d".into())];
		let value = FieldValue::fromPieces(pieces).unwrap();
		assert_eq!(source.getEntries()[0].get("title"), Some(&value));
		let out = writeCanonical(&source);
		let written = r#"title = "a\_b $x--" # jan # " \& y_1$ c--d""#;
		assert!(out.contains(written), "{out}");
		assert_eq!(readBibtex(&out).getEntries(), source.getEntries());
	}


// --------------------------------------------------------------------------------------------- //
//                              names, expansion, and syntax errors                              //
// --------------------------------------------------------------------------------------------- //


	#[test]
	fn trailingCommasAreDroppedFromBibtexNames() {
		let text = "@misc{k, author = {Doe, Jane, and Roe, Richard}, editor = {Jane Doe,}}";
		let parsed = parse(text.as_bytes(), Format::Bibtex, &ParseOptions::default()).unwrap();
		let dropped = parsed.diagnostics.iter();
		let dropped = dropped.filter(|d| d.getCode() == "name.trailingComma");
		assert_eq!(dropped.count(), 2);
		let out = writeCanonical(&parsed.value);
		assert!(out.contains("author = {Doe, Jane and Roe, Richard}"), "{out}");
		assert!(out.contains("editor = {Doe, Jane}"), "{out}");
	}

	#[test]
	fn expansionCompressesWhiteSpaceAsBibtexDoes() {
		let source = readBibtex("@string{a=\"x \"}\n@misc{k, title = a # \" y\", note = a, author = a}");
		let expand = RenderOptions { macros: MacroMode::Expand, ..makeOptions() };
		assert_eq!(writeAs(&source, Format::Bibtex, &expand), "@misc{k,\n\ttitle = {x y},\n\tnote = {x},\n\tauthor = {x}\n}\n");
	}

	#[test]
	fn expansionIsBoundedOverAllValues() {
		let mut bibliography = Bibliography::new();
		addDefinition(&mut bibliography, "a", "x".repeat(1 << 23).into());
		for i in 0 .. 9 {
			bibliography.push(makeEntry(&format!("k{i}"), &[("note", makeMacroReference("a"))]));
		}
		let expand = RenderOptions { macros: MacroMode::Expand, ..makeOptions() };
		for format in [Format::Bibtex, Format::Json, Format::Yaml] {
			let failure = render(&bibliography, format, &expand).unwrap_err();
			assert_eq!(getCodes(&failure), ["bibtex.expansionLimit"], "{format:?}");
		}
	}

	#[test]
	fn tooManySyntaxErrorsLoseNothingUnnoticed() {
		let text = format!("{}@misc{{late,}}", "@ \n".repeat(1000));
		for permissive in [false, true] {
			let options = ParseOptions { permissive, ..ParseOptions::default() };
			let failure = parse(text.as_bytes(), Format::Bibtex, &options).unwrap_err();
			assert!(getCodes(&failure).contains(&"bibtex.tooManyErrors"));
		}
		// With nothing left to read, nothing is lost.
		let options = ParseOptions { permissive: true, ..ParseOptions::default() };
		parse("@ \n".repeat(1000).as_bytes(), Format::Bibtex, &options).unwrap();
	}


// --------------------------------------------------------------------------------------------- //
//                                          reformatting                                         //
// --------------------------------------------------------------------------------------------- //


	/// Reformats `text`, and checks that reformatting the result changes nothing.
	///
	/// # Inputs
	/// - `text`: the BibTeX text to reformat.
	/// - `parse`: the options for reading `text`.
	/// - `options`: the rendering options.
	///
	/// # Output
	/// Returns the reformatted text.
	///
	/// # Panics
	/// Panics if the result is not stable, or if free text was lost.
	fn checkFormatting(text: &str, parse: &ParseOptions, options: &RenderOptions) -> String {
		let done = reformat(text.as_bytes(), parse, options).unwrap_or_else(|e| panic!("{e}"));
		let out = String::from_utf8(done.value).unwrap();
		assert!(! done.diagnostics.iter().any(|d| d.getCode() == "bibtex.lossFreeText"));
		let again = reformat(out.as_bytes(), parse, options).unwrap();
		assert_eq!(String::from_utf8(again.value).unwrap(), out, "{text:?}");
		return out;
	}

	/// Reformats `text` with the default options, as [`checkFormatting`] does.
	///
	/// # Inputs
	/// - `text`: the BibTeX text to reformat.
	///
	/// # Output
	/// Returns the reformatted text.
	fn formatByDefault(text: &str) -> String {
		return checkFormatting(text, &ParseOptions::default(), &makeOptions());
	}

	#[test]
	fn formattingKeepsTextAndOrder() {
		let text = "\u{feff}\r\n% header\r\n%  second\r\n\r\n\r\n@Misc(b, Title = \"B\") % why\r\n\
			% above a\r\n@misc{a,}\r\n@comment {jabref}\r\n  indented\r\n\r\n\
			@string{j = {J}}\r\n@STRING{k = j}\r\n@preamble{\"p\"}\r\n@comment a remark\r\n\r\n";
		let expected = "% header\n%  second\n\n@misc{b,\n\ttitle = {B}\n} % why\n% above a\n\
			@misc{a,\n}\n\n@comment{jabref}\n  indented\n\n@string{j = \"J\"}\n\
			@string{k = j}\n\n@preamble{\"p\"}\n@comment a remark\n";
		assert_eq!(formatByDefault(text), expected);
		assert_eq!(formatByDefault(""), "");
		assert_eq!(formatByDefault(" \n% only\n\n"), "% only\n");
		assert_eq!(formatByDefault("% @misc{x,}\n"), "% @misc{x,\n}\n");
	}

	/// Without free text, and in the order that `render` gives, the two agree.
	#[test]
	fn formattingTheCorpusKeepsTheModel() {
		for file in makeCorpus() {
			for options in [makeOptions(), makeAccentedOptions()] {
				let out = checkFormatting(&file, &ParseOptions::default(), &options);
				let render = writeAs(&readBibtex(&file), Format::Bibtex, &options);
				assert_eq!(readBibtex(&out), readBibtex(&render));
				assert_eq!(checkFormatting(&render, &ParseOptions::default(), &options), render);
			}
		}
	}

	#[test]
	fn formattingMovesAParentWithItsText() {
		let text = "% the volume\n@book{p, title = {P}} % end\n\n% kept here\n\n\
			@misc{c, crossref = {p}}\n\n@comment{last}\n";
		let expected = "% kept here\n\n@misc{c,\n\tcrossref = {p}\n}\n% the volume\n\
			@book{p,\n\ttitle = {P}\n} % end\n\n@comment{last}\n";
		assert_eq!(formatByDefault(text), expected);
		// In a cycle, and with a comment on the line of an entry that stays.
		formatByDefault("@misc{a, crossref = {b}} % a\n@misc{b, crossref = {a}}\n@misc{c,} % c\n");
	}

	#[test]
	fn formattingHandlesMacros() {
		let text = "@misc{a, month = jan}\n@string{jan = \"x\"}\n@misc{b, month = jan}\n";
		let out = formatByDefault(text);
		assert_eq!(readBibtex(&out), readBibtex(text));
		let text = "@string{j = \"J\"}\n% note\n@misc{a, journal = j}\n";
		let expand = RenderOptions { macros: MacroMode::Expand, ..makeOptions() };
		let out = checkFormatting(text, &ParseOptions::default(), &expand);
		assert_eq!(out, "% note\n@misc{a,\n\tjournal = {J}\n}\n");
	}

	#[test]
	fn formattingKeepsWhatCouldNotBeParsed() {
		let permissive = ParseOptions { permissive: true, ..ParseOptions::default() };
		let text = "@misc{a,}\n\n@misc{bad, x = }\n\n@misc{b,}\n";
		let out = checkFormatting(text, &permissive, &makeOptions());
		assert_eq!(out, "@misc{a,\n}\n\n@misc{bad, x = }\n\n@misc{b,\n}\n");
		assert!(reformat(text.as_bytes(), &ParseOptions::default(), &makeOptions()).is_err());
	}


// --------------------------------------------------------------------------------------------- //
//                                   source-preserving editing                                   //
// --------------------------------------------------------------------------------------------- //


	#[test]
	fn aForeignLoweringIsRefused() {
		let long = parseSource(b"@misc{a, t = {1}}\n@misc{b, t = {2}, u = {3}}").unwrap();
		let lowered = long.lower(&ParseOptions::default()).unwrap().value;
		for other in ["@misc{a, t = {1}}", "", "@misc{c, t = {1}}\n@misc{b, t = {2}, u = {3}}"] {
			let document = parseSource(other.as_bytes()).unwrap();
			let edits = [makeSetEdit(1, "t", "x")];
			let failure = document.edit(&lowered, &edits, &makeOptions()).unwrap_err();
			assert_eq!(getCodes(&failure), ["bibtex.editTarget"], "{other:?}");
		}
		let mut changed = lowered.clone();
		changed.bibliography.getEntriesMut().pop();
		let failure = long.edit(&changed, &[makeSetEdit(0, "t", "x")], &makeOptions()).unwrap_err();
		assert_eq!(getCodes(&failure), ["bibtex.editTarget"]);
	}

	/// Edits the BibTeX `text` with the default options.
	///
	/// # Inputs
	/// - `text`: the BibTeX text to edit.
	/// - `edits`: the changes to make.
	///
	/// # Output
	/// Returns the edited text.
	///
	/// # Errors
	/// Returns [`Failure`] if the edit fails.
	///
	/// # Panics
	/// Panics if `text` does not parse.
	fn editText(text: &str, edits: &[Edit]) -> Result<String, Failure> {
		let document = parseSource(text.as_bytes()).unwrap();
		let lowered = document.lower(&ParseOptions::default()).unwrap().value;
		let out = document.edit(&lowered, edits, &makeOptions())?;
		return Ok(String::from_utf8(out.value).unwrap());
	}

	/// Makes an edit that sets a text field.
	///
	/// # Inputs
	/// - `entry`: the position of the entry.
	/// - `name`: the name of the field.
	/// - `value`: the text of the field.
	///
	/// # Output
	/// Returns the [`Edit::SetField`].
	fn makeSetEdit(entry: usize, name: &str, value: &str) -> Edit {
		return Edit::SetField { entry, name: name.to_owned(), value: value.into() };
	}

	/// Makes an edit that removes a field.
	///
	/// # Inputs
	/// - `entry`: the position of the entry.
	/// - `name`: the name of the field.
	///
	/// # Output
	/// Returns the [`Edit::RemoveField`].
	fn makeRemoveEdit(entry: usize, name: &str) -> Edit {
		return Edit::RemoveField { entry, name: name.to_owned() };
	}

	#[test]
	fn noEditChangesNoByte() {
		for file in makeCorpus() {
			let file = format!("\u{feff}{}", file.replace('\n', "\r\n"));
			assert_eq!(editText(&file, &[]).unwrap(), file);
			// Setting a value to what it is changes nothing either.
			let lowered = parseSource(file.as_bytes()).unwrap().lower(&ParseOptions::default()).unwrap().value;
			let same: Vec<Edit> = lowered.bibliography.getEntries().iter().enumerate().flat_map(|(entry, e)| e.getFields().iter().map(move |(name, value)| Edit::SetField { entry, name: name.to_owned(), value: value.clone() })).collect();
			assert_eq!(editText(&file, &same).unwrap(), file);
		}
	}

	/// A file with CRLF line endings, a comment, two entries and a blank line, for the edit tests.
	const sampleFile: &str = "% mine\r\n@ARTICLE{a,\r\n    Title   = \"Old\",\r\n    year    = 2025\r\n}\r\n\
		\r\n% theirs\r\n@misc(b, note={n})\r\n";

	#[test]
	fn editsRewriteOnlyTheirNodes() {
		let out = editText(sampleFile, &[makeSetEdit(0, "title", "R&D")]).unwrap();
		assert_eq!(out, sampleFile.replace("\"Old\"", "{R\\&D}"));

		let out = editText(sampleFile, &[makeSetEdit(0, "volume", "3")]).unwrap();
		assert_eq!(out, sampleFile.replace("2025", "2025,\r\n    volume = {3}"));

		let out = editText(sampleFile, &[makeRemoveEdit(0, "year"), makeSetEdit(0, "doi", "x")]).unwrap();
		assert_eq!(out, sampleFile.replace("year    = 2025", "doi = {x}"));

		let out = editText(sampleFile, &[makeRemoveEdit(0, "title")]).unwrap();
		assert_eq!(out, sampleFile.replace("\r\n    Title   = \"Old\",", ""));

		let out = editText(sampleFile, &[makeSetEdit(1, "year", "1")]).unwrap();
		assert_eq!(out, sampleFile.replace("note={n}", "note={n} year = {1}").replace("{n} year", "{n}, year"));

		let key = CitationKey::new("c").unwrap();
		let out = editText(sampleFile, &[Edit::SetKey { entry: 1, key }]).unwrap();
		assert_eq!(out, sampleFile.replace("misc(b", "misc(c"));

		let out = editText(sampleFile, &[Edit::Remove { entry: 0 }]).unwrap();
		let start = sampleFile.find('@').unwrap();
		let end = sampleFile.find("\r\n\r\n%").unwrap();
		assert_eq!(out, format!("{}{}", &sampleFile[..start], &sampleFile[end..]));

		let new = makeEntry("d", &[("title", "T".into())]);
		let out = editText(sampleFile, &[Edit::Append(new)]).unwrap();
		assert_eq!(out, format!("{sampleFile}\r\n@misc{{d,\r\n\ttitle = {{T}}\r\n}}\r\n"));

		let empty = "@misc{a}\n@misc{b,}";
		let out = editText(empty, &[makeSetEdit(0, "year", "1"), makeSetEdit(1, "year", "2")]).unwrap();
		assert_eq!(out, "@misc{a,\n\tyear = {1}}\n@misc{b,\n\tyear = {2}}");

		assert!(editText(sampleFile, &[makeRemoveEdit(0, "nothing")]).is_err());
		assert!(editText(sampleFile, &[makeSetEdit(7, "year", "1")]).is_err());
	}

	#[test]
	fn editsUseTheNamesOfTheFile() {
		let text = "@string{j=\"x\"}\n@misc{a, t = j}\n@string{j=\"y\"}\n@misc{b, t = j}";
		let value = |name: &str| FieldValue::fromPieces(vec![Piece::Macro(name.into())]).unwrap();
		let change = |entry, name: &str| Edit::SetField { entry, name: "u".into(), value: value(name) };
		let out = editText(text, &[change(1, "j_2")]).unwrap();
		assert_eq!(out, text.replace("@misc{b, t = j}", "@misc{b, t = j, u = j}"));
		// The first `j` cannot be referred to below the second.
		let failure = editText(text, &[change(1, "j")]).unwrap_err();
		assert_eq!(getCodes(&failure), ["convert.unfaithful"]);
	}

	/// A line break `\\` takes no argument, so a letter after it is still a special character.
	#[test]
	fn aLineBreakDoesNotTakeTheNextLetter() {
		let bibliography = readAs(r"@misc{k, title = {a\\\'I b\\\c{C} c\\{\'i} d\\ \c c}}".as_bytes(), Format::Bibtex);
		let out = writeAs(&bibliography, Format::Bibtex, &makeAccentedOptions());
		assert!(out.contains(r"title = {a\\{\'I} b\\{\c{C}} c\\{\'i} d\\ {\c{c}}}"), "{out}");
		assert_eq!(readAs(out.as_bytes(), Format::Bibtex), bibliography);
	}

	/// Accents and backslashes mean the same after every conversion, and writing twice gives the same text.
	#[test]
	fn accentsAndBackslashesSurviveEveryFormat() {
		let source = r#"@article{a,
	author = {Mart\'{\i}nez, Jos\'e and {\c{C}}elik, Fran\c{c}ois and {\'I}{\~n}iguez, {\'I}. and Gar\c con, \c C. and Gon{\c c}alves, Jo{\~a}o and de la Pe\~na, \'{I}rio},
	title = {{\'I}ndice de a\c{c}\~a\'{\i} \& 50\% \# a\_b \\ \$5 \{x\} $\'i\,\\ x_1$ \emph{\c{c}} \textbackslash{}},
	journal = "Ci\^encia e A\c{c}\~ao",
	url = {http://example.org/a\_b\'i},
	file = {C:\dir\'i}
}"#;
		let bibliography = readAs(source.as_bytes(), Format::Bibtex);
		for options in [makeOptions(), makeAccentedOptions()] {
			for format in [Format::Bibtex, Format::Json, Format::Yaml] {
				let out = writeAs(&bibliography, format, &options);
				let again = readAs(out.as_bytes(), format);
				assert_eq!(again, bibliography, "{out}");
				assert_eq!(writeAs(&again, format, &options), out);
			}
		}
		let out = writeAs(&bibliography, Format::Bibtex, &makeAccentedOptions());
		assert!(out.is_ascii(), "{out}");
		assert!(out.contains(r"file = {C:\dir\'i}"), "{out}");
		assert!(out.contains(r"url = {http://example.org/a\_b\'i}"), "{out}");
	}

	/// Double braces, line breaks, ties, and typed letters next to TeX accents mean the same after every conversion.
	#[test]
	fn bracesTiesAndMixedAccentsSurviveEveryFormat() {
		let source = r#"@article{a,
	author = {{{\c{C}}elik}, {{\'I}}nes and Mu{\~n}oz,~Jos{\'e} and ~van~der~Waals, J.~D.~ and Gonçalves, Jo\~ao and {{Pierre Auger}}},
	title = {{{Pb}}--{{Pb}} {{\"O}zg{\"u}r} Fig.~1 a\\b \\[2pt] \\\~n \\{\'i} ç\\Ç~í Mart\'ínez \'é \c ç Mart\'{\i}nez Íñ{\'I}{\~n} $é~\'e \\ x$},
	url = {http://example.org/~u/a\~b}
}"#;
		let bibliography = readAs(source.as_bytes(), Format::Bibtex);
		for options in [makeOptions(), makeAccentedOptions()] {
			for format in [Format::Bibtex, Format::Json, Format::Yaml] {
				let out = writeAs(&bibliography, format, &options);
				let again = readAs(out.as_bytes(), format);
				assert_eq!(again, bibliography, "{out}");
				assert_eq!(writeAs(&again, format, &options), out);
			}
		}
		let out = writeAs(&bibliography, Format::Bibtex, &makeAccentedOptions());
		assert!(! out.contains(r"\'\'"), "{out}");
		assert!(out.contains(r"Mart\'ínez"), "{out}");
		assert!(out.contains("url = {http://example.org/~u/a\\~b}"), "{out}");
	}

	/// The double braces around an accented letter of a name protect its case, and are not dropped.
	#[test]
	fn protectedLettersOfNamesStayProtected() {
		let bibliography = readAs(r"@misc{k, author = {{{\c{C}}elik}, {{\'I}}nes}}".as_bytes(), Format::Bibtex);
		for (options, expected) in [(makeOptions(), "{Çelik}, {Í}nes"), (makeAccentedOptions(), r"{{\c{C}}elik}, {{\'I}}nes")] {
			let out = writeAs(&bibliography, Format::Bibtex, &options);
			assert!(out.contains(expected), "{out}");
		}
	}

	/// Without a choice, BibTeX output spells accents in TeX, unless the BibTeX that was read typed them.
	#[test]
	fn accentsFollowTheSource() {
		let auto = RenderOptions::default();
		let json = r#"{"schemaVersion":1,"entries":[{"key":"k","type":"misc","fields":{"title":"á ç Í $é\\alpha$ α","author":[{"family":"Martínez","given":"François"}]}}]}"#;
		let cases: [(&[u8], Format, &str, &str); 6] = [
			(json.as_bytes(), Format::Json, r"title = {{\'a} {\c{c}} {\'I} $é\alpha$ α}", r"author = {Mart{\'i}nez, Fran{\c{c}}ois}"),
			(r"@misc{k, title = {Fran\c{c}ois}, author = {Mart\'inez, J.}}".as_bytes(), Format::Bibtex, r"title = {Fran{\c{c}}ois}", r"author = {Mart{\'i}nez, J.}"),
			(r"@misc{k, title = {Fran\c{c}ois}, author = {Martínez, J.}}".as_bytes(), Format::Bibtex, "title = {François}", "author = {Martínez, J.}"),
			// Neither a letter without a TeX command nor a comment is a choice of UTF-8.
			(r"@comment{é} @misc{k, title = {α Fran\c{c}ois}, author = {Mart\'inez, J.}}".as_bytes(), Format::Bibtex, r"title = {α Fran{\c{c}}ois}", r"author = {Mart{\'i}nez, J.}"),
			// Nor is a letter in a key, in a URL, in mathematics, or after an accent command.
			(r"@misc{Müller, url = {http://é.org}, title = {$é$ \'é Fran\c{c}ois}, author = {Mart\'inez, J.}}".as_bytes(), Format::Bibtex, r"title = {$é$ \'é Fran{\c{c}}ois}", r"author = {Mart{\'i}nez, J.}"),
			(r"@string{u = {é}} @misc{k, title = {Fran\c{c}ois}, author = {Mart\'inez, J.}}".as_bytes(), Format::Bibtex, "title = {François}", "author = {Martínez, J.}"),
		];
		for (source, format, title, author) in cases {
			let bibliography = readAs(source, format);
			let out = writeAs(&bibliography, Format::Bibtex, &auto);
			assert!(out.contains(title) && out.contains(author), "{out}");
			assert_eq!(writeAs(&readAs(out.as_bytes(), Format::Bibtex), Format::Bibtex, &auto), out);
		}
	}

	#[test]
	fn aChosenSpellingBeatsTheSource() {
		let typed = readAs("@misc{k, title = {é}}".as_bytes(), Format::Bibtex);
		let spelt = readAs(r"@misc{k, title = {\'e}}".as_bytes(), Format::Bibtex);
		assert_eq!(typed, spelt);
		assert!(writeAs(&typed, Format::Bibtex, &makeAccentedOptions()).contains(r"{\'e}"));
		assert!(writeAs(&spelt, Format::Bibtex, &makeOptions()).contains("{é}"));
	}
}


// --------------------------------------------------------------------------------------------- //
