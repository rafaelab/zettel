//! Conversion, formatting, standard streams, and the protection of inputs.

mod common;

use common::{Scratch, expectStatus, sampleLibrary, runZettel, runZettelWithStdin};


// --------------------------------------------------------------------------------------------- //
//                                  formats and standard streams                                 //
// --------------------------------------------------------------------------------------------- //


#[test]
fn convertBibtexToJsonOnStandardOutput() {
	let dir = Scratch::new("json-stdout");
	let input = dir.write("refs.bib", sampleLibrary);
	let run = runZettel(dir.getPath(), &["convert", &input, "--to", "json"]);
	expectStatus(&run, 0);
	assert!(run.stdout.contains("\"schemaVersion\": 1"), "{}", run.stdout);
	assert!(run.stdout.contains("\"key\": \"doe2024\""), "{}", run.stdout);
	assert!(run.stderr.is_empty(), "{}", run.stderr);
}


#[test]
fn outputFileTakesItsFormatFromTheExtension() {
	let dir = Scratch::new("yaml-extension");
	let input = dir.write("refs.bib", sampleLibrary);
	let run = runZettel(dir.getPath(), &["convert", &input, "-o", "out.yml"]);
	expectStatus(&run, 0);
	assert!(run.stdout.is_empty(), "{}", run.stdout);
	assert!(dir.read("out.yml").starts_with("schemaVersion: 1"));
	assert_eq!(dir.listNames(), ["out.yml", "refs.bib"], "no temporary file is left");
}


#[test]
fn standardInputNeedsAFormat() {
	let dir = Scratch::new("stdin-format");
	let run = runZettelWithStdin(dir.getPath(), &["convert", "-", "--to", "json"], sampleLibrary);
	expectStatus(&run, 2);
	assert!(run.stderr.contains("cannot tell the format of standard input"), "{}", run.stderr);
}


#[test]
fn standardInputIsReadWithFrom() {
	let dir = Scratch::new("stdin-from");
	let run = runZettelWithStdin(dir.getPath(), &["convert", "-", "--from", "bib", "--to", "yaml"], sampleLibrary);
	expectStatus(&run, 0);
	assert!(run.stdout.starts_with("schemaVersion: 1"), "{}", run.stdout);
}


#[test]
fn unknownOutputExtensionNeedsTo() {
	let dir = Scratch::new("unknown-extension");
	let input = dir.write("refs.bib", sampleLibrary);
	let run = runZettel(dir.getPath(), &["convert", &input, "-o", "out.txt"]);
	expectStatus(&run, 2);
	assert!(! dir.hasFile("out.txt"));
}


#[test]
fn accentsInBibtexOutputFollowTheInputUnlessChosen() {
	let dir = Scratch::new("accents");
	let spelt = dir.write("spelt.bib", "@misc{a, title = {K\\\"orper $\\alpha$}}\n");
	let typed = dir.write("typed.bib", "@misc{a, title = {Körper $\\alpha$}}\n");
	let json = dir.write("refs.json", "[{\"key\": \"a\", \"type\": \"misc\", \"fields\": {\"title\": \"Körper á ç $\\\\alpha$\"}}]");
	let cases: [(&[&str], &str); 7] = [
		(&["convert", &spelt], "K{\\\"o}rper $\\alpha$"),
		(&["convert", &spelt, "--utf8"], "Körper $\\alpha$"),
		(&["convert", &typed], "Körper $\\alpha$"),
		(&["convert", &typed, "--tex-accents"], "K{\\\"o}rper $\\alpha$"),
		(&["convert", &json, "--to", "bib"], "K{\\\"o}rper {\\'a} {\\c{c}} $\\alpha$"),
		(&["convert", &spelt, "--to", "json"], "Körper $\\\\alpha$"),
		(&["convert", &spelt, "--to", "yaml"], "Körper $\\\\alpha$"),
	];
	for (arguments, expected) in cases {
		let run = runZettel(dir.getPath(), arguments);
		expectStatus(&run, 0);
		assert!(run.stdout.contains(expected), "{arguments:?}: {}", run.stdout);
	}
	let run = runZettel(dir.getPath(), &["convert", &spelt, "--utf8", "--tex-accents"]);
	expectStatus(&run, 2);
}


#[test]
fn unknownFormatNameIsAUsageError() {
	let dir = Scratch::new("unknown-format");
	let input = dir.write("refs.bib", sampleLibrary);
	let run = runZettel(dir.getPath(), &["convert", &input, "--to", "xml"]);
	expectStatus(&run, 2);
}


// --------------------------------------------------------------------------------------------- //
//                                      protection of inputs                                     //
// --------------------------------------------------------------------------------------------- //


#[test]
fn anInputIsNeverOverwrittenWithoutInPlace() {
	let dir = Scratch::new("refuse-overwrite");
	let input = dir.write("refs.bib", sampleLibrary);
	let run = runZettel(dir.getPath(), &["convert", &input, "-o", &input, "--to", "bib"]);
	expectStatus(&run, 2);
	assert!(run.stderr.contains("refusing to overwrite the input"), "{}", run.stderr);
	assert_eq!(dir.read("refs.bib"), sampleLibrary);
}


#[test]
fn formatInPlaceReplacesTheInputWithItsCanonicalForm() {
	let dir = Scratch::new("in-place");
	let messy = "@article{doe2024,title={A},year={2024}}\n";
	dir.write("messy.bib", messy);
	dir.write("copy.bib", messy);
	let canonical = runZettel(dir.getPath(), &["convert", "copy.bib"]);
	expectStatus(&canonical, 0);

	let run = runZettel(dir.getPath(), &["format", "messy.bib", "--in-place"]);
	expectStatus(&run, 0);
	assert_eq!(dir.read("messy.bib"), canonical.stdout);
	assert_ne!(dir.read("messy.bib"), messy);
}


#[test]
fn inPlaceKeepsTheInputFormat() {
	let dir = Scratch::new("in-place-format");
	let input = dir.write("refs.bib", sampleLibrary);
	let run = runZettel(dir.getPath(), &["convert", &input, "--to", "json", "--in-place"]);
	expectStatus(&run, 2);
	assert_eq!(dir.read("refs.bib"), sampleLibrary);
}


#[test]
fn inPlaceIsRefusedForStandardInput() {
	let dir = Scratch::new("in-place-stdin");
	let run = runZettelWithStdin(dir.getPath(), &["convert", "-", "--from", "bib", "--in-place"], sampleLibrary);
	expectStatus(&run, 2);
}


// --------------------------------------------------------------------------------------------- //
//                                    failures and diagnostics                                   //
// --------------------------------------------------------------------------------------------- //


#[test]
fn nonUtf8InputIsRejectedAndNothingIsWritten() {
	let dir = Scratch::new("not-utf8");
	let input = dir.writeBytes("latin1.bib", b"@article{x, title = {caf\xe9}}\n");
	let run = runZettel(dir.getPath(), &["validate", &input]);
	expectStatus(&run, 1);
	assert!(run.stderr.contains("error[cli.notUtf8]"), "{}", run.stderr);

	let run = runZettel(dir.getPath(), &["convert", &input, "-o", "out.json"]);
	expectStatus(&run, 1);
	assert!(! dir.hasFile("out.json"));
}


#[test]
fn aMissingInputIsAnInputFailure() {
	let dir = Scratch::new("missing-input");
	let run = runZettel(dir.getPath(), &["convert", "absent.bib", "--to", "json"]);
	expectStatus(&run, 4);
	assert!(run.stderr.contains("cannot read absent.bib"), "{}", run.stderr);
}


#[test]
fn aBlockedConversionExits3AndWritesNothing() {
	let dir = Scratch::new("blocked");
	let input = dir.write("ext.json", r#"{"schemaVersion":1,"entries":[{"key":"a","type":"article","fields":{"title":"T"},"extensions":{"zettel.provenance":{"x":1}}}]}"#);
	let run = runZettel(dir.getPath(), &["convert", &input, "--to", "bib", "-o", "ext.bib"]);
	expectStatus(&run, 3);
	assert!(run.stderr.contains("convert.lossExtensions"), "{}", run.stderr);
	assert!(! dir.hasFile("ext.bib"));

	let run = runZettel(dir.getPath(), &["convert", &input, "--to", "bib", "-o", "ext.bib", "--allow-loss", "convert.lossExtensions"]);
	expectStatus(&run, 0);
	assert!(dir.hasFile("ext.bib"));
}


#[test]
fn diagnosticsGoToStandardErrorAndResultsToStandardOutput() {
	let dir = Scratch::new("streams");
	let input = dir.write("refs.bib", "@article{a, title = {T}}\n");
	let run = runZettel(dir.getPath(), &["validate", &input]);
	expectStatus(&run, 0);
	assert!(run.stdout.contains("\"valid\": true"), "{}", run.stdout);
	assert!(! run.stdout.contains("validate."), "{}", run.stdout);
	assert!(run.stderr.contains("warning[validate.missingField]"), "{}", run.stderr);
}


#[test]
fn jsonDiagnosticsAreOneObjectOnStandardError() {
	let dir = Scratch::new("json-diagnostics");
	let input = dir.write("refs.bib", "@article{a, title = {T}}\n");
	let run = runZettel(dir.getPath(), &["--diagnostics", "json", "validate", &input]);
	expectStatus(&run, 0);
	assert!(run.stderr.starts_with("{\"protocolVersion\":1,\"diagnostics\":["), "{}", run.stderr);
	assert!(run.stderr.contains("\"code\":\"validate.missingField\""), "{}", run.stderr);
}


#[test]
fn helpAndVersionSucceedAndNoArgumentsIsAUsageError() {
	let dir = Scratch::new("help");
	let run = runZettel(dir.getPath(), &["--help"]);
	expectStatus(&run, 0);
	assert!(run.stdout.contains("Exit status:"), "{}", run.stdout);

	let run = runZettel(dir.getPath(), &["--version"]);
	expectStatus(&run, 0);
	assert!(run.stdout.contains(env!("CARGO_PKG_VERSION")), "{}", run.stdout);

	let run = runZettel(dir.getPath(), &[]);
	expectStatus(&run, 2);
}


// --------------------------------------------------------------------------------------------- //
