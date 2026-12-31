//! Canonical and source-preserving BibTeX output.
//!
//! Canonical output ([`render`]) writes a [`Bibliography`]: `@string`, `@preamble` and
//! `@comment` blocks, then the entries, with every `crossref` parent after its children.
//! Source-preserving output ([`SourceDocument::edit`]) splices the text of the edited
//! nodes into the file and leaves every other byte alone.
//!
//! Every value is checked against the reader as it is written, and the whole output is
//! read back: a file that would say something else than the model is not produced. Where
//! [`RenderOptions::allow_loss`] allows a loss, the comparison is with the model after it.

use std::borrow::Cow;
use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap, HashSet};
use std::ops::Range;

use super::lower::{Lowered, compress, decode_person, fingerprint};
use super::parser::{self, BlockKind, RawEntry};
use super::{MONTHS, SourceDocument, is_tex_field};
use crate::model::Expansion;
use crate::names::{
    NameOptions, format_name, is_collaboration_field, parse_bibtex_name_list, parse_name,
    spell_name, split_names, trim_trailing_commas,
};
use crate::tex::{Math, decode_bibtex, encode_tex, verbatim_argument};
use crate::{
    Bibliography, CitationKey, Diagnostic, Entry, Failure, FieldValue, MacroMode, NameFields,
    NameList, ParseOptions, Parsed, Person, Piece, RenderOptions, Severity, StringDefinition,
};

/// One change to a document. Entries are addressed by their position in
/// [`Bibliography::entries`] of the lowered document, whatever the other edits do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Edit {
    /// Replaces the value of a field, or adds the field at the end of the entry.
    SetField {
        entry: usize,
        name: String,
        value: FieldValue,
    },
    RemoveField {
        entry: usize,
        name: String,
    },
    SetKey {
        entry: usize,
        key: CitationKey,
    },
    /// Adds an entry at the end of the file.
    Append(Entry),
    Remove {
        entry: usize,
    },
}

/// Writes canonical BibTeX.
pub(crate) fn render(
    bibliography: &Bibliography,
    options: &RenderOptions,
) -> Result<Parsed<Vec<u8>>, Failure> {
    let mut writer = Writer::new(options);
    if !bibliography.extensions().is_empty() {
        writer.lose("convert.lossExtensions", "BibTeX cannot hold `extensions`");
    }
    for entry in bibliography.entries() {
        if !entry.extensions().is_empty() {
            writer.entry = Some(entry.key().to_string());
            writer.lose("convert.lossExtensions", "BibTeX cannot hold `extensions`");
        }
    }
    writer.entry = None;

    let bibliography = match options.macros {
        MacroMode::Keep => Cow::Borrowed(bibliography),
        MacroMode::Expand => Cow::Owned(writer.expand(bibliography)?),
    };
    let order = parents_last(&bibliography);
    if order.iter().enumerate().any(|(i, &j)| i != j) {
        writer.note(
            "convert.reorderedCrossref",
            Severity::Info,
            "entries named by `crossref` are moved after the entries that name them",
        );
    }

    let undecoded = undecoded_macros(&bibliography);
    writer.defined = bibliography
        .strings()
        .iter()
        .map(|d| d.name().to_ascii_lowercase())
        .collect();

    let mut strings = Vec::new();
    for definition in bibliography.strings() {
        let folded = definition.name().to_ascii_lowercase();
        let decoded = !undecoded.contains(&folded);
        let value = writer.definition(definition.value(), decoded);
        writer.record(Slot::Macro(folded), || applied(definition.value(), false));
        strings.push(format!("@string{{{} = {value}}}", definition.name()));
    }
    let mut preambles = Vec::new();
    for (i, value) in bibliography.preambles().iter().enumerate() {
        preambles.push(format!("@preamble{{{}}}", writer.preamble(value)));
        writer.record(Slot::Preamble(i), || balanced_preamble(value));
    }
    let mut comments = Vec::new();
    for (i, body) in bibliography.comments().iter().enumerate() {
        match writer.comment(body) {
            Some(block) => comments.push(block),
            None => {
                writer.dropped_comments.insert(i);
            }
        }
    }

    let mut blocks = Vec::new();
    blocks.extend((!strings.is_empty()).then(|| strings.join("\n")));
    blocks.extend((!preambles.is_empty()).then(|| preambles.join("\n")));
    blocks.extend(comments);
    for (position, &i) in order.iter().enumerate() {
        writer.position = position;
        blocks.push(writer.entry_block(&bibliography.entries()[i], "\n"));
    }
    let mut out = blocks.join("\n\n");
    if !out.is_empty() {
        out.push('\n');
    }

    if writer.blocked {
        return Err(Failure {
            diagnostics: writer.diagnostics,
        });
    }
    let entries: Vec<&Entry> = order.iter().map(|&i| &bibliography.entries()[i]).collect();
    writer.verify(&out, &entries, &bibliography, false)?;
    writer.diagnostics.extend(bibliography.collisions());
    Ok(Parsed {
        value: out.into_bytes(),
        diagnostics: writer.diagnostics,
    })
}

impl SourceDocument {
    /// The file with `edits` made to it. Only the edited fields, keys and entries are
    /// rewritten; without edits the result is [`SourceDocument::text`] byte for byte.
    ///
    /// `lowered` must be the result of [`SourceDocument::lower`] on this document. The
    /// options `tex_accents` and `allow_loss` apply to the values that are written;
    /// `profile` and `macros` do not apply.
    pub fn edit(
        &self,
        lowered: &Lowered,
        edits: &[Edit],
        options: &RenderOptions,
    ) -> Result<Parsed<Vec<u8>>, Failure> {
        if edits.is_empty() {
            return Ok(Parsed {
                value: self.text().as_bytes().to_vec(),
                diagnostics: Vec::new(),
            });
        }
        if !self.is_source_of(lowered) {
            return Err(target("`lowered` does not belong to this document"));
        }
        let original = &lowered.bibliography;
        let (kept, appended) = apply(original, edits)?;
        let newline = if self.text().contains("\r\n") {
            "\r\n"
        } else {
            "\n"
        };
        let mut writer = Writer::new(options);
        let mut splices: Vec<(Range<usize>, String)> = Vec::new();
        // The position among the entries that remain.
        let mut next = 0;

        for (i, source) in lowered.entries.iter().enumerate() {
            let block = &self.blocks()[source.block];
            let BlockKind::Entry(raw) = &block.kind else {
                return Err(target("`lowered` does not belong to this document"));
            };
            let Some(entry) = &kept[i] else {
                splices.push((block.span.clone(), String::new()));
                continue;
            };
            writer.position = next;
            next += 1;
            let before = &original.entries()[i];
            if entry == before {
                continue;
            }
            writer.at_block(self, lowered, source.block);
            writer.entry = Some(entry.key().to_string());
            if entry.key() != before.key() {
                splices.push((raw.key.clone(), entry.key().to_string()));
            }
            for ((name, old), &r) in before.fields().iter().zip(&source.fields) {
                match entry.get(name) {
                    None => self.remove_field(raw, r, &mut splices),
                    Some(new) if new != old => {
                        let value = writer.field(name, new);
                        splices.push((raw.fields[r].value.span(), value));
                    }
                    Some(_) => {}
                }
            }
            let added: Vec<String> = entry
                .fields()
                .iter()
                .filter(|(name, _)| before.get(name).is_none())
                .map(|(name, value)| format!("{name} = {}", writer.field(name, value)))
                .collect();
            if !added.is_empty() {
                self.insert_fields(raw, before, &source.fields, entry, &added, &mut splices);
            }
        }

        let mut out = self.text().to_owned();
        splices.sort_by_key(|(range, _)| Reverse((range.start, range.end)));
        for (range, text) in splices {
            out.replace_range(range, &text);
        }
        writer.at_block(self, lowered, self.blocks().len());
        for entry in &appended {
            writer.entry = Some(entry.key().to_string());
            if !entry.extensions().is_empty() {
                writer.lose("convert.lossExtensions", "BibTeX cannot hold `extensions`");
            }
            if !out.is_empty() {
                if !out.ends_with('\n') {
                    out.push_str(newline);
                }
                out.push_str(newline);
            }
            writer.position = next;
            next += 1;
            out.push_str(&writer.entry_block(entry, newline));
            out.push_str(newline);
        }

        if writer.blocked {
            return Err(Failure {
                diagnostics: writer.diagnostics,
            });
        }
        let entries: Vec<&Entry> = kept.iter().flatten().chain(&appended).collect();
        writer.verify(&out, &entries, original, true)?;
        Ok(Parsed {
            value: out.into_bytes(),
            diagnostics: writer.diagnostics,
        })
    }

    /// Whether `lowered` was read from this text and still points into it.
    fn is_source_of(&self, lowered: &Lowered) -> bool {
        let entries = lowered.bibliography.entries();
        lowered.document == fingerprint(self.text())
            && lowered.entries.len() == entries.len()
            && lowered.entries.iter().zip(entries).all(|(source, entry)| {
                matches!(
                    self.blocks().get(source.block).map(|b| &b.kind),
                    Some(BlockKind::Entry(raw))
                        if source.fields.len() == entry.fields().iter().count()
                            && source.fields.iter().all(|&r| r < raw.fields.len())
                )
            })
    }

    /// Removes the raw field `r`, and the ignored repeats of its name, which would
    /// otherwise take its place.
    fn remove_field(&self, raw: &RawEntry, r: usize, splices: &mut Vec<(Range<usize>, String)>) {
        let name = self.slice(raw.fields[r].name.clone());
        for field in &raw.fields {
            if self.slice(field.name.clone()).eq_ignore_ascii_case(name) {
                let span = field.span();
                let start = self.text()[..span.start].trim_end().len();
                splices.push((start..span.end, String::new()));
            }
        }
    }

    /// Adds `added` after the last field, laid out as that field is.
    fn insert_fields(
        &self,
        raw: &RawEntry,
        before: &Entry,
        sources: &[usize],
        after: &Entry,
        added: &[String],
        splices: &mut Vec<(Range<usize>, String)>,
    ) {
        let text = self.text();
        let newline = if text.contains("\r\n") { "\r\n" } else { "\n" };
        let (at, separator, lead) = match raw.fields.last() {
            Some(last) => {
                let line = text[..last.name.start].rfind('\n').map_or(0, |i| i + 1);
                let indent = &text[line..last.name.start];
                let lead = if line > 0 && indent.trim().is_empty() {
                    format!("{newline}{indent}")
                } else {
                    " ".to_owned()
                };
                // A removed last field leaves the comma of the one before it.
                let name = self.slice(last.name.clone());
                let removed = before
                    .fields()
                    .iter()
                    .zip(sources)
                    .any(|((n, _), _)| n.eq_ignore_ascii_case(name) && after.get(n).is_none());
                let comma = last.comma.is_none() && !removed;
                (last.span().end, if comma { "," } else { "" }, lead)
            }
            None => {
                let (at, comma) = match raw.key_comma {
                    Some(comma) => (comma + 1, ""),
                    None => (raw.key.end, ","),
                };
                (at, comma, format!("{newline}\t"))
            }
        };
        let fields = added.join(&format!(",{lead}"));
        // Keep the trailing comma of a file that has one.
        let trailing = raw.fields.last().is_some_and(|f| f.comma.is_some());
        let trailing = if trailing { "," } else { "" };
        splices.push((at..at, format!("{separator}{lead}{fields}{trailing}")));
    }
}

fn target(message: impl Into<String>) -> Failure {
    Diagnostic::new("bibtex.editTarget", Severity::Error, message).into()
}

/// The entries after the edits, `None` for a removed one, and the appended entries.
fn apply(
    original: &Bibliography,
    edits: &[Edit],
) -> Result<(Vec<Option<Entry>>, Vec<Entry>), Failure> {
    let mut name_fields = name_fields(original.entries());
    let mut kept: Vec<Option<Entry>> = original.entries().iter().cloned().map(Some).collect();
    let mut appended = Vec::new();
    let find = |kept: &mut Vec<Option<Entry>>, i: usize| -> Result<usize, Failure> {
        match kept.get(i) {
            Some(Some(_)) => Ok(i),
            _ => Err(target(format!("there is no entry at position {i}"))),
        }
    };
    for edit in edits {
        match edit {
            Edit::SetField { entry, name, value } => {
                let i = find(&mut kept, *entry)?;
                if matches!(value, FieldValue::Names(_)) {
                    name_fields.insert(name);
                }
                if let Some(entry) = &mut kept[i] {
                    entry
                        .set_with(name.as_str(), value.clone(), &name_fields)
                        .map_err(Diagnostic::from)?;
                }
            }
            Edit::RemoveField { entry, name } => {
                let i = find(&mut kept, *entry)?;
                if kept[i].as_mut().and_then(|e| e.remove(name)).is_none() {
                    return Err(target(format!("there is no field {name:?} to remove")));
                }
            }
            Edit::SetKey { entry, key } => {
                let i = find(&mut kept, *entry)?;
                if let Some(entry) = &mut kept[i] {
                    entry.set_key(key.clone());
                }
            }
            Edit::Append(entry) => appended.push(entry.clone()),
            Edit::Remove { entry } => {
                let i = find(&mut kept, *entry)?;
                kept[i] = None;
            }
        }
    }
    Ok((kept, appended))
}

/// The standard name fields, and every field that holds a name list.
fn name_fields<'a>(entries: impl IntoIterator<Item = &'a Entry>) -> NameFields {
    let mut fields = NameFields::default();
    for (name, value) in entries.into_iter().flat_map(|e| e.fields().iter()) {
        if matches!(value, FieldValue::Names(_)) {
            fields.insert(name);
        }
    }
    fields
}

/// The macros that the reader does not TeX-decode: those that a preamble, a name field or
/// a verbatim field uses, directly or through other definitions.
fn undecoded_macros(bibliography: &Bibliography) -> HashSet<String> {
    let name_fields = name_fields(bibliography.entries());
    let mut found = HashSet::new();
    let add = |value: &FieldValue, found: &mut HashSet<String>| {
        if let FieldValue::Expression(expression) = value {
            for piece in expression.pieces() {
                if let Piece::Macro(name) = piece {
                    found.insert(name.to_ascii_lowercase());
                }
            }
        }
    };
    for value in bibliography.preambles() {
        add(value, &mut found);
    }
    for (name, value) in bibliography
        .entries()
        .iter()
        .flat_map(|e| e.fields().iter())
    {
        if name_fields.contains(name) || !is_tex_field(name) {
            add(value, &mut found);
        }
    }
    for definition in bibliography.strings().iter().rev() {
        if found.contains(&definition.name().to_ascii_lowercase()) {
            add(definition.value(), &mut found);
        }
    }
    found
}

/// The order of the entries with every `crossref` parent after its children, as classic
/// BibTeX requires, and otherwise as close to the given order as that allows.
fn parents_last(bibliography: &Bibliography) -> Vec<usize> {
    let entries = bibliography.entries();
    let mut keys: HashMap<String, Vec<usize>> = HashMap::new();
    for (i, entry) in entries.iter().enumerate() {
        let key = entry.key().as_str().to_ascii_lowercase();
        keys.entry(key).or_default().push(i);
    }
    let mut expansion = Expansion::default();
    let parents: Vec<&[usize]> = entries
        .iter()
        .map(|entry| {
            entry
                .get("crossref")
                .and_then(|v| bibliography.resolve_within(v, &mut expansion).ok())
                .and_then(|key| keys.get(&key.to_ascii_lowercase()))
                .map_or(&[][..], Vec::as_slice)
        })
        .collect();
    let mut waiting = vec![0_usize; entries.len()];
    for (child, list) in parents.iter().enumerate() {
        for &parent in list.iter().filter(|&&p| p != child) {
            waiting[parent] += 1;
        }
    }
    let mut ready: BinaryHeap<Reverse<usize>> = (0..entries.len())
        .filter(|&i| waiting[i] == 0)
        .map(Reverse)
        .collect();
    let mut order = Vec::with_capacity(entries.len());
    while let Some(Reverse(child)) = ready.pop() {
        order.push(child);
        for &parent in parents[child].iter().filter(|&&p| p != child) {
            waiting[parent] -= 1;
            if waiting[parent] == 0 {
                ready.push(Reverse(parent));
            }
        }
    }
    // Entries in a cycle of references keep their order.
    order.extend((0..entries.len()).filter(|&i| waiting[i] > 0));
    order
}

/// Whether the braces of `text` balance, as BibTeX counts them: a backslash does not
/// escape one.
fn balanced(text: &str) -> bool {
    text.bytes()
        .try_fold(0_usize, |depth, b| match b {
            b'{' => Some(depth + 1),
            b'}' => depth.checked_sub(1),
            _ => Some(depth),
        })
        .is_some_and(|depth| depth == 0)
}

/// `text` without its unmatched braces, and without a backslash that escaped one.
fn drop_unmatched(text: &str) -> String {
    let mut open = Vec::new();
    let mut unmatched = HashSet::new();
    for (i, b) in text.bytes().enumerate() {
        match b {
            b'{' => open.push(i),
            b'}' if open.pop().is_none() => {
                unmatched.insert(i);
            }
            _ => {}
        }
    }
    unmatched.extend(open);
    let mut out = String::with_capacity(text.len());
    for (i, c) in text.char_indices() {
        if unmatched.contains(&i) {
            if out.chars().rev().take_while(|&c| c == '\\').count() % 2 == 1 {
                out.pop();
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// A part of a concatenation, in quotes, or in braces where quotes would end it early.
fn quoted(text: &str) -> String {
    let mut depth = 0_usize;
    let ends = text.bytes().any(|b| {
        match b {
            b'{' => depth += 1,
            b'}' => depth = depth.saturating_sub(1),
            _ => {}
        }
        b == b'"' && depth == 0
    });
    if ends {
        format!("{{{text}}}")
    } else {
        format!("\"{text}\"")
    }
}

/// How accented and other non-ASCII letters are written.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Accents {
    Utf8,
    /// As TeX commands, those for lower-case letters in braces: `{\'e}`, `\'E`.
    Braced,
    /// As TeX commands without braces.
    Bare,
}

#[derive(Clone, Copy)]
struct Style {
    accents: Accents,
    /// Write `–` as `--` and `—` as `---`.
    dashes: bool,
}

/// The TeX command for one character, if the reader reads it back as that character.
fn tex_command(c: char) -> Option<String> {
    let glyph = c.to_string();
    let command = encode_tex(&glyph);
    (command.starts_with('\\') && decode_bibtex(&command) == glyph).then_some(command)
}

/// Whether a group after `before` may be the argument of a command, so that the reader
/// keeps its braces.
fn takes_argument(before: &str) -> bool {
    let before = before.trim_end();
    let word = before.trim_end_matches(|c: char| c.is_ascii_alphabetic());
    if word.len() < before.len() {
        return word.ends_with('\\');
    }
    let mut last = before.chars().rev();
    matches!(last.next(), Some('}' | ']')) || last.next() == Some('\\')
}

/// The TeX of a decoded value: `&`, `%`, `#` and `_` are escaped outside math and verbatim
/// arguments, unless a backslash escapes them already. `~` keeps its TeX meaning.
fn encode(text: &str, style: Style, math: &mut Math) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut verbatim = 0..0;
    let mut i = 0;
    while i < chars.len() {
        if i == verbatim.start && !verbatim.is_empty() {
            out.extend(&chars[verbatim.clone()]);
            i = verbatim.end;
            continue;
        }
        let c = chars[i];
        i += 1;
        match c {
            '\\' => {
                if !math.inside()
                    && let Some(argument) = verbatim_argument(&chars, i - 1)
                {
                    verbatim = argument;
                }
                out.push(c);
                if let Some(&escaped) = chars.get(i) {
                    math.escape(escaped);
                    out.push(escaped);
                    i += 1;
                }
            }
            '$' => {
                let length = math.dollar(chars.get(i) == Some(&'$'));
                out.extend(std::iter::repeat_n('$', length));
                i += length - 1;
            }
            _ if math.inside() => out.push(c),
            '&' | '%' | '#' | '_' => {
                out.push('\\');
                out.push(c);
            }
            '–' if style.dashes => out.push_str("--"),
            '—' if style.dashes => out.push_str("---"),
            _ if style.accents != Accents::Utf8 && !c.is_ascii() => match tex_command(c) {
                Some(command)
                    if style.accents == Accents::Braced
                        && c.is_lowercase()
                        && !takes_argument(&out) =>
                {
                    out.push('{');
                    out.push_str(&command);
                    out.push('}');
                }
                Some(command) => out.push_str(&command),
                None => out.push(c),
            },
            _ => out.push(c),
        }
    }
    out
}

/// `{Ö}` as the special character `{\"O}`, whose case BibTeX sees; it skips a group.
fn special_characters(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < chars.len() {
        if let ['{', c, '}', ..] = chars[i..]
            && !c.is_ascii()
            && let Some(command) = tex_command(c)
        {
            out.push('{');
            out.push_str(&command);
            out.push('}');
            i += 3;
        } else {
            out.push(chars[i]);
            i += 1;
        }
    }
    out
}

/// A person with `change` applied to every part.
fn map_person(person: &Person, change: impl Fn(&str) -> String) -> Option<Person> {
    match person {
        Person::Literal(name) => Person::literal(change(name.as_str())),
        Person::Personal(name) => Person::personal(
            change(name.family()),
            name.given().map(&change),
            name.prefix().map(&change),
            name.suffix().map(&change),
        ),
    }
    .ok()
}

/// A spelling of a name that BibTeX reads as Zettel does.
///
/// [`format_name`] ends a name without a given part in a comma where the family name has
/// several words, or where there is a suffix. BibTeX drops that comma and misreads the
/// name. Several words are joined by `{ }` instead, and an empty group stands for the
/// given name of a suffixed one; [`parse_name`] reads both back.
fn spelling(person: &Person, collaboration: bool) -> Option<String> {
    let text = format_name(person, collaboration)?;
    let Person::Personal(name) = person else {
        return Some(text);
    };
    if !text.ends_with(',') {
        Some(text)
    } else if name.suffix().is_some_and(|s| !s.is_empty()) {
        Some(format!("{text} {{}}"))
    } else {
        let mut depth = 0_usize;
        let mut joined = name
            .prefix()
            .map_or_else(String::new, |prefix| format!("{prefix} "));
        for c in name.family().chars() {
            match c {
                '{' => depth += 1,
                '}' => depth = depth.saturating_sub(1),
                _ => {}
            }
            if c == ' ' && depth == 0 {
                joined.push_str("{ }");
            } else {
                joined.push(c);
            }
        }
        Some(joined)
    }
}

/// A decoded name as compared. With TeX accents, BibTeX needs a capital in braces,
/// `{\v{S}}`, which reads back as `{Š}`: those braces are not a difference.
fn comparable(person: &Person, tex_accents: bool) -> Person {
    let decoded = decode_person(person);
    if !tex_accents {
        return decoded;
    }
    let ungroup = |part: &str| {
        let chars: Vec<char> = part.chars().collect();
        let mut out = String::with_capacity(part.len());
        let mut i = 0;
        while i < chars.len() {
            match chars[i..] {
                ['{', c, '}', ..] if !c.is_ascii() => {
                    out.push(c);
                    i += 3;
                }
                _ => {
                    out.push(chars[i]);
                    i += 1;
                }
            }
        }
        out
    };
    map_person(&decoded, ungroup).unwrap_or(decoded)
}

/// A value of the output, as compared when it is read back.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum Slot {
    /// The position of the entry in the output, and the name of the field in lower case.
    Field(usize, String),
    /// The name of the macro in lower case.
    Macro(String),
    Preamble(usize),
}

/// White space as BibTeX reads it.
fn collapsed(text: &str, trim_start: bool, trim_end: bool) -> String {
    let mut out = compress(text);
    if trim_start {
        out = out.trim_start_matches(' ').to_owned();
    }
    if trim_end {
        out = out.trim_end_matches(' ').to_owned();
    }
    out
}

/// A value after the losses of white space and of unmatched braces, which `trim` says
/// whether it is that of a field.
fn applied(value: &FieldValue, trim: bool) -> FieldValue {
    let change = |text: &str, start, end| drop_unmatched(&collapsed(text, start, end));
    match value {
        FieldValue::Text(text) => FieldValue::Text(change(text, trim, trim)),
        FieldValue::Expression(expression) => {
            let last = expression.pieces().len() - 1;
            let pieces = expression.pieces().iter().enumerate();
            let pieces = pieces.map(|(i, piece)| match piece {
                Piece::Text(text) => Piece::Text(change(text, trim && i == 0, trim && i == last)),
                other => other.clone(),
            });
            FieldValue::from_pieces(pieces.collect()).unwrap_or_else(|_| value.clone())
        }
        other => other.clone(),
    }
}

/// A preamble after the loss of unmatched braces; its white space is kept.
fn balanced_preamble(value: &FieldValue) -> FieldValue {
    match value {
        FieldValue::Text(text) => FieldValue::Text(drop_unmatched(text)),
        FieldValue::Expression(expression) => {
            let pieces = expression.pieces().iter().map(|piece| match piece {
                Piece::Text(text) => Piece::Text(drop_unmatched(text)),
                other => other.clone(),
            });
            FieldValue::from_pieces(pieces.collect()).unwrap_or_else(|_| value.clone())
        }
        other => other.clone(),
    }
}

struct Writer<'a> {
    options: &'a RenderOptions,
    diagnostics: Vec<Diagnostic>,
    blocked: bool,
    /// Whether the value being written has had a loss.
    touched: bool,
    /// Whether that loss leaves nothing to compare the value with.
    unknown: bool,
    /// What the values with a loss should read back as, `None` for any value.
    adjusted: HashMap<Slot, Option<FieldValue>>,
    /// The positions of the comments that could not be written.
    dropped_comments: HashSet<usize>,
    /// The position in the output of the entry being written.
    position: usize,
    /// Macros defined above the value being written, as spelt in the file, lower case.
    defined: HashSet<String>,
    /// For a macro that the model calls something else: its name in the file, by the
    /// lower-case model name.
    file_names: HashMap<String, String>,
    entry: Option<String>,
    field: Option<String>,
}

impl<'a> Writer<'a> {
    fn new(options: &'a RenderOptions) -> Self {
        Self {
            options,
            diagnostics: Vec::new(),
            blocked: false,
            touched: false,
            unknown: false,
            adjusted: HashMap::new(),
            dropped_comments: HashSet::new(),
            position: 0,
            defined: HashSet::new(),
            file_names: HashMap::new(),
            entry: None,
            field: None,
        }
    }

    /// Takes the macro names that hold just above block `index` of a document.
    fn at_block(&mut self, document: &SourceDocument, lowered: &Lowered, index: usize) {
        self.defined = document.blocks()[..index]
            .iter()
            .filter_map(|b| match &b.kind {
                BlockKind::String { name, .. } => {
                    Some(document.slice(name.clone()).to_ascii_lowercase())
                }
                _ => None,
            })
            .collect();
        let mut current = HashMap::new();
        for renamed in lowered.renamed.iter().filter(|r| r.block < index) {
            current.insert(renamed.from.to_ascii_lowercase(), renamed);
        }
        self.file_names = current
            .into_values()
            .map(|r| (r.to.to_ascii_lowercase(), r.from.clone()))
            .collect();
    }

    fn note(&mut self, code: &'static str, severity: Severity, message: impl Into<String>) {
        let mut diagnostic = Diagnostic::new(code, severity, message);
        if let Some(entry) = &self.entry {
            diagnostic = diagnostic.in_entry(entry.clone());
        }
        if let Some(field) = &self.field {
            diagnostic = diagnostic.in_field(field.clone());
        }
        self.diagnostics.push(diagnostic);
    }

    /// Records a data loss, which blocks the output unless the policy allows it.
    fn lose(&mut self, code: &'static str, message: impl Into<String>) {
        let allowed = self.options.allow_loss.allows(code);
        self.blocked |= !allowed;
        self.touched = true;
        self.unknown |= matches!(code, "convert.lossText" | "convert.lossName");
        let severity = if allowed {
            Severity::Warning
        } else {
            Severity::Error
        };
        self.note(code, severity, message);
    }

    /// Ends the writing of a value: after a loss it is compared with `expected`.
    fn record(&mut self, slot: Slot, expected: impl FnOnce() -> FieldValue) {
        if self.touched {
            let expected = (!self.unknown).then(expected);
            self.adjusted.insert(slot, expected);
        }
        (self.touched, self.unknown) = (false, false);
    }

    fn macro_name(&self, name: &str) -> String {
        self.file_names
            .get(&name.to_ascii_lowercase())
            .map_or_else(|| name.to_owned(), Clone::clone)
    }

    /// White space as BibTeX reads it, and braces that it can read.
    fn clean(&mut self, text: &str, trim_start: bool, trim_end: bool) -> String {
        let clean = collapsed(text, trim_start, trim_end);
        if clean != text {
            let message = "BibTeX compresses white space and trims the values of fields";
            self.lose("convert.lossWhitespace", message);
        }
        self.balance(clean)
    }

    fn balance(&mut self, text: String) -> String {
        if balanced(&text) {
            return text;
        }
        let message = "unbalanced braces cannot be written in BibTeX: they are dropped";
        self.lose("convert.lossBraces", message);
        drop_unmatched(&text)
    }

    /// The TeX of decoded text: the first spelling that the reader reads back.
    fn tex(&mut self, text: &str, math: &mut Math) -> String {
        let target = decode_bibtex(text);
        let accents: &[Accents] = if self.options.tex_accents {
            &[Accents::Braced, Accents::Bare, Accents::Utf8]
        } else {
            &[Accents::Utf8]
        };
        let start = *math;
        for dashes in [true, false] {
            for &accents in accents {
                let mut state = start;
                let out = encode(text, Style { accents, dashes }, &mut state);
                if balanced(&out) && decode_bibtex(&out) == target {
                    *math = state;
                    if self.options.tex_accents && !out.is_ascii() {
                        let message = "some characters have no TeX command: they stay UTF-8";
                        self.note("convert.nonAscii", Severity::Info, message);
                    }
                    return out;
                }
            }
        }
        self.lose("convert.lossText", "the text would be read differently");
        let style = Style {
            accents: Accents::Utf8,
            dashes: false,
        };
        encode(text, style, math)
    }

    /// The value of a field, with its delimiters.
    fn field(&mut self, name: &str, value: &FieldValue) -> String {
        (self.touched, self.unknown) = (false, false);
        self.field = Some(name.to_ascii_lowercase());
        let folded = name.to_ascii_lowercase();
        let tex = is_tex_field(name) && !NameFields::default().contains(name);
        let out = match value {
            FieldValue::Names(list) => {
                if !NameFields::default().contains(name) {
                    let message = "a BibTeX file does not say that this field holds names: \
                                   list it in `name_fields` to read it back";
                    self.note("convert.undeclaredNameField", Severity::Warning, message);
                }
                format!("{{{}}}", self.names(name, list))
            }
            FieldValue::Text(text)
                if folded == "month"
                    && MONTHS.contains(&text.as_str())
                    && !self.defined.contains(text) =>
            {
                text.clone()
            }
            FieldValue::Text(text) => {
                let clean = self.clean(text, true, true);
                if tex {
                    format!("{{{}}}", self.tex(&clean, &mut Math::default()))
                } else {
                    format!("{{{clean}}}")
                }
            }
            FieldValue::Expression(expression) => {
                self.concatenation(expression.pieces(), tex, true)
            }
        };
        self.record(Slot::Field(self.position, folded), || applied(value, true));
        self.field = None;
        out
    }

    /// Pieces joined by `#`. Text is encoded if `tex`; `trim` is for the value of a field.
    fn concatenation(&mut self, pieces: &[Piece], tex: bool, trim: bool) -> String {
        let mut math = Math::default();
        let last = pieces.len() - 1;
        let mut out = Vec::new();
        for (i, piece) in pieces.iter().enumerate() {
            match piece {
                Piece::Macro(name) => out.push(self.macro_name(name)),
                Piece::Text(text) if text.is_empty() => {}
                Piece::Text(text) => {
                    let mut clean = self.clean(text, trim && i == 0, trim && i == last);
                    if tex {
                        clean = self.tex(&clean, &mut math);
                    }
                    out.push(quoted(&clean));
                }
            }
        }
        out.join(" # ")
    }

    fn definition(&mut self, value: &FieldValue, decoded: bool) -> String {
        (self.touched, self.unknown) = (false, false);
        match value {
            FieldValue::Expression(e) => self.concatenation(e.pieces(), decoded, false),
            _ => {
                let mut clean = self.clean(value.as_text().unwrap_or_default(), false, false);
                if decoded {
                    clean = self.tex(&clean, &mut Math::default());
                }
                quoted(&clean)
            }
        }
    }

    /// A preamble is TeX code, written as it is.
    fn preamble(&mut self, value: &FieldValue) -> String {
        (self.touched, self.unknown) = (false, false);
        match value {
            FieldValue::Expression(expression) => {
                let parts: Vec<String> = expression
                    .pieces()
                    .iter()
                    .map(|piece| match piece {
                        Piece::Macro(name) => self.macro_name(name),
                        Piece::Text(text) => quoted(&self.balance(text.clone())),
                    })
                    .collect();
                parts.join(" # ")
            }
            _ => quoted(&self.balance(value.as_text().unwrap_or_default().to_owned())),
        }
    }

    /// The `@comment` block, in the delimiters that give the body back.
    fn comment(&mut self, body: &str) -> Option<String> {
        let found = [('{', '}'), ('(', ')')].iter().find_map(|(open, close)| {
            let block = format!("@comment{open}{body}{close}");
            let tree = parser::parse(&block);
            match &tree.blocks[..] {
                [only] => match &only.kind {
                    BlockKind::Comment { body: Some(range) } if block[range.clone()] == *body => {
                        Some(block.clone())
                    }
                    _ => None,
                },
                _ => None,
            }
        });
        if found.is_none() {
            let message = "a comment with unbalanced delimiters cannot be written: it is dropped";
            self.lose("convert.lossComments", message);
        }
        found
    }

    fn names(&mut self, field: &str, list: &NameList) -> String {
        let collaboration = is_collaboration_field(field);
        let tex_accents = self.options.tex_accents;
        let mut names = Vec::new();
        for person in list.names() {
            names.push(self.name(person, collaboration));
        }
        if list.is_truncated() {
            names.push("others".to_owned());
        }
        let line = names.join(" and ");
        if !names.is_empty() && split_names(&line) != names {
            let message = "the names run together when joined by `and`";
            self.lose("convert.lossName", message);
        }
        if tex_accents && !line.is_ascii() {
            let message = "some characters have no TeX command: they stay UTF-8";
            self.note("convert.nonAscii", Severity::Info, message);
        }
        line
    }

    fn name(&mut self, person: &Person, collaboration: bool) -> String {
        let tex_accents = self.options.tex_accents;
        let target = comparable(person, tex_accents);
        let accents: &[Accents] = if tex_accents {
            &[Accents::Braced, Accents::Bare, Accents::Utf8]
        } else {
            &[Accents::Utf8]
        };
        for &accents in accents {
            let style = Style {
                accents,
                dashes: false,
            };
            for special in [false, true] {
                let part = |text: &str| {
                    let mut out = encode(text, style, &mut Math::default());
                    if special {
                        out = special_characters(&out);
                    }
                    out
                };
                let found = map_person(person, part)
                    .and_then(|p| spelling(&p, collaboration))
                    .filter(|text| {
                        balanced(text)
                            && compress(text) == *text
                            && trim_trailing_commas(text) == text
                            && split_names(text).len() == 1
                            && parse_name(text, collaboration)
                                .is_ok_and(|read| comparable(&read, tex_accents) == target)
                    });
                if let Some(text) = found {
                    return text;
                }
            }
        }
        let text = spell_name(person);
        self.lose(
            "convert.lossName",
            format!("the name {text:?} would be read differently"),
        );
        drop_unmatched(&compress(&text))
    }

    fn entry_block(&mut self, entry: &Entry, newline: &str) -> String {
        self.entry = Some(entry.key().to_string());
        let kind = entry.entry_type().as_str().to_ascii_lowercase();
        let fields: Vec<String> = entry
            .fields()
            .iter()
            .map(|(name, value)| {
                let value = self.field(name, value);
                format!("\t{} = {value}", name.to_ascii_lowercase())
            })
            .collect();
        self.entry = None;
        let fields = fields.join(&format!(",{newline}"));
        let end = if fields.is_empty() { "" } else { newline };
        format!("@{kind}{{{},{newline}{fields}{end}}}", entry.key())
    }

    /// The bibliography without macros, which were asked to be expanded.
    fn expand(&mut self, source: &Bibliography) -> Result<Bibliography, Failure> {
        let name_fields = name_fields(source.entries());
        let mut expansion = Expansion::default();
        let mut resolve = |value: &FieldValue| {
            source
                .resolve_within(value, &mut expansion)
                .map_err(|e| Failure::from(Diagnostic::from(e)))
        };
        let mut out = Bibliography::new();
        let mut expanded = !source.strings().is_empty();
        for entry in source.entries() {
            let mut new = Entry::new(entry.key().clone(), entry.entry_type().clone());
            for (name, value) in entry.fields().iter() {
                let value = match value {
                    FieldValue::Expression(_) => {
                        expanded = true;
                        // BibTeX compresses and trims what a field expands to.
                        let line = collapsed(&resolve(value)?, true, true);
                        if name_fields.contains(name) {
                            let options = NameOptions {
                                permissive: true,
                                warn_ambiguous: false,
                            };
                            let list = parse_bibtex_name_list(name, &line, options, |_, _, _| {})
                                .ok_or_else(|| {
                                target("an expanded name list cannot be read")
                            })?;
                            let people = list.names().iter().map(decode_person).collect();
                            NameList::new(people, list.is_truncated()).into()
                        } else {
                            FieldValue::Text(line)
                        }
                    }
                    other => other.clone(),
                };
                new.add_with(name, value, &name_fields)
                    .map_err(Diagnostic::from)?;
            }
            out.push(new);
        }
        for value in source.preambles() {
            expanded |= matches!(value, FieldValue::Expression(_));
            out.push_preamble(resolve(value)?)
                .map_err(Diagnostic::from)?;
        }
        out.comments_mut().extend_from_slice(source.comments());
        if expanded {
            self.note(
                "convert.lossMacros",
                Severity::Info,
                "macros are expanded and `strings` is omitted",
            );
        }
        Ok(out)
    }

    /// Reads `out` back. It must say what `entries` and the document data of `rest` say,
    /// after the allowed losses.
    fn verify(
        &mut self,
        out: &str,
        entries: &[&Entry],
        rest: &Bibliography,
        edited: bool,
    ) -> Result<(), Failure> {
        let options = ParseOptions {
            // An edited file keeps whatever was wrong with it.
            permissive: edited || !self.adjusted.is_empty(),
            name_fields: name_fields(entries.iter().copied()),
        };
        let read = super::parse(out.as_bytes(), &options)?.value;
        let mut expected = Bibliography::new();
        expected
            .entries_mut()
            .extend(entries.iter().map(|&e| e.clone()));
        for definition in rest.strings() {
            expected
                .push_string(definition.clone())
                .map_err(Diagnostic::from)?;
        }
        let undecoded = undecoded_macros(&expected);
        let accents = self.options.tex_accents;
        let any = || FieldValue::from("");
        let after_losses = |slot: &Slot| {
            let adjusted = self.adjusted.get(slot)?;
            Some(adjusted.clone().unwrap_or_else(any))
        };
        let as_read = |slot: &Slot| matches!(self.adjusted.get(slot), Some(None)).then(any);
        let entries = expected.entries();
        let mut left = statements(
            &expected,
            entries,
            &undecoded,
            accents,
            edited,
            after_losses,
        );
        let entries = read.entries();
        let mut right = statements(&read, entries, &undecoded, accents, edited, as_read);
        for (i, value) in rest.preambles().iter().enumerate() {
            let value = after_losses(&Slot::Preamble(i)).unwrap_or_else(|| value.clone());
            left.push(("@preamble".to_owned(), value));
        }
        for (i, value) in read.preambles().iter().enumerate() {
            let value = as_read(&Slot::Preamble(i)).unwrap_or_else(|| value.clone());
            right.push(("@preamble".to_owned(), value));
        }
        let comment = |c: &String| ("@comment".to_owned(), c.as_str().into());
        let written = rest.comments().iter().enumerate();
        let written = written.filter(|(i, _)| !self.dropped_comments.contains(i));
        left.extend(written.map(|(_, c)| comment(c)));
        right.extend(read.comments().iter().map(comment));
        if left == right {
            return Ok(());
        }
        let at = left.iter().zip(&right).position(|(a, b)| a != b);
        let at = at.unwrap_or(left.len().min(right.len()));
        let what = left.get(at).or_else(|| right.get(at));
        let what = what.map_or("", |(label, _)| label.as_str());
        let message = format!("BibTeX cannot say this: {what:?} would be read differently");
        self.diagnostics.push(Diagnostic::new(
            "convert.unfaithful",
            Severity::Error,
            message,
        ));
        Err(Failure {
            diagnostics: self.diagnostics.clone(),
        })
    }
}

/// What a bibliography says, as labelled values in order, with TeX spellings unified.
/// The fields of an edited file keep their places, so their order is then not compared.
/// `replaced` gives the values to take instead of those of the bibliography.
fn statements(
    bibliography: &Bibliography,
    entries: &[Entry],
    undecoded: &HashSet<String>,
    tex_accents: bool,
    any_field_order: bool,
    replaced: impl Fn(&Slot) -> Option<FieldValue>,
) -> Vec<(String, FieldValue)> {
    let value = |name: &str, value: &FieldValue, decoded: bool| match value {
        FieldValue::Text(text) if decoded => FieldValue::Text(decode_bibtex(text)),
        FieldValue::Names(list) => {
            let people = list.names().iter().map(|p| comparable(p, tex_accents));
            NameList::new(people.collect(), list.is_truncated()).into()
        }
        FieldValue::Expression(expression) => {
            let pieces = expression.pieces();
            if let [Piece::Macro(month)] = pieces
                && name == "month"
                && MONTHS.iter().any(|m| m.eq_ignore_ascii_case(month))
                && !bibliography
                    .strings()
                    .iter()
                    .any(|d| d.name().eq_ignore_ascii_case(month))
            {
                return FieldValue::Text(month.to_ascii_lowercase());
            }
            let pieces = pieces
                .iter()
                .filter(|p| !matches!(p, Piece::Text(s) if s.is_empty()))
                .map(|p| match p {
                    Piece::Text(s) if decoded => Piece::Text(decode_bibtex(s)),
                    other => other.clone(),
                });
            FieldValue::from_pieces(pieces.collect()).unwrap_or_else(|_| value.clone())
        }
        other => other.clone(),
    };
    let mut out = Vec::new();
    for (i, entry) in entries.iter().enumerate() {
        let kind = entry.entry_type().as_str().to_ascii_lowercase();
        out.push((format!("@{kind}{{{}", entry.key()), "".into()));
        let mut fields: Vec<_> = entry
            .fields()
            .iter()
            .map(|(name, v)| {
                let name = name.to_ascii_lowercase();
                let other = replaced(&Slot::Field(i, name.clone()));
                let v = value(&name, other.as_ref().unwrap_or(v), is_tex_field(&name));
                (name, v)
            })
            .collect();
        if any_field_order {
            fields.sort_by(|a, b| a.0.cmp(&b.0));
        }
        out.extend(fields);
    }
    out.extend(bibliography.strings().iter().map(|d: &StringDefinition| {
        let decoded = !undecoded.contains(&d.name().to_ascii_lowercase());
        let label = format!("@string {}", d.name());
        let other = replaced(&Slot::Macro(d.name().to_ascii_lowercase()));
        (
            label,
            value("", other.as_ref().unwrap_or(d.value()), decoded),
        )
    }));
    out
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use serde_json::Value as Json;

    use super::*;
    use crate::{Format, LossPolicy, parse, parse_source, render};

    fn options() -> RenderOptions {
        RenderOptions::default()
    }

    fn accented() -> RenderOptions {
        RenderOptions {
            tex_accents: true,
            ..options()
        }
    }

    fn read(text: &[u8], format: Format) -> Bibliography {
        parse(text, format, &ParseOptions::default())
            .unwrap_or_else(|e| panic!("{e}\n{}", String::from_utf8_lossy(text)))
            .value
    }

    fn write(bibliography: &Bibliography, format: Format, options: &RenderOptions) -> String {
        let out = render(bibliography, format, options).unwrap_or_else(|e| panic!("{e}"));
        String::from_utf8(out.value).unwrap()
    }

    fn bib(text: &str) -> Bibliography {
        read(text.as_bytes(), Format::Bibtex)
    }

    fn canonical(bibliography: &Bibliography) -> String {
        write(bibliography, Format::Bibtex, &options())
    }

    fn entry(key: &str, fields: &[(&str, FieldValue)]) -> Entry {
        let mut entry = Entry::new(
            CitationKey::new(key).unwrap(),
            crate::EntryType::new("misc").unwrap(),
        );
        for (name, value) in fields {
            entry.add(*name, value.clone()).unwrap();
        }
        entry
    }

    fn single(fields: &[(&str, FieldValue)]) -> Bibliography {
        let mut bibliography = Bibliography::new();
        bibliography.push(entry("k", fields));
        bibliography
    }

    fn codes(failure: &Failure) -> Vec<&'static str> {
        failure.diagnostics.iter().map(Diagnostic::code).collect()
    }

    fn fixture(path: &str) -> String {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures")
            .join(path);
        std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
    }

    fn corpus() -> Vec<String> {
        let mut files: Vec<String> = ["references", "referencesRaw", "references_roundtrip"]
            .iter()
            .map(|n| fixture(&format!("data/{n}.bib")))
            .collect();
        let manifest: Json = serde_json::from_str(&fixture("manifest.json")).unwrap();
        for case in manifest["cases"].as_array().unwrap() {
            let path = case["inputs"]["input"]["path"].as_str().unwrap_or_default();
            if path.ends_with(".bib") {
                files.push(fixture(path));
            }
        }
        files.push(
            "% note\n@string{jn = \"Example Journal\"}\n@preamble{\"\\newcommand{\\x}{y}\" # jn}\n\
             @comment{jabref-meta: x}\n@ARTICLE{a, Title = \"The {CMB} of K{\\\"o}ln\",\n \
             author = {van der Waals, J. D. and {Pierre Auger Collaboration} and Ford, Jr., H. \
             and {\\\"O}zg{\\\"u}r, A. and {\\\"O}rn Berg, M. and others},\n journal = jn # \" B\",\n \
             month = jan, note = {}, pages = {1--2}, title2 = {a_b},\n \
             abstract = {$a_b$ \\& 5\\% \\url{x_y#z} a~b \\ss{}a {\\'E}cole \\'{e}}}\n\
             @misc{child, crossref = {parent}}\n@misc{parent, year = 2026}"
                .to_owned(),
        );
        files
    }

    #[test]
    fn the_example_of_the_model() {
        let bibliography = bib(
            "% checked by me\n@string{jn = \"Example Journal\"}\n\n@ARTICLE{example2026,\n\
             Title   = \"The {CMB} of K{\\\"o}ln\",\n\
             author  = {van der Waals, Johannes D. and {Pierre Auger Collaboration}},\n\
             journal = jn # \" B\",\n month   = jan,\n note    = {}\n}\n",
        );
        let expected = "@string{jn = \"Example Journal\"}\n\n@article{example2026,\n\
                        \ttitle = {The {CMB} of Köln},\n\
                        \tauthor = {van der Waals, Johannes D. and {Pierre Auger Collaboration}},\n\
                        \tjournal = jn # \" B\",\n\tmonth = jan,\n\tnote = {}\n}\n";
        assert_eq!(canonical(&bibliography), expected);
    }

    /// BibTeX to model to BibTeX to model is stable, and so is the second rendering.
    #[test]
    fn round_trips_are_fixed_points() {
        for file in corpus() {
            for options in [options(), accented()] {
                let first = write(&bib(&file), Format::Bibtex, &options);
                let second = bib(&first);
                assert_eq!(write(&second, Format::Bibtex, &options), first, "{file}");
                assert_eq!(bib(&write(&second, Format::Bibtex, &options)), second);
            }
        }
    }

    #[test]
    fn six_conversions_keep_the_model() {
        for file in corpus() {
            let start = bib(&canonical(&bib(&file)));
            let json = write(&start, Format::Json, &options());
            let yaml = write(&start, Format::Yaml, &options());
            let from_json = read(json.as_bytes(), Format::Json);
            let from_yaml = read(yaml.as_bytes(), Format::Yaml);
            assert_eq!(from_json, start, "{file}");
            assert_eq!(from_yaml, start, "{file}");
            assert_eq!(write(&from_json, Format::Yaml, &options()), yaml);
            assert_eq!(write(&from_yaml, Format::Json, &options()), json);
            assert_eq!(bib(&canonical(&from_json)), start);
            assert_eq!(bib(&canonical(&from_yaml)), start);
        }
    }

    #[test]
    fn escapes_only_where_needed() {
        let title = r"a & b \& c 5% #1 x_y $p_1$ \url{a_b} a~b Köln – \\& {$_$}";
        let out = canonical(&single(&[("title", title.into())]));
        let expected = r"a \& b \& c 5\% \#1 x\_y $p_1$ \url{a_b} a~b Köln -- \\\& {$_$}";
        assert!(out.contains(&format!("title = {{{expected}}}")), "{out}");
        let out = canonical(&single(&[("url", "a_b&c%#--".into())]));
        assert!(out.contains("url = {a_b&c%#--}"), "{out}");
    }

    #[test]
    fn tex_accents() {
        let bibliography = single(&[("title", "Über Šarčević é É ß ~ “x” α".into())]);
        let out = write(&bibliography, Format::Bibtex, &accented());
        let expected = r#"\"Uber \v{S}ar{\v{c}}evi{\'c} \'e \'E {\ss{}} ~ “x” α"#;
        assert!(out.contains(expected), "{out}");
        let back = bib(&out);
        assert_eq!(back, bibliography);
    }

    /// The spellings were checked with BibTeX 0.99e (TeX Live 2026).
    #[test]
    fn names_that_bibtex_would_misread() {
        let person = |family: &str, prefix: Option<&str>, suffix: Option<&str>| {
            let owned = |p: Option<&str>| p.map(str::to_owned);
            Person::personal(family, None, owned(prefix), owned(suffix)).unwrap()
        };
        for (person, expected) in [
            (person("Van Beethoven", None, None), "Van{ }Beethoven"),
            (person("Ford", None, Some("III")), "Ford, III, {}"),
            (person("{Ö}rn Berg", None, None), r#"{\"O}rn{ }Berg"#),
        ] {
            let names: FieldValue = NameList::new(vec![person], false).into();
            let bibliography = single(&[("author", names)]);
            let out = canonical(&bibliography);
            assert!(out.contains(&format!("author = {{{expected}}}")), "{out}");
            assert_eq!(bib(&out), bibliography);
        }
    }

    #[test]
    fn months_and_macros() {
        let text = "@string{jan = \"x\"}\n@misc{a, month = jan, note = {jan}}";
        let out = canonical(&bib(text));
        assert!(
            out.contains("month = jan") && bib(&out) == bib(text),
            "{out}"
        );
        let mut defined = bib("@string{jan = \"x\"}");
        defined.push(entry("k", &[("month", "jan".into())]));
        assert!(canonical(&defined).contains("month = {jan}"));
        assert!(canonical(&single(&[("month", "Jan".into())])).contains("month = {Jan}"));

        let expand = RenderOptions {
            macros: MacroMode::Expand,
            ..options()
        };
        let source = bib("@string{a = \"Doe, J.\"}\n@misc{k, author = a, title = a # \" &\"}");
        let out = write(&source, Format::Bibtex, &expand);
        assert_eq!(
            out,
            "@misc{k,\n\tauthor = {Doe, J.},\n\ttitle = {Doe, J. \\&}\n}\n"
        );
    }

    #[test]
    fn parents_follow_children() {
        let text = "@misc{p, year = 1}\n@misc{x,}\n@misc{c, crossref = {P}}";
        let keys: Vec<_> = bib(&canonical(&bib(text)))
            .entries()
            .iter()
            .map(|e| e.key().to_string())
            .collect();
        assert_eq!(keys, ["x", "c", "p"]);
    }

    #[test]
    fn losses_block_unless_allowed() {
        let allow = RenderOptions {
            allow_loss: LossPolicy::AllowAll,
            ..options()
        };
        for (value, code) in [
            (r"a} b", "convert.lossBraces"),
            (r"set \{x", "convert.lossBraces"),
            ("a\n\nb", "convert.lossWhitespace"),
            (" a", "convert.lossWhitespace"),
        ] {
            for field in ["title", "url"] {
                let bibliography = single(&[(field, value.into())]);
                let failure = render(&bibliography, Format::Bibtex, &options()).unwrap_err();
                assert_eq!(codes(&failure), [code], "{value:?}");
                let out = write(&bibliography, Format::Bibtex, &allow);
                bib(&out);
            }
        }
        let mut bibliography = Bibliography::new();
        bibliography.comments_mut().push("} {".to_owned());
        let failure = render(&bibliography, Format::Bibtex, &options()).unwrap_err();
        assert_eq!(codes(&failure), ["convert.lossComments"]);

        let mut extended = single(&[]);
        extended.extensions_mut().insert("a".into(), 1.into());
        let failure = render(&extended, Format::Bibtex, &options()).unwrap_err();
        assert_eq!(codes(&failure), ["convert.lossExtensions"]);
    }

    /// Nothing that would read back differently is written.
    #[test]
    fn what_bibtex_cannot_say_is_refused() {
        // A definition that uses a month before the month is redefined.
        let mut bibliography = Bibliography::new();
        for (name, value) in [
            (
                "x",
                FieldValue::from_pieces(vec![Piece::Macro("jan".into())]).unwrap(),
            ),
            ("jan", "J".into()),
        ] {
            let definition = StringDefinition::new(name, value).unwrap();
            bibliography.push_string(definition).unwrap();
        }
        let failure = render(&bibliography, Format::Bibtex, &options()).unwrap_err();
        assert_eq!(codes(&failure), ["convert.unfaithful"]);
    }

    fn allowing(code: &str) -> RenderOptions {
        RenderOptions {
            allow_loss: LossPolicy::Allow([code.to_owned()].into()),
            ..options()
        }
    }

    fn reference(name: &str) -> FieldValue {
        FieldValue::from_pieces(vec![Piece::Macro(name.into())]).unwrap()
    }

    fn define(bibliography: &mut Bibliography, name: &str, value: FieldValue) {
        let definition = StringDefinition::new(name, value).unwrap();
        bibliography.push_string(definition).unwrap();
    }

    #[test]
    fn an_allowed_loss_does_not_disable_the_read_back() {
        let mut bibliography = Bibliography::new();
        define(&mut bibliography, "x", reference("jan"));
        define(&mut bibliography, "jan", "J".into());
        bibliography.extensions_mut().insert("a".into(), 1.into());
        let allow = allowing("convert.lossExtensions");
        let failure = render(&bibliography, Format::Bibtex, &allow).unwrap_err();
        assert!(codes(&failure).contains(&"convert.unfaithful"));

        let text = "@string{j=\"x\"}\n@misc{a, t = j}\n@string{j=\"y\"}\n@misc{b, t = j}";
        let document = parse_source(text.as_bytes()).unwrap();
        let lowered = document.lower(&ParseOptions::default()).unwrap().value;
        let mut new = entry("c", &[]);
        new.extensions_mut().insert("a".into(), 1.into());
        let edits = [
            Edit::SetField {
                entry: 1,
                name: "u".into(),
                value: reference("j"),
            },
            Edit::Append(new),
        ];
        let failure = document.edit(&lowered, &edits, &allow).unwrap_err();
        assert!(codes(&failure).contains(&"convert.unfaithful"));

        // A lost value does not excuse the rest.
        let mut bibliography = single(&[("title", "a  b".into())]);
        define(&mut bibliography, "x", reference("jan"));
        define(&mut bibliography, "jan", "J".into());
        let allow = allowing("convert.lossWhitespace");
        let failure = render(&bibliography, Format::Bibtex, &allow).unwrap_err();
        assert!(codes(&failure).contains(&"convert.unfaithful"));

        // Losses of every kind, each compared after it.
        let mut bibliography = single(&[("title", " a}  b ".into()), ("note", reference("x"))]);
        define(&mut bibliography, "x", " c} ".into());
        bibliography.push_preamble("d}").unwrap();
        bibliography.comments_mut().push("} {".to_owned());
        bibliography.comments_mut().push("kept".to_owned());
        let allow = RenderOptions {
            allow_loss: LossPolicy::AllowAll,
            ..options()
        };
        write(&bibliography, Format::Bibtex, &allow);
    }

    #[test]
    fn every_math_delimiter_is_math_to_reader_and_writer() {
        for title in [
            r"$$50 \% x$$",
            r"\(50 \% x\)",
            r"\[50 \& x\]",
            r"\ensuremath{50 \%}",
            r"\cite{a_b} \doi{10.1/a_b%c} \label{a--b} \ref*{x_#}",
        ] {
            let source = bib(&format!("@misc{{k, title = {{{title}}}}}"));
            assert_eq!(source.entries()[0].get("title"), Some(&title.into()));
            let out = canonical(&source);
            assert!(out.contains(&format!("title = {{{title}}}")), "{out}");
        }
        let out = canonical(&single(&[("title", r"\cite[a & b]{c_d} e_f".into())]));
        assert!(out.contains(r"\cite[a \& b]{c_d} e\_f"), "{out}");
    }

    #[test]
    fn trailing_commas_are_dropped_from_bibtex_names() {
        let text = "@misc{k, author = {Doe, Jane, and Roe, Richard}, editor = {Jane Doe,}}";
        let parsed = parse(text.as_bytes(), Format::Bibtex, &ParseOptions::default()).unwrap();
        let dropped = parsed.diagnostics.iter();
        let dropped = dropped.filter(|d| d.code() == "name.trailingComma");
        assert_eq!(dropped.count(), 2);
        let out = canonical(&parsed.value);
        assert!(
            out.contains("author = {Doe, Jane and Roe, Richard}"),
            "{out}"
        );
        assert!(out.contains("editor = {Doe, Jane}"), "{out}");
    }

    #[test]
    fn expansion_compresses_white_space_as_bibtex_does() {
        let source = bib("@string{a=\"x \"}\n@misc{k, title = a # \" y\", note = a, author = a}");
        let expand = RenderOptions {
            macros: MacroMode::Expand,
            ..options()
        };
        assert_eq!(
            write(&source, Format::Bibtex, &expand),
            "@misc{k,\n\ttitle = {x y},\n\tnote = {x},\n\tauthor = {x}\n}\n"
        );
    }

    #[test]
    fn expansion_is_bounded_over_all_values() {
        let mut bibliography = Bibliography::new();
        define(&mut bibliography, "a", "x".repeat(1 << 23).into());
        for i in 0..9 {
            bibliography.push(entry(&format!("k{i}"), &[("note", reference("a"))]));
        }
        let expand = RenderOptions {
            macros: MacroMode::Expand,
            ..options()
        };
        for format in [Format::Bibtex, Format::Json, Format::Yaml] {
            let failure = render(&bibliography, format, &expand).unwrap_err();
            assert_eq!(codes(&failure), ["bibtex.expansionLimit"], "{format:?}");
        }
    }

    #[test]
    fn too_many_syntax_errors_lose_nothing_unnoticed() {
        let text = format!("{}@misc{{late,}}", "@ \n".repeat(1000));
        for permissive in [false, true] {
            let options = ParseOptions {
                permissive,
                ..ParseOptions::default()
            };
            let failure = parse(text.as_bytes(), Format::Bibtex, &options).unwrap_err();
            assert!(codes(&failure).contains(&"bibtex.tooManyErrors"));
        }
        // With nothing left to read, nothing is lost.
        let options = ParseOptions {
            permissive: true,
            ..ParseOptions::default()
        };
        parse("@ \n".repeat(1000).as_bytes(), Format::Bibtex, &options).unwrap();
    }

    #[test]
    fn a_foreign_lowering_is_refused() {
        let long = parse_source(b"@misc{a, t = {1}}\n@misc{b, t = {2}, u = {3}}").unwrap();
        let lowered = long.lower(&ParseOptions::default()).unwrap().value;
        for other in [
            "@misc{a, t = {1}}",
            "",
            "@misc{c, t = {1}}\n@misc{b, t = {2}, u = {3}}",
        ] {
            let document = parse_source(other.as_bytes()).unwrap();
            let edits = [set(1, "t", "x")];
            let failure = document.edit(&lowered, &edits, &options()).unwrap_err();
            assert_eq!(codes(&failure), ["bibtex.editTarget"], "{other:?}");
        }
        let mut changed = lowered.clone();
        changed.bibliography.entries_mut().pop();
        let failure = long
            .edit(&changed, &[set(0, "t", "x")], &options())
            .unwrap_err();
        assert_eq!(codes(&failure), ["bibtex.editTarget"]);
    }

    fn edit(text: &str, edits: &[Edit]) -> Result<String, Failure> {
        let document = parse_source(text.as_bytes()).unwrap();
        let lowered = document.lower(&ParseOptions::default()).unwrap().value;
        let out = document.edit(&lowered, edits, &options())?;
        Ok(String::from_utf8(out.value).unwrap())
    }

    fn set(entry: usize, name: &str, value: &str) -> Edit {
        Edit::SetField {
            entry,
            name: name.to_owned(),
            value: value.into(),
        }
    }

    fn remove(entry: usize, name: &str) -> Edit {
        Edit::RemoveField {
            entry,
            name: name.to_owned(),
        }
    }

    #[test]
    fn no_edit_changes_no_byte() {
        for file in corpus() {
            let file = format!("\u{feff}{}", file.replace('\n', "\r\n"));
            assert_eq!(edit(&file, &[]).unwrap(), file);
            // Setting a value to what it is changes nothing either.
            let lowered = parse_source(file.as_bytes())
                .unwrap()
                .lower(&ParseOptions::default())
                .unwrap()
                .value;
            let same: Vec<Edit> = lowered
                .bibliography
                .entries()
                .iter()
                .enumerate()
                .flat_map(|(entry, e)| {
                    e.fields().iter().map(move |(name, value)| Edit::SetField {
                        entry,
                        name: name.to_owned(),
                        value: value.clone(),
                    })
                })
                .collect();
            assert_eq!(edit(&file, &same).unwrap(), file);
        }
    }

    const FILE: &str = "% mine\r\n@ARTICLE{a,\r\n    Title   = \"Old\",\r\n    year    = 2025\r\n}\r\n\
                        \r\n% theirs\r\n@misc(b, note={n})\r\n";

    #[test]
    fn edits_rewrite_only_their_nodes() {
        let out = edit(FILE, &[set(0, "title", "R&D")]).unwrap();
        assert_eq!(out, FILE.replace("\"Old\"", "{R\\&D}"));

        let out = edit(FILE, &[set(0, "volume", "3")]).unwrap();
        assert_eq!(out, FILE.replace("2025", "2025,\r\n    volume = {3}"));

        let out = edit(FILE, &[remove(0, "year"), set(0, "doi", "x")]).unwrap();
        assert_eq!(out, FILE.replace("year    = 2025", "doi = {x}"));

        let out = edit(FILE, &[remove(0, "title")]).unwrap();
        assert_eq!(out, FILE.replace("\r\n    Title   = \"Old\",", ""));

        let out = edit(FILE, &[set(1, "year", "1")]).unwrap();
        assert_eq!(
            out,
            FILE.replace("note={n}", "note={n} year = {1}")
                .replace("{n} year", "{n}, year")
        );

        let key = CitationKey::new("c").unwrap();
        let out = edit(FILE, &[Edit::SetKey { entry: 1, key }]).unwrap();
        assert_eq!(out, FILE.replace("misc(b", "misc(c"));

        let out = edit(FILE, &[Edit::Remove { entry: 0 }]).unwrap();
        let start = FILE.find('@').unwrap();
        let end = FILE.find("\r\n\r\n%").unwrap();
        assert_eq!(out, format!("{}{}", &FILE[..start], &FILE[end..]));

        let new = entry("d", &[("title", "T".into())]);
        let out = edit(FILE, &[Edit::Append(new)]).unwrap();
        assert_eq!(
            out,
            format!("{FILE}\r\n@misc{{d,\r\n\ttitle = {{T}}\r\n}}\r\n")
        );

        let empty = "@misc{a}\n@misc{b,}";
        let out = edit(empty, &[set(0, "year", "1"), set(1, "year", "2")]).unwrap();
        assert_eq!(out, "@misc{a,\n\tyear = {1}}\n@misc{b,\n\tyear = {2}}");

        assert!(edit(FILE, &[remove(0, "nothing")]).is_err());
        assert!(edit(FILE, &[set(7, "year", "1")]).is_err());
    }

    #[test]
    fn edits_use_the_names_of_the_file() {
        let text = "@string{j=\"x\"}\n@misc{a, t = j}\n@string{j=\"y\"}\n@misc{b, t = j}";
        let value = |name: &str| FieldValue::from_pieces(vec![Piece::Macro(name.into())]).unwrap();
        let change = |entry, name: &str| Edit::SetField {
            entry,
            name: "u".into(),
            value: value(name),
        };
        let out = edit(text, &[change(1, "j_2")]).unwrap();
        assert_eq!(
            out,
            text.replace("@misc{b, t = j}", "@misc{b, t = j, u = j}")
        );
        // The first `j` cannot be referred to below the second.
        let failure = edit(text, &[change(1, "j")]).unwrap_err();
        assert_eq!(codes(&failure), ["convert.unfaithful"]);
    }

    /// Runs the operations of the fixtures that the core can carry out, and returns the
    /// checks that fail, as `case:line`.
    fn run_fixtures() -> (Vec<String>, Vec<String>) {
        let manifest: Json = serde_json::from_str(&fixture("manifest.json")).unwrap();
        let format = |name: &Json| match name.as_str() {
            Some("bibtex") => Format::Bibtex,
            Some("json") => Format::Json,
            Some("yaml") => Format::Yaml,
            other => panic!("{other:?}"),
        };
        let (mut failed, mut skipped) = (Vec::new(), Vec::new());
        for case in manifest["cases"].as_array().unwrap() {
            let id = case["id"].as_str().unwrap();
            let operations = case["operations"].as_array().unwrap();
            let runnable = operations.iter().all(|o| {
                ["convert", "readLibrary", "readEntries", "readEntry"]
                    .contains(&o["op"].as_str().unwrap())
            });
            let input = case["inputs"]["input"]["path"].as_str();
            let Some(path) = input.filter(|_| runnable) else {
                skipped.push(id.to_owned());
                continue;
            };
            let mut text = fixture(path);
            // The text and the bibliography after each step.
            let mut steps = Vec::new();
            for operation in operations {
                let from = if operation["op"] == "convert" {
                    format(&operation["from"])
                } else {
                    format(&operation["format"])
                };
                let bibliography = read(text.as_bytes(), from);
                if operation["op"] == "convert" {
                    let to = format(&operation["to"]);
                    // Zettel.jl writes TeX accents in BibTeX.
                    text = write(&bibliography, to, &accented());
                    steps.push((text.clone(), read(text.as_bytes(), to)));
                } else {
                    steps.push((text.clone(), bibliography));
                }
            }
            let expected: Json =
                serde_json::from_str(&fixture(&format!("cases/{id}/expected.json"))).unwrap();
            for check in expected["checks"].as_array().unwrap() {
                let step = check["step"].as_u64().map_or(steps.len(), |s| s as usize);
                if check["op"] == "error" {
                    skipped.push(format!("{id}:{}", check["source"]));
                } else if !holds(check, &steps[step - 1]) {
                    failed.push(format!("{id}:{}", check["source"]));
                }
            }
        }
        (failed, skipped)
    }

    fn holds(check: &Json, (text, bibliography): &(String, Bibliography)) -> bool {
        let entries = bibliography.entries();
        let string = |v: &Json| v.as_str().unwrap_or_default().to_owned();
        let value = &check["value"];
        let values: Vec<String> = check["values"]
            .as_array()
            .map_or_else(|| vec![string(value)], |v| v.iter().map(string).collect());
        let found = bibliography.get(&string(&check["key"])).ok();
        let field = found.and_then(|e| e.get(&string(&check["field"])));
        let people: Vec<String> = match field {
            Some(FieldValue::Names(list)) => list
                .names()
                .iter()
                .map(|p| match p {
                    Person::Literal(name) => name.as_str().to_owned(),
                    Person::Personal(_) => spell_name(p),
                })
                .collect(),
            _ => Vec::new(),
        };
        let plain = field.and_then(FieldValue::as_text);
        match check["op"].as_str().unwrap() {
            "keyPresent" => found.is_some(),
            "recordKeys" => entries.iter().map(|e| e.key().as_str()).eq(value
                .as_array()
                .unwrap()
                .iter()
                .map(|v| v.as_str().unwrap())),
            "recordCount" => entries.len() as u64 == value.as_u64().unwrap(),
            "countAtLeast" => entries.len() as u64 >= value.as_u64().unwrap(),
            "entryKey" => entries[0].key().as_str() == string(value),
            "entryType" => found.is_some_and(|e| e.entry_type().as_str() == string(value)),
            "fieldEquals" => match value.as_array() {
                Some(list) => people == list.iter().map(string).collect::<Vec<_>>(),
                None => plain == value.as_str(),
            },
            "fieldJoinedEquals" => people.join(&string(&check["separator"])) == string(value),
            "fieldContains" => plain.is_some_and(|t| t.contains(&string(value))),
            "fieldCount" => people.len() as u64 == value.as_u64().unwrap(),
            "fieldNonEmpty" => plain.is_some_and(|t| !t.is_empty()),
            "listItemContains" | "listItemContainsAny" => {
                values.iter().any(|v| people.iter().any(|p| p.contains(v)))
            }
            "textContains" | "textContainsAny" => values.iter().any(|v| text.contains(v)),
            "textNotContains" => !values.iter().any(|v| text.contains(v)),
            "textNoBareAmpersand" => text.matches('&').count() == text.matches("\\&").count(),
            "exists" => !text.is_empty(),
            other => panic!("unknown check {other}"),
        }
    }

    /// The checks that fail are those where `model.md` differs from Zettel.jl: braces
    /// are kept (section 3.8), journal commands are not expanded (3.6), the month stays
    /// (3.6), verbatim fields are not decoded (3.8), and `\\&` is a line break and `&`.
    #[test]
    fn fixtures() {
        let (failed, skipped) = run_fixtures();
        let differences = [
            "json-record-format:49",
            "json-tex-escapes:95",
            "json-tex-escapes:96",
            "json-tex-escapes:97",
            "json-surname-brace-groups:228",
            "json-ampersand-bib-json-bib:283",
            "yaml-tex-escapes:76",
            "yaml-tex-escapes:77",
            "yaml-accents-roundtrip:148",
            "roundtrip-bibtex-normalisation:67",
            "escaping-doubly-escaped-ampersand:65",
            "escaping-doubly-escaped-ampersand:66",
        ];
        assert_eq!(failed, differences);
        // `.bbl` and `.aux` handling and the single-entry reader are not in the core.
        let not_run = [
            "readout-multi-entry-json-error:32",
            "escaping-bbl-plain",
            "escaping-bbl-full",
            "aux-parse-bbl-keys",
        ];
        assert_eq!(skipped, not_run);
    }
}
