//! Core of Zettel: the semantic bibliography model, its formats, and operations.
//!
//! The crate does no file or network access, prints nothing, and holds no global state.

#![forbid(unsafe_code)]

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
//                                        worked examples                                        //
// --------------------------------------------------------------------------------------------- //


/// How to use the `zettel` program, command by command.
#[doc = include_str!("../../../docs/cli.md")]
#[cfg(doc)]
pub mod cli {}


// --------------------------------------------------------------------------------------------- //
//
/// Worked examples of the `zettel` program.
/// Their files and scripts are in the `examples` directory of the repository.
#[cfg(doc)]
pub mod examples {
	#[doc = include_str!("../../../examples/convert/README.md")]
	pub mod convert {}
	#[doc = include_str!("../../../examples/clean/README.md")]
	pub mod clean {}
	#[doc = include_str!("../../../examples/merge/README.md")]
	pub mod merge {}
	#[doc = include_str!("../../../examples/query/README.md")]
	pub mod query {}
	#[doc = include_str!("../../../examples/latex/README.md")]
	pub mod latex {}
	#[doc = include_str!("../../../examples/fetch/README.md")]
	pub mod fetch {}
}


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
/// - `texAccents`: encode non-ASCII characters as TeX commands in BibTeX output.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RenderOptions {
	pub profile: Profile,
	pub macros: MacroMode,
	pub allowLoss: LossPolicy,
	pub texAccents: bool,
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
		Format::Yaml => formats::yaml::parse(input, options),
	};
}


// --------------------------------------------------------------------------------------------- //
//
/// The layout of a JSON or YAML document.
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
		Format::Yaml => formats::yaml::render(bibliography, options),
	};
}


// --------------------------------------------------------------------------------------------- //
