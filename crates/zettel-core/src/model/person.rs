//! Personal and institutional names.

use crate::ModelError;


// --------------------------------------------------------------------------------------------- //
//                                             names                                             //
// --------------------------------------------------------------------------------------------- //


/// A personal name in BibTeX's parts.
///
/// # Fields
/// - `family`: the family name, which is never blank.
/// - `given`: the given name, if there is one.
/// - `prefix`: the "von" part, if there is one.
/// - `suffix`: the "Jr" part, if there is one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PersonalName {
	family: String,
	given: Option<String>,
	prefix: Option<String>,
	suffix: Option<String>,
}

impl PersonalName {
	/// Returns the family name.
	///
	/// # Output
	/// Returns the family name, as stored.
	pub fn getFamily(&self) -> &str {
		return &self.family;
	}

	/// Returns the given name, if there is one.
	///
	/// # Output
	/// Returns the given name as stored, or `None` when it is absent.
	pub fn getGiven(&self) -> Option<&str> {
		return self.given.as_deref();
	}

	/// Returns the "von" part, if there is one.
	///
	/// # Output
	/// Returns the prefix as stored, or `None` when it is absent.
	pub fn getPrefix(&self) -> Option<&str> {
		return self.prefix.as_deref();
	}

	/// Returns the "Jr" part, if there is one.
	///
	/// # Output
	/// Returns the suffix as stored, or `None` when it is absent.
	pub fn getSuffix(&self) -> Option<&str> {
		return self.suffix.as_deref();
	}
}


// --------------------------------------------------------------------------------------------- //
//
/// An institution, collaboration, or other name that must not be split.
///
/// It may contain `and`: writers add braces around it where needed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiteralName(String);

impl LiteralName {
	/// Returns the name text, without the protective braces.
	///
	/// # Output
	/// Returns the name text.
	pub fn getStr(&self) -> &str {
		return &self.0;
	}
}


// --------------------------------------------------------------------------------------------- //
//
/// A name: either a personal name in BibTeX's parts, or a literal name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Person {
	/// A name split into BibTeX's parts.
	Personal(PersonalName),
	/// A name that is kept whole.
	Literal(LiteralName),
}

impl Person {
	/// Creates a personal name from its parts.
	///
	/// `family` must not be blank, and no part may contain the word `and` outside braces, not even at its start or end.
	///
	/// # Inputs
	/// - `family`: the family name.
	/// - `given`: the given name, if any.
	/// - `prefix`: the "von" part, if any.
	/// - `suffix`: the "Jr" part, if any.
	///
	/// # Output
	/// Returns the name as [`Person::Personal`].
	///
	/// # Errors
	/// Returns [`ModelError::EmptyName`] when `family` is blank, [`ModelError::OthersIsNotAPerson`] when `family` is `others` with no other part, and [`ModelError::NameSeparator`] when a part holds a bare `and`.
	pub fn buildPersonal(family: impl Into<String>, given: Option<String>, prefix: Option<String>, suffix: Option<String>) -> Result<Self, ModelError> {
		let family = family.into();
		if family.trim().is_empty() {
			return Err(ModelError::EmptyName);
		}
		if family == "others" && given.is_none() && prefix.is_none() && suffix.is_none() {
			return Err(ModelError::OthersIsNotAPerson);
		}
		let parts = [Some(&family), given.as_ref(), prefix.as_ref(), suffix.as_ref()];
		if let Some(part) = parts.into_iter().flatten().find(|p| _hasBareAnd(p)) {
			return Err(ModelError::NameSeparator(part.clone()));
		}
		return Ok(Self::Personal(PersonalName { family, given, prefix, suffix }));
	}

	/// Creates a literal name, given without its protective braces.
	///
	/// # Inputs
	/// - `name`: the name text.
	///
	/// # Output
	/// Returns the name as [`Person::Literal`].
	///
	/// # Errors
	/// Returns [`ModelError::EmptyName`] when `name` is blank, and [`ModelError::OthersIsNotAPerson`] when `name` is `others`.
	pub fn buildLiteral(name: impl Into<String>) -> Result<Self, ModelError> {
		let name = name.into();
		if name.trim().is_empty() {
			return Err(ModelError::EmptyName);
		}
		if name == "others" {
			return Err(ModelError::OthersIsNotAPerson);
		}
		return Ok(Self::Literal(LiteralName(name)));
	}
}

/// Checks whether `text` holds the word `and` (in any case, as in BibTeX) at brace depth zero.
///
/// Words are bounded by white space or by the ends of `text`: a name part is joined to its neighbours when written, so a leading or trailing `and` would become a separator.
///
/// # Inputs
/// - `text`: the name part to check.
///
/// # Output
/// Returns `true` when such a word is present.
fn _hasBareAnd(text: &str) -> bool {
	let mut depth = 0_usize;
	let mut words = text.split(|c: char| {
		match c {
			'{' => depth += 1,
			'}' => depth = depth.saturating_sub(1),
			_ => {}
		}
		return depth == 0 && c.is_ascii_whitespace();
	});
	return words.any(|word| word.eq_ignore_ascii_case("and"));
}


// --------------------------------------------------------------------------------------------- //
//                                           name lists                                          //
// --------------------------------------------------------------------------------------------- //


/// An ordered list of persons, possibly truncated by `and others`.
///
/// `names` holds the persons in order, and `truncated` is set when the list ends in `others`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NameList {
	names: Vec<Person>,
	truncated: bool,
}

impl NameList {
	/// Creates a list from its persons and its truncation flag.
	///
	/// # Inputs
	/// - `names`: the persons, in order.
	/// - `truncated`: whether the list ends in `others`.
	///
	/// # Output
	/// Returns the list.
	pub fn new(names: Vec<Person>, truncated: bool) -> Self {
		return Self { names, truncated };
	}

	/// Returns the persons, in order.
	///
	/// # Output
	/// Returns the persons as a slice.
	pub fn getNames(&self) -> &[Person] {
		return &self.names;
	}

	/// Checks whether the list ends in `others`.
	///
	/// # Output
	/// Returns `true` when the list is truncated.
	pub fn isTruncated(&self) -> bool {
		return self.truncated;
	}
}


// --------------------------------------------------------------------------------------------- //
//                                             tests                                             //
// --------------------------------------------------------------------------------------------- //


#[cfg(test)]
mod tests {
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
}


// --------------------------------------------------------------------------------------------- //
