//! What the command line must never overwrite or lose.

mod common;

use common::{Scratch, expectStatus, runZettel};


// --------------------------------------------------------------------------------------------- //
//                                         shared inputs                                         //
// --------------------------------------------------------------------------------------------- //


const twiceInput: &str = "@misc{a, title = {One}}\n@misc{a, title = {Two}}\n";
const legacyInput: &str = r#"[{"key": "b", "type": "misc", "fields": {"title": "B"}},
{"key": "a", "type": "misc", "fields": {"title": "A"}}]"#;


// --------------------------------------------------------------------------------------------- //
//                                      overwriting and loss                                     //
// --------------------------------------------------------------------------------------------- //


#[test]
fn aRemovedFileThatCannotBeWrittenStopsTheOutput() {
	let dir = Scratch::new("removed-first");
	let input = dir.write("in.bib", twiceInput);
	let args = ["merge", &input, "--policy", "keep-first", "--in-place", "--removed", "no/r.json"];
	expectStatus(&runZettel(dir.getPath(), &args), 4);
	assert_eq!(dir.read("in.bib"), twiceInput);
}


#[test]
fn removedMayNotNameTheOutputOrAnInput() {
	let dir = Scratch::new("removed-routes");
	dir.write("in.bib", twiceInput);
	let absolute = dir.getPath().join("out.bib").display().to_string();
	#[cfg(unix)]
	std::os::unix::fs::symlink("out.bib", dir.getPath().join("link")).unwrap();
	let mut routes = vec!["./out.bib", &absolute, "OUT.bib", "./in.bib"];
	if cfg!(unix) {
		routes.push("link");
	}
	if dir.hasFile("IN.bib") {
		routes.push("IN.bib");
	}
	for removed in routes {
		let args = ["merge", "in.bib", "--policy", "keep-first", "-o", "out.bib", "--removed", removed];
		expectStatus(&runZettel(dir.getPath(), &args), 2);
		assert!(! dir.hasFile("out.bib"), "{removed}");
		assert_eq!(dir.read("in.bib"), twiceInput, "{removed}");
	}
}


#[test]
fn aRemovedDashIsStandardOutput() {
	let dir = Scratch::new("removed-dash");
	dir.write("in.bib", twiceInput);
	let args = ["merge", "in.bib", "--policy", "keep-first", "-o", "out.bib", "--removed", "-"];
	let run = runZettel(dir.getPath(), &args);
	expectStatus(&run, 0);
	assert!(run.stdout.contains("Two"), "{}", run.stdout);
	assert!(! dir.hasFile("-"));
	let args = ["merge", "in.bib", "--policy", "keep-first", "--removed", "-"];
	expectStatus(&runZettel(dir.getPath(), &args), 2);
}


#[test]
fn inPlaceKeepsTheLayoutUnlessAProfileIsGiven() {
	let dir = Scratch::new("in-place-profile");
	for (name, text) in [("l.json", legacyInput), ("l.yaml", "- key: a\n  type: misc\n  fields: {}\n")] {
		dir.write(name, text);
		expectStatus(&runZettel(dir.getPath(), &["sort", name, "--in-place"]), 0);
		assert!(! dir.read(name).contains("schemaVersion"), "{}", dir.read(name));
		let args = ["sort", name, "--in-place", "--profile", "version1"];
		expectStatus(&runZettel(dir.getPath(), &args), 0);
		assert!(dir.read(name).contains("schemaVersion"));
		expectStatus(&runZettel(dir.getPath(), &["sort", name, "--in-place"]), 0);
		assert!(dir.read(name).contains("schemaVersion"));
	}
}


#[test]
fn selectionsCannotReplaceTheirInput() {
	let dir = Scratch::new("selections");
	dir.write("in.bib", twiceInput);
	dir.write("in.bbl", "\\bibitem{a}\n");
	for args in [&["search", "in.bib", "One", "--in-place"][..], &["get", "in.bib", "--position", "0", "--in-place"], &["cited", "in.bbl", "in.bib", "--in-place"]] {
		expectStatus(&runZettel(dir.getPath(), args), 2);
		assert_eq!(dir.read("in.bib"), twiceInput);
	}
}


// --------------------------------------------------------------------------------------------- //
//                                     libraries and formats                                     //
// --------------------------------------------------------------------------------------------- //


#[test]
fn bibdataMayGiveTheExtension() {
	let dir = Scratch::new("bibdata-extension");
	dir.write("refs.bib", "@misc{a, title = {One}}\n");
	dir.write("m.aux", "\\citation{a}\n\\bibdata{refs.bib}\n");
	expectStatus(&runZettel(dir.getPath(), &["bbl", "m.aux"]), 0);
	assert!(dir.read("m.bbl").contains("One"));
}


#[test]
fn aJsonlFileHoldingOneDocumentIsJson() {
	let dir = Scratch::new("jsonl");
	dir.write("one.jsonl", legacyInput);
	let run = runZettel(dir.getPath(), &["convert", "one.jsonl", "--to", "bib"]);
	expectStatus(&run, 0);
	assert!(run.stdout.contains("@misc{a"), "{}", run.stdout);
	dir.write("two.jsonl", "{}\n{}\n");
	let run = runZettel(dir.getPath(), &["convert", "two.jsonl", "--to", "bib"]);
	expectStatus(&run, 1);
	assert!(run.stderr.contains("two.jsonl:2:1: error[schema.missingMember]"), "{}", run.stderr);
	dir.write("cut.jsonl", "{\"key\":\"a\",\"type\":\"misc\",\"fields\":{}}\n{\"key\":\n");
	let run = runZettel(dir.getPath(), &["convert", "cut.jsonl", "--to", "bib"]);
	expectStatus(&run, 1);
	assert!(run.stderr.contains("cut.jsonl:2:"), "{}", run.stderr);
	assert!(run.stderr.contains("json.syntax"), "{}", run.stderr);
}


#[test]
fn jsonlHoldsOneEntryPerLine() {
	let dir = Scratch::new("jsonl-lines");
	dir.write("in.bib", "@article{b, author = {Ada {van} Roe and others}, title = {B}}\n@misc{a, title = {A}}\n");
	expectStatus(&runZettel(dir.getPath(), &["convert", "in.bib", "-o", "out.jsonl"]), 0);
	let written = dir.read("out.jsonl");
	let lines: Vec<&str> = written.lines().collect();
	assert_eq!(lines.len(), 2, "{written}");
	assert!(lines.iter().all(|line| line.starts_with("{\"key\":") && line.ends_with('}')), "{written}");
	let run = runZettel(dir.getPath(), &["convert", "out.jsonl", "--to", "bib"]);
	expectStatus(&run, 0);
	assert!(run.stdout.contains("and others"), "{}", run.stdout);
	expectStatus(&runZettel(dir.getPath(), &["sort", "out.jsonl", "--in-place"]), 0);
	let sorted = dir.read("out.jsonl");
	assert_eq!(sorted.lines().collect::<Vec<_>>(), [lines[1], lines[0]]);
}


#[test]
fn jsonlKeepsTheZettelJlShapeInPlace() {
	let dir = Scratch::new("jsonl-legacy");
	dir.write("l.jsonl", "{\"key\":\"b\",\"type\":\"misc\",\"fields\":{\"author\":[\"Roe, Ada\"]}}\n\n{\"key\":\"a\",\"type\":\"misc\",\"fields\":{}}\n");
	expectStatus(&runZettel(dir.getPath(), &["sort", "l.jsonl", "--in-place"]), 0);
	let written = dir.read("l.jsonl");
	assert_eq!(written.lines().count(), 2, "{written}");
	assert!(written.contains("[\"Roe, Ada\"]"), "{written}");
}


#[test]
fn jsonlRefusesWhatALineCannotHold() {
	let dir = Scratch::new("jsonl-loss");
	dir.write("in.bib", "@string{j = {Journal}}\n@preamble{{x}}\n@misc{a, journal = j}\n");
	let run = runZettel(dir.getPath(), &["convert", "in.bib", "-o", "out.jsonl"]);
	expectStatus(&run, 3);
	assert!(run.stderr.contains("convert.lossPreambles"), "{}", run.stderr);
	assert!(! dir.hasFile("out.jsonl"));
	let args = ["convert", "in.bib", "-o", "out.jsonl", "--allow-loss", "convert.lossMacros,convert.lossPreambles"];
	expectStatus(&runZettel(dir.getPath(), &args), 0);
	assert!(dir.read("out.jsonl").contains("Journal"));
}


// --------------------------------------------------------------------------------------------- //
//                                        partial reading                                        //
// --------------------------------------------------------------------------------------------- //


#[test]
fn inPlaceKeepsAFileThatWasNotReadWhole() {
	let scratch = Scratch::new("inPlaceSkipped");
	for (name, text) in [("syntax.bib", "@misc{p, title={A}}\n@misc{q, title=\"unterminated}\n@misc{r, title={R}}\n"), ("repeated.bib", "@misc{a, t={x}, t={y}}\n")] {
		let file = scratch.write(name, text);
		let refused = runZettel(scratch.getPath(), &["sort", &file, "--permissive", "--in-place"]);
		expectStatus(&refused, 3);
		assert!(refused.stderr.contains("--allow-loss"), "{}", refused.stderr);
		assert_eq!(scratch.read(name), text);

		expectStatus(&runZettel(scratch.getPath(), &["sort", &file, "--permissive", "-o", "other.bib"]), 0);
		// Reformatting keeps the text that cannot be read, but not a repeated field.
		let status = if name == "syntax.bib" { 0 } else { 3 };
		expectStatus(&runZettel(scratch.getPath(), &["convert", &file, "--permissive", "--in-place"]), status);
		scratch.write(name, text);
		expectStatus(&runZettel(scratch.getPath(), &["sort", &file, "--permissive", "--in-place", "--allow-loss", "bibtex.syntax,model.duplicateField"]), 0);
	}
}


#[test]
fn inPlaceKeepsYamlComments() {
	let scratch = Scratch::new("inPlaceYamlComments");
	let text = "# checked by me\n- key: b\n  type: misc\n  fields: {title: B} # see a\n- key: a\n  type: misc\n  fields: {title: \"# not a comment\"}\n";
	let file = scratch.write("lib.yaml", text);
	let refused = runZettel(scratch.getPath(), &["sort", &file, "--in-place"]);
	expectStatus(&refused, 3);
	assert!(refused.stderr.contains("the 2 comments are not kept"), "{}", refused.stderr);
	assert_eq!(scratch.read("lib.yaml"), text);
	let run = runZettel(scratch.getPath(), &["sort", &file, "-o", "other.yaml"]);
	expectStatus(&run, 0);
	assert!(run.stderr.contains("info[yaml.lossComment]"), "{}", run.stderr);
	expectStatus(&runZettel(scratch.getPath(), &["sort", &file, "--in-place", "--allow-loss", "yaml.lossComment"]), 0);
	assert!(scratch.read("lib.yaml").contains("# not a comment"));
}


#[test]
fn inPlaceKeepsTextBetweenEntries() {
	let scratch = Scratch::new("inPlaceFreeText");
	let text = "% checked by me\n@misc{b, title={B}}\n@misc{a, title={A}}\n";
	let file = scratch.write("lib.bib", text);
	expectStatus(&runZettel(scratch.getPath(), &["normalise", &file, "--field-order", "--in-place"]), 3);
	assert_eq!(scratch.read("lib.bib"), text);
	expectStatus(&runZettel(scratch.getPath(), &["sort", &file, "--in-place", "--allow-loss", "bibtex.lossFreeText"]), 0);
}


// --------------------------------------------------------------------------------------------- //
