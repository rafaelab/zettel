//! `.bbl` files.

use std::collections::{HashMap, HashSet};

use super::escape::{self, Notes};
use super::{AuxData, Labels, Order, Style, Variant};
use crate::formats::bibtex::isTexField;
use crate::model::Expansion;
use crate::names::spellName;
use crate::tex::decodeTex;
use crate::{Bibliography, Diagnostic, Entry, Failure, FieldValue, NameFields, Parsed, Person, Severity};


// --------------------------------------------------------------------------------------------- //
//                                             types                                             //
// --------------------------------------------------------------------------------------------- //


/// The fields that the `full` variant writes first.
const preferredFields: [&str; 13] = ["author", "title", "journal", "booktitle", "publisher", "year", "volume", "number", "pages", "doi", "url", "isbn", "note"];


// --------------------------------------------------------------------------------------------- //
//
/// A `.bbl` file and the keys that went into it.
///
/// # Fields
/// - `text`: the text of the `.bbl` file, its lines joined by line feeds and ending with one.
/// - `used`: the cited keys that a library has, in citation order.
/// - `absent`: the cited keys that no library has, in citation order.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Bbl {
	pub text: String,
	pub used: Vec<String>,
	pub absent: Vec<String>,
}


// --------------------------------------------------------------------------------------------- //
//
/// An entry with the library that defines its macros.
///
/// `library` is the library that the entry came from, which defines the macros of its values, and `entry` is the entry itself.
#[derive(Clone, Copy)]
struct Found<'a> {
	library: &'a Bibliography,
	entry: &'a Entry,
}


// --------------------------------------------------------------------------------------------- //
//                                             writer                                            //
// --------------------------------------------------------------------------------------------- //


/// The state of one [`renderBbl`] call: the warnings so far and the macro expansion.
///
/// `diagnostics` collects the warnings, and `expansion` is the state that [`Bibliography::resolveWithin`] uses for macro expansion.
struct Writer {
	diagnostics: Vec<Diagnostic>,
	expansion: Expansion,
}


impl Writer {
	/// Records a diagnostic for an entry, and for one of its fields when a field is given.
	///
	/// # Inputs
	/// - `code`: the code of the diagnostic, such as `bbl.absent`.
	/// - `severity`: whether the diagnostic is a warning or an error.
	/// - `message`: the text of the diagnostic.
	/// - `key`: the key of the entry that the diagnostic concerns.
	/// - `field`: the field that the diagnostic concerns, if any.
	fn report(&mut self, code: &'static str, severity: Severity, message: impl Into<String>, key: &str, field: Option<&str>) {
		let mut diagnostic = Diagnostic::new(code, severity, message).attachEntry(key);
		if let Some(field) = field {
			diagnostic = diagnostic.attachField(field);
		}
		self.diagnostics.push(diagnostic);
	}

	/// Records a warning for each repair in `notes`, for the entry and field given.
	///
	/// Each kind of repair gives one warning.
	/// Non-ASCII characters that LaTeX may not know give one warning that lists them all.
	///
	/// # Inputs
	/// - `notes`: the repairs made to a value.
	/// - `key`: the key of the entry that the value belongs to.
	/// - `field`: the field that the value belongs to, if any.
	fn reportNotes(&mut self, notes: Notes, key: &str, field: Option<&str>) {
		let mut warn = |found: bool, code, message: String| {
			if found {
				self.report(code, Severity::Warning, message, key, field);
			}
		};
		let message = "a brace without a partner is printed as a brace".to_owned();
		warn(notes.braces, "bbl.unbalancedBrace", message);
		let message = "a `$` without a partner is printed as a dollar sign".to_owned();
		warn(notes.dollar, "bbl.unmatchedDollar", message);
		let message = "a math delimiter without a partner is printed as written".to_owned();
		warn(notes.delimiter, "bbl.unmatchedDelimiter", message);
		let message = "a final backslash is printed as a backslash".to_owned();
		warn(notes.backslash, "bbl.loneBackslash", message);
		let message = "control characters, which TeX cannot read, are left out".to_owned();
		warn(notes.control, "bbl.controlCharacter", message);
		let message = format!("LaTeX may not know {:?}, which have no TeX command here", String::from_iter(&notes.unknown));
		warn(! notes.unknown.is_empty(), "bbl.nonAscii", message);
	}

	/// The plain text of a field: names joined by `and`, macros expanded.
	///
	/// A name list gives each name as [`spellName`] writes it, with `others` added when the list is truncated.
	/// Any other value has its macros expanded by the library that the entry came from.
	///
	/// # Inputs
	/// - `found`: the entry and its library.
	/// - `name`: the field to read.
	///
	/// # Output
	/// Returns the text of the field, or an empty string when the entry has no such field.
	///
	/// # Errors
	/// Returns [`Failure`] when a macro cannot be expanded.
	fn getText(&mut self, found: Found, name: &str) -> Result<String, Failure> {
		return Ok(match found.entry.get(name) {
			None => String::new(),
			Some(FieldValue::Names(list)) => {
				let mut names: Vec<String> = list.getNames().iter().map(spellName).collect();
				if list.isTruncated() {
					names.push("others".to_owned());
				}
				names.join(" and ")
			}
			Some(value) => found.library.resolveWithin(value, &mut self.expansion).map_err(Diagnostic::from)?,
		});
	}

	/// The TeX of a field, empty if the entry has none or it is blank.
	///
	/// The text is escaped with [`escape::escapeTex`] for name lists, for fields that hold TeX, for `year`, and for the fields that `NameFields` lists.
	/// Other fields are escaped with [`escape::escapeLiteral`].
	/// Repairs are reported against the field.
	///
	/// # Inputs
	/// - `found`: the entry and its library.
	/// - `name`: the field to write.
	///
	/// # Output
	/// Returns the escaped text, or an empty string when the field is missing or blank.
	///
	/// # Errors
	/// Returns [`Failure`] when the plain text of the field cannot be read, see [`Writer::getText`].
	fn getTexField(&mut self, found: Found, name: &str) -> Result<String, Failure> {
		let text = self.getText(found, name)?;
		if text.trim().is_empty() {
			return Ok(String::new());
		}
		let mut notes = Notes::default();
		let names = matches!(found.entry.get(name), Some(FieldValue::Names(_)));
		let out = if names || isTexField(name) || name.eq_ignore_ascii_case("year") || NameFields::default().hasName(name) { escape::escapeTex(&text, &mut notes) } else { escape::escapeLiteral(&text, &mut notes) };
		self.reportNotes(notes, found.entry.getKey().getStr(), Some(name));
		return Ok(out);
	}

	/// The TeX of an entry with every field as `name: value`, the fields of `preferredFields` first.
	///
	/// Empty fields are left out.
	/// The fields of `preferredFields` come first, in that order, and the others follow in the order of the entry.
	/// Each name is written in lower case.
	/// The parts are joined by `; ` and end with a full stop.
	/// An entry with no non-blank field reads `Unformatted entry.`.
	///
	/// # Inputs
	/// - `found`: the entry and its library.
	///
	/// # Output
	/// Returns the TeX of the entry.
	///
	/// # Errors
	/// Returns [`Failure`] when a field cannot be read, see [`Writer::getTexField`].
	fn formatFull(&mut self, found: Found) -> Result<String, Failure> {
		let others = found.entry.getFields().iter().map(|(name, _)| name);
		let others = others.filter(|n| ! preferredFields.iter().any(|p| p.eq_ignore_ascii_case(n)));
		let mut parts = Vec::new();
		for name in preferredFields.into_iter().chain(others) {
			let value = self.getTexField(found, name)?;
			if ! value.is_empty() {
				let mut notes = Notes::default();
				let label = escape::escapeLiteral(&name.to_ascii_lowercase(), &mut notes);
				self.reportNotes(notes, found.entry.getKey().getStr(), Some(name));
				parts.push(format!("{label}: {value}"));
			}
		}
		return Ok(if parts.is_empty() { "Unformatted entry.".to_owned() } else { format!("{}.", parts.join("; ")) });
	}

	/// The TeX of an entry in the plain form: authors, title, and publication data, by entry type.
	///
	/// The entry type is compared in lower case.
	/// An `article` gives its title, then its journal in italics with the volume, followed by the number in parentheses if both are present, the pages after a colon, and the year.
	/// Without a journal it gives the year alone.
	/// A `book` gives its title in italics, then the publisher and the year.
	/// `inproceedings` and `incollection` give their title, then `In` the booktitle in italics with the pages and the year.
	/// Without a booktitle they give the year alone.
	/// Any other type gives its title, year, and note.
	///
	/// Each sentence ends with a full stop, and the sentences are joined by spaces.
	/// Only the other types with no text read `Unformatted entry.`.
	///
	/// # Inputs
	/// - `found`: the entry and its library.
	///
	/// # Output
	/// Returns the TeX of the entry.
	///
	/// # Errors
	/// Returns [`Failure`] when a field cannot be read, see [`Writer::getTexField`].
	fn formatPlain(&mut self, found: Found) -> Result<String, Failure> {
		let author = self.getTexField(found, "author")?;
		let title = self.getTexField(found, "title")?;
		let year = self.getTexField(found, "year")?;
		let mut parts = Vec::new();
		let sentence = |parts: &mut Vec<String>, text: &str| {
			if ! text.is_empty() {
				parts.push(format!("{text}."));
			}
		};
		sentence(&mut parts, &author);
		match found.entry.getEntryType().getStr().to_ascii_lowercase().as_str() {
			"article" => {
				sentence(&mut parts, &title);
				let journal = self.getTexField(found, "journal")?;
				if journal.is_empty() {
					sentence(&mut parts, &year);
				} else {
					let mut out = format!("\\emph{{{journal}}}");
					let volume = self.getTexField(found, "volume")?;
					if ! volume.is_empty() {
						out = format!("{out}, {volume}");
						let number = self.getTexField(found, "number")?;
						if ! number.is_empty() {
							out = format!("{out}({number})");
						}
					}
					let pages = self.getTexField(found, "pages")?;
					if ! pages.is_empty() {
						out = format!("{out}:{pages}");
					}
					if ! year.is_empty() {
						out = format!("{out}, {year}");
					}
					sentence(&mut parts, &out);
				}
			}
			"book" => {
				if ! title.is_empty() {
					parts.push(format!("\\emph{{{title}}}."));
				}
				let mut published = vec![self.getTexField(found, "publisher")?, year];
				published.retain(|p| ! p.is_empty());
				sentence(&mut parts, &published.join(", "));
			}
			"inproceedings" | "incollection" => {
				sentence(&mut parts, &title);
				let booktitle = self.getTexField(found, "booktitle")?;
				if booktitle.is_empty() {
					sentence(&mut parts, &year);
				} else {
					let mut out = format!("In \\emph{{{booktitle}}}");
					let pages = self.getTexField(found, "pages")?;
					if ! pages.is_empty() {
						out = format!("{out}, pp. {pages}");
					}
					if ! year.is_empty() {
						out = format!("{out}, {year}");
					}
					sentence(&mut parts, &out);
				}
			}
			_ => {
				sentence(&mut parts, &title);
				sentence(&mut parts, &year);
				let note = self.getTexField(found, "note")?;
				sentence(&mut parts, &note);
				if parts.is_empty() {
					parts.push("Unformatted entry.".to_owned());
				}
			}
		}
		return Ok(parts.join(" "));
	}

	/// The label of the `alpha` styles.
	///
	/// The label is the first three characters of the first author's name, with any prefix in front of the family name, followed by the last two characters of the year.
	/// Before they are taken, both are stripped of TeX markup by `bare`: a control word loses its name, and braces and `$` are dropped.
	/// The label is escaped with [`escape::escapeLabel`], and wrapped in braces when it contains `]`.
	/// The key is the label where there is no author name list, including an author written with a macro, or where the name strips to nothing.
	///
	/// # Inputs
	/// - `found`: the entry and its library, or `None` for a key that no library has.
	/// - `key`: the key, which is the label when there is no author.
	///
	/// # Output
	/// Returns the label for the optional argument of `\bibitem`.
	///
	/// # Errors
	/// Returns [`Failure`] when the year cannot be read, see [`Writer::getText`].
	fn buildAlphaLabel(&mut self, found: Option<Found>, key: &str) -> Result<String, Failure> {
		// Without TeX markup, so that no group or command is cut in two.
		let bare = |text: &str| {
			let text = decodeTex(text);
			let mut words = text.split('\\');
			let mut out = words.next().unwrap_or_default().to_owned();
			for word in words {
				out.push_str(word.trim_start_matches(|c: char| c.is_ascii_alphabetic()));
			}
			out.retain(|c| ! matches!(c, '{' | '}' | '$'));
			return out.trim().to_owned();
		};
		let mut label = String::new();
		if let Some(found) = found {
			let first = match found.entry.get("author") {
				Some(FieldValue::Names(list)) => list.getNames().first().map(|p| match p {
					Person::Literal(name) => name.getStr().to_owned(),
					Person::Personal(name) => match name.getPrefix() {
						Some(prefix) => format!("{prefix} {}", name.getFamily()),
						None => name.getFamily().to_owned(),
					},
				}),
				_ => None,
			};
			label = bare(&first.unwrap_or_default()).chars().take(3).collect();
			if ! label.is_empty() {
				let year: Vec<char> = bare(&self.getText(found, "year")?).chars().collect();
				label.extend(&year[year.len().saturating_sub(2) ..]);
			}
		}
		if label.is_empty() {
			label = key.to_owned();
		}
		let mut notes = Notes::default();
		let label = escape::escapeLabel(&label, &mut notes);
		self.reportNotes(notes, key, None);
		// Braces keep a `]` from ending the argument.
		return Ok(if label.contains(']') { format!("{{{label}}}") } else { label });
	}

	/// The preambles of the libraries, expanded, each once.
	///
	/// A preamble whose braces do not balance is left out, with a warning.
	/// A backslash escapes the character after it when the braces are counted.
	/// The preambles keep the order of the libraries, and a preamble that is already listed is not repeated.
	///
	/// # Inputs
	/// - `libraries`: the libraries, in order.
	///
	/// # Output
	/// Returns the expanded preambles that are kept.
	///
	/// # Errors
	/// Returns [`Failure`] when a macro in a preamble cannot be expanded.
	fn collectPreambles(&mut self, libraries: &[&Bibliography]) -> Result<Vec<String>, Failure> {
		let mut out: Vec<String> = Vec::new();
		for library in libraries {
			for value in library.getPreambles() {
				let text = library.resolveWithin(value, &mut self.expansion).map_err(Diagnostic::from)?;
				let mut depth = Some(0_usize);
				let mut chars = text.chars();
				while let Some(c) = chars.next() {
					match c {
						'\\' => {
							chars.next();
						}
						'{' => depth = depth.map(|d| d + 1),
						'}' => depth = depth.and_then(|d| d.checked_sub(1)),
						_ => {}
					}
				}
				if depth != Some(0) {
					let message = format!("the preamble {text:?} has unbalanced braces: left out");
					let code = "bbl.unbalancedPreamble";
					self.diagnostics.push(Diagnostic::new(code, Severity::Warning, message));
				} else if ! out.contains(&text) {
					out.push(text);
				}
			}
		}
		return Ok(out);
	}
}


// --------------------------------------------------------------------------------------------- //
//                                            writing                                            //
// --------------------------------------------------------------------------------------------- //


/// Writes the `.bbl` for what `aux` cites, taking the entries from `libraries` and their preambles with them.
///
/// Keys are compared exactly.
/// A key that no library has gives a placeholder item and is listed in [`Bbl::absent`].
///
/// # Inputs
/// - `aux`: the data of the `.aux` file.
/// - `libraries`: the libraries that give the entries and their preambles, in order.
/// - `style`: the order, labels, and text of the items.
///
/// # Output
/// Returns the [`Bbl`] with the keys that were used and absent, and the warnings given while writing it, such as for an absent key, a repeated key, an unbalanced preamble, or an empty bibliography.
///
/// # Errors
/// Returns [`Failure`] for a `biblatex` file, for a key that LaTeX cannot take, and for a macro that cannot be expanded.
pub fn renderBbl(aux: &AuxData, libraries: &[&Bibliography], style: Style) -> Result<Parsed<Bbl>, Failure> {
	let mut writer = Writer { diagnostics: Vec::new(), expansion: Expansion::default() };
	if aux.biblatex {
		let message = "this `.aux` file is for biblatex, which does not read such a `.bbl`";
		return Err(Diagnostic::new("aux.biblatex", Severity::Error, message).into());
	}
	let (libraryKeys, entries) = _buildIndex(libraries, &mut writer);
	let keys = _collectCitedKeys(aux, &libraryKeys);
	let mut out = Bbl::default();
	let mut items = Vec::new();
	for key in keys {
		if key.contains(['%', '#', '\\', '{', '}']) {
			let message = format!("LaTeX cannot take the key {key:?} in `\\bibitem`");
			let diagnostic = Diagnostic::new("bbl.unusableKey", Severity::Error, message);
			return Err(diagnostic.attachEntry(key).into());
		}
		let found = entries.get(key).copied();
		if found.is_some() {
			out.used.push(key.to_owned());
		} else {
			out.absent.push(key.to_owned());
			let other = libraryKeys.iter().find(|k| k.eq_ignore_ascii_case(key));
			let message = match other {
				Some(other) => format!("no entry has this key; {other:?} differs only in case"),
				None => "no entry has this key".to_owned(),
			};
			writer.report("bbl.absent", Severity::Warning, message, key, None);
		}
		// Missing entries go last.
		let order = match (style.order, found) {
			(Order::Cite, _) => Default::default(),
			(Order::Alpha, None) => (true, String::new(), String::new(), String::new(), key),
			(Order::Alpha, Some(found)) => (false, writer.getText(found, "author")?.to_lowercase(), writer.getText(found, "year")?, writer.getText(found, "title")?.to_lowercase(), key),
		};
		items.push((order, key, found));
	}
	if style.order == Order::Alpha {
		items.sort_by(|a, b| a.0.cmp(&b.0));
	}

	let mut lines = writer.collectPreambles(libraries)?;
	if items.is_empty() {
		// LaTeX rejects an empty `thebibliography`.
		lines.push("% Nothing is cited.".to_owned());
		let message = "nothing is cited: no `thebibliography` is written";
		writer.diagnostics.push(Diagnostic::new("bbl.empty", Severity::Warning, message));
	} else {
		lines.push(format!("\\begin{{thebibliography}}{{{}}}", items.len()));
		for &(_, key, found) in &items {
			lines.push(String::new());
			lines.push(match style.labels {
				Labels::Numeric => format!("\\bibitem{{{key}}}"),
				Labels::Alpha => {
					format!("\\bibitem[{}]{{{key}}}", writer.buildAlphaLabel(found, key)?)
				}
			});
			lines.push(match found {
				Some(found) if style.variant == Variant::Full => writer.formatFull(found)?,
				Some(found) => writer.formatPlain(found)?,
				None => {
					let mut notes = Notes::default();
					let shown = escape::escapeLiteral(key, &mut notes);
					writer.reportNotes(notes, key, None);
					format!("Absent entry for {shown}.")
				}
			});
		}
		lines.push(String::new());
		lines.push("\\end{thebibliography}".to_owned());
	}
	out.text = lines.join("\n");
	out.text.push('\n');
	return Ok(Parsed { value: out, diagnostics: writer.diagnostics });
}


/// The entries of the libraries by key, and the keys in their order.
/// A later entry replaces an earlier one with the same key, which is reported.
///
/// # Inputs
/// - `libraries`: the libraries, in the order given.
/// - `writer`: receives a warning for each repeated key.
///
/// # Output
/// Returns the keys, each once, in the order they first occur, and a map from each key to its entry.
fn _buildIndex<'a>(libraries: &[&'a Bibliography], writer: &mut Writer) -> (Vec<&'a str>, HashMap<&'a str, Found<'a>>) {
	let mut keys = Vec::new();
	let mut entries = HashMap::new();
	for &library in libraries {
		for entry in library.getEntries() {
			let key = entry.getKey().getStr();
			if entries.insert(key, Found { library, entry }).is_some() {
				let message = "the key occurs more than once: the last entry is used";
				writer.report("bbl.duplicateKey", Severity::Warning, message, key, None);
			} else {
				keys.push(key);
			}
		}
	}
	return (keys, entries);
}


/// The keys to list: the citations, with every key of the libraries where `*` was cited.
///
/// The keys of `libraryKeys` are placed at the point where `\nocite{*}` occurred, in their order.
/// Without `\nocite{*}`, only the citations are listed.
///
/// # Inputs
/// - `aux`: the data of the `.aux` file.
/// - `libraryKeys`: the keys of the libraries, in order.
///
/// # Output
/// Returns the keys to list, each once, in the order of their first place.
fn _collectCitedKeys<'a>(aux: &'a AuxData, libraryKeys: &[&'a str]) -> Vec<&'a str> {
	let citations = aux.citations.iter().map(String::as_str);
	let Some(at) = aux.citeAll else {
		return citations.collect();
	};
	let at = at.min(aux.citations.len());
	let mut seen = HashSet::new();
	return citations.clone().take(at).chain(libraryKeys.iter().copied()).chain(citations.skip(at)).filter(|&key| seen.insert(key)).collect();
}


// --------------------------------------------------------------------------------------------- //
//                                            reading                                            //
// --------------------------------------------------------------------------------------------- //


/// The keys of the `\bibitem` commands of a `.bbl` file, each once, in order.
/// Comments are skipped.
/// A `.bbl` written by `biblatex` is an error.
///
/// # Inputs
/// - `text`: the text of the `.bbl` file.
///
/// # Output
/// Returns the keys, each once, in the order they first occur.
///
/// # Errors
/// Returns [`Failure`] when the file has a `\datalist{` command, which `biblatex` writes.
pub fn parseBblKeys(text: &str) -> Result<Vec<String>, Failure> {
	let mut keys = Vec::new();
	let mut seen = HashSet::new();
	let mut i = 0;
	while let Some(found) = text[i ..].find(['\\', '%']) {
		i += found;
		if text[i ..].starts_with('%') {
			i += text[i ..].find('\n').unwrap_or(text.len() - i);
			continue;
		}
		let command = &text[i + 1 ..];
		if command.starts_with("datalist{") {
			let message = "this `.bbl` file was written by biblatex, which is not supported";
			return Err(Diagnostic::new("bbl.biblatex", Severity::Error, message).into());
		}
		if let Some(key) = command.strip_prefix("bibitem").and_then(_getBibitemKey)
			&& seen.insert(key)
		{
			keys.push(key.to_owned());
		}
		// The backslash and the character that it escapes.
		i += 1 + command.chars().next().map_or(0, char::len_utf8);
	}
	return Ok(keys);
}


/// The key of a `\bibitem` whose name ends where `rest` begins.
///
/// An optional label in `[...]` is skipped first.
/// The key is the text of the brace group that follows, with white space around it removed.
/// It ends at the first `}`, and the search does not run past a `\bibitem`.
///
/// # Inputs
/// - `rest`: the text after `\bibitem`.
///
/// # Output
/// Returns `Some` with the key when it is not empty, or `None` when `rest` continues the command name or has no such brace group.
fn _getBibitemKey(rest: &str) -> Option<&str> {
	if rest.starts_with(|c: char| c.is_ascii_alphabetic()) {
		return None;
	}
	let mut rest = _skipBlank(rest);
	if let Some(optional) = rest.strip_prefix('[') {
		rest = _skipBlank(_skipOptional(optional)?);
	}
	let rest = rest.strip_prefix('{')?;
	// The key ends at the first `}`, and does not run over another item.
	let (end, _) = rest.match_indices(['}', '\\']).find(|&(i, found)| found == "}" || rest[i + 1 ..].starts_with("bibitem"))?;
	let key = rest[end ..].starts_with('}').then(|| &rest[.. end])?;
	return Some(key.trim()).filter(|k| ! k.is_empty());
}


/// Skips white space and comments.
///
/// A comment runs from `%` to the end of its line, including the line break.
///
/// # Inputs
/// - `text`: the text to skip from.
///
/// # Output
/// Returns the rest of `text` from its first character that is neither white space nor part of a comment.
fn _skipBlank(mut text: &str) -> &str {
	loop {
		text = text.trim_start();
		match text.strip_prefix('%') {
			Some(comment) => text = comment.split_once('\n').map_or("", |(_, rest)| rest),
			None => return text,
		}
	}
}


/// The text after the `]` that closes an optional argument, outside every brace group.
///
/// Comments and escaped characters are skipped while looking for the `]`.
/// An optional argument holds no item, so a `\bibitem` before the `]` ends the search.
///
/// # Inputs
/// - `text`: the text after the `[` of an optional argument.
///
/// # Output
/// Returns `Some` with the text after the `]`, or `None` when there is no such `]` or a `\bibitem` comes first.
fn _skipOptional(text: &str) -> Option<&str> {
	let mut depth = 0_usize;
	let mut chars = text.char_indices();
	while let Some((i, c)) = chars.next() {
		match c {
			// An optional argument holds no item: stopping here keeps the reading linear.
			'\\' if text[i + 1 ..].starts_with("bibitem") => return None,
			'\\' => {
				chars.next();
			}
			'%' => while chars.next().is_some_and(|(_, c)| c != '\n') {},
			'{' => depth += 1,
			'}' => depth = depth.saturating_sub(1),
			']' if depth == 0 => return Some(&text[i + 1 ..]),
			_ => {}
		}
	}
	return None;
}


// --------------------------------------------------------------------------------------------- //
