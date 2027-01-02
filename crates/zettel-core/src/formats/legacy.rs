//! The layout written by Zettel.jl 2.x, shared by JSON and YAML: a bare array of `{key, type, fields}` objects (or one such object), with names as strings (docs/design/model.md section 4.3).
//!
//! Zettel.jl 2.x accepts a name array only in [`personFields`], so other name lists are written as one string.
//! It also rejects a file with a repeated key, so none is written.

use std::collections::HashSet;

use super::json::{Node, Reader, Writer, getEntryHead};
use crate::names::{NameListBuilder, NameOptions, formatName, isCollaborationField, parseNameList, protectCollaborationsInPlace, spellName, splitNameList};
use crate::{Bibliography, Failure, FieldValue, NameList, Person, Severity};


// --------------------------------------------------------------------------------------------- //
//
/// The fields, spelt exactly so, in which Zettel.jl 2.x reads a name array (`_personFieldNames` in its `src/entry.jl`).
const personFields: [&str; 6] = ["author", "editor", "translator", "collaboration", "externalauthor", "collaborationauthor"];


// --------------------------------------------------------------------------------------------- //
//                                            reading                                            //
// --------------------------------------------------------------------------------------------- //


/// Reads each entry of a Zettel.jl array into `bibliography`.
///
/// An entry that cannot be read is skipped, and its error is already reported to `reader`.
///
/// # Inputs
/// - `reader`: the reader that keeps the diagnostics.
/// - `items`: the entry objects, in order.
/// - `bibliography`: the bibliography to fill.
pub(super) fn readEntries(reader: &mut Reader<'_>, items: &[Node], bibliography: &mut Bibliography) {
	for (i, node) in items.iter().enumerate() {
		if let Some(entry) = reader.readEntry(i, node) {
			bibliography.push(entry);
		}
	}
}


// --------------------------------------------------------------------------------------------- //
//
/// A name list under construction, reporting to the document reader.
#[derive(Default)]
pub(super) struct Names(NameListBuilder);

impl Names {
	/// Adds a person to the list, reporting any problem to `reader`.
	///
	/// # Inputs
	/// - `reader`: the reader that keeps the diagnostics.
	/// - `person`: the person to add.
	pub(super) fn push(&mut self, reader: &mut Reader<'_>, person: Person) {
		self.0.push(person, &mut buildReporter(reader));
	}

	/// Marks the list as truncated by `others`, reporting any problem to `reader`.
	///
	/// # Inputs
	/// - `reader`: the reader that keeps the diagnostics.
	pub(super) fn markTruncated(&mut self, reader: &mut Reader<'_>) {
		self.0.markTruncated(&mut buildReporter(reader));
	}

	/// Reads one item of a name array, which is one name.
	///
	/// # Inputs
	/// - `reader`: the reader that keeps the diagnostics.
	/// - `field`: the name of the field, for the messages.
	/// - `text`: the item as written.
	///
	/// # Output
	/// Returns `Some(())` when the item is read.
	/// Returns `None` when it is refused, and the caller then stops reading the array.
	pub(super) fn readItem(&mut self, reader: &mut Reader<'_>, field: &str, text: &str) -> Option<()> {
		let options = getNameOptions(reader);
		return self.0.readItem(field, text, options, &mut buildReporter(reader));
	}

	/// Returns the name list built so far.
	///
	/// # Output
	/// Returns the list of the names pushed, with `others` if it was marked.
	pub(super) fn finish(self) -> NameList {
		return self.0.finish();
	}
}


// --------------------------------------------------------------------------------------------- //
//
/// Builds the options of the name parser.
///
/// Name strings of JSON and YAML are free text, so an ambiguous one is reported.
///
/// # Inputs
/// - `reader`: the reader whose options apply.
///
/// # Output
/// Returns the name options, permissive when the reader is, with ambiguous names warned about.
fn getNameOptions(reader: &Reader<'_>) -> NameOptions {
	return NameOptions { permissive: reader.options.permissive, warnAmbiguous: true };
}


// --------------------------------------------------------------------------------------------- //
//
/// Routes the messages of the name parser to `reader`.
///
/// # Inputs
/// - `reader`: the reader that keeps the diagnostics.
///
/// # Output
/// Returns a callback that records an error as an error, and any other severity as a warning.
fn buildReporter(reader: &mut Reader<'_>) -> impl FnMut(Severity, &'static str, String) {
	return |severity, code, message| match severity {
		Severity::Error => reader.reportError(code, message),
		_ => reader.warn(code, message),
	};
}


// --------------------------------------------------------------------------------------------- //
//
/// Reads a name field given as one string, with names separated by `and`.
///
/// # Inputs
/// - `reader`: the reader that keeps the diagnostics.
/// - `field`: the name of the field, for the messages.
/// - `line`: the text of the field.
///
/// # Output
/// Returns the name list, or `None` when the line cannot be read.
pub(super) fn readNameLine(reader: &mut Reader<'_>, field: &str, line: &str) -> Option<NameList> {
	let options = getNameOptions(reader);
	return parseNameList(field, line, options, buildReporter(reader));
}


// --------------------------------------------------------------------------------------------- //
//                                            writing                                            //
// --------------------------------------------------------------------------------------------- //


/// Writes the bare array.
/// Whatever the layout cannot hold is a loss.
///
/// Macros cause a loss unless they are expanded, and then only a note is kept.
/// Preambles, comments and `extensions` each cause a loss.
/// A repeated key is refused, because Zettel.jl rejects such a file.
/// Name lists are written as arrays only in [`personFields`], and as one string otherwise, with `others` appended when the list is truncated.
/// Losses are recorded on `writer`, and the conversion is blocked later by [`encodeNode`](super::json::encodeNode) unless the loss policy allows them.
///
/// # Inputs
/// - `writer`: the writer that keeps the diagnostics and the loss policy.
///
/// # Output
/// Returns the array of entry objects.
///
/// # Errors
/// Returns [`Failure`] if a value cannot be resolved.
pub(super) fn write(writer: &mut Writer<'_>) -> Result<Node, Failure> {
	writer.loseDocumentParts("Zettel.jl files");
	let bibliography = writer.bibliography;

	let mut keys = HashSet::new();
	for entry in bibliography.getEntries() {
		let key = entry.getKey().getStr();
		if ! keys.insert(key) {
			let message = format!("the key {key:?} is repeated: Zettel.jl rejects such a file");
			writer.refuse("convert.duplicateKey", message, key);
		}
	}

	let mut entries = Vec::with_capacity(bibliography.getEntries().len());
	for entry in bibliography.getEntries() {
		let key = entry.getKey().getStr();
		if ! entry.getExtensions().is_empty() {
			let message = "Zettel.jl files cannot hold `extensions`".to_owned();
			writer.lose("convert.lossExtensions", message, Some(key));
		}
		let mut fields = Vec::with_capacity(entry.getFields().len());
		for (field, value) in entry.getFields().iter() {
			let node = match value {
				FieldValue::Names(list) => {
					let collaboration = isCollaborationField(field);
					let mut names = Vec::new();
					for person in list.getNames() {
						let text = formatName(person, collaboration).unwrap_or_else(|| {
							let text = spellName(person);
							writer.lose("convert.lossName", format!("{field}: the name {text:?} would be read differently"), Some(key));
							return text;
						});
						names.push(text);
					}
					if list.isTruncated() {
						names.push("others".to_owned());
					}
					// Zettel.jl joins an array into this line.
					protectCollaborationsInPlace(field, &mut names);
					let line = names.join(" and ");
					if ! names.is_empty() && ! splitNameList(field, &line).iter().eq(names.iter()) {
						writer.lose("convert.lossName", format!("{field}: the names run together when joined by `and`"), Some(key));
					}
					if personFields.contains(&field) { Node::Array(names.into_iter().map(Node::String).collect()) } else { Node::String(line) }
				}
				FieldValue::Expression(_) if personFields.contains(&field) => {
					let line = writer.resolve(value)?;
					let names = splitNameList(field, &line).into_iter().filter(|n| ! n.is_empty());
					Node::Array(names.map(Node::buildString).collect())
				}
				_ => Node::String(writer.resolve(value)?),
			};
			fields.push((field.to_owned(), node));
		}
		let mut members = getEntryHead(entry);
		members.push(("fields", Node::Object(fields)));
		entries.push(Node::buildObject(members));
	}
	return Ok(Node::Array(entries));
}


// --------------------------------------------------------------------------------------------- //
//                                             tests                                             //
// --------------------------------------------------------------------------------------------- //


#[cfg(test)]
#[path = "../../tests/unit/formats/legacy.rs"]
mod tests;


// --------------------------------------------------------------------------------------------- //
