//! Citation keys generated from an entry, ported from Zettel.jl `src/keys.jl`.
//!
//! A generated key is a base token, a four-digit year and a letter from `a` to `z`, as in `fermi2024a`. The base is the collaboration token when the entry has a collaboration and no truthy `onbehalf` field; otherwise it is the surname of the first author. Keys are compared without regard to case, as BibTeX compares them, so `Fermi2024A` is taken by `fermi2024a`.
//!
//! The crate does no file access, so the search for attachments (`matchingKeyFiles`) is not ported here.

use std::collections::HashSet;

use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

use crate::ModelError;
use crate::model::{Bibliography, CitationKey, Entry, FieldValue, Person};
use crate::names::{parseName, spellName, splitNames};
use crate::tex::decodeTex;

/// Why a key cannot be generated, or why a key given by the user is refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum KeyError {
	/// The year field holds no four consecutive digits.
	#[error("the entry has no four-digit year to generate a key from")]
	NoYear,
	/// Every suffix from `a` to `z` is taken. The argument is the key without suffix.
	#[error("no suffix from a to z is free after {0:?}")]
	NoFreeSuffix(String),
	/// A key given by the user is empty.
	#[error("the citation key is empty")]
	Empty,
	/// A key given by the user contains a character that BibTeX or the LaTeX round trip does not allow.
	#[error("the citation key {key:?} contains {character:?}, which is not allowed")]
	Forbidden { key: String, character: char },
	#[error(transparent)]
	Model(#[from] ModelError),
}

/// Keys in use, compared without regard to case.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KeySet(HashSet<String>);

impl KeySet {
	/// The keys of the entries of `bibliography`.
	pub fn fromBibliography(bibliography: &Bibliography) -> Self {
		let mut set = Self::default();
		for entry in bibliography.entries() {
			set.insert(entry.key().asStr());
		}
		set
	}

	pub fn insert(&mut self, key: &str) {
		self.0.insert(key.to_lowercase());
	}

	pub fn contains(&self, key: &str) -> bool {
		self.0.contains(&key.to_lowercase())
	}
}

/// Collaborations whose token is not derived from their words. The keys are spelt as the words of [`foldWords`] (hyphens and signs become spaces), and the order is the order of Zettel.jl.
const knownCollaborations: &[(&str, &str)] = &[
	("argo-ybj", "argoybj"),
	("baikal-gvd", "baikalgvd"),
	("chime-frb", "chimefrb"),
	("dark energy survey", "des"),
	("eas-top", "eastop"),
	("fermi lat", "fermi"),
	("fermi large area telescope", "fermi"),
	("jem-euso", "jemeuso"),
	("kg", "kascadegrande"),
	("kascade grande", "kascadegrande"),
	("ligo scientific", "ligo"),
	("minos+", "minosplus"),
	("muon g-2", "muong2"),
	("pierre auger", "auger"),
	("rno-g", "rnog"),
	("super-kamiokande", "superkamiokande"),
	("telescope array", "ta"),
	("tibet asgamma", "tibet"),
	("tibet as", "tibet"),
	("tpc/two-gamma", "tpctwogamma"),
	("virgo", "virgo"),
];

/// Words that are not part of the name of a collaboration.
const collaborationWords: &[&str] = &["collaboration", "collaborations", "consortium", "consortia", "team", "experiment", "project", "group", "the"];

/// The base token of a generated key: the collaboration token if [`usesCollaboration`], and otherwise the author token.
pub fn baseToken(entry: &Entry, bibliography: &Bibliography) -> String {
	let collaboration = if usesCollaboration(entry, bibliography) { collaborationToken(entry, bibliography) } else { None };
	collaboration.map_or_else(|| authorToken(entry, bibliography), |(token, _)| token)
}

/// The token of the first author's surname, with its particles (`van der Waals` gives `vanderwaals`). A literal name, such as an institution, is used whole. `entry` if there is no author.
pub fn authorToken(entry: &Entry, bibliography: &Bibliography) -> String {
	match firstName(entry, bibliography, "author", false) {
		Some(Person::Personal(name)) => {
			let surname = match name.prefix() {
				Some(prefix) if !prefix.is_empty() => format!("{prefix} {}", name.family()),
				_ => name.family().to_owned(),
			};
			cleanKeyToken(&decodeTex(&surname))
		}
		Some(Person::Literal(name)) => cleanKeyToken(&decodeTex(stripOuterBraces(name.asStr()))),
		None => "entry".to_owned(),
	}
}

/// The collaboration token and the display name of the first collaboration, or `None` if the entry has no collaboration.
pub fn collaborationToken(entry: &Entry, bibliography: &Bibliography) -> Option<(String, String)> {
	let person = firstName(entry, bibliography, "collaboration", true)?;
	let spelling = match &person {
		Person::Literal(name) => name.asStr().to_owned(),
		Person::Personal(_) => spellName(&person),
	};
	let display = decodeTex(stripOuterBraces(&spelling));
	Some((collaborationTokenOf(&display), display))
}

/// The four-digit year that generated keys use: the first run of four digits in `year`.
pub fn yearToken(entry: &Entry, bibliography: &Bibliography) -> Result<String, KeyError> {
	let text = textOf(entry, bibliography, "year").ok_or(KeyError::NoYear)?;
	text.as_bytes().windows(4).position(|window| window.iter().all(u8::is_ascii_digit)).map(|i| text[i..i + 4].to_owned()).ok_or(KeyError::NoYear)
}

/// Whether the collaboration token takes precedence over the author. It needs a collaboration, and no `onbehalf` field that is truthy.
pub fn usesCollaboration(entry: &Entry, bibliography: &Bibliography) -> bool {
	if collaborationToken(entry, bibliography).is_none() {
		return false;
	}
	if entry.get("onbehalf").is_none() {
		return true;
	}
	let onbehalf = textOf(entry, bibliography, "onbehalf").unwrap_or_default();
	!isTrue(&onbehalf)
}

/// The first key `base`, `year` and a suffix from `a` to `z` that is not in `taken`.
pub fn nextAvailableKey(base: &str, year: &str, taken: &KeySet) -> Result<CitationKey, KeyError> {
	for suffix in 'a'..='z' {
		let key = format!("{base}{year}{suffix}");
		if !taken.contains(&key) {
			return Ok(CitationKey::new(key)?);
		}
	}
	Err(KeyError::NoFreeSuffix(format!("{base}{year}")))
}

/// A generated key for `entry`, which is not in `taken`.
pub fn generateKey(entry: &Entry, bibliography: &Bibliography, taken: &KeySet) -> Result<CitationKey, KeyError> {
	let base = baseToken(entry, bibliography);
	let year = yearToken(entry, bibliography)?;
	nextAvailableKey(&base, &year, taken)
}

/// Whether `key` has the form of a generated key: lowercase letters, four digits, and one lowercase letter, as in `smith2024a`. Surrounding white space is ignored.
pub fn isGeneratedKey(key: &str) -> bool {
	match key.trim().as_bytes() {
		[base @ .., d1, d2, d3, d4, suffix] => {
			!base.is_empty() && base.iter().all(u8::is_ascii_lowercase) && [d1, d2, d3, d4].iter().all(|d| d.is_ascii_digit()) && suffix.is_ascii_lowercase()
		}
		_ => false,
	}
}

/// A key given by the user, as with `--forceKey`. It need not follow the generated form, but it must not be empty and must not contain white space or the characters that break BibTeX or the `\cite` round trip: `{}(),"#%\=~`. Surrounding white space is removed.
pub fn checkForcedKey(key: &str) -> Result<CitationKey, KeyError> {
	let text = key.trim();
	if text.is_empty() {
		return Err(KeyError::Empty);
	}
	if let Some(character) = text.chars().find(|&c| isForbiddenInKey(c)) {
		return Err(KeyError::Forbidden { key: text.to_owned(), character });
	}
	Ok(CitationKey::new(text)?)
}

/// A key candidate from the `file` field: the stem of the first `.pdf` or `.djvu` attachment. Returns `None` if there is none, and does not check that it is a valid key.
pub fn keyFromFileField(entry: &Entry, bibliography: &Bibliography) -> Option<String> {
	let text = textOf(entry, bibliography, "file")?;
	let files = decodeTex(stripOuterBraces(&text));
	for attachment in files.split(';') {
		let chunk = attachment.trim();
		if chunk.is_empty() {
			continue;
		}
		let Some(path) = attachmentPath(chunk) else {
			continue;
		};
		let stem = fileStem(path).trim();
		if !stem.is_empty() {
			return Some(stem.to_owned());
		}
	}
	None
}

// ----------------------------------------------------------------------------------------------- //
// Private helpers.

/// The first person of the name field `field`. A macro is expanded first.
fn firstName(entry: &Entry, bibliography: &Bibliography, field: &str, collaboration: bool) -> Option<Person> {
	match entry.get(field)? {
		FieldValue::Names(list) => list.names().first().cloned(),
		value => {
			let text = bibliography.resolve(value).ok()?;
			let part = splitNames(&text).into_iter().find(|part| !part.is_empty())?;
			parseName(part, collaboration).ok()
		}
	}
}

/// The text of a field, with a macro expanded. `None` if the field is absent or holds names.
fn textOf(entry: &Entry, bibliography: &Bibliography, field: &str) -> Option<String> {
	match entry.get(field)? {
		FieldValue::Names(_) => None,
		value => bibliography.resolve(value).ok(),
	}
}

/// The token of a collaboration from its display name.
fn collaborationTokenOf(display: &str) -> String {
	let normalised = foldWords(display);
	for (name, token) in knownCollaborations {
		let name = foldWords(name);
		if normalised == name || normalised.starts_with(&format!("{name} ")) {
			return (*token).to_owned();
		}
	}

	let tokens: Vec<&str> = normalised.split_whitespace().collect();
	let filtered: Vec<&str> = tokens.iter().copied().filter(|word| !collaborationWords.contains(word)).collect();
	let filtered = if filtered.is_empty() { tokens } else { filtered };

	match filtered.as_slice() {
		[] => "collab".to_owned(),
		[only] => cleanKeyToken(only),
		_ => {
			let initials: String = filtered.iter().filter_map(|word| word.chars().next()).collect();
			cleanKeyToken(&initials)
		}
	}
}

/// Lowercase ASCII letters and digits of `text`, with other characters (after removing combining marks) turned into single spaces. Hyphens, plus signs and slashes therefore separate words, as in `Muon g-2` giving `muon g 2`.
fn foldWords(text: &str) -> String {
	let folded: String = text.to_lowercase().nfd().filter(|&c| !is_combining_mark(c)).map(|c| if c.is_ascii_lowercase() || c.is_ascii_digit() { c } else { ' ' }).collect();
	folded.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Lowercase ASCII letters of `text` after removing diacritics, or `entry` if none remain.
fn cleanKeyToken(text: &str) -> String {
	let decomposed: String = text.trim().nfd().filter(|&c| !is_combining_mark(c)).collect();
	let letters: String = decomposed.to_lowercase().chars().filter(char::is_ascii_lowercase).collect();
	if letters.is_empty() { "entry".to_owned() } else { letters }
}

/// Whether a `onbehalf` value is truthy. The braces and TeX are removed first.
fn isTrue(value: &str) -> bool {
	let text = decodeTex(stripOuterBraces(value));
	matches!(text.trim().to_lowercase().as_str(), "1" | "true" | "t" | "yes" | "y" | "on")
}

/// Removes the braces that enclose the whole of `text`, one pair at a time, as Zettel.jl does. `{\v{S}}ar` keeps its braces, because the first brace does not close at the end.
fn stripOuterBraces(text: &str) -> &str {
	let mut text = text.trim();
	while let Some(inner) = text.strip_prefix('{').and_then(|t| t.strip_suffix('}')) {
		if !closesAtEnd(text) {
			break;
		}
		text = inner.trim();
	}
	text
}

/// Whether the first `{` of `text` is closed by its last character.
fn closesAtEnd(text: &str) -> bool {
	let mut depth = 0_usize;
	for (i, c) in text.char_indices() {
		match c {
			'{' => depth += 1,
			'}' => {
				depth = depth.saturating_sub(1);
				if depth == 0 {
					return i + c.len_utf8() == text.len();
				}
			}
			_ => {}
		}
	}
	false
}

fn isForbiddenInKey(c: char) -> bool {
	c.is_whitespace() || "{}(),\"#%\\=~".contains(c) || c == '\u{feff}'
}

/// The path of one attachment `chunk`, which is `path`, `description:path:type`, or text in which a path ends in `.pdf` or `.djvu`.
fn attachmentPath(chunk: &str) -> Option<&str> {
	let byToken = chunk.split(':').map(str::trim).find(|token| hasDocumentExtension(token));
	if byToken.is_some() {
		return byToken;
	}

	// Otherwise the text from the last `:` before the first extension, through that extension.
	let lower = chunk.to_ascii_lowercase();
	let (startOfExt, ext) = [".pdf", ".djvu"].iter().filter_map(|ext| lower.find(ext).map(|i| (i, *ext))).min()?;
	let start = chunk[..startOfExt].rfind(':').map_or(0, |i| i + 1);
	let end = startOfExt + ext.len();
	(startOfExt > start).then(|| &chunk[start..end])
}

fn hasDocumentExtension(text: &str) -> bool {
	let lower = text.to_ascii_lowercase();
	lower.ends_with(".pdf") || lower.ends_with(".djvu")
}

/// The file name without its directory and its last extension, as `splitext(basename(x))` gives it in Julia. A name that starts with a dot keeps the dot.
fn fileStem(path: &str) -> &str {
	let name = path.rsplit('/').next().unwrap_or(path);
	match name.rfind('.') {
		Some(i) if i > 0 => &name[..i],
		_ => name,
	}
}

// ----------------------------------------------------------------------------------------------- //
// Tests.

#[cfg(test)]
mod tests {
	use super::*;
	use crate::{Format, ParseOptions, parse};

	/// The fixture rows of `fixtures/tables/keys.json`, copied from `test/keys.jl`.
	const fixtureText: &str = include_str!("../../../../fixtures/tables/keys.json");

	/// A bibliography holding one `@article` with the given collaboration and year, the collaboration as the raw value of its field.
	fn bibliographyWith(collaboration: &str, year: &str) -> Bibliography {
		let text = format!("@article{{x, collaboration = {{{collaboration}}}, year = {{{year}}}}}");
		parseBib(&text)
	}

	fn parseBib(text: &str) -> Bibliography {
		parse(text.as_bytes(), Format::Bibtex, &ParseOptions::default()).expect("the test input is valid BibTeX").value
	}

	fn tokenOf(text: &str) -> String {
		let bibliography = parseBib(text);
		let entry = &bibliography.entries()[0];
		collaborationToken(entry, &bibliography).map(|(token, _)| token).unwrap_or_else(|| "none".to_owned())
	}

	fn collaborationOf(name: &str) -> String {
		tokenOf(&format!("@article{{x, collaboration = {{{name}}}, year = {{2024}}}}"))
	}

	fn jsonString<'a>(row: &'a serde_json::Value, field: &str) -> Option<&'a str> {
		row.get(field).and_then(serde_json::Value::as_str)
	}

	fn existingKeys(row: &serde_json::Value) -> KeySet {
		let mut taken = KeySet::default();
		for key in row["existingKeys"].as_array().into_iter().flatten() {
			taken.insert(key.as_str().expect("keys are strings"));
		}
		taken
	}

	#[test]
	fn fixtureRowsMatchZettelJl() {
		let document: serde_json::Value = serde_json::from_str(fixtureText).unwrap();
		let mut failures = Vec::new();

		for row in document["cases"].as_array().unwrap() {
			let id = jsonString(row, "id").unwrap();
			let expectedToken = jsonString(row, "expectedToken");
			let expectedKey = jsonString(row, "expectedKey");

			let bibliography = if let Some(text) = jsonString(row, "inputBibtex") {
				parseBib(text)
			} else {
				let input = &row["input"];
				bibliographyWith(jsonString(input, "collaboration").unwrap_or(""), jsonString(input, "year").unwrap_or(""))
			};
			let entry = &bibliography.entries()[0];

			if let Some(expected) = expectedToken {
				let token = collaborationToken(entry, &bibliography).map(|(t, _)| t);
				if token.as_deref() != Some(expected) {
					failures.push(format!("{id}: token {token:?}, expected {expected:?}"));
				}
			}
			if let Some(expected) = expectedKey {
				match generateKey(entry, &bibliography, &existingKeys(row)) {
					Ok(key) if key.asStr() == expected => {}
					other => failures.push(format!("{id}: key {other:?}, expected {expected:?}")),
				}
			}
		}

		assert!(failures.is_empty(), "fixture rows failing:\n{}", failures.join("\n"));
	}

	#[test]
	fn hyphenatedAndPunctuatedCollaborationsUseTheirTableToken() {
		// Inventory bug 8: the table keys were never matched, because the input lost its hyphens before the comparison.
		let cases = [
			("Muon g-2 Collaboration", "muong2"),
			("Super-Kamiokande Collaboration", "superkamiokande"),
			("CHIME-FRB Collaboration", "chimefrb"),
			("ARGO-YBJ Collaboration", "argoybj"),
			("JEM-EUSO Collaboration", "jemeuso"),
			("Baikal-GVD Collaboration", "baikalgvd"),
			("RNO-G Collaboration", "rnog"),
			("EAS-TOP Collaboration", "eastop"),
			("MINOS+ Collaboration", "minosplus"),
			("TPC/Two-Gamma Collaboration", "tpctwogamma"),
		];
		for (name, token) in cases {
			assert_eq!(collaborationOf(name), token, "{name}");
		}
	}

	#[test]
	fn unlistedHyphenatedCollaborationsUseTheirWords() {
		// Not in the table: the words, without the stop words, give initials.
		assert_eq!(collaborationOf("Foo-Bar Survey Collaboration"), "fbs");
		assert_eq!(collaborationOf("Pierre Auger Collaboration"), "auger");
	}

	#[test]
	fn suffixesAreFreeInOrderAndIgnoreCase() {
		let mut taken = KeySet::default();
		taken.insert("Fermi2024A");
		let key = nextAvailableKey("fermi", "2024", &taken).unwrap();
		assert_eq!(key.asStr(), "fermi2024b");

		for suffix in 'a'..='z' {
			taken.insert(&format!("fermi2024{suffix}"));
		}
		assert!(matches!(nextAvailableKey("fermi", "2024", &taken), Err(KeyError::NoFreeSuffix(_))));
	}

	#[test]
	fn generatedKeyPattern() {
		assert!(isGeneratedKey("smith2024a"));
		assert!(isGeneratedKey(" tibet2006b "));
		assert!(!isGeneratedKey("Smith2024a"));
		assert!(!isGeneratedKey("smith2024"));
		assert!(!isGeneratedKey("smith2024ab"));
		assert!(!isGeneratedKey("2024a"));
	}

	#[test]
	fn forcedKeysAreChecked() {
		assert_eq!(checkForcedKey("myKey22026a").unwrap().asStr(), "myKey22026a");
		assert_eq!(checkForcedKey("  2004A&A...424..747T ").unwrap().asStr(), "2004A&A...424..747T");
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
			let bibliography = parseBib(text);
			let entry = &bibliography.entries()[0];
			generateKey(entry, &bibliography, &KeySet::default()).unwrap().to_string()
		};
		assert_eq!(key(&text("true")), "doe2024a");
		assert_eq!(key(&text("no")), "virgo2024a");
	}

	#[test]
	fn keyFromTheFileField() {
		let key = |file: &str| {
			let bibliography = parseBib(&format!("@article{{x, year = {{2024}}, file = {{{file}}}}}"));
			keyFromFileField(&bibliography.entries()[0], &bibliography)
		};
		assert_eq!(key("Paper:/lib/files/smith2024a.pdf:application/pdf").as_deref(), Some("smith2024a"));
		assert_eq!(key("notes.txt").as_deref(), None);
		assert_eq!(key("/lib/my.paper.djvu;/lib/other.pdf").as_deref(), Some("my.paper"));
	}

	#[test]
	fn collaborationFromAMacro() {
		let bibliography = parseBib(
			"@string{pa = \"Pierre Auger\"}\n\
             @article{x, collaboration = pa # \" Collaboration\", year = {2024}}",
		);
		let entry = &bibliography.entries()[0];
		assert_eq!(generateKey(entry, &bibliography, &KeySet::default()).unwrap().asStr(), "auger2024a");
	}
}
