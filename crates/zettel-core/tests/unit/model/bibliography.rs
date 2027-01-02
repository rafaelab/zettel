//! Tests of `src/model/bibliography.rs` that need its private items: a child module of it, compiled with the crate.

use super::super::{CitationKey, EntryType, NameList};
use super::*;

/// Creates a bibliography of `misc` entries with the given keys.
///
/// # Inputs
/// - `keys`: the keys of the entries, in order.
///
/// # Output
/// Returns the bibliography.
fn makeBibliography(keys: &[&str]) -> Bibliography {
	let mut bibliography = Bibliography::new();
	for key in keys {
		bibliography.push(Entry::new(CitationKey::new(*key).unwrap(), EntryType::new("misc").unwrap()));
	}
	return bibliography;
}

/// Creates a value that concatenates the named macros.
///
/// # Inputs
/// - `names`: the macro names, in order.
///
/// # Output
/// Returns the field value, which is an expression.
fn makeExpression(names: &[&str]) -> FieldValue {
	let pieces = names.iter().map(|&n| Piece::Macro(n.into())).collect();
	return FieldValue::fromPieces(pieces).unwrap();
}

#[test]
fn duplicateKeysAreKeptAndNeverPicked() {
	let bibliography = makeBibliography(&["a", "b", "a", "B"]);
	assert_eq!(bibliography.getEntries().len(), 4);
	assert_eq!(bibliography.get("a"), Err(LookupError::Ambiguous { key: "a".into(), positions: vec![0, 2] }));
	assert_eq!(bibliography.get("b").unwrap().getKey().getStr(), "b");
	assert_eq!(bibliography.get("c"), Err(LookupError::NotFound("c".into())));
	let codes: Vec<_> = bibliography.findCollisions().iter().map(|d| d.getCode()).collect();
	assert_eq!(codes, ["model.duplicateKey", "model.keyCaseCollision"]);
}

/// Defines a macro, panicking if the definition is rejected.
///
/// # Inputs
/// - `bibliography`: the bibliography to add the definition to.
/// - `name`: the macro name.
/// - `value`: the text or expression of the definition.
fn makeDefinition(bibliography: &mut Bibliography, name: &str, value: impl Into<FieldValue>) {
	let definition = StringDefinition::new(name, value).unwrap();
	bibliography.pushString(definition).unwrap();
}

#[test]
fn macrosResolveInDefinitionOrder() {
	let mut bibliography = Bibliography::new();
	makeDefinition(&mut bibliography, "jn", "Example Journal");
	makeDefinition(&mut bibliography, "full", makeExpression(&["jn", "Jan"]));
	assert_eq!(bibliography.resolve(&makeExpression(&["Full"])), Ok("Example JournalJanuary".into()));
}

#[test]
fn aMacroIsDefinedOnce() {
	let mut bibliography = Bibliography::new();
	makeDefinition(&mut bibliography, "j", "First");
	let second = StringDefinition::new("J", "Second").unwrap();
	assert_eq!(bibliography.pushString(second), Err(ModelError::RedefinedMacro("J".into())));
	assert_eq!(bibliography.resolve(&makeExpression(&["j"])), Ok("First".into()));
	assert_eq!(StringDefinition::new("a#b", "x"), Err(ModelError::InvalidMacroName("a#b".into())));
}

#[test]
fn undefinedAndSelfReferringMacrosFail() {
	let mut bibliography = Bibliography::new();
	makeDefinition(&mut bibliography, "x", makeExpression(&["x"]));
	assert_eq!(bibliography.resolve(&makeExpression(&["x"])), Err(ModelError::UndefinedMacro("x".into())));
}

#[test]
fn exponentialExpansionIsBounded() {
	// Empty text grows the work, not the output; "y" grows both.
	for seed in ["", "y"] {
		let mut bibliography = Bibliography::new();
		makeDefinition(&mut bibliography, "m0", seed);
		for i in 1 .. 40 {
			let previous = format!("m{}", i - 1);
			let value = makeExpression(&[&previous, &previous]);
			makeDefinition(&mut bibliography, &format!("m{i}"), value);
		}
		assert_eq!(bibliography.resolve(&makeExpression(&["m39"])), Err(ModelError::ExpansionLimit));
	}
}

#[test]
fn documentValuesAreText() {
	let names = FieldValue::Names(NameList::default());
	assert_eq!(StringDefinition::new("a", names.clone()), Err(ModelError::NotText));
	assert_eq!(Bibliography::new().pushPreamble(names), Err(ModelError::NotText));
	assert_eq!(StringDefinition::new("", "x"), Err(ModelError::EmptyMacroName));
}


// --------------------------------------------------------------------------------------------- //
