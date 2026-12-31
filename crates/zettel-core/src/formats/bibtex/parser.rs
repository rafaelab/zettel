//! The syntax tree, and the parser that builds it.
//!
//! The dialect is that of classic BibTeX (`bibtex.web`), with one difference: the group
//! after `@comment` is skipped as a whole, as `biber` does, so that an entry inside it is
//! not read. Text outside commands is ignored, and any `@` starts a command, also on a
//! line that begins with `%`.

use std::ops::Range;

use super::lexer::{Cursor, SyntaxError, ends_identifier, unclosed_braces};

/// After this many syntax errors, the rest of the file is one [`BlockKind::Malformed`]
/// block, and reading fails if that loses anything. It bounds the time that hostile input can take, since recovery may scan the
/// same text again, as after an unclosed parenthesis.
pub(super) const MAX_ERRORS: usize = 1000;

/// A stretch of the file. The blocks of a document are contiguous and cover it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Block {
    pub span: Range<usize>,
    pub kind: BlockKind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BlockKind {
    /// Text outside any command: white space, remarks, and a byte-order mark.
    Free,
    /// `@comment`, with the content of its group if it has one. Without a balanced group
    /// the block is the word `@comment` alone, and what follows is free text.
    Comment {
        body: Option<Range<usize>>,
    },
    Preamble {
        value: Value,
    },
    /// An `@string` definition.
    String {
        name: Range<usize>,
        value: Value,
    },
    Entry(RawEntry),
    /// Text from an `@` that could not be parsed.
    Malformed,
}

/// An entry as written. Offsets are into the whole text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawEntry {
    /// The type, without `@`.
    pub entry_type: Range<usize>,
    /// Offset of the opening `{` or `(`.
    pub open: usize,
    /// The citation key, which may be empty.
    pub key: Range<usize>,
    /// Offset of the comma after the key.
    pub key_comma: Option<usize>,
    /// The fields in their order, repeated names included.
    pub fields: Vec<RawField>,
    /// Offset of the closing `}` or `)`.
    pub close: usize,
}

/// `name = value`, with the comma that follows it, if any.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawField {
    pub name: Range<usize>,
    pub value: Value,
    pub comma: Option<usize>,
}

impl RawField {
    /// From the start of the name to the end of the value, or of the comma if there is
    /// one.
    pub fn span(&self) -> Range<usize> {
        self.name.start..self.comma.map_or(self.value.span().end, |comma| comma + 1)
    }
}

/// The operands of a `#` concatenation; at least one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Value {
    pub parts: Vec<Part>,
}

impl Value {
    /// From the start of the first operand to the end of the last.
    pub fn span(&self) -> Range<usize> {
        let start = self.parts.first().map_or(0, |p| p.span.start);
        start..self.parts.last().map_or(start, |p| p.span.end)
    }
}

/// One operand, with its delimiters.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Part {
    pub span: Range<usize>,
    pub kind: PartKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PartKind {
    Braced,
    Quoted,
    Number,
    Macro,
}

impl Part {
    /// The operand without its braces or quotes.
    pub fn content(&self) -> Range<usize> {
        match self.kind {
            PartKind::Braced | PartKind::Quoted => self.span.start + 1..self.span.end - 1,
            PartKind::Number | PartKind::Macro => self.span.clone(),
        }
    }
}

/// The blocks of `text`, the errors in it, and the offsets of the `@comment`s whose group
/// is never closed.
pub(super) struct Tree {
    pub blocks: Vec<Block>,
    pub errors: Vec<SyntaxError>,
    pub open_comments: Vec<usize>,
    /// The offset of the last error, if [`MAX_ERRORS`] stopped the parser before the end
    /// of what might be commands.
    pub stopped: Option<usize>,
}

pub(super) fn parse(text: &str) -> Tree {
    let mut tree = Tree {
        blocks: Vec::new(),
        errors: Vec::new(),
        open_comments: Vec::new(),
        stopped: None,
    };
    let next_at = |from: usize| {
        let rest = &text.as_bytes()[from.min(text.len())..];
        rest.iter().position(|&b| b == b'@').map(|i| from + i)
    };
    let unclosed = unclosed_braces(text);
    let mut end = 0; // of the last block
    let mut from = 0; // where to look for the next `@`
    while let Some(at) = next_at(from) {
        if at > end {
            tree.blocks.push(Block {
                span: end..at,
                kind: BlockKind::Free,
            });
        }
        let block = match command(text, &unclosed, at, &mut tree.open_comments) {
            Ok(block) => {
                from = block.span.end;
                block
            }
            Err(error) => {
                // Resume where the error was found, so that nothing is scanned twice,
                // except after an unclosed group.
                let last = tree.errors.len() + 1 >= MAX_ERRORS;
                let next = next_at(error.at.max(at + 1));
                if last && next.is_some() {
                    tree.stopped = Some(error.at);
                }
                let resume = next.filter(|_| !last);
                tree.errors.push(error);
                from = resume.unwrap_or(text.len());
                Block {
                    span: at..from,
                    kind: BlockKind::Malformed,
                }
            }
        };
        end = block.span.end;
        tree.blocks.push(block);
    }
    if end < text.len() {
        tree.blocks.push(Block {
            span: end..text.len(),
            kind: BlockKind::Free,
        });
    }
    tree
}

/// The command that starts with the `@` at `at`.
fn command(
    text: &str,
    unclosed: &[usize],
    at: usize,
    open_comments: &mut Vec<usize>,
) -> Result<Block, SyntaxError> {
    let mut cursor = Cursor::new(text, unclosed, at + 1);
    cursor.skip_space();
    let name = cursor.take_while(|b| !ends_identifier(b) && b != b'@');
    if name.is_empty() {
        return Err(cursor.error("expected an entry type after `@`"));
    }
    let word = &text[name.clone()];
    let after_name = cursor.pos;
    cursor.skip_space();
    let block = |end: usize, kind: BlockKind| Block {
        span: at..end,
        kind,
    };

    if word.eq_ignore_ascii_case("comment") {
        let open = cursor.pos;
        let closed = match cursor.peek() {
            Some(b'{') if open_comments.len() < MAX_ERRORS => Some(cursor.braced()),
            Some(b'(') if open_comments.len() < MAX_ERRORS => Some(cursor.parenthesised()),
            _ => None,
        };
        return Ok(match closed {
            Some(Ok(())) => {
                let body = Some(open + 1..cursor.pos - 1);
                block(cursor.pos, BlockKind::Comment { body })
            }
            other => {
                if other.is_some() {
                    open_comments.push(at);
                }
                block(after_name, BlockKind::Comment { body: None })
            }
        });
    }

    let open = cursor.pos;
    let close = match cursor.peek() {
        Some(b'{') => b'}',
        Some(b'(') => b')',
        _ => return Err(cursor.error("expected `{` or `(` after the entry type")),
    };
    cursor.pos += 1;
    cursor.skip_space();
    let expected_close = "expected the closing delimiter of the command";

    let kind = if word.eq_ignore_ascii_case("preamble") {
        let value = value(&mut cursor)?;
        cursor.expect(close, expected_close)?;
        BlockKind::Preamble { value }
    } else if word.eq_ignore_ascii_case("string") {
        let name = cursor.take_while(|b| !ends_identifier(b));
        if name.is_empty() {
            return Err(cursor.error("expected a macro name"));
        }
        cursor.skip_space();
        cursor.expect(b'=', "expected `=` after the macro name")?;
        cursor.skip_space();
        let value = value(&mut cursor)?;
        cursor.expect(close, expected_close)?;
        BlockKind::String { name, value }
    } else {
        BlockKind::Entry(entry(text, &mut cursor, name, open, close)?)
    };
    Ok(block(cursor.pos, kind))
}

/// The rest of an entry, from its key to the closing delimiter.
fn entry(
    text: &str,
    cursor: &mut Cursor<'_>,
    entry_type: Range<usize>,
    open: usize,
    close: u8,
) -> Result<RawEntry, SyntaxError> {
    // As in BibTeX, a key in braces ends at `}`, and one in parentheses does not.
    let mut key = cursor
        .take_while(|b| !(b.is_ascii_whitespace() || b == b',' || (close == b'}' && b == b'}')));
    cursor.skip_space();
    // `@misc(key)`: the parenthesis closes the entry rather than belonging to the key.
    if close == b')'
        && !matches!(cursor.peek(), Some(b',' | b')'))
        && text[key.clone()].ends_with(')')
    {
        key.end -= 1;
        cursor.pos = key.end;
    }
    let mut entry = RawEntry {
        entry_type,
        open,
        key,
        key_comma: None,
        fields: Vec::new(),
        close: 0,
    };
    if cursor.peek() == Some(b',') {
        entry.key_comma = Some(cursor.pos);
        cursor.pos += 1;
        loop {
            cursor.skip_space();
            if cursor.peek() == Some(close) {
                break;
            }
            let name = cursor.take_while(|b| !ends_identifier(b));
            if name.is_empty() {
                return Err(cursor.error("expected a field name or the end of the entry"));
            }
            cursor.skip_space();
            cursor.expect(b'=', "expected `=` after the field name")?;
            cursor.skip_space();
            let value = value(cursor)?;
            let comma = (cursor.peek() == Some(b',')).then_some(cursor.pos);
            entry.fields.push(RawField { name, value, comma });
            if !cursor.eat(b',') {
                break;
            }
        }
    }
    entry.close = cursor.pos;
    cursor.expect(close, "expected `,` or the end of the entry")?;
    Ok(entry)
}

/// A value, leaving the cursor after the white space that follows it.
fn value(cursor: &mut Cursor<'_>) -> Result<Value, SyntaxError> {
    let mut parts = Vec::new();
    loop {
        let start = cursor.pos;
        let kind = match cursor.peek() {
            Some(b'{') => {
                cursor.braced()?;
                PartKind::Braced
            }
            Some(b'"') => {
                cursor.quoted()?;
                PartKind::Quoted
            }
            Some(b) if b.is_ascii_digit() => {
                cursor.take_while(|b| b.is_ascii_digit());
                PartKind::Number
            }
            _ => {
                if cursor.take_while(|b| !ends_identifier(b)).is_empty() {
                    return Err(cursor.error("expected a value"));
                }
                PartKind::Macro
            }
        };
        parts.push(Part {
            span: start..cursor.pos,
            kind,
        });
        cursor.skip_space();
        if !cursor.eat(b'#') {
            return Ok(Value { parts });
        }
        cursor.skip_space();
    }
}
