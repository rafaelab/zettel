//! Tests of `src/model/person.rs` that need its private items: a child module of it, compiled with the crate.

use super::*;

/// Creates a personal name with only a family name.
///
/// # Inputs
/// - `name`: the family name.
///
/// # Output
/// Returns the [`Person`], or the error of [`Person::buildPersonal`].
fn makeFamily(name: &str) -> Result<Person, ModelError> {
	return Person::buildPersonal(name, None, None, None);
}

#[test]
fn blankNamesAndOthersAreRejected() {
	assert_eq!(makeFamily(" "), Err(ModelError::EmptyName));
	assert_eq!(Person::buildLiteral(""), Err(ModelError::EmptyName));
	assert_eq!(makeFamily("others"), Err(ModelError::OthersIsNotAPerson));
	assert_eq!(Person::buildLiteral("others"), Err(ModelError::OthersIsNotAPerson));
}

#[test]
fn personalPartsHoldNoBareSeparator() {
	assert_eq!(makeFamily("Barnes and Noble"), Err(ModelError::NameSeparator("Barnes and Noble".into())));
	assert_eq!(makeFamily("Barnes AND\tNoble"), Err(ModelError::NameSeparator("Barnes AND\tNoble".into())));
	assert_eq!(Person::buildPersonal("Doe", Some("J. and K.".into()), None, None), Err(ModelError::NameSeparator("J. and K.".into())));
	assert!(makeFamily("{Barnes and Noble}").is_ok());
	assert!(makeFamily("Anderson").is_ok());
	assert!(makeFamily("Brand andersen").is_ok());
}

#[test]
fn leadingAndTrailingSeparatorsAreRejected() {
	for part in ["J. and", "and J.", "Barnes AND", "and", " and ", "{J.} and"] {
		assert_eq!(Person::buildPersonal("Doe", Some(part.into()), None, None), Err(ModelError::NameSeparator(part.into())));
		assert_eq!(makeFamily(part), Err(ModelError::NameSeparator(part.into())), "{part:?}");
	}
	for part in ["{J. and}", "{and} J.", "{and}", "Andy", "Ferdinand"] {
		assert!(makeFamily(part).is_ok(), "{part:?}");
	}
}

#[test]
fn literalNamesKeepAnd() {
	for name in ["Barnes and Noble", "Barnes and", "and Noble"] {
		let person = Person::buildLiteral(name).unwrap();
		assert!(matches!(person, Person::Literal(n) if n.getStr() == name));
	}
}


// --------------------------------------------------------------------------------------------- //
