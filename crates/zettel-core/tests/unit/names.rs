//! Tests of `src/names.rs` that need its private items: a child module of it, compiled with the crate.

use super::*;

/// A personal name from its parts, panicking if they are not valid.
///
/// # Inputs
/// - `family`: the family name.
/// - `given`: the given name, if any.
/// - `prefix`: the "von" part, if any.
/// - `suffix`: the "Jr" part, if any.
///
/// # Output
/// Returns the [`Person`].
fn makePerson(family: &str, given: Option<&str>, prefix: Option<&str>, suffix: Option<&str>) -> Person {
	return Person::buildPersonal(family, given.map(str::to_owned), prefix.map(str::to_owned), suffix.map(str::to_owned)).unwrap();
}

/// Parses `text` as a name outside a collaboration field, panicking on error.
///
/// # Inputs
/// - `text`: the name text.
///
/// # Output
/// Returns the [`Person`] read.
fn makeName(text: &str) -> Person {
	return parseName(text, false).unwrap();
}

/// `von|Last|Jr|First`, as BibTeX's `format.name$` splits a name.
///
/// # Inputs
/// - `text`: the name text.
///
/// # Output
/// Returns the four parts joined by `|`, with empty strings for absent parts.
/// It panics for a literal name.
fn makeParts(text: &str) -> String {
	return match makeName(text) {
		Person::Personal(name) => [name.getPrefix(), Some(name.getFamily()), name.getSuffix(), name.getGiven()].map(Option::unwrap_or_default).join("|"),
		Person::Literal(name) => panic!("literal {:?}", name.getStr()),
	};
}


// --------------------------------------------------------------------------------------------- //
//                                          single names                                         //
// --------------------------------------------------------------------------------------------- //


/// The expected parts are those of BibTeX 0.99e (TeX Live 2026).
#[test]
fn partsAgreeWithBibtex() {
	for (text, expected) in [
		("Johannes D. van der Waals", "van der|Waals||Johannes D."),
		("van der Waals, Johannes D.", "van der|Waals||Johannes D."),
		("Ford, Jr., Henry", "|Ford|Jr.|Henry"),
		(r"Charles Louis de la Vall{\'e}e Poussin", r"de la|Vall{\'e}e Poussin||Charles Louis"),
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
		assert_eq!(makeParts(text), expected, "{text}");
	}
	assert_eq!(parseName("a, b, c, d", false), Err(NameError::TooManyCommas));
}

/// BibTeX splits at hyphens and drops a trailing comma; `parseName` does neither.
#[test]
fn deliberateDifferencesFromBibtex() {
	assert_eq!(makeParts("Jean-Paul Sartre"), "|Sartre||Jean-Paul");
	assert_eq!(makeParts("Muhammad al-Khwarizmi"), "|al-Khwarizmi||Muhammad");
	assert_eq!(makeParts("Van Beethoven,"), "|Van Beethoven||");
	assert_eq!(makeParts("Ford, III,"), "|Ford|III|");
}

#[test]
fn spacesThatTexSwallowsDoNotSplitWords() {
	assert_eq!(makeParts(r"M. C. Gonz\'alez-Garc\'\i a"), r"|Gonz\'alez-Garc\'\i a||M. C.");
	assert_eq!(makeParts(r"Fran\c cois Ren\' e"), r"|Ren\' e||Fran\c cois");
	assert_eq!(makeParts(r"Anna Gro\ss mann"), r"|Gro\ss mann||Anna");
	assert_eq!(makeParts(r"Gau\ss von Berg"), r"von|Berg||Gau\ss");
	assert_eq!(makeParts(r"\L ukasz Nowak"), r"|Nowak||\L ukasz");
	assert_eq!(makeParts(r"Jos\'e Mu\~noz"), r"|Mu\~noz||Jos\'e");
}

#[test]
fn accentedLettersGiveTheirCase() {
	assert_eq!(makeParts(r"\v{S}imkovic Jones, F."), r"|\v{S}imkovic Jones||F.");
	assert_eq!(makeParts(r"Ana \'{E}mile Berg"), r"|Berg||Ana \'{E}mile");
	assert_eq!(makeParts(r"Gerard 't Hooft"), r"'t|Hooft||Gerard");
	assert_eq!(makeParts(r"David d'Enterria"), r"|d'Enterria||David");
}

#[test]
fn collaborationFieldsNeverHoldPersons() {
	let literal = |text: &str| Person::buildLiteral(text).unwrap();
	for (line, expected) in [
		("LIGO Scientific, Virgo", &["LIGO Scientific", "Virgo"][..]),
		("A, B and C, D", &["A", "B", "C", "D"]),
		("GW-EM, DWF (Deeper, Wider and Faster Program), H.E.S.S.,", &["GW-EM", "DWF (Deeper, Wider and Faster Program)", "H.E.S.S."]),
		("{A, B and C} and D", &["{A, B and C}", "D"]),
		("Odd ( name, E", &["Odd ( name", "E"]),
	] {
		assert_eq!(splitNameList("collaboration", line), expected, "{line}");
	}
	assert_eq!(parseName("LIGO Scientific, Virgo", true), Ok(literal("LIGO Scientific, Virgo")));
	let list = parseNameList("collaborationauthor", "LIGO Scientific, Virgo", NameOptions::default(), |_, code, _| panic!("{code}")).unwrap();
	assert_eq!(list.getNames(), [literal("LIGO Scientific"), literal("Virgo")]);
	assert_eq!(formatName(&literal("A, B"), true).as_deref(), Some("{A, B}"));
}

#[test]
fn bracedNamesAreLiteral() {
	let literal = |text: &str| Person::buildLiteral(text).unwrap();
	assert_eq!(makeName("{Barnes and Noble}"), literal("Barnes and Noble"));
	assert_eq!(makeName(r"{\'Ecole Polytechnique}"), literal(r"\'Ecole Polytechnique"));
	// A lone command group is a letter, not protection.
	for lone in [r"{\O}", r"{\'E}", r"{\'{E}}", r"{\v S}", r"{\v{S}}"] {
		assert_eq!(makeName(lone), makePerson(lone, None, None, None), "{lone}");
	}
	assert_eq!(parseName("Pierre Auger", true), Ok(literal("Pierre Auger")));
}


#[test]
fn collaborationsWithoutBracesAreLiteral() {
	for text in ["CMS Collaboration", "The Pierre Auger Collaboration", "for the IceCube Collaboration", "CTA Consortium", "Planck Team", "Fermi-LAT", r"Tibet As$\gamma$ Collaboration"] {
		assert_eq!(makeName(text), Person::buildLiteral(text).unwrap(), "{text}");
		assert!(! isAmbiguous("author", text), "{text}");
	}
}

#[test]
fn personsAreNotTakenForCollaborations() {
	assert_eq!(makeName("Pierre Auger"), makePerson("Auger", Some("Pierre"), None, None));
	assert_eq!(makeName("Virgo Smith"), makePerson("Smith", Some("Virgo"), None, None));
	assert_eq!(makeName("Collaboration, CMS"), makePerson("Collaboration", Some("CMS"), None, None));
	assert_eq!(makeName("Group, Thomas"), makePerson("Group", Some("Thomas"), None, None));
	assert_eq!(makeName("Smith{ }Group"), makePerson("Smith Group", None, None, None));
	assert!(isAmbiguous("author", "Pierre Auger"));
}

#[test]
fn personsNamedAsCollaborationsReadBack() {
	for p in [makePerson("Virgo", None, None, None), makePerson("Smith Group", None, None, None), makePerson("Group", Some("Thomas"), None, None)] {
		let text = formatName(&p, false).unwrap();
		assert_eq!(&makeName(&text), &p, "{text}");
	}
}


// --------------------------------------------------------------------------------------------- //
//                                   shared collaboration nouns                                  //
// --------------------------------------------------------------------------------------------- //


#[test]
fn sharedNounsAreGivenToEachCollaboration() {
	let atlasCms: &[&str] = &["ATLAS Collaboration", "CMS Collaboration"];
	let three: &[&str] = &["ATLAS Collaboration", "CMS Collaboration", "LHCb Collaboration"];
	for (line, expected) in [
		("ATLAS and CMS Collaborations", atlasCms),
		("the ATLAS and CMS Collaborations", atlasCms),
		("ATLAS and the CMS Collaborations", atlasCms),
		("ATLAS, CMS and LHCb Collaborations", three),
		("ATLAS, CMS, and LHCb Collaborations", three),
		("The ATLAS, CMS, LHCb Collaborations", three),
		("LIGO Scientific and Virgo Collaborations", &["LIGO Scientific Collaboration", "Virgo Collaboration"]),
		("Pierre Auger and Telescope Array Collaborations", &["Pierre Auger Collaboration", "Telescope Array Collaboration"]),
		("IceCube and ANTARES Collaborations", &["IceCube Collaboration", "ANTARES Collaboration"]),
		("for the H1 and ZEUS Collaborations", &["H1 Collaboration", "ZEUS Collaboration"]),
		("the IceCube and ANTARES Consortia", &["IceCube Consortium", "ANTARES Consortium"]),
		("CTA Consortium and SWGO Collaborations", &["CTA Consortium", "SWGO Collaboration"]),
		("CDF and D0 Collaborations and HAWC and MAGIC Consortia", &["CDF Collaboration", "D0 Collaboration", "HAWC Consortium", "MAGIC Consortium"]),
		("Jane Roe and ATLAS and CMS Collaborations and others", &["Jane Roe", "ATLAS Collaboration", "CMS Collaboration", "others"]),
	] {
		assert_eq!(splitNameList("author", line), expected, "{line}");
	}
}

#[test]
fn nounsAreNotGivenToPersons() {
	for line in ["John Smith and CMS Collaborations", "Smith, John and the X Collaborations", "Smith, J. and CMS Collaborations", "Virgo Smith and CMS Collaborations", "McDonald and CMS Collaborations", "ATLAS, Smith and CMS Collaborations", "Smith, CMS Collaborations", "{ATLAS and CMS Collaborations}", "{ATLAS} and CMS Collaborations", "ATLAS and {CMS Collaborations}", "CMS Collaborations", "the CMS Collaborations", "the ATLAS and CMS Collaboration", "ATLAS Collaboration and CMS Collaboration"] {
		assert_eq!(splitNameList("author", line), splitNames(line), "{line}");
	}
}

#[test]
fn singleWordsInCollaborationFieldsShareNouns() {
	assert_eq!(splitNameList("collaboration", "IceCube and Planck Collaborations"), ["IceCube Collaboration", "Planck Collaboration"]);
	let line = "John Smith and CMS Collaborations";
	assert_eq!(splitNameList("collaboration", line), splitNames(line));
}

#[test]
fn collaborationsSeparatedByCommasAreSplit() {
	let ligoVirgo: &[&str] = &["LIGO Scientific Collaboration", "Virgo Collaboration"];
	let three: &[&str] = &["LIGO Scientific Collaboration", "Virgo Collaboration", "KAGRA Collaboration"];
	for (line, expected) in [
		("The LIGO Scientific Collaboration, the Virgo Collaboration, and the KAGRA Collaboration", three),
		("The LIGO Scientific Collaboration, the Virgo Collaboration and the KAGRA Collaboration", three),
		("LIGO Scientific Collaboration, Virgo Collaboration, and KAGRA Collaboration", three),
		("LIGO Scientific Collaboration, Virgo Collaboration, KAGRA Collaboration", three),
		("LIGO Scientific Collaboration, Virgo Collaboration", ligoVirgo),
		("the LIGO Scientific Collaboration, the Virgo Collaboration", ligoVirgo),
		("The LIGO Scientific Collaboration, and the Virgo Collaboration", ligoVirgo),
		("The LIGO Scientific Collaboration and the Virgo Collaboration", ligoVirgo),
		("for the LIGO Scientific Collaboration and the Virgo Collaboration", ligoVirgo),
		("LIGO Scientific Collaboration and Virgo Collaboration", ligoVirgo),
		("A Collaboration, B Collaboration, C Collaboration, D Consortium", &["A Collaboration", "B Collaboration", "C Collaboration", "D Consortium"]),
		("the LIGO Scientific Collaboration, Virgo and KAGRA Collaborations", three),
		("LIGO Scientific, Virgo and KAGRA Collaborations", three),
		("LIGO Scientific, Virgo, and KAGRA Collaborations", three),
		("The LIGO Scientific and Virgo Collaborations", ligoVirgo),
		("{LIGO Scientific Collaboration}, {Virgo Collaboration}", &["{LIGO Scientific Collaboration}", "{Virgo Collaboration}"]),
	] {
		assert_eq!(splitNameList("author", line), expected, "{line}");
	}
}

#[test]
fn commaListsAndSingleNamesAreLeftAsTheyAre() {
	for line in ["Virgo Collaboration", "The Virgo Collaboration", "for the LIGO Scientific Collaboration", "Smith, John and the Virgo Collaboration", "Collaboration, CMS", "CMS Collaboration, The", "Group, Thomas", "Smith, John", "{LIGO Scientific Collaboration, Virgo Collaboration}", "{The LIGO Collaboration} and {The Virgo Collaboration}", "CMS Collaboration,"] {
		assert_eq!(splitNameList("author", line), splitNames(line), "{line}");
	}
}

#[test]
fn capitalsOfSplitNamesAreKept() {
	for (line, expected) in [
		("LIGO SCIENTIFIC AND VIRGO COLLABORATIONS", ["LIGO SCIENTIFIC COLLABORATION", "VIRGO COLLABORATION"]),
		("Ligo Scientific and VIRGO collaborations", ["Ligo Scientific collaboration", "VIRGO collaboration"]),
		("THE KAGRA COLLABORATION, THE VIRGO COLLABORATION", ["KAGRA COLLABORATION", "VIRGO COLLABORATION"]),
		("virgo collaboration, kagra collaboration", ["virgo collaboration", "kagra collaboration"]),
		("LHCb and the eROSITA Collaborations", ["LHCb Collaboration", "eROSITA Collaboration"]),
	] {
		assert_eq!(splitNameList("author", line), expected, "{line}");
	}
}

#[test]
fn aListGivenAsOneNameIsNotAPerson() {
	let text = "Virgo Collaboration, KAGRA Collaboration";
	assert_eq!(makeName(text), Person::buildLiteral(text).unwrap());
	let mut codes = Vec::new();
	let mut list = NameListBuilder::default();
	list.readItem("author", text, NameOptions::default(), &mut |_, code, _| codes.push(code)).unwrap();
	assert_eq!(codes, ["name.separatorInItem"]);
	assert_eq!(list.finish().getNames(), [Person::buildLiteral(text).unwrap()]);
}

#[test]
fn nameListsGiveEachCollaborationALiteralName() {
	let list = parseNameList("author", "Smith, John and the ATLAS, CMS, and LHCb Collaborations", NameOptions { permissive: false, warnAmbiguous: true }, |_, code, message| panic!("{code}: {message}")).unwrap();
	let literal = |text: &str| Person::buildLiteral(text).unwrap();
	assert_eq!(list.getNames(), [makePerson("Smith", Some("John"), None, None), literal("ATLAS Collaboration"), literal("CMS Collaboration"), literal("LHCb Collaboration")]);
}


// --------------------------------------------------------------------------------------------- //
//                                            scanning                                           //
// --------------------------------------------------------------------------------------------- //


#[test]
fn namesSplitAtAndOutsideBraces() {
	assert_eq!(splitNames("{Barnes and Noble} and Doe, J. AND Roe\nand others"), ["{Barnes and Noble}", "Doe, J.", "Roe", "others"]);
	// As in BibTeX, the white space may be shared by two separators.
	assert_eq!(splitNames("A and and B"), ["A", "", "B"]);
	for whole in ["and Sons", "Smith and", "Anderson", "Brand"] {
		assert_eq!(splitNames(whole), [whole]);
	}
}


// --------------------------------------------------------------------------------------------- //
//                                            spelling                                           //
// --------------------------------------------------------------------------------------------- //


#[test]
fn writtenNamesReadBack() {
	let people = [makePerson("Waals", Some("J."), Some("van der"), None), makePerson("Ford", Some("H."), None, Some("Jr.")), makePerson("Ford", None, None, Some("III")), makePerson("Van Beethoven", None, None, None), Person::buildLiteral("Pierre Auger Collaboration").unwrap(), Person::buildLiteral("Barnes and Noble").unwrap(), Person::buildLiteral("NASA").unwrap(), Person::buildLiteral("{CMS}").unwrap(), Person::buildLiteral(r"\'Ecole Polytechnique").unwrap()];
	for collaboration in [false, true] {
		// A collaboration field holds no persons.
		for p in people.iter().filter(|p| ! collaboration || matches!(p, Person::Literal(_))) {
			let text = formatName(p, collaboration).unwrap();
			assert_eq!(&parseName(&text, collaboration).unwrap(), p, "{text}");
		}
	}
	assert_eq!(formatName(&people[6], true).as_deref(), Some("NASA"), "braces only where needed");
	assert_eq!(formatName(&people[0], true), None);
	let odd = makePerson("Beethoven", Some("L."), Some("Van"), None);
	assert_eq!(formatName(&odd, false), None);
	assert_eq!(spellName(&odd), "Van Beethoven, L.");
}


// --------------------------------------------------------------------------------------------- //
//                                           name lists                                          //
// --------------------------------------------------------------------------------------------- //


#[test]
fn nameListsReportProblems() {
	let read = |line: &str, options| {
		let mut codes = Vec::new();
		let list = parseNameList("author", line, options, |_, code, _| codes.push(code));
		return (list, codes);
	};
	let line = "Jane Roe and others and a, b, c, d";
	let (list, codes) = read(line, NameOptions::default());
	assert_eq!(list, None);
	assert_eq!(codes, ["name.tooManyCommas"]);
	let options = NameOptions { permissive: true, warnAmbiguous: true };
	let (list, codes) = read(line, options);
	assert!(list.unwrap().isTruncated());
	assert_eq!(codes, ["name.ambiguous", "name.tooManyCommas", "name.othersNotLast"]);
}


// --------------------------------------------------------------------------------------------- //
