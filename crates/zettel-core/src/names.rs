//! Names: splitting a list of authors into persons, and each name into its parts (docs/design/model.md section 3.3).
//!
//! BibTeX writes several authors in one field, separated by `and`, and accepts each name in more than one order (`Paul Finsler` or `Finsler, Paul`).
//! This module reads them as BibTeX does, into family name, given name, prefix (such as "von"), and suffix (such as "Jr").
//!
//! The readers call it for you, so you need it only for names that come from elsewhere.
//!
//! - [`parseNameList`]: a whole field, giving a [`NameList`]. Start here.
//! - [`splitNames`] and [`parseName`]: the two steps separately.
//! - [`formatName`] and [`spellName`]: the way back, from a [`Person`] to text.
//!
//! # Collaborations
//!
//! A name without a comma is kept whole, as a literal name, if it is that of a collaboration:
//!
//! - it has the word "collaboration" or "consortium", or a plural of them;
//! - it ends in "team", "experiment", "project", or "group", after at least one other word;
//! - the whole of it, ignoring case, hyphens, and a leading "The", is a collaboration that this crate knows, such as "Telescope Array" or "Fermi-LAT".
//!
//! A known name is never matched by its start, so that `Virgo Smith` is a person, and bare `Pierre Auger` is the physicist.
//! A name with a comma is read as a person, unless each of its pieces names a collaboration as below, and so is one whose words are joined by `{ }`.
//!
//! In the collaboration fields, a name is never that of a person: the whole of it is kept, as a literal name.
//! Such a field lists several of them with `and` or with commas, as in `LIGO Scientific, Virgo`.
//! Neither separates inside braces or parentheses.
//!
//! Collaborations may share a plural noun, as in `ATLAS, CMS, and LHCb Collaborations`.
//! [`parseNameList`] then gives each its own name, such as `ATLAS Collaboration`, and drops a leading "the", "for the", or "on behalf of".
//! This applies to `Collaborations` and `Consortia`, to the names just before the one that has the noun, and only as far as each of them is recognisably a collaboration:
//! it is recognised as above (bare `Pierre Auger` included), starts with "the", or is an acronym such as `CMS` or `LHCb`; in a collaboration field, any single word will do.
//! So `John Smith and CMS Collaborations` is left as it is, and so is a name in braces.
//!
//! Collaborations may also be separated by commas, as in `A Collaboration, the B Collaboration, and the C Collaboration`.
//! A part of a list is read so only if every piece has the word "collaboration" or "consortium", or one of the endings above, so that `Family, Given` never is.
//! Wherever two or more such collaborations follow one another, each loses a leading "the", "for the", or "on behalf of"; one on its own keeps it.
//! The capitals of a name are never changed; only the recognition ignores them.
//!
//! Parts keep their TeX spelling and braces: turning TeX into letters is the business of the readers.
//!
//! # Differences from BibTeX
//!
//! A space that TeX swallows does not end a word, as in `Garc\'\i a` or `Fran\c cois`, where BibTeX would split the name.
//! The case of an accented letter outside braces, as in `\v{S}`, is that of the letter, not of the command.

use std::borrow::Cow;

use crate::collaborations::{getSingularNoun, isAcronym, isCollaborationName, isKnownName, isNamedByItsWords};
use crate::{ModelError, NameList, Person, PersonalName, Severity};


// --------------------------------------------------------------------------------------------- //
//                                       errors and options                                      //
// --------------------------------------------------------------------------------------------- //


/// Why a string is not one name.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum NameError {
	/// The name has more than two commas.
	#[error("a name has at most two commas")]
	TooManyCommas,
	/// The parts do not make a valid name.
	#[error(transparent)]
	Model(#[from] ModelError),
}


// --------------------------------------------------------------------------------------------- //
//
/// How [`parseNameList`] treats what it reads.
///
/// With `permissive`, a name that cannot be parsed is kept as a literal name instead of failing.
/// With `warnAmbiguous`, a name for which [`isAmbiguous`] holds is reported as `name.ambiguous`.
/// This suits JSON and YAML strings; in BibTeX, `First von Last` is an ordinary form.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct NameOptions {
	pub permissive: bool,
	pub warnAmbiguous: bool,
}


// --------------------------------------------------------------------------------------------- //
//                                           name lists                                          //
// --------------------------------------------------------------------------------------------- //


/// Reads the value of the name field `field`, with names separated by `and`.
/// Collaborations that share a plural noun are given one name each (see [the module](self)).
///
/// Every problem is passed to `report` as severity, diagnostic code, and message.
///
/// # Inputs
/// - `field`: name of the field being read.
///   In a collaboration field, a name without a comma is kept whole (see [`isCollaborationField`]).
/// - `line`: text of the field.
///   A blank text gives an empty list.
/// - `options`: how problems and ambiguous names are treated (see [`NameOptions`]).
/// - `report`: receives each problem as severity, diagnostic code, and message.
///
/// # Output
/// Returns `Some` with the names read, in order.
/// `None` means that a name could not be read.
/// `name.othersNotLast` is reported as an error, but the list is still returned.
pub fn parseNameList(field: &str, line: &str, options: NameOptions, mut report: impl FnMut(Severity, &'static str, String)) -> Option<NameList> {
	let mut names = NameListBuilder::default();
	if ! line.trim().is_empty() {
		for part in splitNameList(field, line) {
			names.read(field, &part, options, &mut report)?;
		}
	}
	return Some(names.finish());
}


// --------------------------------------------------------------------------------------------- //
//
/// Removes the commas and white space that end `name`, which BibTeX drops.
///
/// # Inputs
/// - `name`: one name of a BibTeX name list.
///
/// # Output
/// Returns the part of `name` before those trailing commas and white space.
pub(crate) fn trimTrailingCommas(name: &str) -> &str {
	return name.trim_end_matches(|c: char| c == ',' || c.is_whitespace());
}


// --------------------------------------------------------------------------------------------- //
//
/// [`parseNameList`] for BibTeX input: as BibTeX does, it drops the commas that end a name, with a warning.
///
/// # Inputs
/// - `field`: name of the field being read, as in [`parseNameList`].
/// - `line`: text of the field.
/// - `options`: how problems and ambiguous names are treated (see [`NameOptions`]).
/// - `report`: receives each problem as severity, diagnostic code, and message.
///
/// # Output
/// Returns `Some` with the names read, in order.
/// `None` means that a name could not be read.
/// `name.othersNotLast` is reported as an error, but the list is still returned.
pub(crate) fn parseBibtexNameList(field: &str, line: &str, options: NameOptions, mut report: impl FnMut(Severity, &'static str, String)) -> Option<NameList> {
	let mut names = NameListBuilder::default();
	if ! line.trim().is_empty() {
		for part in splitNameList(field, line) {
			let part: &str = &part;
			let name = trimTrailingCommas(part);
			if name != part {
				let message = format!("{part:?} ends in a comma, which is dropped");
				report(Severity::Warning, "name.trailingComma", message);
			}
			names.read(field, name, options, &mut report)?;
		}
	}
	return Some(names.finish());
}


// --------------------------------------------------------------------------------------------- //
//                                   shared collaboration nouns                                  //
// --------------------------------------------------------------------------------------------- //


/// Splits a name list as [`splitNames`] does, and gives each collaboration its own name (see [the module](self)).
/// That is so for those that share a plural noun, and for those separated by commas.
///
/// # Inputs
/// - `field`: name of the field; in a collaboration field, a single word counts as a collaboration.
/// - `line`: text of the field.
///
/// # Output
/// Returns the names, in order: slices of `line`, except where a shared noun is given out.
/// Their capitals are those of `line`.
pub(crate) fn splitNameList<'a>(field: &str, line: &'a str) -> Vec<Cow<'a, str>> {
	let takesSingleWords = isCollaborationField(field);
	let mut names: Vec<Cow<'a, str>> = Vec::new();
	let parts = if takesSingleWords { _splitCollaborationField(line) } else { splitNames(line) };
	for (i, &part) in parts.iter().enumerate() {
		if let Some((first, shared)) = _shareNoun(&names, part, takesSingleWords) {
			names.truncate(first);
			names.extend(shared.into_iter().map(Cow::Owned));
		} else if let Some(listed) = _splitCollaborationList(part) {
			names.extend(listed.into_iter().map(Cow::Borrowed));
		} else {
			// The comma of `A Collaboration, and B Collaboration` separates, and is not part of a name.
			let bare = trimTrailingCommas(part);
			let isInSeries = bare != part && _isSelfNamed(bare) && parts.get(i + 1).is_some_and(|next| _isSelfNamed(next));
			names.push(Cow::Borrowed(if isInSeries { bare } else { part }));
		}
	}
	_dropIntroductionsInPlace(&mut names);
	return names;
}


/// The names of a collaboration field: split at `and` as [`splitNames`] does, and at commas, but neither inside braces nor parentheses.
/// Unmatched parentheses are ordinary characters.
///
/// # Inputs
/// - `line`: text of the field.
///
/// # Output
/// Returns the names, in order, as trimmed slices of `line`.
/// The empty pieces that commas leave are dropped; an empty name between two `and` stays.
fn _splitCollaborationField(line: &str) -> Vec<&str> {
	// Parentheses are hidden only if they pair up outside braces.
	let mut open = 0_usize;
	let isBalanced = iterateTopLevel(line).all(|(_, c)| {
		match c {
			'(' => open += 1,
			')' if open == 0 => return false,
			')' => open -= 1,
			_ => {}
		}
		return true;
	}) && open == 0;
	let mut parentheses = 0_usize;
	let mut hidden = Vec::new();
	for (i, c) in iterateTopLevel(line).filter(|_| isBalanced) {
		match c {
			'(' => parentheses += 1,
			')' => parentheses -= 1,
			_ if parentheses > 0 => hidden.push(i),
			_ => {}
		}
	}

	let isHidden = |i: usize| hidden.binary_search(&i).is_ok();
	let offset = |part: &str| part.as_ptr() as usize - line.as_ptr() as usize;
	let mut names = Vec::new();
	let mut start = 0;
	let parts = splitNames(line);
	for (k, part) in parts.iter().enumerate() {
		// A separating `and` inside parentheses is taken back.
		if k + 1 < parts.len() && isHidden(offset(part) + part.len()) {
			continue;
		}
		let joined = line[start .. offset(part) + part.len()].trim();
		start = parts.get(k + 1).map_or(line.len(), |&next| offset(next));
		let base = offset(joined);
		let mut from = 0;
		let commas = iterateTopLevel(joined).filter(|&(i, c)| c == ',' && ! isHidden(base + i));
		let count = names.len();
		for (i, _) in commas.chain([(joined.len(), ',')]) {
			let piece = joined[from .. i].trim();
			if ! piece.is_empty() {
				names.push(piece);
			}
			from = i + 1;
		}
		if names.len() == count {
			names.push("");
		}
	}
	return names;
}


/// Whether the words of a name say that it is a collaboration.
///
/// # Inputs
/// - `name`: one name.
///
/// # Output
/// Returns `false` for a name with a comma, or whose words are joined by `{ }`.
fn _isSelfNamed(name: &str) -> bool {
	return ! hasComma(name) && _unjoin(name) == name && isNamedByItsWords(name);
}


/// Drops "the", "for the", or "on behalf of" from each of the collaborations that follow one another, as where a plural noun is shared.
/// A collaboration on its own, and a name in braces, stay as written.
///
/// # Inputs
/// - `names`: the names of a list, changed in place.
fn _dropIntroductionsInPlace(names: &mut [Cow<'_, str>]) {
	if names.iter().all(|name| _stripIntroduction(name) == name) {
		return;
	}
	let isCollaboration: Vec<bool> = names.iter().map(|name| _isSelfNamed(name)).collect();
	for (i, name) in names.iter_mut().enumerate() {
		let hasNeighbour = (i > 0 && isCollaboration[i - 1]) || isCollaboration.get(i + 1) == Some(&true);
		if ! isCollaboration[i] || ! hasNeighbour || getBracedContent(name).is_some() {
			continue;
		}
		let start = name.len() - _stripIntroduction(name).len();
		match name {
			Cow::Borrowed(text) => *text = &text[start ..],
			Cow::Owned(text) => {
				text.drain(.. start);
			}
		}
	}
}


/// The collaborations of a part that separates them by commas, as in `A Collaboration, B Collaboration`.
/// It is one only if every piece says by its words that it is a collaboration, so that `Family, Given` never is.
///
/// # Inputs
/// - `part`: one part of a name list.
///
/// # Output
/// Returns the two or more pieces, or `None`.
fn _splitCollaborationList(part: &str) -> Option<Vec<&str>> {
	let pieces = _splitAtCommas(part);
	let isList = getBracedContent(part).is_none() && pieces.len() > 1 && pieces.iter().all(|piece| _isSelfNamed(piece));
	return isList.then_some(pieces);
}


/// Gives the plural noun of `part` to the collaborations that share it: those listed in `part` before commas, and those that end `names`.
///
/// # Inputs
/// - `names`: the names before `part`.
/// - `part`: one part of a name list.
/// - `takesSingleWords`: whether a single word counts as a collaboration.
///
/// # Output
/// Returns the position in `names` of the first name replaced, and the names that replace it, those after it, and `part`.
/// Returns `None` if `part` has no plural noun, or nothing shares it.
fn _shareNoun(names: &[Cow<'_, str>], part: &str, takesSingleWords: bool) -> Option<(usize, Vec<String>)> {
	let mut listed = _splitAtCommas(part);
	let (stem, noun) = _readSharedNoun(listed.pop()?)?;
	// Before a comma, the word may be a family or a given name, so it must be recognised.
	if ! listed.iter().all(|piece| _isListedCollaboration(piece, false)) {
		return None;
	}

	let isShared = |name: &Cow<'_, str>| {
		let pieces = _splitAtCommas(name);
		return ! pieces.is_empty() && pieces.iter().all(|piece| _isListedCollaboration(piece, takesSingleWords && ! hasComma(name)));
	};
	let first = names.iter().rposition(|name| ! isShared(name)).map_or(0, |i| i + 1);
	if first == names.len() && listed.is_empty() {
		return None;
	}

	let preceding = names[first ..].iter().flat_map(|name| _splitAtCommas(name)).chain(listed);
	let mut shared: Vec<String> = preceding.map(|piece| _nameAlone(piece, &noun)).collect();
	shared.push(format!("{stem} {noun}"));
	return Some((first, shared));
}


/// The pieces of `text` between the commas outside braces, trimmed, without the empty ones.
///
/// # Inputs
/// - `text`: one part of a name list.
///
/// # Output
/// Returns the pieces; a name wholly in braces is one piece.
fn _splitAtCommas(text: &str) -> Vec<&str> {
	let mut pieces = Vec::new();
	let mut start = 0;
	for (i, _) in iterateTopLevel(text).filter(|&(_, c)| c == ',') {
		pieces.push(&text[start .. i]);
		start = i + 1;
	}
	pieces.push(&text[start ..]);
	return pieces.into_iter().map(str::trim).filter(|piece| ! piece.is_empty()).collect();
}


/// Reads a name that ends in a plural noun, such as `the CMS Collaborations`.
///
/// # Inputs
/// - `name`: one name, without a comma.
///
/// # Output
/// Returns the text before the noun, without an introduction such as "the", and the singular noun.
/// Returns `None` for a name in braces, or one without both.
fn _readSharedNoun(name: &str) -> Option<(&str, String)> {
	if getBracedContent(name).is_some() {
		return None;
	}
	let name = _stripIntroduction(name);
	let words = splitWords(name);
	let [.., (_, end), (start, last)] = words[..] else {
		return None;
	};
	let noun = getSingularNoun(name[start .. last].trim_end_matches(['.', ';', ':']))?;
	return Some((&name[.. end], noun));
}


/// The name without a leading "the", "for the", "on behalf of", or "on behalf of the", in any case.
///
/// # Inputs
/// - `name`: one name.
///
/// # Output
/// Returns the rest of `name`, or `name` if it has no such introduction or nothing follows it.
fn _stripIntroduction(name: &str) -> &str {
	const introductions: [&[&str]; 4] = [&["on", "behalf", "of", "the"], &["on", "behalf", "of"], &["for", "the"], &["the"]];
	let words = splitWords(name);
	for introduction in introductions {
		let n = introduction.len();
		if words.len() > n && words.iter().zip(introduction).all(|(&(a, b), word)| name[a .. b].eq_ignore_ascii_case(word)) {
			return &name[words[n].0 ..];
		}
	}
	return name;
}


/// Whether a name that shares a plural noun is recognisably a collaboration.
///
/// # Inputs
/// - `name`: one name, without a comma.
/// - `takesSingleWords`: whether a single word counts as a collaboration.
///
/// # Output
/// Returns `false` for a name in braces, which is left as written.
fn _isListedCollaboration(name: &str, takesSingleWords: bool) -> bool {
	if getBracedContent(name).is_some() || _unjoin(name) != name || name == "others" {
		return false;
	}
	let isIntroduced = _stripIntroduction(name) != name;
	let isOneWord = splitWords(name).len() == 1;
	return isIntroduced || isCollaborationName(name) || isKnownName(name) || (isOneWord && (takesSingleWords || isAcronym(name)));
}


/// The name of one collaboration of those that share `noun`.
/// A name that already says what it is keeps its words.
///
/// # Inputs
/// - `name`: a name for which [`_isListedCollaboration`] holds.
/// - `noun`: the singular noun.
///
/// # Output
/// Returns the name without its introduction, followed by `noun` where it lacks one.
fn _nameAlone(name: &str, noun: &str) -> String {
	if let Some((stem, own)) = _readSharedNoun(name) {
		return format!("{stem} {own}");
	}
	let name = _stripIntroduction(name);
	return if isNamedByItsWords(name) { name.to_owned() } else { format!("{name} {noun}") };
}


// --------------------------------------------------------------------------------------------- //
//
/// Braces the names that `names` joined by `and` would otherwise change: those with a plural noun, a list of collaborations, or a leading "the".
///
/// # Inputs
/// - `field`: name of the field.
/// - `names`: the spellings of the names of one list, changed in place.
pub(crate) fn protectCollaborationsInPlace(field: &str, names: &mut [String]) {
	let line = names.join(" and ");
	if splitNameList(field, &line).iter().eq(splitNames(&line).iter()) {
		return;
	}
	let isChangeable = |name: &str| _readSharedNoun(name).is_some() || _splitCollaborationList(name).is_some() || (_isSelfNamed(name) && _stripIntroduction(name) != name);
	for name in names.iter_mut().filter(|name| isChangeable(name)) {
		*name = format!("{{{name}}}");
	}
}


// --------------------------------------------------------------------------------------------- //
//
/// A name list under construction.
///
/// `people` holds the persons read so far, in order, and `truncated` is set once `others` has been read.
#[derive(Default)]
pub(crate) struct NameListBuilder {
	people: Vec<Person>,
	truncated: bool,
}


impl NameListBuilder {
	/// Appends a person to the list, reporting an error if the list is already truncated.
	///
	/// # Inputs
	/// - `person`: the person to append.
	/// - `report`: receives any problem as severity, diagnostic code, and message.
	pub(crate) fn push(&mut self, person: Person, report: &mut impl FnMut(Severity, &'static str, String)) {
		self.checkOpen(report);
		self.people.push(person);
	}

	/// Marks the list as truncated by `and others`, reporting an error if it already is.
	///
	/// # Inputs
	/// - `report`: receives any problem as severity, diagnostic code, and message.
	pub(crate) fn markTruncated(&mut self, report: &mut impl FnMut(Severity, &'static str, String)) {
		self.checkOpen(report);
		self.truncated = true;
	}

	/// Reports `name.othersNotLast` if the list is already truncated by `others`.
	///
	/// # Inputs
	/// - `report`: receives the error as severity, diagnostic code, and message.
	fn checkOpen(&self, report: &mut impl FnMut(Severity, &'static str, String)) {
		if self.truncated {
			let message = "`others` must be the last name".to_owned();
			report(Severity::Error, "name.othersNotLast", message);
		}
	}

	/// Reads one item of a name array.
	/// It is one name even if it holds `and`, which then makes it a literal name.
	///
	/// An item that holds a bare `and`, or a list of collaborations separated by commas, is kept as a literal name, with a warning.
	///
	/// # Inputs
	/// - `field`: name of the field being read.
	/// - `text`: the item, which is trimmed first.
	/// - `options`: how problems and ambiguous names are treated (see [`NameOptions`]).
	/// - `report`: receives each problem as severity, diagnostic code, and message.
	///
	/// # Output
	/// Returns `Some(())` when the item was stored, or `None` when an error was reported and nothing was stored.
	pub(crate) fn readItem(&mut self, field: &str, text: &str, options: NameOptions, report: &mut impl FnMut(Severity, &'static str, String)) -> Option<()> {
		let text = text.trim();
		let isCommaList = if isCollaborationField(field) { _splitCollaborationField(&format!(" {text} ")).len() > 1 && ! hasBareAnd(text) } else { _splitCollaborationList(text).is_some() };
		if ! hasBareAnd(text) && ! isCommaList {
			return self.read(field, text, options, report);
		}
		let separator = if hasBareAnd(text) { "`and` outside braces" } else { "several collaborations" };
		report(Severity::Warning, "name.separatorInItem", format!("{text:?} holds {separator}: it is kept as one literal name"));
		return self.pushLiteral(text, report);
	}

	/// Reads one name string of the field `field`.
	///
	/// An empty name is skipped with a warning, and `others` marks the list as truncated.
	/// Otherwise the name is parsed with [`parseName`].
	/// A name that cannot be parsed is an error, unless `permissive` is set, in which case it is kept as a literal name with a warning.
	/// With `warnAmbiguous`, a name for which [`isAmbiguous`] holds also gets a warning.
	///
	/// # Inputs
	/// - `field`: name of the field being read.
	/// - `text`: the name string, which is trimmed first.
	/// - `options`: how problems and ambiguous names are treated (see [`NameOptions`]).
	/// - `report`: receives each problem as severity, diagnostic code, and message.
	///
	/// # Output
	/// Returns `Some(())` when the name was handled, or `None` when an error was reported and the name was not kept.
	pub(crate) fn read(&mut self, field: &str, text: &str, options: NameOptions, report: &mut impl FnMut(Severity, &'static str, String)) -> Option<()> {
		let text = text.trim();
		if text.is_empty() {
			let message = "an empty name is skipped".to_owned();
			report(Severity::Warning, "name.empty", message);
		} else if text == "others" {
			self.markTruncated(report);
		} else {
			if options.warnAmbiguous && isAmbiguous(field, text) {
				report(Severity::Warning, "name.ambiguous", format!("{text:?} has no comma: it is read as `First von Last`"));
			}
			match parseName(text, isCollaborationField(field)) {
				Ok(person) => self.push(person, report),
				Err(error) => {
					let (code, message) = match error {
						NameError::TooManyCommas => ("name.tooManyCommas", format!("{text:?} has more than two commas")),
						NameError::Model(error) => (error.getCode(), format!("{text:?}: {error}")),
					};
					if ! options.permissive {
						report(Severity::Error, code, message);
						return None;
					}
					report(Severity::Warning, code, message + ": kept as a literal name");
					self.pushLiteral(text, report)?;
				}
			}
		}
		return Some(());
	}

	/// Stores `text` as a literal name, reporting an error if it cannot be one.
	///
	/// # Inputs
	/// - `text`: the name text, kept whole.
	/// - `report`: receives any error as severity, diagnostic code, and message.
	///
	/// # Output
	/// Returns `Some(())` when the name was stored, or `None` when an error was reported.
	fn pushLiteral(&mut self, text: &str, report: &mut impl FnMut(Severity, &'static str, String)) -> Option<()> {
		return match Person::buildLiteral(text) {
			Ok(person) => {
				self.push(person, report);
				Some(())
			}
			Err(error) => {
				report(Severity::Error, error.getCode(), error.to_string());
				None
			}
		};
	}

	/// Returns the name list built so far.
	///
	/// # Output
	/// Returns the [`NameList`] of the persons pushed, truncated if `others` was read.
	pub(crate) fn finish(self) -> NameList {
		return NameList::new(self.people, self.truncated);
	}
}


// --------------------------------------------------------------------------------------------- //
//
/// Whether names without a comma in `field` are collaborations, to be kept whole.
///
/// The comparison ignores ASCII case.
/// The collaboration fields are `collaboration` and `collaborationauthor`.
///
/// # Inputs
/// - `field`: name of the field.
///
/// # Output
/// Returns `true` for a collaboration field, and `false` otherwise.
pub fn isCollaborationField(field: &str) -> bool {
	return ["collaboration", "collaborationauthor"].iter().any(|name| field.eq_ignore_ascii_case(name));
}


// --------------------------------------------------------------------------------------------- //
//                                            scanning                                           //
// --------------------------------------------------------------------------------------------- //


/// Byte positions of the characters of `text` outside braces, each paired with its character.
///
/// The braces themselves are not yielded, and an unmatched `}` is ignored.
///
/// # Inputs
/// - `text`: the text to scan.
///
/// # Output
/// Returns an iterator of `(position, character)` pairs, in order.
fn iterateTopLevel(text: &str) -> impl Iterator<Item = (usize, char)> {
	let mut depth = 0_usize;
	return text.char_indices().filter(move |&(_, c)| {
		match c {
			'{' => depth += 1,
			'}' => {
				depth = depth.saturating_sub(1);
				return false;
			}
			_ => {}
		}
		return depth == 0;
	});
}


// --------------------------------------------------------------------------------------------- //
//
/// Splits a name list at the word `and`, in any case, between white space outside braces.
///
/// The parts are trimmed; a part may be empty.
/// A plural noun that several collaborations share stays with the last of them; [`parseNameList`] is what gives it out.
///
/// # Inputs
/// - `line`: text of a name field.
///
/// # Output
/// Returns the parts, in order, as slices of `line`.
pub fn splitNames(line: &str) -> Vec<&str> {
	let bytes = line.as_bytes();
	let mut parts = Vec::new();
	let mut start = 0;
	for (i, c) in iterateTopLevel(line) {
		let isAnd = bytes.get(i + 1 .. i + 4).is_some_and(|w| w.eq_ignore_ascii_case(b"and"));
		let isFollowedBySpace = bytes.get(i + 4).is_some_and(u8::is_ascii_whitespace);
		let separator = i >= start && c.is_ascii_whitespace() && isAnd && isFollowedBySpace;
		if separator {
			parts.push(line[start .. i].trim());
			// The white space after `and` may also open the next separator.
			start = i + 4;
		}
	}
	parts.push(line[start ..].trim());
	return parts;
}


// --------------------------------------------------------------------------------------------- //
//
/// Whether `text` holds the word `and` outside braces, at either end or between words.
///
/// # Inputs
/// - `text`: the text to check.
///
/// # Output
/// Returns `true` when [`splitNames`] splits `text` into more than one part, once it is padded with a space at each end.
fn hasBareAnd(text: &str) -> bool {
	return splitNames(&format!(" {text} ")).len() > 1;
}


// --------------------------------------------------------------------------------------------- //
//
/// Returns the content of a name wholly enclosed in one pair of braces.
/// A lone command group, such as `{\O}`, is a letter and not protection.
///
/// # Inputs
/// - `text`: the name text.
///
/// # Output
/// Returns the content between the braces, or `None` when `text` is not wholly enclosed in one pair of braces, or when that content is a lone command group.
fn getBracedContent(text: &str) -> Option<&str> {
	let inner = text.strip_prefix('{')?.strip_suffix('}')?;
	let mut depth = 0_usize;
	for c in inner.chars() {
		match c {
			'{' => depth += 1,
			'}' => depth = depth.checked_sub(1)?,
			_ => {}
		}
	}
	return (depth == 0 && ! _isLoneCommand(inner)).then_some(inner);
}


/// Whether `inner` is a lone command, that is, a command followed by braced groups with nothing between them, or at most one character, as in `\O`, `\'E`, or `\v{S}`.
///
/// The argument counts as one when it is a single braced group, or at most one character.
///
/// # Inputs
/// - `inner`: the content of a braced group, without its outer braces.
///
/// # Output
/// Returns `true` for a lone command, and `false` otherwise, including when `inner` does not start with a backslash.
fn _isLoneCommand(inner: &str) -> bool {
	let Some(rest) = inner.strip_prefix('\\') else {
		return false;
	};
	let length = match rest.find(|c: char| ! c.is_ascii_alphabetic()) {
		// A command of one character that is not a letter, such as `\'`.
		Some(0) => rest.chars().next().map_or(0, char::len_utf8),
		Some(length) => length,
		None => rest.len(),
	};
	let argument = rest[length ..].trim();
	let group = argument.starts_with('{') && iterateTopLevel(argument).next().is_none() && argument.ends_with('}');
	return group || argument.chars().count() <= 1;
}


// --------------------------------------------------------------------------------------------- //
//
/// Whether `text` has a comma outside braces.
///
/// # Inputs
/// - `text`: the text to check.
///
/// # Output
/// Returns `true` when a comma lies outside braces.
fn hasComma(text: &str) -> bool {
	return iterateTopLevel(text).any(|(_, c)| c == ',');
}


// --------------------------------------------------------------------------------------------- //
//
/// Words separated by white space or ties outside braces, as byte ranges.
///
/// # Inputs
/// - `text`: the text to split.
///
/// # Output
/// Returns the `(start, end)` byte range of each word, in order, with `end` exclusive.
fn splitWords(text: &str) -> Vec<(usize, usize)> {
	let mut words = Vec::new();
	let mut start = 0;
	let separators = iterateTopLevel(text).filter(|&(i, c)| (c == '~' && ! text[.. i].ends_with('\\')) || (c.is_whitespace() && ! _isSwallowed(&text[.. i], &text[i ..])));
	// A sentinel after the text closes the last word.
	for (i, c) in separators.chain([(text.len(), ' ')]) {
		if i > start {
			words.push((start, i));
		}
		start = i + c.len_utf8();
	}
	return words;
}


/// Whether TeX swallows the white space between `before` and `after`, so that it does not end a word.
/// That is so after an accent, whose argument follows, and after a command for a letter that the word goes on with, as in `\i a`.
///
/// # Inputs
/// - `before`: the text up to the white space.
/// - `after`: the text from the white space on.
///
/// # Output
/// Returns `true` if the two sides belong to one word.
fn _isSwallowed(before: &str, after: &str) -> bool {
	const particles: [&str; 14] = ["von", "van", "de", "der", "den", "del", "della", "di", "da", "du", "la", "le", "y", "und"];
	let after = after.trim_start();
	let Some(first) = after.chars().next() else {
		return false;
	};
	let stem = before.trim_end_matches(|c: char| c.is_ascii_alphabetic());
	let command = &before[stem.len() ..];
	if command.is_empty() {
		// A control symbol such as `\'`.
		return first.is_alphabetic() && before.ends_with(['\'', '`', '^', '"', '=', '.']) && before[.. before.len() - 1].ends_with('\\');
	}
	if ! stem.ends_with('\\') {
		return false;
	}
	return match command {
		"b" | "c" | "d" | "H" | "k" | "r" | "t" | "u" | "v" => first.is_alphabetic(),
		"i" | "j" | "o" | "O" | "l" | "L" | "ss" | "ae" | "AE" | "oe" | "OE" | "aa" | "AA" => {
			let next = after.split(|c: char| ! c.is_alphabetic()).next().unwrap_or_default();
			first.is_lowercase() && ! particles.contains(&next)
		}
		_ => false,
	};
}


// --------------------------------------------------------------------------------------------- //
//                                          single names                                         //
// --------------------------------------------------------------------------------------------- //


/// Whether the string of one name in `field` can be split in more than one reasonable way.
///
/// It has several words, no comma, and no braces around it, and it is not recognised as a collaboration (see [the module](self)).
/// A collaboration field keeps names whole, so no name is ambiguous there.
///
/// # Inputs
/// - `field`: name of the field.
/// - `text`: the name text, which is trimmed first.
///
/// # Output
/// Returns `true` when the name is ambiguous in this sense.
pub fn isAmbiguous(field: &str, text: &str) -> bool {
	let text = text.trim();
	return ! isCollaborationField(field) && getBracedContent(text).is_none() && ! hasComma(text) && ! _isUnbracedCollaboration(text) && splitWords(text).len() > 1;
}


/// Whether a name without a comma is kept whole because it names a collaboration.
/// A `{ }` joins the words of one part of a personal name, so a name that has one is not.
///
/// # Inputs
/// - `text`: the name text, without a comma outside braces.
///
/// # Output
/// Returns `true` when the name is to be read as a literal name.
fn _isUnbracedCollaboration(text: &str) -> bool {
	return _unjoin(text) == text && isCollaborationName(text);
}


// --------------------------------------------------------------------------------------------- //
//
/// Reads one name in one of BibTeX's forms, `First von Last`, `von Last, First`, or `von Last, Jr, First`.
/// A name wholly in braces is literal.
/// So is a name without a comma that is recognised as a collaboration (see [the module](self)), and any name at all when `collaboration` is set (see [`isCollaborationField`]).
/// So is a text whose pieces between commas each name a collaboration, such as `A Collaboration, B Collaboration`.
/// A literal name read without braces is kept verbatim.
///
/// Unlike BibTeX, words are not split at hyphens, so that `al-Khwarizmi` stays whole, and a trailing comma is not dropped here: `Van Beethoven,` is a family name of two words, as in the name strings of JSON and YAML.
/// The BibTeX reader drops it first.
/// A part that is an empty group, as in `Ford, III, {}`, is absent, and `{ }` is a space that does not split, as in `Van{ }Beethoven`.
///
/// # Inputs
/// - `text`: the name text, which is trimmed first.
/// - `collaboration`: whether the name is in a collaboration field.
///
/// # Output
/// Returns the [`Person`] read.
///
/// # Errors
/// Returns [`NameError::TooManyCommas`] when there are more than two commas, and [`NameError::Model`] when the parts do not make a valid name, such as a blank family name.
pub fn parseName(text: &str, collaboration: bool) -> Result<Person, NameError> {
	let text = _trimSeparators(text);
	if let Some(inner) = getBracedContent(text) {
		return Person::buildLiteral(inner).map_err(NameError::Model);
	}
	// A list of collaborations is never `Family, Given`; where one name is wanted, it stays whole.
	let isList = _splitCollaborationList(text).is_some();
	if collaboration || isList || (! hasComma(text) && _isUnbracedCollaboration(text)) {
		return Person::buildLiteral(text).map_err(NameError::Model);
	}
	let mut parts = Vec::new();
	let mut start = 0;
	for (i, _) in iterateTopLevel(text).filter(|&(_, c)| c == ',') {
		parts.push(_trimSeparators(&text[start .. i]));
		start = i + 1;
	}
	parts.push(_trimSeparators(&text[start ..]));

	let (given, prefix, family, suffix) = match parts[..] {
		[name] => {
			let words = splitWords(name);
			let span = |from: usize, to: usize| (from < to).then(|| &name[words[from].0 .. words[to - 1].1]);
			let n = words.len();
			let lower = |&(a, b): &(usize, usize)| _isLower(&name[a .. b]);
			let beforeLast = &words[.. n.saturating_sub(1)];
			// The von part runs from the first to the last lower-case word before the last word.
			let (von, last) = match beforeLast.iter().position(lower) {
				Some(first) => {
					let end = beforeLast.iter().rposition(lower).unwrap_or(first);
					(first, end + 1)
				}
				None => (n.saturating_sub(1), n.saturating_sub(1)),
			};
			(span(0, von), span(von, last), span(last, n), None)
		}
		[vonLast, .., given] if parts.len() <= 3 => {
			let words = splitWords(vonLast);
			let span = |from: usize, to: usize| (from < to).then(|| &vonLast[words[from].0 .. words[to - 1].1]);
			let n = words.len();
			let last = words[.. n.saturating_sub(1)].iter().rposition(|&(a, b)| _isLower(&vonLast[a .. b])).map_or(0, |i| i + 1);
			let suffix = (parts.len() == 3).then(|| parts[1]);
			(Some(given), span(0, last), span(last, n), suffix)
		}
		_ => return Err(NameError::TooManyCommas),
	};
	let owned = |part: Option<&str>| part.filter(|p| ! p.is_empty() && *p != "{}").map(_unjoin);
	return Person::buildPersonal(owned(family).unwrap_or_default(), owned(given), owned(prefix), owned(suffix)).map_err(NameError::Model);
}


/// Removes the white space and the ties at both ends of a name or of one of its parts.
/// A tilde after a backslash is the accent command `\~` and is kept.
///
/// # Inputs
/// - `text`: the text to trim.
///
/// # Output
/// Returns the trimmed slice of `text`.
fn _trimSeparators(text: &str) -> &str {
	let mut text = text.trim_start_matches(|c: char| c == '~' || c.is_whitespace());
	loop {
		text = text.trim_end();
		match text.strip_suffix('~') {
			Some(rest) if ! rest.ends_with('\\') => text = rest,
			_ => return text,
		}
	}
}


// --------------------------------------------------------------------------------------------- //
//
/// Whether BibTeX counts the word as lower case, which marks the "von" part: the first letter outside braces decides, or that of a `{\command ...}` group.
///
/// # Inputs
/// - `word`: one word of a name.
///
/// # Output
/// Returns `true` for lower case, and `false` otherwise, including for a word with no letter outside braces.
fn _isLower(word: &str) -> bool {
	let mut depth = 0_usize;
	let chars = word.char_indices();
	for (i, c) in chars {
		match c {
			'{' if depth == 0 && word[i + 1 ..].starts_with('\\') => {
				return _isCommandLower(&word[i + 2 ..]);
			}
			'{' => depth += 1,
			'}' => depth = depth.saturating_sub(1),
			'\\' if depth == 0 => return _isCommandLower(&word[i + 1 ..]),
			_ if depth == 0 && c.is_alphabetic() => return c.is_lowercase(),
			_ => {}
		}
	}
	return false;
}


/// The case of the command that follows a backslash: that of the command if it stands for a letter, else of the first letter before the group closes.
///
/// # Inputs
/// - `group`: the text after the backslash, starting with the command name.
///
/// # Output
/// Returns `true` for lower case, and `false` otherwise.
fn _isCommandLower(group: &str) -> bool {
	let length = group.find(|c: char| ! c.is_ascii_alphabetic()).unwrap_or(group.len());
	let (command, argument) = group.split_at(length);
	// Special letters take the case that their command gives.
	return match command {
		"i" | "j" | "oe" | "ae" | "aa" | "o" | "l" | "ss" => true,
		"OE" | "AE" | "AA" | "O" | "L" => false,
		_ => {
			let mut depth = 1_usize;
			for c in argument.chars() {
				match c {
					'{' => depth += 1,
					'}' => depth -= 1,
					_ if c.is_alphabetic() => return c.is_lowercase(),
					_ => {}
				}
				if depth == 0 {
					break;
				}
			}
			false
		}
	};
}


/// `{ }` outside braces joins the words of one part, for BibTeX as for us: it becomes a space.
///
/// # Inputs
/// - `part`: one part of a name.
///
/// # Output
/// Returns `part` with each `{ }` outside braces replaced by a space.
fn _unjoin(part: &str) -> String {
	let mut out = String::with_capacity(part.len());
	let mut depth = 0_usize;
	let mut rest = part;
	while let Some(c) = rest.chars().next() {
		if depth == 0
			&& let Some(after) = rest.strip_prefix("{ }")
		{
			out.push(' ');
			rest = after;
			continue;
		}
		match c {
			'{' => depth += 1,
			'}' => depth = depth.saturating_sub(1),
			_ => {}
		}
		out.push(c);
		rest = &rest[c.len_utf8() ..];
	}
	return out;
}


// --------------------------------------------------------------------------------------------- //
//                                            spelling                                           //
// --------------------------------------------------------------------------------------------- //


/// The `von Last, Jr, First` spelling of a personal name.
///
/// The prefix is left out when it is empty, and so are the suffix and the given name when absent.
/// A suffix without a given name is followed by a comma, so that it is read back as a suffix.
///
/// # Inputs
/// - `name`: the personal name to spell.
///
/// # Output
/// Returns the spelling as text.
fn joinParts(name: &PersonalName) -> String {
	let mut text = match name.getPrefix() {
		Some(prefix) if ! prefix.is_empty() => format!("{prefix} {}", name.getFamily()),
		_ => name.getFamily().to_owned(),
	};
	let suffix = name.getSuffix().filter(|s| ! s.is_empty());
	let given = name.getGiven().filter(|s| ! s.is_empty());
	match (suffix, given) {
		(Some(suffix), Some(given)) => text = format!("{text}, {suffix}, {given}"),
		(Some(suffix), None) => text = format!("{text}, {suffix},"),
		(None, Some(given)) => text = format!("{text}, {given}"),
		(None, None) => {}
	}
	return text;
}


// --------------------------------------------------------------------------------------------- //
//
/// A spelling that [`parseName`] reads back as `person`, if there is one.
/// A literal name is braced only if it would otherwise be read differently.
///
/// # Inputs
/// - `person`: the name to spell.
/// - `collaboration`: whether the name is in a collaboration field, as in [`parseName`].
///
/// # Output
/// Returns `Some` with the spelling, or `None` when no spelling reads back as `person`, including when the parts of a personal name are not valid.
pub fn formatName(person: &Person, collaboration: bool) -> Option<String> {
	let (candidates, expected) = match person {
		Person::Literal(name) => {
			let name = name.getStr();
			([name.to_owned(), format!("{{{name}}}")], person.clone())
		}
		Person::Personal(name) => {
			let text = joinParts(name);
			let owned = |part: Option<&str>| part.filter(|p| ! p.is_empty()).map(str::to_owned);
			let expected = Person::buildPersonal(name.getFamily(), owned(name.getGiven()), owned(name.getPrefix()), owned(name.getSuffix())).ok()?;
			// A trailing comma keeps several words together as the family name.
			([text.clone(), format!("{text},")], expected)
		}
	};
	return candidates.into_iter().find(|text| {
		let isOneName = text.trim() == text && text != "others" && splitNames(text).len() == 1 && ! hasBareAnd(text) && (! collaboration || _splitCollaborationField(text) == [text.as_str()]);
		return isOneName && parseName(text, collaboration).is_ok_and(|read| read == expected);
	});
}


// --------------------------------------------------------------------------------------------- //
//
/// The plain spelling of a name, with braces around a literal one.
/// It is what to write, if loss is allowed, when [`formatName`] finds no faithful spelling.
///
/// # Inputs
/// - `person`: the name to spell.
///
/// # Output
/// Returns the spelling as text, without checking that it reads back.
pub fn spellName(person: &Person) -> String {
	return match person {
		Person::Literal(name) => format!("{{{}}}", name.getStr()),
		Person::Personal(name) => joinParts(name),
	};
}


// --------------------------------------------------------------------------------------------- //
//                                             tests                                             //
// --------------------------------------------------------------------------------------------- //


#[cfg(test)]
mod tests {
	use super::*;

	/// A personal name from its parts, panicking if they are not valid.
	///
	/// # Inputs
	/// - `family`: the family name.
	/// - `given`: the given name, if any.
	/// - `prefix`: the "von" part, if any.
	/// - `suffix`: the "Jr" part, if any.
	///
	/// # Output
	/// Returns the [`Person`].
	fn makePerson(family: &str, given: Option<&str>, prefix: Option<&str>, suffix: Option<&str>) -> Person {
		return Person::buildPersonal(family, given.map(str::to_owned), prefix.map(str::to_owned), suffix.map(str::to_owned)).unwrap();
	}

	/// Parses `text` as a name outside a collaboration field, panicking on error.
	///
	/// # Inputs
	/// - `text`: the name text.
	///
	/// # Output
	/// Returns the [`Person`] read.
	fn makeName(text: &str) -> Person {
		return parseName(text, false).unwrap();
	}

	/// `von|Last|Jr|First`, as BibTeX's `format.name$` splits a name.
	///
	/// # Inputs
	/// - `text`: the name text.
	///
	/// # Output
	/// Returns the four parts joined by `|`, with empty strings for absent parts.
	/// It panics for a literal name.
	fn makeParts(text: &str) -> String {
		return match makeName(text) {
			Person::Personal(name) => [name.getPrefix(), Some(name.getFamily()), name.getSuffix(), name.getGiven()].map(Option::unwrap_or_default).join("|"),
			Person::Literal(name) => panic!("literal {:?}", name.getStr()),
		};
	}


// --------------------------------------------------------------------------------------------- //
//                                          single names                                         //
// --------------------------------------------------------------------------------------------- //


	/// The expected parts are those of BibTeX 0.99e (TeX Live 2026).
	#[test]
	fn partsAgreeWithBibtex() {
		for (text, expected) in [
			("Johannes D. van der Waals", "van der|Waals||Johannes D."),
			("van der Waals, Johannes D.", "van der|Waals||Johannes D."),
			("Ford, Jr., Henry", "|Ford|Jr.|Henry"),
			(r"Charles Louis de la Vall{\'e}e Poussin", r"de la|Vall{\'e}e Poussin||Charles Louis"),
			("Jean de La Fontaine", "de|La Fontaine||Jean"),
			("de La Fontaine, Jean", "de|La Fontaine||Jean"),
			("Jean de la fontaine", "de la|fontaine||Jean"),
			("jean smith", "jean|smith||"),
			("Einstein", "|Einstein||"),
			("Per Brinch Hansen", "|Hansen||Per Brinch"),
			(r"Maria {\relax{}van} Berg", r"{\relax{}van}|Berg||Maria"),
			(r"Maria {\v{s}}ar Berg", r"{\v{s}}ar|Berg||Maria"),
			(r"Maria {\v{S}}ar Berg", r"|Berg||Maria {\v{S}}ar"),
			(r"Maria {\'e}mile Berg", r"{\'e}mile|Berg||Maria"),
			(r"Maria {\O}rn Berg", r"|Berg||Maria {\O}rn"),
			(r"Maria {\o}rn Berg", r"{\o}rn|Berg||Maria"),
			("Maria {von} Berg", "|Berg||Maria {von}"),
			("Maria {v}an Berg", "{v}an|Berg||Maria"),
			("Maria 2nd van Berg", "2nd van|Berg||Maria"),
			("Maria~van~Berg", "van|Berg||Maria"),
		] {
			assert_eq!(makeParts(text), expected, "{text}");
		}
		assert_eq!(parseName("a, b, c, d", false), Err(NameError::TooManyCommas));
	}

	/// BibTeX splits at hyphens and drops a trailing comma; `parseName` does neither.
	#[test]
	fn deliberateDifferencesFromBibtex() {
		assert_eq!(makeParts("Jean-Paul Sartre"), "|Sartre||Jean-Paul");
		assert_eq!(makeParts("Muhammad al-Khwarizmi"), "|al-Khwarizmi||Muhammad");
		assert_eq!(makeParts("Van Beethoven,"), "|Van Beethoven||");
		assert_eq!(makeParts("Ford, III,"), "|Ford|III|");
	}

	#[test]
	fn spacesThatTexSwallowsDoNotSplitWords() {
		assert_eq!(makeParts(r"M. C. Gonz\'alez-Garc\'\i a"), r"|Gonz\'alez-Garc\'\i a||M. C.");
		assert_eq!(makeParts(r"Fran\c cois Ren\' e"), r"|Ren\' e||Fran\c cois");
		assert_eq!(makeParts(r"Anna Gro\ss mann"), r"|Gro\ss mann||Anna");
		assert_eq!(makeParts(r"Gau\ss von Berg"), r"von|Berg||Gau\ss");
		assert_eq!(makeParts(r"\L ukasz Nowak"), r"|Nowak||\L ukasz");
		assert_eq!(makeParts(r"Jos\'e Mu\~noz"), r"|Mu\~noz||Jos\'e");
	}

	#[test]
	fn accentedLettersGiveTheirCase() {
		assert_eq!(makeParts(r"\v{S}imkovic Jones, F."), r"|\v{S}imkovic Jones||F.");
		assert_eq!(makeParts(r"Ana \'{E}mile Berg"), r"|Berg||Ana \'{E}mile");
		assert_eq!(makeParts(r"Gerard 't Hooft"), r"'t|Hooft||Gerard");
		assert_eq!(makeParts(r"David d'Enterria"), r"|d'Enterria||David");
	}

	#[test]
	fn collaborationFieldsNeverHoldPersons() {
		let literal = |text: &str| Person::buildLiteral(text).unwrap();
		for (line, expected) in [
			("LIGO Scientific, Virgo", &["LIGO Scientific", "Virgo"][..]),
			("A, B and C, D", &["A", "B", "C", "D"]),
			("GW-EM, DWF (Deeper, Wider and Faster Program), H.E.S.S.,", &["GW-EM", "DWF (Deeper, Wider and Faster Program)", "H.E.S.S."]),
			("{A, B and C} and D", &["{A, B and C}", "D"]),
			("Odd ( name, E", &["Odd ( name", "E"]),
		] {
			assert_eq!(splitNameList("collaboration", line), expected, "{line}");
		}
		assert_eq!(parseName("LIGO Scientific, Virgo", true), Ok(literal("LIGO Scientific, Virgo")));
		let list = parseNameList("collaborationauthor", "LIGO Scientific, Virgo", NameOptions::default(), |_, code, _| panic!("{code}")).unwrap();
		assert_eq!(list.getNames(), [literal("LIGO Scientific"), literal("Virgo")]);
		assert_eq!(formatName(&literal("A, B"), true).as_deref(), Some("{A, B}"));
	}

	#[test]
	fn bracedNamesAreLiteral() {
		let literal = |text: &str| Person::buildLiteral(text).unwrap();
		assert_eq!(makeName("{Barnes and Noble}"), literal("Barnes and Noble"));
		assert_eq!(makeName(r"{\'Ecole Polytechnique}"), literal(r"\'Ecole Polytechnique"));
		// A lone command group is a letter, not protection.
		for lone in [r"{\O}", r"{\'E}", r"{\'{E}}", r"{\v S}", r"{\v{S}}"] {
			assert_eq!(makeName(lone), makePerson(lone, None, None, None), "{lone}");
		}
		assert_eq!(parseName("Pierre Auger", true), Ok(literal("Pierre Auger")));
	}


	#[test]
	fn collaborationsWithoutBracesAreLiteral() {
		for text in ["CMS Collaboration", "The Pierre Auger Collaboration", "for the IceCube Collaboration", "CTA Consortium", "Planck Team", "Fermi-LAT", r"Tibet As$\gamma$ Collaboration"] {
			assert_eq!(makeName(text), Person::buildLiteral(text).unwrap(), "{text}");
			assert!(! isAmbiguous("author", text), "{text}");
		}
	}

	#[test]
	fn personsAreNotTakenForCollaborations() {
		assert_eq!(makeName("Pierre Auger"), makePerson("Auger", Some("Pierre"), None, None));
		assert_eq!(makeName("Virgo Smith"), makePerson("Smith", Some("Virgo"), None, None));
		assert_eq!(makeName("Collaboration, CMS"), makePerson("Collaboration", Some("CMS"), None, None));
		assert_eq!(makeName("Group, Thomas"), makePerson("Group", Some("Thomas"), None, None));
		assert_eq!(makeName("Smith{ }Group"), makePerson("Smith Group", None, None, None));
		assert!(isAmbiguous("author", "Pierre Auger"));
	}

	#[test]
	fn personsNamedAsCollaborationsReadBack() {
		for p in [makePerson("Virgo", None, None, None), makePerson("Smith Group", None, None, None), makePerson("Group", Some("Thomas"), None, None)] {
			let text = formatName(&p, false).unwrap();
			assert_eq!(&makeName(&text), &p, "{text}");
		}
	}


// --------------------------------------------------------------------------------------------- //
//                                   shared collaboration nouns                                  //
// --------------------------------------------------------------------------------------------- //


	#[test]
	fn sharedNounsAreGivenToEachCollaboration() {
		let atlasCms: &[&str] = &["ATLAS Collaboration", "CMS Collaboration"];
		let three: &[&str] = &["ATLAS Collaboration", "CMS Collaboration", "LHCb Collaboration"];
		for (line, expected) in [
			("ATLAS and CMS Collaborations", atlasCms),
			("the ATLAS and CMS Collaborations", atlasCms),
			("ATLAS and the CMS Collaborations", atlasCms),
			("ATLAS, CMS and LHCb Collaborations", three),
			("ATLAS, CMS, and LHCb Collaborations", three),
			("The ATLAS, CMS, LHCb Collaborations", three),
			("LIGO Scientific and Virgo Collaborations", &["LIGO Scientific Collaboration", "Virgo Collaboration"]),
			("Pierre Auger and Telescope Array Collaborations", &["Pierre Auger Collaboration", "Telescope Array Collaboration"]),
			("IceCube and ANTARES Collaborations", &["IceCube Collaboration", "ANTARES Collaboration"]),
			("for the H1 and ZEUS Collaborations", &["H1 Collaboration", "ZEUS Collaboration"]),
			("the IceCube and ANTARES Consortia", &["IceCube Consortium", "ANTARES Consortium"]),
			("CTA Consortium and SWGO Collaborations", &["CTA Consortium", "SWGO Collaboration"]),
			("CDF and D0 Collaborations and HAWC and MAGIC Consortia", &["CDF Collaboration", "D0 Collaboration", "HAWC Consortium", "MAGIC Consortium"]),
			("Jane Roe and ATLAS and CMS Collaborations and others", &["Jane Roe", "ATLAS Collaboration", "CMS Collaboration", "others"]),
		] {
			assert_eq!(splitNameList("author", line), expected, "{line}");
		}
	}

	#[test]
	fn nounsAreNotGivenToPersons() {
		for line in ["John Smith and CMS Collaborations", "Smith, John and the X Collaborations", "Smith, J. and CMS Collaborations", "Virgo Smith and CMS Collaborations", "McDonald and CMS Collaborations", "ATLAS, Smith and CMS Collaborations", "Smith, CMS Collaborations", "{ATLAS and CMS Collaborations}", "{ATLAS} and CMS Collaborations", "ATLAS and {CMS Collaborations}", "CMS Collaborations", "the CMS Collaborations", "the ATLAS and CMS Collaboration", "ATLAS Collaboration and CMS Collaboration"] {
			assert_eq!(splitNameList("author", line), splitNames(line), "{line}");
		}
	}

	#[test]
	fn singleWordsInCollaborationFieldsShareNouns() {
		assert_eq!(splitNameList("collaboration", "IceCube and Planck Collaborations"), ["IceCube Collaboration", "Planck Collaboration"]);
		let line = "John Smith and CMS Collaborations";
		assert_eq!(splitNameList("collaboration", line), splitNames(line));
	}

	#[test]
	fn collaborationsSeparatedByCommasAreSplit() {
		let ligoVirgo: &[&str] = &["LIGO Scientific Collaboration", "Virgo Collaboration"];
		let three: &[&str] = &["LIGO Scientific Collaboration", "Virgo Collaboration", "KAGRA Collaboration"];
		for (line, expected) in [
			("The LIGO Scientific Collaboration, the Virgo Collaboration, and the KAGRA Collaboration", three),
			("The LIGO Scientific Collaboration, the Virgo Collaboration and the KAGRA Collaboration", three),
			("LIGO Scientific Collaboration, Virgo Collaboration, and KAGRA Collaboration", three),
			("LIGO Scientific Collaboration, Virgo Collaboration, KAGRA Collaboration", three),
			("LIGO Scientific Collaboration, Virgo Collaboration", ligoVirgo),
			("the LIGO Scientific Collaboration, the Virgo Collaboration", ligoVirgo),
			("The LIGO Scientific Collaboration, and the Virgo Collaboration", ligoVirgo),
			("The LIGO Scientific Collaboration and the Virgo Collaboration", ligoVirgo),
			("for the LIGO Scientific Collaboration and the Virgo Collaboration", ligoVirgo),
			("LIGO Scientific Collaboration and Virgo Collaboration", ligoVirgo),
			("A Collaboration, B Collaboration, C Collaboration, D Consortium", &["A Collaboration", "B Collaboration", "C Collaboration", "D Consortium"]),
			("the LIGO Scientific Collaboration, Virgo and KAGRA Collaborations", three),
			("LIGO Scientific, Virgo and KAGRA Collaborations", three),
			("LIGO Scientific, Virgo, and KAGRA Collaborations", three),
			("The LIGO Scientific and Virgo Collaborations", ligoVirgo),
			("{LIGO Scientific Collaboration}, {Virgo Collaboration}", &["{LIGO Scientific Collaboration}", "{Virgo Collaboration}"]),
		] {
			assert_eq!(splitNameList("author", line), expected, "{line}");
		}
	}

	#[test]
	fn commaListsAndSingleNamesAreLeftAsTheyAre() {
		for line in ["Virgo Collaboration", "The Virgo Collaboration", "for the LIGO Scientific Collaboration", "Smith, John and the Virgo Collaboration", "Collaboration, CMS", "CMS Collaboration, The", "Group, Thomas", "Smith, John", "{LIGO Scientific Collaboration, Virgo Collaboration}", "{The LIGO Collaboration} and {The Virgo Collaboration}", "CMS Collaboration,"] {
			assert_eq!(splitNameList("author", line), splitNames(line), "{line}");
		}
	}

	#[test]
	fn capitalsOfSplitNamesAreKept() {
		for (line, expected) in [
			("LIGO SCIENTIFIC AND VIRGO COLLABORATIONS", ["LIGO SCIENTIFIC COLLABORATION", "VIRGO COLLABORATION"]),
			("Ligo Scientific and VIRGO collaborations", ["Ligo Scientific collaboration", "VIRGO collaboration"]),
			("THE KAGRA COLLABORATION, THE VIRGO COLLABORATION", ["KAGRA COLLABORATION", "VIRGO COLLABORATION"]),
			("virgo collaboration, kagra collaboration", ["virgo collaboration", "kagra collaboration"]),
			("LHCb and the eROSITA Collaborations", ["LHCb Collaboration", "eROSITA Collaboration"]),
		] {
			assert_eq!(splitNameList("author", line), expected, "{line}");
		}
	}

	#[test]
	fn aListGivenAsOneNameIsNotAPerson() {
		let text = "Virgo Collaboration, KAGRA Collaboration";
		assert_eq!(makeName(text), Person::buildLiteral(text).unwrap());
		let mut codes = Vec::new();
		let mut list = NameListBuilder::default();
		list.readItem("author", text, NameOptions::default(), &mut |_, code, _| codes.push(code)).unwrap();
		assert_eq!(codes, ["name.separatorInItem"]);
		assert_eq!(list.finish().getNames(), [Person::buildLiteral(text).unwrap()]);
	}

	#[test]
	fn nameListsGiveEachCollaborationALiteralName() {
		let list = parseNameList("author", "Smith, John and the ATLAS, CMS, and LHCb Collaborations", NameOptions { permissive: false, warnAmbiguous: true }, |_, code, message| panic!("{code}: {message}")).unwrap();
		let literal = |text: &str| Person::buildLiteral(text).unwrap();
		assert_eq!(list.getNames(), [makePerson("Smith", Some("John"), None, None), literal("ATLAS Collaboration"), literal("CMS Collaboration"), literal("LHCb Collaboration")]);
	}


// --------------------------------------------------------------------------------------------- //
//                                            scanning                                           //
// --------------------------------------------------------------------------------------------- //


	#[test]
	fn namesSplitAtAndOutsideBraces() {
		assert_eq!(splitNames("{Barnes and Noble} and Doe, J. AND Roe\nand others"), ["{Barnes and Noble}", "Doe, J.", "Roe", "others"]);
		// As in BibTeX, the white space may be shared by two separators.
		assert_eq!(splitNames("A and and B"), ["A", "", "B"]);
		for whole in ["and Sons", "Smith and", "Anderson", "Brand"] {
			assert_eq!(splitNames(whole), [whole]);
		}
	}


// --------------------------------------------------------------------------------------------- //
//                                            spelling                                           //
// --------------------------------------------------------------------------------------------- //


	#[test]
	fn writtenNamesReadBack() {
		let people = [makePerson("Waals", Some("J."), Some("van der"), None), makePerson("Ford", Some("H."), None, Some("Jr.")), makePerson("Ford", None, None, Some("III")), makePerson("Van Beethoven", None, None, None), Person::buildLiteral("Pierre Auger Collaboration").unwrap(), Person::buildLiteral("Barnes and Noble").unwrap(), Person::buildLiteral("NASA").unwrap(), Person::buildLiteral("{CMS}").unwrap(), Person::buildLiteral(r"\'Ecole Polytechnique").unwrap()];
		for collaboration in [false, true] {
			// A collaboration field holds no persons.
			for p in people.iter().filter(|p| ! collaboration || matches!(p, Person::Literal(_))) {
				let text = formatName(p, collaboration).unwrap();
				assert_eq!(&parseName(&text, collaboration).unwrap(), p, "{text}");
			}
		}
		assert_eq!(formatName(&people[6], true).as_deref(), Some("NASA"), "braces only where needed");
		assert_eq!(formatName(&people[0], true), None);
		let odd = makePerson("Beethoven", Some("L."), Some("Van"), None);
		assert_eq!(formatName(&odd, false), None);
		assert_eq!(spellName(&odd), "Van Beethoven, L.");
	}


// --------------------------------------------------------------------------------------------- //
//                                           name lists                                          //
// --------------------------------------------------------------------------------------------- //


	#[test]
	fn nameListsReportProblems() {
		let read = |line: &str, options| {
			let mut codes = Vec::new();
			let list = parseNameList("author", line, options, |_, code, _| codes.push(code));
			return (list, codes);
		};
		let line = "Jane Roe and others and a, b, c, d";
		let (list, codes) = read(line, NameOptions::default());
		assert_eq!(list, None);
		assert_eq!(codes, ["name.tooManyCommas"]);
		let options = NameOptions { permissive: true, warnAmbiguous: true };
		let (list, codes) = read(line, options);
		assert!(list.unwrap().isTruncated());
		assert_eq!(codes, ["name.ambiguous", "name.tooManyCommas", "name.othersNotLast"]);
	}
}


// --------------------------------------------------------------------------------------------- //
