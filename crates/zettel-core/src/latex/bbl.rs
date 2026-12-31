//! `.bbl` files.

use std::collections::{HashMap, HashSet};

use super::escape::{self, Notes};
use super::{AuxData, Labels, Order, Style, Variant};
use crate::formats::bibtex::isTexField;
use crate::model::Expansion;
use crate::names::spellName;
use crate::tex::decodeTex;
use crate::{Bibliography, Diagnostic, Entry, Failure, FieldValue, NameFields, Parsed, Person, Severity};

/// The fields that the `full` variant writes first.
const preferredFields: [&str; 13] = ["author", "title", "journal", "booktitle", "publisher", "year", "volume", "number", "pages", "doi", "url", "isbn", "note"];

/// A `.bbl` file and the keys that went into it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Bbl {
	pub text: String,
	/// The cited keys that a library has, in citation order.
	pub used: Vec<String>,
	/// The cited keys that no library has, in citation order.
	pub absent: Vec<String>,
}

/// An entry with the library that defines its macros.
#[derive(Clone, Copy)]
struct Found<'a> {
	library: &'a Bibliography,
	entry: &'a Entry,
}

struct Writer {
	diagnostics: Vec<Diagnostic>,
	expansion: Expansion,
}

impl Writer {
	fn report(&mut self, code: &'static str, severity: Severity, message: impl Into<String>, key: &str, field: Option<&str>) {
		let mut diagnostic = Diagnostic::new(code, severity, message).inEntry(key);
		if let Some(field) = field {
			diagnostic = diagnostic.inField(field);
		}
		self.diagnostics.push(diagnostic);
	}

	fn notes(&mut self, notes: Notes, key: &str, field: Option<&str>) {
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
		warn(!notes.unknown.is_empty(), "bbl.nonAscii", message);
	}

	/// The plain text of a field: names joined by `and`, macros expanded.
	fn text(&mut self, found: Found, name: &str) -> Result<String, Failure> {
		Ok(match found.entry.get(name) {
			None => String::new(),
			Some(FieldValue::Names(list)) => {
				let mut names: Vec<String> = list.names().iter().map(spellName).collect();
				if list.isTruncated() {
					names.push("others".to_owned());
				}
				names.join(" and ")
			}
			Some(value) => found.library.resolveWithin(value, &mut self.expansion).map_err(Diagnostic::from)?,
		})
	}

	/// The TeX of a field, empty if the entry has none or it is blank.
	fn field(&mut self, found: Found, name: &str) -> Result<String, Failure> {
		let text = self.text(found, name)?;
		if text.trim().is_empty() {
			return Ok(String::new());
		}
		let mut notes = Notes::default();
		let names = matches!(found.entry.get(name), Some(FieldValue::Names(_)));
		let out = if names || isTexField(name) || name.eq_ignore_ascii_case("year") || NameFields::default().contains(name) {
			escape::tex(&text, &mut notes)
		} else {
			escape::literal(&text, &mut notes)
		};
		self.notes(notes, found.entry.key().asStr(), Some(name));
		Ok(out)
	}

	fn full(&mut self, found: Found) -> Result<String, Failure> {
		let others = found.entry.fields().iter().map(|(name, _)| name);
		let others = others.filter(|n| !preferredFields.iter().any(|p| p.eq_ignore_ascii_case(n)));
		let mut parts = Vec::new();
		for name in preferredFields.into_iter().chain(others) {
			let value = self.field(found, name)?;
			if !value.is_empty() {
				let mut notes = Notes::default();
				let label = escape::literal(&name.to_ascii_lowercase(), &mut notes);
				self.notes(notes, found.entry.key().asStr(), Some(name));
				parts.push(format!("{label}: {value}"));
			}
		}
		Ok(if parts.is_empty() { "Unformatted entry.".to_owned() } else { format!("{}.", parts.join("; ")) })
	}

	fn plain(&mut self, found: Found) -> Result<String, Failure> {
		let author = self.field(found, "author")?;
		let title = self.field(found, "title")?;
		let year = self.field(found, "year")?;
		let mut parts = Vec::new();
		let sentence = |parts: &mut Vec<String>, text: &str| {
			if !text.is_empty() {
				parts.push(format!("{text}."));
			}
		};
		sentence(&mut parts, &author);
		match found.entry.entryType().asStr().to_ascii_lowercase().as_str() {
			"article" => {
				sentence(&mut parts, &title);
				let journal = self.field(found, "journal")?;
				if journal.is_empty() {
					sentence(&mut parts, &year);
				} else {
					let mut out = format!("\\emph{{{journal}}}");
					let volume = self.field(found, "volume")?;
					if !volume.is_empty() {
						out = format!("{out}, {volume}");
						let number = self.field(found, "number")?;
						if !number.is_empty() {
							out = format!("{out}({number})");
						}
					}
					let pages = self.field(found, "pages")?;
					if !pages.is_empty() {
						out = format!("{out}:{pages}");
					}
					if !year.is_empty() {
						out = format!("{out}, {year}");
					}
					sentence(&mut parts, &out);
				}
			}
			"book" => {
				if !title.is_empty() {
					parts.push(format!("\\emph{{{title}}}."));
				}
				let mut published = vec![self.field(found, "publisher")?, year];
				published.retain(|p| !p.is_empty());
				sentence(&mut parts, &published.join(", "));
			}
			"inproceedings" | "incollection" => {
				sentence(&mut parts, &title);
				let booktitle = self.field(found, "booktitle")?;
				if booktitle.is_empty() {
					sentence(&mut parts, &year);
				} else {
					let mut out = format!("In \\emph{{{booktitle}}}");
					let pages = self.field(found, "pages")?;
					if !pages.is_empty() {
						out = format!("{out}, pp. {pages}");
					}
					if !year.is_empty() {
						out = format!("{out}, {year}");
					}
					sentence(&mut parts, &out);
				}
			}
			_ => {
				sentence(&mut parts, &title);
				sentence(&mut parts, &year);
				let note = self.field(found, "note")?;
				sentence(&mut parts, &note);
				if parts.is_empty() {
					parts.push("Unformatted entry.".to_owned());
				}
			}
		}
		Ok(parts.join(" "))
	}

	/// The label of the `alpha` styles, or the key where there is no author.
	fn alphaLabel(&mut self, found: Option<Found>, key: &str) -> Result<String, Failure> {
		// Without TeX markup, so that no group or command is cut in two.
		let bare = |text: &str| {
			let text = decodeTex(text);
			let mut words = text.split('\\');
			let mut out = words.next().unwrap_or_default().to_owned();
			for word in words {
				out.push_str(word.trim_start_matches(|c: char| c.is_ascii_alphabetic()));
			}
			out.retain(|c| !matches!(c, '{' | '}' | '$'));
			out.trim().to_owned()
		};
		let mut label = String::new();
		if let Some(found) = found {
			let first = match found.entry.get("author") {
				Some(FieldValue::Names(list)) => list.names().first().map(|p| match p {
					Person::Literal(name) => name.asStr().to_owned(),
					Person::Personal(name) => match name.prefix() {
						Some(prefix) => format!("{prefix} {}", name.family()),
						None => name.family().to_owned(),
					},
				}),
				_ => None,
			};
			label = bare(&first.unwrap_or_default()).chars().take(3).collect();
			if !label.is_empty() {
				let year: Vec<char> = bare(&self.text(found, "year")?).chars().collect();
				label.extend(&year[year.len().saturating_sub(2)..]);
			}
		}
		if label.is_empty() {
			label = key.to_owned();
		}
		let mut notes = Notes::default();
		let label = escape::label(&label, &mut notes);
		self.notes(notes, key, None);
		// Braces keep a `]` from ending the argument.
		Ok(if label.contains(']') { format!("{{{label}}}") } else { label })
	}

	fn preambles(&mut self, libraries: &[&Bibliography]) -> Result<Vec<String>, Failure> {
		let mut out: Vec<String> = Vec::new();
		for library in libraries {
			for value in library.preambles() {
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
				} else if !out.contains(&text) {
					out.push(text);
				}
			}
		}
		Ok(out)
	}
}

/// The entries of the libraries by key, and the keys in their order. A later entry replaces an earlier one with the same key, which is reported.
fn index<'a>(libraries: &[&'a Bibliography], writer: &mut Writer) -> (Vec<&'a str>, HashMap<&'a str, Found<'a>>) {
	let mut keys = Vec::new();
	let mut entries = HashMap::new();
	for &library in libraries {
		for entry in library.entries() {
			let key = entry.key().asStr();
			if entries.insert(key, Found { library, entry }).is_some() {
				let message = "the key occurs more than once: the last entry is used";
				writer.report("bbl.duplicateKey", Severity::Warning, message, key, None);
			} else {
				keys.push(key);
			}
		}
	}
	(keys, entries)
}

/// The keys to list: the citations, with every key of the libraries where `*` was cited.
fn cited<'a>(aux: &'a AuxData, libraryKeys: &[&'a str]) -> Vec<&'a str> {
	let citations = aux.citations.iter().map(String::as_str);
	let Some(at) = aux.citeAll else {
		return citations.collect();
	};
	let at = at.min(aux.citations.len());
	let mut seen = HashSet::new();
	citations.clone().take(at).chain(libraryKeys.iter().copied()).chain(citations.skip(at)).filter(|&key| seen.insert(key)).collect()
}

/// Writes the `.bbl` for what `aux` cites, taking the entries from `libraries` and their preambles with them.
///
/// Keys are compared exactly. A key that no library has gives a placeholder item and is listed in [`Bbl::absent`]. It fails for a `biblatex` file, for a key that LaTeX cannot take, and for a macro that cannot be expanded.
pub fn renderBbl(aux: &AuxData, libraries: &[&Bibliography], style: Style) -> Result<Parsed<Bbl>, Failure> {
	let mut writer = Writer { diagnostics: Vec::new(), expansion: Expansion::default() };
	if aux.biblatex {
		let message = "this `.aux` file is for biblatex, which does not read such a `.bbl`";
		return Err(Diagnostic::new("aux.biblatex", Severity::Error, message).into());
	}
	let (libraryKeys, entries) = index(libraries, &mut writer);
	let keys = cited(aux, &libraryKeys);
	let mut out = Bbl::default();
	let mut items = Vec::new();
	for key in keys {
		if key.contains(['%', '#', '\\', '{', '}']) {
			let message = format!("LaTeX cannot take the key {key:?} in `\\bibitem`");
			let diagnostic = Diagnostic::new("bbl.unusableKey", Severity::Error, message);
			return Err(diagnostic.inEntry(key).into());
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
			(Order::Alpha, Some(found)) => (false, writer.text(found, "author")?.to_lowercase(), writer.text(found, "year")?, writer.text(found, "title")?.to_lowercase(), key),
		};
		items.push((order, key, found));
	}
	if style.order == Order::Alpha {
		items.sort_by(|a, b| a.0.cmp(&b.0));
	}

	let mut lines = writer.preambles(libraries)?;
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
					format!("\\bibitem[{}]{{{key}}}", writer.alphaLabel(found, key)?)
				}
			});
			lines.push(match found {
				Some(found) if style.variant == Variant::Full => writer.full(found)?,
				Some(found) => writer.plain(found)?,
				None => {
					let mut notes = Notes::default();
					let shown = escape::literal(key, &mut notes);
					writer.notes(notes, key, None);
					format!("Absent entry for {shown}.")
				}
			});
		}
		lines.push(String::new());
		lines.push("\\end{thebibliography}".to_owned());
	}
	out.text = lines.join("\n");
	out.text.push('\n');
	Ok(Parsed { value: out, diagnostics: writer.diagnostics })
}

/// Skips white space and comments.
fn skipBlank(mut text: &str) -> &str {
	loop {
		text = text.trim_start();
		match text.strip_prefix('%') {
			Some(comment) => text = comment.split_once('\n').map_or("", |(_, rest)| rest),
			None => return text,
		}
	}
}

/// The text after the `]` that closes an optional argument, outside every brace group.
fn afterOptional(text: &str) -> Option<&str> {
	let mut depth = 0_usize;
	let mut chars = text.char_indices();
	while let Some((i, c)) = chars.next() {
		match c {
			// An optional argument holds no item: stopping here keeps the reading linear.
			'\\' if text[i + 1..].starts_with("bibitem") => return None,
			'\\' => {
				chars.next();
			}
			'%' => while chars.next().is_some_and(|(_, c)| c != '\n') {},
			'{' => depth += 1,
			'}' => depth = depth.saturating_sub(1),
			']' if depth == 0 => return Some(&text[i + 1..]),
			_ => {}
		}
	}
	None
}

/// The key of a `\bibitem` whose name ends where `rest` begins.
fn bibitemKey(rest: &str) -> Option<&str> {
	if rest.starts_with(|c: char| c.is_ascii_alphabetic()) {
		return None;
	}
	let mut rest = skipBlank(rest);
	if let Some(optional) = rest.strip_prefix('[') {
		rest = skipBlank(afterOptional(optional)?);
	}
	let rest = rest.strip_prefix('{')?;
	// The key ends at the first `}`, and does not run over another item.
	let (end, _) = rest.match_indices(['}', '\\']).find(|&(i, found)| found == "}" || rest[i + 1..].starts_with("bibitem"))?;
	let key = rest[end..].starts_with('}').then(|| &rest[..end])?;
	Some(key.trim()).filter(|k| !k.is_empty())
}

/// The keys of the `\bibitem` commands of a `.bbl` file, each once, in order. Comments are skipped. A `.bbl` written by `biblatex` is an error.
pub fn parseBblKeys(text: &str) -> Result<Vec<String>, Failure> {
	let mut keys = Vec::new();
	let mut seen = HashSet::new();
	let mut i = 0;
	while let Some(found) = text[i..].find(['\\', '%']) {
		i += found;
		if text[i..].starts_with('%') {
			i += text[i..].find('\n').unwrap_or(text.len() - i);
			continue;
		}
		let command = &text[i + 1..];
		if command.starts_with("datalist{") {
			let message = "this `.bbl` file was written by biblatex, which is not supported";
			return Err(Diagnostic::new("bbl.biblatex", Severity::Error, message).into());
		}
		if let Some(key) = command.strip_prefix("bibitem").and_then(bibitemKey)
			&& seen.insert(key)
		{
			keys.push(key.to_owned());
		}
		// The backslash and the character that it escapes.
		i += 1 + command.chars().next().map_or(0, char::len_utf8);
	}
	Ok(keys)
}
