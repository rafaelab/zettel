//! Command-line syntax: the arguments of each subcommand, and the mapping of their values to the core's types.
//! The handlers are in `commands`.

use std::path::PathBuf;

use clap::{ArgGroup, Args, Parser, Subcommand, ValueEnum};
use zettel_core::latex::Style;
use zettel_core::operations::Prefer;
use zettel_core::operations::deduplicate::DuplicatePolicy;
use zettel_core::operations::execute::{FormatName, MacroName, ProfileName};
use zettel_core::operations::merge::ConflictPolicy;
use zettel_core::operations::normalise::MonthStyle;
use zettel_core::operations::rekey::Scope;


// --------------------------------------------------------------------------------------------- //
//                                          command line                                         //
// --------------------------------------------------------------------------------------------- //


const exitStatus: &str = "\
Exit status:
  0  success
  1  invalid data: a file cannot be read as its format, or the operation fails
  2  usage error: bad arguments, or a request the core rejects as malformed
  3  conversion blocked: the loss policy refuses it (see --allow-loss)
  4  input or output failure: a file cannot be read or written, or a DOI provider cannot be reached or refuses

Output files are written atomically, and only when the operation succeeds.
An input is replaced only with --in-place.";


// --------------------------------------------------------------------------------------------- //
//
/// The `zettel` command line.
#[derive(Debug, Parser)]
#[command(
	name = "zettel",
	version,
	about = "Convert, check and edit bibliographies in BibTeX, JSON and YAML",
	after_help = exitStatus
)]
pub struct Cli {
	/// How diagnostics are written to standard error.
	#[arg(long, global = true, value_name = "MODE", value_enum, default_value_t = DiagnosticsMode::Text)]
	pub diagnostics: DiagnosticsMode,

	#[command(subcommand)]
	pub command: Command,
}


// --------------------------------------------------------------------------------------------- //
//
/// The subcommands.
#[derive(Debug, Subcommand)]
pub enum Command {
	/// Convert a bibliography to another format (`format` is an alias).
	///
	/// Without `--to`, the format is that of the output file, or else of the input.
	/// BibTeX to BibTeX reformats the file and keeps its comments and free text.
	#[command(visible_alias = "format")]
	Convert(ConvertArgs),
	/// Check a bibliography.
	/// Prints `{"valid": ...}` and exits 1 when it is not valid.
	Validate(ValidateArgs),
	/// Normalise journals, months, field order, or empty fields.
	Normalise(NormaliseArgs),
	/// Sort entries by one or more criteria.
	Sort(SortArgs),
	/// Keep the entries that match the terms.
	Search(SearchArgs),
	/// Print the one entry with a key or a position.
	Get(GetArgs),
	/// Merge several bibliographies.
	/// The policy for shared keys is required.
	Merge(MergeArgs),
	/// Report likely duplicates as JSON on standard output.
	/// Changes nothing.
	Duplicates(DuplicatesArgs),
	/// Remove duplicates, by a policy that is required.
	Deduplicate(DeduplicateArgs),
	/// Generate citation keys for entries.
	Keys(KeysArgs),
	/// Read a `.aux` file and print what it cites, as JSON.
	Aux(AuxArgs),
	/// Write the `.bbl` of a `.aux` file, from the libraries that its `\bibdata` names.
	Bbl(BblArgs),
	/// Extract the entries that a `.bbl` file cites, in citation order.
	Cited(CitedArgs),
	/// Print the citation keys of a `.bbl` file, as JSON.
	BblKeys(BblKeysArgs),
	/// Retrieve the entry of a DOI from Crossref or DataCite, over the network.
	#[cfg(feature = "fetch")]
	Fetch(FetchArgs),
}


// --------------------------------------------------------------------------------------------- //
//                                           arguments                                           //
// --------------------------------------------------------------------------------------------- //


/// Arguments of `fetch`.
#[cfg(feature = "fetch")]
#[derive(Debug, Args)]
pub struct FetchArgs {
	/// The DOI, with or without a `doi:` or `https://doi.org/` prefix.
	pub doi: String,
	/// Whom to ask: crossref or datacite.
	#[arg(long, value_name = "NAME", default_value = "crossref")]
	pub provider: zettel_providers::Provider,
	#[command(flatten)]
	pub write: WriteArgs,
}


// --------------------------------------------------------------------------------------------- //
//
/// Options that read bibliographies.
#[derive(Debug, Args)]
pub struct ParseArgs {
	/// Repair what can be repaired, reporting every repair.
	#[arg(long)]
	pub permissive: bool,
	/// A field whose values are names, besides the standard ones (repeatable).
	#[arg(long = "name-field", value_name = "FIELD")]
	pub nameFields: Vec<String>,
}


// --------------------------------------------------------------------------------------------- //
//
/// Input format and the options that read it.
#[derive(Debug, Args)]
pub struct ReadArgs {
	/// Format of the inputs: bib, json, or yaml.
	/// Without it, the extension of each input.
	#[arg(long, value_name = "FORMAT", value_parser = parseFormat)]
	pub from: Option<FormatName>,
	#[command(flatten)]
	pub parse: ParseArgs,
}


// --------------------------------------------------------------------------------------------- //
//
/// Where and how a bibliography is written.
#[derive(Debug, Args)]
pub struct WriteArgs {
	/// Output file.
	/// Without it, or with `-`, the result goes to standard output.
	#[arg(short, long, value_name = "PATH", conflicts_with = "inPlace")]
	pub output: Option<PathBuf>,
	/// Replace the input file.
	/// Needs exactly one input, which is not standard input.
	#[arg(long)]
	pub inPlace: bool,
	/// Output format: bib, json, or yaml.
	/// Without it, the extension of the output file, or else the input format.
	#[arg(long, value_name = "FORMAT", value_parser = parseFormat)]
	pub to: Option<FormatName>,
	/// Shape of JSON and YAML output.
	/// Without it, version1, or with --in-place the shape of the input.
	#[arg(long, value_name = "PROFILE", value_enum)]
	pub profile: Option<ProfileArg>,
	/// Whether `@string` macros are kept or expanded in the output.
	#[arg(long, value_name = "MODE", value_enum, default_value_t = MacroArg::Keep)]
	pub macros: MacroArg,
	/// Diagnostic codes of data losses to accept, comma-separated, or `all`.
	#[arg(long, value_name = "CODES", value_delimiter = ',')]
	pub allowLoss: Vec<String>,
	/// Write non-ASCII letters as TeX accents in BibTeX output.
	#[arg(long)]
	pub texAccents: bool,
}


// --------------------------------------------------------------------------------------------- //
//
/// Arguments of `convert`.
#[derive(Debug, Args)]
pub struct ConvertArgs {
	/// Input file, or `-` for standard input.
	pub input: PathBuf,
	#[command(flatten)]
	pub read: ReadArgs,
	#[command(flatten)]
	pub write: WriteArgs,
}


// --------------------------------------------------------------------------------------------- //
//
/// Arguments of `validate`.
#[derive(Debug, Args)]
pub struct ValidateArgs {
	/// Input file, or `-` for standard input.
	pub input: PathBuf,
	#[command(flatten)]
	pub read: ReadArgs,
}


// --------------------------------------------------------------------------------------------- //
//
/// Arguments of `normalise`.
#[derive(Debug, Args)]
pub struct NormaliseArgs {
	/// Input file, or `-` for standard input.
	pub input: PathBuf,
	/// Replace a journal macro such as `\apj` by the journal's name.
	#[arg(long)]
	pub journals: bool,
	/// Respell numeric, English, or three-letter month names in one style.
	#[arg(long, value_name = "STYLE", value_enum)]
	pub months: Option<MonthArg>,
	/// Order fields as Zettel.jl 2.x does.
	#[arg(long)]
	pub fieldOrder: bool,
	/// Remove fields whose value is empty.
	#[arg(long)]
	pub dropEmpty: bool,
	#[command(flatten)]
	pub read: ReadArgs,
	#[command(flatten)]
	pub write: WriteArgs,
}


// --------------------------------------------------------------------------------------------- //
//
/// Arguments of `sort`.
#[derive(Debug, Args)]
pub struct SortArgs {
	/// Input file, or `-` for standard input.
	pub input: PathBuf,
	/// A criterion, most significant first: `key`, `type`, `year`, `author`, or a field name (repeatable).
	/// Without one, the key.
	#[arg(long, value_name = "CRITERION")]
	pub by: Vec<String>,
	/// Reverse the order.
	#[arg(long)]
	pub descending: bool,
	#[command(flatten)]
	pub read: ReadArgs,
	#[command(flatten)]
	pub write: WriteArgs,
}


// --------------------------------------------------------------------------------------------- //
//
/// Arguments of `search`.
#[derive(Debug, Args)]
pub struct SearchArgs {
	/// Input file, or `-` for standard input.
	pub input: PathBuf,
	/// Text that an entry must contain in its key or any field (repeatable).
	#[arg(value_name = "TEXT")]
	pub terms: Vec<String>,
	/// Text that must occur in one field, as `NAME=TEXT` (repeatable).
	#[arg(long = "field", value_name = "NAME=TEXT")]
	pub fields: Vec<String>,
	/// Only entries of this type, ignoring ASCII case.
	#[arg(long, value_name = "TYPE")]
	pub entryType: Option<String>,
	/// Require the whole value, or one whole name, to equal the text.
	#[arg(long)]
	pub exact: bool,
	/// Compare case and diacritics exactly (by default both are ignored).
	#[arg(long)]
	pub caseSensitive: bool,
	#[command(flatten)]
	pub read: ReadArgs,
	#[command(flatten)]
	pub write: WriteArgs,
}


// --------------------------------------------------------------------------------------------- //
//
/// Arguments of `get`.
#[derive(Debug, Args)]
#[command(group(ArgGroup::new("selector").required(true).args(["key", "position"])))]
pub struct GetArgs {
	/// Input file, or `-` for standard input.
	pub input: PathBuf,
	/// The citation key of the entry.
	#[arg(long, value_name = "KEY")]
	pub key: Option<String>,
	/// The position of the entry, counting from 0.
	#[arg(long, value_name = "N")]
	pub position: Option<usize>,
	#[command(flatten)]
	pub read: ReadArgs,
	#[command(flatten)]
	pub write: WriteArgs,
}


// --------------------------------------------------------------------------------------------- //
//
/// Arguments of `merge`.
#[derive(Debug, Args)]
pub struct MergeArgs {
	/// Input files, merged in this order.
	#[arg(required = true, value_name = "INPUT")]
	pub inputs: Vec<PathBuf>,
	/// What to do with entries that share a key.
	#[arg(long, value_name = "POLICY", value_enum)]
	pub policy: ConflictArg,
	/// Which value to keep when `combine` finds values that differ.
	#[arg(long, value_name = "SIDE", value_enum)]
	pub prefer: Option<PreferArg>,
	/// Write the entries that were dropped or combined, as JSON, to this file, or with `-` to standard output when the result goes to a file.
	#[arg(long, value_name = "PATH")]
	pub removed: Option<PathBuf>,
	#[command(flatten)]
	pub read: ReadArgs,
	#[command(flatten)]
	pub write: WriteArgs,
}


// --------------------------------------------------------------------------------------------- //
//
/// Arguments of `duplicates`.
#[derive(Debug, Args)]
pub struct DuplicatesArgs {
	/// Input file, or `-` for standard input.
	pub input: PathBuf,
	/// Similarity of titles, from 0 to 1.
	/// Without it, the core's default (0.95).
	#[arg(long, value_name = "T")]
	pub threshold: Option<f64>,
	#[command(flatten)]
	pub read: ReadArgs,
}


// --------------------------------------------------------------------------------------------- //
//
/// Arguments of `deduplicate`.
#[derive(Debug, Args)]
pub struct DeduplicateArgs {
	/// Input file, or `-` for standard input.
	pub input: PathBuf,
	/// What to do with duplicates.
	#[arg(long, value_name = "POLICY", value_enum)]
	pub policy: DuplicateArg,
	/// Which value to keep when `combine` finds values that differ.
	#[arg(long, value_name = "SIDE", value_enum)]
	pub prefer: Option<PreferArg>,
	/// Similarity of titles, from 0 to 1.
	/// Without it, the core's default (0.95).
	#[arg(long, value_name = "T")]
	pub threshold: Option<f64>,
	/// Write the entries that were dropped or combined, as JSON, to this file, or with `-` to standard output when the result goes to a file.
	#[arg(long, value_name = "PATH")]
	pub removed: Option<PathBuf>,
	#[command(flatten)]
	pub read: ReadArgs,
	#[command(flatten)]
	pub write: WriteArgs,
}


// --------------------------------------------------------------------------------------------- //
//
/// Arguments of `keys`.
#[derive(Debug, Args)]
pub struct KeysArgs {
	/// Input file, or `-` for standard input.
	pub input: PathBuf,
	/// Which entries get a new key: those without a generated key, or all of them.
	#[arg(long, value_name = "SCOPE", value_enum, default_value_t = ScopeArg::NonConforming)]
	pub scope: ScopeArg,
	/// An entry to re-key, by position counting from 0 (repeatable).
	/// Overrides `--scope`.
	#[arg(long, value_name = "N")]
	pub position: Vec<usize>,
	/// Use this key instead of a generated one.
	/// Needs exactly one entry.
	#[arg(long, value_name = "KEY")]
	pub forcedKey: Option<String>,
	/// A key in use elsewhere, which generated keys must avoid (repeatable).
	#[arg(long, value_name = "KEY")]
	pub reserved: Vec<String>,
	#[command(flatten)]
	pub read: ReadArgs,
	#[command(flatten)]
	pub write: WriteArgs,
}


// --------------------------------------------------------------------------------------------- //
//
/// Arguments of `aux`.
#[derive(Debug, Args)]
pub struct AuxArgs {
	/// The `.aux` file.
	/// The files it includes with `\@input` are read beside it.
	pub aux: PathBuf,
}


// --------------------------------------------------------------------------------------------- //
//
/// Arguments of `bbl`.
#[derive(Debug, Args)]
pub struct BblArgs {
	/// The `.aux` file.
	/// Its libraries are read beside it.
	pub aux: PathBuf,
	/// Output file.
	/// Without it, the `.bbl` file beside the `.aux` file.
	/// `-` is standard output.
	#[arg(short, long, value_name = "PATH")]
	pub output: Option<PathBuf>,
	/// Bibliography style: `auto` (the one the `.aux` file names), or one of the styles that zettel knows.
	#[arg(long, value_name = "STYLE", value_parser = parseStyle)]
	pub style: Option<String>,
	#[command(flatten)]
	pub parse: ParseArgs,
}


// --------------------------------------------------------------------------------------------- //
//
/// Arguments of `cited`.
#[derive(Debug, Args)]
pub struct CitedArgs {
	/// The `.bbl` file, which lists the cited keys.
	pub bbl: PathBuf,
	/// The library that holds the entries, as `.json`, `.yaml`, `.yml`, or `.bib`.
	pub library: PathBuf,
	#[command(flatten)]
	pub read: ReadArgs,
	#[command(flatten)]
	pub write: WriteArgs,
}


// --------------------------------------------------------------------------------------------- //
//
/// Arguments of `bbl-keys`.
#[derive(Debug, Args)]
pub struct BblKeysArgs {
	/// The `.bbl` file.
	pub bbl: PathBuf,
}


// --------------------------------------------------------------------------------------------- //
//                                         option values                                         //
// --------------------------------------------------------------------------------------------- //


/// How diagnostics are written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum DiagnosticsMode {
	/// One line per diagnostic.
	Text,
	/// One JSON object with the array of diagnostics.
	Json,
}


// --------------------------------------------------------------------------------------------- //
//
/// Shape of JSON and YAML output.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum ProfileArg {
	/// The versioned document of schema version 1.
	#[value(name = "version1")]
	Version1,
	/// The bare list that Zettel.jl 2.x reads.
	#[value(name = "zetteljl2")]
	ZettelJl2,
}


// --------------------------------------------------------------------------------------------- //
//
/// Whether `@string` macros are kept or expanded.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum MacroArg {
	Keep,
	Expand,
}


// --------------------------------------------------------------------------------------------- //
//
/// Month spelling.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum MonthArg {
	/// `jan` to `dec`.
	Abbreviation,
	/// `01` to `12`.
	Number,
}


// --------------------------------------------------------------------------------------------- //
//
/// Policy for merging, with every conflict policy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum ConflictArg {
	/// Fail, naming the keys.
	Error,
	/// Keep the first entry and drop the others.
	KeepFirst,
	/// Keep the last entry and drop the others.
	KeepLast,
	/// Keep every entry, giving the later ones new keys.
	Rename,
	/// Unite the fields.
	Combine,
}


// --------------------------------------------------------------------------------------------- //
//
/// Policy for removing duplicates.
/// Unlike a merge, duplicates cannot be renamed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum DuplicateArg {
	/// Fail if there are duplicates.
	Error,
	/// Keep the first entry and drop the others.
	KeepFirst,
	/// Keep the last entry and drop the others.
	KeepLast,
	/// Unite the fields under the first key.
	Combine,
}


// --------------------------------------------------------------------------------------------- //
//
/// Which value `combine` keeps when two differ.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum PreferArg {
	First,
	Last,
}


// --------------------------------------------------------------------------------------------- //
//
/// Which entries `keys` re-keys.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum ScopeArg {
	/// Those whose key is not a generated key.
	NonConforming,
	/// All entries.
	All,
}


// --------------------------------------------------------------------------------------------- //
//                                          conversions                                          //
// --------------------------------------------------------------------------------------------- //


impl From<ProfileArg> for ProfileName {
	fn from(value: ProfileArg) -> Self {
		return match value {
			ProfileArg::Version1 => Self::Version1,
			ProfileArg::ZettelJl2 => Self::ZettelJl2,
		};
	}
}


impl From<MacroArg> for MacroName {
	fn from(value: MacroArg) -> Self {
		return match value {
			MacroArg::Keep => Self::Keep,
			MacroArg::Expand => Self::Expand,
		};
	}
}


impl From<MonthArg> for MonthStyle {
	fn from(value: MonthArg) -> Self {
		return match value {
			MonthArg::Abbreviation => Self::Abbreviation,
			MonthArg::Number => Self::Number,
		};
	}
}


impl From<ConflictArg> for ConflictPolicy {
	fn from(value: ConflictArg) -> Self {
		return match value {
			ConflictArg::Error => Self::Error,
			ConflictArg::KeepFirst => Self::KeepFirst,
			ConflictArg::KeepLast => Self::KeepLast,
			ConflictArg::Rename => Self::Rename,
			ConflictArg::Combine => Self::Combine,
		};
	}
}


impl From<DuplicateArg> for DuplicatePolicy {
	fn from(value: DuplicateArg) -> Self {
		return match value {
			DuplicateArg::Error => Self::Error,
			DuplicateArg::KeepFirst => Self::KeepFirst,
			DuplicateArg::KeepLast => Self::KeepLast,
			DuplicateArg::Combine => Self::Combine,
		};
	}
}


impl From<PreferArg> for Prefer {
	fn from(value: PreferArg) -> Self {
		return match value {
			PreferArg::First => Self::First,
			PreferArg::Last => Self::Last,
		};
	}
}


impl From<ScopeArg> for Scope {
	fn from(value: ScopeArg) -> Self {
		return match value {
			ScopeArg::NonConforming => Self::NonConforming,
			ScopeArg::All => Self::All,
		};
	}
}


// --------------------------------------------------------------------------------------------- //
//                                         value parsers                                         //
// --------------------------------------------------------------------------------------------- //


/// Reads a format name as the user writes it: `bib`, `bibtex`, `json`, `yaml` or `yml`.
///
/// # Inputs
/// - `text`: the format name given on the command line, compared ignoring ASCII case.
///
/// # Output
/// Returns the [FormatName] that `text` names.
///
/// # Errors
/// Returns `Err` with a message that lists the choices when `text` names no known format.
fn parseFormat(text: &str) -> Result<FormatName, String> {
	return match text.to_ascii_lowercase().as_str() {
		"bib" | "bibtex" => Ok(FormatName::Bibtex),
		"json" => Ok(FormatName::Json),
		"yaml" | "yml" => Ok(FormatName::Yaml),
		_ => Err(format!("unknown format {text:?}: choose bib, json, or yaml")),
	};
}


// --------------------------------------------------------------------------------------------- //
//
/// Accepts `auto` or a style that the core knows, ignoring case.
///
/// # Inputs
/// - `text`: the style name given on the command line.
///
/// # Output
/// Returns `text` unchanged when it is `auto` or a style that [Style::findByName] knows.
///
/// # Errors
/// Returns `Err` with a message that lists the choices when `text` is neither.
fn parseStyle(text: &str) -> Result<String, String> {
	if text.eq_ignore_ascii_case("auto") || Style::findByName(text).is_some() {
		return Ok(text.to_owned());
	}
	return Err(format!("unknown style {text:?}: choose auto, or one of {}", Style::nameList.join(", ")));
}


// --------------------------------------------------------------------------------------------- //
