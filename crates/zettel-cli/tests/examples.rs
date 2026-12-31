//! Runs every `examples/*/run.sh` and compares its output with `expected.txt`.
//! An example with a file `network` is skipped.

#![cfg(unix)]

use std::fs;
use std::path::Path;
use std::process::Command;


// --------------------------------------------------------------------------------------------- //
//                                            examples                                           //
// --------------------------------------------------------------------------------------------- //


#[test]
fn examplesGiveTheirDocumentedOutput() {
	let examples = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples");
	let mut count = 0;

	for entry in fs::read_dir(examples).expect("the examples directory exists") {
		let dir = entry.expect("an entry").path();
		if ! dir.join("run.sh").is_file() || dir.join("network").exists() {
			continue;
		}
		let output = Command::new("sh").args(["-c", "sh run.sh 2>&1"]).current_dir(&dir).env("ZETTEL", env!("CARGO_BIN_EXE_zettel")).output().expect("sh can be started");
		let expected = fs::read_to_string(dir.join("expected.txt")).expect("expected.txt can be read");
		assert_eq!(String::from_utf8_lossy(&output.stdout), expected, "{}", dir.display());
		assert!(output.status.success(), "{}", dir.display());
		count += 1;
	}

	assert!(count >= 5, "only {count} examples were run");
}


// --------------------------------------------------------------------------------------------- //
