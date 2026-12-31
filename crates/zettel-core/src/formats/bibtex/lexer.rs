//! Scanning of the tokens inside a BibTeX command.
//! All delimiters are ASCII, so scanning bytes never splits a UTF-8 character.
//! Nothing here recurses: nesting is counted.

use std::ops::Range;


// --------------------------------------------------------------------------------------------- //
//                                             errors                                            //
// --------------------------------------------------------------------------------------------- //


/// A syntax error at a byte offset.
///
/// `at` is the byte offset where the error was found, and `message` says what was expected or what is wrong.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct SyntaxError {
	pub at: usize,
	pub message: &'static str,
}


// --------------------------------------------------------------------------------------------- //
//                                            scanning                                           //
// --------------------------------------------------------------------------------------------- //


/// Checks whether `byte` ends an identifier: white space, and what BibTeX excludes from one.
///
/// # Inputs
/// - `byte`: the byte to test.
///
/// # Output
/// Returns `true` if `byte` is ASCII white space or one of `"#%'(),={}`.
pub(super) fn isIdentifierEnd(byte: u8) -> bool {
	return byte.is_ascii_whitespace() || b"\"#%'(),={}".contains(&byte);
}


// --------------------------------------------------------------------------------------------- //
//
/// Gets the offsets, in order, of every `{` that no `}` closes.
/// BibTeX counts every brace, so this does not depend on where a command starts.
///
/// A `}` closes the most recent open `{`, and a `}` with nothing open is ignored.
///
/// # Inputs
/// - `text`: the text to scan.
///
/// # Output
/// Returns the byte offsets of the `{` that remain open at the end of `text`, in increasing order.
pub(super) fn findUnclosedBraces(text: &str) -> Vec<usize> {
	let mut open = Vec::new();
	for (i, byte) in text.bytes().enumerate() {
		match byte {
			b'{' => open.push(i),
			b'}' => {
				open.pop();
			}
			_ => {}
		}
	}
	return open;
}


// --------------------------------------------------------------------------------------------- //
//
/// A position in the input.
///
/// # Fields
/// - `bytes`: the input text, as bytes.
/// - `unclosed`: see [`findUnclosedBraces`]: a scan that meets one of them fails at once, so that recovery does not scan to the end of the input time and again.
/// - `pos`: byte offset of the next byte to read.
pub(super) struct Cursor<'a> {
	bytes: &'a [u8],
	unclosed: &'a [usize],
	pub pos: usize,
}


impl<'a> Cursor<'a> {
	/// Creates a cursor on `text` at byte offset `pos`.
	///
	/// # Inputs
	/// - `text`: the input to read.
	/// - `unclosed`: the offsets of the unclosed `{` in `text`, as given by [`findUnclosedBraces`].
	/// - `pos`: the byte offset to start from.
	///
	/// # Output
	/// Returns the cursor, positioned at `pos`.
	pub fn new(text: &'a str, unclosed: &'a [usize], pos: usize) -> Self {
		return Self { bytes: text.as_bytes(), unclosed, pos };
	}

	/// Returns the next byte without consuming it.
	///
	/// # Output
	/// Returns `Some(byte)` at the current position, or `None` at the end of the input.
	pub fn peek(&self) -> Option<u8> {
		return self.bytes.get(self.pos).copied();
	}

	/// Consumes the ASCII white space that is next.
	pub fn skipSpace(&mut self) {
		self.takeWhile(|b| b.is_ascii_whitespace());
	}

	/// Consumes `byte` if it is next.
	///
	/// # Inputs
	/// - `byte`: the byte to look for.
	///
	/// # Output
	/// Returns `true` if `byte` was next and has been consumed, and `false` otherwise, leaving the position unchanged.
	pub fn eat(&mut self, byte: u8) -> bool {
		let found = self.peek() == Some(byte);
		self.pos += usize::from(found);
		return found;
	}

	/// Consumes `byte` if it is next, or fails at the current position.
	///
	/// # Inputs
	/// - `byte`: the byte that must come next.
	/// - `message`: the description of the error if `byte` is not next.
	///
	/// # Output
	/// Returns `Ok(())` once `byte` has been consumed.
	///
	/// # Errors
	/// Returns [`SyntaxError`] at the current position if `byte` is not next.
	pub fn expect(&mut self, byte: u8, message: &'static str) -> Result<(), SyntaxError> {
		if self.eat(byte) { return Ok(()); } else { return Err(self.buildError(message)); }
	}

	/// Builds a syntax error at the current position.
	///
	/// # Inputs
	/// - `message`: the description of the error.
	///
	/// # Output
	/// Returns a [`SyntaxError`] whose offset is the current position.
	pub fn buildError(&self, message: &'static str) -> SyntaxError {
		return SyntaxError { at: self.pos, message };
	}

	/// Consumes the bytes from the current position up to the first one for which `accept` fails.
	///
	/// # Inputs
	/// - `accept`: the test that a byte must pass to be consumed.
	///
	/// # Output
	/// Returns the byte range that was consumed, which is empty if the first byte is refused or the input has ended.
	pub fn takeWhile(&mut self, accept: impl Fn(u8) -> bool) -> Range<usize> {
		let start = self.pos;
		while self.peek().is_some_and(&accept) {
			self.pos += 1;
		}
		return start .. self.pos;
	}

	/// Consumes a group from its opening `{` to the matching `}`.
	/// As in BibTeX, a backslash does not escape a brace.
	///
	/// If the `{` is one of the unclosed braces, this fails at once and leaves the position unchanged.
	///
	/// # Output
	/// Returns `Ok(())` with the position just after the matching `}`.
	///
	/// # Errors
	/// Returns [`SyntaxError`] at the opening `{` if the group is never closed.
	pub fn scanBraced(&mut self) -> Result<(), SyntaxError> {
		let open = self.pos;
		let never = SyntaxError { at: open, message: "this `{` is never closed" };
		if self.unclosed.binary_search(&open).is_ok() {
			return Err(never);
		}
		let mut depth = 0_usize;
		while let Some(byte) = self.peek() {
			self.pos += 1;
			match byte {
				b'{' => depth += 1,
				b'}' => {
					depth -= 1;
					if depth == 0 {
						return Ok(());
					}
				}
				_ => {}
			}
		}
		return Err(never);
	}

	/// Consumes a group from its opening `(` to the matching `)`, counting parentheses outside braces.
	///
	/// # Output
	/// Returns `Ok(())` with the position just after the matching `)`.
	///
	/// # Errors
	/// Returns [`SyntaxError`] if the input ends before the group is closed.
	/// The error is at the end of the input, not at the opening `(`.
	pub fn scanParenthesised(&mut self) -> Result<(), SyntaxError> {
		let (mut braces, mut parentheses) = (0_usize, 0_usize);
		while let Some(byte) = self.peek() {
			self.pos += 1;
			match byte {
				b'{' => braces += 1,
				b'}' => braces = braces.saturating_sub(1),
				b'(' if braces == 0 => parentheses += 1,
				b')' if braces == 0 => {
					parentheses -= 1;
					if parentheses == 0 {
						return Ok(());
					}
				}
				_ => {}
			}
		}
		return Err(self.buildError("this `(` is never closed"));
	}

	/// Consumes a string from its opening `"` to the next `"` outside braces.
	///
	/// A `"` inside braces does not end the string.
	/// An unclosed `{` ends the scan at once, as in [`Cursor::scanBraced`].
	///
	/// # Output
	/// Returns `Ok(())` with the position just after the closing `"`.
	///
	/// # Errors
	/// Returns [`SyntaxError`] at a `}` that has no `{` to match inside the string.
	/// Returns [`SyntaxError`] at the opening `"` if the string is never closed.
	pub fn scanQuoted(&mut self) -> Result<(), SyntaxError> {
		let open = self.pos;
		self.pos += 1;
		let mut depth = 0_usize;
		while let Some(byte) = self.peek() {
			match byte {
				b'"' if depth == 0 => {
					self.pos += 1;
					return Ok(());
				}
				b'{' if self.unclosed.binary_search(&self.pos).is_ok() => break,
				b'{' => depth += 1,
				b'}' if depth == 0 => return Err(self.buildError("unbalanced `}`")),
				b'}' => depth -= 1,
				_ => {}
			}
			self.pos += 1;
		}
		return Err(SyntaxError { at: open, message: "this string is never closed" });
	}
}


// --------------------------------------------------------------------------------------------- //
