//! Tests of `src/collaborations.rs` that need its private items: a child module of it, compiled with the crate.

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


// --------------------------------------------------------------------------------------------- //
