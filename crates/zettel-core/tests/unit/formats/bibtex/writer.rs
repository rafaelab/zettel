//! Tests of `src/formats/bibtex/writer.rs` that need its private items: a child module of it, compiled with the crate.

use super::*;
use crate::Profile;
use crate::{Format, LossPolicy, parse, parseSource, render};


// --------------------------------------------------------------------------------------------- //
//                                             setup                                             //
// --------------------------------------------------------------------------------------------- //


/// Makes the rendering options of most tests.
///
/// # Output
/// Returns [`RenderOptions::default`] with UTF-8 accents.
fn makeOptions() -> RenderOptions {
	return RenderOptions { texAccents: Some(false), ..RenderOptions::default() };
}

/// Makes the default rendering options, with TeX accents.
///
/// # Output
/// Returns the options with `texAccents` set.
fn makeAccentedOptions() -> RenderOptions {
	return RenderOptions { texAccents: Some(true), ..makeOptions() };
}

/// Reads `text` in `format` with the default options.
///
/// # Inputs
/// - `text`: the bytes to read.
/// - `format`: the format of `text`.
///
/// # Output
/// Returns the bibliography that was read.
///
/// # Panics
/// Panics if the text does not parse.
fn readAs(text: &[u8], format: Format) -> Bibliography {
	return parse(text, format, &ParseOptions::default()).unwrap_or_else(|e| panic!("{e}\n{}", String::from_utf8_lossy(text))).value;
}

/// Renders `bibliography` in `format`.
///
/// # Inputs
/// - `bibliography`: the model to render.
/// - `format`: the format to render it in.
/// - `options`: the rendering options.
///
/// # Output
/// Returns the rendered text.
///
/// # Panics
/// Panics if rendering fails.
fn writeAs(bibliography: &Bibliography, format: Format, options: &RenderOptions) -> String {
	let out = render(bibliography, format, options).unwrap_or_else(|e| panic!("{e}"));
	return String::from_utf8(out.value).unwrap();
}

/// Reads `text` as BibTeX with the default options.
///
/// # Inputs
/// - `text`: the BibTeX text.
///
/// # Output
/// Returns the bibliography that was read.
fn readBibtex(text: &str) -> Bibliography {
	return readAs(text.as_bytes(), Format::Bibtex);
}

/// Renders `bibliography` as BibTeX with the default options.
///
/// # Inputs
/// - `bibliography`: the model to render.
///
/// # Output
/// Returns the canonical BibTeX text.
fn writeCanonical(bibliography: &Bibliography) -> String {
	return writeAs(bibliography, Format::Bibtex, &makeOptions());
}

/// Makes an entry of type `misc` with the given key and fields.
///
/// # Inputs
/// - `key`: the citation key.
/// - `fields`: the names and values of the fields, in order.
///
/// # Output
/// Returns the entry.
///
/// # Panics
/// Panics if the key or a field is invalid.
fn makeEntry(key: &str, fields: &[(&str, FieldValue)]) -> Entry {
	let mut entry = Entry::new(CitationKey::new(key).unwrap(), crate::EntryType::new("misc").unwrap());
	for (name, value) in fields {
		entry.add(*name, value.clone()).unwrap();
	}
	return entry;
}

/// Makes a bibliography with one `misc` entry, with the key `k`.
///
/// # Inputs
/// - `fields`: the names and values of the entry's fields, in order.
///
/// # Output
/// Returns the bibliography.
fn makeBibliography(fields: &[(&str, FieldValue)]) -> Bibliography {
	let mut bibliography = Bibliography::new();
	bibliography.push(makeEntry("k", fields));
	return bibliography;
}

/// Gets the codes of the diagnostics of a failure.
///
/// # Inputs
/// - `failure`: the failure to inspect.
///
/// # Output
/// Returns the codes, in the order of the diagnostics.
fn getCodes(failure: &Failure) -> Vec<&'static str> {
	return failure.diagnostics.iter().map(Diagnostic::getCode).collect();
}

/// Makes the BibTeX files that the round-trip tests read.
///
/// # Output
/// Returns the files, each with strings, a preamble, a comment, entries, a `crossref`, and awkward values.
fn makeCorpus() -> Vec<String> {
	return vec![
		"% note\n@string{jn = \"Example Journal\"}\n@preamble{\"\\newcommand{\\x}{y}\" # jn}\n\
				@comment{jabref-meta: x}\n@ARTICLE{a, Title = \"The {CMB} of K{\\\"o}ln\",\n \
				author = {van der Waals, J. D. and {Pierre Auger Collaboration} and Ford, Jr., H. \
				and {\\\"O}zg{\\\"u}r, A. and {\\\"O}rn Berg, M. and others},\n journal = jn # \" B\",\n \
				month = jan, note = {}, pages = {1--2}, title2 = {a_b},\n \
				abstract = {$a_b$ \\& 5\\% \\url{x_y#z} a~b \\ss{}a {\\'E}cole \\'{e}}}\n\
				@misc{child, crossref = {parent}}\n@misc{parent, year = 2026}"
			.to_owned(),
	];
}


// --------------------------------------------------------------------------------------------- //
//                                        canonical output                                       //
// --------------------------------------------------------------------------------------------- //


#[test]
fn theExampleOfTheModelRendersCanonically() {
	let bibliography = readBibtex("% checked by me\n@string{jn = \"Example Journal\"}\n\n@ARTICLE{example2026,\n\
			Title   = \"The {CMB} of K{\\\"o}ln\",\n\
			author  = {van der Waals, Johannes D. and {Pierre Auger Collaboration}},\n\
			journal = jn # \" B\",\n month   = jan,\n note    = {}\n}\n");
	let expected = "@string{jn = \"Example Journal\"}\n\n@article{example2026,\n\
			\ttitle = {The {CMB} of Köln},\n\
			\tauthor = {van der Waals, Johannes D. and {Pierre Auger Collaboration}},\n\
			\tjournal = jn # \" B\",\n\tmonth = jan,\n\tnote = {}\n}\n";
	assert_eq!(writeCanonical(&bibliography), expected);
}

/// BibTeX to model to BibTeX to model is stable, and so is the second rendering.
#[test]
fn roundTripsAreFixedPoints() {
	for file in makeCorpus() {
		for options in [makeOptions(), makeAccentedOptions()] {
			let first = writeAs(&readBibtex(&file), Format::Bibtex, &options);
			let second = readBibtex(&first);
			assert_eq!(writeAs(&second, Format::Bibtex, &options), first, "{file}");
			assert_eq!(readBibtex(&writeAs(&second, Format::Bibtex, &options)), second);
		}
	}
}

#[test]
fn sixConversionsKeepTheModel() {
	for file in makeCorpus() {
		let start = readBibtex(&writeCanonical(&readBibtex(&file)));
		let json = writeAs(&start, Format::Json, &makeOptions());
		let yaml = writeAs(&start, Format::Yaml, &makeOptions());
		let fromJson = readAs(json.as_bytes(), Format::Json);
		let fromYaml = readAs(yaml.as_bytes(), Format::Yaml);
		assert_eq!(fromJson, start, "{file}");
		assert_eq!(fromYaml, start, "{file}");
		assert_eq!(writeAs(&fromJson, Format::Yaml, &makeOptions()), yaml);
		assert_eq!(writeAs(&fromYaml, Format::Json, &makeOptions()), json);
		assert_eq!(readBibtex(&writeCanonical(&fromJson)), start);
		assert_eq!(readBibtex(&writeCanonical(&fromYaml)), start);
	}
}

#[test]
fn collaborationsAreBracedAndSurviveEveryFormat() {
	let start = readBibtex("@article{k, author = {CMS Collaboration and Doe, Jane}, editor = {The Telescope Array}, translator = {for the IceCube Collaboration}, collaboration = {ATLAS Collaboration}, year = {2024}}");
	let bibtex = writeCanonical(&start);
	for expected in ["author = {{CMS Collaboration} and Doe, Jane}", "editor = {{The Telescope Array}}", "translator = {{for the IceCube Collaboration}}", "collaboration = {ATLAS Collaboration}"] {
		assert!(bibtex.contains(expected), "{expected}\n{bibtex}");
	}
	assert_eq!(readBibtex(&bibtex), start);
	for format in [Format::Json, Format::Jsonl, Format::Yaml] {
		for profile in [Profile::Version1, Profile::ZettelJl2] {
			let options = RenderOptions { profile, ..makeOptions() };
			let text = writeAs(&start, format, &options);
			assert_eq!(readAs(text.as_bytes(), format), start, "{text}");
			if profile == Profile::ZettelJl2 {
				assert!(text.contains("CMS Collaboration") && ! text.contains("{CMS"), "{text}");
			}
		}
	}
}

#[test]
fn sharedNounsSurviveEveryFormat() {
	let start = readBibtex("@article{k, author = {the ATLAS and CMS Collaborations}, collaboration = {LIGO Scientific and Virgo Collaborations}, year = {2024}}");
	let bibtex = writeCanonical(&start);
	for expected in ["author = {{ATLAS Collaboration} and {CMS Collaboration}}", "collaboration = {LIGO Scientific Collaboration and Virgo Collaboration}"] {
		assert!(bibtex.contains(expected), "{expected}\n{bibtex}");
	}
	assert_eq!(readBibtex(&bibtex), start);
	for format in [Format::Json, Format::Jsonl, Format::Yaml] {
		for profile in [Profile::Version1, Profile::ZettelJl2] {
			let options = RenderOptions { profile, ..makeOptions() };
			let text = writeAs(&start, format, &options);
			assert_eq!(readAs(text.as_bytes(), format), start, "{text}");
		}
	}
}

#[test]
fn capitalsOfCollaborationsSurviveEveryFormat() {
	let start = readBibtex("@article{k, author = {The LIGO Scientific Collaboration, the VIRGO Collaboration, and the KAGRA Collaboration}, editor = {LHCb and the eROSITA Collaborations}, collaboration = {LIGO Scientific Collaboration, Virgo Collaboration}, year = {2024}}");
	let bibtex = writeCanonical(&start);
	for expected in ["author = {{LIGO Scientific Collaboration} and {VIRGO Collaboration} and {KAGRA Collaboration}}", "editor = {{LHCb Collaboration} and {eROSITA Collaboration}}", "collaboration = {LIGO Scientific Collaboration and Virgo Collaboration}"] {
		assert!(bibtex.contains(expected), "{expected}\n{bibtex}");
	}
	assert_eq!(readBibtex(&bibtex), start);
	for format in [Format::Json, Format::Jsonl, Format::Yaml] {
		for profile in [Profile::Version1, Profile::ZettelJl2] {
			let options = RenderOptions { profile, ..makeOptions() };
			let text = writeAs(&start, format, &options);
			assert_eq!(readAs(text.as_bytes(), format), start, "{text}");
		}
	}
}

#[test]
fn literalNamesThatWouldBeRewrittenAreBraced() {
	for names in [["The A Collaboration", "The B Collaboration"], ["A Collaboration, B Collaboration", "C Collaboration"]] {
		for field in ["author", "collaboration"] {
			let people = names.map(|name| Person::buildLiteral(name).unwrap());
			let start = makeBibliography(&[(field, NameList::new(people.to_vec(), false).into())]);
			let bibtex = writeCanonical(&start);
			assert_eq!(readBibtex(&bibtex), start, "{bibtex}");
			let options = RenderOptions { profile: Profile::ZettelJl2, ..makeOptions() };
			let json = writeAs(&start, Format::Json, &options);
			assert_eq!(readAs(json.as_bytes(), Format::Json), start, "{json}");
		}
	}
}

#[test]
fn pluralNamesAreBracedWhereTheirNounWouldBeShared() {
	for field in ["author", "collaboration"] {
		let names = ["ATLAS", "CMS Collaborations"].map(|name| Person::buildLiteral(name).unwrap());
		let start = makeBibliography(&[(field, NameList::new(names.to_vec(), false).into())]);
		let bibtex = writeCanonical(&start);
		assert!(bibtex.contains("{CMS Collaborations}"), "{bibtex}");
		assert_eq!(readBibtex(&bibtex), start, "{bibtex}");
		let options = RenderOptions { profile: Profile::ZettelJl2, ..makeOptions() };
		let json = writeAs(&start, Format::Json, &options);
		assert_eq!(readAs(json.as_bytes(), Format::Json), start, "{json}");
	}
}

#[test]
fn personsNamedAsCollaborationsAreWrittenWithoutLoss() {
	for family in ["Virgo", "Smith Group"] {
		let person = Person::buildPersonal(family, None, None, None).unwrap();
		let start = makeBibliography(&[("author", NameList::new(vec![person], false).into())]);
		assert_eq!(readBibtex(&writeCanonical(&start)), start, "{family}");
	}
}

#[test]
fn escapesOnlyWhereNeeded() {
	let title = r"a & b \& c 5% #1 x_y $p_1$ \url{a_b} a~b Köln – \\& {$_$}";
	let out = writeCanonical(&makeBibliography(&[("title", title.into())]));
	let expected = r"a \& b \& c 5\% \#1 x\_y $p_1$ \url{a_b} a~b Köln -- \\\& {$_$}";
	assert!(out.contains(&format!("title = {{{expected}}}")), "{out}");
	let out = writeCanonical(&makeBibliography(&[("url", "a_b&c%#--".into())]));
	assert!(out.contains("url = {a_b&c%#--}"), "{out}");
}

#[test]
fn accentsAreWrittenAsTexCommands() {
	let bibliography = makeBibliography(&[("title", "Über Šarčević é É ß ~ “x” α".into())]);
	let out = writeAs(&bibliography, Format::Bibtex, &makeAccentedOptions());
	let expected = r#"{\"U}ber {\v{S}}ar{\v{c}}evi{\'c} {\'e} {\'E} {\ss} ~ “x” α"#;
	assert!(out.contains(expected), "{out}");
	let back = readBibtex(&out);
	assert_eq!(back, bibliography);
}

/// The spellings were checked with BibTeX 0.99e (TeX Live 2026).
#[test]
fn namesThatBibtexWouldMisreadAreRespelt() {
	let person = |family: &str, prefix: Option<&str>, suffix: Option<&str>| {
		let owned = |p: Option<&str>| p.map(str::to_owned);
		return Person::buildPersonal(family, None, owned(prefix), owned(suffix)).unwrap();
	};
	for (person, expected) in [(person("Van Beethoven", None, None), "Van{ }Beethoven"), (person("Ford", None, Some("III")), "Ford, III, {}"), (person("Örn Berg", None, None), r#"{\"O}rn{ }Berg"#)] {
		let names: FieldValue = NameList::new(vec![person], false).into();
		let bibliography = makeBibliography(&[("author", names)]);
		let out = writeCanonical(&bibliography);
		assert!(out.contains(&format!("author = {{{expected}}}")), "{out}");
		assert_eq!(readBibtex(&out), bibliography);
	}
}

/// BibTeX takes the case of `{\'A}` as that of its letter, and changes it only as it would change the letter.
#[test]
fn everyAccentedLetterIsASpecialCharacter() {
	let bibliography = makeBibliography(&[("title", "{LHC} École: Ångström, Østgård, éé".into())]);
	let out = writeAs(&bibliography, Format::Bibtex, &makeAccentedOptions());
	let expected = r#"{LHC} {\'E}cole: {\AA}ngstr{\"o}m, {\O}stg{\aa}rd, {\'e}{\'e}"#;
	assert!(out.contains(&format!("title = {{{expected}}}")), "{out}");
	assert_eq!(readBibtex(&out), bibliography);
}

/// Checked with BibTeX 0.99e: in `Álvarez Gómez, María` it reads `Álvarez` as `von`.
#[test]
fn familyWordsKeepTheirCapitalForBibtex() {
	let bibliography = readBibtex("@misc{k, author = {Álvarez Gómez, María and Østby Deglum, Anna and Gómez Álvarez, José}}");
	for (options, expected) in [(makeOptions(), r"{\'A}lvarez Gómez, María and {\O}stby Deglum, Anna and Gómez Álvarez, José"), (makeAccentedOptions(), r"{\'A}lvarez G{\'o}mez, Mar{\'i}a and {\O}stby Deglum, Anna and G{\'o}mez {\'A}lvarez, Jos{\'e}")] {
		let out = writeAs(&bibliography, Format::Bibtex, &options);
		assert!(out.contains(&format!("author = {{{expected}}}")), "{out}");
		assert_eq!(readBibtex(&out), bibliography);
	}
}

/// Crossref and DataCite give the particle as a part of the family name.
#[test]
fn particlesInTheFamilyNameAreNoLoss() {
	let people = [("de Gouvêa", "André"), ("van der Waals", "Johannes")].map(|(family, given)| Person::buildPersonal(family, Some(given.to_owned()), None, None).unwrap());
	let out = writeCanonical(&makeBibliography(&[("author", NameList::new(people.to_vec(), false).into())]));
	assert!(out.contains("author = {de Gouvêa, André and van der Waals, Johannes}"), "{out}");
	assert_eq!(writeCanonical(&readBibtex(&out)), out);
}

#[test]
fn aLossyNameStillKeepsItsParts() {
	let person = Person::buildPersonal("Jones, Smith", Some("A, B".to_owned()), None, None).unwrap();
	let bibliography = makeBibliography(&[("author", NameList::new(vec![person], false).into())]);
	let failure = render(&bibliography, Format::Bibtex, &makeOptions()).unwrap_err();
	assert_eq!(getCodes(&failure), ["convert.lossName"]);
	let out = writeAs(&bibliography, Format::Bibtex, &makeAllowingOptions("convert.lossName"));
	assert!(out.contains("author = {{Jones, Smith}, {A, B}}"), "{out}");
}

#[test]
fn droppedBracesLeaveNoDoubleSpaces() {
	for title in ["A } b { c", "a } $b$", "x \\{ y"] {
		let bibliography = makeBibliography(&[("title", title.into())]);
		let out = writeAs(&bibliography, Format::Bibtex, &makeAllowingOptions("convert.lossBraces"));
		assert!(! out.contains("  "), "{out}");
		readBibtex(&out);
	}
}

#[test]
fn monthsAndMacrosAreWrittenFaithfully() {
	let text = "@string{jan = \"x\"}\n@misc{a, month = jan, note = {jan}}";
	let out = writeCanonical(&readBibtex(text));
	assert!(out.contains("month = jan") && readBibtex(&out) == readBibtex(text), "{out}");
	let mut defined = readBibtex("@string{jan = \"x\"}");
	defined.push(makeEntry("k", &[("month", "jan".into())]));
	assert!(writeCanonical(&defined).contains("month = {jan}"));
	assert!(writeCanonical(&makeBibliography(&[("month", "Jan".into())])).contains("month = {Jan}"));

	let expand = RenderOptions { macros: MacroMode::Expand, ..makeOptions() };
	let source = readBibtex("@string{a = \"Doe, J.\"}\n@misc{k, author = a, title = a # \" &\"}");
	let out = writeAs(&source, Format::Bibtex, &expand);
	assert_eq!(out, "@misc{k,\n\tauthor = {Doe, J.},\n\ttitle = {Doe, J. \\&}\n}\n");
}

#[test]
fn parentsFollowChildren() {
	let text = "@misc{p, year = 1}\n@misc{x,}\n@misc{c, crossref = {P}}";
	let keys: Vec<_> = readBibtex(&writeCanonical(&readBibtex(text))).getEntries().iter().map(|e| e.getKey().to_string()).collect();
	assert_eq!(keys, ["x", "c", "p"]);
}


// --------------------------------------------------------------------------------------------- //
//                                             losses                                            //
// --------------------------------------------------------------------------------------------- //


#[test]
fn lossesBlockUnlessAllowed() {
	let allow = RenderOptions { allowLoss: LossPolicy::AllowAll, ..makeOptions() };
	for (value, code) in [(r"a} b", "convert.lossBraces"), (r"set \{x", "convert.lossBraces"), ("a\n\nb", "convert.lossWhitespace"), (" a", "convert.lossWhitespace")] {
		for field in ["title", "url"] {
			let bibliography = makeBibliography(&[(field, value.into())]);
			let failure = render(&bibliography, Format::Bibtex, &makeOptions()).unwrap_err();
			assert_eq!(getCodes(&failure), [code], "{value:?}");
			let out = writeAs(&bibliography, Format::Bibtex, &allow);
			readBibtex(&out);
		}
	}
	let mut bibliography = Bibliography::new();
	bibliography.getCommentsMut().push("} {".to_owned());
	let failure = render(&bibliography, Format::Bibtex, &makeOptions()).unwrap_err();
	assert_eq!(getCodes(&failure), ["convert.lossComments"]);

	let mut extended = makeBibliography(&[]);
	extended.getExtensionsMut().insert("a".into(), 1.into());
	let failure = render(&extended, Format::Bibtex, &makeOptions()).unwrap_err();
	assert_eq!(getCodes(&failure), ["convert.lossExtensions"]);
}

/// Nothing that would read back differently is written.
#[test]
fn whatBibtexCannotSayIsRefused() {
	// A definition that uses a month before the month is redefined.
	let mut bibliography = Bibliography::new();
	for (name, value) in [("x", FieldValue::fromPieces(vec![Piece::Macro("jan".into())]).unwrap()), ("jan", "J".into())] {
		let definition = StringDefinition::new(name, value).unwrap();
		bibliography.pushString(definition).unwrap();
	}
	let failure = render(&bibliography, Format::Bibtex, &makeOptions()).unwrap_err();
	assert_eq!(getCodes(&failure), ["convert.unfaithful"]);
}

/// Makes the default options, with the loss `code` allowed.
///
/// # Inputs
/// - `code`: the code of the loss to allow.
///
/// # Output
/// Returns the options.
fn makeAllowingOptions(code: &str) -> RenderOptions {
	return RenderOptions { allowLoss: LossPolicy::Allow([code.to_owned()].into()), ..makeOptions() };
}

/// Makes a value that is the macro `name`.
///
/// # Inputs
/// - `name`: the name of the macro.
///
/// # Output
/// Returns the value.
fn makeMacroReference(name: &str) -> FieldValue {
	return FieldValue::fromPieces(vec![Piece::Macro(name.into())]).unwrap();
}

/// Adds the `@string` definition `name` to `bibliography`.
///
/// # Inputs
/// - `bibliography`: the bibliography to add to.
/// - `name`: the name of the macro.
/// - `value`: the value of the macro.
fn addDefinition(bibliography: &mut Bibliography, name: &str, value: FieldValue) {
	let definition = StringDefinition::new(name, value).unwrap();
	bibliography.pushString(definition).unwrap();
}

#[test]
fn anAllowedLossDoesNotDisableTheReadBack() {
	let mut bibliography = Bibliography::new();
	addDefinition(&mut bibliography, "x", makeMacroReference("jan"));
	addDefinition(&mut bibliography, "jan", "J".into());
	bibliography.getExtensionsMut().insert("a".into(), 1.into());
	let allow = makeAllowingOptions("convert.lossExtensions");
	let failure = render(&bibliography, Format::Bibtex, &allow).unwrap_err();
	assert!(getCodes(&failure).contains(&"convert.unfaithful"));

	let text = "@string{j=\"x\"}\n@misc{a, t = j}\n@string{j=\"y\"}\n@misc{b, t = j}";
	let document = parseSource(text.as_bytes()).unwrap();
	let lowered = document.lower(&ParseOptions::default()).unwrap().value;
	let mut new = makeEntry("c", &[]);
	new.getExtensionsMut().insert("a".into(), 1.into());
	let edits = [Edit::SetField { entry: 1, name: "u".into(), value: makeMacroReference("j") }, Edit::Append(new)];
	let failure = document.edit(&lowered, &edits, &allow).unwrap_err();
	assert!(getCodes(&failure).contains(&"convert.unfaithful"));

	// A lost value does not excuse the rest.
	let mut bibliography = makeBibliography(&[("title", "a  b".into())]);
	addDefinition(&mut bibliography, "x", makeMacroReference("jan"));
	addDefinition(&mut bibliography, "jan", "J".into());
	let allow = makeAllowingOptions("convert.lossWhitespace");
	let failure = render(&bibliography, Format::Bibtex, &allow).unwrap_err();
	assert!(getCodes(&failure).contains(&"convert.unfaithful"));

	// Losses of every kind, each compared after it.
	let mut bibliography = makeBibliography(&[("title", " a}  b ".into()), ("note", makeMacroReference("x"))]);
	addDefinition(&mut bibliography, "x", " c} ".into());
	bibliography.pushPreamble("d}").unwrap();
	bibliography.getCommentsMut().push("} {".to_owned());
	bibliography.getCommentsMut().push("kept".to_owned());
	let allow = RenderOptions { allowLoss: LossPolicy::AllowAll, ..makeOptions() };
	writeAs(&bibliography, Format::Bibtex, &allow);
}


// --------------------------------------------------------------------------------------------- //
//                                          math and TeX                                         //
// --------------------------------------------------------------------------------------------- //


#[test]
fn everyMathDelimiterIsMathToReaderAndWriter() {
	for title in [r"$$50 \% x$$", r"\(50 \% x\)", r"\[50 \& x\]", r"\cite{a_b} \doi{10.1/a_b%c} \label{a--b} \ref*{x_#}"] {
		let source = readBibtex(&format!("@misc{{k, title = {{{title}}}}}"));
		assert_eq!(source.getEntries()[0].get("title"), Some(&title.into()));
		let out = writeCanonical(&source);
		assert!(out.contains(&format!("title = {{{title}}}")), "{out}");
	}
	let out = writeCanonical(&makeBibliography(&[("title", r"\cite[a & b]{c_d} e_f".into())]));
	assert!(out.contains(r"\cite[a \& b]{c_d} e\_f"), "{out}");
}

#[test]
fn anUnmatchedDelimiterIsOrdinaryText() {
	for (title, written) in [(r"\( 5 & more", r"\( 5 \& more"), (r"\[ 5 # more", r"\[ 5 \# more"), (r"{\( a_b} \)", r"{\( a\_b} \)")] {
		let source = readBibtex(&format!("@misc{{k, title = {{{title}}}}}"));
		let out = writeCanonical(&source);
		assert!(out.contains(&format!("title = {{{written}}}")), "{out}");
		assert_eq!(readBibtex(&out).getEntries(), source.getEntries());
	}
}

#[test]
fn aLoneDollarIsNeverSilent() {
	for (title, written) in [(r"costs $5 & more", r"costs \$5 \& more"), (r"$$ 5 % $x_1$", r"\$\$ 5 \% $x_1$"), (r"{a $} b_c $d_e$", r"{a \$} b\_c $d_e$")] {
		let source = makeBibliography(&[("title", title.into())]);
		let failure = render(&source, Format::Bibtex, &makeOptions()).unwrap_err();
		assert_eq!(getCodes(&failure), ["convert.lossText"]);
		let out = writeAs(&source, Format::Bibtex, &makeAllowingOptions("convert.lossText"));
		assert!(out.contains(&format!("title = {{{written}}}")), "{out}");
	}
	let source = readBibtex("@misc{k, author = {Doe, A$}}");
	let failure = render(&source, Format::Bibtex, &makeOptions()).unwrap_err();
	assert_eq!(getCodes(&failure), ["convert.lossText"]);
	let out = writeAs(&source, Format::Bibtex, &makeAllowingOptions("convert.lossText"));
	assert!(out.contains(r"A\$"), "{out}");
	// Verbatim fields and arguments are not TeX text.
	let out = writeCanonical(&makeBibliography(&[("url", "a$b".into()), ("title", r"\url{a$b}".into())]));
	assert!(out.contains("{a$b}") && out.contains(r"\url{a$b}"), "{out}");
}

#[test]
fn mathRunsAcrossPiecesForReaderAndWriter() {
	let text = "@misc{k, title = \"a_b $x--\" # jan # \" \\& y_1$ c--d\"}";
	let source = readBibtex(text);
	let pieces = vec![Piece::Text("a_b $x--".into()), Piece::Macro("jan".into()), Piece::Text(r" \& y_1$ c–d".into())];
	let value = FieldValue::fromPieces(pieces).unwrap();
	assert_eq!(source.getEntries()[0].get("title"), Some(&value));
	let out = writeCanonical(&source);
	let written = r#"title = "a\_b $x--" # jan # " \& y_1$ c--d""#;
	assert!(out.contains(written), "{out}");
	assert_eq!(readBibtex(&out).getEntries(), source.getEntries());
}


// --------------------------------------------------------------------------------------------- //
//                              names, expansion, and syntax errors                              //
// --------------------------------------------------------------------------------------------- //


#[test]
fn trailingCommasAreDroppedFromBibtexNames() {
	let text = "@misc{k, author = {Doe, Jane, and Roe, Richard}, editor = {Jane Doe,}}";
	let parsed = parse(text.as_bytes(), Format::Bibtex, &ParseOptions::default()).unwrap();
	let dropped = parsed.diagnostics.iter();
	let dropped = dropped.filter(|d| d.getCode() == "name.trailingComma");
	assert_eq!(dropped.count(), 2);
	let out = writeCanonical(&parsed.value);
	assert!(out.contains("author = {Doe, Jane and Roe, Richard}"), "{out}");
	assert!(out.contains("editor = {Doe, Jane}"), "{out}");
}

#[test]
fn expansionCompressesWhiteSpaceAsBibtexDoes() {
	let source = readBibtex("@string{a=\"x \"}\n@misc{k, title = a # \" y\", note = a, author = a}");
	let expand = RenderOptions { macros: MacroMode::Expand, ..makeOptions() };
	assert_eq!(writeAs(&source, Format::Bibtex, &expand), "@misc{k,\n\ttitle = {x y},\n\tnote = {x},\n\tauthor = {x}\n}\n");
}

#[test]
fn expansionIsBoundedOverAllValues() {
	let mut bibliography = Bibliography::new();
	addDefinition(&mut bibliography, "a", "x".repeat(1 << 23).into());
	for i in 0 .. 9 {
		bibliography.push(makeEntry(&format!("k{i}"), &[("note", makeMacroReference("a"))]));
	}
	let expand = RenderOptions { macros: MacroMode::Expand, ..makeOptions() };
	for format in [Format::Bibtex, Format::Json, Format::Yaml] {
		let failure = render(&bibliography, format, &expand).unwrap_err();
		assert_eq!(getCodes(&failure), ["bibtex.expansionLimit"], "{format:?}");
	}
}

#[test]
fn tooManySyntaxErrorsLoseNothingUnnoticed() {
	let text = format!("{}@misc{{late,}}", "@ \n".repeat(1000));
	for permissive in [false, true] {
		let options = ParseOptions { permissive, ..ParseOptions::default() };
		let failure = parse(text.as_bytes(), Format::Bibtex, &options).unwrap_err();
		assert!(getCodes(&failure).contains(&"bibtex.tooManyErrors"));
	}
	// With nothing left to read, nothing is lost.
	let options = ParseOptions { permissive: true, ..ParseOptions::default() };
	parse("@ \n".repeat(1000).as_bytes(), Format::Bibtex, &options).unwrap();
}


// --------------------------------------------------------------------------------------------- //
//                                          reformatting                                         //
// --------------------------------------------------------------------------------------------- //


/// Reformats `text`, and checks that reformatting the result changes nothing.
///
/// # Inputs
/// - `text`: the BibTeX text to reformat.
/// - `parse`: the options for reading `text`.
/// - `options`: the rendering options.
///
/// # Output
/// Returns the reformatted text.
///
/// # Panics
/// Panics if the result is not stable, or if free text was lost.
fn checkFormatting(text: &str, parse: &ParseOptions, options: &RenderOptions) -> String {
	let done = reformat(text.as_bytes(), parse, options).unwrap_or_else(|e| panic!("{e}"));
	let out = String::from_utf8(done.value).unwrap();
	assert!(! done.diagnostics.iter().any(|d| d.getCode() == "bibtex.lossFreeText"));
	let again = reformat(out.as_bytes(), parse, options).unwrap();
	assert_eq!(String::from_utf8(again.value).unwrap(), out, "{text:?}");
	return out;
}

/// Reformats `text` with the default options, as [`checkFormatting`] does.
///
/// # Inputs
/// - `text`: the BibTeX text to reformat.
///
/// # Output
/// Returns the reformatted text.
fn formatByDefault(text: &str) -> String {
	return checkFormatting(text, &ParseOptions::default(), &makeOptions());
}

#[test]
fn formattingKeepsTextAndOrder() {
	let text = "\u{feff}\r\n% header\r\n%  second\r\n\r\n\r\n@Misc(b, Title = \"B\") % why\r\n\
			% above a\r\n@misc{a,}\r\n@comment {jabref}\r\n  indented\r\n\r\n\
			@string{j = {J}}\r\n@STRING{k = j}\r\n@preamble{\"p\"}\r\n@comment a remark\r\n\r\n";
	let expected = "% header\n%  second\n\n@misc{b,\n\ttitle = {B}\n} % why\n% above a\n\
			@misc{a,\n}\n\n@comment{jabref}\n  indented\n\n@string{j = \"J\"}\n\
			@string{k = j}\n\n@preamble{\"p\"}\n@comment a remark\n";
	assert_eq!(formatByDefault(text), expected);
	assert_eq!(formatByDefault(""), "");
	assert_eq!(formatByDefault(" \n% only\n\n"), "% only\n");
	assert_eq!(formatByDefault("% @misc{x,}\n"), "% @misc{x,\n}\n");
}

/// Without free text, and in the order that `render` gives, the two agree.
#[test]
fn formattingTheCorpusKeepsTheModel() {
	for file in makeCorpus() {
		for options in [makeOptions(), makeAccentedOptions()] {
			let out = checkFormatting(&file, &ParseOptions::default(), &options);
			let render = writeAs(&readBibtex(&file), Format::Bibtex, &options);
			assert_eq!(readBibtex(&out), readBibtex(&render));
			assert_eq!(checkFormatting(&render, &ParseOptions::default(), &options), render);
		}
	}
}

#[test]
fn formattingMovesAParentWithItsText() {
	let text = "% the volume\n@book{p, title = {P}} % end\n\n% kept here\n\n\
			@misc{c, crossref = {p}}\n\n@comment{last}\n";
	let expected = "% kept here\n\n@misc{c,\n\tcrossref = {p}\n}\n% the volume\n\
			@book{p,\n\ttitle = {P}\n} % end\n\n@comment{last}\n";
	assert_eq!(formatByDefault(text), expected);
	// In a cycle, and with a comment on the line of an entry that stays.
	formatByDefault("@misc{a, crossref = {b}} % a\n@misc{b, crossref = {a}}\n@misc{c,} % c\n");
}

#[test]
fn formattingHandlesMacros() {
	let text = "@misc{a, month = jan}\n@string{jan = \"x\"}\n@misc{b, month = jan}\n";
	let out = formatByDefault(text);
	assert_eq!(readBibtex(&out), readBibtex(text));
	let text = "@string{j = \"J\"}\n% note\n@misc{a, journal = j}\n";
	let expand = RenderOptions { macros: MacroMode::Expand, ..makeOptions() };
	let out = checkFormatting(text, &ParseOptions::default(), &expand);
	assert_eq!(out, "% note\n@misc{a,\n\tjournal = {J}\n}\n");
}

#[test]
fn formattingKeepsWhatCouldNotBeParsed() {
	let permissive = ParseOptions { permissive: true, ..ParseOptions::default() };
	let text = "@misc{a,}\n\n@misc{bad, x = }\n\n@misc{b,}\n";
	let out = checkFormatting(text, &permissive, &makeOptions());
	assert_eq!(out, "@misc{a,\n}\n\n@misc{bad, x = }\n\n@misc{b,\n}\n");
	assert!(reformat(text.as_bytes(), &ParseOptions::default(), &makeOptions()).is_err());
}


// --------------------------------------------------------------------------------------------- //
//                                   source-preserving editing                                   //
// --------------------------------------------------------------------------------------------- //


#[test]
fn aForeignLoweringIsRefused() {
	let long = parseSource(b"@misc{a, t = {1}}\n@misc{b, t = {2}, u = {3}}").unwrap();
	let lowered = long.lower(&ParseOptions::default()).unwrap().value;
	for other in ["@misc{a, t = {1}}", "", "@misc{c, t = {1}}\n@misc{b, t = {2}, u = {3}}"] {
		let document = parseSource(other.as_bytes()).unwrap();
		let edits = [makeSetEdit(1, "t", "x")];
		let failure = document.edit(&lowered, &edits, &makeOptions()).unwrap_err();
		assert_eq!(getCodes(&failure), ["bibtex.editTarget"], "{other:?}");
	}
	let mut changed = lowered.clone();
	changed.bibliography.getEntriesMut().pop();
	let failure = long.edit(&changed, &[makeSetEdit(0, "t", "x")], &makeOptions()).unwrap_err();
	assert_eq!(getCodes(&failure), ["bibtex.editTarget"]);
}

/// Edits the BibTeX `text` with the default options.
///
/// # Inputs
/// - `text`: the BibTeX text to edit.
/// - `edits`: the changes to make.
///
/// # Output
/// Returns the edited text.
///
/// # Errors
/// Returns [`Failure`] if the edit fails.
///
/// # Panics
/// Panics if `text` does not parse.
fn editText(text: &str, edits: &[Edit]) -> Result<String, Failure> {
	let document = parseSource(text.as_bytes()).unwrap();
	let lowered = document.lower(&ParseOptions::default()).unwrap().value;
	let out = document.edit(&lowered, edits, &makeOptions())?;
	return Ok(String::from_utf8(out.value).unwrap());
}

/// Makes an edit that sets a text field.
///
/// # Inputs
/// - `entry`: the position of the entry.
/// - `name`: the name of the field.
/// - `value`: the text of the field.
///
/// # Output
/// Returns the [`Edit::SetField`].
fn makeSetEdit(entry: usize, name: &str, value: &str) -> Edit {
	return Edit::SetField { entry, name: name.to_owned(), value: value.into() };
}

/// Makes an edit that removes a field.
///
/// # Inputs
/// - `entry`: the position of the entry.
/// - `name`: the name of the field.
///
/// # Output
/// Returns the [`Edit::RemoveField`].
fn makeRemoveEdit(entry: usize, name: &str) -> Edit {
	return Edit::RemoveField { entry, name: name.to_owned() };
}

#[test]
fn noEditChangesNoByte() {
	for file in makeCorpus() {
		let file = format!("\u{feff}{}", file.replace('\n', "\r\n"));
		assert_eq!(editText(&file, &[]).unwrap(), file);
		// Setting a value to what it is changes nothing either.
		let lowered = parseSource(file.as_bytes()).unwrap().lower(&ParseOptions::default()).unwrap().value;
		let same: Vec<Edit> = lowered.bibliography.getEntries().iter().enumerate().flat_map(|(entry, e)| e.getFields().iter().map(move |(name, value)| Edit::SetField { entry, name: name.to_owned(), value: value.clone() })).collect();
		assert_eq!(editText(&file, &same).unwrap(), file);
	}
}

/// A file with CRLF line endings, a comment, two entries and a blank line, for the edit tests.
const sampleFile: &str = "% mine\r\n@ARTICLE{a,\r\n    Title   = \"Old\",\r\n    year    = 2025\r\n}\r\n\
		\r\n% theirs\r\n@misc(b, note={n})\r\n";

#[test]
fn editsRewriteOnlyTheirNodes() {
	let out = editText(sampleFile, &[makeSetEdit(0, "title", "R&D")]).unwrap();
	assert_eq!(out, sampleFile.replace("\"Old\"", "{R\\&D}"));

	let out = editText(sampleFile, &[makeSetEdit(0, "volume", "3")]).unwrap();
	assert_eq!(out, sampleFile.replace("2025", "2025,\r\n    volume = {3}"));

	let out = editText(sampleFile, &[makeRemoveEdit(0, "year"), makeSetEdit(0, "doi", "x")]).unwrap();
	assert_eq!(out, sampleFile.replace("year    = 2025", "doi = {x}"));

	let out = editText(sampleFile, &[makeRemoveEdit(0, "title")]).unwrap();
	assert_eq!(out, sampleFile.replace("\r\n    Title   = \"Old\",", ""));

	let out = editText(sampleFile, &[makeSetEdit(1, "year", "1")]).unwrap();
	assert_eq!(out, sampleFile.replace("note={n}", "note={n} year = {1}").replace("{n} year", "{n}, year"));

	let key = CitationKey::new("c").unwrap();
	let out = editText(sampleFile, &[Edit::SetKey { entry: 1, key }]).unwrap();
	assert_eq!(out, sampleFile.replace("misc(b", "misc(c"));

	let out = editText(sampleFile, &[Edit::Remove { entry: 0 }]).unwrap();
	let start = sampleFile.find('@').unwrap();
	let end = sampleFile.find("\r\n\r\n%").unwrap();
	assert_eq!(out, format!("{}{}", &sampleFile[..start], &sampleFile[end..]));

	let new = makeEntry("d", &[("title", "T".into())]);
	let out = editText(sampleFile, &[Edit::Append(new)]).unwrap();
	assert_eq!(out, format!("{sampleFile}\r\n@misc{{d,\r\n\ttitle = {{T}}\r\n}}\r\n"));

	let empty = "@misc{a}\n@misc{b,}";
	let out = editText(empty, &[makeSetEdit(0, "year", "1"), makeSetEdit(1, "year", "2")]).unwrap();
	assert_eq!(out, "@misc{a,\n\tyear = {1}}\n@misc{b,\n\tyear = {2}}");

	assert!(editText(sampleFile, &[makeRemoveEdit(0, "nothing")]).is_err());
	assert!(editText(sampleFile, &[makeSetEdit(7, "year", "1")]).is_err());
}

#[test]
fn editsUseTheNamesOfTheFile() {
	let text = "@string{j=\"x\"}\n@misc{a, t = j}\n@string{j=\"y\"}\n@misc{b, t = j}";
	let value = |name: &str| FieldValue::fromPieces(vec![Piece::Macro(name.into())]).unwrap();
	let change = |entry, name: &str| Edit::SetField { entry, name: "u".into(), value: value(name) };
	let out = editText(text, &[change(1, "j_2")]).unwrap();
	assert_eq!(out, text.replace("@misc{b, t = j}", "@misc{b, t = j, u = j}"));
	// The first `j` cannot be referred to below the second.
	let failure = editText(text, &[change(1, "j")]).unwrap_err();
	assert_eq!(getCodes(&failure), ["convert.unfaithful"]);
}

/// A line break `\\` takes no argument, so a letter after it is still a special character.
#[test]
fn aLineBreakDoesNotTakeTheNextLetter() {
	let bibliography = readAs(r"@misc{k, title = {a\\\'I b\\\c{C} c\\{\'i} d\\ \c c}}".as_bytes(), Format::Bibtex);
	let out = writeAs(&bibliography, Format::Bibtex, &makeAccentedOptions());
	assert!(out.contains(r"title = {a\\{\'I} b\\{\c{C}} c\\{\'i} d\\ {\c{c}}}"), "{out}");
	assert_eq!(readAs(out.as_bytes(), Format::Bibtex), bibliography);
}

/// Accents and backslashes mean the same after every conversion, and writing twice gives the same text.
#[test]
fn accentsAndBackslashesSurviveEveryFormat() {
	let source = r#"@article{a,
	author = {Mart\'{\i}nez, Jos\'e and {\c{C}}elik, Fran\c{c}ois and {\'I}{\~n}iguez, {\'I}. and Gar\c con, \c C. and Gon{\c c}alves, Jo{\~a}o and de la Pe\~na, \'{I}rio},
	title = {{\'I}ndice de a\c{c}\~a\'{\i} \& 50\% \# a\_b \\ \$5 \{x\} $\'i\,\\ x_1$ \emph{\c{c}} \textbackslash{}},
	journal = "Ci\^encia e A\c{c}\~ao",
	url = {http://example.org/a\_b\'i},
	file = {C:\dir\'i}
}"#;
	let bibliography = readAs(source.as_bytes(), Format::Bibtex);
	for options in [makeOptions(), makeAccentedOptions()] {
		for format in [Format::Bibtex, Format::Json, Format::Yaml] {
			let out = writeAs(&bibliography, format, &options);
			let again = readAs(out.as_bytes(), format);
			assert_eq!(again, bibliography, "{out}");
			assert_eq!(writeAs(&again, format, &options), out);
		}
	}
	let out = writeAs(&bibliography, Format::Bibtex, &makeAccentedOptions());
	assert!(out.is_ascii(), "{out}");
	assert!(out.contains(r"file = {C:\dir\'i}"), "{out}");
	assert!(out.contains(r"url = {http://example.org/a\_b\'i}"), "{out}");
}

/// Double braces, line breaks, ties, and typed letters next to TeX accents mean the same after every conversion.
#[test]
fn bracesTiesAndMixedAccentsSurviveEveryFormat() {
	let source = r#"@article{a,
	author = {{{\c{C}}elik}, {{\'I}}nes and Mu{\~n}oz,~Jos{\'e} and ~van~der~Waals, J.~D.~ and Gonçalves, Jo\~ao and {{Pierre Auger}}},
	title = {{{Pb}}--{{Pb}} {{\"O}zg{\"u}r} Fig.~1 a\\b \\[2pt] \\\~n \\{\'i} ç\\Ç~í Mart\'ínez \'é \c ç Mart\'{\i}nez Íñ{\'I}{\~n} $é~\'e \\ x$},
	url = {http://example.org/~u/a\~b}
}"#;
	let bibliography = readAs(source.as_bytes(), Format::Bibtex);
	for options in [makeOptions(), makeAccentedOptions()] {
		for format in [Format::Bibtex, Format::Json, Format::Yaml] {
			let out = writeAs(&bibliography, format, &options);
			let again = readAs(out.as_bytes(), format);
			assert_eq!(again, bibliography, "{out}");
			assert_eq!(writeAs(&again, format, &options), out);
		}
	}
	let out = writeAs(&bibliography, Format::Bibtex, &makeAccentedOptions());
	assert!(! out.contains(r"\'\'"), "{out}");
	assert!(out.contains(r"Mart\'ínez"), "{out}");
	assert!(out.contains("url = {http://example.org/~u/a\\~b}"), "{out}");
}

/// The double braces around an accented letter of a name protect its case, and are not dropped.
#[test]
fn protectedLettersOfNamesStayProtected() {
	let bibliography = readAs(r"@misc{k, author = {{{\c{C}}elik}, {{\'I}}nes}}".as_bytes(), Format::Bibtex);
	for (options, expected) in [(makeOptions(), "{Çelik}, {Í}nes"), (makeAccentedOptions(), r"{{\c{C}}elik}, {{\'I}}nes")] {
		let out = writeAs(&bibliography, Format::Bibtex, &options);
		assert!(out.contains(expected), "{out}");
	}
}

/// Without a choice, BibTeX output spells accents in TeX, unless the BibTeX that was read typed them.
#[test]
fn accentsFollowTheSource() {
	let auto = RenderOptions::default();
	let json = r#"{"schemaVersion":1,"entries":[{"key":"k","type":"misc","fields":{"title":"á ç Í $é\\alpha$ α","author":[{"family":"Martínez","given":"François"}]}}]}"#;
	let cases: [(&[u8], Format, &str, &str); 6] = [
		(json.as_bytes(), Format::Json, r"title = {{\'a} {\c{c}} {\'I} $é\alpha$ α}", r"author = {Mart{\'i}nez, Fran{\c{c}}ois}"),
		(r"@misc{k, title = {Fran\c{c}ois}, author = {Mart\'inez, J.}}".as_bytes(), Format::Bibtex, r"title = {Fran{\c{c}}ois}", r"author = {Mart{\'i}nez, J.}"),
		(r"@misc{k, title = {Fran\c{c}ois}, author = {Martínez, J.}}".as_bytes(), Format::Bibtex, "title = {François}", "author = {Martínez, J.}"),
		// Neither a letter without a TeX command nor a comment is a choice of UTF-8.
		(r"@comment{é} @misc{k, title = {α Fran\c{c}ois}, author = {Mart\'inez, J.}}".as_bytes(), Format::Bibtex, r"title = {α Fran{\c{c}}ois}", r"author = {Mart{\'i}nez, J.}"),
		// Nor is a letter in a key, in a URL, in mathematics, or after an accent command.
		(r"@misc{Müller, url = {http://é.org}, title = {$é$ \'é Fran\c{c}ois}, author = {Mart\'inez, J.}}".as_bytes(), Format::Bibtex, r"title = {$é$ \'é Fran{\c{c}}ois}", r"author = {Mart{\'i}nez, J.}"),
		(r"@string{u = {é}} @misc{k, title = {Fran\c{c}ois}, author = {Mart\'inez, J.}}".as_bytes(), Format::Bibtex, "title = {François}", "author = {Martínez, J.}"),
	];
	for (source, format, title, author) in cases {
		let bibliography = readAs(source, format);
		let out = writeAs(&bibliography, Format::Bibtex, &auto);
		assert!(out.contains(title) && out.contains(author), "{out}");
		assert_eq!(writeAs(&readAs(out.as_bytes(), Format::Bibtex), Format::Bibtex, &auto), out);
	}
}

#[test]
fn aChosenSpellingBeatsTheSource() {
	let typed = readAs("@misc{k, title = {é}}".as_bytes(), Format::Bibtex);
	let spelt = readAs(r"@misc{k, title = {\'e}}".as_bytes(), Format::Bibtex);
	assert_eq!(typed, spelt);
	assert!(writeAs(&typed, Format::Bibtex, &makeAccentedOptions()).contains(r"{\'e}"));
	assert!(writeAs(&spelt, Format::Bibtex, &makeOptions()).contains("{é}"));
}


// --------------------------------------------------------------------------------------------- //
