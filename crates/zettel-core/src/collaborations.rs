//! The names of collaborations: the word and name tables, and the test that recognises such a name.
//!
//! [`names`](crate::names) reads a recognised name as a literal name, and [`keys`](crate::operations::keys) builds its key token from the same tables.

use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

use crate::tex::decodeTex;


// --------------------------------------------------------------------------------------------- //
//                                             tables                                            //
// --------------------------------------------------------------------------------------------- //


/// Known collaborations of high-energy and astroparticle physics (and a few related fields), as `(name, token)`.
/// A name is recognised even without a word such as "collaboration", and `token` is its key token.
/// A name is spelt in lower case.
/// A key token is taken from the first name that starts the collaboration, so a name that extends another one, such as `icecube-gen2`, comes before it.
pub(crate) const knownCollaborations: &[(&str, &str)] = &[
	("antares", "antares"),
	("argo-ybj", "argoybj"),
	("askaryan radio array", "ara"),
	("atlas", "atlas"),
	("baikal-gvd", "baikalgvd"),
	("beacon", "beacon"),
	("borexino", "borexino"),
	("cherenkov telescope array observatory", "ctao"),
	("cherenkov telescope array", "cta"),
	("chime-frb", "chimefrb"),
	("cms", "cms"),
	("cosmic explorer", "ce"),
	("desi", "desi"),
	("dark energy survey", "des"),
	("des", "des"),
	("daya bay", "dayabay"),
	("dune", "dune"),
	("desi", "desi"),
	("double chooz", "doublechooz"),
	("dune", "dune"),
	("eas-top", "eastop"),
	("einstein telescope", "et"),
	("event horizon telescope", "eht"),
	("fermi gbm", "fermigbm"),
	("fermi large area telescope", "fermi"),
	("fermi lat", "fermi"),
	("grand", "grand"),
	("h.e.s.s.", "hess"),
	("hawc", "hawc"),
	("heron", "heron"),
	("hyper-kamiokande", "hyperkamiokande"),
	("icecube gen2", "icecubegen2"),
	("icecube-gen2", "icecubegen2"),
	("icecube", "icecube"),
	("ipta", "ipta"),
	("jem-euso", "jemeuso"),
	("juno", "juno"),
	("kagra", "kagra"),
	("kamland-zen", "kamlandzen"),
	("kamland", "kamland"),
	("kascade grande", "kascadegrande"),
	("kg", "kascadegrande"),
	("km3net", "km3net"),
	("lhaaso", "lhaaso"),
	("lisa", "lisa"),
	("lhaaso", "lhaaso"),
	("lhcb", "lhcb"),
	("lhcf", "lhcf"),
	("ligo scientific", "ligo"),
	("ligo", "ligo"),
	("lux-zeplin", "lz"),
	("magic", "magic"),
	("microboone", "microboone"),
	("minos+", "minosplus"),
	("muon g-2", "muong2"),
	("na61/shine", "na61"),
	("nanograv", "nanograv"),
	("particle data", "pdg"),
	("pierre auger", "auger"),
	("poemma", "poemma"),
	("rno-g", "rnog"),
	("sno+", "snoplus"),
	("swgo", "swgo"),
	("square kilometre array", "ska"),
	("superkamiokande", "superkamiokande"),
	("super-kamiokande", "superkamiokande"),
	("t2k", "t2k"),
	("tambo", "tambo"),
	("telescope array", "ta"),
	("tibet as", "tibet"),
	("tibet asgamma", "tibet"),
	("tpc/two-gamma", "tpctwogamma"),
	("trinity", "trinity"),
	("veritas", "veritas"),
	("virgo", "virgo"),
	("xenon", "xenon"),
	("xenonnt", "xenonnt"),
];


/// Words that mark the name of a collaboration wherever they stand in it.
pub(crate) const collaborationWords: &[&str] = &["collaboration", "collaborations", "consortium", "consortia"];


/// Words that mark the name of a collaboration when they end it, after at least one other word.
pub(crate) const collaborationEndings: &[&str] = &["team", "experiment", "project", "group"];


// --------------------------------------------------------------------------------------------- //
//                                          recognition                                          //
// --------------------------------------------------------------------------------------------- //


/// Whether `text`, a name without a comma, is that of a collaboration.
///
/// TeX commands are decoded and braces removed first, and case is ignored.
/// It is one if any of these holds:
/// - it has a word of [`collaborationWords`];
/// - its last word is one of [`collaborationEndings`] and is not its only word;
/// - the whole of it, with hyphens read as spaces and without a leading "The", is a name in [`knownCollaborations`].
///
/// A name is never matched by the start of a known one, so that `Virgo Smith` is a person.
/// Bare `Pierre Auger` is the physicist, and not the collaboration.
///
/// # Inputs
/// - `text`: the TeX text of one name.
///
/// # Output
/// Returns `true` if `text` names a collaboration.
pub(crate) fn isCollaborationName(text: &str) -> bool {
	if isNamedByItsWords(text) {
		return true;
	}
	// Bare `Pierre Auger` is the physicist.
	return _foldHyphens(&_decodeName(text)) != "pierre auger" && isKnownName(text);
}


// --------------------------------------------------------------------------------------------- //
//
/// Whether the words of `text` say that it is a collaboration: it has a word of [`collaborationWords`], or ends in one of [`collaborationEndings`] after another word.
///
/// # Inputs
/// - `text`: the TeX text of one name.
///
/// # Output
/// Returns `true` if the words mark a collaboration.
pub(crate) fn isNamedByItsWords(text: &str) -> bool {
	let plain = _decodeName(text);
	let words: Vec<&str> = plain.split(|c: char| ! c.is_alphanumeric()).filter(|word| ! word.is_empty()).collect();
	let isMarked = words.iter().any(|word| collaborationWords.contains(word));
	let isEnded = words.len() > 1 && words.last().is_some_and(|word| collaborationEndings.contains(word));
	return isMarked || isEnded;
}


// --------------------------------------------------------------------------------------------- //
//
/// Whether the whole of `text`, with hyphens read as spaces and without a leading "The", is a name in [`knownCollaborations`].
/// Bare `Pierre Auger` counts here.
///
/// # Inputs
/// - `text`: the TeX text of one name.
///
/// # Output
/// Returns `true` for a known name.
pub(crate) fn isKnownName(text: &str) -> bool {
	let name = _foldHyphens(&_decodeName(text));
	let name = name.strip_prefix("the ").unwrap_or(&name);
	return knownCollaborations.iter().any(|(known, _)| _foldHyphens(known) == name);
}


/// `text` in lower case, with its TeX commands decoded, and without braces and diacritics.
///
/// # Inputs
/// - `text`: the TeX text of one name.
///
/// # Output
/// Returns the plain text.
fn _decodeName(text: &str) -> String {
	// The γ of Tibet ASγ is spelt as in the table.
	let decoded = decodeTex(text).replace("$\\gamma$", "gamma").replace("\\gamma", "gamma").replace('γ', "gamma");
	return decoded.nfd().filter(|&c| ! is_combining_mark(c) && ! matches!(c, '{' | '}')).collect::<String>().to_lowercase();
}


// --------------------------------------------------------------------------------------------- //
//
/// Whether `word` looks like an acronym, such as `CMS`, `LHCb`, `D0`, or `H.E.S.S.`.
///
/// It has a capital letter, at least two capitals or digits, and more of these than of lower-case letters.
/// With full stops, it needs three capitals, so that initials such as `J.K.` are not one.
///
/// # Inputs
/// - `word`: one word, without white space.
///
/// # Output
/// Returns `true` for a word of this shape.
pub(crate) fn isAcronym(word: &str) -> bool {
	let count = |test: fn(char) -> bool| word.chars().filter(|&c| test(c)).count();
	let capitals = count(char::is_uppercase);
	let marks = capitals + count(|c| c.is_ascii_digit());
	let isDottedEnough = ! word.contains('.') || capitals >= 3;
	return capitals >= 1 && marks >= 2 && marks > count(char::is_lowercase) && isDottedEnough;
}


// --------------------------------------------------------------------------------------------- //
//
/// The singular of a noun that several collaborations may share: `Collaborations` or `Consortia`, in any case.
///
/// # Inputs
/// - `word`: one word.
///
/// # Output
/// Returns the singular, with the capitals of `word`, or `None` if `word` is not one of these plurals.
pub(crate) fn getSingularNoun(word: &str) -> Option<String> {
	if word.eq_ignore_ascii_case("collaborations") {
		return Some(word[.. word.len() - 1].to_owned());
	}
	if word.eq_ignore_ascii_case("consortia") {
		let ending = if word.ends_with('A') { "UM" } else { "um" };
		return Some(format!("{}{ending}", &word[.. word.len() - 1]));
	}
	return None;
}


/// `text` with hyphens, dashes, and ties read as spaces, and with its words separated by single spaces.
///
/// # Inputs
/// - `text`: the text to fold, in lower case.
///
/// # Output
/// Returns the folded text.
fn _foldHyphens(text: &str) -> String {
	let isSeparator = |c: char| c.is_whitespace() || matches!(c, '~' | '-' | '‐' | '‑' | '–' | '—' | '−');
	return text.split(isSeparator).filter(|word| ! word.is_empty()).collect::<Vec<_>>().join(" ");
}


// --------------------------------------------------------------------------------------------- //
//                                             tests                                             //
// --------------------------------------------------------------------------------------------- //


#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn collaborationWordsMarkAName() {
		for name in ["CMS Collaboration", "cms COLLABORATION", "The LIGO Scientific and Virgo Collaborations", "CTA Consortium", "Gaia Consortia", "for the IceCube Collaboration", "ATLAS-Collaboration", "(CMS Collaboration)", "Collaboration"] {
			assert!(isCollaborationName(name), "{name}");
		}
	}

	#[test]
	fn texSpellingsAreRecognised() {
		for name in ["{CMS} {Collaboration}", "CMS~Collaboration", r"CMS\ Collaboration", r"Tibet As$\gamma$", r"Tibet AS\ensuremath{\gamma}", "Tibet ASγ", "Fermi--LAT", "{Telescope} {Array}"] {
			assert!(isCollaborationName(name), "{name}");
		}
	}

	#[test]
	fn endingsMarkANameOnlyAfterAnotherWord() {
		for name in ["Planck Team", "Borexino Experiment", "H1 Project", "Particle Data Group"] {
			assert!(isCollaborationName(name), "{name}");
		}
		for name in ["Group", "Team", "Project Smith", "Groupe"] {
			assert!(! isCollaborationName(name), "{name}");
		}
	}

	#[test]
	fn acronymsAreToldFromNamesAndInitials() {
		for word in ["CMS", "ATLAS", "LHCb", "D0", "H1", "KM3NeT", "H.E.S.S.", "SNO+"] {
			assert!(isAcronym(word), "{word}");
		}
		for word in ["Smith", "McDonald", "LeCun", "IceCube", "J.", "J.K.", "J.-P.", "2024", "X"] {
			assert!(! isAcronym(word), "{word}");
		}
	}

	#[test]
	fn pluralNounsHaveASingular() {
		for (plural, singular) in [("Collaborations", "Collaboration"), ("COLLABORATIONS", "COLLABORATION"), ("Consortia", "Consortium"), ("consortia", "consortium"), ("CONSORTIA", "CONSORTIUM")] {
			assert_eq!(getSingularNoun(plural).as_deref(), Some(singular));
		}
		assert_eq!(getSingularNoun("Collaboration"), None);
	}

	#[test]
	fn knownNamesAreMatchedWhole() {
		for name in ["Virgo", "The Virgo", "Super Kamiokande", "SUPER-KAMIOKANDE", "Muon g-2", "Fermi-LAT", "MINOS+", "The Pierre Auger", "Dark Energy Survey", "IceCube", "IceCube-Gen2", "H.E.S.S.", "Hyper-Kamiokande", "SNO+", "KM3NeT"] {
			assert!(isCollaborationName(name), "{name}");
		}
		for name in ["Virgo Smith", "Telescope Array Smith", "Minos", "K. G.", "Pierre Auger", "PIERRE AUGER", "Pierre-Auger", "Pierre Victor Auger", "Albert Einstein", "Victor Hess", "Hess", "Planck"] {
			assert!(! isCollaborationName(name), "{name}");
		}
	}
}


// --------------------------------------------------------------------------------------------- //
