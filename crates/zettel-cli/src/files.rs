//! Files and streams: reading inputs as UTF-8, choosing formats from extensions, and replacing output files atomically.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use zettel_core::operations::execute::FormatName;
use zettel_core::{Failure, Severity};

use crate::diagnostics::{failure, note};

/// Whether `path` is the conventional `-`, which stands for standard input or output.
pub fn isDash(path: &Path) -> bool {
	path.as_os_str() == "-"
}

/// The name of `path` for messages.
pub fn display(path: &Path) -> String {
	if isDash(path) { "standard input".to_owned() } else { path.display().to_string() }
}

/// The directory that holds `path`, `.` for a bare file name.
pub fn parentDir(path: &Path) -> PathBuf {
	match path.parent() {
		Some(parent) if !parent.as_os_str().is_empty() => parent.to_path_buf(),
		_ => PathBuf::from("."),
	}
}

/// The format named by the extension of `path`, ignoring case.
pub fn formatOfPath(path: &Path) -> Option<FormatName> {
	let extension = path.extension()?.to_str()?.to_ascii_lowercase();
	match extension.as_str() {
		"bib" | "bibtex" => Some(FormatName::Bibtex),
		// As Zettel.jl does, `.jsonl` is read as one JSON document, not as JSON Lines.
		"json" | "jsonl" => Some(FormatName::Json),
		"yaml" | "yml" => Some(FormatName::Yaml),
		_ => None,
	}
}

/// Reads `path`, or standard input for `-`, which must be UTF-8.
pub fn readText(path: &Path) -> Result<String, Failure> {
	let bytes = readBytes(path).map_err(|error| failure("cli.io.read", format!("cannot read {}: {error}", display(path))))?;
	String::from_utf8(bytes).map_err(|error| {
		let at = error.utf8_error().valid_up_to() + 1;
		let message = format!("{} is not UTF-8: byte {at} is not part of a UTF-8 sequence", display(path));
		Failure::from(note("cli.notUtf8", Severity::Error, message))
	})
}

fn readBytes(path: &Path) -> io::Result<Vec<u8>> {
	if isDash(path) {
		let mut bytes = Vec::new();
		io::stdin().lock().read_to_end(&mut bytes)?;
		Ok(bytes)
	} else {
		fs::read(path)
	}
}

/// A file named by `\@input` in a `.aux` file: `name` as written, or `name.aux` when `name` has no `.aux` extension, looked up beside the `.aux` file. Returns its path and text, or `None` when there is no such file.
pub fn readIncluded(dir: &Path, name: &str) -> Result<Option<(PathBuf, String)>, Failure> {
	let mut candidates = vec![name.to_owned()];
	if !name.ends_with(".aux") {
		candidates.push(format!("{name}.aux"));
	}
	for candidate in candidates {
		let path = dir.join(candidate);
		if path.is_file() {
			let text = readText(&path)?;
			return Ok(Some((path, text)));
		}
	}
	Ok(None)
}

/// Writes `bytes` to `path` by way of a temporary file in the same directory, which then replaces `path` in one step. A symbolic link is followed. The temporary file is removed when the write fails, and an existing file keeps its permissions.
pub fn writeAtomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
	let target = follow(path);
	let dir = parentDir(&target);
	let name = target.file_name().ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "the path has no file name"))?;
	let permissions = fs::metadata(&target).ok().map(|m| m.permissions());
	let (temporary, mut file) = createTemporary(&dir, name)?;
	let written = (|| {
		file.write_all(bytes)?;
		file.sync_all()?;
		drop(file);
		if let Some(permissions) = permissions {
			fs::set_permissions(&temporary, permissions)?;
		}
		fs::rename(&temporary, &target)?;
		syncDirectory(&dir);
		Ok(())
	})();
	if written.is_err() {
		let _ = fs::remove_file(&temporary);
	}
	written
}

/// A new file in `dir` whose name starts with a dot and the name of the target, so that no two writers of this process share it.
fn createTemporary(dir: &Path, name: &std::ffi::OsStr) -> io::Result<(PathBuf, File)> {
	let process = std::process::id();
	for attempt in 0..1000u32 {
		let candidate = dir.join(format!(".{}.{process}-{attempt}.tmp", name.to_string_lossy()));
		match OpenOptions::new().write(true).create_new(true).open(&candidate) {
			Ok(file) => return Ok((candidate, file)),
			Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
			Err(error) => return Err(error),
		}
	}
	Err(io::Error::new(io::ErrorKind::AlreadyExists, "no free name for a temporary file"))
}

/// Makes a rename durable on Unix, where a directory can be synchronised.
#[cfg(unix)]
fn syncDirectory(dir: &Path) {
	if let Ok(directory) = File::open(dir) {
		let _ = directory.sync_all();
	}
}

#[cfg(not(unix))]
fn syncDirectory(_dir: &Path) {}

/// Writes `bytes` to standard output.
pub fn writeStdout(bytes: &[u8]) -> io::Result<()> {
	let mut stdout = io::stdout().lock();
	stdout.write_all(bytes)?;
	stdout.flush()
}

/// The file that `path` names: canonical if it exists, and otherwise the end of its chain of symbolic links, in its canonical directory where that exists.
fn follow(path: &Path) -> PathBuf {
	if let Ok(found) = fs::canonicalize(path) {
		return found;
	}
	let mut path = path.to_path_buf();
	// As many links as Linux follows.
	for _ in 0..40 {
		match fs::read_link(&path) {
			Ok(target) => path = parentDir(&path).join(target),
			Err(_) => break,
		}
	}
	match (fs::canonicalize(parentDir(&path)), path.file_name()) {
		(Ok(dir), Some(name)) => dir.join(name),
		_ => path,
	}
}

/// What identifies an existing file or directory, whatever name reaches it: another case on a volume that ignores it, or a hard link.
#[cfg(unix)]
fn identity(path: &Path) -> Option<(u64, u64)> {
	use std::os::unix::fs::MetadataExt;
	fs::metadata(path).ok().map(|m| (m.dev(), m.ino()))
}

#[cfg(not(unix))]
fn identity(path: &Path) -> Option<PathBuf> {
	fs::canonicalize(path).ok()
}

/// Whether `a` and `b` name one file. Two files that do not exist yet are taken for one when their names in one directory differ only in case, since the volume may ignore it.
pub fn sameFile(a: &Path, b: &Path) -> bool {
	let (a, b) = (follow(a), follow(b));
	match (identity(&a), identity(&b)) {
		(Some(a), Some(b)) => a == b,
		(None, None) => {
			let name = |p: &Path| p.file_name().map(|n| n.to_string_lossy().to_lowercase());
			let dir = |p: &Path| identity(&parentDir(p));
			a == b || (name(&a) == name(&b) && dir(&a).is_some() && dir(&a) == dir(&b))
		}
		_ => false,
	}
}
