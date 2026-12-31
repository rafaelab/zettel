//! Compiles `tests/c/abi.c` against `include/zettel.h` and the built library with the system `cc`, and runs it: plainly, with AddressSanitizer, and under `leaks`.
//! What the system lacks is skipped with a message.

#![cfg(unix)]

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::Value;


// --------------------------------------------------------------------------------------------- //
//
#[test]
fn headerWorksFromC() {
	let directory = Path::new(env!("CARGO_TARGET_TMPDIR"));
	let program = directory.join("abi");
	let built = _buildLibrary();
	let library = built.parent().unwrap();
	let compiled = match _compile(library, &program, &[]) {
		Ok(compiled) => compiled,
		Err(error) if error.kind() == std::io::ErrorKind::NotFound => return _skip("the C tests: there is no `cc`"),
		Err(error) => panic!("`cc` could not be run: {error}"),
	};
	assert!(compiled.status.success(), "{}", _getReport(&compiled));
	let ran = Command::new(&program).output().unwrap();
	assert!(ran.status.success(), "{}", _getReport(&ran));

	let checked = directory.join("abiAsan");
	let compiled = _compile(library, &checked, &["-fsanitize=address", "-fno-omit-frame-pointer"]).unwrap();
	if compiled.status.success() {
		let ran = Command::new(&checked).output().unwrap();
		assert!(ran.status.success(), "{}", _getReport(&ran));
	} else {
		_skip("the AddressSanitizer run: `cc` cannot build with it");
	}

	// `leaks` cannot examine a program built with AddressSanitizer, so it gets the plain one.
	match Command::new("leaks").args(["--atExit", "--"]).arg(&program).output() {
		Err(_) => _skip("the leak check: there is no `leaks`"),
		Ok(ran) => {
			let report = _getReport(&ran);
			// Status 0: no leak; 1: leaks; anything else: `leaks` could not do its work.
			match ran.status.code() {
				Some(0) => {}
				Some(1) if report.contains("leaked bytes") => panic!("{report}"),
				_ => _skip(&format!("the leak check: `leaks` failed: {report}")),
			}
		}
	}
}


/// Builds the C library and gets its path.
///
/// `cargo test` does not say where it put it, and does not always build it, so Cargo is asked to build it and to name the file.
fn _buildLibrary() -> PathBuf {
	let manifest = Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
	let built = Command::new(env!("CARGO")).args(["build", "--offline", "--lib", "--message-format=json", "--manifest-path"]).arg(manifest).output().unwrap();
	assert!(built.status.success(), "{}", _getReport(&built));
	let name = format!("{}zettel{}", std::env::consts::DLL_PREFIX, std::env::consts::DLL_SUFFIX);
	let messages = String::from_utf8(built.stdout).unwrap();
	let parsed = messages.lines().filter_map(|line| serde_json::from_str::<Value>(line).ok());
	let files = parsed.flat_map(|message| message["filenames"].as_array().cloned().unwrap_or_default());
	let found = files.filter_map(|file| file.as_str().map(PathBuf::from)).find(|file| file.file_name().is_some_and(|n| n == name.as_str()));
	return found.unwrap_or_else(|| panic!("Cargo built no {name}"));
}


/// Compiles the C program to `program`, with the further `flags`.
fn _compile(library: &Path, program: &Path, flags: &[&str]) -> std::io::Result<Output> {
	let package = Path::new(env!("CARGO_MANIFEST_DIR"));
	let mut command = Command::new("cc");
	command.args(["-std=c11", "-Wall", "-Wextra", "-Werror", "-pedantic", "-g", "-D_POSIX_C_SOURCE=200809L"]).args(flags);
	command.arg("-I").arg(package.join("include")).arg(package.join("tests/c/abi.c"));
	command.arg("-L").arg(library).arg("-lzettel").arg("-lpthread");
	command.arg(format!("-Wl,-rpath,{}", library.display())).arg("-o").arg(program);
	return command.output();
}


/// Gets the status, standard output, and standard error of a run, as one text.
fn _getReport(output: &Output) -> String {
	return format!("{}\n{}{}", output.status, String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
}


/// Writes to the terminal even when the test harness captures output.
fn _skip(what: &str) {
	let _ = writeln!(std::io::stderr(), "zettel-ffi: skipped {what}");
}


// --------------------------------------------------------------------------------------------- //
