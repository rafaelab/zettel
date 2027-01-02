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
- 0  success
- 1  the data are wrong, or the job could not be done
- 2  the command was not typed correctly
- 3  stopped, because information would be lost (see --allow-loss)
- 4  a file could not be read or written, or an online service could not be reached, refused the request, or does not know the work

Your input files are changed only with --in-place.
A file named with -o is written whole or not at all.
Only convert, from .bib to .bib, keeps the text written between entries.";


// --------------------------------------------------------------------------------------------- //
//
/// The `zettel` command line.
#[derive(Debug, Parser)]
#[command(
	name = "zettel",
	version,
	about = "Check, tidy, convert, and merge bibliography files (BibTeX, JSON, and YAML)",
	after_help = exitStatus
)]
pub struct Cli {
	/// How to show warnings and errors
	///
	/// They are printed apart from the result.
	/// Saving the result in a file therefore leaves them out of it.
	#[arg(verbatim_doc_comment, long, global = true, value_name = "MODE", value_enum, default_value_t = DiagnosticsMode::Text)]
	pub diagnostics: DiagnosticsMode,

	#[command(subcommand)]
	pub command: Command,
}


// --------------------------------------------------------------------------------------------- //
//
/// The subcommands.
#[derive(Debug, Subcommand)]
pub enum Command {
	/// Change a bibliography to another format
	///
	/// The formats are BibTeX (.bib), JSON (.json), JSON Lines (.jsonl, one entry per line), and YAML (.yaml).
	/// The new format follows the ending of the -o file name, or use --to.
	/// From BibTeX to BibTeX, the layout is tidied and comments are kept.
	///
	/// Example: zettel convert refs.bib -o refs.json
	#[command(verbatim_doc_comment, visible_alias = "format")]
	Convert(ConvertArgs),

	/// Check a bibliography for problems, without changing it
	///
	/// Prints {"valid": true} or {"valid": false}, and the problems found.
	/// When the file is not valid, the exit status is 1.
	///
	/// Example: zettel validate refs.bib
	#[command(verbatim_doc_comment)]
	Validate(ValidateArgs),

	/// Make journal names, months, or field order uniform
	///
	/// A field is one item of an entry, such as its title or its year.
	/// Choose what to tidy: --journals, --months, --field-order, --drop-empty.
	/// Without any of them, only the layout of the file changes.
	///
	/// Example: zettel normalise refs.bib --months abbreviation -o tidy.bib
	#[command(verbatim_doc_comment)]
	Normalise(NormaliseArgs),

	/// Put the entries in order
	///
	/// By default they are ordered by citation key, the name you type in \cite{}.
	///
	/// Example: zettel sort refs.bib --by author --by year
	#[command(verbatim_doc_comment)]
	Sort(SortArgs),

	/// Find the entries that contain some text
	///
	/// An entry is shown only if it meets every condition that you give.
	/// Give at least one TEXT, --field, or --entry-type.
	/// Capital letters and accents are ignored.
	///
	/// Example: zettel search refs.bib cosmic --field year=1969
	#[command(verbatim_doc_comment)]
	Search(SearchArgs),

	/// Show one entry, chosen by its key or its position
	///
	/// Example: zettel get refs.bib --key einstein1905a
	#[command(verbatim_doc_comment)]
	Get(GetArgs),

	/// Join several bibliographies into one
	///
	/// Two entries may have the same citation key.
	/// You must say what happens then, with --policy.
	///
	/// Example: zettel merge --policy rename mine.bib theirs.bib -o all.bib
	#[command(verbatim_doc_comment)]
	Merge(MergeArgs),

	/// List the entries that seem to describe the same work
	///
	/// Nothing is changed; use deduplicate to remove them.
	/// The list is printed as JSON, a text layout that programs can read.
	#[command(verbatim_doc_comment)]
	Duplicates(DuplicatesArgs),

	/// Remove entries that describe the same work
	///
	/// You must say what happens to them, with --policy.
	/// Run duplicates first to see which entries are concerned.
	///
	/// Example: zettel deduplicate --policy keep-first refs.bib -o clean.bib
	#[command(verbatim_doc_comment)]
	Deduplicate(DeduplicateArgs),

	/// Give the entries uniform citation keys, such as einstein1905a
	///
	/// A key is the name you type in \cite{}.
	/// A uniform key is the surname of the first author, the year, and a letter.
	/// A collaboration, when the entry names one, takes the place of the author.
	/// Without either, the word "entry" does.
	/// An entry without a four-digit year keeps its key.
	/// The changes are listed: update the \cite{} commands in your documents.
	#[command(verbatim_doc_comment)]
	Keys(KeysArgs),

	/// Show what a LaTeX document cites, read from its .aux file
	///
	/// LaTeX writes the .aux file when it processes your document.
	/// The answer is printed as JSON, a text layout that programs can read.
	#[command(verbatim_doc_comment)]
	Aux(AuxArgs),

	/// Make the reference list (.bbl file) of a LaTeX document
	///
	/// This is the step that the bibtex program usually does.
	/// The libraries are those that the document names in \bibliography{}.
	/// An existing .bbl file is replaced.
	///
	/// Example: zettel bbl paper.aux
	#[command(verbatim_doc_comment)]
	Bbl(BblArgs),

	/// Save only the works that a document cites
	///
	/// The keys are taken from the .bbl file, and the entries from your library.
	/// They come in the order in which the .bbl file lists them.
	///
	/// Example: zettel cited paper.bbl refs.bib -o used.bib
	#[command(verbatim_doc_comment)]
	Cited(CitedArgs),

	/// List the citation keys that a .bbl file contains, as JSON
	BblKeys(BblKeysArgs),

	/// Remove entries from a .bib file, chosen by their keys
	///
	/// Without --in-place, the removal is only shown.
	/// An entry that another one refers to (crossref) stays, unless you give --force.
	///
	/// Example: zettel remove refs.bib einstein1905a --in-place
	#[command(verbatim_doc_comment)]
	Remove(RemoveArgs),

	/// Change the citation key of one entry in a .bib file
	///
	/// Without --in-place, the change is only shown.
	/// Fields that refer to the old key (crossref) change with it.
	/// Your .tex files are not changed: update their \cite{} commands.
	///
	/// Example: zettel rename refs.bib Einstein1905 einstein1905a --in-place
	#[command(verbatim_doc_comment)]
	Rename(RenameArgs),

	/// Get the entry of a publication from its DOI (uses the internet)
	///
	/// A DOI is the permanent identifier that publishers give a work.
	/// The entry comes from Crossref or DataCite, two services that hold them.
	///
	/// Example: zettel fetch 10.1002/andp.19053221004 -o one.bib
	///
	/// With -o, an existing file is replaced, not added to: use a new file.
	/// To put the entry in a library that you have, use add.
	#[cfg(feature = "fetch")]
	#[command(verbatim_doc_comment)]
	Fetch(FetchArgs),

	/// Add a publication to a .bib file, or complete its entry (uses the internet)
	///
	/// The publication is named by its DOI, its arXiv number, or its bibcode (the identifier of SciX, formerly ADS).
	/// If the file has it already, its key is kept and only missing fields are added.
	/// Where your file and the service disagree, yours is kept and the difference is shown.
	/// Without --in-place, the changes are only shown.
	///
	/// Example: zettel add refs.bib 10.1002/andp.19053221004
	///
	/// SciX asks for the token of a (free) account.
	/// zettel reads it from the environment variable SCIX_TOKEN.
	#[cfg(feature = "fetch")]
	#[command(verbatim_doc_comment)]
	Add(AddArgs),
}


// --------------------------------------------------------------------------------------------- //
//                                           arguments                                           //
// --------------------------------------------------------------------------------------------- //


/// Arguments of `fetch`.
#[cfg(feature = "fetch")]
#[derive(Debug, Args)]
pub struct FetchArgs {
	/// the DOI, such as 10.1002/andp.19053221004 (a web link also works)
	pub doi: String,

	/// which service to ask: crossref or datacite
	#[arg(long, value_name = "NAME", default_value = "crossref")]
	pub provider: zettel_providers::Provider,
	#[command(flatten)]
	pub write: WriteArgs,
}


// --------------------------------------------------------------------------------------------- //
//
/// Arguments of `add`.
#[cfg(feature = "fetch")]
#[derive(Debug, Args)]
pub struct AddArgs {
	/// the .bib file to add to (- reads what another program prints, and only shows the changes)
	pub input: PathBuf,

	/// the DOI, arXiv number, or bibcode of the publication (a web link also works)
	pub identifier: String,

	/// Which service to ask: crossref, datacite, arxiv, or scix
	///
	/// Without it, a DOI goes to crossref, an arXiv number to arxiv, and a bibcode to scix.
	#[arg(verbatim_doc_comment, long, value_name = "NAME")]
	pub provider: Option<zettel_providers::Source>,

	/// update the entry with this key, which you have checked to be the publication
	#[arg(long, value_name = "KEY", conflicts_with = "new")]
	pub key: Option<String>,

	/// Add a new entry although similar ones are in the file
	///
	/// An entry that has the same identifier, and nothing that speaks against it, is still updated.
	#[arg(verbatim_doc_comment, long)]
	pub new: bool,

	/// replace your value of FIELD with that of the service (can be repeated)
	#[arg(long = "replace-field", value_name = "FIELD")]
	pub replaceFields: Vec<String>,

	/// print the proposed changes as JSON, a text layout that programs can read
	#[arg(long)]
	pub json: bool,

	/// Make the changes in the file
	///
	/// Only the fields that are added or replaced are written; everything else stays as it is.
	/// Nothing is written while a choice is left to you.
	#[arg(verbatim_doc_comment, long)]
	pub inPlace: bool,

	/// Go ahead even though some information will be lost
	///
	/// CODES are the words in [brackets] in the message that names the loss.
	/// Separate several with commas, or give all.
	#[arg(verbatim_doc_comment, long, value_name = "CODES", value_delimiter = ',')]
	pub allowLoss: Vec<String>,
}


// --------------------------------------------------------------------------------------------- //
//
/// Arguments of `remove`.
#[derive(Debug, Args)]
pub struct RemoveArgs {
	/// the .bib file (- reads what another program prints, and only shows the removal)
	pub input: PathBuf,

	/// the citation keys of the entries to remove
	#[arg(required = true, value_name = "KEY")]
	pub keys: Vec<String>,

	/// remove entries although others refer to them
	#[arg(long)]
	pub force: bool,
	#[command(flatten)]
	pub change: ChangeArgs,
}


// --------------------------------------------------------------------------------------------- //
//
/// Arguments of `rename`.
#[derive(Debug, Args)]
pub struct RenameArgs {
	/// the .bib file (- reads what another program prints, and only shows the change)
	pub input: PathBuf,

	/// the key that the entry has
	#[arg(value_name = "OLD")]
	pub from: String,

	/// the key that it gets
	#[arg(value_name = "NEW")]
	pub to: String,
	#[command(flatten)]
	pub change: ChangeArgs,
}


// --------------------------------------------------------------------------------------------- //
//
/// How `remove` and `rename` report and make their change.
#[derive(Debug, Args)]
pub struct ChangeArgs {
	/// print the change as JSON, a text layout that programs can read
	#[arg(long)]
	pub json: bool,

	/// make the change in the file
	#[arg(long)]
	pub inPlace: bool,
}


// --------------------------------------------------------------------------------------------- //
//
/// Options that read bibliographies.
#[derive(Debug, Args)]
pub struct ParseArgs {
	/// read a damaged file as far as possible, and say what was wrong
	#[arg(long)]
	pub permissive: bool,

	/// treat FIELD as a list of people, as author is (can be repeated)
	#[arg(long = "name-field", value_name = "FIELD")]
	pub nameFields: Vec<String>,
}


// --------------------------------------------------------------------------------------------- //
//
/// Input format and the options that read it.
#[derive(Debug, Args)]
pub struct ReadArgs {
	/// Format of the input: bib, json, jsonl, or yaml
	///
	/// Usually not needed, since it follows the ending of the file name.
	/// It is needed when the input is -.
	#[arg(verbatim_doc_comment, long, value_name = "FORMAT", value_parser = parseFormat)]
	pub from: Option<FormatName>,
	#[command(flatten)]
	pub parse: ParseArgs,
}


// --------------------------------------------------------------------------------------------- //
//
/// Where and how a bibliography is written.
#[derive(Debug, Args)]
pub struct WriteArgs {
	/// Save the result in this file instead of printing it
	///
	/// An existing file is replaced, but never the file being read.
	/// With -, the result is printed on the screen.
	#[arg(verbatim_doc_comment, short, long, value_name = "PATH", conflicts_with = "inPlace")]
	pub output: Option<PathBuf>,

	/// Change the input file itself
	///
	/// Needs exactly one input file.
	/// Keep a copy of the file the first time.
	/// zettel refuses if something that it cannot keep would be deleted.
	/// Not possible with search, get, cited, or fetch.
	#[arg(verbatim_doc_comment, long)]
	pub inPlace: bool,

	/// Format of the result: bib, json, jsonl, or yaml
	///
	/// Without it, the ending of the -o file name decides.
	/// Without -o, the format of the input is kept (fetch writes BibTeX).
	#[arg(verbatim_doc_comment, long, value_name = "FORMAT", value_parser = parseFormat)]
	pub to: Option<FormatName>,

	/// Which layout to use in JSON and YAML files
	///
	/// Without it, version1 is used.
	/// With --in-place, the file keeps the layout that it has.
	#[arg(verbatim_doc_comment, long, value_name = "PROFILE", value_enum)]
	pub profile: Option<ProfileArg>,

	/// What to do with the shortcuts that a file defines with @string
	#[arg(long, value_name = "MODE", value_enum, default_value_t = MacroArg::Keep)]
	pub macros: MacroArg,

	/// Go ahead even though some information will be lost
	///
	/// CODES are the words in [brackets] in the message that names the loss.
	/// Separate several with commas, or give all.
	#[arg(verbatim_doc_comment, long, value_name = "CODES", value_delimiter = ',')]
	pub allowLoss: Vec<String>,

	/// In BibTeX output, always write accented letters such as ö as TeX commands
	///
	/// This is what happens anyway, unless a .bib file being read types them as ö.
	#[arg(verbatim_doc_comment, long, conflicts_with = "utf8")]
	pub texAccents: bool,

	/// In BibTeX output, keep accented letters such as ö as they are
	#[arg(long)]
	pub utf8: bool,
}


// --------------------------------------------------------------------------------------------- //
//
/// Arguments of `convert`.
#[derive(Debug, Args)]
pub struct ConvertArgs {
	/// The bibliography to read, or - to read what another program sends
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
	/// The bibliography to read, or - to read what another program sends
	pub input: PathBuf,
	#[command(flatten)]
	pub read: ReadArgs,
}


// --------------------------------------------------------------------------------------------- //
//
/// Arguments of `normalise`.
#[derive(Debug, Args)]
pub struct NormaliseArgs {
	/// the bibliography to read, or - to read what another program sends
	pub input: PathBuf,

	/// write journal names in full, in place of commands such as \apj
	#[arg(long)]
	pub journals: bool,

	/// write all months in one style
	#[arg(long, value_name = "STYLE", value_enum)]
	pub months: Option<MonthArg>,
	
	/// put the fields in one order: author, title, journal, year, and so on
	#[arg(long)]
	pub fieldOrder: bool,
	
	/// remove the fields that have nothing in them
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
	/// the bibliography to read, or - to read what another program sends
	pub input: PathBuf,

	/// What to sort by: key, type, year, author, or any field name
	///
	/// Repeat it to break ties: --by author --by year.
	/// Entries that lack the item come last.
	/// Without --by, the citation key is used.
	#[arg(verbatim_doc_comment, long, value_name = "CRITERION")]
	pub by: Vec<String>,

	/// Reverse the order, for example newest first with --by year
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
	/// the bibliography to read, or - to read what another program sends
	pub input: PathBuf,

	/// words to look for, in the citation key or in any field
	#[arg(value_name = "TEXT")]
	pub terms: Vec<String>,

	/// text to look for in one field, as in author=Einstein (can be repeated)
	#[arg(long = "field", value_name = "NAME=TEXT")]
	pub fields: Vec<String>,

	/// only entries of this kind, such as article or book
	#[arg(long, value_name = "TYPE")]
	pub entryType: Option<String>,

	/// the text must be the whole value, or one whole name
	#[arg(long)]
	pub exact: bool,

	/// treat capital letters and accents as significant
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
	/// the bibliography to read, or - to read what another program sends
	pub input: PathBuf,

	/// the citation key of the entry, as typed in \cite{}
	#[arg(long, value_name = "KEY")]
	pub key: Option<String>,

	/// the place of the entry in the file; the first is 0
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
	/// the files to join, in this order
	#[arg(required = true, value_name = "INPUT")]
	pub inputs: Vec<PathBuf>,

	/// what to do with different entries that have the same key
	#[arg(long, value_name = "POLICY", value_enum)]
	pub policy: ConflictArg,

	/// with --policy combine: which value to keep when two differ
	#[arg(long, value_name = "SIDE", value_enum)]
	pub prefer: Option<PreferArg>,

	/// Also save the entries that were dropped or combined
	///
	/// They are written to PATH as JSON, as they were before.
	/// With -, they are printed, if the result itself goes to a file.
	#[arg(verbatim_doc_comment, long, value_name = "PATH")]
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
	/// the bibliography to read, or - to read what another program sends
	pub input: PathBuf,
	
	/// how alike two titles must be, from 0 to 1 (identical)?
	/// journal and book titles are compared in the same way; without it, 0.95 is used
	#[arg(verbatim_doc_comment, long, value_name = "T")]
	pub threshold: Option<f64>,
	#[command(flatten)]
	pub read: ReadArgs,
}


// --------------------------------------------------------------------------------------------- //
//
/// Arguments of `deduplicate`.
#[derive(Debug, Args)]
pub struct DeduplicateArgs {
	/// The bibliography to read, or - to read what another program sends
	pub input: PathBuf,

	/// What to do with entries that describe the same work
	#[arg(long, value_name = "POLICY", value_enum)]
	pub policy: DuplicateArg,

	/// With --policy combine: which value to keep when two differ
	#[arg(long, value_name = "SIDE", value_enum)]
	pub prefer: Option<PreferArg>,

	/// how alike two titles must be, from 0 to 1 (identical)?
	/// journal and book titles are compared in the same way; without it, 0.95 is used
	#[arg(verbatim_doc_comment, long, value_name = "T")]
	pub threshold: Option<f64>,

	/// Also save the entries that were dropped or combined
	/// They are written to PATH as JSON, as they were before.
	/// With -, they are printed, if the result itself goes to a file.
	#[arg(verbatim_doc_comment, long, value_name = "PATH")]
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
	/// the bibliography to read, or - to read what another program sends
	pub input: PathBuf,

	/// which entries get a new key
	#[arg(long, value_name = "SCOPE", value_enum, default_value_t = ScopeArg::NonConforming)]
	pub scope: ScopeArg,

	/// Give a new key only to the entry at this place; the first is 0
	/// Repeat it for more entries.
	/// --scope is then ignored.
	#[arg(verbatim_doc_comment, long, value_name = "N")]
	pub position: Vec<usize>,

	/// Use this key instead of a generated one
	/// It works for one entry only: choose it with --position.
	#[arg(verbatim_doc_comment, long, value_name = "KEY")]
	pub forcedKey: Option<String>,

	/// A key already taken elsewhere, not to be used (can be repeated)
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
	/// the .aux file of your document; further .aux files that it names are read from the same folder
	#[arg(verbatim_doc_comment)]
	pub aux: PathBuf,
}


// --------------------------------------------------------------------------------------------- //
//
/// Arguments of `bbl`.
#[derive(Debug, Args)]
pub struct BblArgs {
	/// the .aux file of your document; the bibliography files are looked for in the same folder.
	#[arg(verbatim_doc_comment)]
	pub aux: PathBuf,
	
	/// where to write the reference list
	/// without it, the .bbl file beside the .aux file is written; with -, the list is printed on the screen
	#[arg(verbatim_doc_comment, short, long, value_name = "PATH")]
	pub output: Option<PathBuf>,

	/// How the references are formatted
	/// The styles are abntex2-alpha, abntex2-num, alpha, full, ieeestr,
	/// jhep, plain, revtex, and unsrt.
	/// Without it, or with auto, the style that the document names is used.
	#[arg(verbatim_doc_comment, long, value_name = "STYLE", value_parser = parseStyle)]
	pub style: Option<String>,
	#[command(flatten)]
	pub parse: ParseArgs,
}


// --------------------------------------------------------------------------------------------- //
//
/// Arguments of `cited`.
#[derive(Debug, Args)]
pub struct CitedArgs {
	/// the .bbl file, which lists the cited keys
	pub bbl: PathBuf,

	/// the bibliography that holds the entries (.bib, .json, .jsonl, or .yaml)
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
	/// the .bbl file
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
	/// the layout of zettel, which records its own version number
	#[value(name = "version1")]
	Version1,
	
	/// a plain list of entries, as the Julia package Zettel.jl 2.x reads
	#[value(name = "zetteljl2")]
	ZettelJl2,
}


// --------------------------------------------------------------------------------------------- //
//
/// Whether `@string` macros are kept or expanded.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum MacroArg {
	/// leave shortcuts as they are
	Keep,
	/// write shortcuts in full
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
	/// stop, and name the keys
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
	/// stop if there are duplicates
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


/// Reads a format name as the user writes it: `bib`, `bibtex`, `json`, `jsonl`, `yaml` or `yml`.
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
		"jsonl" => Ok(FormatName::Jsonl),
		"yaml" | "yml" => Ok(FormatName::Yaml),
		_ => Err(format!("unknown format {text:?}: choose bib, json, jsonl, or yaml")),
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
