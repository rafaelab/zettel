//! Citation keys built from an entry, ported from Zettel.jl `src/keys.jl`.
//!
//! A generated key is a base token, a four-digit year, and a letter from `a` to `z`, as in `fermi2024a`.
//! The base is the collaboration token when the entry has a collaboration and no truthy `onbehalf` field; otherwise it is the surname of the first author, or the collaboration token where that author is a collaboration.
//! Keys are compared without regard to case, as BibTeX compares them, so `Fermi2024A` is taken by `fermi2024a`.
//!
//! This module deals with one key at a time: start at [`generateKey`], with the keys already in use in a [`KeySet`].
//! To rename the entries of a whole bibliography, and the references between them, use [`rekey`](super::rekey).
//!
//! The crate does no file access, so the search for attachments (`matchingKeyFiles`) is not ported here.

use std::collections::{HashMap, HashSet};

use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

use crate::ModelError;
use crate::collaborations::{collaborationEndings, collaborationWords, isCollaborationName, knownCollaborations};
use crate::model::{Bibliography, CitationKey, Entry, FieldValue, Person};
use crate::names::{parseName, spellName, splitNameList};
use crate::tex::decodeTex;


// --------------------------------------------------------------------------------------------- //
//                                             errors                                            //
// --------------------------------------------------------------------------------------------- //


/// Why a key cannot be generated, or why a key given by the user is refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum KeyError {
	/// The year field holds no four consecutive digits.
	#[error("the entry has no four-digit year to generate a key from")]
	NoYear,
	/// Every suffix from `a` to `z` is taken.
	/// The argument is the key without suffix.
	#[error("no suffix from a to z is free after {0:?}")]
	NoFreeSuffix(String),
	/// A key given by the user is empty.
	#[error("the citation key is empty")]
	Empty,
	/// A key given by the user contains a character that BibTeX or the LaTeX round trip does not allow.
	#[error("the citation key {key:?} contains {character:?}, which is not allowed")]
	Forbidden { key: String, character: char },
	/// A model error, such as an invalid citation key.
	#[error(transparent)]
	Model(#[from] ModelError),
}


// --------------------------------------------------------------------------------------------- //
//                                          sets of keys                                         //
// --------------------------------------------------------------------------------------------- //


/// Keys in use, compared without regard to case.
///
/// Each key is stored in lowercase, so `Fermi2024A` and `fermi2024a` are the same member.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KeySet(HashSet<String>);


impl KeySet {
	/// The keys of the entries of `bibliography`.
	///
	/// # Inputs
	/// - `bibliography`: the bibliography whose entry keys are collected.
	///
	/// # Output
	/// Returns a set holding the lowercase form of every entry key.
	pub fn buildFromBibliography(bibliography: &Bibliography) -> Self {
		let mut set = Self::default();
		for entry in bibliography.getEntries() {
			set.insert(entry.getKey().getStr());
		}
		return set;
	}

	/// Adds `key` to the set, in lowercase.
	///
	/// # Inputs
	/// - `key`: the key to add, in any case.
	pub fn insert(&mut self, key: &str) {
		self.0.insert(key.to_lowercase());
	}

	/// Whether `key` is in the set, ignoring case.
	///
	/// # Inputs
	/// - `key`: the key to look for, in any case.
	///
	/// # Output
	/// Returns `true` if the lowercase form of `key` has been inserted.
	pub fn hasKey(&self, key: &str) -> bool {
		return self.0.contains(&key.to_lowercase());
	}
}


// --------------------------------------------------------------------------------------------- //
//                                    tokens of generated keys                                   //
// --------------------------------------------------------------------------------------------- //


/// The base token of a generated key: the collaboration token if [`hasCollaborationPrecedence`], and otherwise the author token.
///
/// # Inputs
/// - `entry`: the entry to generate a key for.
/// - `bibliography`: the bibliography that resolves macros in its fields.
///
/// # Output
/// Returns the collaboration token, or the author token when the entry does not use a collaboration.
pub fn buildBaseToken(entry: &Entry, bibliography: &Bibliography) -> String {
	let collaboration = if hasCollaborationPrecedence(entry, bibliography) { buildCollaborationToken(entry, bibliography) } else { None };
	return collaboration.map_or_else(|| buildAuthorToken(entry, bibliography), |(token, _)| token);
}


// --------------------------------------------------------------------------------------------- //
//
/// The token of the first author's surname, with its particles (`van der Waals` gives `vanderwaals`).
/// An author that names a collaboration gives the collaboration token, as [`buildCollaborationToken`] does.
/// Any other literal name, such as an institution, is used whole.
/// `entry` if there is no author.
///
/// # Inputs
/// - `entry`: the entry whose first author is used.
/// - `bibliography`: the bibliography that resolves macros in the author field.
///
/// # Output
/// Returns the lowercase ASCII letters of the surname with its particles, the collaboration token, or `entry` if there is no author.
pub fn buildAuthorToken(entry: &Entry, bibliography: &Bibliography) -> String {
	return match getFirstName(entry, bibliography, "author", false) {
		Some(Person::Personal(name)) => {
			let surname = match name.getPrefix() {
				Some(prefix) if ! prefix.is_empty() => format!("{prefix} {}", name.getFamily()),
				_ => name.getFamily().to_owned(),
			};
			cleanKeyToken(&decodeTex(&surname))
		}
		Some(Person::Literal(name)) => {
			let display = decodeTex(stripOuterBraces(name.getStr()));
			if isCollaborationName(name.getStr()) { _computeCollaborationToken(&display) } else { cleanKeyToken(&display) }
		}
		None => "entry".to_owned(),
	};
}


// --------------------------------------------------------------------------------------------- //
//
/// The collaboration token and the display name of the first collaboration, or `None` if the entry has no collaboration.
///
/// # Inputs
/// - `entry`: the entry whose first collaboration is used.
/// - `bibliography`: the bibliography that resolves macros in the collaboration field.
///
/// # Output
/// Returns `Some((token, display))` with the token from `_computeCollaborationToken` and the display name with its braces and TeX removed, or `None` if no first collaboration can be read from the field.
pub fn buildCollaborationToken(entry: &Entry, bibliography: &Bibliography) -> Option<(String, String)> {
	let person = getFirstName(entry, bibliography, "collaboration", true)?;
	let spelling = match &person {
		Person::Literal(name) => name.getStr().to_owned(),
		Person::Personal(_) => spellName(&person),
	};
	let display = decodeTex(stripOuterBraces(&spelling));
	return Some((_computeCollaborationToken(&display), display));
}


/// The token of a collaboration from its display name.
///
/// The words are folded with [`_foldWords`], and a leading "the", "for the", or "on behalf of (the)" is left out.
/// A name in the table of known collaborations, or one that starts with such a name as whole words, gives the table token.
/// Otherwise the words that mark a collaboration, such as "collaboration" or "team", and "the" are dropped, unless that would drop every word.
///
/// # Inputs
/// - `display`: the display name of the collaboration.
///
/// # Output
/// Returns the table token, or the single remaining word, or the initials of the remaining words, cleaned with [`cleanKeyToken`].
/// Returns `collab` if no word is left.
fn _computeCollaborationToken(display: &str) -> String {
	let folded = _foldWords(display);
	let normalised = ["on behalf of the ", "on behalf of ", "for the ", "the "].iter().find_map(|phrase| folded.strip_prefix(phrase)).unwrap_or(&folded);
	for (name, token) in knownCollaborations {
		let name = _foldWords(name);
		if normalised == name || normalised.starts_with(&format!("{name} ")) {
			return (*token).to_owned();
		}
	}

	let tokens: Vec<&str> = normalised.split_whitespace().collect();
	let filtered: Vec<&str> = tokens.iter().copied().filter(|word| *word != "the" && ! collaborationWords.contains(word) && ! collaborationEndings.contains(word)).collect();
	let filtered = if filtered.is_empty() { tokens } else { filtered };

	return match filtered.as_slice() {
		[] => "collab".to_owned(),
		[only] => cleanKeyToken(only),
		_ => {
			let initials: String = filtered.iter().filter_map(|word| word.chars().next()).collect();
			cleanKeyToken(&initials)
		}
	};
}


/// Lowercase ASCII letters and digits of `text`, with other characters (after removing combining marks) turned into single spaces.
/// Hyphens and slashes therefore separate words, as in `Muon g-2` giving `muon g 2`.
/// A plus sign is read as "plus", which keeps `MINOS+` apart from `MINOS`.
///
/// # Inputs
/// - `text`: the text to fold.
///
/// # Output
/// Returns the words of the folded text, separated by single spaces.
fn _foldWords(text: &str) -> String {
	let folded: String = text.to_lowercase().replace('+', "plus").nfd().filter(|&c| ! is_combining_mark(c)).map(|c| if c.is_ascii_lowercase() || c.is_ascii_digit() { c } else { ' ' }).collect();
	return folded.split_whitespace().collect::<Vec<_>>().join(" ");
}


// --------------------------------------------------------------------------------------------- //
//
/// The four-digit year that generated keys use: the first run of four digits in `year`.
///
/// # Inputs
/// - `entry`: the entry whose `year` field is read.
/// - `bibliography`: the bibliography that resolves macros in the year field.
///
/// # Output
/// Returns the first four consecutive ASCII digits of the year field.
///
/// # Errors
/// Returns [`KeyError::NoYear`] if the field is absent, holds names, or has no four consecutive digits.
pub fn getYearToken(entry: &Entry, bibliography: &Bibliography) -> Result<String, KeyError> {
	let text = getText(entry, bibliography, "year").ok_or(KeyError::NoYear)?;
	return text.as_bytes().windows(4).position(|window| window.iter().all(u8::is_ascii_digit)).map(|i| text[i .. i + 4].to_owned()).ok_or(KeyError::NoYear);
}


// --------------------------------------------------------------------------------------------- //
//
/// Whether the collaboration token takes precedence over the author.
/// It needs a collaboration, and no `onbehalf` field that is truthy.
///
/// # Inputs
/// - `entry`: the entry to test.
/// - `bibliography`: the bibliography that resolves macros in the `onbehalf` field.
///
/// # Output
/// Returns `true` if the entry has a collaboration and its `onbehalf` field is absent or not truthy.
pub fn hasCollaborationPrecedence(entry: &Entry, bibliography: &Bibliography) -> bool {
	if buildCollaborationToken(entry, bibliography).is_none() {
		return false;
	}
	if entry.get("onbehalf").is_none() {
		return true;
	}
	let onbehalf = getText(entry, bibliography, "onbehalf").unwrap_or_default();
	return ! _isTrue(&onbehalf);
}


/// Whether a `onbehalf` value is truthy.
/// The braces and TeX are removed first.
///
/// # Inputs
/// - `value`: the text of the `onbehalf` field.
///
/// # Output
/// Returns `true` for `1`, `true`, `t`, `yes`, `y` and `on`, in any case, and `false` otherwise.
fn _isTrue(value: &str) -> bool {
	let text = decodeTex(stripOuterBraces(value));
	return matches!(text.trim().to_lowercase().as_str(), "1" | "true" | "t" | "yes" | "y" | "on");
}


// --------------------------------------------------------------------------------------------- //
//                                    generated and given keys                                   //
// --------------------------------------------------------------------------------------------- //


/// The first key `base`, `year` and a suffix from `a` to `z` that is not in `taken`.
///
/// # Inputs
/// - `base`: the base token, without a year or suffix.
/// - `year`: the four-digit year.
/// - `taken`: the keys already in use, compared without regard to case.
///
/// # Output
/// Returns the first free key, tried from suffix `a` to suffix `z`.
///
/// # Errors
/// Returns [`KeyError::NoFreeSuffix`] if every suffix from `a` to `z` is taken, or [`KeyError::Model`] if the key cannot be built.
pub fn findAvailableKey(base: &str, year: &str, taken: &KeySet) -> Result<CitationKey, KeyError> {
	for suffix in 'a' ..= 'z' {
		let key = format!("{base}{year}{suffix}");
		if ! taken.hasKey(&key) {
			return Ok(CitationKey::new(key)?);
		}
	}
	return Err(KeyError::NoFreeSuffix(format!("{base}{year}")));
}


// --------------------------------------------------------------------------------------------- //
//
/// A generated key for `entry`, which is not in `taken`.
///
/// # Inputs
/// - `entry`: the entry to generate a key for.
/// - `bibliography`: the bibliography that resolves macros in the entry.
/// - `taken`: the keys already in use, compared without regard to case.
///
/// # Output
/// Returns the base token, the year and the first free suffix, as [`findAvailableKey`] gives them.
///
/// # Errors
/// Returns [`KeyError::NoYear`] if the entry has no four-digit year, or the errors of [`findAvailableKey`].
pub fn generateKey(entry: &Entry, bibliography: &Bibliography, taken: &KeySet) -> Result<CitationKey, KeyError> {
	let base = buildBaseToken(entry, bibliography);
	let year = getYearToken(entry, bibliography)?;
	return findAvailableKey(&base, &year, taken);
}


// --------------------------------------------------------------------------------------------- //
//
/// Whether `key` has the form of a generated key: lowercase letters, four digits, and one lowercase letter, as in `smith2024a`.
/// Surrounding white space is ignored.
///
/// # Inputs
/// - `key`: the citation key to test.
///
/// # Output
/// Returns `true` if the trimmed key is a non-empty run of lowercase ASCII letters, then four ASCII digits, then one lowercase ASCII letter.
pub fn isGeneratedKey(key: &str) -> bool {
	return match key.trim().as_bytes() {
		[base @ .., d1, d2, d3, d4, suffix] => ! base.is_empty() && base.iter().all(u8::is_ascii_lowercase) && [d1, d2, d3, d4].iter().all(|d| d.is_ascii_digit()) && suffix.is_ascii_lowercase(),
		_ => false,
	};
}


// --------------------------------------------------------------------------------------------- //
//
/// A key given by the user, as with `--forceKey`.
/// It need not follow the generated form, but it must not be empty and must not contain white space or the characters that break BibTeX or the `\cite` round trip: `{}(),"#%\=~`.
/// Surrounding white space is removed.
///
/// # Inputs
/// - `key`: the key given by the user.
///
/// # Output
/// Returns the trimmed key as a [`CitationKey`].
///
/// # Errors
/// Returns [`KeyError::Empty`] if the trimmed key is empty, [`KeyError::Forbidden`] for the first forbidden character, or [`KeyError::Model`] if the model refuses the key.
pub fn checkForcedKey(key: &str) -> Result<CitationKey, KeyError> {
	let text = key.trim();
	if text.is_empty() {
		return Err(KeyError::Empty);
	}
	if let Some(character) = text.chars().find(|&c| _isForbiddenInKey(c)) {
		return Err(KeyError::Forbidden { key: text.to_owned(), character });
	}
	return Ok(CitationKey::new(text)?);
}


/// Whether `c` cannot appear in a key given by the user: white space, one of `{}(),"#%\=~`, or the byte order mark U+FEFF.
///
/// # Inputs
/// - `c`: the character to test.
///
/// # Output
/// Returns `true` if `c` is forbidden in a key.
fn _isForbiddenInKey(c: char) -> bool {
	return c.is_whitespace() || "{}(),\"#%\\=~".contains(c) || c == '\u{feff}';
}


// --------------------------------------------------------------------------------------------- //
//
/// A key candidate from the `file` field: the stem of the first `.pdf` or `.djvu` attachment.
/// Returns `None` if there is none, and does not check that it is a valid key.
///
/// # Inputs
/// - `entry`: the entry whose `file` field is read.
/// - `bibliography`: the bibliography that resolves macros in the field.
///
/// # Output
/// Returns `Some(stem)` for the first attachment with a `.pdf` or `.djvu` path and a non-empty stem, or `None` if there is none.
pub fn getKeyFromFileField(entry: &Entry, bibliography: &Bibliography) -> Option<String> {
	let text = getText(entry, bibliography, "file")?;
	let files = decodeTex(stripOuterBraces(&text));
	for attachment in files.split(';') {
		let chunk = attachment.trim();
		if chunk.is_empty() {
			continue;
		}
		let Some(path) = _findAttachmentPath(chunk) else {
			continue;
		};
		let stem = _getFileStem(path).trim();
		if ! stem.is_empty() {
			return Some(stem.to_owned());
		}
	}
	return None;
}


/// The path of one attachment `chunk`, which is `path`, `description:path:type`, or text in which a path ends in `.pdf` or `.djvu`.
///
/// # Inputs
/// - `chunk`: one attachment from the `file` field, without its `;` separators.
///
/// # Output
/// Returns the first `:`-separated token that ends in `.pdf` or `.djvu`.
/// Otherwise returns the text from the last `:` before the first such extension through that extension, or `None` if there is no extension or nothing precedes it.
fn _findAttachmentPath(chunk: &str) -> Option<&str> {
	let byToken = chunk.split(':').map(str::trim).find(|token| _hasDocumentExtension(token));
	if byToken.is_some() {
		return byToken;
	}

	// Otherwise the text from the last `:` before the first extension, through that extension.
	let lower = chunk.to_ascii_lowercase();
	let (startOfExt, ext) = [".pdf", ".djvu"].iter().filter_map(|ext| lower.find(ext).map(|i| (i, *ext))).min()?;
	let start = chunk[..startOfExt].rfind(':').map_or(0, |i| i + 1);
	let end = startOfExt + ext.len();
	return (startOfExt > start).then(|| &chunk[start .. end]);
}


/// Whether `text` ends in `.pdf` or `.djvu`, ignoring ASCII case.
///
/// # Inputs
/// - `text`: the text to test.
///
/// # Output
/// Returns `true` if `text` ends in `.pdf` or `.djvu`.
fn _hasDocumentExtension(text: &str) -> bool {
	let lower = text.to_ascii_lowercase();
	return lower.ends_with(".pdf") || lower.ends_with(".djvu");
}


/// The file name without its directory and its last extension, as `splitext(basename(x))` gives it in Julia.
/// A name that starts with a dot keeps the dot.
///
/// # Inputs
/// - `path`: the path, with `/` as the separator.
///
/// # Output
/// Returns the part of the last path component before its last `.`, or the whole component if it has no dot after its first character.
fn _getFileStem(path: &str) -> &str {
	let name = path.rsplit('/').next().unwrap_or(path);
	return match name.rfind('.') {
		Some(i) if i > 0 => &name[..i],
		_ => name,
	};
}


// --------------------------------------------------------------------------------------------- //
//                                       reading of fields                                       //
// --------------------------------------------------------------------------------------------- //


/// The first person of the name field `field`.
/// A macro is expanded first.
///
/// # Inputs
/// - `entry`: the entry that holds the field.
/// - `bibliography`: the bibliography that expands a macro in the field.
/// - `field`: the name of the field to read.
/// - `collaboration`: whether the names are read as collaboration names, as [`parseName`] takes them.
///
/// # Output
/// Returns the first name of a name list, or the first non-empty part of an expanded text.
/// Returns `None` if the field is absent, the text cannot be expanded or parsed, or no part is non-empty.
fn getFirstName(entry: &Entry, bibliography: &Bibliography, field: &str, collaboration: bool) -> Option<Person> {
	return match entry.get(field)? {
		FieldValue::Names(list) => list.getNames().first().cloned(),
		value => {
			let text = bibliography.resolve(value).ok()?;
			let part = splitNameList(field, &text).into_iter().find(|part| ! part.is_empty())?;
			parseName(&part, collaboration).ok()
		}
	};
}


// --------------------------------------------------------------------------------------------- //
//
/// The text of a field, with a macro expanded.
/// `None` if the field is absent or holds names.
///
/// # Inputs
/// - `entry`: the entry that holds the field.
/// - `bibliography`: the bibliography that expands a macro in the field.
/// - `field`: the name of the field to read.
///
/// # Output
/// Returns the expanded text, or `None` if the field is absent, holds names, or cannot be expanded.
fn getText(entry: &Entry, bibliography: &Bibliography, field: &str) -> Option<String> {
	return match entry.get(field)? {
		FieldValue::Names(_) => None,
		value => bibliography.resolve(value).ok(),
	};
}


// --------------------------------------------------------------------------------------------- //
//
/// Lowercase ASCII letters of `text` after removing diacritics, or `entry` if none remain.
///
/// # Inputs
/// - `text`: the text to clean.
///
/// # Output
/// Returns the lowercase ASCII letters of `text`, or `entry` if there are none.
fn cleanKeyToken(text: &str) -> String {
	let decomposed: String = text.trim().nfd().filter(|&c| ! is_combining_mark(c)).collect();
	let letters: String = decomposed.to_lowercase().chars().filter(char::is_ascii_lowercase).collect();
	return if letters.is_empty() { "entry".to_owned() } else { letters };
}


// --------------------------------------------------------------------------------------------- //
//
/// Removes the braces that enclose the whole of `text`, one pair at a time, as Zettel.jl does.
/// `{\v{S}}ar` keeps its braces, because the first brace does not close at the end.
/// The time is linear in the length of `text`, however deep the braces are.
///
/// # Inputs
/// - `text`: the text to strip.
///
/// # Output
/// Returns the trimmed text without its enclosing braces.
fn stripOuterBraces(text: &str) -> &str {
	let text = text.trim();
	// For each `{`, by byte index, the index of the `}` that closes it.
	let mut closing = HashMap::new();
	let mut open = Vec::new();
	for (i, byte) in text.bytes().enumerate() {
		match byte {
			b'{' => open.push(i),
			b'}' => {
				if let Some(start) = open.pop() {
					closing.insert(start, i);
				}
			}
			_ => {}
		}
	}

	let (mut start, mut end) = (0, text.len());
	while text[start .. end].starts_with('{') && closing.get(&start) == Some(&(end - 1)) {
		let inner = &text[start + 1 .. end - 1];
		start += 1 + inner.len() - inner.trim_start().len();
		end = start + inner.trim().len();
	}
	return &text[start .. end];
}


// --------------------------------------------------------------------------------------------- //
//                                             tests                                             //
// --------------------------------------------------------------------------------------------- //


#[cfg(test)]
mod tests {
	use super::*;
	use crate::{Format, ParseOptions, parse};


// --------------------------------------------------------------------------------------------- //
//                                            helpers                                            //
// --------------------------------------------------------------------------------------------- //


	fn makeBibliography(text: &str) -> Bibliography {
		return parse(text.as_bytes(), Format::Bibtex, &ParseOptions::default()).expect("the test input is valid BibTeX").value;
	}

	fn computeToken(text: &str) -> String {
		let bibliography = makeBibliography(text);
		let entry = &bibliography.getEntries()[0];
		return buildCollaborationToken(entry, &bibliography).map(|(token, _)| token).unwrap_or_else(|| "none".to_owned());
	}

	fn computeTokenForName(name: &str) -> String {
		return computeToken(&format!("@article{{x, collaboration = {{{name}}}, year = {{2024}}}}"));
	}


// --------------------------------------------------------------------------------------------- //
//                                         tests of keys                                         //
// --------------------------------------------------------------------------------------------- //


	#[test]
	fn hyphenatedAndPunctuatedCollaborationsUseTheirTableToken() {
		// Inventory bug 8: the table keys were never matched, because the input lost its hyphens before the comparison.
		let cases = [("Muon g-2 Collaboration", "muong2"), ("Super-Kamiokande Collaboration", "superkamiokande"), ("CHIME-FRB Collaboration", "chimefrb"), ("ARGO-YBJ Collaboration", "argoybj"), ("JEM-EUSO Collaboration", "jemeuso"), ("Baikal-GVD Collaboration", "baikalgvd"), ("RNO-G Collaboration", "rnog"), ("EAS-TOP Collaboration", "eastop"), ("MINOS+ Collaboration", "minosplus"), ("TPC/Two-Gamma Collaboration", "tpctwogamma")];
		for (name, token) in cases {
			assert_eq!(computeTokenForName(name), token, "{name}");
		}
	}

	#[test]
	fn unlistedHyphenatedCollaborationsUseTheirWords() {
		// Not in the table: the words, without the stop words, give initials.
		assert_eq!(computeTokenForName("Foo-Bar Survey Collaboration"), "fbs");
		assert_eq!(computeTokenForName("Pierre Auger Collaboration"), "auger");
	}

	#[test]
	fn extendedNamesKeepTheirOwnToken() {
		let cases = [("MINOS Collaboration", "minos"), ("SNO Collaboration", "sno"), ("SNO+ Collaboration", "snoplus"), ("IceCube-Gen2 Collaboration", "icecubegen2"), ("IceCube Collaboration", "icecube"), ("KamLAND-Zen Collaboration", "kamlandzen"), ("Cherenkov Telescope Array Observatory", "ctao"), ("Cherenkov Telescope Array Consortium", "cta"), ("Daya Bay Collaboration", "dayabay"), ("Particle Data Group", "pdg")];
		for (name, token) in cases {
			assert_eq!(computeTokenForName(name), token, "{name}");
		}
	}

	#[test]
	fn leadingPhrasesAreNotPartOfTheName() {
		let cases = [("The Pierre Auger Collaboration", "auger"), ("The LIGO Scientific Collaboration", "ligo"), ("for the IceCube Collaboration", "icecube"), ("on behalf of the Fermi-LAT Collaboration", "fermi"), ("On behalf of the CMS Collaborations", "cms")];
		for (name, token) in cases {
			assert_eq!(computeTokenForName(name), token, "{name}");
		}
	}

	#[test]
	fn collaborationsAsFirstAuthorUseTheCollaborationToken() {
		let cases = [("CMS Collaboration", "cms"), ("{CMS Collaboration}", "cms"), ("The Pierre Auger Collaboration and Doe, J.", "auger"), ("Telescope Array", "ta"), ("Planck Team", "planck"), ("{Barnes and Noble}", "barnesandnoble"), ("Pierre Auger", "auger")];
		for (author, token) in cases {
			let bibliography = makeBibliography(&format!("@article{{x, author = {{{author}}}, year = {{2024}}}}"));
			assert_eq!(buildAuthorToken(&bibliography.getEntries()[0], &bibliography), token, "{author}");
		}
	}

	#[test]
	fn sharedNounsGiveTheTokenOfTheFirstCollaboration() {
		let cases = [("ATLAS and CMS Collaborations", "atlas"), ("the LIGO Scientific and Virgo Collaborations", "ligo"), ("Pierre Auger and Telescope Array Collaborations", "auger"), ("CMS, ATLAS, and LHCb Collaborations", "cms")];
		for (name, token) in cases {
			assert_eq!(computeTokenForName(name), token, "{name}");
			let bibliography = makeBibliography(&format!("@article{{x, author = {{{name}}}, year = {{2024}}}}"));
			assert_eq!(buildAuthorToken(&bibliography.getEntries()[0], &bibliography), token, "{name}");
		}
		let bibliography = makeBibliography("@string{a = \"the ATLAS\"}\n@article{x, collaboration = a # \" and CMS Collaborations\", year = {2024}}");
		assert_eq!(buildBaseToken(&bibliography.getEntries()[0], &bibliography), "atlas");
	}

	#[test]
	fn keysAreInLowerCaseWhateverTheCapitals() {
		let cases = [("The LIGO Scientific Collaboration, the Virgo Collaboration", "ligo"), ("VIRGO COLLABORATION and KAGRA COLLABORATION", "virgo"), ("THE LIGO SCIENTIFIC AND VIRGO COLLABORATIONS", "ligo"), ("kagra collaboration", "kagra")];
		for (name, token) in cases {
			assert_eq!(computeTokenForName(name), token, "{name}");
			let bibliography = makeBibliography(&format!("@article{{x, author = {{{name}}}, year = {{2024}}}}"));
			assert_eq!(buildAuthorToken(&bibliography.getEntries()[0], &bibliography), token, "{name}");
		}
	}

	#[test]
	fn suffixesAreFreeInOrderAndIgnoreCase() {
		let mut taken = KeySet::default();
		taken.insert("Fermi2024A");
		let key = findAvailableKey("fermi", "2024", &taken).unwrap();
		assert_eq!(key.getStr(), "fermi2024b");

		for suffix in 'a' ..= 'z' {
			taken.insert(&format!("fermi2024{suffix}"));
		}
		assert!(matches!(findAvailableKey("fermi", "2024", &taken), Err(KeyError::NoFreeSuffix(_))));
	}

	#[test]
	fn outerBracesAreStripped() {
		for (text, stripped) in [("{ {a} }", "a"), ("{\\v{S}}ar", "{\\v{S}}ar"), ("{a}{b}", "{a}{b}"), ("{ }", ""), ("{a", "{a"), ("{{é}}", "é")] {
			assert_eq!(stripOuterBraces(text), stripped, "{text}");
		}
	}

	#[test]
	fn generatedKeysHaveLettersAYearAndASuffix() {
		assert!(isGeneratedKey("smith2024a"));
		assert!(isGeneratedKey(" tibet2006b "));
		assert!(! isGeneratedKey("Smith2024a"));
		assert!(! isGeneratedKey("smith2024"));
		assert!(! isGeneratedKey("smith2024ab"));
		assert!(! isGeneratedKey("2024a"));
	}

	#[test]
	fn forcedKeysAreChecked() {
		assert_eq!(checkForcedKey("myKey22026a").unwrap().getStr(), "myKey22026a");
		assert_eq!(checkForcedKey("  2004A&A...424..747T ").unwrap().getStr(), "2004A&A...424..747T");
		assert_eq!(checkForcedKey(" "), Err(KeyError::Empty));
		for bad in ["my key", "a,b", "a{b", "a~b", "a\\b", "a%b", "a=b", "a\"b"] {
			assert!(matches!(checkForcedKey(bad), Err(KeyError::Forbidden { .. })), "{bad}");
		}
	}

	#[test]
	fn truthyOnbehalfGivesPrecedenceToTheAuthor() {
		let text = |onbehalf: &str| {
			format!(
				"@article{{x, author = {{Doe, J.}}, collaboration = {{Virgo Collaboration}}, \
                 year = {{2024}}, onbehalf = {{{onbehalf}}}}}"
			)
		};
		let key = |text: &str| {
			let bibliography = makeBibliography(text);
			let entry = &bibliography.getEntries()[0];
			return generateKey(entry, &bibliography, &KeySet::default()).unwrap().to_string();
		};
		assert_eq!(key(&text("true")), "doe2024a");
		assert_eq!(key(&text("no")), "virgo2024a");
	}

	#[test]
	fn fileFieldGivesTheStemOfTheDocument() {
		let key = |file: &str| {
			let bibliography = makeBibliography(&format!("@article{{x, year = {{2024}}, file = {{{file}}}}}"));
			return getKeyFromFileField(&bibliography.getEntries()[0], &bibliography);
		};
		assert_eq!(key("Paper:/lib/files/smith2024a.pdf:application/pdf").as_deref(), Some("smith2024a"));
		assert_eq!(key("notes.txt").as_deref(), None);
		assert_eq!(key("/lib/my.paper.djvu;/lib/other.pdf").as_deref(), Some("my.paper"));
	}

	#[test]
	fn macrosInCollaborationsAreExpanded() {
		let bibliography = makeBibliography(
			"@string{pa = \"Pierre Auger\"}\n\
             @article{x, collaboration = pa # \" Collaboration\", year = {2024}}",
		);
		let entry = &bibliography.getEntries()[0];
		assert_eq!(generateKey(entry, &bibliography, &KeySet::default()).unwrap().getStr(), "auger2024a");
	}


// --------------------------------------------------------------------------------------------- //
}


// --------------------------------------------------------------------------------------------- //
