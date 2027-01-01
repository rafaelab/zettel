//! Tests of [`execute`], through requests in their JSON form.

use serde_json::{Value, json};

use super::*;


// --------------------------------------------------------------------------------------------- //
//                                            helpers                                            //
// --------------------------------------------------------------------------------------------- //


/// Runs a request with BibTeX inputs and BibTeX output.
fn run(operation: &str, options: Value, inputs: &[&str]) -> Result<Response, Failure> {
	let inputs: Vec<Value> = inputs.iter().map(|data| json!({"format": "bibtex", "data": data})).collect();
	let request = json!({
		"protocolVersion": 1,
		"operation": operation,
		"options": options,
		"inputs": inputs,
	});
	return execute(&Request::parseJson(request.to_string().as_bytes())?);
}


fn runForOutput(operation: &str, options: Value, inputs: &[&str]) -> Bibliography {
	let response = run(operation, options, inputs).unwrap();
	return readBack(&response.output.unwrap());
}


fn readBack(text: &str) -> Bibliography {
	return parse(text.as_bytes(), Format::Bibtex, &ParseOptions::default()).unwrap().value;
}


fn getKeys(bibliography: &Bibliography) -> Vec<&str> {
	return bibliography.getEntries().iter().map(|e| e.getKey().getStr()).collect();
}


fn getField(bibliography: &Bibliography, i: usize, name: &str) -> String {
	let value = bibliography.getEntries()[i].get(name).unwrap();
	return bibliography.resolve(value).unwrap();
}


fn getCodes(diagnostics: &[Diagnostic]) -> Vec<&str> {
	return diagnostics.iter().map(Diagnostic::getCode).collect();
}


// --------------------------------------------------------------------------------------------- //
//                                            requests                                           //
// --------------------------------------------------------------------------------------------- //


#[test]
fn requestsRoundTripAndRejectUnknownMembers() {
	let request = Request::new(Operation::Sort(SortOptions::default()), vec![Input { format: FormatName::Bibtex, data: "@misc{a,}".into() }]);
	let written = serde_json::to_vec(&request).unwrap();
	assert_eq!(Request::parseJson(&written).unwrap(), request);

	let bare = br#"{"protocolVersion":1,"operation":"parse","inputs":[]}"#;
	let parsed = Request::parseJson(bare).unwrap();
	assert_eq!(parsed.operation, Operation::Parse(NoOptions {}));
	assert_eq!(getCodes(&execute(&parsed).unwrap_err().diagnostics), ["request.inputCount"]);
	for bad in [r#"{"protocolVersion":1,"operation":"sort","inputs":[],"optons":{}}"#, r#"{"protocolVersion":1,"operation":"sort","inputs":[],"options":{"bye":[]}}"#, r#"{"protocolVersion":1,"operation":"merge","inputs":[]}"#, r#"{"protocolVersion":1,"operation":"explode","inputs":[]}"#] {
		let failed = Request::parseJson(bad.as_bytes()).unwrap_err();
		assert_eq!(getCodes(&failed.diagnostics), ["request.invalid"], "{bad}");
	}
}

#[test]
fn parseWritesJsonAndKeepsEveryEntry() {
	let response = run("parse", json!({}), &["@misc{a, x = 1}\n@misc{a, x = 2}"]).unwrap();
	let document: Value = serde_json::from_str(&response.output.clone().unwrap()).unwrap();
	assert_eq!(document["entries"].as_array().unwrap().len(), 2);
	assert_eq!(getCodes(&response.diagnostics), ["model.duplicateKey"]);
	let written: Value = serde_json::from_slice(&response.encodeJson()).unwrap();
	assert_eq!(written["diagnostics"][0]["severity"], "warning");
}

#[test]
fn lossesBlockUnlessAllowed() {
	let request = |output: Value| {
		let data = r#"{"schemaVersion":1,"entries":[],"extensions":{"x":1}}"#;
		let request = json!({
			"protocolVersion": 1,
			"operation": "render",
			"inputs": [{"format": "json", "data": data}],
			"output": output,
		});
		return execute(&Request::parseJson(request.to_string().as_bytes()).unwrap());
	};
	let failed = request(json!({"format": "bibtex"})).unwrap_err();
	assert_eq!(getCodes(&failed.diagnostics), ["convert.lossExtensions"]);
	assert!(request(json!({"format": "bibtex", "allowLoss": "all"})).is_ok());
	assert!(request(json!({})).is_err());
	let written: Value = serde_json::from_slice(&encodeFailure(&failed)).unwrap();
	assert_eq!(written["diagnostics"][0]["code"], "convert.lossExtensions");
}

#[test]
fn renderOfBibtexKeepsFreeText() {
	let text = "% checked by me\n@misc{a, title = {T}}\n\nremark\n@comment{c}\n";
	let request = |format: &str| {
		let request = json!({
			"protocolVersion": 1,
			"operation": "render",
			"inputs": [{"format": "bibtex", "data": text}],
			"output": {"format": format},
		});
		return execute(&Request::parseJson(request.to_string().as_bytes()).unwrap()).unwrap();
	};
	let response = request("bibtex");
	assert_eq!(response.output.unwrap(), "% checked by me\n@misc{a,\n\ttitle = {T}\n}\n\nremark\n@comment{c}\n");
	assert!(response.diagnostics.is_empty());
	assert!(getCodes(&request("json").diagnostics).contains(&"bibtex.lossFreeText"));
}


// --------------------------------------------------------------------------------------------- //
//                                            merging                                            //
// --------------------------------------------------------------------------------------------- //


#[test]
fn mergeRequiresAPolicyToDropAnything() {
	let first = "@misc{a, title = {One}}\n@misc{b, title = {Same}}";
	let second = "@misc{A, title = {Two}, note = {n}}\n@misc{b, title = {Same}}";
	let failed = run("merge", json!({"policy": "error"}), &[first, second]).unwrap_err();
	assert_eq!(getCodes(&failed.diagnostics), ["merge.conflict"]);

	let response = run("merge", json!({"policy": "keepFirst"}), &[first, second]).unwrap();
	assert_eq!(getKeys(&readBack(response.output.as_ref().unwrap())), ["a", "b"]);
	assert!(response.report.removed.unwrap().contains("Two"));

	let merged = runForOutput("merge", json!({"policy": "keepLast"}), &[first, second]);
	// The entry that is kept stays where it stood; the two `b` are one.
	assert_eq!(getKeys(&merged), ["b", "A"]);

	let merged = runForOutput("merge", json!({"policy": "rename"}), &[first, second]);
	assert_eq!(getKeys(&merged), ["a", "b", "A_2"]);

	let failed = run("merge", json!({"policy": "combine"}), &[first, second]).unwrap_err();
	assert!(getCodes(&failed.diagnostics).contains(&"combine.conflict"));
	let options = json!({"policy": "combine", "prefer": "last"});
	let merged = runForOutput("merge", options, &[first, second]);
	assert_eq!(getField(&merged, 0, "title"), "Two");
	assert_eq!(getField(&merged, 0, "note"), "n");
}

#[test]
fn mergeRenamesKeysAndTheReferencesToThem() {
	let first = "@misc{smith2024a, title = {One}}";
	let second = "@misc{c, crossref = {smith2024a}}\n@misc{smith2024a, title = {Two}}";
	let response = run("merge", json!({"policy": "rename"}), &[first, second]).unwrap();
	let merged = readBack(response.output.as_ref().unwrap());
	assert_eq!(getKeys(&merged), ["smith2024a", "c", "smith2024b"]);
	assert_eq!(getField(&merged, 1, "crossref"), "smith2024b");
	assert_eq!(response.report.renamed[0].to, "smith2024b");
}

#[test]
fn mergeKeepsTheMeaningOfMacros() {
	let first = "@string{j = \"First\"}\n@misc{a, journal = j}";
	let second = "@string{j = \"Second\"}\n@misc{b, journal = j}";
	let third = "@misc{c, month = jan # \"~1\"}";
	let fourth = "@string{jan = \"Januar\"}\n@misc{d, journal = jan}";
	let fifth = "@misc{e, month = jan}";
	let inputs = [first, second, third, fourth, fifth];
	let response = run("merge", json!({"policy": "error"}), &inputs).unwrap();
	let text = response.output.unwrap();
	// The month abbreviation keeps its meaning.
	assert!(text.contains("month = jan\n"), "{text}");
	let merged = readBack(&text);
	assert_eq!(getField(&merged, 0, "journal"), "First");
	assert_eq!(getField(&merged, 1, "journal"), "Second");
	assert_eq!(getField(&merged, 2, "month"), "January~1");
	assert_eq!(getField(&merged, 3, "journal"), "Januar");
}

#[test]
fn mergeKeepsChildrenWhoseParentsDiffer() {
	let first = "@inproceedings{c, title = {T}, crossref = {p}}\n\
                 @proceedings{p, title = {One}}";
	let second = "@inproceedings{c, title = {T}, crossref = {p}}\n\
                  @proceedings{p, title = {Two}}";
	let merged = runForOutput("merge", json!({"policy": "rename"}), &[first, second]);
	assert_eq!(getKeys(&merged), ["c", "p", "c_2", "p_2"]);
	assert_eq!(getField(&merged, 0, "crossref"), "p");
	assert_eq!(getField(&merged, 2, "crossref"), "p_2");

	let failed = run("merge", json!({"policy": "error"}), &[first, second]).unwrap_err();
	assert!(failed.diagnostics[0].getMessage().contains("c, p"));
}

#[test]
fn mergeRepointsReferencesToADroppedRepetitionOfARenamedEntry() {
	let first = "@misc{a, title = {One}}";
	let second = "@misc{a, title = {Two}}";
	let third = "@misc{a, title = {Two}}\n@misc{child, crossref = {a}}";
	let merged = runForOutput("merge", json!({"policy": "rename"}), &[first, second, third]);
	// The writer puts a `crossref` parent below its child.
	assert_eq!(getKeys(&merged), ["a", "child", "a_2"]);
	assert_eq!(getField(&merged, 1, "crossref"), "a_2");
}

#[test]
fn mergeOfManyEqualKeysIsNotQuadratic() {
	let text: String = (0 .. 6000).map(|i| format!("@misc{{a, note = {{{i}}}}}\n")).collect();
	let start = std::time::Instant::now();
	let merged = runForOutput("merge", json!({"policy": "rename"}), &[&text]);
	assert_eq!(merged.getEntries().len(), 6000);
	assert!(start.elapsed().as_secs() < 5, "{:?}", start.elapsed());
}


// --------------------------------------------------------------------------------------------- //
//                                           duplicates                                          //
// --------------------------------------------------------------------------------------------- //


/// The number of groups that two entries form.
fn countGroups(first: &str, second: &str) -> usize {
	let text = format!(
		"@article{{a, author = {{Doe, J.}}, year = 2020, {first}}}\n\
         @article{{b, author = {{Doe, J.}}, year = 2020, {second}}}"
	);
	let response = run("duplicates", json!({}), &[&text]).unwrap();
	return response.report.groups.unwrap().len();
}

#[test]
fn duplicatesAreFoundWithoutVolumePagesOrEqualKeys() {
	let text = "
        @article{a, author = {Doe, J.}, title = {Cosmic rays at the knee}, year = 2020}
        @article{b, author = {Doe, J.}, title = {Cosmic rays at the {Knee}}, year = 2020}
        @article{c, doi = {10.1/X}, title = {Neutrinos}}
        @article{2020d, doi = {https://doi.org/10.1/x}, title = {Neutrinos}}
        @article{e, author = {Doe, J.}, title = {A very long study of showers. I}, year = 2021}
        @article{f, author = {Doe, J.}, title = {A very long study of showers. II}, year = 2021}
        @article{g, author = {Doe, J.}, title = {Cosmic rays at the knee}, year = 2020,
                 doi = {10.1/one}}
        @article{h, author = {Doe, J.}, title = {Cosmic rays at the knee}, year = 2020,
                 doi = {10.1/two}}
        @proceedings{p, title = {Workshop on rays}, year = 2020}
        @inproceedings{q, title = {Workshop on rays}, year = 2020, crossref = {p}}
    ";
	let response = run("duplicates", json!({}), &[text]).unwrap();
	let groups = response.report.groups.unwrap();
	let found: Vec<&[String]> = groups.iter().map(|g| &g.keys[..]).collect();
	assert_eq!(found, [&["a", "b", "g"][..], &["c", "2020d"][..]]);
	assert!(response.output.is_none());
}

#[test]
fn deduplicateRewritesReferencesAndReturnsWhatItDrops() {
	let text = "@misc{child, crossref = {b}}\n\
                @book{a, doi = {10.1/x}, title = {T}}\n\
                @book{b, doi = {10.1/x}, title = {T}, note = {extra}}";
	assert!(run("deduplicate", json!({}), &[text]).is_err());
	let failed = run("deduplicate", json!({"policy": "error"}), &[text]).unwrap_err();
	assert_eq!(getCodes(&failed.diagnostics), ["deduplicate.found"]);
	let response = run("deduplicate", json!({"policy": "keepFirst"}), &[text]).unwrap();
	let out = readBack(response.output.as_ref().unwrap());
	assert_eq!(getKeys(&out), ["child", "a"]);
	assert_eq!(getField(&out, 0, "crossref"), "a");
	assert!(response.report.removed.unwrap().contains("extra"));

	let out = runForOutput("deduplicate", json!({"policy": "combine"}), &[text]);
	assert_eq!(getField(&out, 1, "note"), "extra");
}

#[test]
fn differentPartsAreNotDuplicates() {
	for name in ["chapter", "number", "eid", "edition"] {
		for shared in ["", ", doi = {10.1/x}"] {
			let entry = |v| format!("title = {{Cosmic rays}}, volume = 3, {name} = {{{v}}}{shared}");
			assert_eq!(countGroups(&entry(1), &entry(2)), 0, "{name} {shared}");
			assert_eq!(countGroups(&entry(1), &entry(1)), 1, "{name} {shared}");
		}
	}
}

#[test]
fn signsUnitsAndWordsTellTitlesApart() {
	let long = "A measurement of the flux of cosmic particles above";
	let differ = [("$W^+$ production", "$W^-$ production"), ("Search for $x < 1$", "Search for $x > 1$"), ("Decays of $B^{+}$ mesons", "Decays of $B^{-}$ mesons"), (&format!("{long} 1 GeV"), &format!("{long} 1 TeV")), (&format!("{long} the neutrino"), &format!("{long} the neutron")), (&format!("{long} the proton"), &format!("{long} the photon"))];
	for (a, b) in differ {
		for extra in ["", ", volume = 3, pages = 7", ", doi = {10.1/x}"] {
			let (a, b) = (format!("title = {{{a}}}{extra}"), format!("title = {{{b}}}{extra}"));
			assert_eq!(countGroups(&a, &b), 0, "{a} / {b}");
		}
	}
	assert_eq!(countGroups("title = {Gamma-ray bursts}", "title = {Gamma ray Bursts}"), 1);
}

#[test]
fn aFuzzyTitleNeedsCorroboration() {
	let a = "title = {Observations of extensive air showers}";
	let b = "title = {Observatons of extensive air showers}";
	assert_eq!(countGroups(a, b), 0);
	for extra in [", volume = 3", ", pages = 7", ", doi = {10.1/x}"] {
		assert_eq!(countGroups(&format!("{a}{extra}"), &format!("{b}{extra}")), 1, "{extra}");
	}
}

#[test]
fn veryLongTitlesAreComparedInBoundedTime() {
	let title = "word ".repeat(40_000);
	let text: String = (0 .. 4).map(|i| format!("@article{{k{i}, author = {{Doe, J.}}, year = 2020, volume = 1, title = {{{title}{i}x}}}}\n")).collect();
	let start = std::time::Instant::now();
	run("duplicates", json!({}), &[&text]).unwrap();
	assert!(start.elapsed().as_secs() < 5, "{:?}", start.elapsed());
}

#[test]
fn namesakesAreNotDuplicates() {
	let entry = |key: &str, author: &str| format!("@book{{{key}, author={{{author}}}, title={{Quantum Mechanics}}, year=2000}}\n");
	let groups = |authors: &[&str]| {
		let text: String = authors.iter().enumerate().map(|(i, a)| entry(&format!("k{i}"), a)).collect();
		let response = run("duplicates", json!({}), &[&text]).unwrap();
		return response.report.groups.unwrap().iter().map(|g| g.keys.clone()).collect::<Vec<_>>();
	};
	for different in [["Smith, John", "Smith, Alice"], ["Smith, John", "Smith, James"], ["Li, Wei", "Li, Na"], ["Smith, J. and Doe, A.", "Smith, J. and Roe, B."], ["Smith, J. and Doe, A.", "Smith, J."]] {
		assert!(groups(&different).is_empty(), "{different:?}");
	}
	for same in [["Smith, John", "Smith, J."], ["Smith, John A.", "Smith, John"], ["Dupont, Jean-Pierre", "Dupont, J.-P."], ["Smith, J. and Doe, A.", "Smith, J. and others"]] {
		assert_eq!(groups(&same).len(), 1, "{same:?}");
	}
	// A bare surname does not join two different people.
	assert_eq!(groups(&["Smith, John", "Smith", "Smith, Alice"]), [["k0", "k1"]]);
}


// --------------------------------------------------------------------------------------------- //
//                                  sorting, search, and lookup                                  //
// --------------------------------------------------------------------------------------------- //


#[test]
fn sortKeepsParentsBelowAndMissingValuesLast() {
	let text = "@misc{n,}\n@book{p, year = 2030}\n@misc{a10, year = 2001}\n\
                @misc{c, year = 2020, crossref = {p}}\n@misc{a9, year = 2001, month = feb}";
	let byKey = runForOutput("sort", json!({}), &[text]);
	assert_eq!(getKeys(&byKey), ["a9", "a10", "c", "n", "p"]);
	let byYear = runForOutput("sort", json!({"by": ["year"], "descending": true}), &[text]);
	assert_eq!(getKeys(&byYear), ["c", "p", "a9", "a10", "n"]);
}

#[test]
fn searchIgnoresAccentsAndNameOrder() {
	let text = "@misc{a, author = {K{\\\"o}rper, Anna}}\n@misc{b, title = {Other}}";
	let hits = |options: Value| -> Vec<String> {
		let response = run("search", options, &[text]).unwrap();
		let matches = response.report.matches.unwrap();
		return matches.into_iter().map(|m| m.key).collect();
	};
	assert_eq!(hits(json!({"terms": [{"text": "anna korper"}]})), ["a"]);
	assert_eq!(hits(json!({"terms": [{"text": "Körper, Anna", "field": "Author"}], "exact": true})), ["a"]);
	assert!(hits(json!({"terms": [{"text": "korper"}], "caseSensitive": true})).is_empty());
	assert_eq!(hits(json!({})), ["a", "b"]);
}

#[test]
fn getRefusesAnAmbiguousKey() {
	let text = "@misc{a,}\n@misc{a,}";
	let failed = run("get", json!({"key": "a"}), &[text]).unwrap_err();
	assert!(getCodes(&failed.diagnostics).contains(&"get.notUnique"));
	assert_eq!(getKeys(&runForOutput("get", json!({"position": 1}), &[text])), ["a"]);
}

#[test]
fn getOfAnAbsentKeyIsNotFound() {
	let failed = run("get", json!({"key": "nobody"}), &["@misc{a,}"]).unwrap_err();
	assert_eq!(getCodes(&failed.diagnostics), ["get.notFound"]);
}


// --------------------------------------------------------------------------------------------- //
//                              validation, normalisation, and keys                              //
// --------------------------------------------------------------------------------------------- //


#[test]
fn validateReportsErrorsAndWritesNothing() {
	let text = "@article{a, crossref = {zz}, doi = {nonsense}, journal = nothing}\n@misc{a,}";
	let response = run("validate", json!({}), &[text]).unwrap();
	assert!(response.output.is_none());
	assert_eq!(response.report.valid, Some(false));
	let found = getCodes(&response.diagnostics);
	for code in ["model.duplicateKey", "validate.missingParent", "validate.invalidDoi", "validate.missingField", "bibtex.undefinedMacro"] {
		assert!(found.contains(&code), "{code}: {found:?}");
	}
	assert_eq!(found.iter().filter(|&&c| c == "bibtex.undefinedMacro").count(), 1);

	let good = "@misc{a, isbn = {978-0-306-40615-7}, issn = {0378-5955}}";
	let response = run("validate", json!({}), &[good]).unwrap();
	assert_eq!(response.report.valid, Some(true));
	assert!(response.diagnostics.is_empty(), "{:?}", response.diagnostics);
}

#[test]
fn validateDoesNotListEveryPositionForEveryChild() {
	let text = "@misc{p,}\n".repeat(1000) + "@misc{c, crossref = {p}}\n";
	let response = run("validate", json!({}), &[&text]).unwrap();
	let message = response.diagnostics.iter().find(|d| d.getCode() == "validate.ambiguousParent").unwrap().getMessage();
	assert!(message.len() < 200, "{}", message.len());
}

#[test]
fn normalisationIsExplicitAndReported() {
	let text = "@article{a, note = {}, journal = {\\prd}, month = {January}, author = {Doe, J.}}";
	let unchanged = runForOutput("normalise", json!({}), &[text]);
	assert_eq!(getField(&unchanged, 0, "month"), "January");
	let options = json!({
		"journals": true, "months": "number", "fieldOrder": true, "dropEmpty": true
	});
	let response = run("normalise", options, &[text]).unwrap();
	assert_eq!(response.diagnostics.len(), 4);
	let out = readBack(&response.output.unwrap());
	let names: Vec<&str> = out.getEntries()[0].getFields().iter().map(|(n, _)| n).collect();
	assert_eq!(names, ["author", "journal", "month"]);
	assert_eq!(getField(&out, 0, "journal"), "Physical Review D");
	assert_eq!(getField(&out, 0, "month"), "01");
}

#[test]
fn generatedKeysAreFreeAndReferencesFollow() {
	let text = "@misc{child, crossref = {Old}, year = {n.d.}}\n\
                @misc{Old, author = {Doe, J.}, year = 2024}\n\
                @misc{doe2024a, author = {Doe, J.}, year = 2024}";
	let response = run("generateKeys", json!({"reserved": ["doe2024b"]}), &[text]).unwrap();
	let out = readBack(response.output.as_ref().unwrap());
	assert!(getKeys(&out).contains(&"doe2024c"));
	assert_eq!(getField(&out, 0, "crossref"), "doe2024c");
	assert!(getCodes(&response.diagnostics).contains(&"key.notGenerated"));

	let forced = json!({"positions": [1], "forcedKey": "DOE2024A"});
	let failed = run("generateKeys", forced, &[text]).unwrap_err();
	assert!(getCodes(&failed.diagnostics).contains(&"key.taken"));
}

#[test]
fn regeneratedKeysDoNotMoveBetweenEntries() {
	let text = "@misc{smith2024b, author={Smith, A.}, title={Second}, year=2024}\n@misc{smith2024a, author={Smith, A.}, title={First}, year=2024}\n@misc{doe2024a, author={Smith, A.}, title={Third}, year=2024}";
	let response = run("generateKeys", json!({"scope": "all"}), &[text]).unwrap();
	let changes: Vec<(&str, &str)> = response.report.renamed.iter().map(|c| (c.from.as_str(), c.to.as_str())).collect();
	assert_eq!(changes, [("doe2024a", "smith2024c")]);
}


// --------------------------------------------------------------------------------------------- //

#[test]
fn skippedInputMakesAFileInvalid() {
	let text = "@misc{p, title={A}}\n@misc{q, title=\"unterminated}\n";
	let mut request = Request::new(Operation::Validate(Default::default()), vec![Input { format: FormatName::Bibtex, data: text.to_owned() }]);
	request.parse.permissive = true;
	assert_eq!(execute(&request).unwrap().report.valid, Some(false));
}

#[test]
fn combineRefusesDifferentWorks() {
	let first = "@misc{a, author={Einstein, A.}, title={Electrodynamics}}";
	let second = "@misc{a, author={Finsler, P.}, title={Curves and surfaces}}";
	let failed = run("merge", json!({"policy": "combine", "prefer": "last"}), &[first, second]).unwrap_err();
	assert_eq!(getCodes(&failed.diagnostics), ["combine.distinctWorks"]);
}

/// A merge keeps UTF-8 if any BibTeX input typed its accents, and writes TeX otherwise.
#[test]
fn mergedOutputFollowsTheBibtexInputs() {
	let spelt = "@misc{a, title = {K\\\"orper}}";
	for (other, expected) in [("@misc{b, title = {é}}", "{Körper}"), ("@misc{b, title = {e}}", "{K{\\\"o}rper}")] {
		let request = json!({"protocolVersion": 1, "operation": "merge", "options": {"policy": "keepFirst"}, "inputs": [{"format": "bibtex", "data": spelt}, {"format": "bibtex", "data": other}]});
		let response = execute(&serde_json::from_value(request).unwrap()).unwrap();
		let out = response.output.unwrap();
		assert!(out.contains(expected), "{out}");
	}
}
