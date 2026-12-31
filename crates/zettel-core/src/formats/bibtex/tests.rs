use std::collections::BTreeMap;

use super::*;
use crate::{FieldValue, Piece, names};

fn permissive() -> ParseOptions {
    ParseOptions {
        permissive: true,
        ..ParseOptions::default()
    }
}

fn read(text: &str) -> Parsed<Bibliography> {
    parse(text.as_bytes(), &ParseOptions::default())
        .unwrap_or_else(|failure| panic!("{failure}\n{text}"))
}

fn read_permissive(text: &str) -> Parsed<Bibliography> {
    parse(text.as_bytes(), &permissive()).unwrap()
}

fn codes(diagnostics: &[Diagnostic]) -> Vec<&'static str> {
    diagnostics.iter().map(Diagnostic::code).collect()
}

fn failure(text: &str) -> Vec<&'static str> {
    codes(
        &parse(text.as_bytes(), &ParseOptions::default())
            .unwrap_err()
            .diagnostics,
    )
}

fn get<'a>(bibliography: &'a Bibliography, key: &str, field: &str) -> &'a FieldValue {
    bibliography.get(key).unwrap().get(field).unwrap()
}

fn text<'a>(bibliography: &'a Bibliography, key: &str, field: &str) -> &'a str {
    get(bibliography, key, field).as_text().unwrap()
}

fn people(bibliography: &Bibliography, key: &str, field: &str) -> Vec<String> {
    match get(bibliography, key, field) {
        FieldValue::Names(list) => list.names().iter().map(names::spell_name).collect(),
        other => panic!("{other:?}"),
    }
}

const SAMPLE: &str = "% checked by me\n\
@string{jn = \"Example Journal\"}\n\n\
@ARTICLE{example2026,\n    \
Title   = \"The {CMB} of K{\\\"o}ln\",\n    \
author  = {van der Waals, Johannes D. and {Pierre Auger Collaboration}},\n    \
journal = jn # \" B\",\n    month   = jan,\n    note    = {}\n}\n";

#[test]
fn model_example() {
    let parsed = read(SAMPLE);
    assert_eq!(codes(&parsed.diagnostics), ["bibtex.lossFreeText"]);
    let bibliography = &parsed.value;
    let entry = &bibliography.entries()[0];
    assert_eq!(entry.entry_type().as_str(), "article");
    let fields: Vec<_> = entry.fields().iter().map(|(n, _)| n).collect();
    assert_eq!(fields, ["title", "author", "journal", "month", "note"]);
    let key = "example2026";
    assert_eq!(text(bibliography, key, "title"), "The {CMB} of Köln");
    assert_eq!(
        people(bibliography, key, "author"),
        ["van der Waals, Johannes D.", "{Pierre Auger Collaboration}"]
    );
    let journal =
        FieldValue::from_pieces(vec![Piece::Macro("jn".into()), Piece::Text(" B".into())]).unwrap();
    assert_eq!(get(bibliography, key, "journal"), &journal);
    assert_eq!(text(bibliography, key, "month"), "jan");
    assert_eq!(text(bibliography, key, "note"), "");
}

#[test]
fn delimiters_white_space_and_case() {
    let bibliography = read(
        "@misc(a(1), note = \"  two\n   {\"quoted\"}\t lines \", year = 2026,)\n\
         @ Misc { b , title = {x} # {  } # \"y\" }\n@misc(c)\n@misc{d,}\r\n@misc(e)",
    )
    .value;
    assert_eq!(
        text(&bibliography, "a(1)", "note"),
        "two {\"quoted\"} lines"
    );
    assert_eq!(text(&bibliography, "a(1)", "year"), "2026");
    assert_eq!(text(&bibliography, "b", "title"), "x y");
    assert_eq!(bibliography.entries().len(), 5);
}

#[test]
fn verbatim_and_text_fields() {
    let bibliography = read(
        "@misc{a, url = {http://x.org/a--b\\_c\\&d}, title = {A\\&B 5\\% 1--2}, \
         myfield = {K\\\"o}, pages = {1--2}, collaboration = {ATLAS Collaboration}}",
    )
    .value;
    assert_eq!(text(&bibliography, "a", "url"), "http://x.org/a--b\\_c\\&d");
    assert_eq!(text(&bibliography, "a", "title"), "A&B 5% 1–2");
    assert_eq!(text(&bibliography, "a", "myfield"), "K\\\"o");
    assert_eq!(text(&bibliography, "a", "pages"), "1–2");
    assert_eq!(
        people(&bibliography, "a", "collaboration"),
        ["{ATLAS Collaboration}"]
    );
}

#[test]
fn names_are_split_before_decoding() {
    let bibliography = read(
        "@misc{a, author = {{\\\"O}zg{\\\"u}r, Ali and {\\'E}mile Zola and {Sahl{\\'e}n}, M. and others}}",
    )
    .value;
    assert_eq!(
        people(&bibliography, "a", "author"),
        ["{Ö}zgür, Ali", "Zola, {É}mile", "{Sahlén}, M."]
    );
    let FieldValue::Names(list) = get(&bibliography, "a", "author") else {
        panic!()
    };
    assert!(list.is_truncated());
}

#[test]
fn definitions_are_decoded_unless_names_urls_or_preambles_use_them() {
    let bibliography = read(
        "@string{t = \"K{\\\"o}ln\"}\n@string{base = {http://x.org/a--b}}\n\
         @string{u = base # {--c}}\n@string{who = {{\\'E}mile}}\n@string{p = {\\'e}}\n\
         @preamble{ p # \"  \\newcommand{\\x}{--}  \" }\n\
         @misc{a, title = t, url = u, author = who}",
    )
    .value;
    let value = |name: &str| {
        let value = bibliography
            .strings()
            .iter()
            .find(|d| d.name() == name)
            .unwrap()
            .value();
        bibliography.resolve(value).unwrap()
    };
    assert_eq!(value("t"), "Köln");
    assert_eq!(value("u"), "http://x.org/a--b--c");
    assert_eq!(value("who"), "{\\'E}mile");
    assert_eq!(value("p"), "\\'e");
    assert_eq!(
        bibliography.resolve(&bibliography.preambles()[0]).unwrap(),
        "\\'e  \\newcommand{\\x}{--}  "
    );
    assert!(matches!(
        get(&bibliography, "a", "author"),
        FieldValue::Expression(_)
    ));
}

#[test]
fn a_redefined_macro_keeps_every_meaning() {
    let parsed = read(
        "@string{j = \"First\"}\n@misc{a, journal = j}\n\
         @string{J = j # \" and second\"}\n@string{j_2 = \"Taken\"}\n\
         @misc{b, journal = j, note = j_2}\n@string{j = \"Third\"}\n@misc{c, journal = J}",
    );
    assert_eq!(
        codes(&parsed.diagnostics),
        ["bibtex.redefinedMacro", "bibtex.redefinedMacro"]
    );
    let bibliography = &parsed.value;
    let names: Vec<_> = bibliography.strings().iter().map(|d| d.name()).collect();
    assert_eq!(names, ["j", "J_3", "j_2", "j_4"]);
    let journal = |key| bibliography.resolve(get(bibliography, key, "journal"));
    assert_eq!(journal("a").unwrap(), "First");
    assert_eq!(journal("b").unwrap(), "First and second");
    assert_eq!(journal("c").unwrap(), "Third");
    let note = bibliography.resolve(get(bibliography, "b", "note"));
    assert_eq!(note.unwrap(), "Taken");
}

#[test]
fn a_definition_after_a_reference_is_renamed() {
    let parsed = read(
        "@misc{a, month = jan, journal = x}\n@string{jan = \"Janvier\"}\n\
         @string{x = \"Later\"}\n@misc{b, month = jan, journal = x}",
    );
    assert_eq!(
        codes(&parsed.diagnostics),
        [
            "bibtex.undefinedMacro",
            "bibtex.redefinedMacro",
            "bibtex.redefinedMacro"
        ]
    );
    let bibliography = &parsed.value;
    assert_eq!(text(bibliography, "a", "month"), "jan");
    assert!(
        bibliography
            .resolve(get(bibliography, "a", "journal"))
            .is_err()
    );
    let resolve = |field| bibliography.resolve(get(bibliography, "b", field)).unwrap();
    assert_eq!(
        (resolve("month"), resolve("journal")),
        ("Janvier".into(), "Later".into())
    );
}

#[test]
fn a_month_defined_first_is_an_ordinary_macro() {
    let parsed = read("@string{jan = \"Janvier\"}\n@misc{a, month = JAN}");
    assert!(parsed.diagnostics.is_empty());
    let bibliography = &parsed.value;
    let month = bibliography.resolve(get(bibliography, "a", "month"));
    assert_eq!(month.unwrap(), "Janvier");
}

#[test]
fn comments_preambles_and_free_text() {
    let parsed = read(
        "@comment{jabref-meta: {a} @misc{no,}}\n@Comment(x (y))\n@comment plain\n\
         @misc{a,}\n@comment{ open\n@misc{b,}",
    );
    let bibliography = &parsed.value;
    assert_eq!(
        bibliography.comments(),
        ["jabref-meta: {a} @misc{no,}", "x (y)"]
    );
    let keys: Vec<_> = bibliography
        .entries()
        .iter()
        .map(|e| e.key().as_str())
        .collect();
    assert_eq!(keys, ["a", "b"]);
    assert!(codes(&parsed.diagnostics).contains(&"bibtex.unclosedComment"));
    assert!(codes(&parsed.diagnostics).contains(&"bibtex.commentedEntry"));
}

#[test]
fn duplicate_keys_are_kept() {
    let parsed = read("@misc{a,}@misc{a,}");
    assert_eq!(parsed.value.entries().len(), 2);
    assert_eq!(codes(&parsed.diagnostics), ["model.duplicateKey"]);
}

#[test]
fn custom_name_fields() {
    let options = ParseOptions {
        name_fields: ["author", "Advisor"].into_iter().collect(),
        ..ParseOptions::default()
    };
    let parsed = parse(b"@misc{a, advisor = {Jane Doe}}", &options).unwrap();
    assert_eq!(people(&parsed.value, "a", "advisor"), ["Doe, Jane"]);
}

#[test]
fn syntax_errors() {
    for bad in [
        "@",
        "@misc",
        "@misc a",
        "@misc{a",
        "@misc{a b}",
        "@misc{a,",
        "@misc{a, t}",
        "@misc{a, t =}",
        "@misc{a, t = {x}",
        "@misc{a, t = {x} y = 1}",
        "@misc{a, t = \"x}",
        "@misc{a, t = \"x}\"}",
        "@misc{a, t = {x} # }",
        "@misc{a, year = 2020a}",
        "@misc{a, % remark\n t = 1}",
        "@misc{a)",
        "@string{x}",
        "@string{ = 1}",
        "@preamble{}",
        "mail me@example.org",
    ] {
        let codes = failure(bad);
        assert!(codes.contains(&"bibtex.syntax"), "{bad:?}: {codes:?}");
        assert!(parse_source(bad.as_bytes()).is_err(), "{bad:?}");
    }
}

#[test]
fn errors_have_lines_and_columns() {
    let text = "@misc{a,}\n% Kö\n  @misc{b, title = {x} year = 1}\n";
    let failure = parse(text.as_bytes(), &ParseOptions::default()).unwrap_err();
    let location = failure.diagnostics[0].location().unwrap();
    assert_eq!((location.line(), location.column()), (3, 24));
    assert_eq!(
        location,
        Location::from_offset(text.as_bytes(), location.offset())
    );
}

#[test]
fn locations_agree_with_the_linear_search() {
    let text = format!("{}\nü\n{}", "é".repeat(700), "x".repeat(600));
    let (document, _) = read_input(&text);
    for offset in 0..=text.len() {
        if text.is_char_boundary(offset) {
            let expected = Location::from_offset(text.as_bytes(), offset);
            assert_eq!(document.location(offset), expected, "{offset}");
        }
    }
}

fn read_input(text: &str) -> (SourceDocument, Vec<Diagnostic>) {
    super::read(text.as_bytes(), Severity::Error).unwrap()
}

#[test]
fn permissive_reading_skips_and_repairs() {
    let parsed = read_permissive(
        "@misc{a, title = {open,\n}\n@misc{b, t = 1}\n@misc{c x}\n@misc{d,}\n\
         @1x{e{f, 2y = 1, _2y = 2, T = 3, t = 4}\n@misc{, x = 1m}\n@misc{, x = 1}",
    );
    let bibliography = &parsed.value;
    let keys: Vec<_> = bibliography
        .entries()
        .iter()
        .map(|e| e.key().as_str())
        .collect();
    assert_eq!(keys, ["b", "d", "e_f", "entry3"]);
    let entry = &bibliography.entries()[2];
    assert_eq!(entry.entry_type().as_str(), "_1x");
    let fields: Vec<_> = entry.fields().iter().map(|(n, _)| n).collect();
    assert_eq!(fields, ["_2y_2", "_2y", "t"]);
    assert_eq!(text(bibliography, "e_f", "t"), "3");
    assert!(
        parsed
            .diagnostics
            .iter()
            .all(|d| d.severity() < Severity::Error)
    );
}

#[test]
fn strict_reading_rejects_what_the_model_cannot_hold() {
    for (bad, code) in [
        ("@1x{a,}", "model.invalidEntryType"),
        ("@misc{,}", "model.invalidKey"),
        ("@misc{a{b},}", "model.invalidKey"),
        ("@misc{a, 2y = 1}", "model.invalidFieldName"),
        ("@misc{a, t = 1, T = 2}", "model.duplicateField"),
        ("@misc{a, author = {a, b, c, d}}", "name.tooManyCommas"),
        ("@misc{a, t = a\u{a0}b}", "model.invalidMacroName"),
    ] {
        assert!(failure(bad).contains(&code), "{bad}: {:?}", failure(bad));
        read_permissive(bad);
    }
    assert_eq!(
        codes(
            &parse(b"ab\xff", &ParseOptions::default())
                .unwrap_err()
                .diagnostics
        ),
        ["bibtex.encoding"]
    );
}

#[test]
fn hostile_input_ends() {
    let n = 30_000;
    for input in [
        "{".repeat(n),
        format!("@a{{k, t = {}", "{".repeat(n)),
        format!("@a{{k, t = {}{}}}", "{".repeat(n), "}".repeat(n)),
        "@a{k, t={".repeat(n),
        "@a{k, t=\"".repeat(n),
        "@comment{".repeat(n),
        "@comment(".repeat(n),
        "@".repeat(n),
        "@a{@".repeat(n),
        format!("@misc{{a, title = {{{}}}}}", "-".repeat(n)),
        format!("@misc{{a, title = {{{}}}}}", "{\\o}".repeat(n)),
        format!("@misc{{a, t = x{}}}", " # x".repeat(n)),
        format!("@misc{{a,{}}}", "t=1,".repeat(n)),
    ] {
        // Only termination without a crash matters.
        let _ = parse(input.as_bytes(), &ParseOptions::default());
        let _ = parse(input.as_bytes(), &permissive());
    }
}

/// The blocks are contiguous and cover the text, and every range in them is in order.
fn check_tiling(input: &str) {
    let (document, _) = read_input(input);
    let mut end = 0;
    for block in document.blocks() {
        assert_eq!(block.span.start, end, "{input:?}");
        assert!(block.span.end > end, "{input:?}");
        end = block.span.end;
        if let BlockKind::Entry(entry) = &block.kind {
            let mut at = entry.key.end;
            for field in &entry.fields {
                let span = field.span();
                assert!(at <= span.start && span.end <= entry.close);
                at = span.end;
            }
        }
    }
    assert_eq!(end, input.len(), "{input:?}");
    assert_eq!(document.text(), input);
}

fn data(name: &str) -> String {
    let path = format!("{}/../../fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"))
}

fn corpus() -> Vec<String> {
    let mut files: Vec<String> = ["references", "referencesRaw", "references_roundtrip"]
        .iter()
        .map(|n| data(&format!("data/{n}.bib")))
        .collect();
    let cases = format!("{}/../../fixtures/cases", env!("CARGO_MANIFEST_DIR"));
    for case in std::fs::read_dir(cases).unwrap() {
        let path = case.unwrap().path().join("input.bib");
        if path.exists() {
            files.push(std::fs::read_to_string(path).unwrap());
        }
    }
    files.push(SAMPLE.to_owned());
    files
}

#[test]
fn blocks_cover_every_byte() {
    for file in corpus() {
        check_tiling(&file);
        check_tiling(&format!("\u{feff}{}", file.replace('\n', "\r\n")));
        // Truncations exercise the error paths.
        for (end, _) in file.char_indices().step_by(7) {
            check_tiling(&file[..end]);
        }
    }
    check_tiling("");
    parse_source(b"\xef\xbb\xbf@misc{a,}").unwrap();
}

#[test]
fn replacing_a_value_changes_nothing_else() {
    let document = parse_source(SAMPLE.as_bytes()).unwrap();
    let lowered = document.lower(&ParseOptions::default()).unwrap().value;
    let source = &lowered.entries[0];
    let BlockKind::Entry(entry) = &document.blocks()[source.block].kind else {
        panic!()
    };
    let field = &entry.fields[source.fields[0]];
    assert_eq!(document.slice(field.name.clone()), "Title");
    let span = field.value.span();
    let mut edited = document.text().to_owned();
    edited.replace_range(span.clone(), "{New}");
    assert_eq!(&edited[..span.start], &SAMPLE[..span.start]);
    assert_eq!(&edited[span.start + 5..], &SAMPLE[span.end..]);
    assert_eq!(text(&read(&edited).value, "example2026", "title"), "New");
    assert_eq!(lowered.strings, [1]);
}

#[test]
fn sources_and_renames_point_back() {
    let text = "@misc{a, t = 1, T = 2, u = 3}\n@string{j=\"x\"}\n@string{j=\"y\"}";
    let document = super::read(text.as_bytes(), Severity::Warning).unwrap().0;
    let lowered = document.lower(&permissive()).unwrap().value;
    assert_eq!(lowered.entries[0].fields, [0, 2]);
    let renamed = &lowered.renamed[0];
    assert_eq!((renamed.from.as_str(), renamed.to.as_str()), ("j", "j_2"));
    assert_eq!(renamed.block, lowered.strings[1]);
}

/// BibTeX fixtures, against the expectations of `expected.json` that `model.md` keeps.
/// Zettel.jl also expands journal commands, rewrites months, drops all braces, and
/// decodes URLs; `model.md` sections 3.8 and 8 rule these out.
#[test]
fn fixtures() {
    let case = |name: &str| read(&data(&format!("cases/{name}/input.bib"))).value;

    let record = case("json-record-format");
    assert_eq!(record.entries().len(), 1);
    assert_eq!(record.entries()[0].entry_type().as_str(), "article");
    assert_eq!(text(&record, "bertone1938", "title"), "{A} Title");
    assert_eq!(
        people(&record, "bertone1938", "author"),
        ["{Bertone}, Gianfranco", "Roe, Jane"]
    );
    assert_eq!(
        people(&record, "bertone1938", "collaboration"),
        ["{ATLAS Collaboration}"]
    );

    let ampersand = case("json-ampersand-bib-json-bib");
    assert_eq!(text(&ampersand, "aa2021a", "journal"), "A&A");
    assert_eq!(text(&ampersand, "aa2021a", "title"), "Galaxies in A&A");
    assert_eq!(
        text(&ampersand, "aa2021a", "url"),
        "http://x.org/a?b=1\\&c=2"
    );

    let multi = case("json-author-names-accents");
    assert_eq!(
        people(&multi, "multilang2024", "author"),
        [
            "{Šarčević}, N.",
            "{Muñoz}, P.",
            "{Jørgensen}, K.",
            "{őv\\H{a}ri}, T."
        ]
    );

    let groups = case("json-surname-brace-groups");
    assert_eq!(
        people(&groups, "sarcevi2021", "author"),
        ["{Sahlén}, M.", "{{Š}arčević}, N.", "{Schmitz}, K."]
    );

    let diacritics = case("json-diacritic-families");
    let title = text(&diacritics, "diacritics2026", "title");
    for c in "áèîüñōšőążçğť".chars() {
        assert!(title.contains(c), "{c}: {title}");
    }

    let accented = case("json-tex-escapes");
    assert_eq!(
        text(&accented, "accented2026", "title"),
        "Café and Schrödinger"
    );
    assert_eq!(
        people(&accented, "accented2026", "author"),
        ["{Müller}, André"]
    );
    assert_eq!(text(&accented, "accented2026", "journal"), "\\apj");
    assert_eq!(text(&accented, "accented2026", "month"), "jan");

    let repaired = case("escaping-doubly-escaped-ampersand");
    // `\\` is a line break in TeX, so it is kept, and so is the `&` after it.
    assert_eq!(
        text(&repaired, "broken2020a", "journal"),
        "Astronomy \\\\& Astrophysics"
    );

    let doe = case("json-bib-roundtrip-doe2024");
    assert_eq!(text(&doe, "doe2024", "title"), "A Sample Entry");
    assert_eq!(
        people(&doe, "doe2024", "author"),
        ["Doe, Jane", "Roe, John"]
    );

    let rt = case("yaml-accents-roundtrip");
    assert_eq!(
        text(&rt, "rt2024", "title"),
        "Über Elektrodynamik und Schrödinger"
    );
}

#[test]
fn example_data() {
    for (name, count) in [
        ("references", 4),
        ("referencesRaw", 5),
        ("references_roundtrip", 4),
    ] {
        let bibliography = read(&data(&format!("data/{name}.bib"))).value;
        assert_eq!(bibliography.entries().len(), count, "{name}");
    }
}

/// Differential test with the two Rust parsers, on input where the dialects agree.
#[test]
fn agrees_with_biblatex_and_serde_bibtex() {
    let mut files = corpus();
    files.push(
        "@string{a = \"x {y}\"}\n@misc(k, t = a # \" z\" # 12, u = {{b} \\{c\\}})\n\
         @book{l, title={T}, year=1999,}"
            .to_owned(),
    );
    for file in files {
        let (document, diagnostics) = read_input(&file);
        assert!(diagnostics.is_empty(), "{diagnostics:?}");
        let ours: Vec<_> = document
            .blocks()
            .iter()
            .filter_map(|block| match &block.kind {
                BlockKind::Entry(entry) => Some(entry),
                _ => None,
            })
            .map(|entry| {
                let fields: Vec<String> = entry
                    .fields
                    .iter()
                    .map(|f| document.slice(f.name.clone()).to_ascii_lowercase())
                    .collect();
                (document.slice(entry.key.clone()).to_owned(), fields)
            })
            .collect();

        // `biblatex` rejects parentheses; it sorts nothing in the raw form.
        if !file.contains("@misc(") {
            let raw = biblatex::RawBibliography::parse(&file).unwrap();
            let theirs: Vec<_> = raw
                .entries
                .iter()
                .map(|e| {
                    let fields: Vec<String> =
                        e.v.fields
                            .iter()
                            .map(|f| f.key.v.to_ascii_lowercase())
                            .collect();
                    (e.v.key.v.to_owned(), fields)
                })
                .collect();
            assert_eq!(ours, theirs, "{file}");
        }

        let serde: Vec<SerdeItem> =
            serde_bibtex::from_str(&file).unwrap_or_else(|e| panic!("{e}: {file}"));
        let theirs: BTreeMap<_, _> = serde
            .into_iter()
            .filter_map(|item| match item {
                SerdeItem::Regular {
                    entry_key, fields, ..
                } => Some((entry_key, fields)),
                SerdeItem::Macro(..) | SerdeItem::Comment(_) | SerdeItem::Preamble(_) => None,
            })
            .collect();
        assert_eq!(theirs.len(), ours.len(), "{file}");
        for (key, names) in &ours {
            let mut names = names.clone();
            names.sort_unstable();
            let mut other: Vec<_> = theirs[key].keys().map(|n| n.to_ascii_lowercase()).collect();
            other.sort_unstable();
            assert_eq!(names, other, "{file}");
        }
    }
}

#[derive(serde::Deserialize)]
#[serde(rename = "entry")]
enum SerdeItem {
    Regular {
        entry_key: String,
        fields: BTreeMap<String, serde::de::IgnoredAny>,
    },
    Macro(serde::de::IgnoredAny, serde::de::IgnoredAny),
    Comment(serde::de::IgnoredAny),
    Preamble(serde::de::IgnoredAny),
}
