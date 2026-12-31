//! The bibliographic operations: validation, selection, sorting, merging and keys.

mod common;

use common::{Scratch, expectStatus, sampleLibrary, runZettel};


// --------------------------------------------------------------------------------------------- //
//                                         shared inputs                                         //
// --------------------------------------------------------------------------------------------- //


const duplicateKeys: &str = "\
@article{a, title = {One}, year = {2001}}
@article{a, title = {Two}, year = {2002}}
";


// --------------------------------------------------------------------------------------------- //
//                                           validation                                          //
// --------------------------------------------------------------------------------------------- //


#[test]
fn validateReportsValidityOnStandardOutput() {
	let dir = Scratch::new("validate-ok");
	let input = dir.write("refs.bib", sampleLibrary);
	let run = runZettel(dir.getPath(), &["validate", &input]);
	expectStatus(&run, 0);
	assert!(run.stdout.contains("\"valid\": true"), "{}", run.stdout);
}


#[test]
fn validateOfAnInvalidLibraryExits1() {
	let dir = Scratch::new("validate-invalid");
	let input = dir.write("dup.bib", duplicateKeys);
	let run = runZettel(dir.getPath(), &["validate", &input]);
	expectStatus(&run, 1);
	assert!(run.stdout.contains("\"valid\": false"), "{}", run.stdout);
	assert!(run.stderr.contains("error[model.duplicateKey]"), "{}", run.stderr);
}


// --------------------------------------------------------------------------------------------- //
//                                     selection and sorting                                     //
// --------------------------------------------------------------------------------------------- //


#[test]
fn getSelectsByKeyAndByPosition() {
	let dir = Scratch::new("get");
	let input = dir.write("refs.bib", sampleLibrary);

	let run = runZettel(dir.getPath(), &["get", &input, "--key", "doe2024"]);
	expectStatus(&run, 0);
	assert!(run.stdout.contains("@article{doe2024"), "{}", run.stdout);
	assert!(! run.stdout.contains("smith2020a"), "{}", run.stdout);

	let run = runZettel(dir.getPath(), &["get", &input, "--position", "1"]);
	expectStatus(&run, 0);
	assert!(run.stdout.contains("@book{smith2020a"), "{}", run.stdout);
}


#[test]
fn getNeedsExactlyOneSelector() {
	let dir = Scratch::new("get-selector");
	let input = dir.write("refs.bib", sampleLibrary);
	expectStatus(&runZettel(dir.getPath(), &["get", &input]), 2);
	let both = runZettel(dir.getPath(), &["get", &input, "--key", "a", "--position", "0"]);
	expectStatus(&both, 2);
}


#[test]
fn getOfAnAbsentKeyExits1() {
	let dir = Scratch::new("get-absent");
	let input = dir.write("refs.bib", sampleLibrary);
	let run = runZettel(dir.getPath(), &["get", &input, "--key", "nobody"]);
	expectStatus(&run, 1);
	assert!(run.stdout.is_empty(), "{}", run.stdout);
}


#[test]
fn searchMatchesTermsAndFields() {
	let dir = Scratch::new("search");
	let input = dir.write("refs.bib", sampleLibrary);

	let run = runZettel(dir.getPath(), &["search", &input, "Smith"]);
	expectStatus(&run, 0);
	assert!(run.stdout.contains("@book{smith2020a"), "{}", run.stdout);
	assert!(! run.stdout.contains("doe2024"), "{}", run.stdout);

	let run = runZettel(dir.getPath(), &["search", &input, "--field", "journal=Testing"]);
	expectStatus(&run, 0);
	assert!(run.stdout.contains("@article{doe2024"), "{}", run.stdout);
	assert!(! run.stdout.contains("smith2020a"), "{}", run.stdout);
}


#[test]
fn searchWithoutTermsIsAUsageError() {
	let dir = Scratch::new("search-empty");
	let input = dir.write("refs.bib", sampleLibrary);
	expectStatus(&runZettel(dir.getPath(), &["search", &input]), 2);
	let malformed = runZettel(dir.getPath(), &["search", &input, "--field", "journal"]);
	expectStatus(&malformed, 2);
}


#[test]
fn sortOrdersByYearAndReverses() {
	let dir = Scratch::new("sort");
	let input = dir.write("refs.bib", sampleLibrary);
	let run = runZettel(dir.getPath(), &["sort", &input, "--by", "year", "--descending"]);
	expectStatus(&run, 0);
	let first = run.stdout.find("doe2024").expect("doe2024 is written");
	let second = run.stdout.find("smith2020a").expect("smith2020a is written");
	assert!(first < second, "2024 comes before 2020 in descending order: {}", run.stdout);
}


// --------------------------------------------------------------------------------------------- //
//                                            merging                                            //
// --------------------------------------------------------------------------------------------- //


#[test]
fn mergeWithErrorPolicyFailsAndWritesNothing() {
	let dir = Scratch::new("merge-error");
	let first = dir.write("first.bib", sampleLibrary);
	let second = dir.write("second.bib", "@article{doe2024, title = {Other}, year = {2025}}\n");
	let run = runZettel(dir.getPath(), &["merge", &first, &second, "--policy", "error", "-o", "merged.bib"]);
	expectStatus(&run, 1);
	assert!(run.stderr.contains("merge.conflict"), "{}", run.stderr);
	assert!(! dir.hasFile("merged.bib"));
}


#[test]
fn mergeRequiresAPolicy() {
	let dir = Scratch::new("merge-policy");
	let first = dir.write("first.bib", sampleLibrary);
	let run = runZettel(dir.getPath(), &["merge", &first, &first]);
	expectStatus(&run, 2);
}


#[test]
fn mergeKeepFirstWritesTheRemovedEntries() {
	let dir = Scratch::new("merge-removed");
	let first = dir.write("first.bib", sampleLibrary);
	let second = dir.write("second.bib", "@article{doe2024, title = {Other}, year = {2025}}\n");
	let run = runZettel(dir.getPath(), &["merge", &first, &second, "--policy", "keep-first", "-o", "merged.bib", "--removed", "removed.json"]);
	expectStatus(&run, 0);
	assert_eq!(dir.read("merged.bib").matches("@").count(), 2);
	let removed = dir.read("removed.json");
	assert!(removed.contains("\"Other\""), "{removed}");
}


#[test]
fn mergeRenameReportsTheNewKeys() {
	let dir = Scratch::new("merge-rename");
	let first = dir.write("first.bib", sampleLibrary);
	let second = dir.write("second.bib", "@article{doe2024, title = {Other}, year = {2025}}\n");
	let run = runZettel(dir.getPath(), &["merge", &first, &second, "--policy", "rename", "-o", "merged.bib"]);
	expectStatus(&run, 0);
	assert!(run.stdout.is_empty(), "{}", run.stdout);
	assert!(dir.read("merged.bib").contains("@article{doe2024_2"));
	assert!(run.stderr.contains("citations to \"doe2024\" should now use \"doe2024_2\""), "{}", run.stderr);
}


// --------------------------------------------------------------------------------------------- //
//                                           duplicates                                          //
// --------------------------------------------------------------------------------------------- //


#[test]
fn duplicatesReportsGroupsAsJsonAndChangesNothing() {
	let dir = Scratch::new("duplicates");
	let input = dir.write(
		"dup.bib",
		"@article{a1, title = {Same}, year = {2001}, doi = {10.1/x}}\n\
         @article{a2, title = {Same}, year = {2001}, doi = {10.1/x}}\n\
         @article{b1, title = {Unique}, year = {1999}}\n",
	);
	let before = dir.read("dup.bib");
	let run = runZettel(dir.getPath(), &["duplicates", &input]);
	expectStatus(&run, 0);
	assert!(run.stdout.contains("\"groups\""), "{}", run.stdout);
	assert!(run.stdout.contains("\"identical\""), "{}", run.stdout);
	assert_eq!(dir.read("dup.bib"), before);
}


#[test]
fn duplicatesThresholdOutsideZeroToOneIsAUsageError() {
	let dir = Scratch::new("duplicates-threshold");
	let input = dir.write("refs.bib", sampleLibrary);
	let run = runZettel(dir.getPath(), &["duplicates", &input, "--threshold", "2"]);
	expectStatus(&run, 2);
	assert!(run.stderr.contains("request.invalid"), "{}", run.stderr);
}


#[test]
fn deduplicateWritesTheResultToTheOutput() {
	let dir = Scratch::new("deduplicate");
	let input = dir.write(
		"dup.bib",
		"@article{a1, title = {Same}, year = {2001}, doi = {10.1/x}}\n\
         @article{a2, title = {Same}, year = {2001}, doi = {10.1/x}}\n",
	);
	let run = runZettel(dir.getPath(), &["deduplicate", &input, "--policy", "keep-first", "-o", "unique.bib"]);
	expectStatus(&run, 0);
	let written = dir.read("unique.bib");
	assert!(written.contains("@article{a1"), "{written}");
	assert!(! written.contains("a2"), "{written}");
}


// --------------------------------------------------------------------------------------------- //
//                                     keys and normalisation                                    //
// --------------------------------------------------------------------------------------------- //


#[test]
fn keysGeneratesKeysForEntriesWithoutAGeneratedKey() {
	let dir = Scratch::new("keys");
	let input = dir.write("refs.bib", "@article{x, author = {Doe, Jane}, title = {T}, year = {2024}}\n");
	let run = runZettel(dir.getPath(), &["keys", &input]);
	expectStatus(&run, 0);
	assert!(run.stdout.contains("@article{doe2024a"), "{}", run.stdout);
	assert!(run.stderr.contains("citations to \"x\" should now use \"doe2024a\""), "{}", run.stderr);
}


#[test]
fn normaliseWithNumericMonthsRuns() {
	let dir = Scratch::new("normalise");
	let input = dir.write("refs.bib", "@article{a, title = {T}, month = {January}, year = {2001}}\n");
	let run = runZettel(dir.getPath(), &["normalise", &input, "--months", "number"]);
	expectStatus(&run, 0);
	assert!(run.stdout.contains("month = {01}"), "{}", run.stdout);
}


// --------------------------------------------------------------------------------------------- //
