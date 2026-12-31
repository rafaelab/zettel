//! Scanning of the tokens inside a BibTeX command. All delimiters are ASCII, so scanning
//! bytes never splits a UTF-8 character. Nothing here recurses: nesting is counted.

use std::ops::Range;

/// A syntax error at a byte offset.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct SyntaxError {
    pub at: usize,
    pub message: &'static str,
}

/// Whether `byte` ends an identifier: white space, and what BibTeX excludes from one.
pub(super) fn ends_identifier(byte: u8) -> bool {
    byte.is_ascii_whitespace() || b"\"#%'(),={}".contains(&byte)
}

/// The offsets, in order, of every `{` that no `}` closes. BibTeX counts every brace, so
/// this does not depend on where a command starts.
pub(super) fn unclosed_braces(text: &str) -> Vec<usize> {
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
    open
}

/// A position in the input.
pub(super) struct Cursor<'a> {
    bytes: &'a [u8],
    /// See [`unclosed_braces`]: a scan that meets one of them fails at once, so that
    /// recovery does not scan to the end of the input time and again.
    unclosed: &'a [usize],
    pub pos: usize,
}

impl<'a> Cursor<'a> {
    pub fn new(text: &'a str, unclosed: &'a [usize], pos: usize) -> Self {
        Self {
            bytes: text.as_bytes(),
            unclosed,
            pos,
        }
    }

    pub fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    pub fn skip_space(&mut self) {
        self.take_while(|b| b.is_ascii_whitespace());
    }

    /// Consumes `byte` if it is next.
    pub fn eat(&mut self, byte: u8) -> bool {
        let found = self.peek() == Some(byte);
        self.pos += usize::from(found);
        found
    }

    pub fn expect(&mut self, byte: u8, message: &'static str) -> Result<(), SyntaxError> {
        if self.eat(byte) {
            Ok(())
        } else {
            Err(self.error(message))
        }
    }

    pub fn error(&self, message: &'static str) -> SyntaxError {
        SyntaxError {
            at: self.pos,
            message,
        }
    }

    /// The bytes from here up to the first for which `accept` fails.
    pub fn take_while(&mut self, accept: impl Fn(u8) -> bool) -> Range<usize> {
        let start = self.pos;
        while self.peek().is_some_and(&accept) {
            self.pos += 1;
        }
        start..self.pos
    }

    /// Consumes a group from its opening `{` to the matching `}`. As in BibTeX, a
    /// backslash does not escape a brace.
    pub fn braced(&mut self) -> Result<(), SyntaxError> {
        let open = self.pos;
        let never = SyntaxError {
            at: open,
            message: "this `{` is never closed",
        };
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
        Err(never)
    }

    /// Consumes a group from its opening `(` to the matching `)`, counting parentheses
    /// outside braces.
    pub fn parenthesised(&mut self) -> Result<(), SyntaxError> {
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
        Err(self.error("this `(` is never closed"))
    }

    /// Consumes a string from its opening `"` to the next `"` outside braces.
    pub fn quoted(&mut self) -> Result<(), SyntaxError> {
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
                b'}' if depth == 0 => return Err(self.error("unbalanced `}`")),
                b'}' => depth -= 1,
                _ => {}
            }
            self.pos += 1;
        }
        Err(SyntaxError {
            at: open,
            message: "this string is never closed",
        })
    }
}
