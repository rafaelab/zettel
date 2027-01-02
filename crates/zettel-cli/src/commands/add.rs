//! Handler of `add`: looks a publication up, and shows or makes the changes that bring it into a BibTeX file.
//!
//! The core decides what changes ([planAddition]) and writes only those bytes (`SourceDocument::edit`); this file reads, asks the provider, and prints.

use std::fmt::Write;

use zettel_core::operations::add::{AddOptions, Candidate, Choice, FieldChange, Finding, Incoming, Plan, PlanStatus, planAddition};
use zettel_core::{Diagnostic, Entry, Failure, FieldValue, LossPolicy, Person, Severity, WorkId};
use zettel_providers::{LookupOptions, Source, Transport, lookup};

use super::Session;
use super::editing::{BibFile, cleanLine};
use super::job::writeStdout;
use crate::cli::AddArgs;
use crate::diagnostics::{buildFailure, buildNote, buildUsageFailure};


// --------------------------------------------------------------------------------------------- //
//
/// The environment variable that holds the SciX token.
const scixTokenVariable: &str = "SCIX_TOKEN";


/// The number of characters of a value that the report shows; the JSON form has all of them.
const longestValue: usize = 300;


// --------------------------------------------------------------------------------------------- //
//                                            command                                            //
// --------------------------------------------------------------------------------------------- //


/// Reads the SciX token from the environment.
///
/// # Output
/// Returns the token, or `None` when the variable is unset or blank.
pub fn readScixToken() -> Option<String> {
	return std::env::var(scixTokenVariable).ok().map(|token| token.trim().to_owned()).filter(|token| ! token.is_empty());
}


// --------------------------------------------------------------------------------------------- //
//
/// Handles `add`.
///
/// The file is written only with `--in-place`, and only if there is something to change.
/// The edited text is built in a preview too, so that a preview fails where the change would.
///
/// # Inputs
/// - `args`: the parsed `add` arguments.
/// - `transport`: what sends the request.
/// - `scixToken`: the token for SciX, when there is one.
/// - `session`: receives the diagnostics of the reading, the provider, and the plan.
///
/// # Output
/// Returns `Ok(())` after the plan has been printed, and carried out with `--in-place`.
///
/// # Errors
/// Returns [Failure] when the arguments do not fit together, when the file cannot be read or written, when the provider gives no record, when the edit is refused, or with the code `add.needsChoice` when `--in-place` is given and a choice is left to the user.
pub fn add(args: &AddArgs, transport: &dyn Transport, scixToken: Option<String>, session: &mut Session) -> Result<(), Failure> {
	let id = WorkId::parse(&args.identifier).ok_or_else(|| buildUsageFailure(format!("{:?} is not a DOI, an arXiv number, or a bibcode", args.identifier)))?;
	let file = BibFile::open(&args.input, args.inPlace, session)?;

	let source = args.provider.unwrap_or_else(|| Source::chooseFor(&id));
	let options = LookupOptions { scixToken, ..LookupOptions::default() };
	let found = lookup(transport, source, &id, &options).map_err(|error| {
		let code = error.getCode();
		let mut failure = Failure::from(error);
		if code == "provider.missingToken" {
			failure = buildFailure(code, format!("SciX answers only with the token of an account: set the environment variable {scixTokenVariable} to yours"));
		}
		return failure;
	})?;

	let title = _describeRecord(&found.value.entry);
	let incoming = Incoming { entry: found.value.entry, provider: source.getName().to_owned(), asked: id, aliases: found.value.aliases };
	let choice = match &args.key {
		Some(key) => Choice::Key(key.clone()),
		None if args.new => Choice::New,
		None => Choice::Undecided,
	};
	let planned = planAddition(&file.lowered.bibliography, &incoming, &AddOptions { choice, replaceFields: args.replaceFields.clone() })?;
	let plan = planned.value;
	session.diagnostics.extend(_selectDiagnostics(found.diagnostics, &plan));
	session.diagnostics.extend(planned.diagnostics);

	let allowLoss = if args.allowLoss.iter().any(|code| code == "all") { LossPolicy::AllowAll } else { LossPolicy::Allow(args.allowLoss.iter().cloned().collect()) };
	let outcome = file.apply(&plan.edits, allowLoss, session);

	let applied = matches!(outcome, Ok(true));
	let report = if args.json { _writeJson(&plan, applied) } else { _writeText(&plan, &title, applied, outcome.is_ok() && ! args.inPlace) };
	writeStdout(report.as_bytes())?;
	outcome?;
	if plan.status == PlanStatus::Review {
		let message = "choose the entry to update with --key KEY, or add a new one with --new";
		if args.inPlace {
			return Err(buildFailure("add.needsChoice", format!("nothing is written: {message}")));
		}
		session.push(buildNote("add.needsChoice", Severity::Warning, message));
	}
	return Ok(());
}


/// Selects what the provider's adapter reported about the fields that the plan writes.
///
/// # Inputs
/// - `diagnostics`: those of the lookup.
/// - `plan`: the plan.
///
/// # Output
/// Returns the diagnostics that matter for the plan, attached to its key.
/// For a new entry, those include what the record lacks and what was not imported.
fn _selectDiagnostics(diagnostics: Vec<Diagnostic>, plan: &Plan) -> Vec<Diagnostic> {
	let Some(key) = plan.key.as_deref().filter(|_| ! plan.edits.is_empty()) else { return Vec::new() };
	let isWritten = |field: &str| plan.additions.iter().chain(&plan.replacements).any(|change| change.field == field);
	let isAboutEntry = |code: &str| matches!(code, "provider.missingField" | "provider.typeAsMisc" | "provider.unknownType" | "provider.dropped");
	return diagnostics.into_iter().filter(|d| d.getField().is_none_or(isWritten) || (plan.status == PlanStatus::New && isAboutEntry(d.getCode()))).map(|d| d.attachEntry(key)).collect();
}


// --------------------------------------------------------------------------------------------- //
//                                             report                                            //
// --------------------------------------------------------------------------------------------- //


/// Writes the plan as JSON.
///
/// # Inputs
/// - `plan`: the plan.
/// - `applied`: whether the file was changed.
///
/// # Output
/// Returns one pretty JSON object, the members of `plan` and `applied`, with a final newline.
fn _writeJson(plan: &Plan, applied: bool) -> String {
	// A plan is plain data, which cannot fail to serialise.
	let mut value = serde_json::to_value(plan).unwrap_or_default();
	value["applied"] = applied.into();
	return format!("{value:#}\n");
}


// --------------------------------------------------------------------------------------------- //
//
/// Writes the plan for a reader.
///
/// # Inputs
/// - `plan`: the plan.
/// - `title`: the record in a few words.
/// - `applied`: whether the file was changed.
/// - `isPreview`: whether to say how the changes are made.
///
/// # Output
/// Returns the lines, each ending in a newline.
fn _writeText(plan: &Plan, title: &str, applied: bool, isPreview: bool) -> String {
	let key = plan.key.as_deref().unwrap_or_default();
	let record = format!("{} from {}", plan.identifier, plan.provider);
	let mut lines = vec![match plan.status {
		PlanStatus::New => format!("New entry {key}: {record}"),
		PlanStatus::Update => format!("Update of {key}: {record}"),
		PlanStatus::Unchanged => format!("Nothing to change in {key}: {record}"),
		PlanStatus::Review => format!("Your choice is needed: {record}"),
	}];
	if plan.status != PlanStatus::New {
		lines.push(format!("  {title}"));
	}

	let (target, others): (Vec<&Candidate>, Vec<&Candidate>) = plan.candidates.iter().partition(|c| plan.status != PlanStatus::New && plan.key.as_ref() == Some(&c.key));
	let mut addFindings = |heading: String, evidence: &[Finding], conflicts: &[Finding]| {
		lines.extend([String::new(), heading]);
		lines.extend(evidence.iter().map(|f| format!("  for      {}: {}", f.kind, f.detail)));
		lines.extend(conflicts.iter().map(|f| format!("  against  {}: {}", f.kind, f.detail)));
	};
	if ! plan.conflicts.is_empty() {
		addFindings("Doubts about the record".to_owned(), &[], &plan.conflicts);
	}
	for candidate in target {
		addFindings(format!("Why {}", candidate.key), &candidate.evidence, &candidate.conflicts);
	}
	for candidate in others {
		addFindings(format!("Possibly the same work: {} (entry at position {})", candidate.key, candidate.position), &candidate.evidence, &candidate.conflicts);
	}

	let mut addChanges = |heading: &str, changes: &[FieldChange]| {
		if changes.is_empty() {
			return;
		}
		lines.extend([String::new(), heading.to_owned()]);
		for change in changes {
			match &change.local {
				None => lines.push(format!("  + {} = {}", change.field, _shorten(&change.remote))),
				Some(local) => {
					let width = plan.provider.len().max("library".len());
					lines.push(format!("  {}", change.field));
					lines.push(format!("    {:width$}  {}", "library", _shorten(local)));
					lines.push(format!("    {:width$}  {}", plan.provider, _shorten(&change.remote)));
				}
			}
		}
	};
	addChanges(if plan.status == PlanStatus::New { "Fields" } else { "Additions (your entry lacks them)" }, &plan.additions);
	addChanges("Replacements (as you asked)", &plan.replacements);
	addChanges("Differences (your value is kept, unless you give --replace-field FIELD)", &plan.differences);

	if applied {
		lines.extend([String::new(), "The file was changed.".to_owned()]);
	} else if isPreview && ! plan.edits.is_empty() {
		lines.extend([String::new(), "Nothing was written: add --in-place to make these changes.".to_owned()]);
	}
	let mut text = String::new();
	for line in lines {
		// Cannot fail on a string.
		let _ = writeln!(text, "{}", cleanLine(&line));
	}
	return text;
}


/// Describes a record by its first author, its year, and its title, as far as it has them.
///
/// # Inputs
/// - `entry`: the record.
///
/// # Output
/// Returns the words on one line.
fn _describeRecord(entry: &Entry) -> String {
	let get = |name: &str| entry.get(name).and_then(FieldValue::getTextValue).map(str::to_owned);
	let author = match entry.get("author") {
		Some(FieldValue::Names(list)) => list.getNames().first().map(|person| {
			let name = match person {
				Person::Personal(name) => name.getFamily(),
				Person::Literal(name) => name.getStr(),
			};
			return if list.getNames().len() > 1 { format!("{name} and others") } else { name.to_owned() };
		}),
		_ => None,
	};
	let parts: Vec<String> = [author, get("year"), get("title")].into_iter().flatten().collect();
	return if parts.is_empty() { "the record has no author, year, or title".to_owned() } else { parts.join(", ") };
}


/// Shortens a value for the report: some papers have thousands of authors.
///
/// # Inputs
/// - `text`: the value.
///
/// # Output
/// Returns `text`, or its beginning and its length when it is longer than `longestValue`.
fn _shorten(text: &str) -> String {
	return match text.char_indices().nth(longestValue) {
		Some((end, _)) => format!("{}... ({} characters)", &text[.. end], text.chars().count()),
		None => text.to_owned(),
	};
}


// --------------------------------------------------------------------------------------------- //
//                                             tests                                             //
// --------------------------------------------------------------------------------------------- //


#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn longValuesAreShortenedInTheTextOnly() {
		assert_eq!(_shorten(&"é".repeat(longestValue)), "é".repeat(longestValue));
		assert_eq!(_shorten(&"é".repeat(longestValue + 1)), format!("{}... (301 characters)", "é".repeat(longestValue)));
	}


	#[test]
	fn bothFormsOfTheReportSayWhatDiffers() {
		let change = |field: &str, local: Option<&str>| FieldChange { field: field.to_owned(), local: local.map(str::to_owned), remote: "new".to_owned() };
		let plan = Plan { status: PlanStatus::Update, provider: "crossref".to_owned(), identifier: "10.1002/andp.19053221004".to_owned(), key: Some("k".to_owned()), additions: vec![change("issn", None)], replacements: vec![], differences: vec![change("pages", Some("old"))], candidates: vec![], conflicts: vec![], edits: vec![] };
		let text = _writeText(&plan, "T", false, true);
		assert!(text.contains("  + issn = new\n") && text.contains("  pages\n    library   old\n    crossref  new\n"), "{text}");

		let json: serde_json::Value = serde_json::from_str(&_writeJson(&plan, true)).unwrap();
		assert_eq!((&json["status"], &json["key"], &json["applied"]), (&"update".into(), &"k".into(), &true.into()));
		assert_eq!(json["differences"][0], serde_json::json!({"field": "pages", "local": "old", "remote": "new"}));
	}
}


// --------------------------------------------------------------------------------------------- //
