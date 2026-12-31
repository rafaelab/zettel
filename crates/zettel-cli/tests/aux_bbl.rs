//! The `.aux` and `.bbl` subcommands: what is cited, the libraries found beside the `.aux` file, the `.bbl` written, and the extraction of cited entries.

mod common;

use common::{Scratch, expectStatus, sampleLibrary, zettel};

/// A `.aux` file that cites two keys, names one library, and includes `sub.aux`.
const paperAux: &str = "\\relax\n\\citation{doe2024}\n\\citation{smith2020a}\n\\bibstyle{plain}\n\\bibdata{refs}\n\\@input{sub}\n";

fn project(name: &str) -> Scratch {
	let dir = Scratch::new(name);
	dir.write("refs.bib", sampleLibrary);
	dir.write("paper.aux", paperAux);
	dir.write("sub.aux", "\\citation{ghost}\n");
	dir
}

#[test]
fn auxListsCitationsIncludingThoseOfIncludedFiles() {
	let dir = project("aux");
	let run = zettel(dir.path(), &["aux", "paper.aux"]);
	expectStatus(&run, 0);
	assert!(run.stdout.contains("\"bibdata\""), "{}", run.stdout);
	assert!(run.stdout.contains("\"ghost\""), "{}", run.stdout);
	assert!(run.stdout.contains("\"bibstyle\": \"plain\""), "{}", run.stdout);
}

#[test]
fn bblIsWrittenBesideTheAuxFileFromTheLibrariesItNames() {
	let dir = project("bbl");
	let run = zettel(dir.path(), &["bbl", "paper.aux"]);
	expectStatus(&run, 0);
	let bbl = dir.read("paper.bbl");
	assert!(bbl.contains("\\bibitem{doe2024}"), "{bbl}");
	assert!(bbl.contains("\\bibitem{smith2020a}"), "{bbl}");
	assert!(run.stdout.is_empty(), "{}", run.stdout);
	assert_eq!(dir.names(), ["paper.aux", "paper.bbl", "refs.bib", "sub.aux"]);
}

#[test]
fn bblReportsAbsentKeysAsWarnings() {
	let dir = project("bbl-absent");
	let run = zettel(dir.path(), &["bbl", "paper.aux", "-o", "-"]);
	expectStatus(&run, 0);
	assert!(run.stdout.contains("\\bibitem{ghost}"), "{}", run.stdout);
	assert!(run.stderr.contains("warning[bbl.absent]"), "{}", run.stderr);
}

#[test]
fn bblWithoutALibraryIsAnInputFailure() {
	let dir = Scratch::new("bbl-no-library");
	dir.write("paper.aux", paperAux);
	let run = zettel(dir.path(), &["bbl", "paper.aux"]);
	expectStatus(&run, 4);
	assert!(run.stderr.contains("cli.io.missingLibrary"), "{}", run.stderr);
	assert!(!dir.exists("paper.bbl"));
}

#[test]
fn bblRefusesToWriteOverALibrary() {
	let dir = project("bbl-overwrite");
	let run = zettel(dir.path(), &["bbl", "paper.aux", "-o", "refs.bib"]);
	expectStatus(&run, 2);
	assert!(dir.read("refs.bib").contains("@article{doe2024"));
}

#[test]
fn bblRejectsAnUnknownStyleAsAUsageError() {
	let dir = project("bbl-style");
	let run = zettel(dir.path(), &["bbl", "paper.aux", "--style", "nonsense"]);
	expectStatus(&run, 2);
	assert!(!dir.exists("paper.bbl"));
}

#[test]
fn bblKeysPrintsTheKeysAsJson() {
	let dir = project("bbl-keys");
	dir.write("paper.bbl", "\\begin{thebibliography}{2}\n\\bibitem{smith2020a}\nSmith.\n\\bibitem{doe2024}\nDoe.\n\\end{thebibliography}\n");
	let run = zettel(dir.path(), &["bbl-keys", "paper.bbl"]);
	expectStatus(&run, 0);
	let smith = run.stdout.find("smith2020a").expect("smith2020a is listed");
	let doe = run.stdout.find("doe2024").expect("doe2024 is listed");
	assert!(smith < doe, "{}", run.stdout);
}

#[test]
fn citedExtractsTheCitedEntriesInCitationOrder() {
	let dir = project("cited");
	dir.write("paper.bbl", "\\begin{thebibliography}{2}\n\\bibitem{smith2020a}\nSmith.\n\\bibitem{doe2024}\nDoe.\n\\end{thebibliography}\n");
	let run = zettel(dir.path(), &["cited", "paper.bbl", "refs.bib", "--to", "bib"]);
	expectStatus(&run, 0);
	let smith = run.stdout.find("@book{smith2020a").expect("the book is written");
	let doe = run.stdout.find("@article{doe2024").expect("the article is written");
	assert!(smith < doe, "{}", run.stdout);
	assert!(run.stderr.is_empty(), "{}", run.stderr);
}

#[test]
fn citedReportsKeysThatNoLibraryHas() {
	let dir = project("cited-absent");
	dir.write("paper.bbl", "\\bibitem{nobody}\nNobody.\n");
	let run = zettel(dir.path(), &["cited", "paper.bbl", "refs.bib", "-o", "out.bib"]);
	expectStatus(&run, 0);
	assert!(run.stderr.contains("the cited key \"nobody\" is in no library"), "{}", run.stderr);
}
