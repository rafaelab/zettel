//! The library behind the `zettel` program: it reads bibliographies in BibTeX, JSON, and YAML, works on them, and writes them.
//!
//! These pages are the reference for programmers who call the library from Rust.
//! If you only use the program, read the guide instead: the book in `docs/book` of the repository.
//!
//! # What it is for
//!
//! A bibliography file is text.
//! To check it, sort it, or merge it with another, a program needs it as data: entries, each with a citation key, a type, and fields.
//! That data is called the *model* here.
//! This crate turns text into the model, operates on it, and turns it back into text.
//!
//! It does no file or network access, prints nothing, and holds no global state.
//! Your program reads and saves the files.
//! Problems do not appear on the screen either: they come back to you as *diagnostics*, each with a fixed code.
//!
//! # Where to start
//!
//! [`parse`] turns bytes into a [`Bibliography`], and [`render`] turns a [`Bibliography`] into bytes.
//!
//! ```
//! use zettel_core::{Format, ParseOptions, RenderOptions, parse, render};
//!
//! let text = r#"@phdthesis{finsler1918a,
//!     author = {Finsler, Paul},
//!     title  = {\"Uber Kurven und Fl\"achen in allgemeinen R\"aumen},
//!     school = {Universit\"at G\"ottingen},
//!     year   = {1918}
//! }"#;
//!
//! let read = parse(text.as_bytes(), Format::Bibtex, &ParseOptions::default())?;
//! let entry = &read.value.getEntries()[0];
//! assert_eq!(entry.getKey().getStr(), "finsler1918a");
//!
//! // The TeX accents are now letters.
//! let school = entry.get("school").and_then(|value| value.getTextValue());
//! assert_eq!(school, Some("Universität Göttingen"));
//!
//! let json = render(&read.value, Format::Json, &RenderOptions::default())?;
//! assert!(json.value.starts_with(b"{"));
//! # Ok::<(), zettel_core::Failure>(())
//! ```
//!
//! If you would rather describe the whole task at once (the operation, the input texts, and the output format), use [`execute`], which takes a [`Request`] and returns a [`Response`].
//!
//! # Reading order
//!
//! 1. [`model`]: what a bibliography is once it has been read.
//! 2. [`formats`]: how each file format becomes the model, and back.
//! 3. [`operations`]: what you can do with the model, from checking to merging.
//! 4. [`error`]: how problems are reported.
//!
//! The other modules serve particular needs, and you can leave them until you have one.
//!
//! - [`names`]: splitting lists of authors into persons, and each name into its parts.
//! - [`tex`]: converting between TeX commands, such as `\"o`, and the letters that they stand for.
//! - [`latex`]: reading the `.aux` and `.bbl` files of LaTeX, and writing a `.bbl`.

#![forbid(unsafe_code)]

mod collaborations;
pub mod error;
pub mod formats;
pub mod latex;
pub mod model;
pub mod names;
pub mod operations;
pub mod tex;

use std::collections::BTreeSet;

pub use error::{Diagnostic, Failure, Location, ModelError, Parsed, Severity};
pub use formats::bibtex::{SourceDocument, parseSource};
pub use model::*;
pub use operations::execute::{Request, Response, execute};


// --------------------------------------------------------------------------------------------- //
//                                      formats and options                                      //
// --------------------------------------------------------------------------------------------- //


/// An interchange format.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
	/// BibTeX.
	Bibtex,
	/// JSON.
	Json,
	/// JSON Lines: one entry per line.
	Jsonl,
	/// YAML.
	Yaml,
}


// --------------------------------------------------------------------------------------------- //
//
/// Options of [`parse`].
/// The default is strict.
///
/// With `permissive` set, what can be repaired is repaired, and every repair is reported.
/// `nameFields` lists the fields whose values are person names.
/// A version 1 document states its own, the standard ones and those of its `nameFields`, and does not use this set.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ParseOptions {
	pub permissive: bool,
	pub nameFields: NameFields,
}


// --------------------------------------------------------------------------------------------- //
//
/// Shape of JSON and YAML output.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Profile {
	/// The versioned envelope of schema version 1.
	#[default]
	Version1,
	/// The bare list read by Zettel.jl 2.x.
	ZettelJl2,
}


// --------------------------------------------------------------------------------------------- //
//
/// Treatment of `@string` macros on output.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum MacroMode {
	/// The macros are kept.
	#[default]
	Keep,
	/// The macros are expanded.
	Expand,
}


// --------------------------------------------------------------------------------------------- //
//
/// Which data losses a conversion may incur.
/// The default allows none.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LossPolicy {
	/// Only the losses with these diagnostic codes.
	Allow(BTreeSet<String>),
	/// Every loss.
	AllowAll,
}


impl LossPolicy {
	/// Whether the loss reported under `code` is allowed.
	///
	/// # Inputs
	/// - `code`: diagnostic code of the loss.
	///
	/// # Output
	/// Returns `true` for every code under [`LossPolicy::AllowAll`], and for the codes listed under [`LossPolicy::Allow`].
	pub fn accepts(&self, code: &str) -> bool {
		return match self {
			Self::Allow(codes) => codes.contains(code),
			Self::AllowAll => true,
		};
	}
}


impl Default for LossPolicy {
	fn default() -> Self {
		return Self::Allow(BTreeSet::new());
	}
}


// --------------------------------------------------------------------------------------------- //
//
/// Options of [`render`].
///
/// # Fields
/// - `profile`: shape of JSON and YAML output, as a [`Profile`].
/// - `macros`: treatment of `@string` macros on output, as a [`MacroMode`].
/// - `allowLoss`: which data losses are allowed, as a [`LossPolicy`].
/// - `texAccents`: whether BibTeX output writes non-ASCII letters as TeX commands, such as `{\'a}`.
///   `Some(true)` does, and `Some(false)` keeps UTF-8.
///   `None`, the default, does unless the bibliography was read from BibTeX that typed letters in UTF-8 ([`Bibliography::isUtf8Source`]).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RenderOptions {
	pub profile: Profile,
	pub macros: MacroMode,
	pub allowLoss: LossPolicy,
	pub texAccents: Option<bool>,
}


// --------------------------------------------------------------------------------------------- //
//                                      reading and writing                                      //
// --------------------------------------------------------------------------------------------- //


/// Reads a bibliography from bytes in the given format.
///
/// # Inputs
/// - `input`: the bytes of the bibliography.
/// - `format`: the format that `input` is written in.
/// - `options`: how the input is read.
///
/// # Output
/// Returns the [`Bibliography`] with the diagnostics raised while reading it.
///
/// # Errors
/// Returns a [`Failure`] when the input cannot be read in the given format.
pub fn parse(input: &[u8], format: Format, options: &ParseOptions) -> Result<Parsed<Bibliography>, Failure> {
	return match format {
		Format::Bibtex => formats::bibtex::parse(input, options),
		Format::Json => formats::json::parse(input, options),
		Format::Jsonl => formats::json::parseLines(input, options),
		Format::Yaml => formats::yaml::parse(input, options),
	};
}


// --------------------------------------------------------------------------------------------- //
//
/// The layout of a JSON, JSON Lines, or YAML document.
///
/// # Inputs
/// - `input`: the bytes of the document.
/// - `format`: the format that `input` is written in.
///
/// # Output
/// Returns [`Profile::Version1`] for an object with `schemaVersion`, and [`Profile::ZettelJl2`] for any other well-formed document.
/// Returns `None` for BibTeX, and for what cannot be read.
pub fn detectProfile(input: &[u8], format: Format) -> Option<Profile> {
	return match format {
		Format::Bibtex => None,
		Format::Json => formats::json::detectProfile(input),
		Format::Jsonl => formats::json::detectLinesProfile(input),
		Format::Yaml => formats::yaml::detectProfile(input),
	};
}


// --------------------------------------------------------------------------------------------- //
//
/// Writes a bibliography in the given format.
///
/// # Inputs
/// - `bibliography`: the bibliography to write.
/// - `format`: the format to write it in.
/// - `options`: the profile, macro treatment, loss policy, and TeX accent setting of the output.
///
/// # Output
/// Returns the bytes of the output, with the diagnostics raised while writing it.
///
/// # Errors
/// Returns a [`Failure`] when the bibliography cannot be written in the given format under `options`.
pub fn render(bibliography: &Bibliography, format: Format, options: &RenderOptions) -> Result<Parsed<Vec<u8>>, Failure> {
	return match format {
		Format::Bibtex => formats::bibtex::render(bibliography, options),
		Format::Json => formats::json::render(bibliography, options),
		Format::Jsonl => formats::json::renderLines(bibliography, options),
		Format::Yaml => formats::yaml::render(bibliography, options),
	};
}


// --------------------------------------------------------------------------------------------- //
