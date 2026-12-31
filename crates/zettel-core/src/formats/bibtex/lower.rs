//! Lowering of the syntax tree to the model.

use std::collections::{HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};

use super::parser::{BlockKind, PartKind, RawEntry, Value};
use super::{MONTHS, SourceDocument, is_tex_field};
use crate::model::{is_bibtex_name, is_reserved_type, repair_bibtex_name};
use crate::names::{NameOptions, parse_bibtex_name_list};
use crate::tex::decode_bibtex;
use crate::{
    Bibliography, CitationKey, Diagnostic, Entry, EntryType, Failure, FieldValue, ModelError,
    NameList, ParseOptions, Parsed, Person, Piece, Severity, StringDefinition,
};

/// Bounds on what the model stores as a list and searches linearly.
const MAX_FIELDS: usize = 10_000;
const MAX_DEFINITIONS: usize = 1 << 16;

/// A bibliography together with the blocks it was read from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lowered {
    pub bibliography: Bibliography,
    /// One item for each of `bibliography.entries()`, in the same order. The same holds
    /// for the next three members and the corresponding lists of the bibliography.
    pub entries: Vec<EntrySource>,
    pub strings: Vec<usize>,
    pub preambles: Vec<usize>,
    pub comments: Vec<usize>,
    /// Definitions whose name in the model differs from that in the file, in file order.
    pub renamed: Vec<Renamed>,
    /// Identifies the text of the document, so that editing can refuse another one.
    pub(super) document: u64,
}

/// Where an entry was read from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EntrySource {
    /// Index into [`SourceDocument::blocks`].
    pub block: usize,
    /// For each field of the entry, in order, its index into
    /// [`RawEntry::fields`](super::RawEntry::fields). Ignored repeats have no index.
    pub fields: Vec<usize>,
}

/// An `@string` definition that the model calls something else. From the block after it
/// up to the next renamed definition of `from`, references spelt `from` in the file
/// (ignoring ASCII case) are the macro `to` of the model.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Renamed {
    /// Index of the definition into [`SourceDocument::blocks`].
    pub block: usize,
    pub from: String,
    pub to: String,
}

pub(super) fn fingerprint(text: &str) -> u64 {
    let mut hasher = DefaultHasher::new();
    text.hash(&mut hasher);
    hasher.finish()
}

/// Where a value stands, which decides how its text is treated.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Place {
    Field,
    Definition,
    Preamble,
}

/// The macro names, all in ASCII lower case except the values of `current`.
#[derive(Default)]
struct Macros {
    /// Every name defined or referred to anywhere, and every new name.
    taken: HashSet<String>,
    /// The model name of those that differ from the source.
    current: HashMap<String, String>,
    defined: HashSet<String>,
    /// Names whose meaning a later definition must not change.
    used: HashSet<String>,
    next_suffix: HashMap<String, usize>,
}

impl Macros {
    /// `base_2`, or `base_3` and so on: the first that is not taken.
    fn fresh(&mut self, base: &str) -> String {
        let n = self
            .next_suffix
            .entry(base.to_ascii_lowercase())
            .or_insert(2);
        loop {
            let name = format!("{base}_{n}");
            *n += 1;
            if self.taken.insert(name.to_ascii_lowercase()) {
                return name;
            }
        }
    }
}

fn is_month(name: &str) -> bool {
    MONTHS.iter().any(|m| m.eq_ignore_ascii_case(name))
}

struct Lowering<'a> {
    document: &'a SourceDocument,
    options: &'a ParseOptions,
    diagnostics: Vec<Diagnostic>,
    macros: Macros,
    /// Macros whose definitions are not TeX-decoded: see [`undecoded_macros`].
    undecoded: HashSet<String>,
    out: Lowered,
}

pub(super) fn lower(
    document: &SourceDocument,
    options: &ParseOptions,
    diagnostics: Vec<Diagnostic>,
) -> Result<Parsed<Lowered>, Failure> {
    let mut lowering = Lowering {
        document,
        options,
        diagnostics,
        macros: Macros::default(),
        undecoded: undecoded_macros(document, options),
        out: Lowered {
            bibliography: Bibliography::new(),
            entries: Vec::new(),
            strings: Vec::new(),
            preambles: Vec::new(),
            comments: Vec::new(),
            renamed: Vec::new(),
            document: fingerprint(document.text()),
        },
    };
    lowering.collect_macro_names();
    for (index, block) in document.blocks().iter().enumerate() {
        let at = block.span.start;
        match &block.kind {
            BlockKind::Free => lowering.free_text(at, &document.text()[block.span.clone()]),
            BlockKind::Comment { body } => lowering.comment(index, at, body.clone()),
            BlockKind::Preamble { value } => lowering.preamble(index, value),
            BlockKind::String { name, value } => {
                lowering.definition(index, name.start, &document.text()[name.clone()], value);
            }
            BlockKind::Entry(entry) => lowering.entry(index, entry),
            BlockKind::Malformed => {}
        }
    }
    let Lowering {
        mut diagnostics,
        out,
        ..
    } = lowering;
    diagnostics.extend(out.bibliography.collisions());
    if diagnostics.iter().any(|d| d.severity() == Severity::Error) {
        Err(Failure { diagnostics })
    } else {
        Ok(Parsed {
            value: out,
            diagnostics,
        })
    }
}

/// The macros, directly or through other definitions, of a preamble, a name field, or a
/// field that is not TeX-decoded. Decoding their definitions would change TeX code, how
/// a name splits, or a URL.
fn undecoded_macros(document: &SourceDocument, options: &ParseOptions) -> HashSet<String> {
    let text = document.text();
    let mut found = HashSet::new();
    let add = |value: &Value, found: &mut HashSet<String>| {
        for part in value.parts.iter().filter(|p| p.kind == PartKind::Macro) {
            found.insert(text[part.span.clone()].to_ascii_lowercase());
        }
    };
    // References point backwards, so one pass in reverse follows the definitions.
    for block in document.blocks().iter().rev() {
        match &block.kind {
            BlockKind::Preamble { value } => add(value, &mut found),
            BlockKind::String { name, value } => {
                if found.contains(&text[name.clone()].to_ascii_lowercase()) {
                    add(value, &mut found);
                }
            }
            BlockKind::Entry(entry) => {
                for field in &entry.fields {
                    let name = text[field.name.clone()].to_ascii_lowercase();
                    if options.name_fields.contains(&name) || !is_tex_field(&name) {
                        add(&field.value, &mut found);
                    }
                }
            }
            _ => {}
        }
    }
    found
}

/// Runs of white space become one space, as in BibTeX.
pub(super) fn compress(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut space = false;
    for c in text.chars() {
        let is_space = c.is_ascii_whitespace();
        if !is_space {
            out.push(c);
        } else if !space {
            out.push(' ');
        }
        space = is_space;
    }
    out
}

pub(super) fn decode_person(person: &Person) -> Person {
    let decoded = match person {
        Person::Literal(name) => Person::literal(decode_bibtex(name.as_str())),
        Person::Personal(name) => Person::personal(
            decode_bibtex(name.family()),
            name.given().map(decode_bibtex),
            name.prefix().map(decode_bibtex),
            name.suffix().map(decode_bibtex),
        ),
    };
    decoded.unwrap_or_else(|_| person.clone())
}

impl Lowering<'_> {
    fn report(&mut self, diagnostic: Diagnostic, at: usize) {
        self.diagnostics
            .push(diagnostic.at(self.document.location(at)));
    }

    /// Something that strict reading rejects and permissive reading repairs.
    fn repair(&self, code: &'static str, message: String) -> Diagnostic {
        let severity = if self.options.permissive {
            Severity::Warning
        } else {
            Severity::Error
        };
        Diagnostic::new(code, severity, message)
    }

    fn model_error(&mut self, error: ModelError, at: usize) {
        self.report(error.into(), at);
    }

    /// Every macro name, and safe replacements for those the model cannot hold.
    fn collect_macro_names(&mut self) {
        let text = self.document.text();
        let mut names: Vec<(usize, &str)> = Vec::new();
        for block in self.document.blocks() {
            let values: Vec<&Value> = match &block.kind {
                BlockKind::Preamble { value } => vec![value],
                BlockKind::String { name, value } => {
                    names.push((name.start, &text[name.clone()]));
                    vec![value]
                }
                BlockKind::Entry(entry) => entry.fields.iter().map(|f| &f.value).collect(),
                _ => continue,
            };
            for part in values.iter().flat_map(|v| &v.parts) {
                if part.kind == PartKind::Macro {
                    names.push((part.span.start, &text[part.span.clone()]));
                }
            }
        }
        self.macros.taken = names.iter().map(|(_, n)| n.to_ascii_lowercase()).collect();
        for (at, name) in names {
            let folded = name.to_ascii_lowercase();
            if is_bibtex_name(name) || self.macros.current.contains_key(&folded) {
                continue;
            }
            let mut safe = repair_bibtex_name(name, "macro");
            if !self.macros.taken.insert(safe.to_ascii_lowercase()) {
                safe = self.macros.fresh(&safe);
            }
            let message = format!("{name:?} is not a macro name; permissive reading uses {safe:?}");
            let diagnostic = self.repair("model.invalidMacroName", message);
            self.report(diagnostic, at);
            self.macros.current.insert(folded, safe);
        }
    }

    /// The pieces of a value, with references renamed and text not yet processed.
    fn pieces(&mut self, value: &Value, place: Place) -> Vec<Piece> {
        let text = self.document.text();
        value
            .parts
            .iter()
            .map(|part| {
                let content = &text[part.content()];
                if part.kind != PartKind::Macro {
                    return Piece::Text(content.to_owned());
                }
                let folded = content.to_ascii_lowercase();
                let current = self.macros.current.get(&folded);
                let name = current.map_or(content, String::as_str).to_owned();
                if !self.macros.defined.contains(&folded) {
                    if is_month(&folded) {
                        self.macros.used.insert(folded);
                    } else {
                        // A reference in a definition sees earlier ones only, also in
                        // the model, so a later definition cannot change it.
                        if place != Place::Definition {
                            self.macros.used.insert(folded);
                        }
                        let message = format!("macro {content:?} is not defined here");
                        let diagnostic =
                            Diagnostic::new("bibtex.undefinedMacro", Severity::Warning, message);
                        self.report(diagnostic, part.span.start);
                    }
                }
                Piece::Macro(name)
            })
            .collect()
    }

    /// The value of a field or definition that holds text.
    fn text_value(
        &mut self,
        mut pieces: Vec<Piece>,
        place: Place,
        decode: bool,
        at: usize,
    ) -> Option<FieldValue> {
        let has_macro = pieces.iter().any(|p| matches!(p, Piece::Macro(_)));
        if place != Place::Preamble {
            if !has_macro {
                // Join first, so that white space is compressed across the parts.
                let joined: String = pieces
                    .iter()
                    .map(|p| match p {
                        Piece::Text(s) | Piece::Macro(s) => s.as_str(),
                    })
                    .collect();
                pieces = vec![Piece::Text(joined)];
            }
            let last = pieces.len().saturating_sub(1);
            for (i, piece) in pieces.iter_mut().enumerate() {
                let Piece::Text(text) = piece else { continue };
                *text = compress(text);
                // BibTeX trims the values of fields, not those of definitions.
                if place == Place::Field {
                    if i == 0 {
                        *text = text.trim_start_matches(' ').to_owned();
                    }
                    if i == last {
                        *text = text.trim_end_matches(' ').to_owned();
                    }
                }
                if decode {
                    *text = decode_bibtex(text);
                }
            }
            if has_macro {
                pieces.retain(|p| !matches!(p, Piece::Text(s) if s.is_empty()));
            }
        }
        match FieldValue::from_pieces(pieces) {
            Ok(value) => Some(value),
            Err(error) => {
                self.model_error(error, at);
                None
            }
        }
    }

    fn free_text(&mut self, at: usize, text: &str) {
        let trimmed = text.trim_start_matches(|c: char| c.is_whitespace() || c == '\u{feff}');
        if !trimmed.is_empty() {
            let message = "text outside entries is not part of the bibliography".to_owned();
            let diagnostic = Diagnostic::new("bibtex.lossFreeText", Severity::Info, message);
            self.report(diagnostic, at + (text.len() - trimmed.len()));
        }
    }

    fn comment(&mut self, index: usize, at: usize, body: Option<std::ops::Range<usize>>) {
        let Some(body) = body else { return };
        let body = self.document.text()[body].to_owned();
        if body.contains('@') && body.contains('{') {
            let message = "`@comment` holds what may be an entry; it is not read, though classic \
                           BibTeX would read it";
            let diagnostic = Diagnostic::new("bibtex.commentedEntry", Severity::Info, message);
            self.report(diagnostic, at);
        }
        self.out.bibliography.comments_mut().push(body);
        self.out.comments.push(index);
    }

    fn preamble(&mut self, index: usize, value: &Value) {
        let at = value.span().start;
        let pieces = self.pieces(value, Place::Preamble);
        if let Some(value) = self.text_value(pieces, Place::Preamble, false, at) {
            match self.out.bibliography.push_preamble(value) {
                Ok(()) => self.out.preambles.push(index),
                Err(error) => self.model_error(error, at),
            }
        }
    }

    fn definition(&mut self, index: usize, at: usize, spelt: &str, value: &Value) {
        if self.out.strings.len() >= MAX_DEFINITIONS {
            let message = format!("more than {MAX_DEFINITIONS} `@string` definitions");
            let diagnostic = self.repair("bibtex.limit", message + ": the rest is ignored");
            self.report(diagnostic, at);
            return;
        }
        let folded = spelt.to_ascii_lowercase();
        // The value is read first: a reference to this name in it means the old one.
        let pieces = self.pieces(value, Place::Definition);
        let decode = !self.undecoded.contains(&folded);
        let value = self.text_value(pieces, Place::Definition, decode, value.span().start);

        let current = self.macros.current.get(&folded);
        let mut name = current.map_or(spelt, String::as_str).to_owned();
        if self.macros.defined.contains(&folded) || self.macros.used.contains(&folded) {
            let base = if is_bibtex_name(spelt) {
                spelt.to_owned()
            } else {
                name
            };
            name = self.macros.fresh(&base);
            let message = format!(
                "macro {spelt:?} already has a meaning above: this definition and the later \
                 references are renamed {name:?}"
            );
            let diagnostic = Diagnostic::new("bibtex.redefinedMacro", Severity::Warning, message);
            self.report(diagnostic, at);
            self.macros.current.insert(folded.clone(), name.clone());
        }
        self.macros.defined.insert(folded);
        if name != spelt {
            self.out.renamed.push(Renamed {
                block: index,
                from: spelt.to_owned(),
                to: name.clone(),
            });
        }
        let Some(value) = value else { return };
        match StringDefinition::new(name, value).and_then(|d| self.out.bibliography.push_string(d))
        {
            Ok(()) => self.out.strings.push(index),
            Err(error) => self.model_error(error, at),
        }
    }

    fn entry(&mut self, index: usize, raw: &RawEntry) {
        let text = self.document.text();
        let Some(key) = self.key(&text[raw.key.clone()], raw.key.start) else {
            return;
        };
        let entry_type = self.entry_type(&text[raw.entry_type.clone()], raw.entry_type.start);
        let Some(entry_type) = entry_type else { return };
        let mut entry = Entry::new(key.clone(), entry_type);
        let mut sources = Vec::new();

        let mut names: HashSet<String> = raw
            .fields
            .iter()
            .map(|f| text[f.name.clone()].to_ascii_lowercase())
            .collect();
        let mut added: HashSet<String> = HashSet::new();
        for (i, field) in raw.fields.iter().enumerate() {
            let at = field.name.start;
            let spelt = &text[field.name.clone()];
            let mut name = spelt.to_ascii_lowercase();
            let start = self.diagnostics.len();
            if added.len() >= MAX_FIELDS {
                let message = format!("more than {MAX_FIELDS} fields: the rest is ignored");
                let diagnostic = self.repair("bibtex.limit", message);
                self.report(diagnostic.in_entry(key.as_str()), at);
                break;
            }
            if !is_bibtex_name(&name) {
                let base = repair_bibtex_name(&name, "field");
                let mut safe = base.clone();
                let mut n = 1;
                while names.contains(&safe) {
                    n += 1;
                    safe = format!("{base}_{n}");
                }
                names.insert(safe.clone());
                let message = format!("{spelt:?} is not a field name; it is read as {safe:?}");
                let diagnostic = self.repair("model.invalidFieldName", message);
                self.report(diagnostic.in_entry(key.as_str()), at);
                name = safe;
            }
            if added.contains(&name) {
                // BibTeX, too, keeps the first.
                let message = format!("field {name:?} is repeated: the first one is kept");
                let diagnostic = self.repair("model.duplicateField", message);
                self.report(diagnostic.in_entry(key.as_str()).in_field(name), at);
                continue;
            }
            let value = self.field_value(&name, &field.value);
            // Name the entry and field in what was reported about the value.
            for diagnostic in &mut self.diagnostics[start..] {
                if diagnostic.entry().is_none() {
                    *diagnostic = diagnostic
                        .clone()
                        .in_entry(key.as_str())
                        .in_field(name.as_str());
                }
            }
            let Some(value) = value else { continue };
            match entry.add_with(name.as_str(), value, &self.options.name_fields) {
                Ok(()) => {
                    added.insert(name);
                    sources.push(i);
                }
                Err(error) => self.model_error(error, at),
            }
        }
        self.out.bibliography.push(entry);
        self.out.entries.push(EntrySource {
            block: index,
            fields: sources,
        });
    }

    fn key(&mut self, text: &str, at: usize) -> Option<CitationKey> {
        let error = match CitationKey::new(text) {
            Ok(key) => return Some(key),
            Err(error) => error,
        };
        if !self.options.permissive {
            self.model_error(error, at);
            return None;
        }
        let forbidden = |c: char| c.is_whitespace() || matches!(c, ',' | '{' | '}' | '\u{feff}');
        let mut safe = text.replace(forbidden, "_");
        if safe.is_empty() {
            safe = format!("entry{}", self.out.entries.len());
        }
        let message = format!("the key {text:?} is replaced by {safe:?}");
        let diagnostic = Diagnostic::new(error.code(), Severity::Warning, message);
        self.report(diagnostic.in_entry(safe.as_str()), at);
        CitationKey::new(safe).ok()
    }

    fn entry_type(&mut self, spelt: &str, at: usize) -> Option<EntryType> {
        let name = spelt.to_ascii_lowercase();
        let error = match EntryType::new(name.as_str()) {
            Ok(kind) => return Some(kind),
            Err(error) => error,
        };
        if !self.options.permissive {
            self.model_error(error, at);
            return None;
        }
        let mut safe = repair_bibtex_name(&name, "misc");
        if is_reserved_type(&safe) {
            safe.push('_');
        }
        let message = format!("entry type {spelt:?} is replaced by {safe:?}");
        self.report(
            Diagnostic::new(error.code(), Severity::Warning, message),
            at,
        );
        EntryType::new(safe).ok()
    }

    fn field_value(&mut self, name: &str, value: &Value) -> Option<FieldValue> {
        let at = value.span().start;
        // A bare month abbreviation is stored as text, and written bare again.
        if name == "month"
            && let [part] = &value.parts[..]
            && part.kind == PartKind::Macro
        {
            let month = self.document.text()[part.span.clone()].to_ascii_lowercase();
            if is_month(&month) && !self.macros.defined.contains(&month) {
                self.macros.used.insert(month.clone());
                return Some(FieldValue::Text(month));
            }
        }
        let pieces = self.pieces(value, Place::Field);
        if !self.options.name_fields.contains(name) {
            return self.text_value(pieces, Place::Field, is_tex_field(name), at);
        }
        // Name strings are split before they are decoded, since braces affect the split.
        match self.text_value(pieces, Place::Field, false, at)? {
            FieldValue::Text(line) => self.names(name, &line, at),
            expression => Some(expression),
        }
    }

    fn names(&mut self, field: &str, line: &str, at: usize) -> Option<FieldValue> {
        let options = NameOptions {
            permissive: self.options.permissive,
            warn_ambiguous: false,
        };
        let location = self.document.location(at);
        let diagnostics = &mut self.diagnostics;
        let list = parse_bibtex_name_list(field, line, options, |severity, code, message| {
            diagnostics.push(Diagnostic::new(code, severity, message).at(location));
        })?;
        let people = list.names().iter().map(decode_person).collect();
        Some(NameList::new(people, list.is_truncated()).into())
    }
}
