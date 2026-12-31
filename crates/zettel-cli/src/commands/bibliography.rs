//! Handlers of the subcommands that act on one or more bibliographies.

use zettel_core::Failure;
use zettel_core::operations::Prefer;
use zettel_core::operations::deduplicate::{DetectOptions, DuplicatePolicy};
use zettel_core::operations::execute::{DeduplicateOptions, GetOptions, MergeOptions, NoOptions, Operation};
use zettel_core::operations::merge::ConflictPolicy;
use zettel_core::operations::normalise::NormaliseOptions;
use zettel_core::operations::rekey::KeyOptions;
use zettel_core::operations::search::{SearchOptions, Term};
use zettel_core::operations::sort::SortOptions;

use super::Session;
use super::job::{buildBibliographyJob, refuseInPlace, buildReportJob, run, resolveSources};
use crate::cli::{ConvertArgs, DeduplicateArgs, DuplicatesArgs, GetArgs, KeysArgs, MergeArgs, NormaliseArgs, SearchArgs, SortArgs, ValidateArgs};
use crate::diagnostics::buildUsageFailure;


// --------------------------------------------------------------------------------------------- //
//
/// Handles `convert`, also `format`: the same request as the core's `render`.
///
/// # Inputs
/// - `args`: the parsed `convert` arguments.
/// - `session`: receives the diagnostics of the run.
///
/// # Output
/// Returns `Ok(())` after the job has run.
///
/// # Errors
/// Returns [Failure] when the input format cannot be told, the output options are invalid, or the job fails.
pub fn convert(args: &ConvertArgs, session: &mut Session) -> Result<(), Failure> {
	let sources = resolveSources(std::slice::from_ref(&args.input), args.read.from)?;
	let job = buildBibliographyJob(Operation::Render(NoOptions::default()), sources, &args.read, &args.write, None)?;
	return run(job, session);
}


// --------------------------------------------------------------------------------------------- //
//
/// Handles `validate`: the report is `{"valid": ...}`, and errors fail the run.
///
/// # Inputs
/// - `args`: the parsed `validate` arguments.
/// - `session`: receives the diagnostics of the run.
///
/// # Output
/// Returns `Ok(())` after the report has been printed.
///
/// # Errors
/// Returns [Failure] when the input format cannot be told, or when the job fails.
pub fn validate(args: &ValidateArgs, session: &mut Session) -> Result<(), Failure> {
	let sources = resolveSources(std::slice::from_ref(&args.input), args.read.from)?;
	let job = buildReportJob(Operation::Validate(NoOptions::default()), sources, &args.read.parse);
	return run(job, session);
}


// --------------------------------------------------------------------------------------------- //
//
/// Handles `normalise`: applies the requested normalisations to one bibliography.
///
/// # Inputs
/// - `args`: the parsed `normalise` arguments.
/// - `session`: receives the diagnostics of the run.
///
/// # Output
/// Returns `Ok(())` after the job has run.
///
/// # Errors
/// Returns [Failure] when the input format cannot be told, the output options are invalid, or the job fails.
pub fn normalise(args: &NormaliseArgs, session: &mut Session) -> Result<(), Failure> {
	let sources = resolveSources(std::slice::from_ref(&args.input), args.read.from)?;
	let options = NormaliseOptions { journals: args.journals, months: args.months.map(Into::into), fieldOrder: args.fieldOrder, dropEmpty: args.dropEmpty };
	let job = buildBibliographyJob(Operation::Normalise(options), sources, &args.read, &args.write, None)?;
	return run(job, session);
}


// --------------------------------------------------------------------------------------------- //
//
/// Handles `sort`.
/// Without `--by`, the citation key.
///
/// # Inputs
/// - `args`: the parsed `sort` arguments.
/// - `session`: receives the diagnostics of the run.
///
/// # Output
/// Returns `Ok(())` after the job has run.
///
/// # Errors
/// Returns [Failure] when the input format cannot be told, the output options are invalid, or the job fails.
pub fn sort(args: &SortArgs, session: &mut Session) -> Result<(), Failure> {
	let sources = resolveSources(std::slice::from_ref(&args.input), args.read.from)?;
	let by = if args.by.is_empty() { SortOptions::default().by } else { args.by.clone() };
	let options = SortOptions { by, descending: args.descending };
	let job = buildBibliographyJob(Operation::Sort(options), sources, &args.read, &args.write, None)?;
	return run(job, session);
}


// --------------------------------------------------------------------------------------------- //
//
/// Handles `search`: the entries that match every term.
///
/// Each `--field NAME=TEXT` becomes a term for that field.
/// The command needs at least one term or an `--entry-type`.
///
/// # Inputs
/// - `args`: the parsed `search` arguments.
/// - `session`: receives the diagnostics of the run.
///
/// # Output
/// Returns `Ok(())` after the job has run.
///
/// # Errors
/// Returns [Failure] when `--in-place` is given, when a `--field` value has no `=`, when there is neither a term nor an `--entry-type`, when the input format cannot be told, or when the job fails.
pub fn search(args: &SearchArgs, session: &mut Session) -> Result<(), Failure> {
	refuseInPlace(&args.write)?;
	let mut terms: Vec<Term> = args.terms.iter().map(|text| Term { text: text.clone(), field: None }).collect();
	for spec in &args.fields {
		let (name, text) = spec.split_once('=').ok_or_else(|| buildUsageFailure(format!("--field expects NAME=TEXT, not {spec:?}")))?;
		terms.push(Term { text: text.to_owned(), field: Some(name.to_owned()) });
	}
	if terms.is_empty() && args.entryType.is_none() {
		return Err(buildUsageFailure("search needs a TEXT, a --field, or an --entry-type"));
	}
	let sources = resolveSources(std::slice::from_ref(&args.input), args.read.from)?;
	let options = SearchOptions { terms, entryType: args.entryType.clone(), exact: args.exact, caseSensitive: args.caseSensitive };
	let job = buildBibliographyJob(Operation::Search(options), sources, &args.read, &args.write, None)?;
	return run(job, session);
}


// --------------------------------------------------------------------------------------------- //
//
/// Handles `get`: one entry, by key or by position.
///
/// # Inputs
/// - `args`: the parsed `get` arguments.
/// - `session`: receives the diagnostics of the run.
///
/// # Output
/// Returns `Ok(())` after the job has run.
///
/// # Errors
/// Returns [Failure] when `--in-place` is given, when the input format cannot be told, or when the job fails.
pub fn get(args: &GetArgs, session: &mut Session) -> Result<(), Failure> {
	refuseInPlace(&args.write)?;
	let sources = resolveSources(std::slice::from_ref(&args.input), args.read.from)?;
	let options = GetOptions { key: args.key.clone(), position: args.position };
	let job = buildBibliographyJob(Operation::Get(options), sources, &args.read, &args.write, None)?;
	return run(job, session);
}


// --------------------------------------------------------------------------------------------- //
//
/// Handles `merge`: the policy for shared keys is required, and the core enforces it.
///
/// # Inputs
/// - `args`: the parsed `merge` arguments.
/// - `session`: receives the diagnostics of the run.
///
/// # Output
/// Returns `Ok(())` after the job has run.
///
/// # Errors
/// Returns [Failure] when an input format cannot be told, the output options are invalid, or the job fails.
pub fn merge(args: &MergeArgs, session: &mut Session) -> Result<(), Failure> {
	let sources = resolveSources(&args.inputs, args.read.from)?;
	let options = MergeOptions { policy: ConflictPolicy::from(args.policy), prefer: args.prefer.map(Prefer::from) };
	let job = buildBibliographyJob(Operation::Merge(options), sources, &args.read, &args.write, args.removed.clone())?;
	return run(job, session);
}


// --------------------------------------------------------------------------------------------- //
//
/// Handles `duplicates`: the groups of likely duplicates, as JSON.
/// Changes nothing.
///
/// # Inputs
/// - `args`: the parsed `duplicates` arguments.
/// - `session`: receives the diagnostics of the run.
///
/// # Output
/// Returns `Ok(())` after the report has been printed.
///
/// # Errors
/// Returns [Failure] when the input format cannot be told, or when the job fails.
pub fn runDuplicates(args: &DuplicatesArgs, session: &mut Session) -> Result<(), Failure> {
	let sources = resolveSources(std::slice::from_ref(&args.input), args.read.from)?;
	let options = DetectOptions { threshold: args.threshold.unwrap_or(DetectOptions::default().threshold) };
	let job = buildReportJob(Operation::Duplicates(options), sources, &args.read.parse);
	return run(job, session);
}


// --------------------------------------------------------------------------------------------- //
//
/// Handles `deduplicate`: the policy is required, and the core enforces it.
///
/// # Inputs
/// - `args`: the parsed `deduplicate` arguments.
/// - `session`: receives the diagnostics of the run.
///
/// # Output
/// Returns `Ok(())` after the job has run.
///
/// # Errors
/// Returns [Failure] when the input format cannot be told, the output options are invalid, or the job fails.
pub fn deduplicate(args: &DeduplicateArgs, session: &mut Session) -> Result<(), Failure> {
	let sources = resolveSources(std::slice::from_ref(&args.input), args.read.from)?;
	let options = DeduplicateOptions { policy: DuplicatePolicy::from(args.policy), prefer: args.prefer.map(Prefer::from), threshold: args.threshold };
	let job = buildBibliographyJob(Operation::Deduplicate(options), sources, &args.read, &args.write, args.removed.clone())?;
	return run(job, session);
}


// --------------------------------------------------------------------------------------------- //
//
/// Handles `keys`: generated citation keys, with the changes reported on standard error.
///
/// # Inputs
/// - `args`: the parsed `keys` arguments.
/// - `session`: receives the diagnostics of the run.
///
/// # Output
/// Returns `Ok(())` after the job has run.
///
/// # Errors
/// Returns [Failure] when the input format cannot be told, the output options are invalid, or the job fails.
pub fn runKeys(args: &KeysArgs, session: &mut Session) -> Result<(), Failure> {
	let sources = resolveSources(std::slice::from_ref(&args.input), args.read.from)?;
	let options = KeyOptions { scope: args.scope.into(), positions: (! args.position.is_empty()).then(|| args.position.clone()), forcedKey: args.forcedKey.clone(), reserved: args.reserved.clone() };
	let job = buildBibliographyJob(Operation::GenerateKeys(options), sources, &args.read, &args.write, None)?;
	return run(job, session);
}


// --------------------------------------------------------------------------------------------- //
