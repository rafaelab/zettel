//! Tests of `planAddition` through the public interface: matching, choosing, and planning, without a provider and without files.

use zettel_core::operations::add::{AddOptions, Choice, FieldChange, Finding, Incoming, Plan, PlanStatus, planAddition};
use zettel_core::{Bibliography, CitationKey, Entry, EntryType, Format, NameList, ParseOptions, Person, RenderOptions, WorkId, parse, parseSource};


// --------------------------------------------------------------------------------------------- //
//                                  the library and the records                                  //
// --------------------------------------------------------------------------------------------- //


/// A library with a comment, a macro, and free text, and the entry of the record that [`makeLibraryRecord`] gives.
const library: &str = "% mine\n@string{jt = \"Journal of Testing\"}\n\n@Article{mine,\n  author = {Doe, Jane},\n  title  = {A {Sample} Entry},\n  journal = jt,\n  year   = 2024,\n  pages  = {1--9},\n  doi    = {https://doi.org/10.1000/ABC}\n}\n\nfree text\n@misc{other, title = {Unrelated}}\n";


/// Makes a record of the article in [`library`], with the DOI in another form and a field that the library lacks.
fn makeLibraryRecord() -> Incoming {
	return makeRecord("article", &[("title", "A Sample Entry"), ("journal", "Journal of Testing"), ("year", "2024"), ("volume", "7"), ("pages", "1-9"), ("doi", "10.1000/abc")], "10.1000/abc");
}


/// Makes a record by Jane Doe.
fn makeRecord(kind: &str, fields: &[(&str, &str)], asked: &str) -> Incoming {
	let mut entry = Entry::new(CitationKey::new("Doe2024").unwrap(), EntryType::new(kind).unwrap());
	let doe = Person::buildPersonal("Doe", Some("Jane".to_owned()), None, None).unwrap();
	entry.add("author", NameList::new(vec![doe], false)).unwrap();
	for (name, value) in fields {
		entry.add(*name, *value).unwrap();
	}
	return Incoming { entry, provider: "test".to_owned(), asked: WorkId::parse(asked).unwrap(), aliases: Vec::new() };
}


// --------------------------------------------------------------------------------------------- //
//                                   running and reading a plan                                  //
// --------------------------------------------------------------------------------------------- //


/// Plans the addition to the library in `text`, and applies it.
fn apply(text: &str, incoming: &Incoming, options: &AddOptions) -> (Plan, String) {
	let document = parseSource(text.as_bytes()).unwrap();
	let lowered = document.lower(&ParseOptions::default()).unwrap().value;
	let plan = planAddition(&lowered.bibliography, incoming, options).unwrap().value;
	let out = document.edit(&lowered, &plan.edits, &RenderOptions::default()).unwrap().value;
	return (plan, String::from_utf8(out).unwrap());
}


/// Checks that applying the plan again changes nothing.
fn checkRepeat(text: &str, incoming: &Incoming, options: &AddOptions) {
	let (plan, out) = apply(text, incoming, options);
	assert_eq!((plan.status, out.as_str()), (PlanStatus::Unchanged, text), "{plan:?}");
	assert!(plan.edits.is_empty());
}


/// The options that name an entry.
fn chooseKey(key: &str) -> AddOptions {
	return AddOptions { choice: Choice::Key(key.to_owned()), replaceFields: Vec::new() };
}


/// The names of the fields in a list of changes.
fn getNames(changes: &[FieldChange]) -> Vec<&str> {
	return changes.iter().map(|c| c.field.as_str()).collect();
}


/// The kinds of the findings in a list.
fn getKinds(findings: &[Finding]) -> Vec<&str> {
	return findings.iter().map(|f| f.kind).collect();
}


// --------------------------------------------------------------------------------------------- //
//                                            matching                                           //
// --------------------------------------------------------------------------------------------- //


#[test]
fn likenessAloneNeverUpdates() {
	let text = "@article{a, author = {Doe, J.}, title = {A sample entry}, journal = {Journal of Testing}, year = {2024}, pages = {1--9}}\n";
	let (plan, out) = apply(text, &makeLibraryRecord(), &AddOptions::default());
	assert_eq!((plan.status, out.as_str()), (PlanStatus::Review, text));
	assert!(! plan.candidates[0].isExact);
	assert_eq!(getKinds(&plan.candidates[0].evidence), ["title", "authors", "year", "pages"]);

	let (plan, out) = apply(text, &makeLibraryRecord(), &chooseKey("a"));
	assert_eq!(getNames(&plan.additions), ["volume", "doi"]);
	// The identifier is now there, so no choice is needed.
	checkRepeat(&out, &makeLibraryRecord(), &AddOptions::default());
}


#[test]
fn aCollaborationMayStandForTheFirstAuthor() {
	let status = |author: &str| apply(&format!("@misc{{a, title = {{A Sample Entry}}, {author}}}\n"), &makeLibraryRecord(), &AddOptions::default()).0.status;
	for author in ["collaboration = {Sample}", "author = {{Sample Collaboration}}", "author = {Sample Collaboration}"] {
		assert_eq!(status(author), PlanStatus::Review, "{author}");
	}
	assert_eq!(status("author = {Roe, Richard}"), PlanStatus::New);
}


#[test]
fn severalEntriesWithOneIdentifierNeedAChoice() {
	let text = format!("{library}@article{{twin, title = {{A Sample Entry}}, doi = {{doi:10.1000/abc}}}}\n");
	let (plan, out) = apply(&text, &makeLibraryRecord(), &AddOptions::default());
	assert_eq!((plan.status, plan.key.as_deref(), out), (PlanStatus::Review, None, text.clone()));
	let keys: Vec<(&str, bool)> = plan.candidates.iter().map(|c| (c.key.as_str(), c.isExact)).collect();
	assert_eq!(keys, [("mine", true), ("twin", true)]);
	assert!(plan.candidates.iter().all(|c| getKinds(&c.evidence).contains(&"doi")));

	let (plan, out) = apply(&text, &makeLibraryRecord(), &chooseKey("twin"));
	assert_eq!(plan.key.as_deref(), Some("twin"));
	checkRepeat(&out, &makeLibraryRecord(), &chooseKey("twin"));
	// A third entry with the identifier is not what `New` is for.
	let (plan, _) = apply(&text, &makeLibraryRecord(), &AddOptions { choice: Choice::New, ..AddOptions::default() });
	assert_eq!(plan.status, PlanStatus::Review);
}


#[test]
fn conflictingIdentifiersNeedAChoice() {
	let text = library.replace("10.1000/ABC", "10.1000/other");
	let (plan, out) = apply(&text, &makeLibraryRecord(), &AddOptions::default());
	assert_eq!((plan.status, out), (PlanStatus::Review, text.clone()));
	assert_eq!(getKinds(&plan.candidates[0].conflicts), ["doi"]);

	// The arXiv identifier agrees, but the DOI does not.
	let text = text.replace("year   = 2024", "year   = 2024,\n  eprint = {2401.00001}");
	let mut incoming = makeLibraryRecord();
	incoming.entry.add("eprint", "2401.00001").unwrap();
	let (plan, _) = apply(&text, &incoming, &AddOptions::default());
	assert_eq!((plan.status, plan.candidates[0].isExact), (PlanStatus::Review, true));

	let new = AddOptions { choice: Choice::New, ..AddOptions::default() };
	let (plan, out) = apply(&text, &incoming, &new);
	assert_eq!((plan.status, plan.key.as_deref()), (PlanStatus::New, Some("doe2024a")));
	checkRepeat(&out, &incoming, &new);
}


#[test]
fn aSharedIdentifierWithAnotherTitleNeedsAChoice() {
	let text = library.replace("A {Sample} Entry", "Something Else Altogether, Volume One");
	let (plan, _) = apply(&text, &makeLibraryRecord(), &AddOptions::default());
	assert_eq!((plan.status, getKinds(&plan.candidates[0].conflicts)), (PlanStatus::Review, vec!["title"]));
	// A formula as MathML is not another title.
	let mut incoming = makeLibraryRecord();
	incoming.entry.set("title", "A <mml:math><mml:mi mathvariant=\"normal\">Sample</mml:mi></mml:math> Entry").unwrap();
	let (plan, _) = apply(library, &incoming, &AddOptions::default());
	assert_eq!((plan.status, getNames(&plan.differences)), (PlanStatus::Update, vec!["title"]));
}


#[test]
fn anotherPublicationVersionNeedsAChoice() {
	let preprint = "@misc{a, author = {Doe, Jane}, title = {A Sample Entry}, year = {2023}, eprint = {2401.00001}, archiveprefix = {arXiv}}\n";
	let mut published = makeLibraryRecord();
	published.entry.add("eprint", "2401.00001").unwrap();
	let (plan, _) = apply(preprint, &published, &AddOptions::default());
	assert_eq!((plan.status, getKinds(&plan.candidates[0].conflicts)), (PlanStatus::Review, vec!["publicationVersion"]));
	// Without an identifier in common, too.
	let (plan, _) = apply(preprint, &makeLibraryRecord(), &AddOptions::default());
	assert_eq!((plan.status, getKinds(&plan.candidates[0].conflicts)), (PlanStatus::Review, vec!["year", "publicationVersion"]));

	// An entry that names both versions is the work of either record.
	let both = library.replace("year   = 2024", "year   = 2024,\n  eprint = {2401.00001}");
	let record = makeRecord("misc", &[("title", "A Sample Entry"), ("eprint", "2401.00001"), ("archiveprefix", "arXiv")], "2401.00001");
	let (plan, _) = apply(&both, &record, &AddOptions::default());
	assert_eq!((plan.status, getNames(&plan.additions)), (PlanStatus::Update, vec!["archiveprefix"]));
}


#[test]
fn versionsOfAPreprintConflictOnlyIfBothAreNamed() {
	let text = |id: &str| format!("@misc{{a, author = {{Doe, Jane}}, title = {{A Sample Entry}}, eprint = {{{id}}}, archiveprefix = {{arXiv}}}}\n");
	let record = |id: &str| makeRecord("misc", &[("title", "A Sample Entry"), ("eprint", id)], id);
	let (plan, _) = apply(&text("2401.00001v1"), &record("2401.00001v2"), &AddOptions::default());
	assert_eq!((plan.status, getKinds(&plan.candidates[0].conflicts)), (PlanStatus::Review, vec!["arxivVersion"]));
	checkRepeat(&text("2401.00001v1"), &record("2401.00001"), &AddOptions::default());
	checkRepeat(&text("2401.00001"), &record("2401.00001v2"), &AddOptions::default());
}


#[test]
fn aRecordOfAnotherIdentifierNeedsAChoice() {
	let mut incoming = makeLibraryRecord();
	incoming.asked = WorkId::parse("10.1000/asked").unwrap();
	let (plan, _) = apply("", &incoming, &AddOptions::default());
	assert_eq!((plan.status, getKinds(&plan.conflicts)), (PlanStatus::Review, vec!["identifier"]));
	incoming.aliases.push(incoming.asked.clone());
	assert_eq!(apply("", &incoming, &AddOptions::default()).0.status, PlanStatus::New);
}


// --------------------------------------------------------------------------------------------- //
//                                    the choice of the caller                                   //
// --------------------------------------------------------------------------------------------- //


#[test]
fn aChosenKeyMustNameOneEntry() {
	let text = "@misc{a, title = {One}}\n@misc{a, title = {Two}}\n@misc{b, title = {Three}}\n";
	let bibliography = parse(text.as_bytes(), Format::Bibtex, &ParseOptions::default()).unwrap().value;
	let plan = |key: &str| planAddition(&bibliography, &makeLibraryRecord(), &chooseKey(key));
	assert_eq!(plan("c").unwrap_err().diagnostics[0].getCode(), "add.noSuchKey");
	assert_eq!(plan("a").unwrap_err().diagnostics[0].getCode(), "add.ambiguousKey");
	assert_eq!(plan("b").unwrap().diagnostics[0].getCode(), "add.unlikeEntry");
}


// --------------------------------------------------------------------------------------------- //
//                                          new entries                                          //
// --------------------------------------------------------------------------------------------- //


#[test]
fn aNewEntryAvoidsTheKeysOfTheLibrary() {
	let text = "@misc{doe2024a, title = {One}}\n@misc{DOE2024B, title = {Two}}\n";
	let (plan, out) = apply(text, &makeLibraryRecord(), &AddOptions::default());
	assert_eq!((plan.status, plan.key.as_deref()), (PlanStatus::New, Some("doe2024c")));
	assert!(out.starts_with(text) && out.contains("@article{doe2024c,"), "{out}");
	checkRepeat(&out, &makeLibraryRecord(), &AddOptions::default());
}


#[test]
fn aRecordWithoutAYearKeepsItsKeyIfFree() {
	let incoming = makeRecord("misc", &[("title", "A Sample Entry")], "10.1000/abc");
	let bibliography = Bibliography::new();
	let planned = planAddition(&bibliography, &incoming, &AddOptions::default()).unwrap();
	assert_eq!(planned.value.key.as_deref(), Some("Doe2024"));
	assert_eq!(planned.diagnostics[0].getCode(), "key.notGenerated");
	let taken = parse(b"@misc{doe2024, title = {Other}}", Format::Bibtex, &ParseOptions::default()).unwrap().value;
	assert!(planAddition(&taken, &incoming, &AddOptions::default()).is_err());
}


#[test]
fn aRecordWithoutItsIdentifierGetsIt() {
	let incoming = makeRecord("misc", &[("title", "A Sample Entry"), ("year", "2024")], "arXiv:2401.00001v2");
	let (_, out) = apply("", &incoming, &AddOptions::default());
	assert!(out.contains("eprint = {2401.00001v2}") && out.contains("archiveprefix = {arXiv}"), "{out}");
	checkRepeat(&out, &incoming, &AddOptions::default());
}


#[test]
fn bookkeepingIsNotImported() {
	let mut incoming = makeLibraryRecord();
	incoming.entry.add("score", "1").unwrap();
	incoming.entry.add("abstract", "Text").unwrap();
	let (plan, _) = apply("", &incoming, &AddOptions::default());
	assert_eq!(getNames(&plan.additions), ["author", "title", "journal", "year", "volume", "pages", "doi"]);
}


// --------------------------------------------------------------------------------------------- //
//                                            updates                                            //
// --------------------------------------------------------------------------------------------- //


#[test]
fn twoFormsOfADoiMatchAndAMissingFieldIsFilled() {
	let (plan, out) = apply(library, &makeLibraryRecord(), &AddOptions::default());
	assert_eq!((plan.status, plan.key.as_deref()), (PlanStatus::Update, Some("mine")));
	assert_eq!(getNames(&plan.additions), ["volume"]);
	// Braces, the two hyphens, the macro, and the form of the DOI are no differences.
	assert!(plan.differences.is_empty() && plan.replacements.is_empty(), "{plan:?}");
	assert_eq!(out, library.replace("10.1000/ABC}", "10.1000/ABC},\n  volume = {7}"));
	checkRepeat(&out, &makeLibraryRecord(), &AddOptions::default());
}


#[test]
fn fieldsUnderAnotherNameAreNotAddedAgain() {
	let text = "@article{a,\n  title = {A Sample Entry},\n  journaltitle = {Journal of Testing},\n  date = {2024-03-01},\n  eid = {1--9},\n  doi = {10.1000/abc},\n  author = {},\n}\n";
	let (plan, _) = apply(text, &makeLibraryRecord(), &AddOptions::default());
	assert_eq!(getNames(&plan.additions), ["author", "volume"]);
	assert!(plan.differences.is_empty(), "{plan:?}");
}


#[test]
fn inheritedFieldsAreNotMissing() {
	let text = "@inproceedings{a, title = {A Sample Entry}, doi = {10.1000/abc}, author = {Doe, Jane}, crossref = {b}}\n@proceedings{b, title = {Proceedings of Testing}, year = {2024}, publisher = {Press}}\n";
	let incoming = makeRecord("inproceedings", &[("title", "A Sample Entry"), ("booktitle", "Proceedings of Testing"), ("publisher", "Another Press"), ("year", "2024"), ("doi", "10.1000/abc")], "10.1000/abc");
	let (plan, _) = apply(text, &incoming, &AddOptions::default());
	assert_eq!((plan.status, getNames(&plan.differences)), (PlanStatus::Unchanged, vec!["publisher"]));
}


#[test]
fn aLocalValueIsKeptUnlessItsReplacementIsAsked() {
	let text = library.replace("2024", "2023");
	let (plan, out) = apply(&text, &makeLibraryRecord(), &AddOptions::default());
	assert_eq!(plan.differences, [FieldChange { field: "year".to_owned(), local: Some("2023".to_owned()), remote: "2024".to_owned() }]);
	assert!(out.contains("year   = 2023"), "{out}");

	let options = AddOptions { choice: Choice::Undecided, replaceFields: vec!["YEAR".to_owned()] };
	let (plan, replaced) = apply(&out, &makeLibraryRecord(), &options);
	assert_eq!((getNames(&plan.replacements), plan.additions.len(), plan.differences.len()), (vec!["year"], 0, 0));
	assert_eq!(replaced, out.replace("year   = 2023", "year   = {2024}"));
	checkRepeat(&replaced, &makeLibraryRecord(), &options);

	let options = AddOptions { choice: Choice::Undecided, replaceFields: vec!["isbn".to_owned()] };
	let bibliography = parse(text.as_bytes(), Format::Bibtex, &ParseOptions::default()).unwrap().value;
	assert_eq!(planAddition(&bibliography, &makeLibraryRecord(), &options).unwrap_err().diagnostics[0].getCode(), "add.noSuchField");
}


#[test]
fn namesThatBibtexSplitsAreReplacedOnce() {
	let mut incoming = makeLibraryRecord();
	let people = ["de Gouvêa", "Álvarez Gómez", "van der Berg"].map(|family| Person::buildPersonal(family, Some("A.".to_owned()), None, None).unwrap());
	incoming.entry.set("author", NameList::new(people.to_vec(), false)).unwrap();
	incoming.entry.set("title", "Café & {na\\\"ive} $x_1$").unwrap();
	let options = AddOptions { choice: Choice::Undecided, replaceFields: vec!["author".to_owned(), "title".to_owned()] };
	let options = AddOptions { choice: Choice::Key("mine".to_owned()), ..options };
	let (plan, out) = apply(library, &incoming, &options);
	assert_eq!(getNames(&plan.replacements), ["author", "title"]);
	checkRepeat(&out, &incoming, &options);
}


// --------------------------------------------------------------------------------------------- //
//                                        the plan as data                                       //
// --------------------------------------------------------------------------------------------- //


#[test]
fn aPlanIsSerialisedWithoutItsEdits() {
	let (plan, _) = apply(library, &makeLibraryRecord(), &AddOptions::default());
	let json = serde_json::to_value(&plan).unwrap();
	assert_eq!((json["status"].as_str(), json["key"].as_str()), (Some("update"), Some("mine")));
	assert_eq!(json["additions"], serde_json::json!([{"field": "volume", "remote": "7"}]));
	assert!(json.get("edits").is_none() && json["candidates"][0]["isExact"] == true);
}


// --------------------------------------------------------------------------------------------- //
