//! What the commands that change single items of a BibTeX file share: `add`, `remove`, and `rename`.
//!
//! The file is read once, and written only where the edits of a plan say, with `SourceDocument::edit`.

use std::path::{Path, PathBuf};

use zettel_core::formats::bibtex::{Edit, Lowered};
use zettel_core::operations::execute::FormatName;
use zettel_core::{Failure, LossPolicy, ParseOptions, RenderOptions, SourceDocument, parseSource};

use super::Session;
use super::job::{Destination, writeTo};
use crate::diagnostics::{buildFailure, buildUsageFailure};
use crate::files;


// --------------------------------------------------------------------------------------------- //
//
/// A BibTeX file that has been read for editing.
///
/// `lowered` is what the file describes.
pub struct BibFile {
	path: PathBuf,
	text: String,
	document: SourceDocument,
	pub lowered: Lowered,
	inPlace: bool,
}


impl BibFile {
	/// Reads the file.
	/// What the model cannot hold stays in the file, since only the edited parts are rewritten.
	///
	/// # Inputs
	/// - `path`: the file, or `-` for standard input.
	/// - `inPlace`: whether the command is to change the file.
	/// - `session`: receives the diagnostics of the reading, and the name of the file.
	///
	/// # Output
	/// Returns the file.
	///
	/// # Errors
	/// Returns [Failure] with a usage error for `--in-place` on standard input or a file of another format, and when the file cannot be read as BibTeX.
	pub fn open(path: &Path, inPlace: bool, session: &mut Session) -> Result<Self, Failure> {
		if files::isDash(path) && inPlace {
			return Err(buildUsageFailure("--in-place cannot replace standard input"));
		}
		if files::formatOfPath(path).is_some_and(|format| format != FormatName::Bibtex) {
			return Err(buildUsageFailure(format!("this command works on BibTeX files only: {} is not one", path.display())));
		}
		session.source = Some(files::display(path));
		let text = files::readText(path)?;
		let document = parseSource(text.as_bytes())?;
		let lowered = document.lower(&ParseOptions { permissive: true, ..ParseOptions::default() })?;
		session.diagnostics.extend(lowered.diagnostics.into_iter().filter(|d| d.getCode() != "bibtex.lossFreeText"));
		return Ok(Self { path: path.to_path_buf(), text, document, lowered: lowered.value, inPlace });
	}

	/// Builds the edited text, and writes it with `--in-place` if there is an edit.
	/// The text is built in a preview too, so that a preview fails where the change would.
	///
	/// # Inputs
	/// - `edits`: the changes.
	/// - `allowLoss`: the losses that the user accepts.
	/// - `session`: receives the diagnostics of the writing.
	///
	/// # Output
	/// Returns whether the file was written.
	///
	/// # Errors
	/// Returns [Failure] when the edit is refused, when the file has changed since it was read, or when it cannot be written.
	pub fn apply(&self, edits: &[Edit], allowLoss: LossPolicy, session: &mut Session) -> Result<bool, Failure> {
		let edited = self.document.edit(&self.lowered, edits, &RenderOptions { allowLoss, ..RenderOptions::default() })?;
		session.diagnostics.extend(edited.diagnostics);
		if ! self.inPlace || edits.is_empty() {
			return Ok(false);
		}
		// An editor may have saved the file in the meantime.
		if files::readText(&self.path)? != self.text {
			return Err(buildFailure("cli.io.changed", format!("nothing is written: {} was changed by another program in the meantime", self.path.display())));
		}
		writeTo(&Destination::File { path: self.path.clone(), inPlace: true }, &edited.value)?;
		return Ok(true);
	}
}


// --------------------------------------------------------------------------------------------- //
//
/// Makes a line safe for a terminal, which would obey the control characters of a value.
///
/// # Inputs
/// - `line`: the line.
///
/// # Output
/// Returns `line` with a space for each line break or tab, and with `\u{FFFD}` for any other control character.
pub fn cleanLine(line: &str) -> String {
	return line.chars().map(|c| if c.is_whitespace() { ' ' } else if c.is_control() { '\u{FFFD}' } else { c }).collect();
}


// --------------------------------------------------------------------------------------------- //
//                                             tests                                             //
// --------------------------------------------------------------------------------------------- //


#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn aLineHoldsNoControlCharacters() {
		assert_eq!(cleanLine("a\u{1b}[31mb\r\n\tc\u{7}"), "a\u{FFFD}[31mb   c\u{FFFD}");
	}
}


// --------------------------------------------------------------------------------------------- //
