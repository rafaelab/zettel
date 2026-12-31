//! Personal and institutional names.

use crate::ModelError;

/// A personal name in BibTeX's parts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PersonalName {
    family: String,
    given: Option<String>,
    prefix: Option<String>,
    suffix: Option<String>,
}

impl PersonalName {
    pub fn family(&self) -> &str {
        &self.family
    }

    pub fn given(&self) -> Option<&str> {
        self.given.as_deref()
    }

    /// The "von" part.
    pub fn prefix(&self) -> Option<&str> {
        self.prefix.as_deref()
    }

    /// The "Jr" part.
    pub fn suffix(&self) -> Option<&str> {
        self.suffix.as_deref()
    }
}

/// An institution, collaboration, or other name that must not be split.
///
/// It may contain `and`: writers add braces around it where needed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiteralName(String);

impl LiteralName {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Person {
    Personal(PersonalName),
    Literal(LiteralName),
}

impl Person {
    /// A personal name. `family` must not be blank, and no part may contain the
    /// word `and` outside braces, not even at its start or end.
    pub fn personal(
        family: impl Into<String>,
        given: Option<String>,
        prefix: Option<String>,
        suffix: Option<String>,
    ) -> Result<Self, ModelError> {
        let family = family.into();
        if family.trim().is_empty() {
            return Err(ModelError::EmptyName);
        }
        if family == "others" && given.is_none() && prefix.is_none() && suffix.is_none() {
            return Err(ModelError::OthersIsNotAPerson);
        }
        let parts = [
            Some(&family),
            given.as_ref(),
            prefix.as_ref(),
            suffix.as_ref(),
        ];
        if let Some(part) = parts.into_iter().flatten().find(|p| has_bare_and(p)) {
            return Err(ModelError::NameSeparator(part.clone()));
        }
        Ok(Self::Personal(PersonalName {
            family,
            given,
            prefix,
            suffix,
        }))
    }

    /// A literal name, given without its protective braces.
    pub fn literal(name: impl Into<String>) -> Result<Self, ModelError> {
        let name = name.into();
        if name.trim().is_empty() {
            return Err(ModelError::EmptyName);
        }
        if name == "others" {
            return Err(ModelError::OthersIsNotAPerson);
        }
        Ok(Self::Literal(LiteralName(name)))
    }
}

/// Whether `text` holds the word `and` (in any case, as in BibTeX) at brace depth
/// zero. Words are bounded by white space or by the ends of `text`: a name part is
/// joined to its neighbours when written, so a leading or trailing `and` would become
/// a separator.
fn has_bare_and(text: &str) -> bool {
    let mut depth = 0_usize;
    text.split(|c: char| {
        match c {
            '{' => depth += 1,
            '}' => depth = depth.saturating_sub(1),
            _ => {}
        }
        depth == 0 && c.is_ascii_whitespace()
    })
    .any(|word| word.eq_ignore_ascii_case("and"))
}

/// An ordered list of persons, possibly truncated by `and others`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NameList {
    names: Vec<Person>,
    truncated: bool,
}

impl NameList {
    pub fn new(names: Vec<Person>, truncated: bool) -> Self {
        Self { names, truncated }
    }

    pub fn names(&self) -> &[Person] {
        &self.names
    }

    /// Whether the list ends in `others`.
    pub fn is_truncated(&self) -> bool {
        self.truncated
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn family(name: &str) -> Result<Person, ModelError> {
        Person::personal(name, None, None, None)
    }

    #[test]
    fn blank_names_and_others_are_rejected() {
        assert_eq!(family(" "), Err(ModelError::EmptyName));
        assert_eq!(Person::literal(""), Err(ModelError::EmptyName));
        assert_eq!(family("others"), Err(ModelError::OthersIsNotAPerson));
        assert_eq!(
            Person::literal("others"),
            Err(ModelError::OthersIsNotAPerson)
        );
    }

    #[test]
    fn personal_parts_hold_no_bare_separator() {
        assert!(family("Barnes and Noble").is_err());
        assert!(family("Barnes AND\tNoble").is_err());
        assert!(Person::personal("Doe", Some("J. and K.".into()), None, None).is_err());
        assert!(family("{Barnes and Noble}").is_ok());
        assert!(family("Anderson").is_ok());
        assert!(family("Brand andersen").is_ok());
    }

    #[test]
    fn leading_and_trailing_separators_are_rejected() {
        for part in ["J. and", "and J.", "Barnes AND", "and", " and ", "{J.} and"] {
            assert_eq!(
                Person::personal("Doe", Some(part.into()), None, None),
                Err(ModelError::NameSeparator(part.into())),
            );
            assert!(family(part).is_err(), "{part:?}");
        }
        for part in ["{J. and}", "{and} J.", "{and}", "Andy", "Ferdinand"] {
            assert!(family(part).is_ok(), "{part:?}");
        }
    }

    #[test]
    fn literal_keeps_and() {
        for name in ["Barnes and Noble", "Barnes and", "and Noble"] {
            let person = Person::literal(name).unwrap();
            assert!(matches!(person, Person::Literal(n) if n.as_str() == name));
        }
    }
}
