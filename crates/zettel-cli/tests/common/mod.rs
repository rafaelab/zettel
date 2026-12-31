//! Helpers of the black-box tests: a scratch directory per test, and the `zettel` binary run with arguments, standard input, and its working directory.
//! Standard library only.

// Each test binary compiles this module and uses only some of its helpers.
#![allow(dead_code)]

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};


// --------------------------------------------------------------------------------------------- //
//                                       scratch directory                                       //
// --------------------------------------------------------------------------------------------- //


/// A directory that is created for one test and removed when the test ends.
///
/// `path` is the directory.
pub struct Scratch {
	path: PathBuf,
}


impl Scratch {
	/// Creates an empty directory for the test `name`.
	pub fn new(name: &str) -> Self {
		let path = std::env::temp_dir().join(format!("zettel-cli-tests-{}-{name}", std::process::id()));
		let _ = fs::remove_dir_all(&path);
		fs::create_dir_all(&path).expect("the scratch directory can be created");
		return Self { path };
	}

	/// Returns the directory.
	pub fn getPath(&self) -> &Path {
		return &self.path;
	}

	/// Writes `contents` to `name` in the directory and returns the path (as a name).
	pub fn write(&self, name: &str, contents: &str) -> String {
		fs::write(self.path.join(name), contents).expect("the file can be written");
		return name.to_owned();
	}

	/// Writes raw bytes to `name`.
	pub fn writeBytes(&self, name: &str, contents: &[u8]) -> String {
		fs::write(self.path.join(name), contents).expect("the file can be written");
		return name.to_owned();
	}

	/// Reads `name` in the directory as text.
	pub fn read(&self, name: &str) -> String {
		return fs::read_to_string(self.path.join(name)).expect("the file can be read");
	}

	/// Whether `name` exists in the directory.
	pub fn hasFile(&self, name: &str) -> bool {
		return self.path.join(name).exists();
	}

	/// The names of the files in the directory, sorted.
	pub fn listNames(&self) -> Vec<String> {
		let mut names: Vec<String> = fs::read_dir(&self.path).expect("the directory can be read").map(|entry| entry.expect("an entry").file_name().to_string_lossy().into_owned()).collect();
		names.sort();
		return names;
	}
}


impl Drop for Scratch {
	fn drop(&mut self) {
		let _ = fs::remove_dir_all(&self.path);
	}
}


// --------------------------------------------------------------------------------------------- //
//                                       running the binary                                      //
// --------------------------------------------------------------------------------------------- //


/// The result of one run of the binary.
///
/// # Fields
/// - `status`: the exit status.
/// - `stdout`: standard output, as text.
/// - `stderr`: standard error, as text.
pub struct Run {
	pub status: i32,
	pub stdout: String,
	pub stderr: String,
}


// --------------------------------------------------------------------------------------------- //
//
/// Runs `zettel` with `args` in `dir`, with no standard input.
pub fn runZettel(dir: &Path, args: &[&str]) -> Run {
	return run(dir, args, None);
}


/// Runs `zettel` with `args` in `dir`, with `stdin` as standard input.
pub fn runZettelWithStdin(dir: &Path, args: &[&str], stdin: &str) -> Run {
	return run(dir, args, Some(stdin));
}


fn run(dir: &Path, args: &[&str], stdin: Option<&str>) -> Run {
	let mut command = Command::new(env!("CARGO_BIN_EXE_zettel"));
	command.args(args).current_dir(dir).stdin(if stdin.is_some() { Stdio::piped() } else { Stdio::null() }).stdout(Stdio::piped()).stderr(Stdio::piped());
	let mut child = command.spawn().expect("the binary can be started");
	if let Some(text) = stdin {
		let mut pipe = child.stdin.take().expect("standard input is piped");
		pipe.write_all(text.as_bytes()).expect("standard input is written");
	}
	let output = child.wait_with_output().expect("the binary finishes");
	return Run { status: output.status.code().expect("the binary exits normally"), stdout: String::from_utf8_lossy(&output.stdout).into_owned(), stderr: String::from_utf8_lossy(&output.stderr).into_owned() };
}


// --------------------------------------------------------------------------------------------- //
//
/// Asserts the exit status, showing standard error when it differs.
pub fn expectStatus(run: &Run, status: i32) {
	assert_eq!(run.status, status, "exit status; stderr was:\n{}\nstdout was:\n{}", run.stderr, run.stdout);
}


// --------------------------------------------------------------------------------------------- //
//                                          sample data                                          //
// --------------------------------------------------------------------------------------------- //


/// A two-entry BibTeX library: one article with an author list, one book.
pub const sampleLibrary: &str = "\
@article{doe2024,
\tauthor = {Doe, Jane and Roe, John},
\ttitle = {A Sample Entry},
\tjournal = {Journal of Testing},
\tyear = {2024},
\tdoi = {10.1000/example}
}
@book{smith2020a,
\tauthor = {Smith, Ann},
\ttitle = {Another Book},
\tpublisher = {Example Press},
\tyear = {2020}
}
";


// --------------------------------------------------------------------------------------------- //
