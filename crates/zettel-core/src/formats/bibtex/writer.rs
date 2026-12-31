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
use crate::names::{NameOptions, formatName, isCollaborationField, parseBibtexNameList, parseName, spellName, splitNames, trimTrailingCommas};
use crate::tex::{MathContext, decodeBibtex, decodeBibtexIn, encodeTex, mathContexts, scanMath, verbatimArgument};
use crate::{Bibliography, CitationKey, Diagnostic, Entry, Failure, FieldValue, MacroMode, NameFields, NameList, ParseOptions, Parsed, Person, Piece, RenderOptions, Severity, StringDefinition};

/// One change to a document. Entries are addressed by their position in [`Bibliography::entries`] of the lowered document, whatever the other edits do.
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

/// Writes canonical BibTeX.
///
/// Writes the `@string`, `@preamble` and `@comment` blocks, then the entries, with every `crossref` parent after its children. Losses are reported as diagnostics, and a loss that [`RenderOptions::allowLoss`] does not allow blocks the output.
///
/// # Inputs
/// - `bibliography`: the model to write.
/// - `options`: the rendering options, such as whether macros are kept or expanded.
///
/// # Output
/// Returns the BibTeX bytes, with the diagnostics raised while writing them.
///
/// # Errors
/// Returns [Failure] if a loss is not allowed, if `macros` is `Expand` and a macro cannot be expanded, or if the output does not read back as the model after the allowed losses.
pub(crate) fn render(bibliography: &Bibliography, options: &RenderOptions) -> Result<Parsed<Vec<u8>>, Failure> {
	let mut writer = Writer::new(options);
	if !bibliography.extensions().is_empty() {
		writer.lose("convert.lossExtensions", "BibTeX cannot hold `extensions`");
	}
	for entry in bibliography.entries() {
		if !entry.extensions().is_empty() {
			writer.entry = Some(entry.key().to_string());
			writer.lose("convert.lossExtensions", "BibTeX cannot hold `extensions`");
		}
	}
	writer.entry = None;

	let bibliography = match options.macros {
		MacroMode::Keep => Cow::Borrowed(bibliography),
		MacroMode::Expand => Cow::Owned(writer.expand(bibliography)?),
	};
	let order = parentsLast(&bibliography);
	if order.iter().enumerate().any(|(i, &j)| i != j) {
		writer.note("convert.reorderedCrossref", Severity::Info, "entries named by `crossref` are moved after the entries that name them");
	}

	let undecoded = undecodedMacros(&bibliography);
	writer.defined = bibliography.strings().iter().map(|d| d.name().to_ascii_lowercase()).collect();

	let mut strings = Vec::new();
	for definition in bibliography.strings() {
		let folded = definition.name().to_ascii_lowercase();
		let decoded = !undecoded.contains(&folded);
		let value = writer.definition(definition.value(), decoded);
		writer.record(Slot::Macro(folded), || applied(definition.value(), false));
		strings.push(format!("@string{{{} = {value}}}", definition.name()));
	}
	let mut preambles = Vec::new();
	for (i, value) in bibliography.preambles().iter().enumerate() {
		preambles.push(format!("@preamble{{{}}}", writer.preamble(value)));
		writer.record(Slot::Preamble(i), || balancedPreamble(value));
	}
	let mut comments = Vec::new();
	for (i, body) in bibliography.comments().iter().enumerate() {
		match writer.comment(body) {
			Some(block) => comments.push(block),
			None => {
				writer.droppedComments.insert(i);
			}
		}
	}

	let mut blocks = Vec::new();
	blocks.extend((!strings.is_empty()).then(|| strings.join("\n")));
	blocks.extend((!preambles.is_empty()).then(|| preambles.join("\n")));
	blocks.extend(comments);
	for (position, &i) in order.iter().enumerate() {
		writer.position = position;
		blocks.push(writer.entryBlock(&bibliography.entries()[i], "\n"));
	}
	let mut out = blocks.join("\n\n");
	if !out.is_empty() {
		out.push('\n');
	}

	if writer.blocked {
		return Err(Failure { diagnostics: writer.diagnostics });
	}
	let entries: Vec<&Entry> = order.iter().map(|&i| &bibliography.entries()[i]).collect();
	writer.verify(&out, &entries, &bibliography, false)?;
	writer.diagnostics.extend(bibliography.collisions());
	Ok(Parsed { value: out.into_bytes(), diagnostics: writer.diagnostics })
}

impl SourceDocument {
	/// The file with `edits` made to it. Only the edited fields, keys and entries are rewritten; without edits the result is [`SourceDocument::text`] byte for byte.
	///
	/// `lowered` must be the result of [`SourceDocument::lower`] on this document. The options `texAccents` and `allowLoss` apply to the values that are written; `profile` and `macros` do not apply.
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
	/// With edits, returns [Failure] if `lowered` does not belong to this document, if an edit names a missing entry or a field that is not there, if a value cannot be set in its entry, or if the output does not read back as the edited model.
	pub fn edit(&self, lowered: &Lowered, edits: &[Edit], options: &RenderOptions) -> Result<Parsed<Vec<u8>>, Failure> {
		if edits.is_empty() {
			return Ok(Parsed { value: self.text().as_bytes().to_vec(), diagnostics: Vec::new() });
		}
		if !self.isSourceOf(lowered) {
			return Err(target("`lowered` does not belong to this document"));
		}
		let original = &lowered.bibliography;
		let (kept, appended) = apply(original, edits)?;
		let newline = if self.text().contains("\r\n") { "\r\n" } else { "\n" };
		let mut writer = Writer::new(options);
		let mut splices: Vec<(Range<usize>, String)> = Vec::new();
		// The position among the entries that remain.
		let mut next = 0;

		for (i, source) in lowered.entries.iter().enumerate() {
			let block = &self.blocks()[source.block];
			let BlockKind::Entry(raw) = &block.kind else {
				return Err(target("`lowered` does not belong to this document"));
			};
			let Some(entry) = &kept[i] else {
				splices.push((block.span.clone(), String::new()));
				continue;
			};
			writer.position = next;
			next += 1;
			let before = &original.entries()[i];
			if entry == before {
				continue;
			}
			writer.atBlock(self, lowered, source.block);
			writer.entry = Some(entry.key().to_string());
			if entry.key() != before.key() {
				splices.push((raw.key.clone(), entry.key().to_string()));
			}
			for ((name, old), &r) in before.fields().iter().zip(&source.fields) {
				match entry.get(name) {
					None => self.removeField(raw, r, &mut splices),
					Some(new) if new != old => {
						let value = writer.field(name, new);
						splices.push((raw.fields[r].value.span(), value));
					}
					Some(_) => {}
				}
			}
			let added: Vec<String> = entry.fields().iter().filter(|(name, _)| before.get(name).is_none()).map(|(name, value)| format!("{name} = {}", writer.field(name, value))).collect();
			if !added.is_empty() {
				self.insertFields(raw, before, &source.fields, entry, &added, &mut splices);
			}
		}

		let mut out = self.text().to_owned();
		splices.sort_by_key(|(range, _)| Reverse((range.start, range.end)));
		for (range, text) in splices {
			out.replace_range(range, &text);
		}
		writer.atBlock(self, lowered, self.blocks().len());
		for entry in &appended {
			writer.entry = Some(entry.key().to_string());
			if !entry.extensions().is_empty() {
				writer.lose("convert.lossExtensions", "BibTeX cannot hold `extensions`");
			}
			if !out.is_empty() {
				if !out.ends_with('\n') {
					out.push_str(newline);
				}
				out.push_str(newline);
			}
			writer.position = next;
			next += 1;
			out.push_str(&writer.entryBlock(entry, newline));
			out.push_str(newline);
		}

		if writer.blocked {
			return Err(Failure { diagnostics: writer.diagnostics });
		}
		let entries: Vec<&Entry> = kept.iter().flatten().chain(&appended).collect();
		writer.verify(&out, &entries, original, true)?;
		Ok(Parsed { value: out.into_bytes(), diagnostics: writer.diagnostics })
	}

	/// Whether `lowered` was read from this text and still points into it.
	///
	/// The fingerprint of the text must match, and every entry of `lowered` must still refer to an entry block of this document with as many raw fields as it has.
	///
	/// # Inputs
	/// - `lowered`: the lowered document to check.
	///
	/// # Output
	/// Returns `true` if `lowered` can be used with this document.
	fn isSourceOf(&self, lowered: &Lowered) -> bool {
		let entries = lowered.bibliography.entries();
		lowered.document == fingerprint(self.text())
			&& lowered.entries.len() == entries.len()
			&& lowered.entries.iter().zip(entries).all(|(source, entry)| {
				matches!(
					self.blocks().get(source.block).map(|b| &b.kind),
					Some(BlockKind::Entry(raw))
						if source.fields.len() == entry.fields().iter().count()
							&& source.fields.iter().all(|&r| r < raw.fields.len())
				)
			})
	}

	/// Removes the raw field `r`, and the ignored repeats of its name, which would otherwise take its place.
	///
	/// Each removal is a splice, which takes the white space before the field along with it.
	///
	/// # Inputs
	/// - `raw`: the entry as it is written in the file.
	/// - `r`: the index of the field in `raw.fields`.
	/// - `splices`: the replacements to make to the text, to which the removals are added.
	fn removeField(&self, raw: &RawEntry, r: usize, splices: &mut Vec<(Range<usize>, String)>) {
		let name = self.slice(raw.fields[r].name.clone());
		for field in &raw.fields {
			if self.slice(field.name.clone()).eq_ignore_ascii_case(name) {
				let span = field.span();
				let start = self.text()[..span.start].trim_end().len();
				splices.push((start..span.end, String::new()));
			}
		}
	}

	/// Adds `added` after the last field, laid out as that field is.
	///
	/// An entry without fields gets them after its key, on lines indented with a tab. A removed last field leaves the comma of the one before it. A trailing comma of the file is kept after the added fields.
	///
	/// # Inputs
	/// - `raw`: the entry as it is written in the file.
	/// - `before`: the entry as it was lowered.
	/// - `sources`: for each field of `before`, its index in `raw.fields`.
	/// - `after`: the entry after the edits.
	/// - `added`: the `name = value` texts to add, in order.
	/// - `splices`: the replacements to make to the text, to which the insertion is added.
	fn insertFields(&self, raw: &RawEntry, before: &Entry, sources: &[usize], after: &Entry, added: &[String], splices: &mut Vec<(Range<usize>, String)>) {
		let text = self.text();
		let newline = if text.contains("\r\n") { "\r\n" } else { "\n" };
		let (at, separator, lead) = match raw.fields.last() {
			Some(last) => {
				let line = text[..last.name.start].rfind('\n').map_or(0, |i| i + 1);
				let indent = &text[line..last.name.start];
				let lead = if line > 0 && indent.trim().is_empty() { format!("{newline}{indent}") } else { " ".to_owned() };
				// A removed last field leaves the comma of the one before it.
				let name = self.slice(last.name.clone());
				let removed = before.fields().iter().zip(sources).any(|((n, _), _)| n.eq_ignore_ascii_case(name) && after.get(n).is_none());
				let comma = last.comma.is_none() && !removed;
				(last.span().end, if comma { "," } else { "" }, lead)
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
		splices.push((at..at, format!("{separator}{lead}{fields}{trailing}")));
	}
}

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

impl SourceDocument {
	/// Canonical BibTeX that keeps the layout of the file at the level of its blocks: `@string`, `@preamble`, `@comment`, and entries are rewritten as [`render`](crate::render) writes them, and stay in the order of the file.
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
	/// Returns [Failure] if `lowered` does not belong to this document, if a loss is not allowed, if `macros` is `Expand` and a macro cannot be expanded, or if the output does not read back as the model after the allowed losses.
	pub fn format(&self, lowered: &Lowered, options: &RenderOptions) -> Result<Parsed<Vec<u8>>, Failure> {
		if !self.isSourceOf(lowered) {
			return Err(target("`lowered` does not belong to this document"));
		}
		let mut writer = Writer::new(options);
		writer.permissiveRead = self.blocks().iter().any(|b| b.kind == BlockKind::Malformed);
		let bibliography = match options.macros {
			MacroMode::Keep => Cow::Borrowed(&lowered.bibliography),
			MacroMode::Expand => Cow::Owned(writer.expand(&lowered.bibliography)?),
		};
		let order = parentsLast(&bibliography);
		if order.iter().enumerate().any(|(i, &j)| i != j) {
			writer.note("convert.reorderedCrossref", Severity::Info, "entries named by `crossref` are moved after the entries that name them");
		}

		// Expanded definitions are not in the bibliography, so their blocks are left out.
		let mut parts = vec![None; self.blocks().len()];
		let strings = lowered.strings.iter().take(bibliography.strings().len());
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
		let items = self.items(&parts);
		let arranged = arrange(self.text(), &items, &order);

		let undecoded = undecodedMacros(&bibliography);
		let mut out = String::new();
		let mut previous = None;
		let mut position = 0;
		for (index, item) in arranged.into_iter().map(|i| (i, &items[i])) {
			let text = match item.part {
				Part::Raw => self.text()[item.span.clone()].replace("\r\n", "\n"),
				Part::Definition(i) => {
					let definition = &bibliography.strings()[i];
					let folded = definition.name().to_ascii_lowercase();
					let decoded = !undecoded.contains(&folded);
					let value = writer.definition(definition.value(), decoded);
					writer.defined.insert(folded.clone());
					writer.record(Slot::Macro(folded), || applied(definition.value(), false));
					format!("@string{{{} = {value}}}", definition.name())
				}
				Part::Preamble(i) => {
					let value = &bibliography.preambles()[i];
					let block = format!("@preamble{{{}}}", writer.preamble(value));
					writer.record(Slot::Preamble(i), || balancedPreamble(value));
					block
				}
				Part::Comment(i) => match writer.comment(&bibliography.comments()[i]) {
					Some(block) => block,
					None => {
						writer.droppedComments.insert(i);
						continue;
					}
				},
				Part::Entry(i) => {
					writer.position = position;
					position += 1;
					writer.entryBlock(&bibliography.entries()[i], "\n")
				}
			};
			if let Some((before, previous)) = previous {
				out.push_str(match (previous, item.part) {
					(Part::Raw, _) | (_, Part::Raw) => {
						let space = gap(self.text(), item.span.start);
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
		if !out.is_empty() {
			out.push('\n');
		}

		if writer.blocked {
			return Err(Failure { diagnostics: writer.diagnostics });
		}
		let entries: Vec<&Entry> = order.iter().map(|&i| &bibliography.entries()[i]).collect();
		writer.verify(&out, &entries, &bibliography, false)?;
		writer.diagnostics.extend(bibliography.collisions());
		Ok(Parsed { value: out.into_bytes(), diagnostics: writer.diagnostics })
	}

	/// The commands of `parts`, one for each block, and the stretches of text to keep between them.
	///
	/// # Inputs
	/// - `parts`: for each block of the document, the part it holds, or `None` for a block that is left out.
	///
	/// # Output
	/// Returns the items in the order of the file. Adjacent blocks of raw text make one item.
	fn items(&self, parts: &[Option<Part>]) -> Vec<Item> {
		let text = self.text();
		let mut items = Vec::new();
		// Adjacent blocks of raw text are one stretch.
		let mut raw: Option<Range<usize>> = None;
		for (block, &part) in self.blocks().iter().zip(parts) {
			if matches!(block.kind, BlockKind::Free | BlockKind::Comment { body: None } | BlockKind::Malformed) {
				let start = raw.map_or(block.span.start, |r| r.start);
				raw = Some(start..block.span.end);
				continue;
			}
			if let Some(range) = raw.take() {
				pushRaw(text, range, &mut items);
			}
			if let Some(part) = part {
				let span = block.span.clone();
				items.push(Item { part, span });
			}
		}
		if let Some(range) = raw {
			pushRaw(text, range, &mut items);
		}
		items
	}
}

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
/// Returns [Failure] if the input cannot be read or lowered, or if it cannot be formatted.
pub(crate) fn reformat(input: &[u8], parseOptions: &ParseOptions, options: &RenderOptions) -> Result<Parsed<Vec<u8>>, Failure> {
	let severity = if parseOptions.permissive { Severity::Warning } else { Severity::Error };
	let (document, diagnostics) = super::read(input, severity)?;
	let lowered = super::lower::lower(&document, parseOptions, diagnostics)?;
	let mut diagnostics = lowered.diagnostics;
	// The collisions are those of the result, which `format` reports.
	diagnostics.retain(|d| !matches!(d.code(), "bibtex.lossFreeText" | "model.duplicateKey" | "model.keyCaseCollision"));
	match document.format(&lowered.value, options) {
		Ok(written) => {
			diagnostics.extend(written.diagnostics);
			Ok(Parsed { value: written.value, diagnostics })
		}
		Err(failed) => {
			diagnostics.extend(failed.diagnostics);
			Err(Failure { diagnostics })
		}
	}
}

/// Adds the text of `range` without the blank lines around it, if anything is left.
/// What stands on the line of the command before it is an item of its own, which goes where that command goes.
///
/// # Inputs
/// - `text`: the source text.
/// - `range`: the byte range of raw text to add, which may hold blank lines.
/// - `items`: the items to which the raw text is added.
fn pushRaw(text: &str, range: Range<usize>, items: &mut Vec<Item>) {
	let blank = |c: char| c.is_ascii_whitespace() || c == '\u{feff}';
	let region = &text[range.clone()];
	let Some(first) = region.find(|c| !blank(c)) else {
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
	match text[start..end].find('\n').filter(|_| trailing) {
		Some(newline) => {
			let head = start + text[start..start + newline].trim_end_matches(blank).len();
			items.push(Item { part, span: start..head });
			pushRaw(text, start + newline..end, items);
		}
		None => items.push(Item { part, span: start..end }),
	}
}

/// What separates the text at `start` from what precedes it: the white space as written if they share a line, and otherwise one line break, or a blank line.
///
/// # Inputs
/// - `text`: the source text.
/// - `start`: the byte offset of the text that follows the gap.
///
/// # Output
/// Returns the white space between the preceding text and `start`, or a single line break or blank line in its place.
fn gap(text: &str, start: usize) -> &str {
	let before = text[..start].trim_end_matches(|c: char| c.is_ascii_whitespace());
	let space = &text[before.len()..start];
	match space.matches('\n').count() {
		0 => space,
		// An indented line of raw text starts after its line break.
		1 => "\n",
		_ => "\n\n",
	}
}

/// The indices of `items` with the entries in the `order` of the bibliography.
/// An entry that moves takes the text attached to it along.
///
/// # Inputs
/// - `text`: the source text, used to count the blank lines between items.
/// - `items`: the items of the file, in their order in the file.
/// - `order`: the entries in the order they are to be written.
///
/// # Output
/// Returns the indices of `items` in the order they are to be written.
fn arrange(text: &str, items: &[Item], order: &[usize]) -> Vec<usize> {
	let mut places = vec![0; order.len()];
	for (i, item) in items.iter().enumerate() {
		if let Part::Entry(entry) = item.part {
			places[entry] = i;
		}
	}
	// Each item goes to a place, and among those of one place by the rank of its entry.
	let mut at: Vec<(usize, usize, usize)> = (0..items.len()).map(|i| (i, 0, i)).collect();
	let mut place = 0;
	for (rank, &entry) in order.iter().enumerate() {
		let i = places[entry];
		// `parentsLast` only delays entries: to the latest place before them.
		place = place.max(i);
		at[i] = (place, rank, i);
		let lines = |j: usize| gap(text, items[j].span.start).matches('\n').count();
		if i > 0 && items[i - 1].part == Part::Raw && lines(i) < 2 {
			at[i - 1] = (place, rank, i - 1);
		}
		if items.get(i + 1).is_some_and(|x| x.part == Part::Raw) && lines(i + 1) == 0 {
			at[i + 1] = (place, rank, i + 1);
		}
	}
	at.sort_unstable();
	at.into_iter().map(|(_, _, i)| i).collect()
}

/// Builds the error for an edit or a document that cannot be used as asked.
///
/// # Inputs
/// - `message`: the description of the problem.
///
/// # Output
/// Returns a [Failure] with one error diagnostic, with the code `bibtex.editTarget`.
fn target(message: impl Into<String>) -> Failure {
	Diagnostic::new("bibtex.editTarget", Severity::Error, message).into()
}

/// The entries after the edits, `None` for a removed one, and the appended entries.
///
/// The edits are applied in order. A name list set on a field makes that field a name field for the later edits.
///
/// # Inputs
/// - `original`: the bibliography as it was lowered.
/// - `edits`: the changes to make.
///
/// # Output
/// Returns the entries by their position in `original`, `None` for those removed, and the entries to append at the end.
///
/// # Errors
/// Returns [Failure] if an edit names an entry that is missing or removed, if a field to remove is not there, or if a value cannot be set in its entry.
fn apply(original: &Bibliography, edits: &[Edit]) -> Result<(Vec<Option<Entry>>, Vec<Entry>), Failure> {
	let mut nameFields = nameFields(original.entries());
	let mut kept: Vec<Option<Entry>> = original.entries().iter().cloned().map(Some).collect();
	let mut appended = Vec::new();
	let find = |kept: &mut Vec<Option<Entry>>, i: usize| -> Result<usize, Failure> {
		match kept.get(i) {
			Some(Some(_)) => Ok(i),
			_ => Err(target(format!("there is no entry at position {i}"))),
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
					return Err(target(format!("there is no field {name:?} to remove")));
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
	Ok((kept, appended))
}

/// The standard name fields, and every field that holds a name list.
///
/// # Inputs
/// - `entries`: the entries whose fields are searched for name lists.
///
/// # Output
/// Returns the names of the name fields.
fn nameFields<'a>(entries: impl IntoIterator<Item = &'a Entry>) -> NameFields {
	let mut fields = NameFields::default();
	for (name, value) in entries.into_iter().flat_map(|e| e.fields().iter()) {
		if matches!(value, FieldValue::Names(_)) {
			fields.insert(name);
		}
	}
	fields
}

/// The macros that the reader does not TeX-decode: those that a preamble, a name field or a verbatim field uses, directly or through other definitions.
///
/// # Inputs
/// - `bibliography`: the bibliography whose macros are examined.
///
/// # Output
/// Returns the names of those macros, in lower case.
fn undecodedMacros(bibliography: &Bibliography) -> HashSet<String> {
	let nameFields = nameFields(bibliography.entries());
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
	for value in bibliography.preambles() {
		add(value, &mut found);
	}
	for (name, value) in bibliography.entries().iter().flat_map(|e| e.fields().iter()) {
		if nameFields.contains(name) || !isTexField(name) {
			add(value, &mut found);
		}
	}
	for definition in bibliography.strings().iter().rev() {
		if found.contains(&definition.name().to_ascii_lowercase()) {
			add(definition.value(), &mut found);
		}
	}
	found
}

/// The order of the entries with every `crossref` parent after its children, as classic BibTeX requires, and otherwise as close to the given order as that allows.
///
/// # Inputs
/// - `bibliography`: the bibliography whose entries are ordered.
///
/// # Output
/// Returns the indices of the entries in the new order. Entries in a cycle of references keep their order and come last.
pub(crate) fn parentsLast(bibliography: &Bibliography) -> Vec<usize> {
	let entries = bibliography.entries();
	let mut keys: HashMap<String, Vec<usize>> = HashMap::new();
	for (i, entry) in entries.iter().enumerate() {
		let key = entry.key().asStr().to_ascii_lowercase();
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
	let mut ready: BinaryHeap<Reverse<usize>> = (0..entries.len()).filter(|&i| waiting[i] == 0).map(Reverse).collect();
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
	order.extend((0..entries.len()).filter(|&i| waiting[i] > 0));
	order
}

/// Whether the braces of `text` balance, as BibTeX counts them: a backslash does not escape one.
///
/// # Inputs
/// - `text`: the text to check.
///
/// # Output
/// Returns `true` if every `{` has a matching `}`, and no `}` comes first.
fn balanced(text: &str) -> bool {
	text.bytes()
		.try_fold(0_usize, |depth, b| match b {
			b'{' => Some(depth + 1),
			b'}' => depth.checked_sub(1),
			_ => Some(depth),
		})
		.is_some_and(|depth| depth == 0)
}

/// `text` without its unmatched braces, and without a backslash that escaped one.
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
	out
}

/// Quotes `text` as a part of a concatenation, or wraps it in braces where quotes would end it early.
///
/// # Inputs
/// - `text`: the text to quote.
///
/// # Output
/// Returns `text` in quotes, or in braces if it holds a `"` outside any group.
fn quoted(text: &str) -> String {
	let mut depth = 0_usize;
	let ends = text.bytes().any(|b| {
		match b {
			b'{' => depth += 1,
			b'}' => depth = depth.saturating_sub(1),
			_ => {}
		}
		b == b'"' && depth == 0
	});
	if ends { format!("{{{text}}}") } else { format!("\"{text}\"") }
}

/// How accented and other non-ASCII letters are written.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Accents {
	/// As UTF-8, which the reader takes as it is.
	Utf8,
	/// As TeX commands, those for lower-case letters in braces: `{\'e}`, `\'E`.
	Braced,
	/// As TeX commands without braces.
	Bare,
}

/// The choices of [`encode`] for accented letters and dashes.
///
/// `accents` says how accented letters are written, and `dashes` says whether `–` is written as `--` and `—` as `---`.
#[derive(Clone, Copy)]
struct Style {
	accents: Accents,
	dashes: bool,
}

/// The TeX command for one character, if the reader reads it back as that character.
///
/// # Inputs
/// - `c`: the character to write.
///
/// # Output
/// Returns the command, which starts with a backslash, or `None` if there is none that reads back as `c`.
fn texCommand(c: char) -> Option<String> {
	let glyph = c.to_string();
	let command = encodeTex(&glyph);
	(command.starts_with('\\') && decodeBibtex(&command) == glyph).then_some(command)
}

/// Whether a group after `before` may be the argument of a command, so that the reader keeps its braces.
///
/// # Inputs
/// - `before`: the text that comes before the group.
///
/// # Output
/// Returns `true` if `before` ends with a command name, with a closing brace or bracket, or with a control symbol such as `\'`.
fn takesArgument(before: &str) -> bool {
	let before = before.trim_end();
	let word = before.trim_end_matches(|c: char| c.is_ascii_alphabetic());
	if word.len() < before.len() {
		return word.ends_with('\\');
	}
	let mut last = before.chars().rev();
	matches!(last.next(), Some('}' | ']')) || last.next() == Some('\\')
}

/// `text` with `\$` for every `$` that has no partner, without which TeX does not compile, or `None` where there is no such `$`.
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
	Some(out)
}

/// The TeX of a decoded value: `&`, `%`, `#` and `_` are escaped outside math and verbatim arguments, unless a backslash escapes them already.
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
	let mut verbatim = 0..0;
	let mut i = 0;
	while i < chars.len() {
		if i == verbatim.start && !verbatim.is_empty() {
			out.extend(&chars[verbatim.clone()]);
			i = verbatim.end;
			continue;
		}
		let c = chars[i];
		let inMath = math[i];
		i += 1;
		match c {
			'\\' => {
				if !inMath && let Some(argument) = verbatimArgument(&chars, i - 1) {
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
			_ if style.accents != Accents::Utf8 && !c.is_ascii() => match texCommand(c) {
				Some(command) if style.accents == Accents::Braced && c.is_lowercase() && !takesArgument(&out) => {
					out.push('{');
					out.push_str(&command);
					out.push('}');
				}
				Some(command) => out.push_str(&command),
				None => out.push(c),
			},
			_ => out.push(c),
		}
	}
	out
}

/// Writes each `{Ö}` in `text` as the special character `{\"O}`, whose case BibTeX sees.
///
/// Other characters are kept as they are.
///
/// # Inputs
/// - `text`: the text to rewrite.
///
/// # Output
/// Returns the text with the special characters written out.
fn specialCharacters(text: &str) -> String {
	let chars: Vec<char> = text.chars().collect();
	let mut out = String::with_capacity(text.len());
	let mut i = 0;
	while i < chars.len() {
		if let ['{', c, '}', ..] = chars[i..]
			&& !c.is_ascii()
			&& let Some(command) = texCommand(c)
		{
			out.push('{');
			out.push_str(&command);
			out.push('}');
			i += 3;
		} else {
			out.push(chars[i]);
			i += 1;
		}
	}
	out
}

/// A person with `change` applied to every part.
///
/// # Inputs
/// - `person`: the person to change.
/// - `change`: the function applied to each part of the name.
///
/// # Output
/// Returns the changed person, or `None` if the changed parts do not make a valid person.
fn mapPerson(person: &Person, change: impl Fn(&str) -> String) -> Option<Person> {
	match person {
		Person::Literal(name) => Person::literal(change(name.asStr())),
		Person::Personal(name) => Person::personal(change(name.family()), name.given().map(&change), name.prefix().map(&change), name.suffix().map(&change)),
	}
	.ok()
}

/// A spelling of a name that BibTeX reads as Zettel does.
///
/// [`formatName`] ends a name without a given part in a comma where the family name has several words, or where there is a suffix.
/// BibTeX drops that comma and misreads the name.
/// Several words are joined by `{ }` instead, and an empty group stands for the given name of a suffixed one; [`parseName`] reads both back.
///
/// # Inputs
/// - `person`: the person to spell.
/// - `collaboration`: whether the name is that of a collaboration, which is spelt as a single group.
///
/// # Output
/// Returns a candidate spelling, or `None` if [`formatName`] gives none. The caller must check that it reads back.
fn spelling(person: &Person, collaboration: bool) -> Option<String> {
	let text = formatName(person, collaboration)?;
	let Person::Personal(name) = person else {
		return Some(text);
	};
	if !text.ends_with(',') {
		Some(text)
	} else if name.suffix().is_some_and(|s| !s.is_empty()) {
		Some(format!("{text} {{}}"))
	} else {
		let mut depth = 0_usize;
		let mut joined = name.prefix().map_or_else(String::new, |prefix| format!("{prefix} "));
		for c in name.family().chars() {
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
		Some(joined)
	}
}

/// Decodes `person` for comparison. With TeX accents, BibTeX needs a capital in braces, `{\v{S}}`, which reads back as `{Š}`: those braces are not a difference.
///
/// # Inputs
/// - `person`: the person to decode.
/// - `texAccents`: whether TeX accents are written, so that braces around a letter are dropped.
///
/// # Output
/// Returns the decoded person, with the braces around non-ASCII letters removed when `texAccents` is set.
fn comparable(person: &Person, texAccents: bool) -> Person {
	let decoded = decodePerson(person);
	if !texAccents {
		return decoded;
	}
	let ungroup = |part: &str| {
		let chars: Vec<char> = part.chars().collect();
		let mut out = String::with_capacity(part.len());
		let mut i = 0;
		while i < chars.len() {
			match chars[i..] {
				['{', c, '}', ..] if !c.is_ascii() => {
					out.push(c);
					i += 3;
				}
				_ => {
					out.push(chars[i]);
					i += 1;
				}
			}
		}
		out
	};
	mapPerson(&decoded, ungroup).unwrap_or(decoded)
}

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

/// White space as BibTeX reads it.
///
/// # Inputs
/// - `text`: the text to collapse.
/// - `trimStart`: whether leading spaces are removed.
/// - `trimEnd`: whether trailing spaces are removed.
///
/// # Output
/// Returns the text with its white space compressed, and trimmed at the ends as asked.
fn collapsed(text: &str, trimStart: bool, trimEnd: bool) -> String {
	let mut out = compress(text);
	if trimStart {
		out = out.trim_start_matches(' ').to_owned();
	}
	if trimEnd {
		out = out.trim_end_matches(' ').to_owned();
	}
	out
}

/// A value after the losses of white space and of unmatched braces.
///
/// # Inputs
/// - `value`: the value as it is in the model.
/// - `trim`: whether the value is that of a field, whose first and last pieces are trimmed.
///
/// # Output
/// Returns the value that BibTeX reads back. Values other than text and expressions are returned unchanged.
fn applied(value: &FieldValue, trim: bool) -> FieldValue {
	let change = |text: &str, start, end| dropUnmatched(&collapsed(text, start, end));
	match value {
		FieldValue::Text(text) => FieldValue::Text(change(text, trim, trim)),
		FieldValue::Expression(expression) => {
			let last = expression.pieces().len() - 1;
			let pieces = expression.pieces().iter().enumerate();
			let pieces = pieces.map(|(i, piece)| match piece {
				Piece::Text(text) => Piece::Text(change(text, trim && i == 0, trim && i == last)),
				other => other.clone(),
			});
			FieldValue::fromPieces(pieces.collect()).unwrap_or_else(|_| value.clone())
		}
		other => other.clone(),
	}
}

/// A preamble after the loss of unmatched braces; its white space is kept.
///
/// # Inputs
/// - `value`: the preamble as it is in the model.
///
/// # Output
/// Returns the preamble without its unmatched braces. Values other than text and expressions are returned unchanged.
fn balancedPreamble(value: &FieldValue) -> FieldValue {
	match value {
		FieldValue::Text(text) => FieldValue::Text(dropUnmatched(text)),
		FieldValue::Expression(expression) => {
			let pieces = expression.pieces().iter().map(|piece| match piece {
				Piece::Text(text) => Piece::Text(dropUnmatched(text)),
				other => other.clone(),
			});
			FieldValue::fromPieces(pieces.collect()).unwrap_or_else(|_| value.clone())
		}
		other => other.clone(),
	}
}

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
	/// A writer with no diagnostics, no losses and no macros known yet.
	///
	/// # Inputs
	/// - `options`: the rendering options.
	///
	/// # Output
	/// Returns the writer, ready for the first value.
	fn new(options: &'a RenderOptions) -> Self {
		Self { options, diagnostics: Vec::new(), blocked: false, touched: false, unknown: false, adjusted: HashMap::new(), droppedComments: HashSet::new(), position: 0, defined: HashSet::new(), fileNames: HashMap::new(), entry: None, field: None, permissiveRead: false }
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
		self.defined = document.blocks()[..index]
			.iter()
			.filter_map(|b| match &b.kind {
				BlockKind::String { name, .. } => Some(document.slice(name.clone()).to_ascii_lowercase()),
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
			diagnostic = diagnostic.inEntry(entry.clone());
		}
		if let Some(field) = &self.field {
			diagnostic = diagnostic.inField(field.clone());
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
		let allowed = self.options.allowLoss.allows(code);
		self.blocked |= !allowed;
		self.touched = true;
		self.unknown |= matches!(code, "convert.lossText" | "convert.lossName");
		let severity = if allowed { Severity::Warning } else { Severity::Error };
		self.note(code, severity, message);
	}

	/// Ends the writing of a value, and stores what it should read back as if it had a loss.
	///
	/// Without a loss nothing is stored. After a loss that leaves nothing to compare, any value is accepted.
	///
	/// # Inputs
	/// - `slot`: where the value is in the output.
	/// - `expected`: the value that the reader should give, computed only when it is needed.
	fn record(&mut self, slot: Slot, expected: impl FnOnce() -> FieldValue) {
		if self.touched {
			let expected = (!self.unknown).then(expected);
			self.adjusted.insert(slot, expected);
		}
		(self.touched, self.unknown) = (false, false);
	}

	/// The name of a macro in the file, which may differ from the name in the model.
	///
	/// # Inputs
	/// - `name`: the name of the macro in the model.
	///
	/// # Output
	/// Returns the name the macro has in the file, or `name` itself if it has the same name there.
	fn macroName(&self, name: &str) -> String {
		self.fileNames.get(&name.to_ascii_lowercase()).map_or_else(|| name.to_owned(), Clone::clone)
	}

	/// White space as BibTeX reads it, and braces that it can read.
	///
	/// A loss is recorded if the white space changes. The braces are then balanced as [`Writer::balance`] does.
	///
	/// # Inputs
	/// - `text`: the text to clean.
	/// - `trimStart`: whether leading spaces are removed.
	/// - `trimEnd`: whether trailing spaces are removed.
	///
	/// # Output
	/// Returns the text as BibTeX reads it.
	fn clean(&mut self, text: &str, trimStart: bool, trimEnd: bool) -> String {
		let clean = collapsed(text, trimStart, trimEnd);
		if clean != text {
			let message = "BibTeX compresses white space and trims the values of fields";
			self.lose("convert.lossWhitespace", message);
		}
		self.balance(clean)
	}

	/// Drops the unmatched braces of `text`, and records a loss if there were any.
	///
	/// # Inputs
	/// - `text`: the text to balance.
	///
	/// # Output
	/// Returns the text with balanced braces.
	fn balance(&mut self, text: String) -> String {
		if balanced(&text) {
			return text;
		}
		let message = "unbalanced braces cannot be written in BibTeX: they are dropped";
		self.lose("convert.lossBraces", message);
		dropUnmatched(&text)
	}

	/// The TeX of decoded text: the first spelling that the reader reads back.
	///
	/// The spellings are tried with dashes as `--` and `---` first, then without, and with accents as TeX commands before UTF-8, if `texAccents` is set. If none reads back as `text`, a loss is recorded and the UTF-8 spelling is returned.
	///
	/// # Inputs
	/// - `text`: the decoded text.
	/// - `context`: the math context of the text.
	///
	/// # Output
	/// Returns the TeX text.
	fn tex(&mut self, text: &str, context: MathContext) -> String {
		let escaped = escapeUnmatched(text, context);
		if escaped.is_some() {
			self.loseDollar();
		}
		let text = escaped.as_deref().unwrap_or(text);
		let target = decodeBibtexIn(text, context);
		let accents: &[Accents] = if self.options.texAccents { &[Accents::Braced, Accents::Bare, Accents::Utf8] } else { &[Accents::Utf8] };
		for dashes in [true, false] {
			for &accents in accents {
				let out = encode(text, Style { accents, dashes }, context);
				if balanced(&out) && decodeBibtexIn(&out, context) == target {
					if self.options.texAccents && !out.is_ascii() {
						let message = "some characters have no TeX command: they stay UTF-8";
						self.note("convert.nonAscii", Severity::Info, message);
					}
					return out;
				}
			}
		}
		self.lose("convert.lossText", "the text would be read differently");
		let style = Style { accents: Accents::Utf8, dashes: false };
		encode(text, style, context)
	}

	/// Reports the `$` that [`escapeUnmatched`] escaped: the reader keeps `\$`, so the value changes.
	fn loseDollar(&mut self) {
		let message = "a `$` without a partner does not compile: it is written `\\$`";
		self.lose("convert.lossText", message);
	}

	/// The value of a field, with its delimiters.
	///
	/// A name list is written in braces. In the `month` field, a lower-case abbreviation (`jan` to `dec`) with no macro of that name is written bare.
	///
	/// # Inputs
	/// - `name`: the name of the field.
	/// - `value`: the value of the field.
	///
	/// # Output
	/// Returns the value as it is written in the file.
	fn field(&mut self, name: &str, value: &FieldValue) -> String {
		(self.touched, self.unknown) = (false, false);
		self.field = Some(name.to_ascii_lowercase());
		let folded = name.to_ascii_lowercase();
		let tex = isTexField(name) && !NameFields::default().contains(name);
		let out = match value {
			FieldValue::Names(list) => {
				if !NameFields::default().contains(name) {
					let message = "a BibTeX file does not say that this field holds names: \
                                   list it in `name_fields` to read it back";
					self.note("convert.undeclaredNameField", Severity::Warning, message);
				}
				format!("{{{}}}", self.names(name, list))
			}
			FieldValue::Text(text) if folded == "month" && monthNames.contains(&text.as_str()) && !self.defined.contains(text) => text.clone(),
			FieldValue::Text(text) => {
				let clean = self.clean(text, true, true);
				if tex { format!("{{{}}}", self.tex(&clean, MathContext::default())) } else { format!("{{{clean}}}") }
			}
			FieldValue::Expression(expression) => self.concatenation(expression.pieces(), tex, true),
		};
		self.record(Slot::Field(self.position, folded), || applied(value, true));
		self.field = None;
		out
	}

	/// Pieces joined by `#`. Text is encoded if `tex`; `trim` is for the value of a field.
	///
	/// # Inputs
	/// - `pieces`: the text and macro pieces of the value.
	/// - `tex`: whether the text is written as TeX.
	/// - `trim`: whether the value is that of a field, whose ends are trimmed.
	///
	/// # Output
	/// Returns macros by name and text quoted or in braces, joined by ` # `; empty text pieces are left out. Macros are written by their name in the file.
	fn concatenation(&mut self, pieces: &[Piece], tex: bool, trim: bool) -> String {
		let last = pieces.len() - 1;
		let mut clean = Vec::new();
		for (i, piece) in pieces.iter().enumerate() {
			if let Piece::Text(text) = piece {
				clean.push(self.clean(text, trim && i == 0, trim && i == last));
			}
		}
		let texts: Vec<&str> = clean.iter().map(String::as_str).collect();
		let mut texts = clean.iter().zip(mathContexts(&texts));
		let mut out = Vec::new();
		for piece in pieces {
			match piece {
				Piece::Macro(name) => out.push(self.macroName(name)),
				Piece::Text(original) => {
					let Some((text, context)) = texts.next() else {
						continue;
					};
					if original.is_empty() {
						continue;
					}
					let text = if tex { self.tex(text, context) } else { text.clone() };
					out.push(quoted(&text));
				}
			}
		}
		out.join(" # ")
	}

	/// The value of a `@string` definition, with its delimiters.
	///
	/// # Inputs
	/// - `value`: the value of the definition.
	/// - `decoded`: whether the reader TeX-decodes the macro, so that its text is written as TeX.
	///
	/// # Output
	/// Returns the value as it is written in the file.
	fn definition(&mut self, value: &FieldValue, decoded: bool) -> String {
		(self.touched, self.unknown) = (false, false);
		match value {
			FieldValue::Expression(e) => self.concatenation(e.pieces(), decoded, false),
			_ => {
				let mut clean = self.clean(value.asText().unwrap_or_default(), false, false);
				if decoded {
					clean = self.tex(&clean, MathContext::default());
				}
				quoted(&clean)
			}
		}
	}

	/// A preamble is TeX code, written as it is.
	///
	/// # Inputs
	/// - `value`: the preamble, as text, a macro, or pieces joined by `#`.
	///
	/// # Output
	/// Returns the value as it is written in the `@preamble`, with its text quoted.
	fn preamble(&mut self, value: &FieldValue) -> String {
		(self.touched, self.unknown) = (false, false);
		match value {
			FieldValue::Expression(expression) => {
				let parts: Vec<String> = expression
					.pieces()
					.iter()
					.map(|piece| match piece {
						Piece::Macro(name) => self.macroName(name),
						Piece::Text(text) => quoted(&self.balance(text.clone())),
					})
					.collect();
				parts.join(" # ")
			}
			_ => quoted(&self.balance(value.asText().unwrap_or_default().to_owned())),
		}
	}

	/// The `@comment` block, in the delimiters that give the body back.
	///
	/// Braces are tried first, then parentheses. A loss is recorded if neither gives the body back.
	///
	/// # Inputs
	/// - `body`: the text of the comment.
	///
	/// # Output
	/// Returns the `@comment` block, or `None` if neither delimiter reads back the body.
	fn comment(&mut self, body: &str) -> Option<String> {
		let found = [('{', '}'), ('(', ')')].iter().find_map(|(open, close)| {
			let block = format!("@comment{open}{body}{close}");
			let tree = parser::parse(&block);
			match &tree.blocks[..] {
				[only] => match &only.kind {
					BlockKind::Comment { body: Some(range) } if block[range.clone()] == *body => Some(block.clone()),
					_ => None,
				},
				_ => None,
			}
		});
		if found.is_none() {
			let message = "a comment with unbalanced delimiters cannot be written: it is dropped";
			self.lose("convert.lossComments", message);
		}
		found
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
	fn names(&mut self, field: &str, list: &NameList) -> String {
		let collaboration = isCollaborationField(field);
		let texAccents = self.options.texAccents;
		let mut names = Vec::new();
		for person in list.names() {
			names.push(self.name(person, collaboration));
		}
		if list.isTruncated() {
			names.push("others".to_owned());
		}
		let line = names.join(" and ");
		if !names.is_empty() && splitNames(&line) != names {
			let message = "the names run together when joined by `and`";
			self.lose("convert.lossName", message);
		}
		if texAccents && !line.is_ascii() {
			let message = "some characters have no TeX command: they stay UTF-8";
			self.note("convert.nonAscii", Severity::Info, message);
		}
		line
	}

	/// The spelling of one name that the reader reads back as `person`.
	///
	/// The spellings are tried with each accent style, and with and without the special characters of [`specialCharacters`]. If none reads back as `person`, [`spellName`] is written and a loss is recorded.
	///
	/// # Inputs
	/// - `person`: the person to write.
	/// - `collaboration`: whether the name is that of a collaboration.
	///
	/// # Output
	/// Returns the spelling of the name.
	fn name(&mut self, person: &Person, collaboration: bool) -> String {
		let texAccents = self.options.texAccents;
		// Each part of a name is read by itself.
		let part = |text: &str| escapeUnmatched(text, MathContext::default()).unwrap_or_else(|| text.to_owned());
		let escaped = mapPerson(person, part).filter(|escaped| escaped != person);
		if escaped.is_some() {
			self.loseDollar();
		}
		let person = escaped.as_ref().unwrap_or(person);
		let target = comparable(person, texAccents);
		let accents: &[Accents] = if texAccents { &[Accents::Braced, Accents::Bare, Accents::Utf8] } else { &[Accents::Utf8] };
		for &accents in accents {
			let style = Style { accents, dashes: false };
			for special in [false, true] {
				let part = |text: &str| {
					let mut out = encode(text, style, MathContext::default());
					if special {
						out = specialCharacters(&out);
					}
					out
				};
				let found = mapPerson(person, part).and_then(|p| spelling(&p, collaboration)).filter(|text| balanced(text) && compress(text) == *text && trimTrailingCommas(text) == text && splitNames(text).len() == 1 && parseName(text, collaboration).is_ok_and(|read| comparable(&read, texAccents) == target));
				if let Some(text) = found {
					return text;
				}
			}
		}
		let text = spellName(person);
		self.lose("convert.lossName", format!("the name {text:?} would be read differently"));
		dropUnmatched(&compress(&text))
	}

	/// The `@` block of an entry, with its key and fields, one field to a line.
	///
	/// The entry's key is noted for the diagnostics while its fields are written.
	///
	/// # Inputs
	/// - `entry`: the entry to write.
	/// - `newline`: the line break to write between the lines of the block.
	///
	/// # Output
	/// Returns the block, with the entry type in lower case and the field names in lower case.
	fn entryBlock(&mut self, entry: &Entry, newline: &str) -> String {
		self.entry = Some(entry.key().to_string());
		let kind = entry.entryType().asStr().to_ascii_lowercase();
		let fields: Vec<String> = entry
			.fields()
			.iter()
			.map(|(name, value)| {
				let value = self.field(name, value);
				format!("\t{} = {value}", name.to_ascii_lowercase())
			})
			.collect();
		self.entry = None;
		let fields = fields.join(&format!(",{newline}"));
		let end = if fields.is_empty() { "" } else { newline };
		format!("@{kind}{{{},{newline}{fields}{end}}}", entry.key())
	}

	/// The bibliography without macros, which were asked to be expanded.
	///
	/// Each expanded field value is compressed and trimmed; preambles are not compressed. A name list is read again as a name list.
	///
	/// # Inputs
	/// - `source`: the bibliography whose macros are expanded.
	///
	/// # Output
	/// Returns the bibliography with its macros expanded and its `strings` omitted.
	///
	/// # Errors
	/// Returns [Failure] if a macro cannot be resolved, if an expanded name list cannot be read, or if an entry or preamble cannot be added.
	fn expand(&mut self, source: &Bibliography) -> Result<Bibliography, Failure> {
		let nameFields = nameFields(source.entries());
		let mut expansion = Expansion::default();
		let mut resolve = |value: &FieldValue| source.resolveWithin(value, &mut expansion).map_err(|e| Failure::from(Diagnostic::from(e)));
		let mut out = Bibliography::new();
		let mut expanded = !source.strings().is_empty();
		for entry in source.entries() {
			let mut new = Entry::new(entry.key().clone(), entry.entryType().clone());
			for (name, value) in entry.fields().iter() {
				let value = match value {
					FieldValue::Expression(_) => {
						expanded = true;
						// BibTeX compresses and trims what a field expands to.
						let line = collapsed(&resolve(value)?, true, true);
						if nameFields.contains(name) {
							let options = NameOptions { permissive: true, warnAmbiguous: false };
							let list = parseBibtexNameList(name, &line, options, |_, _, _| {}).ok_or_else(|| target("an expanded name list cannot be read"))?;
							let people = list.names().iter().map(decodePerson).collect();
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
		for value in source.preambles() {
			expanded |= matches!(value, FieldValue::Expression(_));
			out.pushPreamble(resolve(value)?).map_err(Diagnostic::from)?;
		}
		out.commentsMut().extend_from_slice(source.comments());
		if expanded {
			self.note("convert.lossMacros", Severity::Info, "macros are expanded and `strings` is omitted");
		}
		Ok(out)
	}

	/// Reads `out` back. It must say what `entries` and the document data of `rest` say, after the allowed losses.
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
	/// Returns [Failure] if `out` does not parse, or if it reads back differently from what was expected. The diagnostic `convert.unfaithful` names the first statement that differs.
	fn verify(&mut self, out: &str, entries: &[&Entry], rest: &Bibliography, edited: bool) -> Result<(), Failure> {
		let options = ParseOptions {
			// An edited file keeps whatever was wrong with it.
			permissive: edited || self.permissiveRead || !self.adjusted.is_empty(),
			nameFields: nameFields(entries.iter().copied()),
		};
		let read = super::parse(out.as_bytes(), &options)?.value;
		let mut expected = Bibliography::new();
		expected.entriesMut().extend(entries.iter().map(|&e| e.clone()));
		for definition in rest.strings() {
			expected.pushString(definition.clone()).map_err(Diagnostic::from)?;
		}
		let undecoded = undecodedMacros(&expected);
		let accents = self.options.texAccents;
		let any = || FieldValue::from("");
		let afterLosses = |slot: &Slot| {
			let adjusted = self.adjusted.get(slot)?;
			Some(adjusted.clone().unwrap_or_else(any))
		};
		let asRead = |slot: &Slot| matches!(self.adjusted.get(slot), Some(None)).then(any);
		let entries = expected.entries();
		let mut left = statements(&expected, entries, &undecoded, accents, edited, afterLosses);
		let entries = read.entries();
		let mut right = statements(&read, entries, &undecoded, accents, edited, asRead);
		for (i, value) in rest.preambles().iter().enumerate() {
			let value = afterLosses(&Slot::Preamble(i)).unwrap_or_else(|| value.clone());
			left.push(("@preamble".to_owned(), value));
		}
		for (i, value) in read.preambles().iter().enumerate() {
			let value = asRead(&Slot::Preamble(i)).unwrap_or_else(|| value.clone());
			right.push(("@preamble".to_owned(), value));
		}
		let comment = |c: &String| ("@comment".to_owned(), c.as_str().into());
		let written = rest.comments().iter().enumerate();
		let written = written.filter(|(i, _)| !self.droppedComments.contains(i));
		left.extend(written.map(|(_, c)| comment(c)));
		right.extend(read.comments().iter().map(comment));
		if left == right {
			return Ok(());
		}
		let at = left.iter().zip(&right).position(|(a, b)| a != b);
		let at = at.unwrap_or(left.len().min(right.len()));
		let what = left.get(at).or_else(|| right.get(at));
		let what = what.map_or("", |(label, _)| label.as_str());
		let message = format!("BibTeX cannot say this: {what:?} would be read differently");
		self.diagnostics.push(Diagnostic::new("convert.unfaithful", Severity::Error, message));
		Err(Failure { diagnostics: self.diagnostics.clone() })
	}
}

/// What a bibliography says, as labelled values in order, with TeX spellings unified.
/// The fields of an edited file keep their places, so their order is then not compared.
/// `replaced` gives the values to take instead of those of the bibliography.
///
/// # Inputs
/// - `bibliography`: the bibliography that holds the strings and the macro definitions.
/// - `entries`: the entries to state, whose positions name their fields in `replaced`.
/// - `undecoded`: the macros that the reader does not TeX-decode, in lower case.
/// - `texAccents`: whether TeX accents are compared as their decoded letters.
/// - `anyFieldOrder`: whether the fields of each entry are sorted, so that their order is not compared.
/// - `replaced`: the values to take in place of those of the bibliography, by their slot.
///
/// # Output
/// Returns the statements as labels with their values, in order.
fn statements(bibliography: &Bibliography, entries: &[Entry], undecoded: &HashSet<String>, texAccents: bool, anyFieldOrder: bool, replaced: impl Fn(&Slot) -> Option<FieldValue>) -> Vec<(String, FieldValue)> {
	let value = |name: &str, value: &FieldValue, decoded: bool| match value {
		FieldValue::Text(text) if decoded => FieldValue::Text(decodeBibtex(text)),
		FieldValue::Names(list) => {
			let people = list.names().iter().map(|p| comparable(p, texAccents));
			NameList::new(people.collect(), list.isTruncated()).into()
		}
		FieldValue::Expression(expression) => {
			let pieces = expression.pieces();
			if let [Piece::Macro(month)] = pieces
				&& name == "month"
				&& monthNames.iter().any(|m| m.eq_ignore_ascii_case(month))
				&& !bibliography.strings().iter().any(|d| d.name().eq_ignore_ascii_case(month))
			{
				return FieldValue::Text(month.to_ascii_lowercase());
			}
			let mut pieces = pieces.to_vec();
			if decoded {
				decodePieces(&mut pieces);
			}
			pieces.retain(|p| !matches!(p, Piece::Text(s) if s.is_empty()));
			FieldValue::fromPieces(pieces).unwrap_or_else(|_| value.clone())
		}
		other => other.clone(),
	};
	let mut out = Vec::new();
	for (i, entry) in entries.iter().enumerate() {
		let kind = entry.entryType().asStr().to_ascii_lowercase();
		out.push((format!("@{kind}{{{}", entry.key()), "".into()));
		let mut fields: Vec<_> = entry
			.fields()
			.iter()
			.map(|(name, v)| {
				let name = name.to_ascii_lowercase();
				let other = replaced(&Slot::Field(i, name.clone()));
				let v = value(&name, other.as_ref().unwrap_or(v), isTexField(&name));
				(name, v)
			})
			.collect();
		if anyFieldOrder {
			fields.sort_by(|a, b| a.0.cmp(&b.0));
		}
		out.extend(fields);
	}
	out.extend(bibliography.strings().iter().map(|d: &StringDefinition| {
		let decoded = !undecoded.contains(&d.name().to_ascii_lowercase());
		let label = format!("@string {}", d.name());
		let other = replaced(&Slot::Macro(d.name().to_ascii_lowercase()));
		(label, value("", other.as_ref().unwrap_or(d.value()), decoded))
	}));
	out
}

#[cfg(test)]
mod tests {

	use super::*;
	use crate::{Format, LossPolicy, parse, parseSource, render};

	/// The default rendering options.
	///
	/// # Output
	/// Returns [`RenderOptions::default`].
	fn options() -> RenderOptions {
		RenderOptions::default()
	}

	/// The default rendering options, with TeX accents.
	///
	/// # Output
	/// Returns the options with `texAccents` set.
	fn accented() -> RenderOptions {
		RenderOptions { texAccents: true, ..options() }
	}

	/// Reads `text` in `format` with the default options.
	///
	/// # Inputs
	/// - `text`: the bytes to read.
	/// - `format`: the format of `text`.
	///
	/// # Output
	/// Returns the bibliography that was read. Panics if the text does not parse.
	fn read(text: &[u8], format: Format) -> Bibliography {
		parse(text, format, &ParseOptions::default()).unwrap_or_else(|e| panic!("{e}\n{}", String::from_utf8_lossy(text))).value
	}

	/// Renders `bibliography` in `format`.
	///
	/// # Inputs
	/// - `bibliography`: the model to render.
	/// - `format`: the format to render it in.
	/// - `options`: the rendering options.
	///
	/// # Output
	/// Returns the rendered text. Panics if rendering fails.
	fn write(bibliography: &Bibliography, format: Format, options: &RenderOptions) -> String {
		let out = render(bibliography, format, options).unwrap_or_else(|e| panic!("{e}"));
		String::from_utf8(out.value).unwrap()
	}

	/// Reads `text` as BibTeX with the default options.
	///
	/// # Inputs
	/// - `text`: the BibTeX text.
	///
	/// # Output
	/// Returns the bibliography that was read.
	fn bib(text: &str) -> Bibliography {
		read(text.as_bytes(), Format::Bibtex)
	}

	/// Renders `bibliography` as BibTeX with the default options.
	///
	/// # Inputs
	/// - `bibliography`: the model to render.
	///
	/// # Output
	/// Returns the canonical BibTeX text.
	fn canonical(bibliography: &Bibliography) -> String {
		write(bibliography, Format::Bibtex, &options())
	}

	/// An entry of type `misc` with the given key and fields.
	///
	/// # Inputs
	/// - `key`: the citation key.
	/// - `fields`: the names and values of the fields, in order.
	///
	/// # Output
	/// Returns the entry. Panics if the key or a field is invalid.
	fn entry(key: &str, fields: &[(&str, FieldValue)]) -> Entry {
		let mut entry = Entry::new(CitationKey::new(key).unwrap(), crate::EntryType::new("misc").unwrap());
		for (name, value) in fields {
			entry.add(*name, value.clone()).unwrap();
		}
		entry
	}

	/// A bibliography with one `misc` entry, with the key `k`.
	///
	/// # Inputs
	/// - `fields`: the names and values of the entry's fields, in order.
	///
	/// # Output
	/// Returns the bibliography.
	fn single(fields: &[(&str, FieldValue)]) -> Bibliography {
		let mut bibliography = Bibliography::new();
		bibliography.push(entry("k", fields));
		bibliography
	}

	/// The codes of the diagnostics of a failure.
	///
	/// # Inputs
	/// - `failure`: the failure to inspect.
	///
	/// # Output
	/// Returns the codes, in the order of the diagnostics.
	fn codes(failure: &Failure) -> Vec<&'static str> {
		failure.diagnostics.iter().map(Diagnostic::code).collect()
	}

	/// The BibTeX files that the round-trip tests read.
	///
	/// # Output
	/// Returns the files, each with strings, a preamble, a comment, entries, a `crossref`, and awkward values.
	fn corpus() -> Vec<String> {
		vec![
			"% note\n@string{jn = \"Example Journal\"}\n@preamble{\"\\newcommand{\\x}{y}\" # jn}\n\
             @comment{jabref-meta: x}\n@ARTICLE{a, Title = \"The {CMB} of K{\\\"o}ln\",\n \
             author = {van der Waals, J. D. and {Pierre Auger Collaboration} and Ford, Jr., H. \
             and {\\\"O}zg{\\\"u}r, A. and {\\\"O}rn Berg, M. and others},\n journal = jn # \" B\",\n \
             month = jan, note = {}, pages = {1--2}, title2 = {a_b},\n \
             abstract = {$a_b$ \\& 5\\% \\url{x_y#z} a~b \\ss{}a {\\'E}cole \\'{e}}}\n\
             @misc{child, crossref = {parent}}\n@misc{parent, year = 2026}"
				.to_owned(),
		]
	}

	#[test]
	fn theExampleOfTheModel() {
		let bibliography = bib("% checked by me\n@string{jn = \"Example Journal\"}\n\n@ARTICLE{example2026,\n\
             Title   = \"The {CMB} of K{\\\"o}ln\",\n\
             author  = {van der Waals, Johannes D. and {Pierre Auger Collaboration}},\n\
             journal = jn # \" B\",\n month   = jan,\n note    = {}\n}\n");
		let expected = "@string{jn = \"Example Journal\"}\n\n@article{example2026,\n\
                        \ttitle = {The {CMB} of Köln},\n\
                        \tauthor = {van der Waals, Johannes D. and {Pierre Auger Collaboration}},\n\
                        \tjournal = jn # \" B\",\n\tmonth = jan,\n\tnote = {}\n}\n";
		assert_eq!(canonical(&bibliography), expected);
	}

	/// BibTeX to model to BibTeX to model is stable, and so is the second rendering.
	#[test]
	fn roundTripsAreFixedPoints() {
		for file in corpus() {
			for options in [options(), accented()] {
				let first = write(&bib(&file), Format::Bibtex, &options);
				let second = bib(&first);
				assert_eq!(write(&second, Format::Bibtex, &options), first, "{file}");
				assert_eq!(bib(&write(&second, Format::Bibtex, &options)), second);
			}
		}
	}

	#[test]
	fn sixConversionsKeepTheModel() {
		for file in corpus() {
			let start = bib(&canonical(&bib(&file)));
			let json = write(&start, Format::Json, &options());
			let yaml = write(&start, Format::Yaml, &options());
			let fromJson = read(json.as_bytes(), Format::Json);
			let fromYaml = read(yaml.as_bytes(), Format::Yaml);
			assert_eq!(fromJson, start, "{file}");
			assert_eq!(fromYaml, start, "{file}");
			assert_eq!(write(&fromJson, Format::Yaml, &options()), yaml);
			assert_eq!(write(&fromYaml, Format::Json, &options()), json);
			assert_eq!(bib(&canonical(&fromJson)), start);
			assert_eq!(bib(&canonical(&fromYaml)), start);
		}
	}

	#[test]
	fn escapesOnlyWhereNeeded() {
		let title = r"a & b \& c 5% #1 x_y $p_1$ \url{a_b} a~b Köln – \\& {$_$}";
		let out = canonical(&single(&[("title", title.into())]));
		let expected = r"a \& b \& c 5\% \#1 x\_y $p_1$ \url{a_b} a~b Köln -- \\\& {$_$}";
		assert!(out.contains(&format!("title = {{{expected}}}")), "{out}");
		let out = canonical(&single(&[("url", "a_b&c%#--".into())]));
		assert!(out.contains("url = {a_b&c%#--}"), "{out}");
	}

	#[test]
	fn texAccents() {
		let bibliography = single(&[("title", "Über Šarčević é É ß ~ “x” α".into())]);
		let out = write(&bibliography, Format::Bibtex, &accented());
		let expected = r#"\"Uber \v{S}ar{\v{c}}evi{\'c} \'e \'E {\ss{}} ~ “x” α"#;
		assert!(out.contains(expected), "{out}");
		let back = bib(&out);
		assert_eq!(back, bibliography);
	}

	/// The spellings were checked with BibTeX 0.99e (TeX Live 2026).
	#[test]
	fn namesThatBibtexWouldMisread() {
		let person = |family: &str, prefix: Option<&str>, suffix: Option<&str>| {
			let owned = |p: Option<&str>| p.map(str::to_owned);
			Person::personal(family, None, owned(prefix), owned(suffix)).unwrap()
		};
		for (person, expected) in [(person("Van Beethoven", None, None), "Van{ }Beethoven"), (person("Ford", None, Some("III")), "Ford, III, {}"), (person("{Ö}rn Berg", None, None), r#"{\"O}rn{ }Berg"#)] {
			let names: FieldValue = NameList::new(vec![person], false).into();
			let bibliography = single(&[("author", names)]);
			let out = canonical(&bibliography);
			assert!(out.contains(&format!("author = {{{expected}}}")), "{out}");
			assert_eq!(bib(&out), bibliography);
		}
	}

	#[test]
	fn monthsAndMacros() {
		let text = "@string{jan = \"x\"}\n@misc{a, month = jan, note = {jan}}";
		let out = canonical(&bib(text));
		assert!(out.contains("month = jan") && bib(&out) == bib(text), "{out}");
		let mut defined = bib("@string{jan = \"x\"}");
		defined.push(entry("k", &[("month", "jan".into())]));
		assert!(canonical(&defined).contains("month = {jan}"));
		assert!(canonical(&single(&[("month", "Jan".into())])).contains("month = {Jan}"));

		let expand = RenderOptions { macros: MacroMode::Expand, ..options() };
		let source = bib("@string{a = \"Doe, J.\"}\n@misc{k, author = a, title = a # \" &\"}");
		let out = write(&source, Format::Bibtex, &expand);
		assert_eq!(out, "@misc{k,\n\tauthor = {Doe, J.},\n\ttitle = {Doe, J. \\&}\n}\n");
	}

	#[test]
	fn parentsFollowChildren() {
		let text = "@misc{p, year = 1}\n@misc{x,}\n@misc{c, crossref = {P}}";
		let keys: Vec<_> = bib(&canonical(&bib(text))).entries().iter().map(|e| e.key().to_string()).collect();
		assert_eq!(keys, ["x", "c", "p"]);
	}

	#[test]
	fn lossesBlockUnlessAllowed() {
		let allow = RenderOptions { allowLoss: LossPolicy::AllowAll, ..options() };
		for (value, code) in [(r"a} b", "convert.lossBraces"), (r"set \{x", "convert.lossBraces"), ("a\n\nb", "convert.lossWhitespace"), (" a", "convert.lossWhitespace")] {
			for field in ["title", "url"] {
				let bibliography = single(&[(field, value.into())]);
				let failure = render(&bibliography, Format::Bibtex, &options()).unwrap_err();
				assert_eq!(codes(&failure), [code], "{value:?}");
				let out = write(&bibliography, Format::Bibtex, &allow);
				bib(&out);
			}
		}
		let mut bibliography = Bibliography::new();
		bibliography.commentsMut().push("} {".to_owned());
		let failure = render(&bibliography, Format::Bibtex, &options()).unwrap_err();
		assert_eq!(codes(&failure), ["convert.lossComments"]);

		let mut extended = single(&[]);
		extended.extensionsMut().insert("a".into(), 1.into());
		let failure = render(&extended, Format::Bibtex, &options()).unwrap_err();
		assert_eq!(codes(&failure), ["convert.lossExtensions"]);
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
		let failure = render(&bibliography, Format::Bibtex, &options()).unwrap_err();
		assert_eq!(codes(&failure), ["convert.unfaithful"]);
	}

	/// The default options, with the loss `code` allowed.
	///
	/// # Inputs
	/// - `code`: the code of the loss to allow.
	///
	/// # Output
	/// Returns the options.
	fn allowing(code: &str) -> RenderOptions {
		RenderOptions { allowLoss: LossPolicy::Allow([code.to_owned()].into()), ..options() }
	}

	/// A value that is the macro `name`.
	///
	/// # Inputs
	/// - `name`: the name of the macro.
	///
	/// # Output
	/// Returns the value.
	fn reference(name: &str) -> FieldValue {
		FieldValue::fromPieces(vec![Piece::Macro(name.into())]).unwrap()
	}

	/// Adds the `@string` definition `name` to `bibliography`.
	///
	/// # Inputs
	/// - `bibliography`: the bibliography to add to.
	/// - `name`: the name of the macro.
	/// - `value`: the value of the macro.
	fn define(bibliography: &mut Bibliography, name: &str, value: FieldValue) {
		let definition = StringDefinition::new(name, value).unwrap();
		bibliography.pushString(definition).unwrap();
	}

	#[test]
	fn anAllowedLossDoesNotDisableTheReadBack() {
		let mut bibliography = Bibliography::new();
		define(&mut bibliography, "x", reference("jan"));
		define(&mut bibliography, "jan", "J".into());
		bibliography.extensionsMut().insert("a".into(), 1.into());
		let allow = allowing("convert.lossExtensions");
		let failure = render(&bibliography, Format::Bibtex, &allow).unwrap_err();
		assert!(codes(&failure).contains(&"convert.unfaithful"));

		let text = "@string{j=\"x\"}\n@misc{a, t = j}\n@string{j=\"y\"}\n@misc{b, t = j}";
		let document = parseSource(text.as_bytes()).unwrap();
		let lowered = document.lower(&ParseOptions::default()).unwrap().value;
		let mut new = entry("c", &[]);
		new.extensionsMut().insert("a".into(), 1.into());
		let edits = [Edit::SetField { entry: 1, name: "u".into(), value: reference("j") }, Edit::Append(new)];
		let failure = document.edit(&lowered, &edits, &allow).unwrap_err();
		assert!(codes(&failure).contains(&"convert.unfaithful"));

		// A lost value does not excuse the rest.
		let mut bibliography = single(&[("title", "a  b".into())]);
		define(&mut bibliography, "x", reference("jan"));
		define(&mut bibliography, "jan", "J".into());
		let allow = allowing("convert.lossWhitespace");
		let failure = render(&bibliography, Format::Bibtex, &allow).unwrap_err();
		assert!(codes(&failure).contains(&"convert.unfaithful"));

		// Losses of every kind, each compared after it.
		let mut bibliography = single(&[("title", " a}  b ".into()), ("note", reference("x"))]);
		define(&mut bibliography, "x", " c} ".into());
		bibliography.pushPreamble("d}").unwrap();
		bibliography.commentsMut().push("} {".to_owned());
		bibliography.commentsMut().push("kept".to_owned());
		let allow = RenderOptions { allowLoss: LossPolicy::AllowAll, ..options() };
		write(&bibliography, Format::Bibtex, &allow);
	}

	#[test]
	fn everyMathDelimiterIsMathToReaderAndWriter() {
		for title in [r"$$50 \% x$$", r"\(50 \% x\)", r"\[50 \& x\]", r"\ensuremath{50 \%}", r"\cite{a_b} \doi{10.1/a_b%c} \label{a--b} \ref*{x_#}"] {
			let source = bib(&format!("@misc{{k, title = {{{title}}}}}"));
			assert_eq!(source.entries()[0].get("title"), Some(&title.into()));
			let out = canonical(&source);
			assert!(out.contains(&format!("title = {{{title}}}")), "{out}");
		}
		let out = canonical(&single(&[("title", r"\cite[a & b]{c_d} e_f".into())]));
		assert!(out.contains(r"\cite[a \& b]{c_d} e\_f"), "{out}");
	}

	#[test]
	fn anUnmatchedDelimiterIsOrdinaryText() {
		for (title, written) in [(r"\( 5 & more", r"\( 5 \& more"), (r"\[ 5 # more", r"\[ 5 \# more"), (r"{\( a_b} \)", r"{\( a\_b} \)")] {
			let source = bib(&format!("@misc{{k, title = {{{title}}}}}"));
			let out = canonical(&source);
			assert!(out.contains(&format!("title = {{{written}}}")), "{out}");
			assert_eq!(bib(&out).entries(), source.entries());
		}
	}

	#[test]
	fn aLoneDollarIsNeverSilent() {
		for (title, written) in [(r"costs $5 & more", r"costs \$5 \& more"), (r"$$ 5 % $x_1$", r"\$\$ 5 \% $x_1$"), (r"{a $} b_c $d_e$", r"{a \$} b\_c $d_e$")] {
			let source = single(&[("title", title.into())]);
			let failure = render(&source, Format::Bibtex, &options()).unwrap_err();
			assert_eq!(codes(&failure), ["convert.lossText"]);
			let out = write(&source, Format::Bibtex, &allowing("convert.lossText"));
			assert!(out.contains(&format!("title = {{{written}}}")), "{out}");
		}
		let source = bib("@misc{k, author = {Doe, A$}}");
		let failure = render(&source, Format::Bibtex, &options()).unwrap_err();
		assert_eq!(codes(&failure), ["convert.lossText"]);
		let out = write(&source, Format::Bibtex, &allowing("convert.lossText"));
		assert!(out.contains(r"A\$"), "{out}");
		// Verbatim fields and arguments are not TeX text.
		let out = canonical(&single(&[("url", "a$b".into()), ("title", r"\url{a$b}".into())]));
		assert!(out.contains("{a$b}") && out.contains(r"\url{a$b}"), "{out}");
	}

	#[test]
	fn mathRunsAcrossPiecesForReaderAndWriter() {
		let text = "@misc{k, title = \"a_b $x--\" # jan # \" \\& y_1$ c--d\"}";
		let source = bib(text);
		let pieces = vec![Piece::Text("a_b $x--".into()), Piece::Macro("jan".into()), Piece::Text(r" \& y_1$ c–d".into())];
		let value = FieldValue::fromPieces(pieces).unwrap();
		assert_eq!(source.entries()[0].get("title"), Some(&value));
		let out = canonical(&source);
		let written = r#"title = "a\_b $x--" # jan # " \& y_1$ c--d""#;
		assert!(out.contains(written), "{out}");
		assert_eq!(bib(&out).entries(), source.entries());
	}

	#[test]
	fn trailingCommasAreDroppedFromBibtexNames() {
		let text = "@misc{k, author = {Doe, Jane, and Roe, Richard}, editor = {Jane Doe,}}";
		let parsed = parse(text.as_bytes(), Format::Bibtex, &ParseOptions::default()).unwrap();
		let dropped = parsed.diagnostics.iter();
		let dropped = dropped.filter(|d| d.code() == "name.trailingComma");
		assert_eq!(dropped.count(), 2);
		let out = canonical(&parsed.value);
		assert!(out.contains("author = {Doe, Jane and Roe, Richard}"), "{out}");
		assert!(out.contains("editor = {Doe, Jane}"), "{out}");
	}

	#[test]
	fn expansionCompressesWhiteSpaceAsBibtexDoes() {
		let source = bib("@string{a=\"x \"}\n@misc{k, title = a # \" y\", note = a, author = a}");
		let expand = RenderOptions { macros: MacroMode::Expand, ..options() };
		assert_eq!(write(&source, Format::Bibtex, &expand), "@misc{k,\n\ttitle = {x y},\n\tnote = {x},\n\tauthor = {x}\n}\n");
	}

	#[test]
	fn expansionIsBoundedOverAllValues() {
		let mut bibliography = Bibliography::new();
		define(&mut bibliography, "a", "x".repeat(1 << 23).into());
		for i in 0..9 {
			bibliography.push(entry(&format!("k{i}"), &[("note", reference("a"))]));
		}
		let expand = RenderOptions { macros: MacroMode::Expand, ..options() };
		for format in [Format::Bibtex, Format::Json, Format::Yaml] {
			let failure = render(&bibliography, format, &expand).unwrap_err();
			assert_eq!(codes(&failure), ["bibtex.expansionLimit"], "{format:?}");
		}
	}

	#[test]
	fn tooManySyntaxErrorsLoseNothingUnnoticed() {
		let text = format!("{}@misc{{late,}}", "@ \n".repeat(1000));
		for permissive in [false, true] {
			let options = ParseOptions { permissive, ..ParseOptions::default() };
			let failure = parse(text.as_bytes(), Format::Bibtex, &options).unwrap_err();
			assert!(codes(&failure).contains(&"bibtex.tooManyErrors"));
		}
		// With nothing left to read, nothing is lost.
		let options = ParseOptions { permissive: true, ..ParseOptions::default() };
		parse("@ \n".repeat(1000).as_bytes(), Format::Bibtex, &options).unwrap();
	}

	/// Reformats `text`, and checks that reformatting the result changes nothing.
	///
	/// # Inputs
	/// - `text`: the BibTeX text to reformat.
	/// - `parse`: the options for reading `text`.
	/// - `options`: the rendering options.
	///
	/// # Output
	/// Returns the reformatted text. Panics if the result is not stable, or if free text was lost.
	fn formatWith(text: &str, parse: &ParseOptions, options: &RenderOptions) -> String {
		let done = reformat(text.as_bytes(), parse, options).unwrap_or_else(|e| panic!("{e}"));
		let out = String::from_utf8(done.value).unwrap();
		assert!(!done.diagnostics.iter().any(|d| d.code() == "bibtex.lossFreeText"));
		let again = reformat(out.as_bytes(), parse, options).unwrap();
		assert_eq!(String::from_utf8(again.value).unwrap(), out, "{text:?}");
		out
	}

	/// Reformats `text` with the default options, as [`formatWith`] does.
	///
	/// # Inputs
	/// - `text`: the BibTeX text to reformat.
	///
	/// # Output
	/// Returns the reformatted text.
	fn formatted(text: &str) -> String {
		formatWith(text, &ParseOptions::default(), &options())
	}

	#[test]
	fn formattingKeepsTextAndOrder() {
		let text = "\u{feff}\r\n% header\r\n%  second\r\n\r\n\r\n@Misc(b, Title = \"B\") % why\r\n\
                    % above a\r\n@misc{a,}\r\n@comment {jabref}\r\n  indented\r\n\r\n\
                    @string{j = {J}}\r\n@STRING{k = j}\r\n@preamble{\"p\"}\r\n@comment a remark\r\n\r\n";
		let expected = "% header\n%  second\n\n@misc{b,\n\ttitle = {B}\n} % why\n% above a\n\
                        @misc{a,\n}\n\n@comment{jabref}\n  indented\n\n@string{j = \"J\"}\n\
                        @string{k = j}\n\n@preamble{\"p\"}\n@comment a remark\n";
		assert_eq!(formatted(text), expected);
		assert_eq!(formatted(""), "");
		assert_eq!(formatted(" \n% only\n\n"), "% only\n");
		assert_eq!(formatted("% @misc{x,}\n"), "% @misc{x,\n}\n");
	}

	/// Without free text, and in the order that `render` gives, the two agree.
	#[test]
	fn formattingTheCorpusKeepsTheModel() {
		for file in corpus() {
			for options in [options(), accented()] {
				let out = formatWith(&file, &ParseOptions::default(), &options);
				let render = write(&bib(&file), Format::Bibtex, &options);
				assert_eq!(bib(&out), bib(&render));
				assert_eq!(formatWith(&render, &ParseOptions::default(), &options), render);
			}
		}
	}

	#[test]
	fn formattingMovesAParentWithItsText() {
		let text = "% the volume\n@book{p, title = {P}} % end\n\n% kept here\n\n\
                    @misc{c, crossref = {p}}\n\n@comment{last}\n";
		let expected = "% kept here\n\n@misc{c,\n\tcrossref = {p}\n}\n% the volume\n\
                        @book{p,\n\ttitle = {P}\n} % end\n\n@comment{last}\n";
		assert_eq!(formatted(text), expected);
		// In a cycle, and with a comment on the line of an entry that stays.
		formatted("@misc{a, crossref = {b}} % a\n@misc{b, crossref = {a}}\n@misc{c,} % c\n");
	}

	#[test]
	fn formattingMacros() {
		let text = "@misc{a, month = jan}\n@string{jan = \"x\"}\n@misc{b, month = jan}\n";
		let out = formatted(text);
		assert_eq!(bib(&out), bib(text));
		let text = "@string{j = \"J\"}\n% note\n@misc{a, journal = j}\n";
		let expand = RenderOptions { macros: MacroMode::Expand, ..options() };
		let out = formatWith(text, &ParseOptions::default(), &expand);
		assert_eq!(out, "% note\n@misc{a,\n\tjournal = {J}\n}\n");
	}

	#[test]
	fn formattingKeepsWhatCouldNotBeParsed() {
		let permissive = ParseOptions { permissive: true, ..ParseOptions::default() };
		let text = "@misc{a,}\n\n@misc{bad, x = }\n\n@misc{b,}\n";
		let out = formatWith(text, &permissive, &options());
		assert_eq!(out, "@misc{a,\n}\n\n@misc{bad, x = }\n\n@misc{b,\n}\n");
		assert!(reformat(text.as_bytes(), &ParseOptions::default(), &options()).is_err());
	}

	#[test]
	fn aForeignLoweringIsRefused() {
		let long = parseSource(b"@misc{a, t = {1}}\n@misc{b, t = {2}, u = {3}}").unwrap();
		let lowered = long.lower(&ParseOptions::default()).unwrap().value;
		for other in ["@misc{a, t = {1}}", "", "@misc{c, t = {1}}\n@misc{b, t = {2}, u = {3}}"] {
			let document = parseSource(other.as_bytes()).unwrap();
			let edits = [set(1, "t", "x")];
			let failure = document.edit(&lowered, &edits, &options()).unwrap_err();
			assert_eq!(codes(&failure), ["bibtex.editTarget"], "{other:?}");
		}
		let mut changed = lowered.clone();
		changed.bibliography.entriesMut().pop();
		let failure = long.edit(&changed, &[set(0, "t", "x")], &options()).unwrap_err();
		assert_eq!(codes(&failure), ["bibtex.editTarget"]);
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
	/// Returns [Failure] if the edit fails. Panics if `text` does not parse.
	fn edit(text: &str, edits: &[Edit]) -> Result<String, Failure> {
		let document = parseSource(text.as_bytes()).unwrap();
		let lowered = document.lower(&ParseOptions::default()).unwrap().value;
		let out = document.edit(&lowered, edits, &options())?;
		Ok(String::from_utf8(out.value).unwrap())
	}

	/// An edit that sets a text field.
	///
	/// # Inputs
	/// - `entry`: the position of the entry.
	/// - `name`: the name of the field.
	/// - `value`: the text of the field.
	///
	/// # Output
	/// Returns the [`Edit::SetField`].
	fn set(entry: usize, name: &str, value: &str) -> Edit {
		Edit::SetField { entry, name: name.to_owned(), value: value.into() }
	}

	/// An edit that removes a field.
	///
	/// # Inputs
	/// - `entry`: the position of the entry.
	/// - `name`: the name of the field.
	///
	/// # Output
	/// Returns the [`Edit::RemoveField`].
	fn remove(entry: usize, name: &str) -> Edit {
		Edit::RemoveField { entry, name: name.to_owned() }
	}

	#[test]
	fn noEditChangesNoByte() {
		for file in corpus() {
			let file = format!("\u{feff}{}", file.replace('\n', "\r\n"));
			assert_eq!(edit(&file, &[]).unwrap(), file);
			// Setting a value to what it is changes nothing either.
			let lowered = parseSource(file.as_bytes()).unwrap().lower(&ParseOptions::default()).unwrap().value;
			let same: Vec<Edit> = lowered.bibliography.entries().iter().enumerate().flat_map(|(entry, e)| e.fields().iter().map(move |(name, value)| Edit::SetField { entry, name: name.to_owned(), value: value.clone() })).collect();
			assert_eq!(edit(&file, &same).unwrap(), file);
		}
	}

	/// A file with CRLF line endings, a comment, two entries and a blank line, for the edit tests.
	const sampleFile: &str = "% mine\r\n@ARTICLE{a,\r\n    Title   = \"Old\",\r\n    year    = 2025\r\n}\r\n\
                        \r\n% theirs\r\n@misc(b, note={n})\r\n";

	#[test]
	fn editsRewriteOnlyTheirNodes() {
		let out = edit(sampleFile, &[set(0, "title", "R&D")]).unwrap();
		assert_eq!(out, sampleFile.replace("\"Old\"", "{R\\&D}"));

		let out = edit(sampleFile, &[set(0, "volume", "3")]).unwrap();
		assert_eq!(out, sampleFile.replace("2025", "2025,\r\n    volume = {3}"));

		let out = edit(sampleFile, &[remove(0, "year"), set(0, "doi", "x")]).unwrap();
		assert_eq!(out, sampleFile.replace("year    = 2025", "doi = {x}"));

		let out = edit(sampleFile, &[remove(0, "title")]).unwrap();
		assert_eq!(out, sampleFile.replace("\r\n    Title   = \"Old\",", ""));

		let out = edit(sampleFile, &[set(1, "year", "1")]).unwrap();
		assert_eq!(out, sampleFile.replace("note={n}", "note={n} year = {1}").replace("{n} year", "{n}, year"));

		let key = CitationKey::new("c").unwrap();
		let out = edit(sampleFile, &[Edit::SetKey { entry: 1, key }]).unwrap();
		assert_eq!(out, sampleFile.replace("misc(b", "misc(c"));

		let out = edit(sampleFile, &[Edit::Remove { entry: 0 }]).unwrap();
		let start = sampleFile.find('@').unwrap();
		let end = sampleFile.find("\r\n\r\n%").unwrap();
		assert_eq!(out, format!("{}{}", &sampleFile[..start], &sampleFile[end..]));

		let new = entry("d", &[("title", "T".into())]);
		let out = edit(sampleFile, &[Edit::Append(new)]).unwrap();
		assert_eq!(out, format!("{sampleFile}\r\n@misc{{d,\r\n\ttitle = {{T}}\r\n}}\r\n"));

		let empty = "@misc{a}\n@misc{b,}";
		let out = edit(empty, &[set(0, "year", "1"), set(1, "year", "2")]).unwrap();
		assert_eq!(out, "@misc{a,\n\tyear = {1}}\n@misc{b,\n\tyear = {2}}");

		assert!(edit(sampleFile, &[remove(0, "nothing")]).is_err());
		assert!(edit(sampleFile, &[set(7, "year", "1")]).is_err());
	}

	#[test]
	fn editsUseTheNamesOfTheFile() {
		let text = "@string{j=\"x\"}\n@misc{a, t = j}\n@string{j=\"y\"}\n@misc{b, t = j}";
		let value = |name: &str| FieldValue::fromPieces(vec![Piece::Macro(name.into())]).unwrap();
		let change = |entry, name: &str| Edit::SetField { entry, name: "u".into(), value: value(name) };
		let out = edit(text, &[change(1, "j_2")]).unwrap();
		assert_eq!(out, text.replace("@misc{b, t = j}", "@misc{b, t = j, u = j}"));
		// The first `j` cannot be referred to below the second.
		let failure = edit(text, &[change(1, "j")]).unwrap_err();
		assert_eq!(codes(&failure), ["convert.unfaithful"]);
	}
}
