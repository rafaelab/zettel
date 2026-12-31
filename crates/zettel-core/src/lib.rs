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

/// An interchange format.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
	Bibtex,
	Json,
	Yaml,
}

/// Options of [`parse`]. The default is strict.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ParseOptions {
	/// Repair what can be repaired, and report every repair.
	pub permissive: bool,
	/// Fields whose values are person names.
	/// A version 1 document states its own, the standard ones and those of its `nameFields`, and does not use this set.
	pub nameFields: NameFields,
}

/// Shape of JSON and YAML output.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Profile {
	/// The versioned envelope of schema version 1.
	#[default]
	Version1,
	/// The bare list read by Zettel.jl 2.x.
	ZettelJl2,
}

/// Treatment of `@string` macros on output.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum MacroMode {
	#[default]
	Keep,
	Expand,
}

/// Which data losses a conversion may incur. The default allows none.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LossPolicy {
	/// Only the losses with these diagnostic codes.
	Allow(BTreeSet<String>),
	AllowAll,
}

impl Default for LossPolicy {
	fn default() -> Self {
		Self::Allow(BTreeSet::new())
	}
}

impl LossPolicy {
	/// Whether the loss reported under `code` is allowed.
	pub fn allows(&self, code: &str) -> bool {
		match self {
			Self::Allow(codes) => codes.contains(code),
			Self::AllowAll => true,
		}
	}
}

/// Options of [`render`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RenderOptions {
	pub profile: Profile,
	pub macros: MacroMode,
	pub allowLoss: LossPolicy,
	/// Encode non-ASCII characters as TeX commands in BibTeX output.
	pub texAccents: bool,
}

/// Reads a bibliography from bytes in the given format.
pub fn parse(input: &[u8], format: Format, options: &ParseOptions) -> Result<Parsed<Bibliography>, Failure> {
	match format {
		Format::Bibtex => formats::bibtex::parse(input, options),
		Format::Json => formats::json::parse(input, options),
		Format::Yaml => formats::yaml::parse(input, options),
	}
}

/// The layout of a JSON or YAML document: [`Profile::ZettelJl2`] for the bare list or single entry of Zettel.jl 2.x.
/// `None` for BibTeX, and for what cannot be read.
pub fn profileOf(input: &[u8], format: Format) -> Option<Profile> {
	match format {
		Format::Bibtex => None,
		Format::Json => formats::json::profileOf(input),
		Format::Yaml => formats::yaml::profileOf(input),
	}
}

/// Writes a bibliography in the given format.
pub fn render(bibliography: &Bibliography, format: Format, options: &RenderOptions) -> Result<Parsed<Vec<u8>>, Failure> {
	match format {
		Format::Bibtex => formats::bibtex::render(bibliography, options),
		Format::Json => formats::json::render(bibliography, options),
		Format::Yaml => formats::yaml::render(bibliography, options),
	}
}
