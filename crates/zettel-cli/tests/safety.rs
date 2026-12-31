//! What the command line must never overwrite or lose.

mod common;

use common::{Scratch, expectStatus, zettel};

const twiceInput: &str = "@misc{a, title = {One}}\n@misc{a, title = {Two}}\n";
const legacyInput: &str = r#"[{"key": "b", "type": "misc", "fields": {"title": "B"}},
{"key": "a", "type": "misc", "fields": {"title": "A"}}]"#;

#[test]
fn aRemovedFileThatCannotBeWrittenStopsTheOutput() {
	let dir = Scratch::new("removed-first");
	let input = dir.write("in.bib", twiceInput);
	let args = ["merge", &input, "--policy", "keep-first", "--in-place", "--removed", "no/r.json"];
	expectStatus(&zettel(dir.path(), &args), 4);
	assert_eq!(dir.read("in.bib"), twiceInput);
}

#[test]
fn removedMayNotNameTheOutputOrAnInput() {
	let dir = Scratch::new("removed-routes");
	dir.write("in.bib", twiceInput);
	let absolute = dir.path().join("out.bib").display().to_string();
	#[cfg(unix)]
	std::os::unix::fs::symlink("out.bib", dir.path().join("link")).unwrap();
	let mut routes = vec!["./out.bib", &absolute, "OUT.bib", "./in.bib"];
	if cfg!(unix) {
		routes.push("link");
	}
	if dir.exists("IN.bib") {
		routes.push("IN.bib");
	}
	for removed in routes {
		let args = ["merge", "in.bib", "--policy", "keep-first", "-o", "out.bib", "--removed", removed];
		expectStatus(&zettel(dir.path(), &args), 2);
		assert!(!dir.exists("out.bib"), "{removed}");
		assert_eq!(dir.read("in.bib"), twiceInput, "{removed}");
	}
}

#[test]
fn aRemovedDashIsStandardOutput() {
	let dir = Scratch::new("removed-dash");
	dir.write("in.bib", twiceInput);
	let args = ["merge", "in.bib", "--policy", "keep-first", "-o", "out.bib", "--removed", "-"];
	let run = zettel(dir.path(), &args);
	expectStatus(&run, 0);
	assert!(run.stdout.contains("Two"), "{}", run.stdout);
	assert!(!dir.exists("-"));
	let args = ["merge", "in.bib", "--policy", "keep-first", "--removed", "-"];
	expectStatus(&zettel(dir.path(), &args), 2);
}

#[test]
fn inPlaceKeepsTheLayoutUnlessAProfileIsGiven() {
	let dir = Scratch::new("in-place-profile");
	for (name, text) in [("l.json", legacyInput), ("l.yaml", "- key: a\n  type: misc\n  fields: {}\n")] {
		dir.write(name, text);
		expectStatus(&zettel(dir.path(), &["sort", name, "--in-place"]), 0);
		assert!(!dir.read(name).contains("schemaVersion"), "{}", dir.read(name));
		let args = ["sort", name, "--in-place", "--profile", "version1"];
		expectStatus(&zettel(dir.path(), &args), 0);
		assert!(dir.read(name).contains("schemaVersion"));
		expectStatus(&zettel(dir.path(), &["sort", name, "--in-place"]), 0);
		assert!(dir.read(name).contains("schemaVersion"));
	}
}

#[test]
fn selectionsCannotReplaceTheirInput() {
	let dir = Scratch::new("selections");
	dir.write("in.bib", twiceInput);
	dir.write("in.bbl", "\\bibitem{a}\n");
	for args in [&["search", "in.bib", "One", "--in-place"][..], &["get", "in.bib", "--position", "0", "--in-place"], &["cited", "in.bbl", "in.bib", "--in-place"]] {
		expectStatus(&zettel(dir.path(), args), 2);
		assert_eq!(dir.read("in.bib"), twiceInput);
	}
}

#[test]
fn bibdataMayGiveTheExtension() {
	let dir = Scratch::new("bibdata-extension");
	dir.write("refs.bib", "@misc{a, title = {One}}\n");
	dir.write("m.aux", "\\citation{a}\n\\bibdata{refs.bib}\n");
	expectStatus(&zettel(dir.path(), &["bbl", "m.aux"]), 0);
	assert!(dir.read("m.bbl").contains("One"));
}

#[test]
fn aJsonlFileHoldingOneDocumentIsJson() {
	let dir = Scratch::new("jsonl");
	dir.write("one.jsonl", legacyInput);
	let run = zettel(dir.path(), &["convert", "one.jsonl", "--to", "bib"]);
	expectStatus(&run, 0);
	assert!(run.stdout.contains("@misc{a"), "{}", run.stdout);
	dir.write("two.jsonl", "{}\n{}\n");
	let run = zettel(dir.path(), &["convert", "two.jsonl", "--to", "bib"]);
	expectStatus(&run, 1);
	assert!(run.stderr.contains("json.syntax"), "{}", run.stderr);
}

#[test]
fn inPlaceKeepsAFileThatWasNotReadWhole() {
	let scratch = Scratch::new("inPlaceSkipped");
	for (name, text) in [("syntax.bib", "@misc{p, title={A}}\n@misc{q, title=\"unterminated}\n@misc{r, title={R}}\n"), ("repeated.bib", "@misc{a, t={x}, t={y}}\n")] {
		let file = scratch.write(name, text);
		let refused = zettel(scratch.path(), &["sort", &file, "--permissive", "--in-place"]);
		expectStatus(&refused, 3);
		assert!(refused.stderr.contains("--allow-loss"), "{}", refused.stderr);
		assert_eq!(scratch.read(name), text);

		expectStatus(&zettel(scratch.path(), &["sort", &file, "--permissive", "-o", "other.bib"]), 0);
		expectStatus(&zettel(scratch.path(), &["convert", &file, "--permissive", "--in-place"]), 0);
		scratch.write(name, text);
		expectStatus(&zettel(scratch.path(), &["sort", &file, "--permissive", "--in-place", "--allow-loss", "bibtex.syntax,model.duplicateField"]), 0);
	}
}
