//! Checking a bibliography.
//! Nothing is changed.
//!
//! [`validate()`](validate()) returns a list of [`Diagnostic`]s, such as repeated keys, braces that do not balance, or a `crossref` that names no entry.
//! Those of severity [`Error`](crate::Severity::Error) are the ones that make a file invalid.
//! It checks a bibliography that has been read: problems of the file text itself are reported by [`parse`](crate::parse).

use std::collections::{HashMap, HashSet};

use super::shared::{buildInfo, referenceFields, getReferences, buildWarning};
use crate::model::Expansion;
use crate::{Bibliography, Diagnostic, Entry, FieldValue, KnownType, Scheme, Severity};


// --------------------------------------------------------------------------------------------- //
//                                           validation                                          //
// --------------------------------------------------------------------------------------------- //


/// Reports what is wrong or doubtful.
/// Errors are what BibTeX cannot process or what makes a key ambiguous: repeated keys, missing or cyclic cross-references, and undefined macros.
/// Everything else is a warning.
///
/// The checks cover repeated keys, undefined macros, unbalanced braces, `crossref` and `xdata` parents, required fields of standard types, dates, and identifiers.
/// An entry of a type that is not standard gets an information message.
///
/// # Inputs
/// - `bibliography`: bibliography to check.
///   It is not changed.
///
/// # Output
/// Returns the diagnostics: first the key collisions and the undefined macros of preambles and `@string` definitions, then those of each entry in turn.
pub fn validate(bibliography: &Bibliography) -> Vec<Diagnostic> {
	let entries = bibliography.getEntries();
	let mut diagnostics: Vec<Diagnostic> = bibliography
		.findCollisions()
		.into_iter()
		.map(|d| {
			if d.getCode() == "model.duplicateKey" {
				let entry = d.getEntry().unwrap_or_default().to_owned();
				Diagnostic::new("model.duplicateKey", Severity::Error, d.getMessage()).attachEntry(entry)
			} else {
				d
			}
		})
		.collect();
	let mut keys: HashMap<String, Vec<usize>> = HashMap::new();
	for (i, entry) in entries.iter().enumerate() {
		let key = entry.getKey().getStr().to_lowercase();
		keys.entry(key).or_default().push(i);
	}

	let mut total = Expansion::default();
	let mut unresolved = |value: &FieldValue| -> Option<Diagnostic> {
		if ! matches!(value, FieldValue::Expression(_)) {
			return None;
		}
		let error = bibliography.resolveWithin(value, &mut total).err()?;
		return Some(error.into());
	};
	let definitions = bibliography.getStrings().iter().map(|d| d.getValue());
	diagnostics.extend(bibliography.getPreambles().iter().chain(definitions).filter_map(&mut unresolved));

	let mut referencesTotal = Expansion::default();
	for (i, entry) in entries.iter().enumerate() {
		let key = entry.getKey().getStr();
		for (name, value) in entry.getFields().iter() {
			if let Some(d) = unresolved(value) {
				diagnostics.push(d.attachEntry(key).attachField(name));
			}
			if value.getTextValue().is_some_and(|t| ! _isBalanced(t)) {
				let message = "the braces do not balance";
				diagnostics.push(buildWarning("validate.unbalancedBraces", message).attachEntry(key).attachField(name));
			}
		}

		for field in referenceFields {
			for parent in getReferences(bibliography, entry, field, &mut referencesTotal) {
				let found = keys.get(&parent.to_lowercase()).map(Vec::as_slice);
				let report = match found {
					None => Some(("validate.missingParent", Severity::Error, format!("no entry has the key {parent:?}"))),
					Some([p]) if *p < i && field == "crossref" => Some(("validate.parentBeforeChild", Severity::Warning, format!("{parent:?} stands above: classic BibTeX needs it below"))),
					Some([_]) => None,
					Some(several) => Some(("validate.ambiguousParent", Severity::Error, format!("{parent:?} names {}", _describePositions(several)))),
				};
				if let Some((code, severity, message)) = report {
					diagnostics.push(Diagnostic::new(code, severity, message).attachEntry(key).attachField(field));
				}
			}
		}

		// The entry and its chain of `crossref` parents, from which fields are inherited.
		let mut chain = vec![i];
		let mut visited = HashSet::from([i]);
		let mut current = entry;
		while let Some(parent) = getReferences(bibliography, current, "crossref", &mut referencesTotal).first().and_then(|k| keys.get(&k.to_lowercase())).and_then(|positions| positions.first().copied()) {
			if ! visited.insert(parent) {
				if parent == i {
					let message = "the cross-references form a cycle";
					diagnostics.push(Diagnostic::new("validate.crossrefCycle", Severity::Error, message).attachEntry(key));
				}
				break;
			}
			chain.push(parent);
			current = &entries[parent];
		}
		match entry.getEntryType().getKnown() {
			Some(kind) => {
				for group in _getRequiredFields(kind) {
					let present = chain.iter().any(|&j| group.iter().any(|name| entries[j].get(name).is_some()));
					if ! present {
						let message = format!("required field {} is absent", group.join(" or "));
						diagnostics.push(buildWarning("validate.missingField", message).attachEntry(key));
					}
				}
			}
			None => diagnostics.push(buildInfo("validate.customType", format!("{:?} is not a standard type", entry.getEntryType().getStr())).attachEntry(key)),
		}
		_checkDates(entry, &mut diagnostics);
		_checkIdentifiers(entry, &mut diagnostics);
	}
	return diagnostics;
}


/// The required fields of the standard BibTeX styles.
/// Each group is met by any of its names; the biblatex names `date`, `journaltitle`, and `institution` count too.
///
/// # Inputs
/// - `kind`: the standard entry type.
///
/// # Output
/// Returns one slice of names for each requirement of `kind`.
/// Empty for `misc`.
fn _getRequiredFields(kind: KnownType) -> &'static [&'static [&'static str]] {
	const authorFields: &[&str] = &["author"];
	const eitherFields: &[&str] = &["author", "editor"];
	const titleFields: &[&str] = &["title"];
	const yearFields: &[&str] = &["year", "date"];
	const publisherFields: &[&str] = &["publisher"];
	const bookTitleFields: &[&str] = &["booktitle"];
	const schoolFields: &[&str] = &["school", "institution"];
	return match kind {
		KnownType::Article => &[authorFields, titleFields, &["journal", "journaltitle"], yearFields],
		KnownType::Book => &[eitherFields, titleFields, publisherFields, yearFields],
		KnownType::Booklet | KnownType::Manual => &[titleFields],
		KnownType::Conference | KnownType::Inproceedings => &[authorFields, titleFields, bookTitleFields, yearFields],
		KnownType::Inbook => &[eitherFields, titleFields, &["chapter", "pages"], publisherFields, yearFields],
		KnownType::Incollection => &[authorFields, titleFields, bookTitleFields, publisherFields, yearFields],
		KnownType::Mastersthesis | KnownType::Phdthesis => &[authorFields, titleFields, schoolFields, yearFields],
		KnownType::Misc => &[],
		KnownType::Proceedings => &[titleFields, yearFields],
		KnownType::Techreport => &[authorFields, titleFields, &["institution"], yearFields],
		KnownType::Unpublished => &[authorFields, titleFields, &["note"]],
	};
}


/// Whether the braces of `text` balance.
///
/// # Inputs
/// - `text`: the text to check.
///
/// # Output
/// Returns `true` when no `}` closes a `{` that is not open, and every `{` is closed by the end.
fn _isBalanced(text: &str) -> bool {
	return text.chars().try_fold(0_usize, |depth, c| match c {
		'{' => Some(depth + 1),
		'}' => depth.checked_sub(1),
		_ => Some(depth),
	}) == Some(0);
}


/// The first few of `several` positions, and how many there are: every child of a repeated key would otherwise list them all.
///
/// # Inputs
/// - `several`: positions of the entries that share a key.
///
/// # Output
/// Returns the positions in full when there are at most four, or else their count with the first four.
fn _describePositions(several: &[usize]) -> String {
	const shownLimit: usize = 4;
	return if several.len() <= shownLimit { format!("the entries at positions {several:?}") } else { format!("{} entries, the first at positions {:?}", several.len(), &several[..shownLimit]) };
}


/// Adds a warning when the `date` or `year` of `entry` cannot be read, or when `year` conflicts with `date`.
///
/// `date` is used when present, and `year` otherwise.
///
/// # Inputs
/// - `entry`: the entry to check.
/// - `diagnostics`: receives a warning for each doubtful date.
fn _checkDates(entry: &Entry, diagnostics: &mut Vec<Diagnostic>) {
	let text = |name| entry.get(name).and_then(FieldValue::getTextValue);
	let key = entry.getKey().getStr();
	let Some(field) = ["date", "year"].into_iter().find(|f| entry.get(f).is_some()) else {
		return;
	};
	match entry.getDate() {
		None if text(field).is_some() => {
			let message = format!("{:?} is not read as a date", text(field).unwrap_or(""));
			diagnostics.push(buildWarning("validate.unreadableDate", message).attachEntry(key).attachField(field));
		}
		Some(date) if field == "date" => {
			if let Some(year) = text("year")
				&& year.trim().parse() != Ok(date.getYear())
			{
				let message = format!("`year` {year:?} conflicts with `date`");
				diagnostics.push(buildWarning("validate.dateConflict", message).attachEntry(key));
			}
		}
		_ => {}
	}
}


/// Adds a warning for each identifier of `entry` that is malformed.
///
/// DOIs must have the form `10.prefix/suffix`. arXiv identifiers are only checked when the entry has `archiveprefix` or `eprinttype`.
/// ISBNs and ISSNs are checked for their form and check digit.
/// Several ISBNs or ISSNs separated by commas or semicolons are each checked.
///
/// # Inputs
/// - `entry`: the entry to check.
/// - `diagnostics`: receives a warning for each malformed identifier.
fn _checkIdentifiers(entry: &Entry, diagnostics: &mut Vec<Diagnostic>) {
	let arxiv = entry.get("archiveprefix").is_some() || entry.get("eprinttype").is_some();
	for identifier in entry.identifiers() {
		let value = identifier.getValue();
		let bare = |v: &str| -> String { v.chars().filter(|&c| c != '-' && c != ' ').collect() };
		let several = || value.split([',', ';']).map(str::trim).filter(|v| ! v.is_empty());
		let (code, field, ok) = match identifier.getScheme() {
			Scheme::Doi => {
				let doi = identifier.getNormalised();
				let ok = doi.strip_prefix("10.").is_some_and(|rest| rest.split_once('/').is_some_and(|(a, b)| ! a.is_empty() && ! b.is_empty())) && ! doi.contains(char::is_whitespace);
				("validate.invalidDoi", "doi", ok)
			}
			Scheme::Arxiv if arxiv => ("validate.invalidArxiv", "eprint", _isArxiv(value)),
			Scheme::Isbn => ("validate.invalidIsbn", "isbn", several().all(|v| _hasValidChecksum(&bare(v), false))),
			Scheme::Issn => ("validate.invalidIssn", "issn", several().all(|v| _hasValidChecksum(&bare(v), true))),
			_ => continue,
		};
		if ! ok {
			let message = format!("{value:?} does not have the form or check digit expected");
			diagnostics.push(buildWarning(code, message).attachEntry(entry.getKey().getStr()).attachField(field));
		}
	}
}


/// Whether the check digit of an ISBN-10, ISBN-13, or ISSN is right.
///
/// An `X` is read as 10, and is only allowed as the last character of an ISBN-10 or an ISSN.
///
/// # Inputs
/// - `code`: the number, without hyphens or spaces.
/// - `issn`: `true` for an ISSN, `false` for an ISBN.
///
/// # Output
/// Returns `true` when the code has eight digits (ISSN) or ten or thirteen digits (ISBN) and the check digit is right.
/// Returns `false` for any other length or character.
fn _hasValidChecksum(code: &str, issn: bool) -> bool {
	let digits: Option<Vec<u32>> = code
		.chars()
		.enumerate()
		.map(|(i, c)| match c {
			'X' | 'x' if i + 1 == code.len() && code.len() != 13 => Some(10),
			_ => c.to_digit(10),
		})
		.collect();
	let Some(digits) = digits else { return false };
	let weighted = |length: u32| -> bool {
		let sum: u32 = (1 ..= length).rev().zip(&digits).map(|(w, d)| w * d).sum();
		return sum % 11 == 0;
	};
	return match (digits.len(), issn) {
		(8, true) => weighted(8),
		(10, false) => weighted(10),
		(13, false) => {
			let sum: u32 = digits.iter().enumerate().map(|(i, d)| if i % 2 == 0 { *d } else { 3 * d }).sum();
			sum % 10 == 0
		}
		_ => false,
	};
}


/// Whether an identifier has the form of an arXiv identifier.
///
/// A leading `arXiv:` and a version suffix such as `v2` are ignored.
/// A new identifier is `YYMM.NNNN` or `YYMM.NNNNN`, and an old one is `archive/NNNNNNN`.
///
/// # Inputs
/// - `id`: the identifier as written.
///
/// # Output
/// Returns `true` when the identifier has one of those forms.
fn _isArxiv(id: &str) -> bool {
	let id = id.strip_prefix("arXiv:").unwrap_or(id);
	let id = match id.rsplit_once('v') {
		Some((head, v)) if ! v.is_empty() && v.bytes().all(|b| b.is_ascii_digit()) => head,
		_ => id,
	};
	let digits = |s: &str| ! s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
	return if let Some((archive, number)) = id.split_once('/') { ! archive.is_empty() && number.len() == 7 && digits(number) } else { id.split_once('.').is_some_and(|(month, number)| month.len() == 4 && digits(month) && (4 ..= 5).contains(&number.len()) && digits(number)) };
}


// --------------------------------------------------------------------------------------------- //
