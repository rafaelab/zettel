//! Tests of `src/model/value.rs` that need its private items: a child module of it, compiled with the crate.

use super::*;

#[test]
fn anExpressionNeedsANamedMacro() {
	let text = vec![Piece::Text("a".into()), Piece::Text("b".into())];
	assert_eq!(Expression::new(text.clone()), Err(ModelError::NoMacro));
	assert_eq!(FieldValue::fromPieces(text), Ok("ab".into()));
	assert_eq!(Expression::new(vec![Piece::Macro(String::new())]), Err(ModelError::EmptyMacroName));
	assert_eq!(Expression::new(vec![Piece::Macro("a b".into())]), Err(ModelError::InvalidMacroName("a b".into())));
	assert!(matches!(FieldValue::fromPieces(vec![Piece::Macro("jn".into())]), Ok(FieldValue::Expression(_))));
}


// --------------------------------------------------------------------------------------------- //
