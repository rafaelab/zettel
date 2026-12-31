//! Splitting and parsing of names, following BibTeX (docs/design/model.md section 3.3).
//!
//! Parts keep their TeX spelling and braces: decoding is the business of the readers.

use crate::{ModelError, NameList, Person, PersonalName, Severity};

/// Why a string is not one name.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum NameError {
    #[error("a name has at most two commas")]
    TooManyCommas,
    #[error(transparent)]
    Model(#[from] ModelError),
}

/// How [`parse_name_list`] treats what it reads.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct NameOptions {
    /// Keep a name that cannot be parsed as a literal name, instead of failing.
    pub permissive: bool,
    /// Report `name.ambiguous` for a name that [`is_ambiguous`]. This suits JSON and
    /// YAML strings; in BibTeX, `First von Last` is an ordinary form.
    pub warn_ambiguous: bool,
}

/// Reads the value of the name field `field`, with names separated by `and`. Every
/// problem is passed to `report` as severity, diagnostic code, and message. `None` means
/// that an error was reported.
pub fn parse_name_list(
    field: &str,
    line: &str,
    options: NameOptions,
    mut report: impl FnMut(Severity, &'static str, String),
) -> Option<NameList> {
    let mut names = NameListBuilder::default();
    if !line.trim().is_empty() {
        for part in split_names(line) {
            names.read(field, part, options, &mut report)?;
        }
    }
    Some(names.finish())
}

/// `name` without the commas that end it, which BibTeX drops.
pub(crate) fn trim_trailing_commas(name: &str) -> &str {
    name.trim_end_matches(|c: char| c == ',' || c.is_whitespace())
}

/// [`parse_name_list`] for BibTeX input: as BibTeX does, it drops the commas that end a
/// name, with a warning.
pub(crate) fn parse_bibtex_name_list(
    field: &str,
    line: &str,
    options: NameOptions,
    mut report: impl FnMut(Severity, &'static str, String),
) -> Option<NameList> {
    let mut names = NameListBuilder::default();
    if !line.trim().is_empty() {
        for part in split_names(line) {
            let name = trim_trailing_commas(part);
            if name != part {
                let message = format!("{part:?} ends in a comma, which is dropped");
                report(Severity::Warning, "name.trailingComma", message);
            }
            names.read(field, name, options, &mut report)?;
        }
    }
    Some(names.finish())
}

/// A name list under construction.
#[derive(Default)]
pub(crate) struct NameListBuilder {
    people: Vec<Person>,
    truncated: bool,
}

impl NameListBuilder {
    pub(crate) fn push(
        &mut self,
        person: Person,
        report: &mut impl FnMut(Severity, &'static str, String),
    ) {
        self.check_open(report);
        self.people.push(person);
    }

    pub(crate) fn others(&mut self, report: &mut impl FnMut(Severity, &'static str, String)) {
        self.check_open(report);
        self.truncated = true;
    }

    fn check_open(&self, report: &mut impl FnMut(Severity, &'static str, String)) {
        if self.truncated {
            let message = "`others` must be the last name".to_owned();
            report(Severity::Error, "name.othersNotLast", message);
        }
    }

    /// Reads one item of a name array. It is one name even if it holds `and`, which
    /// then makes it a literal name.
    pub(crate) fn read_item(
        &mut self,
        field: &str,
        text: &str,
        options: NameOptions,
        report: &mut impl FnMut(Severity, &'static str, String),
    ) -> Option<()> {
        let text = text.trim();
        if !has_bare_and(text) {
            return self.read(field, text, options, report);
        }
        report(
            Severity::Warning,
            "name.separatorInItem",
            format!("{text:?} holds `and` outside braces: it is kept as one literal name"),
        );
        self.push_literal(text, report)
    }

    /// Reads one name string of the field `field`.
    pub(crate) fn read(
        &mut self,
        field: &str,
        text: &str,
        options: NameOptions,
        report: &mut impl FnMut(Severity, &'static str, String),
    ) -> Option<()> {
        let text = text.trim();
        if text.is_empty() {
            let message = "an empty name is skipped".to_owned();
            report(Severity::Warning, "name.empty", message);
        } else if text == "others" {
            self.others(report);
        } else {
            if options.warn_ambiguous && is_ambiguous(field, text) {
                report(
                    Severity::Warning,
                    "name.ambiguous",
                    format!("{text:?} has no comma: it is read as `First von Last`"),
                );
            }
            match parse_name(text, is_collaboration_field(field)) {
                Ok(person) => self.push(person, report),
                Err(error) => {
                    let (code, message) = match error {
                        NameError::TooManyCommas => (
                            "name.tooManyCommas",
                            format!("{text:?} has more than two commas"),
                        ),
                        NameError::Model(error) => (error.code(), format!("{text:?}: {error}")),
                    };
                    if !options.permissive {
                        report(Severity::Error, code, message);
                        return None;
                    }
                    report(
                        Severity::Warning,
                        code,
                        message + ": kept as a literal name",
                    );
                    self.push_literal(text, report)?;
                }
            }
        }
        Some(())
    }

    fn push_literal(
        &mut self,
        text: &str,
        report: &mut impl FnMut(Severity, &'static str, String),
    ) -> Option<()> {
        match Person::literal(text) {
            Ok(person) => {
                self.push(person, report);
                Some(())
            }
            Err(error) => {
                report(Severity::Error, error.code(), error.to_string());
                None
            }
        }
    }

    pub(crate) fn finish(self) -> NameList {
        NameList::new(self.people, self.truncated)
    }
}

/// Whether names without a comma in `field` are collaborations, to be kept whole.
pub fn is_collaboration_field(field: &str) -> bool {
    ["collaboration", "collaborationauthor"]
        .iter()
        .any(|name| field.eq_ignore_ascii_case(name))
}

/// Byte positions of the characters of `text` outside braces.
fn top_level(text: &str) -> impl Iterator<Item = (usize, char)> {
    let mut depth = 0_usize;
    text.char_indices().filter(move |&(_, c)| {
        match c {
            '{' => depth += 1,
            '}' => {
                depth = depth.saturating_sub(1);
                return false;
            }
            _ => {}
        }
        depth == 0
    })
}

/// Splits a name list at the word `and`, in any case, between white space outside
/// braces. The parts are trimmed; a part may be empty.
pub fn split_names(line: &str) -> Vec<&str> {
    let bytes = line.as_bytes();
    let mut parts = Vec::new();
    let mut start = 0;
    for (i, c) in top_level(line) {
        let separator = i >= start
            && c.is_ascii_whitespace()
            && bytes
                .get(i + 1..i + 4)
                .is_some_and(|w| w.eq_ignore_ascii_case(b"and"))
            && bytes.get(i + 4).is_some_and(u8::is_ascii_whitespace);
        if separator {
            parts.push(line[start..i].trim());
            // The white space after `and` may also open the next separator.
            start = i + 4;
        }
    }
    parts.push(line[start..].trim());
    parts
}

/// Whether `text` holds the word `and` outside braces, at either end or between words.
fn has_bare_and(text: &str) -> bool {
    split_names(&format!(" {text} ")).len() > 1
}

/// Whether `inner` is a single command with at most one argument, as in `\O`, `\'E`, or
/// `\v{S}`.
fn is_lone_command(inner: &str) -> bool {
    let Some(rest) = inner.strip_prefix('\\') else {
        return false;
    };
    let length = match rest.find(|c: char| !c.is_ascii_alphabetic()) {
        // A command of one character that is not a letter, such as `\'`.
        Some(0) => rest.chars().next().map_or(0, char::len_utf8),
        Some(length) => length,
        None => rest.len(),
    };
    let argument = rest[length..].trim();
    let group = argument.starts_with('{')
        && top_level(argument).next().is_none()
        && argument.ends_with('}');
    group || argument.chars().count() <= 1
}

/// The content of a name wholly enclosed in one pair of braces. A lone command group,
/// such as `{\O}`, is a letter and not protection.
fn braced(text: &str) -> Option<&str> {
    let inner = text.strip_prefix('{')?.strip_suffix('}')?;
    let mut depth = 0_usize;
    for c in inner.chars() {
        match c {
            '{' => depth += 1,
            '}' => depth = depth.checked_sub(1)?,
            _ => {}
        }
    }
    (depth == 0 && !is_lone_command(inner)).then_some(inner)
}

fn has_comma(text: &str) -> bool {
    top_level(text).any(|(_, c)| c == ',')
}

/// Words separated by white space or ties outside braces, as byte ranges.
fn words(text: &str) -> Vec<(usize, usize)> {
    let mut words = Vec::new();
    let mut start = 0;
    let separators = top_level(text).filter(|&(_, c)| c.is_whitespace() || c == '~');
    for (i, c) in separators.chain([(text.len(), ' ')]) {
        if i > start {
            words.push((start, i));
        }
        start = i + c.len_utf8();
    }
    words
}

/// Whether the string of one name in `field` can be split in more than one reasonable
/// way: it has several words, no comma, and no braces around it.
pub fn is_ambiguous(field: &str, text: &str) -> bool {
    let text = text.trim();
    !is_collaboration_field(field)
        && braced(text).is_none()
        && !has_comma(text)
        && words(text).len() > 1
}

/// Whether BibTeX counts the word as lower case, which marks the "von" part: the first
/// letter outside braces decides, or that of a `{\command ...}` group.
fn is_lower(word: &str) -> bool {
    let mut depth = 0_usize;
    let chars = word.char_indices();
    for (i, c) in chars {
        match c {
            '{' if depth == 0 && word[i + 1..].starts_with('\\') => {
                return command_is_lower(&word[i + 2..]);
            }
            '{' => depth += 1,
            '}' => depth = depth.saturating_sub(1),
            _ if depth == 0 && c.is_alphabetic() => return c.is_lowercase(),
            _ => {}
        }
    }
    false
}

/// The case of the group that follows `{\`: that of the command if it stands for a
/// letter, else of the first letter before the group closes.
fn command_is_lower(group: &str) -> bool {
    let length = group
        .find(|c: char| !c.is_ascii_alphabetic())
        .unwrap_or(group.len());
    let (command, argument) = group.split_at(length);
    match command {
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
    }
}

/// `{ }` outside braces joins the words of one part, for BibTeX as for us: it becomes a
/// space.
fn unjoin(part: &str) -> String {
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
        rest = &rest[c.len_utf8()..];
    }
    out
}

/// Reads one name in one of BibTeX's forms, `First von Last`, `von Last, First`, or
/// `von Last, Jr, First`. A name wholly in braces is literal, and so is a name without a
/// comma when `collaboration` is set (see [`is_collaboration_field`]).
///
/// Unlike BibTeX, words are not split at hyphens, so that `al-Khwarizmi` stays whole, and
/// a trailing comma is not dropped here: `Van Beethoven,` is a family name of two words, as
/// in the name strings of JSON and YAML. The BibTeX reader drops it first. A part
/// that is an empty group, as in `Ford, III, {}`, is absent, and `{ }` is a space that does
/// not split, as in `Van{ }Beethoven`.
pub fn parse_name(text: &str, collaboration: bool) -> Result<Person, NameError> {
    let text = text.trim();
    if let Some(inner) = braced(text) {
        return Person::literal(inner).map_err(NameError::Model);
    }
    if collaboration && !has_comma(text) {
        return Person::literal(text).map_err(NameError::Model);
    }
    let mut parts = Vec::new();
    let mut start = 0;
    for (i, _) in top_level(text).filter(|&(_, c)| c == ',') {
        parts.push(text[start..i].trim());
        start = i + 1;
    }
    parts.push(text[start..].trim());

    let (given, prefix, family, suffix) = match parts[..] {
        [name] => {
            let words = words(name);
            let span =
                |from: usize, to: usize| (from < to).then(|| &name[words[from].0..words[to - 1].1]);
            let n = words.len();
            let lower = |&(a, b): &(usize, usize)| is_lower(&name[a..b]);
            let before_last = &words[..n.saturating_sub(1)];
            let (von, last) = match before_last.iter().position(lower) {
                Some(first) => {
                    let end = before_last.iter().rposition(lower).unwrap_or(first);
                    (first, end + 1)
                }
                None => (n.saturating_sub(1), n.saturating_sub(1)),
            };
            (span(0, von), span(von, last), span(last, n), None)
        }
        [von_last, .., given] if parts.len() <= 3 => {
            let words = words(von_last);
            let span = |from: usize, to: usize| {
                (from < to).then(|| &von_last[words[from].0..words[to - 1].1])
            };
            let n = words.len();
            let last = words[..n.saturating_sub(1)]
                .iter()
                .rposition(|&(a, b)| is_lower(&von_last[a..b]))
                .map_or(0, |i| i + 1);
            let suffix = (parts.len() == 3).then(|| parts[1]);
            (Some(given), span(0, last), span(last, n), suffix)
        }
        _ => return Err(NameError::TooManyCommas),
    };
    let owned = |part: Option<&str>| part.filter(|p| !p.is_empty() && *p != "{}").map(unjoin);
    Person::personal(
        owned(family).unwrap_or_default(),
        owned(given),
        owned(prefix),
        owned(suffix),
    )
    .map_err(NameError::Model)
}

/// The `von Last, Jr, First` spelling of a personal name.
fn join_parts(name: &PersonalName) -> String {
    let mut text = match name.prefix() {
        Some(prefix) if !prefix.is_empty() => format!("{prefix} {}", name.family()),
        _ => name.family().to_owned(),
    };
    let suffix = name.suffix().filter(|s| !s.is_empty());
    let given = name.given().filter(|s| !s.is_empty());
    match (suffix, given) {
        (Some(suffix), Some(given)) => text = format!("{text}, {suffix}, {given}"),
        (Some(suffix), None) => text = format!("{text}, {suffix},"),
        (None, Some(given)) => text = format!("{text}, {given}"),
        (None, None) => {}
    }
    text
}

/// A spelling that [`parse_name`] reads back as `person`, if there is one. A literal name is braced
/// only if it would otherwise be read differently.
pub fn format_name(person: &Person, collaboration: bool) -> Option<String> {
    let (candidates, expected) = match person {
        Person::Literal(name) => {
            let name = name.as_str();
            ([name.to_owned(), format!("{{{name}}}")], person.clone())
        }
        Person::Personal(name) => {
            let text = join_parts(name);
            let owned = |part: Option<&str>| part.filter(|p| !p.is_empty()).map(str::to_owned);
            let expected = Person::personal(
                name.family(),
                owned(name.given()),
                owned(name.prefix()),
                owned(name.suffix()),
            )
            .ok()?;
            // A trailing comma keeps several words together as the family name.
            ([text.clone(), format!("{text},")], expected)
        }
    };
    candidates.into_iter().find(|text| {
        text.trim() == text
            && text != "others"
            && split_names(text).len() == 1
            && !has_bare_and(text)
            && parse_name(text, collaboration).is_ok_and(|read| read == expected)
    })
}

/// The plain spelling of a name, with braces around a literal one. It is what to write,
/// if loss is allowed, when [`format_name`] finds no faithful spelling.
pub fn spell_name(person: &Person) -> String {
    match person {
        Person::Literal(name) => format!("{{{}}}", name.as_str()),
        Person::Personal(name) => join_parts(name),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn person(
        family: &str,
        given: Option<&str>,
        prefix: Option<&str>,
        suffix: Option<&str>,
    ) -> Person {
        Person::personal(
            family,
            given.map(str::to_owned),
            prefix.map(str::to_owned),
            suffix.map(str::to_owned),
        )
        .unwrap()
    }

    fn name(text: &str) -> Person {
        parse_name(text, false).unwrap()
    }

    /// `von|Last|Jr|First`, as BibTeX's `format.name$` splits a name.
    fn parts(text: &str) -> String {
        match name(text) {
            Person::Personal(name) => [
                name.prefix(),
                Some(name.family()),
                name.suffix(),
                name.given(),
            ]
            .map(Option::unwrap_or_default)
            .join("|"),
            Person::Literal(name) => panic!("literal {:?}", name.as_str()),
        }
    }

    /// The expected parts are those of BibTeX 0.99e (TeX Live 2026).
    #[test]
    fn parts_agree_with_bibtex() {
        for (text, expected) in [
            ("Johannes D. van der Waals", "van der|Waals||Johannes D."),
            ("van der Waals, Johannes D.", "van der|Waals||Johannes D."),
            ("Ford, Jr., Henry", "|Ford|Jr.|Henry"),
            (
                r"Charles Louis de la Vall{\'e}e Poussin",
                r"de la|Vall{\'e}e Poussin||Charles Louis",
            ),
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
            assert_eq!(parts(text), expected, "{text}");
        }
        assert_eq!(
            parse_name("a, b, c, d", false),
            Err(NameError::TooManyCommas)
        );
    }

    /// BibTeX splits at hyphens and drops a trailing comma; `parse_name` does neither.
    #[test]
    fn deliberate_differences_from_bibtex() {
        assert_eq!(parts("Jean-Paul Sartre"), "|Sartre||Jean-Paul");
        assert_eq!(parts("Muhammad al-Khwarizmi"), "|al-Khwarizmi||Muhammad");
        assert_eq!(parts("Van Beethoven,"), "|Van Beethoven||");
        assert_eq!(parts("Ford, III,"), "|Ford|III|");
    }

    #[test]
    fn braced_names_are_literal() {
        let literal = |text: &str| Person::literal(text).unwrap();
        assert_eq!(name("{Barnes and Noble}"), literal("Barnes and Noble"));
        assert_eq!(
            name(r"{\'Ecole Polytechnique}"),
            literal(r"\'Ecole Polytechnique")
        );
        // A lone command group is a letter, not protection.
        for lone in [r"{\O}", r"{\'E}", r"{\'{E}}", r"{\v S}", r"{\v{S}}"] {
            assert_eq!(name(lone), person(lone, None, None, None), "{lone}");
        }
        assert_eq!(
            parse_name("Pierre Auger", true),
            Ok(literal("Pierre Auger"))
        );
    }

    #[test]
    fn names_split_at_and_outside_braces() {
        assert_eq!(
            split_names("{Barnes and Noble} and Doe, J. AND Roe\nand others"),
            ["{Barnes and Noble}", "Doe, J.", "Roe", "others"]
        );
        // As in BibTeX, the white space may be shared by two separators.
        assert_eq!(split_names("A and and B"), ["A", "", "B"]);
        for whole in ["and Sons", "Smith and", "Anderson", "Brand"] {
            assert_eq!(split_names(whole), [whole]);
        }
    }

    #[test]
    fn written_names_read_back() {
        let people = [
            person("Waals", Some("J."), Some("van der"), None),
            person("Ford", Some("H."), None, Some("Jr.")),
            person("Ford", None, None, Some("III")),
            person("Van Beethoven", None, None, None),
            Person::literal("Pierre Auger Collaboration").unwrap(),
            Person::literal("Barnes and Noble").unwrap(),
            Person::literal("NASA").unwrap(),
            Person::literal("{CMS}").unwrap(),
            Person::literal(r"\'Ecole Polytechnique").unwrap(),
        ];
        for collaboration in [false, true] {
            for p in &people {
                let text = format_name(p, collaboration).unwrap();
                assert_eq!(&parse_name(&text, collaboration).unwrap(), p, "{text}");
            }
        }
        assert_eq!(
            format_name(&people[6], true).as_deref(),
            Some("NASA"),
            "braces only where needed"
        );
        let odd = person("Beethoven", Some("L."), Some("Van"), None);
        assert_eq!(format_name(&odd, false), None);
        assert_eq!(spell_name(&odd), "Van Beethoven, L.");
    }

    #[test]
    fn name_lists_report_problems() {
        let read = |line: &str, options| {
            let mut codes = Vec::new();
            let list = parse_name_list("author", line, options, |_, code, _| codes.push(code));
            (list, codes)
        };
        let line = "Jane Roe and others and a, b, c, d";
        let (list, codes) = read(line, NameOptions::default());
        assert_eq!(list, None);
        assert_eq!(codes, ["name.tooManyCommas"]);
        let options = NameOptions {
            permissive: true,
            warn_ambiguous: true,
        };
        let (list, codes) = read(line, options);
        assert!(list.unwrap().is_truncated());
        assert_eq!(
            codes,
            ["name.ambiguous", "name.tooManyCommas", "name.othersNotLast"]
        );
    }

    /// The name lists of `fixtures/tables/names.json`. Decoding TeX is not done here, so
    /// each case states the names as they are before decoding.
    #[test]
    fn fixture_name_lists() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/tables/names.json");
        let table: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        let cases = table["cases"].as_array().unwrap();
        let expected: [(&str, &[&str]); 6] = [
            ("names-bertone-L31", &["{Bertone}, Gianfranco", "Roe, Jane"]),
            ("names-mueller-L81", &[r#"{M{\"u}ller}, Andr\'e"#]),
            (
                "names-surname-brace-groups-L217",
                &[
                    r"{Sahl{\'e}n}, M.",
                    r"{{\v{S}}ar{\v{c}}evi{\'c}}, N.",
                    "{Schmitz}, K.",
                ],
            ),
            (
                "names-multilang-L185",
                &[
                    r"{\v{S}ar\v{c}evi\'c}, N.",
                    r"{Mu\~noz}, P.",
                    r"{J\o{}rgensen}, K.",
                    r"{\H{o}v\H{a}ri}, T.",
                ],
            ),
            (
                "names-institutional-data",
                &["LIGO Scientific Collaboration", "Virgo Collaboration"],
            ),
            ("names-others-data", &["Abbott, B. P.", "others"]),
        ];
        assert_eq!(cases.len(), expected.len());
        for (case, (id, names)) in cases.iter().zip(expected) {
            assert_eq!(case["id"], id);
            let input = case["input"].as_str().unwrap();
            let list = parse_name_list("author", input, NameOptions::default(), |_, code, m| {
                panic!("{id}: {code}: {m}")
            })
            .unwrap();
            let mut read: Vec<String> = list
                .names()
                .iter()
                .map(|p| match p {
                    Person::Literal(name) => name.as_str().to_owned(),
                    Person::Personal(_) => spell_name(p),
                })
                .collect();
            if list.is_truncated() {
                read.push("others".to_owned());
            }
            assert_eq!(read, names, "{id}");
        }
    }
}
