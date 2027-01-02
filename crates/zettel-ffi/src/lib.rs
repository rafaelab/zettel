//! The C interface of zettel: it lets programs written in C, or in any language that can call C, use the same code as the `zettel` program.
//!
//! If you call the library, start with `include/zettel.h`, which declares the seven functions and states the rules that a caller must follow.
//! The guide has a complete program in its chapter on calling zettel from C.
//! This page is for those who change the interface.
//!
//! The crate holds no bibliography logic of its own.
//! It turns the caller's pointers into Rust values, hands them to `zettel-core` (and, for a DOI, to `zettel-providers`), and turns the answer into buffers that C can read.
//! Since the compiler cannot check what a C caller passes in, this needs `unsafe` code, that is, code whose correctness rests on rules that people must keep.
//! It is all in the functions that read the caller's pointers and in those that release memory, such as [`zettelResultFree`].
//!
//! What a caller can rely on:
//!
//! - A failure inside the library comes back as a result, never as a Rust panic (an abrupt stop) crossing into C. The work runs on a thread of its own, whose panics come back as values. Running out of memory is the exception: it ends the process and cannot be caught.
//! - An input may have at most [`maxInputLength`] bytes.
//! - The work runs on a stack of `workerStack` bytes, so that how deeply nested an input may be does not depend on the stack of the caller.
//! - The library has no shared mutable state, so several threads may call it at once.
//! - The library uses no network: for a DOI, the caller sends the request and gives the answer back.

// Without unwinding, `catch_unwind` cannot hold a panic back from the caller.
#[cfg(panic = "abort")]
compile_error!("zettel-ffi must be built with `panic = \"unwind\"`");

use std::any::Any;
use std::ffi::c_char;
use std::panic::{self, AssertUnwindSafe};
use std::{ptr, slice, thread};

use serde_json::Value;
use zettel_core::operations::execute::{FormatName, Input, NoOptions, Operation, Request, Response, execute, encodeFailure};
use zettel_core::{Diagnostic, Failure, Location, Severity};

mod doi;


// --------------------------------------------------------------------------------------------- //
//                                           constants                                           //
// --------------------------------------------------------------------------------------------- //


/// The version of the C ABI, returned by [`zettelAbiVersion`].
///
/// It changes when an existing symbol is removed or changes, or when a layout, the meaning of a status, or the meaning of an argument changes.
/// Adding a symbol does not change it, because existing callers are unaffected: a caller that needs a newer symbol checks that the library has it.
/// The request protocol and the interchange schema have versions of their own.
pub const currentAbiVersion: u32 = 1;


// --------------------------------------------------------------------------------------------- //
//
/// The most bytes that an input or a request may have: 256 MiB.
pub const maxInputLength: usize = 1 << 28;


// --------------------------------------------------------------------------------------------- //
//
/// Stack of the thread on which a call does its work, in bytes.
const workerStack: usize = 8 << 20;


// --------------------------------------------------------------------------------------------- //
//
/// The most bytes of a format name that are read, the terminating NUL included.
const maxFormatLength: usize = 16;


// --------------------------------------------------------------------------------------------- //
//
/// The values of the argument `texAccents`: accents as the input has them, always as TeX commands, or always in UTF-8.
pub const texAccentsAuto: i32 = 0;
pub const texAccentsAlways: i32 = 1;
pub const texAccentsNever: i32 = 2;


// --------------------------------------------------------------------------------------------- //
//                                             types                                             //
// --------------------------------------------------------------------------------------------- //


/// The `status` of a [`ZettelResult`].
///
/// The numbers up to 4 are the exit statuses of the command-line program.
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
	/// A DOI provider did not give the record: its answer has an HTTP status other than 200.
	/// Only [`zettelParseDoiResponse`] returns it.
	Io = 4,
	/// The library failed: a panic, or no thread to work on.
	Internal = 5,
}


// --------------------------------------------------------------------------------------------- //
//
/// Bytes owned by the library.
///
/// `data` points to `length` bytes; an empty buffer is `{NULL, 0}`.
#[derive(Debug, Clone, Copy)]
#[repr(C)]
pub struct ZettelBuffer {
	pub data: *mut u8,
	pub length: usize,
}

impl ZettelBuffer {
	const empty: Self = Self { data: ptr::null_mut(), length: 0 };

	/// Hands `bytes` over to the caller, as a boxed slice, so that pointer and length suffice to free it.
	///
	/// # Inputs
	/// - `bytes`: the bytes to hand over.
	///
	/// # Output
	/// Returns the buffer, `{NULL, 0}` when there are no bytes.
	fn new(bytes: Vec<u8>) -> Self {
		if bytes.is_empty() {
			return Self::empty;
		}
		let length = bytes.len();
		return Self { data: Box::into_raw(bytes.into_boxed_slice()).cast::<u8>(), length };
	}

	/// Releases the bytes of a buffer.
	///
	/// # Safety
	/// The buffer must come from [`ZettelBuffer::new`], unchanged, and must not have been released.
	unsafe fn free(self) {
		if ! self.data.is_null() {
			// SAFETY: by the contract of this function, these are the parts of a boxed slice that is still alive.
			drop(unsafe { Box::from_raw(ptr::slice_from_raw_parts_mut(self.data, self.length)) });
		}
	}
}


// --------------------------------------------------------------------------------------------- //
//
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


// --------------------------------------------------------------------------------------------- //
//
/// The output and diagnostics of a call that succeeded, or why it did not.
type Outcome = Result<(Vec<u8>, Vec<Diagnostic>), Failure>;


// --------------------------------------------------------------------------------------------- //
//                                           arguments                                           //
// --------------------------------------------------------------------------------------------- //


/// Builds a failure with one error.
///
/// # Inputs
/// - `code`: its stable code.
/// - `message`: human-readable description.
///
/// # Output
/// Returns the failure.
fn buildRefusal(code: &'static str, message: impl Into<String>) -> Failure {
	return Diagnostic::new(code, Severity::Error, message).into();
}


// --------------------------------------------------------------------------------------------- //
//
/// Gets the caller's input as a slice.
///
/// With `length` 0 the pointer is not used.
///
/// # Inputs
/// - `data`: pointer to the bytes.
/// - `length`: number of bytes.
///
/// # Output
/// Returns the slice.
///
/// # Errors
/// Returns `request.tooLarge` when `length` exceeds [`maxInputLength`], and `request.invalid` when `data` is null and `length` is not 0, as a [`Failure`].
/// Neither reads `data`.
///
/// # Safety
/// When `data` is not null and `length` is from 1 to [`maxInputLength`], `data` must point to `length` readable bytes that do not change while the slice is in use.
unsafe fn getInputBytes<'a>(data: *const u8, length: usize) -> Result<&'a [u8], Failure> {
	if length > maxInputLength {
		return Err(buildRefusal("request.tooLarge", format!("the input has {length} bytes, more than {maxInputLength}")));
	}
	if length == 0 {
		return Ok(&[]);
	}
	if data.is_null() {
		return Err(buildRefusal("request.invalid", "the input is a null pointer with a length that is not 0"));
	}
	// SAFETY: `data` is not null, `length` is far below `isize::MAX`, and the caller vouches for the bytes.
	return Ok(unsafe { slice::from_raw_parts(data, length) });
}


// --------------------------------------------------------------------------------------------- //
//
/// Gets the format that the NUL-terminated string `format` names: `bibtex`, `json`, or `yaml`.
///
/// # Inputs
/// - `format`: the string.
///
/// # Output
/// Returns the format.
///
/// # Errors
/// Returns `request.invalid`, as a [`Failure`], when `format` is null or is none of those names, which includes any string that is not UTF-8.
///
/// # Safety
/// When `format` is not null, it must be readable up to its terminating NUL, or for `maxFormatLength` bytes.
unsafe fn getFormatName(format: *const c_char) -> Result<FormatName, Failure> {
	if format.is_null() {
		return Err(buildRefusal("request.invalid", "the format is a null pointer"));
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
	return match &name[.. length] {
		b"bibtex" => Ok(FormatName::Bibtex),
		b"json" => Ok(FormatName::Json),
		b"jsonl" => Ok(FormatName::Jsonl),
		b"yaml" => Ok(FormatName::Yaml),
		other => Err(buildRefusal("request.invalid", format!("unknown format {:?}; the formats are bibtex, json, jsonl, and yaml", String::from_utf8_lossy(other)))),
	};
}


// --------------------------------------------------------------------------------------------- //
//
/// Gets the text of an input, which must be UTF-8.
///
/// # Inputs
/// - `input`: the bytes.
///
/// # Output
/// Returns an owned copy of the text.
///
/// # Errors
/// Returns `encoding.notUtf8`, as the readers of `zettel-core` do, with the place of the first bad byte, as a [`Failure`].
fn getText(input: &[u8]) -> Result<String, Failure> {
	let error = match std::str::from_utf8(input) {
		Ok(text) => return Ok(text.to_owned()),
		Err(error) => error,
	};
	let location = Location::buildFromOffset(input, error.valid_up_to());
	return Err(Diagnostic::new("encoding.notUtf8", Severity::Error, "the input is not valid UTF-8").attachLocation(location).into());
}


// --------------------------------------------------------------------------------------------- //
//                                            results                                            //
// --------------------------------------------------------------------------------------------- //


/// Carries out a request and gives the text of its output.
///
/// # Inputs
/// - `request`: the request.
///
/// # Output
/// Returns the bytes of the output, empty when there is none, and the diagnostics.
///
/// # Errors
/// Returns the [`Failure`] of [`execute`].
fn computeOutput(request: &Request) -> Outcome {
	let Response { output, diagnostics, .. } = execute(request)?;
	return Ok((output.unwrap_or_default().into_bytes(), diagnostics));
}


// --------------------------------------------------------------------------------------------- //
//
/// Builds the result that reports an internal failure without depending on anything that could fail again.
///
/// # Output
/// Returns a result of status [`Status::Internal`] with the diagnostic `internal.panic`.
fn buildLastResort() -> ZettelResult {
	let diagnostics = br#"[{"code":"internal.panic","severity":"error","message":"the library failed"}]"#;
	return ZettelResult { status: Status::Internal as i32, output: ZettelBuffer::empty, diagnostics: ZettelBuffer::new(diagnostics.to_vec()) };
}


// --------------------------------------------------------------------------------------------- //
//
/// Runs the body of every function that returns a result: reads the arguments with `arguments`, does their work on a thread of its own, and lets no panic out.
///
/// `arguments` runs on the thread of the caller, where the raw pointers are, and returns the work to be done on the worker.
///
/// # Inputs
/// - `arguments`: reads the arguments and returns the work.
///
/// # Output
/// Returns the result that crosses the boundary.
fn runAtBoundary<W: FnOnce() -> Outcome + Send>(arguments: impl FnOnce() -> Result<W, Failure>) -> ZettelResult {
	let call = AssertUnwindSafe(|| _buildResult(arguments().and_then(_runOnWorker)));
	return panic::catch_unwind(call).unwrap_or_else(|_| buildLastResort());
}


/// Runs `work` on a thread with a stack of `workerStack` bytes.
///
/// # Inputs
/// - `work`: what to run.
///
/// # Output
/// Returns the outcome of `work`.
///
/// # Errors
/// Returns `internal.panic` when `work` panics, with the message of the panic, and `internal.thread` when no thread can be started, as a [`Failure`].
fn _runOnWorker(work: impl FnOnce() -> Outcome + Send) -> Outcome {
	return thread::scope(|scope| {
		let builder = thread::Builder::new().name("zettel".to_owned()).stack_size(workerStack);
		let spawned = builder.spawn_scoped(scope, work);
		let worker = spawned.map_err(|error| buildRefusal("internal.thread", format!("no thread could be started: {error}")))?;
		return worker.join().unwrap_or_else(|payload| Err(buildRefusal("internal.panic", _getPanicMessage(payload.as_ref()))));
	});
}


/// Gets what a panic said.
///
/// # Inputs
/// - `payload`: the payload of the panic.
///
/// # Output
/// Returns a message with the text of the panic, or `no message` when the payload is not a string.
fn _getPanicMessage(payload: &(dyn Any + Send)) -> String {
	let said = payload.downcast_ref::<&str>().copied().or_else(|| payload.downcast_ref::<String>().map(String::as_str));
	return format!("the library panicked: {}", said.unwrap_or("no message"));
}


/// Turns an outcome into the buffers that cross the boundary.
///
/// # Inputs
/// - `outcome`: what the work gave.
///
/// # Output
/// Returns the result, or that of [`buildLastResort`] when the diagnostics cannot be written.
fn _buildResult(outcome: Outcome) -> ZettelResult {
	let (status, output, diagnostics) = match outcome {
		Ok((output, diagnostics)) => (Status::Success, output, diagnostics),
		Err(failed) => (_getStatus(&failed), Vec::new(), failed.diagnostics),
	};
	let Some(diagnostics) = _buildDiagnosticsJson(diagnostics) else {
		return buildLastResort();
	};
	return ZettelResult { status: status as i32, output: ZettelBuffer::new(output), diagnostics: ZettelBuffer::new(diagnostics) };
}


/// Gets the status of a failure, from its first error, as the command-line program classifies it.
/// An unknown provider and a header value that cannot be sent are [`Status::Usage`], as they are faults of the request.
///
/// # Inputs
/// - `failure`: the failure.
///
/// # Output
/// Returns the status, which is [`Status::InvalidData`] for a code of no other class.
fn _getStatus(failure: &Failure) -> Status {
	return match failure.diagnostics.iter().find(|d| d.getSeverity() == Severity::Error).map(Diagnostic::getCode) {
		Some(code) if code.starts_with("request.") => Status::Usage,
		Some("provider.invalidDoi" | "provider.invalidHeader" | "provider.unknownProvider") => Status::Usage,
		Some("provider.status" | "provider.transport") => Status::Io,
		Some(code) if code.starts_with("convert.") => Status::Blocked,
		Some(code) if code.starts_with("internal.") => Status::Internal,
		_ => Status::InvalidData,
	};
}


/// Builds the JSON array of `diagnostics`, in the form that `zettel-core` gives them in a failure.
///
/// # Inputs
/// - `diagnostics`: the diagnostics.
///
/// # Output
/// Returns the bytes of the array, or `None` when they cannot be written.
fn _buildDiagnosticsJson(diagnostics: Vec<Diagnostic>) -> Option<Vec<u8>> {
	let mut document: Value = serde_json::from_slice(&encodeFailure(&Failure { diagnostics })).ok()?;
	return serde_json::to_vec(&document.get_mut("diagnostics")?.take()).ok();
}


// --------------------------------------------------------------------------------------------- //
//                                      exported functions                                       //
// --------------------------------------------------------------------------------------------- //


/// Gives the version of this ABI, [`currentAbiVersion`].
///
/// Call it before any other function.
///
/// # Output
/// Returns the version.
#[unsafe(no_mangle)]
pub extern "C" fn zettelAbiVersion() -> u32 {
	return currentAbiVersion;
}


// --------------------------------------------------------------------------------------------- //
//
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
/// `input` must point to `length` readable bytes, or `length` must be 0.
/// `format` must be null or a NUL-terminated string.
/// Both must stay unchanged during the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn zettelParse(input: *const u8, length: usize, format: *const c_char) -> ZettelResult {
	return runAtBoundary(|| {
		// SAFETY: the contract of this function is that of both readers.
		let (input, format) = unsafe { (getInputBytes(input, length)?, getFormatName(format)?) };
		return Ok(move || computeOutput(&Request::new(Operation::Parse(NoOptions {}), vec![Input { format, data: getText(input)? }])));
	});
}


// --------------------------------------------------------------------------------------------- //
//
/// Writes a JSON bibliography in the given format, allowing no data loss.
///
/// # Inputs
/// - `input`, `length`: a JSON document, in either layout.
/// - `format`: the NUL-terminated name of the output format: `bibtex`, `json`, or `yaml`.
/// - `texAccents`: [`texAccentsAuto`], [`texAccentsAlways`], or [`texAccentsNever`], for the accents of BibTeX output.
///
/// # Output
/// Returns the written bibliography and the diagnostics, as a [`ZettelResult`].
///
/// # Safety
/// As for [`zettelParse`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn zettelRender(input: *const u8, length: usize, format: *const c_char, texAccents: i32) -> ZettelResult {
	return runAtBoundary(|| {
		// SAFETY: the contract of this function is that of both readers.
		let (input, format) = unsafe { (getInputBytes(input, length)?, getFormatName(format)?) };
		let texAccents = match texAccents {
			texAccentsAuto => None,
			texAccentsAlways => Some(true),
			texAccentsNever => Some(false),
			_ => return Err(buildRefusal("request.invalid", "`texAccents` is not one of the zettelTexAccents values")),
		};
		return Ok(move || {
			let mut request = Request::new(Operation::Render(NoOptions {}), vec![Input { format: FormatName::Json, data: getText(input)? }]);
			request.output.format = Some(format);
			request.output.texAccents = texAccents;
			return computeOutput(&request);
		});
	});
}


// --------------------------------------------------------------------------------------------- //
//
/// Carries out a request of the protocol of [`zettel_core::operations::execute`], through which all options are given.
///
/// # Inputs
/// - `request`, `length`: the request, a JSON object in UTF-8.
///
/// # Output
/// Returns a [`ZettelResult`] whose `output` is the response, `{"protocolVersion", "output", "report", "diagnostics"}`, and whose `diagnostics` repeats those of the response.
///
/// # Safety
/// `request` must point to `length` readable bytes, or `length` must be 0.
/// They must stay unchanged during the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn zettelExecute(request: *const u8, length: usize) -> ZettelResult {
	return runAtBoundary(|| {
		// SAFETY: the contract of this function is that of the reader.
		let request = unsafe { getInputBytes(request, length)? };
		return Ok(move || {
			let response = execute(&Request::parseJson(request)?)?;
			let output = response.encodeJson();
			if output.is_empty() {
				return Err(buildRefusal("internal.serialise", "the response could not be written"));
			}
			return Ok((output, response.diagnostics));
		});
	});
}


// --------------------------------------------------------------------------------------------- //
//
/// Builds the HTTP request for the record of a DOI, which the caller then sends: the library uses no network.
///
/// # Inputs
/// - `request`, `length`: a JSON object in UTF-8, `{"provider": "crossref"|"datacite", "doi", "userAgent"?, "plusToken"?}`.
///
/// # Output
/// Returns a [`ZettelResult`] whose `output` is `{"url", "headers": [[name, value], ...]}`.
/// The headers hold the token, if one was given.
///
/// # Safety
/// `request` must point to `length` readable bytes, or `length` must be 0.
/// They must stay unchanged during the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn zettelBuildDoiRequest(request: *const u8, length: usize) -> ZettelResult {
	return runAtBoundary(|| {
		// SAFETY: the contract of this function is that of the reader.
		let request = unsafe { getInputBytes(request, length)? };
		return Ok(move || doi::computeRequest(request));
	});
}


// --------------------------------------------------------------------------------------------- //
//
/// Reads the answer to a request of [`zettelBuildDoiRequest`].
///
/// # Inputs
/// - `request`, `requestLength`: the JSON object given to [`zettelBuildDoiRequest`].
/// - `httpStatus`: the HTTP status of the answer.
/// - `body`, `bodyLength`: the bytes of its body, with any content encoding removed.
///
/// # Output
/// Returns a [`ZettelResult`] whose `output` is a version 1 JSON document with one entry.
///
/// # Safety
/// `request` must point to `requestLength` readable bytes, or `requestLength` must be 0, and the same holds of `body` and `bodyLength`.
/// Both must stay unchanged during the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn zettelParseDoiResponse(request: *const u8, requestLength: usize, httpStatus: u16, body: *const u8, bodyLength: usize) -> ZettelResult {
	return runAtBoundary(|| {
		// SAFETY: the contract of this function is that of both readers.
		let (request, body) = unsafe { (getInputBytes(request, requestLength)?, getInputBytes(body, bodyLength)?) };
		return Ok(move || doi::computeEntry(request, httpStatus, body));
	});
}


// --------------------------------------------------------------------------------------------- //
//
/// Releases the buffers of a result.
///
/// A result of zeros, or one with empty buffers, is accepted.
///
/// # Inputs
/// - `result`: a result of [`zettelParse`], [`zettelRender`], [`zettelExecute`], [`zettelBuildDoiRequest`], or [`zettelParseDoiResponse`], with its pointers and lengths unchanged.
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


// --------------------------------------------------------------------------------------------- //
//                                             tests                                             //
// --------------------------------------------------------------------------------------------- //


#[cfg(test)]
#[path = "../tests/unit/lib.rs"]
mod tests;


// --------------------------------------------------------------------------------------------- //
