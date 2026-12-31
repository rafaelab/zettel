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
use super::job::{bibliographyJob, refuseInPlace, reportJob, run, sources};
use crate::cli::{ConvertArgs, DeduplicateArgs, DuplicatesArgs, GetArgs, KeysArgs, MergeArgs, NormaliseArgs, SearchArgs, SortArgs, ValidateArgs};
use crate::diagnostics::usage;

/// `convert`, also `format`: the same request as the core's `render`.
pub fn convert(args: &ConvertArgs, session: &mut Session) -> Result<(), Failure> {
	let sources = sources(std::slice::from_ref(&args.input), args.read.from)?;
	let job = bibliographyJob(Operation::Render(NoOptions::default()), sources, &args.read, &args.write, None)?;
	run(job, session)
}

/// `validate`: the report is `{"valid": ...}`, and errors fail the run.
pub fn validate(args: &ValidateArgs, session: &mut Session) -> Result<(), Failure> {
	let sources = sources(std::slice::from_ref(&args.input), args.read.from)?;
	let job = reportJob(Operation::Validate(NoOptions::default()), sources, &args.read.parse);
	run(job, session)
}

/// `normalise`.
pub fn normalise(args: &NormaliseArgs, session: &mut Session) -> Result<(), Failure> {
	let sources = sources(std::slice::from_ref(&args.input), args.read.from)?;
	let options = NormaliseOptions { journals: args.journals, months: args.months.map(Into::into), fieldOrder: args.fieldOrder, dropEmpty: args.dropEmpty };
	let job = bibliographyJob(Operation::Normalise(options), sources, &args.read, &args.write, None)?;
	run(job, session)
}

/// `sort`. Without `--by`, the citation key.
pub fn sort(args: &SortArgs, session: &mut Session) -> Result<(), Failure> {
	let sources = sources(std::slice::from_ref(&args.input), args.read.from)?;
	let by = if args.by.is_empty() { SortOptions::default().by } else { args.by.clone() };
	let options = SortOptions { by, descending: args.descending };
	let job = bibliographyJob(Operation::Sort(options), sources, &args.read, &args.write, None)?;
	run(job, session)
}

/// `search`: the entries that match every term.
pub fn search(args: &SearchArgs, session: &mut Session) -> Result<(), Failure> {
	refuseInPlace(&args.write)?;
	let mut terms: Vec<Term> = args.terms.iter().map(|text| Term { text: text.clone(), field: None }).collect();
	for spec in &args.fields {
		let (name, text) = spec.split_once('=').ok_or_else(|| usage(format!("--field expects NAME=TEXT, not {spec:?}")))?;
		terms.push(Term { text: text.to_owned(), field: Some(name.to_owned()) });
	}
	if terms.is_empty() && args.entryType.is_none() {
		return Err(usage("search needs a TEXT, a --field, or an --entry-type"));
	}
	let sources = sources(std::slice::from_ref(&args.input), args.read.from)?;
	let options = SearchOptions { terms, entryType: args.entryType.clone(), exact: args.exact, caseSensitive: args.caseSensitive };
	let job = bibliographyJob(Operation::Search(options), sources, &args.read, &args.write, None)?;
	run(job, session)
}

/// `get`: one entry, by key or by position.
pub fn get(args: &GetArgs, session: &mut Session) -> Result<(), Failure> {
	refuseInPlace(&args.write)?;
	let sources = sources(std::slice::from_ref(&args.input), args.read.from)?;
	let options = GetOptions { key: args.key.clone(), position: args.position };
	let job = bibliographyJob(Operation::Get(options), sources, &args.read, &args.write, None)?;
	run(job, session)
}

/// `merge`: the policy for shared keys is required, and the core enforces it.
pub fn merge(args: &MergeArgs, session: &mut Session) -> Result<(), Failure> {
	let sources = sources(&args.inputs, args.read.from)?;
	let options = MergeOptions { policy: ConflictPolicy::from(args.policy), prefer: args.prefer.map(Prefer::from) };
	let job = bibliographyJob(Operation::Merge(options), sources, &args.read, &args.write, args.removed.clone())?;
	run(job, session)
}

/// `duplicates`: the groups of likely duplicates, as JSON. Changes nothing.
pub fn duplicates(args: &DuplicatesArgs, session: &mut Session) -> Result<(), Failure> {
	let sources = sources(std::slice::from_ref(&args.input), args.read.from)?;
	let options = DetectOptions { threshold: args.threshold.unwrap_or(DetectOptions::default().threshold) };
	let job = reportJob(Operation::Duplicates(options), sources, &args.read.parse);
	run(job, session)
}

/// `deduplicate`: the policy is required, and the core enforces it.
pub fn deduplicate(args: &DeduplicateArgs, session: &mut Session) -> Result<(), Failure> {
	let sources = sources(std::slice::from_ref(&args.input), args.read.from)?;
	let options = DeduplicateOptions { policy: DuplicatePolicy::from(args.policy), prefer: args.prefer.map(Prefer::from), threshold: args.threshold };
	let job = bibliographyJob(Operation::Deduplicate(options), sources, &args.read, &args.write, args.removed.clone())?;
	run(job, session)
}

/// `keys`: generated citation keys, with the changes reported on standard error.
pub fn keys(args: &KeysArgs, session: &mut Session) -> Result<(), Failure> {
	let sources = sources(std::slice::from_ref(&args.input), args.read.from)?;
	let options = KeyOptions {
		scope: args.scope.into(),
		positions: (!args.position.is_empty()).then(|| args.position.clone()),
		forcedKey: args.forcedKey.clone(),
		reserved: args.reserved.clone(),
	};
	let job = bibliographyJob(Operation::GenerateKeys(options), sources, &args.read, &args.write, None)?;
	run(job, session)
}
