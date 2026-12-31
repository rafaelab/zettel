//! The syntax tree, and the parser that builds it.
//!
//! The dialect is that of classic BibTeX (`bibtex.web`), with one difference: the group after `@comment` is skipped as a whole, as `biber` does, so that an entry inside it is not read.
//! Text outside commands is ignored, and any `@` starts a command, also on a line that begins with `%`.

use std::ops::Range;

use super::lexer::{Cursor, SyntaxError, findUnclosedBraces, isIdentifierEnd};


// --------------------------------------------------------------------------------------------- //
//
/// After this many syntax errors, the rest of the file is one [`BlockKind::Malformed`] block, and reading fails if that loses anything.
/// It bounds the time that hostile input can take, since recovery may scan the same text again, as after an unclosed parenthesis.
pub(super) const maxErrors: usize = 1000;


// --------------------------------------------------------------------------------------------- //
//                                          syntax tree                                          //
// --------------------------------------------------------------------------------------------- //


/// A stretch of the file.
/// The blocks of a document are contiguous and cover it.
///
/// `span` is the byte range of the block in the text, and `kind` says what the block holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Block {
	pub span: Range<usize>,
	pub kind: BlockKind,
}


// --------------------------------------------------------------------------------------------- //
//
/// What a [`Block`] holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BlockKind {
	/// Text outside any command: white space, remarks, and a byte-order mark.
	Free,
	/// `@comment`, with the content of its group if it has one.
	/// Without a balanced group the block is the word `@comment` alone, and what follows is free text.
	Comment { body: Option<Range<usize>> },
	/// A `@preamble` command, with its value.
	Preamble { value: Value },
	/// An `@string` definition.
	String { name: Range<usize>, value: Value },
	/// An entry, such as `@article`.
	Entry(RawEntry),
	/// Text from an `@` that could not be parsed.
	Malformed,
}


// --------------------------------------------------------------------------------------------- //
//
/// An entry as written.
/// Offsets are into the whole text.
///
/// # Fields
/// - `entryType`: the type, without `@`.
/// - `open`: offset of the opening `{` or `(`.
/// - `key`: the citation key, which may be empty.
/// - `keyComma`: offset of the comma after the key.
/// - `fields`: the fields in their order, repeated names included.
/// - `close`: offset of the closing `}` or `)`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawEntry {
	pub entryType: Range<usize>,
	pub open: usize,
	pub key: Range<usize>,
	pub keyComma: Option<usize>,
	pub fields: Vec<RawField>,
	pub close: usize,
}


// --------------------------------------------------------------------------------------------- //
//
/// `name = value`, with the comma that follows it, if any.
///
/// # Fields
/// - `name`: the field name as written.
/// - `value`: the value after the `=`.
/// - `comma`: offset of the comma after the value, if there is one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawField {
	pub name: Range<usize>,
	pub value: Value,
	pub comma: Option<usize>,
}


impl RawField {
	/// Gets the range from the start of the name to the end of the value, or of the comma if there is one.
	///
	/// # Output
	/// Returns the byte range of the field as written.
	pub fn getSpan(&self) -> Range<usize> {
		return self.name.start .. self.comma.map_or(self.value.getSpan().end, |comma| comma + 1);
	}
}


// --------------------------------------------------------------------------------------------- //
//
/// The operands of a `#` concatenation; at least one.
///
/// `parts` holds the operands in the order they are written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Value {
	pub parts: Vec<Part>,
}


impl Value {
	/// Gets the range from the start of the first operand to the end of the last.
	///
	/// # Output
	/// Returns the byte range of the value, or `0 .. 0` if there are no operands.
	pub fn getSpan(&self) -> Range<usize> {
		let start = self.parts.first().map_or(0, |p| p.span.start);
		return start .. self.parts.last().map_or(start, |p| p.span.end);
	}
}


// --------------------------------------------------------------------------------------------- //
//
/// One operand, with its delimiters.
///
/// `span` is the operand with its braces or quotes, and `kind` says how it is delimited.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Part {
	pub span: Range<usize>,
	pub kind: PartKind,
}


/// How an operand is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PartKind {
	/// Enclosed in braces, as `{text}`.
	Braced,
	/// Enclosed in double quotes, as `"text"`.
	Quoted,
	/// A run of digits, as `1999`.
	Number,
	/// A bare name, which refers to a macro.
	Macro,
}


impl Part {
	/// Gets the operand without its braces or quotes.
	///
	/// # Output
	/// Returns the byte range of the content.
	/// For a number or a macro, this is the whole operand.
	pub fn getContent(&self) -> Range<usize> {
		match self.kind {
			PartKind::Braced | PartKind::Quoted => return self.span.start + 1 .. self.span.end - 1,
			PartKind::Number | PartKind::Macro => return self.span.clone(),
		}
	}
}


// --------------------------------------------------------------------------------------------- //
//
/// The blocks of `text`, the errors in it, and the offsets of the `@comment`s whose group is never closed.
///
/// # Fields
/// - `blocks`: the blocks of the text, contiguous and covering it.
/// - `errors`: the syntax errors, in the order they were found.
/// - `openComments`: the offsets of the `@comment` commands whose group is never closed.
/// - `stopped`: the offset of the last error, if [`maxErrors`] stopped the parser before the end of what might be commands.
pub(super) struct Tree {
	pub blocks: Vec<Block>,
	pub errors: Vec<SyntaxError>,
	pub openComments: Vec<usize>,
	pub stopped: Option<usize>,
}


// --------------------------------------------------------------------------------------------- //
//                                            parsing                                            //
// --------------------------------------------------------------------------------------------- //


/// Splits `text` into blocks, collecting the syntax errors on the way.
///
/// Each `@` starts a command.
/// The text between commands becomes [`BlockKind::Free`] blocks.
/// After a syntax error, the parser resumes at the next `@`, and the text it skipped becomes one [`BlockKind::Malformed`] block.
///
/// # Inputs
/// - `text`: the whole input, as UTF-8.
///
/// # Output
/// Returns the [`Tree`] of `text`.
/// Once [`maxErrors`] errors have been found, the rest of the text is one malformed block.
pub(super) fn parse(text: &str) -> Tree {
	let mut tree = Tree { blocks: Vec::new(), errors: Vec::new(), openComments: Vec::new(), stopped: None };
	let nextAt = |from: usize| {
		let rest = &text.as_bytes()[from.min(text.len())..];
		return rest.iter().position(|&b| b == b'@').map(|i| from + i);
	};
	let unclosed = findUnclosedBraces(text);
	let mut end = 0; // of the last block
	let mut from = 0; // where to look for the next `@`
	while let Some(at) = nextAt(from) {
		if at > end {
			tree.blocks.push(Block { span: end .. at, kind: BlockKind::Free });
		}
		let block = match _parseCommand(text, &unclosed, at, &mut tree.openComments) {
			Ok(block) => {
				from = block.span.end;
				block
			}
			Err(error) => {
				// Resume where the error was found, so that nothing is scanned twice, except after an unclosed group.
				let last = tree.errors.len() + 1 >= maxErrors;
				let next = nextAt(error.at.max(at + 1));
				if last && next.is_some() {
					tree.stopped = Some(error.at);
				}
				let resume = next.filter(|_| ! last);
				tree.errors.push(error);
				from = resume.unwrap_or(text.len());
				Block { span: at .. from, kind: BlockKind::Malformed }
			}
		};
		end = block.span.end;
		tree.blocks.push(block);
	}
	if end < text.len() {
		tree.blocks.push(Block { span: end .. text.len(), kind: BlockKind::Free });
	}
	return tree;
}


/// Parses the command that starts with the `@` at `at`.
///
/// A `@comment` never fails.
/// If its group is never closed, its block is the word alone, and the offset of the `@` is recorded in `openComments`.
///
/// # Inputs
/// - `text`: the whole input.
/// - `unclosed`: the offsets of the unclosed `{` in `text`, as given by [`findUnclosedBraces`].
/// - `at`: the byte offset of the `@`.
/// - `openComments`: the offsets of the `@comment` commands with an unclosed group found so far, to which this one is added if it has one.
///
/// # Output
/// Returns the [`Block`] of the command, which spans from `at` to the end of the command.
///
/// # Errors
/// Returns [`SyntaxError`] if there is no entry type after the `@`, if the command has no opening `{` or `(`, or if its contents do not parse.
fn _parseCommand(text: &str, unclosed: &[usize], at: usize, openComments: &mut Vec<usize>) -> Result<Block, SyntaxError> {
	let mut cursor = Cursor::new(text, unclosed, at + 1);
	cursor.skipSpace();
	let name = cursor.takeWhile(|b| ! isIdentifierEnd(b) && b != b'@');
	if name.is_empty() {
		return Err(cursor.buildError("expected an entry type after `@`"));
	}
	let word = &text[name.clone()];
	let afterName = cursor.pos;
	cursor.skipSpace();
	let block = |end: usize, kind: BlockKind| Block { span: at .. end, kind };

	if word.eq_ignore_ascii_case("comment") {
		let open = cursor.pos;
		let closed = match cursor.peek() {
			Some(b'{') if openComments.len() < maxErrors => Some(cursor.scanBraced()),
			Some(b'(') if openComments.len() < maxErrors => Some(cursor.scanParenthesised()),
			_ => None,
		};
		return Ok(match closed {
			Some(Ok(())) => {
				let body = Some(open + 1 .. cursor.pos - 1);
				block(cursor.pos, BlockKind::Comment { body })
			}
			other => {
				if other.is_some() {
					openComments.push(at);
				}
				block(afterName, BlockKind::Comment { body: None })
			}
		});
	}

	let open = cursor.pos;
	let close = match cursor.peek() {
		Some(b'{') => b'}',
		Some(b'(') => b')',
		_ => return Err(cursor.buildError("expected `{` or `(` after the entry type")),
	};
	cursor.pos += 1;
	cursor.skipSpace();
	let expectedClose = "expected the closing delimiter of the command";

	let kind = if word.eq_ignore_ascii_case("preamble") {
		let value = parseValue(&mut cursor)?;
		cursor.expect(close, expectedClose)?;
		BlockKind::Preamble { value }
	} else if word.eq_ignore_ascii_case("string") {
		let name = cursor.takeWhile(|b| ! isIdentifierEnd(b));
		if name.is_empty() {
			return Err(cursor.buildError("expected a macro name"));
		}
		cursor.skipSpace();
		cursor.expect(b'=', "expected `=` after the macro name")?;
		cursor.skipSpace();
		let value = parseValue(&mut cursor)?;
		cursor.expect(close, expectedClose)?;
		BlockKind::String { name, value }
	} else {
		BlockKind::Entry(_parseEntry(text, &mut cursor, name, open, close)?)
	};
	return Ok(block(cursor.pos, kind));
}


/// Parses the rest of an entry, from its key to the closing delimiter.
///
/// As in BibTeX, a key in braces ends at `}`, and one in parentheses does not.
/// A `)` that ends a key in a parenthesised entry, as in `@misc(key)`, closes the entry rather than belonging to the key.
///
/// # Inputs
/// - `text`: the whole input.
/// - `cursor`: the position just after the opening delimiter and the white space that follows it.
/// - `entryType`: the byte range of the entry type, without `@`.
/// - `open`: the byte offset of the opening delimiter.
/// - `close`: the closing delimiter, `b'}'` or `b')'`.
///
/// # Output
/// Returns the [`RawEntry`], with the cursor just after the closing delimiter.
///
/// # Errors
/// Returns [`SyntaxError`] if a field name is missing where one is expected, if `=` is missing after a field name, if a value is malformed, or if the entry is not followed by a comma or the closing delimiter.
fn _parseEntry(text: &str, cursor: &mut Cursor<'_>, entryType: Range<usize>, open: usize, close: u8) -> Result<RawEntry, SyntaxError> {
	// As in BibTeX, a key in braces ends at `}`, and one in parentheses does not.
	let mut key = cursor.takeWhile(|b| ! (b.is_ascii_whitespace() || b == b',' || (close == b'}' && b == b'}')));
	cursor.skipSpace();
	// `@misc(key)`: the parenthesis closes the entry rather than belonging to the key.
	if close == b')' && ! matches!(cursor.peek(), Some(b',' | b')')) && text[key.clone()].ends_with(')') {
		key.end -= 1;
		cursor.pos = key.end;
	}
	let mut entry = RawEntry { entryType, open, key, keyComma: None, fields: Vec::new(), close: 0 };
	if cursor.peek() == Some(b',') {
		entry.keyComma = Some(cursor.pos);
		cursor.pos += 1;
		loop {
			cursor.skipSpace();
			if cursor.peek() == Some(close) {
				break;
			}
			let name = cursor.takeWhile(|b| ! isIdentifierEnd(b));
			if name.is_empty() {
				return Err(cursor.buildError("expected a field name or the end of the entry"));
			}
			cursor.skipSpace();
			cursor.expect(b'=', "expected `=` after the field name")?;
			cursor.skipSpace();
			let value = parseValue(cursor)?;
			let comma = (cursor.peek() == Some(b',')).then_some(cursor.pos);
			entry.fields.push(RawField { name, value, comma });
			if ! cursor.eat(b',') {
				break;
			}
		}
	}
	entry.close = cursor.pos;
	cursor.expect(close, "expected `,` or the end of the entry")?;
	return Ok(entry);
}


// --------------------------------------------------------------------------------------------- //
//
/// Parses a value, leaving the cursor after the white space that follows it.
///
/// A value is one or more operands joined by `#`.
/// Each operand is a braced group, a quoted string, a run of digits, or a bare name.
///
/// # Inputs
/// - `cursor`: the position at the first operand.
///
/// # Output
/// Returns the [`Value`] with its operands in order.
///
/// # Errors
/// Returns [`SyntaxError`] at the position of an operand that is empty, as when a delimiter such as `,` or `}` appears where a value should start.
/// It also returns the errors of [`Cursor::scanBraced`] and [`Cursor::scanQuoted`].
fn parseValue(cursor: &mut Cursor<'_>) -> Result<Value, SyntaxError> {
	let mut parts = Vec::new();
	loop {
		let start = cursor.pos;
		let kind = match cursor.peek() {
			Some(b'{') => {
				cursor.scanBraced()?;
				PartKind::Braced
			}
			Some(b'"') => {
				cursor.scanQuoted()?;
				PartKind::Quoted
			}
			Some(b) if b.is_ascii_digit() => {
				cursor.takeWhile(|b| b.is_ascii_digit());
				PartKind::Number
			}
			_ => {
				if cursor.takeWhile(|b| ! isIdentifierEnd(b)).is_empty() {
					return Err(cursor.buildError("expected a value"));
				}
				PartKind::Macro
			}
		};
		parts.push(Part { span: start .. cursor.pos, kind });
		cursor.skipSpace();
		if ! cursor.eat(b'#') {
			return Ok(Value { parts });
		}
		cursor.skipSpace();
	}
}


// --------------------------------------------------------------------------------------------- //
