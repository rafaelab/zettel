//! Tests of `src/commands/editing.rs` that need its private items: a child module of it, compiled with the crate.

use super::*;

#[test]
fn aLineHoldsNoControlCharacters() {
	assert_eq!(cleanLine("a\u{1b}[31mb\r\n\tc\u{7}"), "a\u{FFFD}[31mb   c\u{FFFD}");
}


// --------------------------------------------------------------------------------------------- //
