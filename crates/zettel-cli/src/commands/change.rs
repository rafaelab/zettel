//! Handlers of `remove` and `rename`: the core plans the change, and this file shows it and has it made.

use serde_json::Value;
use zettel_core::operations::remove::{RemoveOptions, planRemoval};
use zettel_core::operations::rename::planRename;
use zettel_core::{Failure, LossPolicy};

use super::Session;
use super::editing::{BibFile, cleanLine};
use super::job::writeStdout;
use crate::cli::{ChangeArgs, RemoveArgs, RenameArgs};


// --------------------------------------------------------------------------------------------- //
//                                            commands                                           //
// --------------------------------------------------------------------------------------------- //


/// Handles `remove`.
///
/// # Inputs
/// - `args`: the parsed `remove` arguments.
/// - `session`: receives the diagnostics of the reading and the plan.
///
/// # Output
/// Returns `Ok(())` after the removal has been printed, and made with `--in-place`.
///
/// # Errors
/// Returns [Failure] when the file cannot be read or written, or the removal is refused.
pub fn remove(args: &RemoveArgs, session: &mut Session) -> Result<(), Failure> {
	let file = BibFile::open(&args.input, args.change.inPlace, session)?;
	let planned = planRemoval(&file.lowered.bibliography, &args.keys, &RemoveOptions { force: args.force })?;
	session.diagnostics.extend(planned.diagnostics);
	let applied = file.apply(&planned.value.edits, LossPolicy::default(), session)?;
	let lines = planned.value.removed.iter().map(|r| format!("Remove {}", r.key)).collect();
	return _report(serde_json::to_value(&planned.value).unwrap_or_default(), lines, applied, &args.change);
}


/// Handles `rename`.
///
/// # Inputs
/// - `args`: the parsed `rename` arguments.
/// - `session`: receives the diagnostics of the reading and the plan.
///
/// # Output
/// Returns `Ok(())` after the change has been printed, and made with `--in-place`.
///
/// # Errors
/// Returns [Failure] when the file cannot be read or written, or the new key is refused.
pub fn rename(args: &RenameArgs, session: &mut Session) -> Result<(), Failure> {
	let file = BibFile::open(&args.input, args.change.inPlace, session)?;
	let planned = planRename(&file.lowered.bibliography, &args.from, &args.to)?;
	// The core notes each rewritten reference, which the report lists in words that also suit a preview.
	session.diagnostics.extend(planned.diagnostics.into_iter().filter(|d| d.getCode() != "references.rewritten"));
	let plan = planned.value;
	let applied = file.apply(&plan.edits, LossPolicy::default(), session)?;
	let mut lines = vec![if plan.edits.is_empty() { format!("Nothing to change: the key is already {}", plan.to) } else { format!("Rename {} to {}", plan.from, plan.to) }];
	lines.extend(plan.references.iter().map(|key| format!("  and the reference to it in {key}")));
	return _report(serde_json::to_value(&plan).unwrap_or_default(), lines, applied, &args.change);
}


/// Prints a plan as text, or as JSON with `applied`.
///
/// # Inputs
/// - `value`: the plan as JSON.
/// - `lines`: the plan in words; none are empty.
/// - `applied`: whether the file was changed.
/// - `change`: whether JSON is asked for, and `--in-place`.
///
/// # Errors
/// Returns [Failure] when standard output cannot be written.
fn _report(mut value: Value, mut lines: Vec<String>, applied: bool, change: &ChangeArgs) -> Result<(), Failure> {
	if change.json {
		value["applied"] = applied.into();
		return writeStdout(format!("{value:#}\n").as_bytes());
	}
	if applied {
		lines.push("The file was changed.".to_owned());
	} else if ! change.inPlace {
		lines.push("Nothing was written: add --in-place to make this change.".to_owned());
	}
	let text: String = lines.iter().map(|line| cleanLine(line) + "\n").collect();
	return writeStdout(text.as_bytes());
}


// --------------------------------------------------------------------------------------------- //
