//! Tests of `src/operations/keys.rs` that need its private items: a child module of it, compiled with the crate.

use super::*;
use crate::{Format, ParseOptions, parse};


// --------------------------------------------------------------------------------------------- //
//                                            helpers                                            //
// --------------------------------------------------------------------------------------------- //


fn makeBibliography(text: &str) -> Bibliography {
	return parse(text.as_bytes(), Format::Bibtex, &ParseOptions::default()).expect("the test input is valid BibTeX").value;
}

fn computeToken(text: &str) -> String {
	let bibliography = makeBibliography(text);
	let entry = &bibliography.getEntries()[0];
	return buildCollaborationToken(entry, &bibliography).map(|(token, _)| token).unwrap_or_else(|| "none".to_owned());
}

fn computeTokenForName(name: &str) -> String {
	return computeToken(&format!("@article{{x, collaboration = {{{name}}}, year = {{2024}}}}"));
}


// --------------------------------------------------------------------------------------------- //
//                                         tests of keys                                         //
// --------------------------------------------------------------------------------------------- //


#[test]
fn hyphenatedAndPunctuatedCollaborationsUseTheirTableToken() {
	// Inventory bug 8: the table keys were never matched, because the input lost its hyphens before the comparison.
	let cases = [("Muon g-2 Collaboration", "muong2"), ("Super-Kamiokande Collaboration", "superkamiokande"), ("CHIME-FRB Collaboration", "chimefrb"), ("ARGO-YBJ Collaboration", "argoybj"), ("JEM-EUSO Collaboration", "jemeuso"), ("Baikal-GVD Collaboration", "baikalgvd"), ("RNO-G Collaboration", "rnog"), ("EAS-TOP Collaboration", "eastop"), ("MINOS+ Collaboration", "minosplus"), ("TPC/Two-Gamma Collaboration", "tpctwogamma")];
	for (name, token) in cases {
		assert_eq!(computeTokenForName(name), token, "{name}");
	}
}

#[test]
fn unlistedHyphenatedCollaborationsUseTheirWords() {
	// Not in the table: the words, without the stop words, give initials.
	assert_eq!(computeTokenForName("Foo-Bar Survey Collaboration"), "fbs");
	assert_eq!(computeTokenForName("Pierre Auger Collaboration"), "auger");
}

#[test]
fn extendedNamesKeepTheirOwnToken() {
	let cases = [("MINOS Collaboration", "minos"), ("SNO Collaboration", "sno"), ("SNO+ Collaboration", "snoplus"), ("IceCube-Gen2 Collaboration", "icecubegen2"), ("IceCube Collaboration", "icecube"), ("KamLAND-Zen Collaboration", "kamlandzen"), ("Cherenkov Telescope Array Observatory", "ctao"), ("Cherenkov Telescope Array Consortium", "cta"), ("Daya Bay Collaboration", "dayabay"), ("Particle Data Group", "pdg")];
	for (name, token) in cases {
		assert_eq!(computeTokenForName(name), token, "{name}");
	}
}

#[test]
fn leadingPhrasesAreNotPartOfTheName() {
	let cases = [("The Pierre Auger Collaboration", "auger"), ("The LIGO Scientific Collaboration", "ligo"), ("for the IceCube Collaboration", "icecube"), ("on behalf of the Fermi-LAT Collaboration", "fermi"), ("On behalf of the CMS Collaborations", "cms")];
	for (name, token) in cases {
		assert_eq!(computeTokenForName(name), token, "{name}");
	}
}

#[test]
fn collaborationsAsFirstAuthorUseTheCollaborationToken() {
	let cases = [("CMS Collaboration", "cms"), ("{CMS Collaboration}", "cms"), ("The Pierre Auger Collaboration and Doe, J.", "auger"), ("Telescope Array", "ta"), ("Planck Team", "planck"), ("{Barnes and Noble}", "barnesandnoble"), ("Pierre Auger", "auger")];
	for (author, token) in cases {
		let bibliography = makeBibliography(&format!("@article{{x, author = {{{author}}}, year = {{2024}}}}"));
		assert_eq!(buildAuthorToken(&bibliography.getEntries()[0], &bibliography), token, "{author}");
	}
}

#[test]
fn sharedNounsGiveTheTokenOfTheFirstCollaboration() {
	let cases = [("ATLAS and CMS Collaborations", "atlas"), ("the LIGO Scientific and Virgo Collaborations", "ligo"), ("Pierre Auger and Telescope Array Collaborations", "auger"), ("CMS, ATLAS, and LHCb Collaborations", "cms")];
	for (name, token) in cases {
		assert_eq!(computeTokenForName(name), token, "{name}");
		let bibliography = makeBibliography(&format!("@article{{x, author = {{{name}}}, year = {{2024}}}}"));
		assert_eq!(buildAuthorToken(&bibliography.getEntries()[0], &bibliography), token, "{name}");
	}
	let bibliography = makeBibliography("@string{a = \"the ATLAS\"}\n@article{x, collaboration = a # \" and CMS Collaborations\", year = {2024}}");
	assert_eq!(buildBaseToken(&bibliography.getEntries()[0], &bibliography), "atlas");
}

#[test]
fn keysAreInLowerCaseWhateverTheCapitals() {
	let cases = [("The LIGO Scientific Collaboration, the Virgo Collaboration", "ligo"), ("VIRGO COLLABORATION and KAGRA COLLABORATION", "virgo"), ("THE LIGO SCIENTIFIC AND VIRGO COLLABORATIONS", "ligo"), ("kagra collaboration", "kagra")];
	for (name, token) in cases {
		assert_eq!(computeTokenForName(name), token, "{name}");
		let bibliography = makeBibliography(&format!("@article{{x, author = {{{name}}}, year = {{2024}}}}"));
		assert_eq!(buildAuthorToken(&bibliography.getEntries()[0], &bibliography), token, "{name}");
	}
}

#[test]
fn suffixesAreFreeInOrderAndIgnoreCase() {
	let mut taken = KeySet::default();
	taken.insert("Fermi2024A");
	let key = findAvailableKey("fermi", "2024", &taken).unwrap();
	assert_eq!(key.getStr(), "fermi2024b");

	for suffix in 'a' ..= 'z' {
		taken.insert(&format!("fermi2024{suffix}"));
	}
	assert!(matches!(findAvailableKey("fermi", "2024", &taken), Err(KeyError::NoFreeSuffix(_))));
}

#[test]
fn outerBracesAreStripped() {
	for (text, stripped) in [("{ {a} }", "a"), ("{\\v{S}}ar", "{\\v{S}}ar"), ("{a}{b}", "{a}{b}"), ("{ }", ""), ("{a", "{a"), ("{{é}}", "é")] {
		assert_eq!(stripOuterBraces(text), stripped, "{text}");
	}
}

#[test]
fn generatedKeysHaveLettersAYearAndASuffix() {
	assert!(isGeneratedKey("smith2024a"));
	assert!(isGeneratedKey(" tibet2006b "));
	assert!(! isGeneratedKey("Smith2024a"));
	assert!(! isGeneratedKey("smith2024"));
	assert!(! isGeneratedKey("smith2024ab"));
	assert!(! isGeneratedKey("2024a"));
}

#[test]
fn forcedKeysAreChecked() {
	assert_eq!(checkForcedKey("myKey22026a").unwrap().getStr(), "myKey22026a");
	assert_eq!(checkForcedKey("  2004A&A...424..747T ").unwrap().getStr(), "2004A&A...424..747T");
	assert_eq!(checkForcedKey(" "), Err(KeyError::Empty));
	for bad in ["my key", "a,b", "a{b", "a~b", "a\\b", "a%b", "a=b", "a\"b"] {
		assert!(matches!(checkForcedKey(bad), Err(KeyError::Forbidden { .. })), "{bad}");
	}
}

#[test]
fn truthyOnbehalfGivesPrecedenceToTheAuthor() {
	let text = |onbehalf: &str| {
		format!(
			"@article{{x, author = {{Doe, J.}}, collaboration = {{Virgo Collaboration}}, \
                 year = {{2024}}, onbehalf = {{{onbehalf}}}}}"
		)
	};
	let key = |text: &str| {
		let bibliography = makeBibliography(text);
		let entry = &bibliography.getEntries()[0];
		return generateKey(entry, &bibliography, &KeySet::default()).unwrap().to_string();
	};
	assert_eq!(key(&text("true")), "doe2024a");
	assert_eq!(key(&text("no")), "virgo2024a");
}

#[test]
fn fileFieldGivesTheStemOfTheDocument() {
	let key = |file: &str| {
		let bibliography = makeBibliography(&format!("@article{{x, year = {{2024}}, file = {{{file}}}}}"));
		return getKeyFromFileField(&bibliography.getEntries()[0], &bibliography);
	};
	assert_eq!(key("Paper:/lib/files/smith2024a.pdf:application/pdf").as_deref(), Some("smith2024a"));
	assert_eq!(key("notes.txt").as_deref(), None);
	assert_eq!(key("/lib/my.paper.djvu;/lib/other.pdf").as_deref(), Some("my.paper"));
}

#[test]
fn macrosInCollaborationsAreExpanded() {
	let bibliography = makeBibliography(
		"@string{pa = \"Pierre Auger\"}\n\
             @article{x, collaboration = pa # \" Collaboration\", year = {2024}}",
	);
	let entry = &bibliography.getEntries()[0];
	assert_eq!(generateKey(entry, &bibliography, &KeySet::default()).unwrap().getStr(), "auger2024a");
}


// --------------------------------------------------------------------------------------------- //


// --------------------------------------------------------------------------------------------- //
