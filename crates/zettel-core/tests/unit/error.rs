//! Tests of `src/error.rs` that need its private items: a child module of it, compiled with the crate.

use super::*;

#[test]
fn locationCountsLinesAndScalarValues() {
	let input = "a\nKö x".as_bytes();
	let location = Location::buildFromOffset(input, input.len() - 1);
	assert_eq!((location.getLine(), location.getColumn()), (2, 4));
	assert_eq!(Location::buildFromOffset(input, 0).getColumn(), 1);
	assert_eq!(Location::buildFromOffset(input, 999).getOffset(), input.len());
}


// --------------------------------------------------------------------------------------------- //
