//! C ABI of Zettel: the five functions declared in `include/zettel.h`, which documents the contract for C callers.
//!
//! The crate only translates between C and `zettel-core`. All `unsafe` code is here, in the functions that read the caller's pointers and in [`zettelResultFree`].
//!
//! - No panic crosses the boundary: every function catches it, and the work runs on a thread of its own, whose panics come back as values. Allocation failure aborts the process and cannot be caught.
//! - Input is limited to [`maxInputLength`] bytes, and the work runs on a stack of `workerStack` bytes, so that the depth that `zettel-core` allows for nested input does not depend on the stack of the caller.
//! - The library has no shared mutable state, so concurrent calls are safe.

// Without unwinding, `catch_unwind` cannot hold a panic back from the caller.
#[cfg(panic = "abort")]
compile_error!("zettel-ffi must be built with `panic = \"unwind\"`");

use std::any::Any;
use std::ffi::c_char;
use std::panic::{self, AssertUnwindSafe};
use std::{ptr, slice, thread};

use serde_json::Value;
use zettel_core::operations::execute::{FormatName, Input, NoOptions, Operation, Request, Response, execute, failureToJson};
use zettel_core::{Diagnostic, Failure, Location, Severity};

/// The version of the C ABI, returned by [`zettelAbiVersion`].
///
/// It changes when a symbol, a layout, a status, or the meaning of an argument changes. The request protocol and the interchange schema have versions of their own.
pub const currentAbiVersion: u32 = 1;

/// The most bytes that an input or a request may have: 256 MiB.
pub const maxInputLength: usize = 1 << 28;

/// Stack of the thread on which a call does its work.
const workerStack: usize = 8 << 20;

/// The most bytes of a format name that are read, the terminating NUL included.
const maxFormatLength: usize = 16;

/// The `status` of a [`ZettelResult`]. The numbers up to 4 are the exit statuses of the command-line program.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
pub enum Status {
	/// The call produced a result. Its diagnostics may still report errors, as those of `validate` do.
	Success = 0,
	/// The input is invalid, or the operation fails on it.
	InvalidData = 1,
	/// An argument or the request is malformed.
	Usage = 2,
	/// The loss policy refuses the conversion.
	Blocked = 3,
	/// Reserved for input and output failures. The library reads and writes no file.
	Io = 4,
	/// The library failed: a panic, or no thread to work on.
	Internal = 5,
}

/// Bytes owned by the library. An empty buffer is `{NULL, 0}`.
#[derive(Debug, Clone, Copy)]
#[repr(C)]
pub struct ZettelBuffer {
	pub data: *mut u8,
	pub length: usize,
}

/// What a call returns, to be released with [`zettelResultFree`].
///
/// # Fields
/// - `status`: a [`Status`].
/// - `output`: the result, empty unless `status` is [`Status::Success`].
/// - `diagnostics`: always a JSON array of diagnostics, `[]` when there are none.
#[derive(Debug, Clone, Copy)]
#[repr(C)]
pub struct ZettelResult {
	pub status: i32,
	pub output: ZettelBuffer,
	pub diagnostics: ZettelBuffer,
}

/// The output and diagnostics of a call that succeeded, or why it did not.
type Outcome = Result<(Vec<u8>, Vec<Diagnostic>), Failure>;

impl ZettelBuffer {
	const empty: Self = Self { data: ptr::null_mut(), length: 0 };

	/// Hands `bytes` over to the caller, as a boxed slice, so that pointer and length suffice to free it.
	fn new(bytes: Vec<u8>) -> Self {
		if bytes.is_empty() {
			return Self::empty;
		}
		let length = bytes.len();
		Self { data: Box::into_raw(bytes.into_boxed_slice()).cast::<u8>(), length }
	}

	/// Releases the bytes of a buffer.
	///
	/// # Safety
	/// The buffer must come from [`ZettelBuffer::new`], unchanged, and must not have been released.
	unsafe fn free(self) {
		if !self.data.is_null() {
			// SAFETY: by the contract of this function, these are the parts of a boxed slice that is still alive.
			drop(unsafe { Box::from_raw(ptr::slice_from_raw_parts_mut(self.data, self.length)) });
		}
	}
}

/// A failure with one error.
fn refusal(code: &'static str, message: impl Into<String>) -> Failure {
	Diagnostic::new(code, Severity::Error, message).into()
}

/// The caller's input as a slice. With `length` 0 the pointer is not used.
///
/// # Errors
/// Returns `request.tooLarge` when `length` exceeds [`maxInputLength`], and `request.invalid` when `data` is null and `length` is not 0. Neither reads `data`.
///
/// # Safety
/// When `data` is not null and `length` is from 1 to [`maxInputLength`], `data` must point to `length` readable bytes that do not change while the slice is in use.
unsafe fn inputBytes<'a>(data: *const u8, length: usize) -> Result<&'a [u8], Failure> {
	if length > maxInputLength {
		return Err(refusal("request.tooLarge", format!("the input has {length} bytes, more than {maxInputLength}")));
	}
	if length == 0 {
		return Ok(&[]);
	}
	if data.is_null() {
		return Err(refusal("request.invalid", "the input is a null pointer with a length that is not 0"));
	}
	// SAFETY: `data` is not null, `length` is far below `isize::MAX`, and the caller vouches for the bytes.
	Ok(unsafe { slice::from_raw_parts(data, length) })
}

/// The format that the NUL-terminated string `format` names: `bibtex`, `json`, or `yaml`.
///
/// # Errors
/// Returns `request.invalid` when `format` is null or is none of those names, which includes any string that is not UTF-8.
///
/// # Safety
/// When `format` is not null, it must be readable up to its terminating NUL, or for `maxFormatLength` bytes.
unsafe fn formatName(format: *const c_char) -> Result<FormatName, Failure> {
	if format.is_null() {
		return Err(refusal("request.invalid", "the format is a null pointer"));
	}
	let start = format.cast::<u8>();
	let mut name = [0_u8; maxFormatLength];
	let mut length = 0;
	while length < maxFormatLength {
		// SAFETY: no byte before this one is NUL, and fewer than `maxFormatLength` have been read.
		let byte = unsafe { start.add(length).read() };
		if byte == 0 {
			break;
		}
		name[length] = byte;
		length += 1;
	}
	match &name[..length] {
		b"bibtex" => Ok(FormatName::Bibtex),
		b"json" => Ok(FormatName::Json),
		b"yaml" => Ok(FormatName::Yaml),
		other => Err(refusal("request.invalid", format!("unknown format {:?}; the formats are bibtex, json, and yaml", String::from_utf8_lossy(other)))),
	}
}

/// The text of an input, which must be UTF-8.
///
/// # Errors
/// Returns `encoding.notUtf8`, as the readers of `zettel-core` do, with the place of the first bad byte.
fn text(input: &[u8]) -> Result<String, Failure> {
	match std::str::from_utf8(input) {
		Ok(text) => Ok(text.to_owned()),
		Err(error) => Err(Diagnostic::new("encoding.notUtf8", Severity::Error, "the input is not valid UTF-8").at(Location::fromOffset(input, error.valid_up_to())).into()),
	}
}

/// Carries out a request and gives the text of its output.
fn outputOf(request: &Request) -> Outcome {
	let Response { output, diagnostics, .. } = execute(request)?;
	Ok((output.unwrap_or_default().into_bytes(), diagnostics))
}

/// The status of a failure, from its first error, as the command-line program classifies it.
fn statusOf(failure: &Failure) -> Status {
	match failure.diagnostics.iter().find(|d| d.severity() == Severity::Error).map(Diagnostic::code) {
		Some(code) if code.starts_with("request.") => Status::Usage,
		Some(code) if code.starts_with("convert.") => Status::Blocked,
		Some(code) if code.starts_with("internal.") => Status::Internal,
		_ => Status::InvalidData,
	}
}

/// The JSON array of `diagnostics`, in the form that `zettel-core` gives them in a failure.
fn diagnosticsJson(diagnostics: Vec<Diagnostic>) -> Option<Vec<u8>> {
	let mut document: Value = serde_json::from_slice(&failureToJson(&Failure { diagnostics })).ok()?;
	serde_json::to_vec(&document.get_mut("diagnostics")?.take()).ok()
}

/// The result that reports an internal failure without depending on anything that could fail again.
fn lastResort() -> ZettelResult {
	let diagnostics = br#"[{"code":"internal.panic","severity":"error","message":"the library failed"}]"#;
	ZettelResult { status: Status::Internal as i32, output: ZettelBuffer::empty, diagnostics: ZettelBuffer::new(diagnostics.to_vec()) }
}

/// Turns an outcome into the buffers that cross the boundary.
fn resultOf(outcome: Outcome) -> ZettelResult {
	let (status, output, diagnostics) = match outcome {
		Ok((output, diagnostics)) => (Status::Success, output, diagnostics),
		Err(failed) => (statusOf(&failed), Vec::new(), failed.diagnostics),
	};
	match diagnosticsJson(diagnostics) {
		Some(diagnostics) => ZettelResult { status: status as i32, output: ZettelBuffer::new(output), diagnostics: ZettelBuffer::new(diagnostics) },
		None => lastResort(),
	}
}

/// Runs `work` on a thread with a stack of `workerStack` bytes.
///
/// # Errors
/// Returns `internal.panic` when `work` panics, with the message of the panic, and `internal.thread` when no thread can be started.
fn onWorker(work: impl FnOnce() -> Outcome + Send) -> Outcome {
	thread::scope(|scope| {
		let worker = thread::Builder::new().name("zettel".to_owned()).stack_size(workerStack).spawn_scoped(scope, work).map_err(|error| refusal("internal.thread", format!("no thread could be started: {error}")))?;
		worker.join().unwrap_or_else(|payload| Err(refusal("internal.panic", panicMessage(payload.as_ref()))))
	})
}

/// What a panic said.
fn panicMessage(payload: &(dyn Any + Send)) -> String {
	let said = payload.downcast_ref::<&str>().copied().or_else(|| payload.downcast_ref::<String>().map(String::as_str));
	format!("the library panicked: {}", said.unwrap_or("no message"))
}

/// The body of every function that returns a result: reads the arguments with `arguments`, does their work on a thread of its own, and lets no panic out.
///
/// `arguments` runs on the thread of the caller, where the raw pointers are, and returns the work to be done on the worker.
fn boundary<W: FnOnce() -> Outcome + Send>(arguments: impl FnOnce() -> Result<W, Failure>) -> ZettelResult {
	panic::catch_unwind(AssertUnwindSafe(|| resultOf(arguments().and_then(onWorker)))).unwrap_or_else(|_| lastResort())
}

/// The version of this ABI, [`currentAbiVersion`]. Call it before any other function.
#[unsafe(no_mangle)]
pub extern "C" fn zettelAbiVersion() -> u32 {
	currentAbiVersion
}

/// Reads a bibliography and writes it as a version 1 JSON document, with the default, strict, options.
///
/// # Inputs
/// - `input`, `length`: the bytes of the bibliography, in UTF-8.
/// - `format`: the NUL-terminated name of its format: `bibtex`, `json`, or `yaml`.
///
/// # Output
/// Returns the JSON document and the diagnostics, as a [`ZettelResult`].
///
/// # Safety
/// `input` must point to `length` readable bytes, or `length` must be 0. `format` must be null or a NUL-terminated string. Both must stay unchanged during the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn zettelParse(input: *const u8, length: usize, format: *const c_char) -> ZettelResult {
	boundary(|| {
		// SAFETY: the contract of this function is that of both readers.
		let (input, format) = unsafe { (inputBytes(input, length)?, formatName(format)?) };
		Ok(move || outputOf(&Request::new(Operation::Parse(NoOptions {}), vec![Input { format, data: text(input)? }])))
	})
}

/// Writes a JSON bibliography in the given format, with the default options, which allow no data loss.
///
/// # Inputs
/// - `input`, `length`: a JSON document, in either layout.
/// - `format`: the NUL-terminated name of the output format: `bibtex`, `json`, or `yaml`.
///
/// # Output
/// Returns the written bibliography and the diagnostics, as a [`ZettelResult`].
///
/// # Safety
/// As for [`zettelParse`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn zettelRender(input: *const u8, length: usize, format: *const c_char) -> ZettelResult {
	boundary(|| {
		// SAFETY: the contract of this function is that of both readers.
		let (input, format) = unsafe { (inputBytes(input, length)?, formatName(format)?) };
		Ok(move || {
			let mut request = Request::new(Operation::Render(NoOptions {}), vec![Input { format: FormatName::Json, data: text(input)? }]);
			request.output.format = Some(format);
			outputOf(&request)
		})
	})
}

/// Carries out a request of the protocol of [`zettel_core::operations::execute`], through which all options are given.
///
/// # Inputs
/// - `request`, `length`: the request, a JSON object in UTF-8.
///
/// # Output
/// Returns a [`ZettelResult`] whose `output` is the response, `{"protocolVersion", "output", "report", "diagnostics"}`, and whose `diagnostics` repeats those of the response.
///
/// # Safety
/// `request` must point to `length` readable bytes, or `length` must be 0. They must stay unchanged during the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn zettelExecute(request: *const u8, length: usize) -> ZettelResult {
	boundary(|| {
		// SAFETY: the contract of this function is that of the reader.
		let request = unsafe { inputBytes(request, length)? };
		Ok(move || {
			let response = execute(&Request::fromJson(request)?)?;
			let output = response.toJson();
			if output.is_empty() {
				return Err(refusal("internal.serialise", "the response could not be written"));
			}
			Ok((output, response.diagnostics))
		})
	})
}

/// Releases the buffers of a result. A result of zeros, or one with empty buffers, is accepted.
///
/// # Inputs
/// - `result`: a result of [`zettelParse`], [`zettelRender`], or [`zettelExecute`], with its pointers and lengths unchanged.
///
/// # Safety
/// Every result must be released at most once, counting all copies of the structure, and its buffers must not be used afterwards.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn zettelResultFree(result: ZettelResult) {
	// Dropping bytes does not panic; the guard keeps the rule without exception.
	let _ = panic::catch_unwind(AssertUnwindSafe(|| {
		// SAFETY: the buffers come from `ZettelBuffer::new`, and the caller releases them once.
		unsafe {
			result.output.free();
			result.diagnostics.free();
		}
	}));
}

#[cfg(test)]
mod tests;
