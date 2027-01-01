//! Tests of the BibTeX parser and of the lowering to the model.

use std::collections::BTreeMap;

use super::*;
use crate::{FieldValue, Piece, names};


// --------------------------------------------------------------------------------------------- //
//                                            helpers                                            //
// --------------------------------------------------------------------------------------------- //


const sampleSource: &str = "% checked by me\n\
@string{jn = \"Example Journal\"}\n\n\
@ARTICLE{example2026,\n    \
Title   = \"The {CMB} of K{\\\"o}ln\",\n    \
author  = {van der Waals, Johannes D. and {Pierre Auger Collaboration}},\n    \
journal = jn # \" B\",\n    month   = jan,\n    note    = {}\n}\n";

#[derive(serde::Deserialize)]
#[serde(rename = "entry")]
enum SerdeItem {
	Regular {
		#[serde(rename = "entry_key")]
		entryKey: String,
		fields: BTreeMap<String, serde::de::IgnoredAny>,
	},
	Macro(serde::de::IgnoredAny, serde::de::IgnoredAny),
	Comment(serde::de::IgnoredAny),
	Preamble(serde::de::IgnoredAny),
}

fn makePermissiveOptions() -> ParseOptions {
	return ParseOptions { permissive: true, ..ParseOptions::default() };
}

fn read(text: &str) -> Parsed<Bibliography> {
	return parse(text.as_bytes(), &ParseOptions::default()).unwrap_or_else(|failure| panic!("{failure}\n{text}"));
}

fn readPermissive(text: &str) -> Parsed<Bibliography> {
	return parse(text.as_bytes(), &makePermissiveOptions()).unwrap();
}

fn getCodes(diagnostics: &[Diagnostic]) -> Vec<&'static str> {
	return diagnostics.iter().map(Diagnostic::getCode).collect();
}

fn getFailureCodes(text: &str) -> Vec<&'static str> {
	return getCodes(&parse(text.as_bytes(), &ParseOptions::default()).unwrap_err().diagnostics);
}

fn getValue<'a>(bibliography: &'a Bibliography, key: &str, field: &str) -> &'a FieldValue {
	return bibliography.get(key).unwrap().get(field).unwrap();
}

fn getText<'a>(bibliography: &'a Bibliography, key: &str, field: &str) -> &'a str {
	return getValue(bibliography, key, field).getTextValue().unwrap();
}

fn getPeople(bibliography: &Bibliography, key: &str, field: &str) -> Vec<String> {
	match getValue(bibliography, key, field) {
		FieldValue::Names(list) => return list.getNames().iter().map(names::spellName).collect(),
		other => panic!("{other:?}"),
	}
}

fn readDocument(text: &str) -> (SourceDocument, Vec<Diagnostic>) {
	return super::read(text.as_bytes(), Severity::Error).unwrap();
}

/// The blocks are contiguous and cover the text, and every range in them is in order.
fn checkTiling(input: &str) {
	let (document, _) = readDocument(input);
	let mut end = 0;
	for block in document.getBlocks() {
		assert_eq!(block.span.start, end, "{input:?}");
		assert!(block.span.end > end, "{input:?}");
		end = block.span.end;
		if let BlockKind::Entry(entry) = &block.kind {
			let mut at = entry.key.end;
			for field in &entry.fields {
				let span = field.getSpan();
				assert!(at <= span.start && span.end <= entry.close);
				at = span.end;
			}
		}
	}
	assert_eq!(end, input.len(), "{input:?}");
	assert_eq!(document.getText(), input);
}

fn makeCorpus() -> Vec<String> {
	return vec![sampleSource.to_owned()];
}


// --------------------------------------------------------------------------------------------- //
//                                            lowering                                           //
// --------------------------------------------------------------------------------------------- //


#[test]
fn theModelExampleLowersAsDocumented() {
	let parsed = read(sampleSource);
	assert_eq!(getCodes(&parsed.diagnostics), ["bibtex.lossFreeText"]);
	let bibliography = &parsed.value;
	let entry = &bibliography.getEntries()[0];
	assert_eq!(entry.getEntryType().getStr(), "article");
	let fields: Vec<_> = entry.getFields().iter().map(|(n, _)| n).collect();
	assert_eq!(fields, ["title", "author", "journal", "month", "note"]);
	let key = "example2026";
	assert_eq!(getText(bibliography, key, "title"), "The {CMB} of Köln");
	assert_eq!(getPeople(bibliography, key, "author"), ["van der Waals, Johannes D.", "{Pierre Auger Collaboration}"]);
	let journal = FieldValue::fromPieces(vec![Piece::Macro("jn".into()), Piece::Text(" B".into())]).unwrap();
	assert_eq!(getValue(bibliography, key, "journal"), &journal);
	assert_eq!(getText(bibliography, key, "month"), "jan");
	assert_eq!(getText(bibliography, key, "note"), "");
}

#[test]
fn delimitersWhiteSpaceAndCaseAreAccepted() {
	let bibliography = read(
		"@misc(a(1), note = \"  two\n   {\"quoted\"}\t lines \", year = 2026,)\n\
			@ Misc { b , title = {x} # {  } # \"y\" }\n@misc(c)\n@misc{d,}\r\n@misc(e)",
	)
	.value;
	assert_eq!(getText(&bibliography, "a(1)", "note"), "two {\"quoted\"} lines");
	assert_eq!(getText(&bibliography, "a(1)", "year"), "2026");
	assert_eq!(getText(&bibliography, "b", "title"), "x y");
	assert_eq!(bibliography.getEntries().len(), 5);
}

#[test]
fn onlyTextFieldsAreDecoded() {
	let bibliography = read(
		"@misc{a, url = {http://x.org/a--b\\_c\\&d}, title = {A\\&B 5\\% 1--2}, \
			myfield = {K\\\"o}, pages = {1--2}, collaboration = {ATLAS Collaboration}}",
	)
	.value;
	assert_eq!(getText(&bibliography, "a", "url"), "http://x.org/a--b\\_c\\&d");
	assert_eq!(getText(&bibliography, "a", "title"), "A&B 5% 1–2");
	assert_eq!(getText(&bibliography, "a", "myfield"), "K\\\"o");
	assert_eq!(getText(&bibliography, "a", "pages"), "1–2");
	assert_eq!(getPeople(&bibliography, "a", "collaboration"), ["{ATLAS Collaboration}"]);
}

#[test]
fn collaborationListsAreSplitIntoLiteralNames() {
	let bibliography = read("@article{k, author = {Abbott, B. P. and others}, collaboration = \"LIGO Scientific, Virgo, DWF (Deeper, Wider), {A, B}\"}").value;
	assert_eq!(getPeople(&bibliography, "k", "collaboration"), ["{LIGO Scientific}", "{Virgo}", "{DWF (Deeper, Wider)}", "{A, B}"]);
}

#[test]
fn accentedNamesAreReadWhole() {
	let bibliography = read(r#"@article{k, author = "Gonz\'alez-Garc\'\i a, M. C. and Ong, R.~A. and Jos\'e Mu\~noz"}"#).value;
	assert_eq!(getPeople(&bibliography, "k", "author"), ["González-García, M. C.", "Ong, R. A.", "Muñoz, José"]);
}

/// Each name in several spellings of its accents, quoted and braced.
#[test]
fn accentedNamesAreSplitInEverySpelling() {
	let cases = [
		(r"Mart\'{\i}nez, Jos\'e", "Martínez, José"),
		(r"Mart{\'\i}nez, Jos{\'{e}}", "Martínez, José"),
		(r"Fran\c{c}ois Gon\c calves", "Gonçalves, François"),
		(r"{\c{C}}elik, {\'I}.", "Çelik, Í."),
		(r"\c Celik, \'{I}rio", "Çelik, Írio"),
		(r"\'I{\~n}igo de la Pe\~na", "de la Peña, Íñigo"),
		(r"Concei\c{c}\~ao, A\c cucena", "Conceição, Açucena"),
	];
	for (tex, expected) in cases {
		for source in [format!("@misc{{k, author = {{{tex}}}}}"), format!("@misc{{k, author = \"{tex}\"}}")] {
			let bibliography = read(&source).value;
			assert_eq!(getPeople(&bibliography, "k", "author"), [expected], "{source}");
		}
	}
}

/// Ties at the ends of a name or of its parts are not part of it.
#[test]
fn tiesAroundNamesAreTrimmed() {
	let cases = [
		(r"Mu{\~n}oz,~Jos{\'e}", "Muñoz, José"),
		(r"Mu{\~n}oz~,~Jos{\'e}~", "Muñoz, José"),
		(r"~Jos{\'e}~Mu\~noz~", "Muñoz, José"),
		(r"Doe,~Jr.,~J.", "Doe, Jr., J."),
		(r"~van~der~Waals,~J.~D.", "van der Waals, J. D."),
	];
	for (tex, expected) in cases {
		let bibliography = read(&format!("@misc{{k, author = {{{tex}}}}}")).value;
		assert_eq!(getPeople(&bibliography, "k", "author"), [expected], "{tex}");
	}
}

#[test]
fn doubleBracedAndMixedNamesAreRead() {
	let bibliography = read(r"@misc{k, author = {{{\c{C}}elik}, {{\'I}}nes and {{Barnes and Noble, Inc.}} and Gonçalves, Jo\~ao and Gon\c{c}alves, João}}").value;
	assert_eq!(getPeople(&bibliography, "k", "author"), ["{Çelik}, {Í}nes", "{{Barnes and Noble, Inc.}}", "Gonçalves, João", "Gonçalves, João"]);
}

#[test]
fn namesAreSplitBeforeDecoding() {
	let bibliography = read("@misc{a, author = {{\\\"O}zg{\\\"u}r, Ali and {\\'E}mile Zola and {Sahl{\\'e}n}, M. and others}}").value;
	assert_eq!(getPeople(&bibliography, "a", "author"), ["Özgür, Ali", "Zola, Émile", "{Sahlén}, M."]);
	let FieldValue::Names(list) = getValue(&bibliography, "a", "author") else { panic!() };
	assert!(list.isTruncated());
}


// --------------------------------------------------------------------------------------------- //
//                                             macros                                            //
// --------------------------------------------------------------------------------------------- //


#[test]
fn definitionsAreDecodedUnlessNamesUrlsOrPreamblesUseThem() {
	let bibliography = read(
		"@string{t = \"K{\\\"o}ln\"}\n@string{base = {http://x.org/a--b}}\n\
			@string{u = base # {--c}}\n@string{who = {{\\'E}mile}}\n@string{p = {\\'e}}\n\
			@preamble{ p # \"  \\newcommand{\\x}{--}  \" }\n\
			@misc{a, title = t, url = u, author = who}",
	)
	.value;
	let value = |name: &str| {
		let value = bibliography.getStrings().iter().find(|d| d.getName() == name).unwrap().getValue();
		return bibliography.resolve(value).unwrap();
	};
	assert_eq!(value("t"), "Köln");
	assert_eq!(value("u"), "http://x.org/a--b--c");
	assert_eq!(value("who"), "{\\'E}mile");
	assert_eq!(value("p"), "\\'e");
	assert_eq!(bibliography.resolve(&bibliography.getPreambles()[0]).unwrap(), "\\'e  \\newcommand{\\x}{--}  ");
	assert!(matches!(getValue(&bibliography, "a", "author"), FieldValue::Expression(_)));
}

#[test]
fn aRedefinedMacroKeepsEveryMeaning() {
	let parsed = read(
		"@string{j = \"First\"}\n@misc{a, journal = j}\n\
			@string{J = j # \" and second\"}\n@string{j_2 = \"Taken\"}\n\
			@misc{b, journal = j, note = j_2}\n@string{j = \"Third\"}\n@misc{c, journal = J}",
	);
	assert_eq!(getCodes(&parsed.diagnostics), ["bibtex.redefinedMacro", "bibtex.redefinedMacro"]);
	let bibliography = &parsed.value;
	let names: Vec<_> = bibliography.getStrings().iter().map(|d| d.getName()).collect();
	assert_eq!(names, ["j", "J_3", "j_2", "j_4"]);
	let journal = |key| bibliography.resolve(getValue(bibliography, key, "journal"));
	assert_eq!(journal("a").unwrap(), "First");
	assert_eq!(journal("b").unwrap(), "First and second");
	assert_eq!(journal("c").unwrap(), "Third");
	let note = bibliography.resolve(getValue(bibliography, "b", "note"));
	assert_eq!(note.unwrap(), "Taken");
}

#[test]
fn aDefinitionAfterAReferenceIsRenamed() {
	let parsed = read(
		"@misc{a, month = jan, journal = x}\n@string{jan = \"Janvier\"}\n\
			@string{x = \"Later\"}\n@misc{b, month = jan, journal = x}",
	);
	assert_eq!(getCodes(&parsed.diagnostics), ["bibtex.undefinedMacro", "bibtex.redefinedMacro", "bibtex.redefinedMacro"]);
	let bibliography = &parsed.value;
	assert_eq!(getText(bibliography, "a", "month"), "jan");
	assert!(bibliography.resolve(getValue(bibliography, "a", "journal")).is_err());
	let resolve = |field| bibliography.resolve(getValue(bibliography, "b", field)).unwrap();
	assert_eq!((resolve("month"), resolve("journal")), ("Janvier".into(), "Later".into()));
}

#[test]
fn aMonthDefinedFirstIsAnOrdinaryMacro() {
	let parsed = read("@string{jan = \"Janvier\"}\n@misc{a, month = JAN}");
	assert!(parsed.diagnostics.is_empty());
	let bibliography = &parsed.value;
	let month = bibliography.resolve(getValue(bibliography, "a", "month"));
	assert_eq!(month.unwrap(), "Janvier");
}


// --------------------------------------------------------------------------------------------- //
//                                       blocks and fields                                       //
// --------------------------------------------------------------------------------------------- //


#[test]
fn commentsPreamblesAndFreeTextAreSeparated() {
	let parsed = read(
		"@comment{jabref-meta: {a} @misc{no,}}\n@Comment(x (y))\n@comment plain\n\
			@misc{a,}\n@comment{ open\n@misc{b,}",
	);
	let bibliography = &parsed.value;
	assert_eq!(bibliography.getComments(), ["jabref-meta: {a} @misc{no,}", "x (y)"]);
	let keys: Vec<_> = bibliography.getEntries().iter().map(|e| e.getKey().getStr()).collect();
	assert_eq!(keys, ["a", "b"]);
	assert!(getCodes(&parsed.diagnostics).contains(&"bibtex.unclosedComment"));
	assert!(getCodes(&parsed.diagnostics).contains(&"bibtex.commentedEntry"));
}

#[test]
fn duplicateKeysAreKept() {
	let parsed = read("@misc{a,}@misc{a,}");
	assert_eq!(parsed.value.getEntries().len(), 2);
	assert_eq!(getCodes(&parsed.diagnostics), ["model.duplicateKey"]);
}

#[test]
fn customNameFieldsAreSplit() {
	let options = ParseOptions { nameFields: ["author", "Advisor"].into_iter().collect(), ..ParseOptions::default() };
	let parsed = parse(b"@misc{a, advisor = {Jane Doe}}", &options).unwrap();
	assert_eq!(getPeople(&parsed.value, "a", "advisor"), ["Doe, Jane"]);
}


// --------------------------------------------------------------------------------------------- //
//                                      errors and locations                                     //
// --------------------------------------------------------------------------------------------- //


#[test]
fn syntaxErrorsFailTheReading() {
	for bad in ["@", "@misc", "@misc a", "@misc{a", "@misc{a b}", "@misc{a,", "@misc{a, t}", "@misc{a, t =}", "@misc{a, t = {x}", "@misc{a, t = {x} y = 1}", "@misc{a, t = \"x}", "@misc{a, t = \"x}\"}", "@misc{a, t = {x} # }", "@misc{a, year = 2020a}", "@misc{a, % remark\n t = 1}", "@misc{a)", "@string{x}", "@string{ = 1}", "@preamble{}", "mail me@example.org"] {
		let codes = getFailureCodes(bad);
		assert!(codes.contains(&"bibtex.syntax"), "{bad:?}: {codes:?}");
		assert!(parseSource(bad.as_bytes()).is_err(), "{bad:?}");
	}
}

#[test]
fn errorsHaveLinesAndColumns() {
	let text = "@misc{a,}\n% Kö\n  @misc{b, title = {x} year = 1}\n";
	let failure = parse(text.as_bytes(), &ParseOptions::default()).unwrap_err();
	let location = failure.diagnostics[0].getLocation().unwrap();
	assert_eq!((location.getLine(), location.getColumn()), (3, 24));
	assert_eq!(location, Location::buildFromOffset(text.as_bytes(), location.getOffset()));
}

#[test]
fn locationsAgreeWithTheLinearSearch() {
	let text = format!("{}\nü\n{}", "é".repeat(700), "x".repeat(600));
	let (document, _) = readDocument(&text);
	for offset in 0 ..= text.len() {
		if text.is_char_boundary(offset) {
			let expected = Location::buildFromOffset(text.as_bytes(), offset);
			assert_eq!(document.getLocation(offset), expected, "{offset}");
		}
	}
}

#[test]
fn permissiveReadingSkipsAndRepairs() {
	let parsed = readPermissive(
		"@misc{a, title = {open,\n}\n@misc{b, t = 1}\n@misc{c x}\n@misc{d,}\n\
			@1x{e{f, 2y = 1, _2y = 2, T = 3, t = 4}\n@misc{, x = 1m}\n@misc{, x = 1}",
	);
	let bibliography = &parsed.value;
	let keys: Vec<_> = bibliography.getEntries().iter().map(|e| e.getKey().getStr()).collect();
	assert_eq!(keys, ["b", "d", "e_f", "entry3"]);
	let entry = &bibliography.getEntries()[2];
	assert_eq!(entry.getEntryType().getStr(), "_1x");
	let fields: Vec<_> = entry.getFields().iter().map(|(n, _)| n).collect();
	assert_eq!(fields, ["_2y_2", "_2y", "t"]);
	assert_eq!(getText(bibliography, "e_f", "t"), "3");
	assert!(parsed.diagnostics.iter().all(|d| d.getSeverity() < Severity::Error));
}

#[test]
fn strictReadingRejectsWhatTheModelCannotHold() {
	for (bad, code) in [("@1x{a,}", "model.invalidEntryType"), ("@misc{,}", "model.invalidKey"), ("@misc{a{b},}", "model.invalidKey"), ("@misc{a, 2y = 1}", "model.invalidFieldName"), ("@misc{a, t = 1, T = 2}", "model.duplicateField"), ("@misc{a, author = {a, b, c, d}}", "name.tooManyCommas"), ("@misc{a, t = a\u{a0}b}", "model.invalidMacroName")] {
		assert!(getFailureCodes(bad).contains(&code), "{bad}: {:?}", getFailureCodes(bad));
		readPermissive(bad);
	}
	assert_eq!(getCodes(&parse(b"ab\xff", &ParseOptions::default()).unwrap_err().diagnostics), ["bibtex.encoding"]);
}

#[test]
fn hostileInputEnds() {
	let n = 30_000;
	for input in ["{".repeat(n), format!("@a{{k, t = {}", "{".repeat(n)), format!("@a{{k, t = {}{}}}", "{".repeat(n), "}".repeat(n)), "@a{k, t={".repeat(n), "@a{k, t=\"".repeat(n), "@comment{".repeat(n), "@comment(".repeat(n), "@".repeat(n), "@a{@".repeat(n), format!("@misc{{a, title = {{{}}}}}", "-".repeat(n)), format!("@misc{{a, title = {{{}}}}}", "{\\o}".repeat(n)), format!("@misc{{a, t = x{}}}", " # x".repeat(n)), format!("@misc{{a,{}}}", "t=1,".repeat(n))] {
		// Only termination without a crash matters.
		let _ = parse(input.as_bytes(), &ParseOptions::default());
		let _ = parse(input.as_bytes(), &makePermissiveOptions());
	}
}


// --------------------------------------------------------------------------------------------- //
//                                        source document                                        //
// --------------------------------------------------------------------------------------------- //


#[test]
fn blocksCoverEveryByte() {
	for file in makeCorpus() {
		checkTiling(&file);
		checkTiling(&format!("\u{feff}{}", file.replace('\n', "\r\n")));
		// Truncations exercise the error paths.
		for (end, _) in file.char_indices().step_by(7) {
			checkTiling(&file[.. end]);
		}
	}
	checkTiling("");
	parseSource(b"\xef\xbb\xbf@misc{a,}").unwrap();
}

#[test]
fn replacingAValueChangesNothingElse() {
	let document = parseSource(sampleSource.as_bytes()).unwrap();
	let lowered = document.lower(&ParseOptions::default()).unwrap().value;
	let source = &lowered.entries[0];
	let BlockKind::Entry(entry) = &document.getBlocks()[source.block].kind else { panic!() };
	let field = &entry.fields[source.fields[0]];
	assert_eq!(document.getSlice(field.name.clone()), "Title");
	let span = field.value.getSpan();
	let mut edited = document.getText().to_owned();
	edited.replace_range(span.clone(), "{New}");
	assert_eq!(&edited[.. span.start], &sampleSource[.. span.start]);
	assert_eq!(&edited[span.start + 5 ..], &sampleSource[span.end ..]);
	assert_eq!(getText(&read(&edited).value, "example2026", "title"), "New");
	assert_eq!(lowered.strings, [1]);
}

#[test]
fn sourcesAndRenamesPointBack() {
	let text = "@misc{a, t = 1, T = 2, u = 3}\n@string{j=\"x\"}\n@string{j=\"y\"}";
	let document = super::read(text.as_bytes(), Severity::Warning).unwrap().0;
	let lowered = document.lower(&makePermissiveOptions()).unwrap().value;
	assert_eq!(lowered.entries[0].fields, [0, 2]);
	let renamed = &lowered.renamed[0];
	assert_eq!((renamed.from.as_str(), renamed.to.as_str()), ("j", "j_2"));
	assert_eq!(renamed.block, lowered.strings[1]);
}


// --------------------------------------------------------------------------------------------- //
//                                 comparison with other parsers                                 //
// --------------------------------------------------------------------------------------------- //


/// Differential test with the two Rust parsers, on input where the dialects agree.
#[test]
fn agreesWithBiblatexAndSerdeBibtex() {
	let mut files = makeCorpus();
	files.push(
		"@string{a = \"x {y}\"}\n@misc(k, t = a # \" z\" # 12, u = {{b} \\{c\\}})\n\
			@book{l, title={T}, year=1999,}"
			.to_owned(),
	);
	for file in files {
		let (document, diagnostics) = readDocument(&file);
		assert!(diagnostics.is_empty(), "{diagnostics:?}");
		let ours: Vec<_> = document
			.getBlocks()
			.iter()
			.filter_map(|block| match &block.kind {
				BlockKind::Entry(entry) => Some(entry),
				_ => None,
			})
			.map(|entry| {
				let fields: Vec<String> = entry.fields.iter().map(|f| document.getSlice(f.name.clone()).to_ascii_lowercase()).collect();
				return (document.getSlice(entry.key.clone()).to_owned(), fields);
			})
			.collect();

		// `biblatex` rejects parentheses; it sorts nothing in the raw form.
		if ! file.contains("@misc(") {
			let raw = biblatex::RawBibliography::parse(&file).unwrap();
			let theirs: Vec<_> = raw
				.entries
				.iter()
				.map(|e| {
					let fields: Vec<String> = e.v.fields.iter().map(|f| f.key.v.to_ascii_lowercase()).collect();
					return (e.v.key.v.to_owned(), fields);
				})
				.collect();
			assert_eq!(ours, theirs, "{file}");
		}

		let serde: Vec<SerdeItem> = serde_bibtex::from_str(&file).unwrap_or_else(|e| panic!("{e}: {file}"));
		let theirs: BTreeMap<_, _> = serde
			.into_iter()
			.filter_map(|item| match item {
				SerdeItem::Regular { entryKey, fields, .. } => Some((entryKey, fields)),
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


// --------------------------------------------------------------------------------------------- //
