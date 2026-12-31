//! Files and streams: reading inputs as UTF-8, choosing formats from extensions, and replacing output files atomically.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use zettel_core::operations::execute::FormatName;
use zettel_core::{Failure, Severity};

use crate::diagnostics::{buildFailure, buildNote};


// --------------------------------------------------------------------------------------------- //
//
/// Set once a result has gone to standard output.
#[allow(non_upper_case_globals)]
static stdoutWritten: AtomicBool = AtomicBool::new(false);


// --------------------------------------------------------------------------------------------- //
//                                       paths and formats                                       //
// --------------------------------------------------------------------------------------------- //


/// Whether `path` is the conventional `-`, which stands for standard input or output.
///
/// # Inputs
/// - `path`: the path to test.
///
/// # Output
/// Returns `true` when `path` is exactly `-`, and `false` otherwise.
pub fn isDash(path: &Path) -> bool {
	return path.as_os_str() == "-";
}


// --------------------------------------------------------------------------------------------- //
//
/// The name of `path` for messages.
///
/// # Inputs
/// - `path`: the path to name.
///
/// # Output
/// Returns `standard input` for `-`, and otherwise the path as text.
pub fn display(path: &Path) -> String {
	if isDash(path) {
		return "standard input".to_owned();
	}
	return path.display().to_string();
}


// --------------------------------------------------------------------------------------------- //
//
/// The directory that holds `path`, `.` for a bare file name.
///
/// # Inputs
/// - `path`: the file or directory whose parent is wanted.
///
/// # Output
/// Returns the parent of `path`, or `.` when `path` has no parent or the parent is empty.
pub fn getParentDir(path: &Path) -> PathBuf {
	return match path.parent() {
		Some(parent) if ! parent.as_os_str().is_empty() => parent.to_path_buf(),
		_ => PathBuf::from("."),
	};
}


// --------------------------------------------------------------------------------------------- //
//
/// The format named by the extension of `path`, ignoring case.
///
/// `bib` and `bibtex` name BibTeX, `json` names JSON, `jsonl` names JSON Lines, and `yaml` and `yml` name YAML.
///
/// # Inputs
/// - `path`: the path whose extension is examined.
///
/// # Output
/// Returns the [FormatName] of the extension, or `None` when there is no extension, it is not UTF-8, or it names no known format.
pub fn formatOfPath(path: &Path) -> Option<FormatName> {
	let extension = path.extension()?.to_str()?.to_ascii_lowercase();
	return match extension.as_str() {
		"bib" | "bibtex" => Some(FormatName::Bibtex),
		"json" => Some(FormatName::Json),
		"jsonl" => Some(FormatName::Jsonl),
		"yaml" | "yml" => Some(FormatName::Yaml),
		_ => None,
	};
}


// --------------------------------------------------------------------------------------------- //
//                                            reading                                            //
// --------------------------------------------------------------------------------------------- //


/// Reads `path`, or standard input for `-`, which must be UTF-8.
///
/// # Inputs
/// - `path`: the file to read, or `-` for standard input.
///
/// # Output
/// Returns the contents of the file as text.
///
/// # Errors
/// Returns [Failure] with the code `cli.io.read` when the file cannot be read, or with the code `cli.notUtf8` when its bytes are not UTF-8.
pub fn readText(path: &Path) -> Result<String, Failure> {
	let bytes = _readBytes(path).map_err(|error| buildFailure("cli.io.read", format!("cannot read {}: {error}", display(path))))?;
	return String::from_utf8(bytes).map_err(|error| {
		let at = error.utf8_error().valid_up_to() + 1;
		let message = format!("{} is not UTF-8: byte {at} is not part of a UTF-8 sequence", display(path));
		return Failure::from(buildNote("cli.notUtf8", Severity::Error, message));
	});
}


/// Reads all the bytes of `path`, or of standard input for `-`.
///
/// # Inputs
/// - `path`: the file to read, or `-` for standard input.
///
/// # Output
/// Returns the bytes read.
///
/// # Errors
/// Returns [io::Error] when the file or standard input cannot be read.
fn _readBytes(path: &Path) -> io::Result<Vec<u8>> {
	if isDash(path) {
		let mut bytes = Vec::new();
		io::stdin().lock().read_to_end(&mut bytes)?;
		return Ok(bytes);
	} else {
		return fs::read(path);
	}
}


// --------------------------------------------------------------------------------------------- //
//
/// Reads a file referenced by `\@input` in a `.aux` file.
///
/// Looks up `name` as written inside `dir`, or `name.aux` when `name` has no `.aux` extension.
/// The first candidate that is a file is read.
///
/// # Inputs
/// - `dir`: directory containing the `.aux` file.
/// - `name`: file name from `\@input`, with or without the `.aux` extension.
///
/// # Output
/// Returns `Ok(Some((path, text)))` when a matching file is found, or `Ok(None)` when neither candidate exists.
///
/// # Errors
/// Returns [Failure] if a matching file exists but cannot be read as text.
pub fn readIncluded(dir: &Path, name: &str) -> Result<Option<(PathBuf, String)>, Failure> {
	let mut candidates = vec![name.to_owned()];
	if ! name.ends_with(".aux") {
		candidates.push(format!("{name}.aux"));
	}
	for candidate in candidates {
		let path = dir.join(candidate);
		if path.is_file() {
			let text = readText(&path)?;
			return Ok(Some((path, text)));
		}
	}
	return Ok(None);
}


// --------------------------------------------------------------------------------------------- //
//                                            writing                                            //
// --------------------------------------------------------------------------------------------- //


/// Writes `bytes` to `path` by way of a temporary file in the same directory, which then replaces `path` in one step.
///
/// A symbolic link is followed.
/// The temporary file is removed when the write fails, and an existing file keeps its permissions.
///
/// # Inputs
/// - `path`: the file to write, or the file that a symbolic link at `path` leads to.
/// - `bytes`: the contents to write.
///
/// # Output
/// Returns `Ok(())` once the file has been replaced.
///
/// # Errors
/// Returns [io::Error] when `path` has no file name, or when the temporary file cannot be created, written, synchronised, or renamed over the target.
pub fn writeAtomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
	let target = follow(path);
	let dir = getParentDir(&target);
	let name = target.file_name().ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "the path has no file name"))?;
	let permissions = fs::metadata(&target).ok().map(|m| m.permissions());
	// A replacement is private until it has the permissions of the file that it replaces.
	let (temporary, mut file) = _createTemporary(&dir, name, permissions.is_some())?;
	// Every step after the temporary file exists, so that a failure in any of them can remove it below.
	let written = (|| {
		file.write_all(bytes)?;
		file.sync_all()?;
		drop(file);
		if let Some(permissions) = permissions {
			fs::set_permissions(&temporary, permissions)?;
		}
		fs::rename(&temporary, &target)?;
		_syncDirectory(&dir);
		return Ok(());
	})();
	if written.is_err() {
		let _ = fs::remove_file(&temporary);
	}
	return written;
}


/// Creates a new, empty file in `dir` for a write to `name`.
///
/// The name starts with a dot, then `name`, then the process id and an attempt number, so that no two writers of this process share it.
/// Up to 1000 names are tried.
///
/// # Inputs
/// - `dir`: directory in which to create the file.
/// - `name`: file name of the target that the temporary file stands for.
/// - `private`: on Unix, gives the file no access for others from the moment it exists.
///
/// # Output
/// Returns the path of the new file, and the file opened for writing.
///
/// # Errors
/// Returns [io::Error] when the file cannot be created for a reason other than an existing name, or when all 1000 names are taken.
fn _createTemporary(dir: &Path, name: &std::ffi::OsStr, private: bool) -> io::Result<(PathBuf, File)> {
	let process = std::process::id();
	for attempt in 0 .. 1000u32 {
		let candidate = dir.join(format!(".{}.{process}-{attempt}.tmp", name.to_string_lossy()));
		let mut options = OpenOptions::new();
		options.write(true).create_new(true);
		#[cfg(unix)]
		if private {
			std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
		}
		#[cfg(not(unix))]
		let _ = private;
		match options.open(&candidate) {
			Ok(file) => return Ok((candidate, file)),
			Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
			Err(error) => return Err(error),
		}
	}
	return Err(io::Error::new(io::ErrorKind::AlreadyExists, "no free name for a temporary file"));
}


/// Makes a rename durable on Unix, where a directory can be synchronised.
///
/// Failures are ignored, since the rename has already happened.
///
/// # Inputs
/// - `dir`: directory whose entries are synchronised.
#[cfg(unix)]
fn _syncDirectory(dir: &Path) {
	if let Ok(directory) = File::open(dir) {
		let _ = directory.sync_all();
	}
}


/// Does nothing, since a directory cannot be synchronised on this platform.
///
/// # Inputs
/// - `dir`: directory that would be synchronised.
#[cfg(not(unix))]
fn _syncDirectory(_dir: &Path) {}


// --------------------------------------------------------------------------------------------- //
//
/// Writes `bytes` to standard output.
/// A write that is not empty is remembered, for [hasWrittenStdout].
///
/// # Inputs
/// - `bytes`: the bytes to write.
///
/// # Output
/// Returns `Ok(())` once the bytes are written and standard output is flushed.
///
/// # Errors
/// Returns [io::Error] when writing or flushing standard output fails.
pub fn writeStdout(bytes: &[u8]) -> io::Result<()> {
	if ! bytes.is_empty() {
		stdoutWritten.store(true, Ordering::Relaxed);
	}
	let mut stdout = io::stdout().lock();
	stdout.write_all(bytes)?;
	return stdout.flush();
}


// --------------------------------------------------------------------------------------------- //
//
/// Whether [writeStdout] has written anything.
///
/// # Output
/// Returns `true` after a write that was not empty.
pub fn hasWrittenStdout() -> bool {
	return stdoutWritten.load(Ordering::Relaxed);
}


// --------------------------------------------------------------------------------------------- //
//                                       identity of files                                       //
// --------------------------------------------------------------------------------------------- //


/// The file that `path` names: canonical if it exists, and otherwise the end of its chain of symbolic links, in its canonical directory where that exists.
///
/// # Inputs
/// - `path`: the path to resolve.
///   It need not exist.
///
/// # Output
/// Returns the canonical path when `path` exists.
/// Otherwise returns the end of the chain of at most 40 symbolic links, with its parent directory canonicalised when that directory exists.
fn follow(path: &Path) -> PathBuf {
	if let Ok(found) = fs::canonicalize(path) {
		return found;
	}
	let mut path = path.to_path_buf();
	// As many links as Linux follows.
	for _ in 0 .. 40 {
		match fs::read_link(&path) {
			Ok(target) => path = getParentDir(&path).join(target),
			Err(_) => break,
		}
	}
	return match (fs::canonicalize(getParentDir(&path)), path.file_name()) {
		(Ok(dir), Some(name)) => dir.join(name),
		_ => path,
	};
}


// --------------------------------------------------------------------------------------------- //
//
/// Whether `a` and `b` name one file.
/// Two files that do not exist yet are taken for one when their names in one directory differ only in case, since the volume may ignore it.
///
/// # Inputs
/// - `a`: the first path.
/// - `b`: the second path.
///
/// # Output
/// Returns `true` when both paths resolve to the same identity, or when neither exists and their names and directories match as described above.
/// Returns `false` otherwise.
pub fn isSameFile(a: &Path, b: &Path) -> bool {
	let (a, b) = (follow(a), follow(b));
	return match (_identity(&a), _identity(&b)) {
		(Some(a), Some(b)) => a == b,
		(None, None) => {
			let name = |p: &Path| p.file_name().map(|n| n.to_string_lossy().to_lowercase());
			let dir = |p: &Path| _identity(&getParentDir(p));
			a == b || (name(&a) == name(&b) && dir(&a).is_some() && dir(&a) == dir(&b))
		}
		_ => false,
	};
}


/// What identifies an existing file or directory, whatever name reaches it: another case on a volume that ignores it, or a hard link.
///
/// # Inputs
/// - `path`: the file or directory to identify.
///
/// # Output
/// Returns the device and inode numbers of `path`, or `None` when its metadata cannot be read.
#[cfg(unix)]
fn _identity(path: &Path) -> Option<(u64, u64)> {
	use std::os::unix::fs::MetadataExt;
	return fs::metadata(path).ok().map(|m| (m.dev(), m.ino()));
}


/// What identifies an existing file or directory on platforms without device and inode numbers: its canonical path.
///
/// # Inputs
/// - `path`: the file or directory to identify.
///
/// # Output
/// Returns the canonical path of `path`, or `None` when it cannot be resolved.
#[cfg(not(unix))]
fn _identity(path: &Path) -> Option<PathBuf> {
	return fs::canonicalize(path).ok();
}


// --------------------------------------------------------------------------------------------- //
