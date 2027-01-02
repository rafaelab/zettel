//! What the providers share: reading JSON members, building names, and collecting an entry.

use serde_json::{Map, Value};
use zettel_core::names::{NameOptions, parseNameList};
use zettel_core::{CitationKey, Diagnostic, Entry, EntryType, FieldValue, NameList, Parsed, Person, Severity};

use crate::ProviderError;


// --------------------------------------------------------------------------------------------- //
//                                             types                                             //
// --------------------------------------------------------------------------------------------- //


/// A JSON object.
pub(crate) type Object = Map<String, Value>;


// --------------------------------------------------------------------------------------------- //
//                                          diagnostics                                          //
// --------------------------------------------------------------------------------------------- //


/// The diagnostics of one record, before its citation key is known.
#[derive(Default)]
pub(crate) struct Report(Vec<Diagnostic>);

impl Report {
	/// Adds a diagnostic.
	///
	/// # Inputs
	/// - `severity`: how serious it is.
	/// - `code`: its stable code.
	/// - `field`: the field of the entry concerned.
	/// - `message`: human-readable description.
	pub(crate) fn add(&mut self, severity: Severity, code: &'static str, field: &str, message: impl Into<String>) {
		self.0.push(Diagnostic::new(code, severity, message).attachField(field));
	}
}


// --------------------------------------------------------------------------------------------- //
//                                            values                                             //
// --------------------------------------------------------------------------------------------- //


/// Reads a string or number as trimmed text.
///
/// # Inputs
/// - `value`: the value, if present.
///
/// # Output
/// Returns `None` when the value is absent, blank, or neither a string nor a number.
pub(crate) fn getScalar(value: Option<&Value>) -> Option<String> {
	let text = match value? {
		Value::String(s) => s.trim().to_owned(),
		Value::Number(n) => n.to_string(),
		_ => return None,
	};
	return (! text.is_empty()).then_some(text);
}


/// Reads a string, number, or boolean as trimmed text.
///
/// # Inputs
/// - `value`: the value.
///
/// # Output
/// Returns `None` for `null`, an array, or an object.
fn _getPlain(value: &Value) -> Option<String> {
	return match value {
		Value::String(s) => Some(s.trim().to_owned()),
		Value::Number(n) => Some(n.to_string()),
		Value::Bool(b) => Some(b.to_string()),
		_ => None,
	};
}


// --------------------------------------------------------------------------------------------- //
//
/// Gets the array member `name`, empty when it is absent or not an array.
///
/// # Inputs
/// - `object`: the object to read.
/// - `name`: name of the member.
///
/// # Output
/// Returns the elements.
pub(crate) fn getArray<'a>(object: &'a Object, name: &str) -> &'a [Value] {
	return object.get(name).and_then(Value::as_array).map_or(&[], Vec::as_slice);
}


// --------------------------------------------------------------------------------------------- //
//
/// Reads the text of a provider value: trimmed, with character references decoded, and with markup and TeX commands reported.
///
/// # Inputs
/// - `value`: the value, if present.
/// - `field`: the field it goes to, for the diagnostics.
/// - `report`: receives the diagnostics.
///
/// # Output
/// Returns `None` when there is no text.
pub(crate) fn getProse(value: Option<&Value>, field: &str, report: &mut Report) -> Option<String> {
	let raw = getScalar(value)?;
	let text = decodeReferences(&raw);
	if text != raw {
		report.add(Severity::Info, "provider.decodedReference", field, "XML character references were decoded");
	}
	if _hasMarkup(&text) {
		report.add(Severity::Warning, "provider.markup", field, "the text holds markup, which is kept as written");
	}
	if _hasTexCommand(&text) {
		report.add(Severity::Warning, "provider.tex", field, "the text holds TeX commands, which LaTeX will run from BibTeX output: check them");
	}
	return Some(text);
}


/// Replaces the XML character references of `text` by their characters: the five predefined ones and the numeric ones.
///
/// Other references, and those to control characters, are kept.
///
/// # Inputs
/// - `text`: the text to decode.
///
/// # Output
/// Returns the decoded text.
pub(crate) fn decodeReferences(text: &str) -> String {
	let mut out = String::with_capacity(text.len());
	let mut rest = text;
	while let Some(start) = rest.find('&') {
		out.push_str(&rest[.. start]);
		rest = &rest[start ..];
		// The longest reference read here, `&#x10FFFF;`, has ten bytes.
		let decoded = rest.bytes().take(10).position(|b| b == b';').and_then(|end| {
			let c = match &rest[1 .. end] {
				"amp" => '&',
				"lt" => '<',
				"gt" => '>',
				"quot" => '"',
				"apos" => '\'',
				name => {
					let number = name.strip_prefix('#')?;
					let code = match number.strip_prefix(['x', 'X']) {
						Some(hex) => u32::from_str_radix(hex, 16).ok()?,
						None => number.parse().ok()?,
					};
					char::from_u32(code).filter(|c| ! c.is_control())?
				}
			};
			return Some((c, end + 1));
		});
		let (c, length) = decoded.unwrap_or(('&', 1));
		out.push(c);
		rest = &rest[length ..];
	}
	out.push_str(rest);
	return out;
}


/// Checks whether `text` seems to hold an XML or HTML tag, such as `<i>` or `</mml:math>`.
///
/// # Inputs
/// - `text`: the text to check.
///
/// # Output
/// Returns `true` when a `<`, followed by a letter or `/`, is closed by a `>`.
fn _hasMarkup(text: &str) -> bool {
	return text.match_indices('<').any(|(i, _)| {
		let after = &text[i + 1 ..];
		return after.starts_with(|c: char| c.is_ascii_alphabetic() || c == '/') && after.contains('>');
	});
}


/// Checks whether `text` holds a TeX control sequence or control symbol, anywhere: a command runs inside mathematics too.
///
/// # Inputs
/// - `text`: the text to check.
///
/// # Output
/// Returns `true` when there is a backslash.
fn _hasTexCommand(text: &str) -> bool {
	return text.contains('\\');
}


// --------------------------------------------------------------------------------------------- //
//                                             names                                             //
// --------------------------------------------------------------------------------------------- //


/// Builds a personal name from the parts that a provider gives.
///
/// Parts that the model refuses as a personal name are joined into a literal name.
///
/// # Inputs
/// - `family`: the family name.
/// - `given`: the given name, if any.
/// - `suffix`: the suffix, if any.
/// - `field`: the field of the name, for the diagnostics.
/// - `report`: receives the diagnostics.
///
/// # Output
/// Returns the person, or `None` when no name can be made.
pub(crate) fn buildPersonal(family: String, given: Option<String>, suffix: Option<String>, field: &str, report: &mut Report) -> Option<Person> {
	let error = match Person::buildPersonal(family.clone(), given.clone(), None, suffix.clone()) {
		Ok(person) => return Some(person),
		Err(error) => error,
	};
	let whole = [given, Some(family), suffix].into_iter().flatten().collect::<Vec<_>>().join(" ");
	report.add(Severity::Warning, "provider.literalName", field, format!("{whole:?} is kept as a literal name: {error}"));
	return buildLiteral(whole, field, report);
}


// --------------------------------------------------------------------------------------------- //
//
/// Builds a literal name, for an institution or a name that cannot be split.
///
/// # Inputs
/// - `name`: the name.
/// - `field`: the field of the name, for the diagnostics.
/// - `report`: receives the diagnostics.
///
/// # Output
/// Returns the person, or `None`, with a warning, when the model refuses the name.
pub(crate) fn buildLiteral(name: String, field: &str, report: &mut Report) -> Option<Person> {
	return Person::buildLiteral(name).map_err(|error| report.add(Severity::Warning, "provider.invalidName", field, format!("a name is skipped: {error}"))).ok();
}


// --------------------------------------------------------------------------------------------- //
//
/// Reads a personal name given as one string, as BibTeX reads it.
///
/// A string that does not read as one personal name is kept as a literal name.
///
/// # Inputs
/// - `name`: the string.
/// - `field`: the field of the name.
/// - `report`: receives the diagnostics.
///
/// # Output
/// Returns the person, or `None` when no name can be made.
pub(crate) fn parsedName(name: String, field: &str, report: &mut Report) -> Option<Person> {
	let Some(person) = splitName(&name, field) else {
		return buildLiteral(name, field, report);
	};
	// A collaboration is kept whole, so nothing was split.
	if matches!(person, Person::Literal(_)) {
		report.add(Severity::Info, "provider.literalName", field, format!("{name:?} is kept as a literal name"));
	} else {
		report.add(Severity::Warning, "provider.parsedName", field, format!("{name:?} was split into parts by the rules of BibTeX"));
	}
	return Some(person);
}


// --------------------------------------------------------------------------------------------- //
//
/// Splits a name given as one string, as BibTeX does, without reporting it.
///
/// # Inputs
/// - `name`: the string.
/// - `field`: the field of the name.
///
/// # Output
/// Returns the person, which is a literal name for a collaboration, or `None` when the string does not read as one name.
pub(crate) fn splitName(name: &str, field: &str) -> Option<Person> {
	let options = NameOptions { permissive: true, warnAmbiguous: false };
	let list = parseNameList(field, name, options, |_, _, _| {})?;
	return match (list.getNames(), list.isTruncated()) {
		([person], false) => Some(person.clone()),
		_ => None,
	};
}


// --------------------------------------------------------------------------------------------- //
//                                            drafts                                             //
// --------------------------------------------------------------------------------------------- //


/// An entry being collected from a record.
///
/// # Fields
/// - `entryType`: the BibTeX type of the entry.
/// - `fields`: the names and values collected, in the order of appending.
/// - `report`: the diagnostics so far.
pub(crate) struct Draft {
	entryType: &'static str,
	fields: Vec<(String, FieldValue)>,
	pub(crate) report: Report,
}

impl Draft {
	/// Creates a draft without fields.
	///
	/// # Inputs
	/// - `entryType`: the BibTeX type of the entry.
	/// - `report`: the diagnostics so far.
	///
	/// # Output
	/// Returns the draft.
	pub(crate) fn new(entryType: &'static str, report: Report) -> Self {
		return Self { entryType, fields: Vec::new(), report };
	}

	/// Appends a text field, if there is a value.
	///
	/// # Inputs
	/// - `name`: the field name.
	/// - `value`: the text, if any.
	pub(crate) fn addText(&mut self, name: &'static str, value: Option<String>) {
		if let Some(value) = value {
			self.fields.push((name.to_owned(), value.into()));
		}
	}

	/// Appends a name field, if there is a person.
	///
	/// # Inputs
	/// - `name`: the field name.
	/// - `people`: the persons, in order.
	pub(crate) fn addPeople(&mut self, name: &'static str, people: Vec<Person>) {
		if ! people.is_empty() {
			self.fields.push((name.to_owned(), NameList::new(people, false).into()));
		}
	}

	/// Appends a field from the first element of a list, reporting the others.
	///
	/// # Inputs
	/// - `name`: the field name.
	/// - `values`: the candidate values.
	pub(crate) fn addFirst(&mut self, name: &'static str, values: &[Value]) {
		let mut texts = values.iter().filter(|v| getScalar(Some(v)).is_some());
		let value = getProse(texts.next(), name, &mut self.report);
		let others = texts.count();
		if others > 0 {
			self.report.add(Severity::Info, "provider.extraValues", name, format!("{others} further value(s) are not imported"));
		}
		self.addText(name, value);
	}

	/// Appends every other member of the record as a text field named after it, in lower case.
	///
	/// A member is taken when it is a string, a number, a boolean, or a list of these, joined with commas.
	/// Objects and lists of objects cannot be written as a field and are skipped.
	///
	/// # Inputs
	/// - `object`: the record.
	/// - `consumed`: the members that are already read, under this or another name.
	pub(crate) fn addRemaining(&mut self, object: &Object, consumed: &[&str]) {
		for (member, value) in object {
			let name = member.to_ascii_lowercase();
			if consumed.contains(&member.as_str()) || self.has(&name) {
				continue;
			}
			let values = value.as_array().map_or_else(|| std::slice::from_ref(value), Vec::as_slice);
			let Some(texts) = values.iter().map(_getPlain).collect::<Option<Vec<_>>>() else { continue };
			let joined = texts.into_iter().filter(|t| ! t.is_empty()).collect::<Vec<_>>().join(", ");
			if let Some(text) = getProse(Some(&Value::String(joined)), &name, &mut self.report) {
				self.fields.push((name, text.into()));
			}
		}
	}

	/// Checks whether the draft has the field `name`.
	///
	/// # Inputs
	/// - `name`: the field name.
	///
	/// # Output
	/// Returns `true` when it has.
	pub(crate) fn has(&self, name: &str) -> bool {
		return self.fields.iter().any(|(n, _)| *n == name);
	}

	/// Makes the entry, with the citation key from the first author, or else editor, and the year.
	///
	/// # Output
	/// Returns the entry with the diagnostics, to which those for missing fields are added.
	///
	/// # Errors
	/// Returns [`ProviderError::Model`] if the model refuses the entry.
	pub(crate) fn finish(self) -> Result<Parsed<Entry>, ProviderError> {
		return self.finishWith(&["title", "year", "doi"]);
	}

	/// Makes the entry as [`Draft::finish`] does, for a provider that does not always give a DOI.
	///
	/// # Inputs
	/// - `expected`: the fields whose absence is reported, besides the author, and the journal of an article.
	///
	/// # Output
	/// Returns the entry with the diagnostics.
	///
	/// # Errors
	/// Returns [`ProviderError::Model`] if the model refuses the entry.
	pub(crate) fn finishWith(mut self, expected: &[&'static str]) -> Result<Parsed<Entry>, ProviderError> {
		let mut required = expected.to_vec();
		if ! self.has("editor") {
			required.push("author");
		}
		if self.entryType == "article" {
			required.push("journal");
		}
		for name in required {
			if ! self.has(name) {
				self.report.add(Severity::Warning, "provider.missingField", name, format!("the record gives no {name}"));
			}
		}

		let find = |name| self.fields.iter().find(|(n, _)| *n == name).map(|(_, v)| v);
		let name = find("author").or_else(|| find("editor")).and_then(|v| match v {
			FieldValue::Names(list) => list.getNames().first().map(_getKeyName),
			_ => None,
		});
		// The characters that a citation key or BibTeX cannot take.
		let forbidden = |c: char| c.is_whitespace() || "\",{}\\#%\u{feff}".contains(c);
		let mut key = name.unwrap_or_default().replace(forbidden, "");
		if key.is_empty() {
			key.push_str("Unknown");
		}
		if let Some(FieldValue::Text(year)) = find("year") {
			key.push_str(&year.replace(forbidden, ""));
		}

		let mut entry = Entry::new(CitationKey::new(key.clone())?, EntryType::new(self.entryType)?);
		for (name, value) in self.fields {
			entry.add(name, value)?;
		}
		let diagnostics = self.report.0.into_iter().map(|d| d.attachEntry(key.clone())).collect();
		return Ok(Parsed { value: entry, diagnostics });
	}
}


/// Gets the first word of the literal name of `person`, or the whole family name.
///
/// # Inputs
/// - `person`: the person.
///
/// # Output
/// Returns the text from which a citation key is made.
fn _getKeyName(person: &Person) -> &str {
	return match person {
		Person::Personal(name) => name.getFamily(),
		Person::Literal(name) => name.getStr().split_whitespace().next().unwrap_or_default(),
	};
}


// --------------------------------------------------------------------------------------------- //
