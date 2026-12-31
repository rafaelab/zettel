//! Field values.

use super::{NameList, isBibtexName};
use crate::ModelError;

/// One operand of a `#` concatenation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Piece {
	Macro(String),
	Text(String),
}

/// A concatenation that refers to at least one macro.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Expression(Vec<Piece>);

impl Expression {
	pub fn new(pieces: Vec<Piece>) -> Result<Self, ModelError> {
		let mut hasMacro = false;
		for piece in &pieces {
			if let Piece::Macro(name) = piece {
				checkMacroName(name)?;
				hasMacro = true;
			}
		}
		if hasMacro { Ok(Self(pieces)) } else { Err(ModelError::NoMacro) }
	}

	pub fn pieces(&self) -> &[Piece] {
		&self.0
	}
}

/// Checks that `name` can name a macro.
pub(super) fn checkMacroName(name: &str) -> Result<(), ModelError> {
	if name.is_empty() {
		Err(ModelError::EmptyMacroName)
	} else if !isBibtexName(name) {
		Err(ModelError::InvalidMacroName(name.to_owned()))
	} else {
		Ok(())
	}
}

/// The value of a field. Text is Unicode with TeX markup.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FieldValue {
	Text(String),
	Names(NameList),
	Expression(Expression),
}

impl FieldValue {
	/// An expression if `pieces` refer to a macro, and otherwise their joined text.
	pub fn fromPieces(pieces: Vec<Piece>) -> Result<Self, ModelError> {
		if pieces.iter().any(|p| matches!(p, Piece::Macro(_))) {
			return Expression::new(pieces).map(Self::Expression);
		}
		let text = pieces
			.into_iter()
			.map(|p| match p {
				Piece::Text(s) | Piece::Macro(s) => s,
			})
			.collect();
		Ok(Self::Text(text))
	}

	/// The text of a `Text` value; `None` for names and expressions.
	pub fn asText(&self) -> Option<&str> {
		match self {
			Self::Text(s) => Some(s),
			_ => None,
		}
	}
}

impl From<&str> for FieldValue {
	fn from(text: &str) -> Self {
		Self::Text(text.to_owned())
	}
}

impl From<String> for FieldValue {
	fn from(text: String) -> Self {
		Self::Text(text)
	}
}

impl From<NameList> for FieldValue {
	fn from(names: NameList) -> Self {
		Self::Names(names)
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn expressionNeedsANamedMacro() {
		let text = vec![Piece::Text("a".into()), Piece::Text("b".into())];
		assert_eq!(Expression::new(text.clone()), Err(ModelError::NoMacro));
		assert_eq!(FieldValue::fromPieces(text), Ok("ab".into()));
		assert_eq!(Expression::new(vec![Piece::Macro(String::new())]), Err(ModelError::EmptyMacroName));
		assert_eq!(Expression::new(vec![Piece::Macro("a b".into())]), Err(ModelError::InvalidMacroName("a b".into())));
		assert!(matches!(FieldValue::fromPieces(vec![Piece::Macro("jn".into())]), Ok(FieldValue::Expression(_))));
	}
}
