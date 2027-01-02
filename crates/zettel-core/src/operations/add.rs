//! Adding a retrieved record to a library: whether the library has the work already, and what would change.
//!
//! [`planAddition`] compares an [`Incoming`] record with every entry and returns a [`Plan`]; it changes nothing.
//! The plan holds the [`Edit`]s for [`SourceDocument::edit`](crate::SourceDocument::edit), so that an update touches only the fields that it names.
//!
//! An entry is updated without being named by the caller only if it is the one entry that shares an identifier with the record, and nothing speaks against it.
//! Likeness of titles and names never suffices: it makes an entry a [`Candidate`], and the plan then waits for a [`Choice`].

use std::collections::BTreeSet;

use serde::Serialize;

use super::deduplicate::{Likeness, compareWithAll};
use super::keys::{KeySet, generateKey};
use super::shared::{buildFailure, buildInfo, buildWarning, decodePlain, getFieldText, getReferences, getValueText};
use crate::formats::bibtex::Edit;
use crate::model::Expansion;
use crate::{Bibliography, Diagnostic, Entry, Failure, FieldValue, Format, LossPolicy, ParseOptions, Parsed, Person, RenderOptions, WorkId, parse, render};


// --------------------------------------------------------------------------------------------- //
//                                           constants                                           //
// --------------------------------------------------------------------------------------------- //


/// The fields that are taken from a record.
/// Everything else is a service's bookkeeping, such as a count of citations, or an abstract.
const importedFields: [&str; 23] = ["author", "editor", "translator", "title", "journal", "booktitle", "series", "publisher", "school", "institution", "year", "volume", "number", "eid", "pages", "doi", "url", "isbn", "issn", "eprint", "archiveprefix", "primaryclass", "adsurl"];


/// Fields of a record with the name that BibLaTeX, or another habit, gives them in a library.
const otherNames: [(&str, &str); 6] = [("journal", "journaltitle"), ("year", "date"), ("archiveprefix", "eprinttype"), ("primaryclass", "eprintclass"), ("school", "institution"), ("institution", "school")];


/// Fields that an entry takes from the one that its `crossref` names, if it lacks them.
const inheritedFields: [&str; 8] = ["booktitle", "editor", "publisher", "series", "volume", "year", "isbn", "issn"];


// --------------------------------------------------------------------------------------------- //
//                                             input                                             //
// --------------------------------------------------------------------------------------------- //


/// A record to be added.
///
/// # Fields
/// - `entry`: the record as an entry.
///   Its key only serves when none can be generated.
/// - `provider`: the name of the service that gave it.
/// - `asked`: the identifier that the record was asked for with.
/// - `aliases`: further identifiers of the work that the service names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Incoming {
	pub entry: Entry,
	pub provider: String,
	pub asked: WorkId,
	pub aliases: Vec<WorkId>,
}


// --------------------------------------------------------------------------------------------- //
//
/// What the caller decides about the entry to change.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Choice {
	/// Nothing: the plan waits if there is a doubt.
	#[default]
	Undecided,
	/// The entry with this key describes the work.
	Key(String),
	/// No entry that raised a doubt describes the work.
	/// An entry that matches without a doubt is still updated, so that a repeated addition adds nothing.
	New,
}


// --------------------------------------------------------------------------------------------- //
//
/// Options of [`planAddition`].
///
/// # Fields
/// - `choice`: what the caller decides about the entry to change.
/// - `replaceFields`: the fields whose value in the library gives way to that of the record.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AddOptions {
	pub choice: Choice,
	pub replaceFields: Vec<String>,
}


// --------------------------------------------------------------------------------------------- //
//                                              plan                                             //
// --------------------------------------------------------------------------------------------- //


/// What a [`Plan`] comes to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum PlanStatus {
	/// The record becomes a new entry.
	New,
	/// An entry of the library gets new values.
	Update,
	/// The library has the work, and there is nothing to change.
	Unchanged,
	/// The caller must make a [`Choice`]; the plan has no edits.
	Review,
}


// --------------------------------------------------------------------------------------------- //
//
/// The values of one field.
///
/// # Fields
/// - `field`: the name of the field in the library.
/// - `local`: the value in the library, if it has one.
/// - `remote`: the value in the record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FieldChange {
	pub field: String,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub local: Option<String>,
	pub remote: String,
}


// --------------------------------------------------------------------------------------------- //
//
/// One thing that speaks for or against an entry being the work of the record.
///
/// # Fields
/// - `kind`: what was compared, such as `doi`, `title`, or `publicationVersion`.
/// - `detail`: the finding in words.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Finding {
	pub kind: &'static str,
	pub detail: String,
}


// --------------------------------------------------------------------------------------------- //
//
/// An entry of the library that may describe the work of the record.
///
/// # Fields
/// - `position`: the position of the entry in the library.
/// - `key`: its citation key.
/// - `isExact`: whether it shares an identifier with the record.
/// - `evidence`: what speaks for it.
/// - `conflicts`: what speaks against it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Candidate {
	pub position: usize,
	pub key: String,
	pub isExact: bool,
	pub evidence: Vec<Finding>,
	pub conflicts: Vec<Finding>,
}


// --------------------------------------------------------------------------------------------- //
//
/// What adding a record would do.
///
/// # Fields
/// - `status`: what the plan comes to.
/// - `provider`: the service that gave the record.
/// - `identifier`: the identifier asked for, normalised.
/// - `key`: the key of the entry that is added or updated; `None` while the plan waits for a choice.
/// - `additions`: the fields that the entry gets.
/// - `replacements`: the fields whose value is replaced, as asked.
/// - `differences`: the fields where the library and the record disagree, and the library is kept.
/// - `candidates`: the entries that may describe the work, in the order of the library.
/// - `conflicts`: what is doubtful about the record itself.
/// - `edits`: the changes, for [`SourceDocument::edit`](crate::SourceDocument::edit).
///   They are not serialised.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Plan {
	pub status: PlanStatus,
	pub provider: String,
	pub identifier: String,
	pub key: Option<String>,
	pub additions: Vec<FieldChange>,
	pub replacements: Vec<FieldChange>,
	pub differences: Vec<FieldChange>,
	pub candidates: Vec<Candidate>,
	pub conflicts: Vec<Finding>,
	#[serde(skip)]
	pub edits: Vec<Edit>,
}


// --------------------------------------------------------------------------------------------- //
//                                            planning                                           //
// --------------------------------------------------------------------------------------------- //


/// Plans the addition of a record to a library.
///
/// # Inputs
/// - `bibliography`: the library.
///   It is not changed.
/// - `incoming`: the record.
/// - `options`: the choice of the entry, and the fields to replace.
///
/// # Output
/// Returns the [`Plan`], with a diagnostic for what the caller should know besides.
///
/// # Errors
/// Returns [`Failure`] when the chosen key names no entry or several, when a field to replace is not in the record, or when a new entry can be given no key.
pub fn planAddition(bibliography: &Bibliography, incoming: &Incoming, options: &AddOptions) -> Result<Parsed<Plan>, Failure> {
	let record = _selectFields(incoming)?;
	let replaced = _checkReplaceFields(&record, &options.replaceFields)?;

	let mut ids = record.getWorkIds();
	let mut conflicts = Vec::new();
	let named: Vec<&WorkId> = ids.iter().chain(&incoming.aliases).filter(|id| id.getKind() == incoming.asked.getKind()).collect();
	if ! named.is_empty() && ! named.iter().any(|id| id.isSameWork(&incoming.asked)) {
		let found: Vec<String> = named.iter().map(ToString::to_string).collect();
		conflicts.push(Finding { kind: "identifier", detail: format!("asked for {}, but the record names {}", incoming.asked, found.join(", ")) });
	}
	for id in incoming.aliases.iter().chain([&incoming.asked]) {
		if ! ids.contains(id) {
			ids.push(id.clone());
		}
	}
	let candidates = _findCandidates(bibliography, &record, &ids);

	let mut plan = Plan { status: PlanStatus::Review, provider: incoming.provider.clone(), identifier: incoming.asked.to_string(), key: None, additions: Vec::new(), replacements: Vec::new(), differences: Vec::new(), candidates, conflicts, edits: Vec::new() };
	let mut diagnostics = Vec::new();
	match _chooseTarget(bibliography, &plan, &options.choice, &mut diagnostics)? {
		Target::Undecided => {}
		Target::Entry(position) => _planUpdate(bibliography, position, &record, &replaced, &mut plan, &mut diagnostics),
		Target::New => _planNew(bibliography, record, &mut plan, &mut diagnostics)?,
	}
	return Ok(Parsed { value: plan, diagnostics });
}


/// Where a record goes.
enum Target {
	Undecided,
	Entry(usize),
	New,
}


/// Decides where the record goes, from the candidates and the choice of the caller.
///
/// # Inputs
/// - `bibliography`: the library.
/// - `plan`: the plan, with its candidates and conflicts.
/// - `choice`: the choice of the caller.
/// - `diagnostics`: receives a warning when nothing speaks for the chosen entry.
///
/// # Output
/// Returns the [`Target`].
///
/// # Errors
/// Returns [`Failure`] when the chosen key names no entry or several.
fn _chooseTarget(bibliography: &Bibliography, plan: &Plan, choice: &Choice, diagnostics: &mut Vec<Diagnostic>) -> Result<Target, Failure> {
	let exact: Vec<&Candidate> = plan.candidates.iter().filter(|c| c.isExact).collect();
	return match choice {
		Choice::Key(key) => match bibliography.getPositions(key)[..] {
			[position] => {
				if ! plan.candidates.iter().any(|c| c.position == position) {
					diagnostics.push(buildWarning("add.unlikeEntry", "nothing in this entry says that it is the work of the record").attachEntry(key.as_str()));
				}
				Ok(Target::Entry(position))
			}
			[] => Err(buildFailure("add.noSuchKey", format!("there is no entry with the key {key:?}"))),
			_ => Err(buildFailure("add.ambiguousKey", format!("several entries have the key {key:?}: give them different keys first"))),
		},
		Choice::New => match exact.iter().filter(|c| c.conflicts.is_empty()).collect::<Vec<_>>()[..] {
			[] => Ok(Target::New),
			[only] => Ok(Target::Entry(only.position)),
			_ => Ok(Target::Undecided),
		},
		Choice::Undecided if ! plan.conflicts.is_empty() => Ok(Target::Undecided),
		Choice::Undecided => match exact[..] {
			[only] if only.conflicts.is_empty() => Ok(Target::Entry(only.position)),
			[] if plan.candidates.is_empty() => Ok(Target::New),
			_ => Ok(Target::Undecided),
		},
	};
}


/// Makes the plan that of a new entry.
///
/// # Inputs
/// - `bibliography`: the library, whose keys are taken.
/// - `record`: the entry to add.
/// - `plan`: receives the status, the key, the additions, and the edit.
/// - `diagnostics`: receives a warning when the key is not a generated one.
///
/// # Errors
/// Returns [`Failure`] when no key can be generated and that of the record is taken, or when every suffix is taken.
fn _planNew(bibliography: &Bibliography, mut record: Entry, plan: &mut Plan, diagnostics: &mut Vec<Diagnostic>) -> Result<(), Failure> {
	let own = Bibliography::new();
	let taken = KeySet::buildFromBibliography(bibliography);
	match generateKey(&record, &own, &taken) {
		Ok(key) => record.setKey(key),
		Err(error) if taken.hasKey(record.getKey().getStr()) => return Err(buildFailure("key.notGenerated", error.to_string())),
		Err(error) => diagnostics.push(buildWarning("key.notGenerated", error.to_string()).attachEntry(record.getKey().getStr())),
	}

	let mut total = Expansion::default();
	plan.status = PlanStatus::New;
	plan.key = Some(record.getKey().to_string());
	plan.additions = record.getFields().iter().map(|(name, value)| FieldChange { field: name.to_owned(), local: None, remote: getValueText(&own, value, &mut total) }).collect();
	plan.edits = vec![Edit::Append(record)];
	return Ok(());
}


/// Makes the plan that of an update of one entry.
///
/// # Inputs
/// - `bibliography`: the library.
/// - `position`: the position of the entry.
/// - `record`: the record.
/// - `replaced`: the fields to replace, by their name in the record.
/// - `plan`: receives the status, the key, the changes, and the edits.
/// - `diagnostics`: receives a note when the entry types differ.
fn _planUpdate(bibliography: &Bibliography, position: usize, record: &Entry, replaced: &BTreeSet<String>, plan: &mut Plan, diagnostics: &mut Vec<Diagnostic>) {
	let entry = &bibliography.getEntries()[position];
	let written = _readBack(record);
	let own = Bibliography::new();
	let mut total = Expansion::default();

	// The archive and the class belong to the identifier beside them, so they are not added to another one.
	let localEprint = getFieldText(bibliography, entry, "eprint", &mut total).filter(|t| ! t.trim().is_empty());
	let remoteEprint = getFieldText(&own, record, "eprint", &mut total);
	let isOtherEprint = ! replaced.contains("eprint") && matches!((&localEprint, &remoteEprint), (Some(a), Some(b)) if ! _isEquivalent("eprint", a, b));

	for (name, value) in record.getFields().iter() {
		if isOtherEprint && matches!(name, "archiveprefix" | "primaryclass") {
			continue;
		}
		let remote = getValueText(&own, written.get(name).unwrap_or(value), &mut total);
		let found = _findLocal(bibliography, entry, name, &remote, &mut total);
		let field = found.as_ref().map_or(name, |(field, _)| field.as_str()).to_owned();
		let local = found.map(|(_, text)| text);
		let list = match &local {
			None => &mut plan.additions,
			Some(text) => {
				let isEquivalent = _isEquivalent(&field, text, &remote);
				// A `date` says more than the year of the record.
				let isSame = *text == remote || (field == "date" && isEquivalent);
				if replaced.contains(name) && ! isSame {
					&mut plan.replacements
				} else if isEquivalent {
					continue;
				} else {
					plan.differences.push(FieldChange { field, local, remote });
					continue;
				}
			}
		};
		plan.edits.push(Edit::SetField { entry: position, name: field.clone(), value: value.clone() });
		list.push(FieldChange { field, local, remote });
	}

	let (local, remote) = (entry.getEntryType(), record.getEntryType());
	if ! remote.getStr().eq_ignore_ascii_case("misc") && ! remote.getStr().eq_ignore_ascii_case(local.getStr()) {
		let message = format!("the entry is of type {:?}, and the record of type {:?}: the type is kept", local.getStr().to_ascii_lowercase(), remote.getStr());
		diagnostics.push(buildInfo("add.typeDiffers", message).attachEntry(entry.getKey().getStr()));
	}
	plan.key = Some(entry.getKey().to_string());
	plan.status = if plan.edits.is_empty() { PlanStatus::Unchanged } else { PlanStatus::Update };
}


// --------------------------------------------------------------------------------------------- //
//                                          the record                                           //
// --------------------------------------------------------------------------------------------- //


/// Copies the record with its bibliographic fields only, and with the identifier that it was asked for with.
///
/// The identifier is added where the record has none of its kind, so that the entry is found again later.
///
/// # Inputs
/// - `incoming`: the record.
///
/// # Output
/// Returns the entry.
///
/// # Errors
/// Returns [`Failure`] when a field cannot be set.
fn _selectFields(incoming: &Incoming) -> Result<Entry, Failure> {
	let source = &incoming.entry;
	let mut record = Entry::new(source.getKey().clone(), source.getEntryType().clone());
	for (name, value) in source.getFields().iter() {
		let isBlank = value.getTextValue().is_some_and(|t| t.trim().is_empty());
		if importedFields.contains(&name) && ! isBlank {
			record.add(name, value.clone()).map_err(Diagnostic::from)?;
		}
	}
	if ! record.getWorkIds().iter().any(|id| id.getKind() == incoming.asked.getKind()) {
		let fields = match &incoming.asked {
			WorkId::Doi(doi) => vec![("doi", doi.clone())],
			WorkId::Arxiv { .. } => vec![("eprint", incoming.asked.to_string()), ("archiveprefix", "arXiv".to_owned())],
			WorkId::Bibcode(code) => vec![("adsurl", format!("https://scixplorer.org/abs/{}/abstract", code.replace('&', "%26")))],
		};
		for (name, value) in fields {
			record.set(name, value).map_err(Diagnostic::from)?;
		}
	}
	return Ok(record);
}


/// Reads the fields to replace, which must be in the record.
///
/// # Inputs
/// - `record`: the record.
/// - `fields`: the names given by the caller, in any case, as the record or as the library calls them.
///
/// # Output
/// Returns the names of the fields in the record.
///
/// # Errors
/// Returns [`Failure`] for a name that the record does not have.
fn _checkReplaceFields(record: &Entry, fields: &[String]) -> Result<BTreeSet<String>, Failure> {
	let mut found = BTreeSet::new();
	for field in fields {
		let name = field.trim().to_ascii_lowercase();
		let other = otherNames.iter().find(|(remote, local)| *local == name && record.get(remote).is_some()).map(|(remote, _)| *remote);
		if record.get(&name).is_some() {
			found.insert(name);
		} else if let Some(other) = other {
			found.insert(other.to_owned());
		} else {
			let names: Vec<&str> = record.getFields().iter().map(|(n, _)| n).collect();
			return Err(buildFailure("add.noSuchField", format!("the record has no field {field:?} to take: it has {}", names.join(", "))));
		}
	}
	return Ok(found);
}


/// Gives the record as it will read once it is written to BibTeX, which may move a particle such as `de` out of a family name, for example.
///
/// Without this, a value that was written before would look different from the same value in the record.
///
/// # Inputs
/// - `record`: the record.
///
/// # Output
/// Returns the entry that reads back, or `record` itself when it cannot be written; writing it then fails later, with its reasons.
fn _readBack(record: &Entry) -> Entry {
	let mut own = Bibliography::new();
	own.push(record.clone());
	let options = RenderOptions { allowLoss: LossPolicy::AllowAll, ..RenderOptions::default() };
	let read = render(&own, Format::Bibtex, &options).and_then(|text| parse(&text.value, Format::Bibtex, &ParseOptions { permissive: true, ..ParseOptions::default() }));
	return read.ok().and_then(|read| read.value.getEntries().first().cloned()).unwrap_or_else(|| record.clone());
}


// --------------------------------------------------------------------------------------------- //
//                                            matching                                           //
// --------------------------------------------------------------------------------------------- //


/// Finds the entries that may describe the work of the record.
///
/// # Inputs
/// - `bibliography`: the library.
/// - `record`: the record.
/// - `ids`: every identifier of the record.
///
/// # Output
/// Returns the candidates, in the order of the library.
fn _findCandidates(bibliography: &Bibliography, record: &Entry, ids: &[WorkId]) -> Vec<Candidate> {
	let mut plain = record.clone();
	if let Some(title) = record.get("title").and_then(FieldValue::getTextValue) {
		// A service may give a formula as MathML, which says nothing about the title.
		let _ = plain.set("title", _dropTags(title));
	}
	let likenesses = compareWithAll(bibliography, &plain);
	let own = Bibliography::new();
	let isRemotePublished = _isPublished(&own, record, ids);
	let isRemotePreprint = ! isRemotePublished && ids.iter().any(|id| id.getKind() == "arxiv");

	let mut found = Vec::new();
	for (position, (entry, likeness)) in bibliography.getEntries().iter().zip(&likenesses).enumerate() {
		let localIds = entry.getWorkIds();
		let (mut evidence, mut conflicts) = _compareIds(&localIds, ids);
		let isExact = ! evidence.is_empty();
		// One side may name the collaboration, and the other its first member.
		let isOtherAuthor = likeness.firstAuthor == Some(false) && _isByGroup(entry) == _isByGroup(record);
		let isLikely = likeness.titlesAlike == Some(true) && ! isOtherAuthor;
		if ! isExact && ! isLikely {
			continue;
		}

		_addLikeness(likeness, isExact, &mut evidence, &mut conflicts);
		let isLocalPublished = _isPublished(bibliography, entry, &localIds);
		let isLocalPreprint = ! isLocalPublished && localIds.iter().any(|id| id.getKind() == "arxiv");
		if isLocalPreprint && isRemotePublished {
			conflicts.push(Finding { kind: "publicationVersion", detail: "the library has the preprint, and the record is of the published version".to_owned() });
		} else if isRemotePreprint && isLocalPublished && ! isExact {
			conflicts.push(Finding { kind: "publicationVersion", detail: "the library has the published version, and the record is of a preprint".to_owned() });
		}
		found.push(Candidate { position, key: entry.getKey().to_string(), isExact, evidence, conflicts });
	}
	return found;
}


/// Whether an entry names a group, such as a collaboration, where others name their first author.
///
/// # Inputs
/// - `entry`: the entry.
///
/// # Output
/// Returns `true` when the first author is a literal name or a collaboration, or when there is a collaboration and no author.
fn _isByGroup(entry: &Entry) -> bool {
	return match entry.get("author") {
		Some(FieldValue::Names(list)) => match list.getNames().first() {
			Some(Person::Literal(_)) => true,
			// Without braces, BibTeX reads `ATLAS Collaboration` as a person.
			Some(Person::Personal(name)) => name.getFamily().to_lowercase().contains("collaboration"),
			None => entry.get("collaboration").is_some(),
		},
		Some(_) => false,
		None => entry.get("collaboration").is_some(),
	};
}


/// Compares the identifiers of an entry with those of the record.
///
/// # Inputs
/// - `local`: the identifiers of the entry.
/// - `remote`: those of the record.
///
/// # Output
/// Returns the identifiers that agree, and those that conflict.
/// A kind conflicts when both sides have it and no two values agree, or when two versions of one arXiv paper are named.
fn _compareIds(local: &[WorkId], remote: &[WorkId]) -> (Vec<Finding>, Vec<Finding>) {
	let (mut evidence, mut conflicts) = (Vec::new(), Vec::new());
	for kind in ["doi", "arxiv", "bibcode"] {
		let a: Vec<&WorkId> = local.iter().filter(|id| id.getKind() == kind).collect();
		let b: Vec<&WorkId> = remote.iter().filter(|id| id.getKind() == kind).collect();
		if a.is_empty() || b.is_empty() {
			continue;
		}
		let Some((x, _)) = a.iter().flat_map(|x| b.iter().map(move |y| (x, y))).find(|(x, y)| x.isSameWork(y)) else {
			conflicts.push(Finding { kind, detail: format!("the library has {}, and the record {}", a[0], b[0]) });
			continue;
		};
		evidence.push(Finding { kind, detail: format!("the same: {x}") });
		let versions = |ids: &[&WorkId]| ids.iter().filter_map(|id| if let WorkId::Arxiv { version, .. } = id { *version } else { None }).collect::<BTreeSet<u32>>();
		let (p, q) = (versions(&a), versions(&b));
		if let (Some(p), Some(q), true) = (p.first(), q.first(), p.is_disjoint(&q)) {
			conflicts.push(Finding { kind: "arxivVersion", detail: format!("the library has version {p}, and the record version {q}") });
		}
	}
	return (evidence, conflicts);
}


/// Adds what titles, names, and numbers say.
///
/// With an identifier in common, other values that differ are no conflict: they are differences between fields.
///
/// # Inputs
/// - `likeness`: how the entry compares with the record.
/// - `isExact`: whether they share an identifier.
/// - `evidence`: receives what speaks for the entry.
/// - `conflicts`: receives what speaks against it.
fn _addLikeness(likeness: &Likeness, isExact: bool, evidence: &mut Vec<Finding>, conflicts: &mut Vec<Finding>) {
	if likeness.titlesAlike == Some(true) {
		evidence.push(Finding { kind: "title", detail: "the same, or nearly".to_owned() });
	}
	if likeness.titlesDisagree {
		conflicts.push(Finding { kind: "title", detail: "the titles have little in common".to_owned() });
	}
	if likeness.isWholeAndPart {
		conflicts.push(Finding { kind: "entryType", detail: "one is a whole book, and the other a part of one".to_owned() });
	}
	match (likeness.authors, likeness.firstAuthor) {
		(Some(true), _) => evidence.push(Finding { kind: "authors", detail: "the same".to_owned() }),
		(_, Some(true)) => evidence.push(Finding { kind: "authors", detail: "the same first author".to_owned() }),
		_ => {}
	}
	for (kind, equal) in [("year", likeness.year), ("volume", likeness.volume), ("pages", likeness.pages)] {
		match equal {
			Some(true) => evidence.push(Finding { kind, detail: "the same".to_owned() }),
			Some(false) if ! isExact => conflicts.push(Finding { kind, detail: "different".to_owned() }),
			_ => {}
		}
	}
}


/// Whether an entry describes a published version, and not only a preprint: it has a DOI of its own, or names a journal or a book.
///
/// # Inputs
/// - `bibliography`: the bibliography that resolves the macros of `entry`.
/// - `entry`: the entry.
/// - `ids`: its identifiers.
///
/// # Output
/// Returns `true` for a published version.
/// A journal whose name holds `arXiv`, as ADS gives it, does not count.
fn _isPublished(bibliography: &Bibliography, entry: &Entry, ids: &[WorkId]) -> bool {
	let mut total = Expansion::default();
	let mut names = |field: &str| getFieldText(bibliography, entry, field, &mut total).is_some_and(|t| ! t.trim().is_empty() && ! t.to_lowercase().contains("arxiv"));
	return ids.iter().any(|id| id.getKind() == "doi") || ["journal", "journaltitle", "booktitle"].into_iter().any(&mut names);
}


/// Removes XML tags, such as `<i>` and `</mml:math>`.
///
/// # Inputs
/// - `text`: the text.
///
/// # Output
/// Returns the text with a space in place of each tag.
fn _dropTags(text: &str) -> String {
	let mut out = String::with_capacity(text.len());
	let mut rest = text;
	while let Some(start) = rest.find('<') {
		out.push_str(&rest[.. start]);
		rest = &rest[start ..];
		let isTag = rest[1 ..].starts_with(|c: char| c.is_ascii_alphabetic() || c == '/');
		match rest.find('>') {
			Some(end) if isTag => {
				out.push(' ');
				rest = &rest[end + 1 ..];
			}
			_ => {
				out.push('<');
				rest = &rest[1 ..];
			}
		}
	}
	out.push_str(rest);
	return out;
}


// --------------------------------------------------------------------------------------------- //
//                                      comparison of values                                     //
// --------------------------------------------------------------------------------------------- //


/// Finds the value of an entry that corresponds to a field of the record.
///
/// It is that of the field itself, of the same item under another name, of `pages` where it holds the article number, or of the `crossref` parent.
/// A blank value counts as missing.
///
/// # Inputs
/// - `bibliography`: the library.
/// - `entry`: the entry.
/// - `name`: the name of the field in the record.
/// - `remote`: its value in the record.
/// - `total`: what the expansions have used so far.
///
/// # Output
/// Returns the name of the field to compare or replace, and its text, or `None` when the entry lacks it.
fn _findLocal(bibliography: &Bibliography, entry: &Entry, name: &str, remote: &str, total: &mut Expansion) -> Option<(String, String)> {
	let mut read = |entry: &Entry, field: &str| getFieldText(bibliography, entry, field, total).filter(|t| ! t.trim().is_empty());
	let others = otherNames.iter().filter(|(field, _)| *field == name).map(|(_, other)| *other);
	for field in std::iter::once(name).chain(others) {
		if let Some(text) = read(entry, field) {
			return Some((field.to_owned(), text));
		}
	}
	// Some libraries keep the number of an article in `pages`, and some services give one as `pages`.
	let twin = match name {
		"eid" => "pages",
		"pages" => "eid",
		_ => "",
	};
	if let Some(text) = read(entry, twin).filter(|text| _isEquivalent("pages", text, remote)) {
		return Some((twin.to_owned(), text));
	}
	if ! inheritedFields.contains(&name) {
		return None;
	}
	let parent = getReferences(bibliography, entry, "crossref", total).into_iter().next()?;
	let parent = bibliography.getEntries().iter().find(|e| e.getKey().getStr().to_lowercase() == parent.to_lowercase())?;
	let mut read = |field: &str| getFieldText(bibliography, parent, field, total).filter(|t| ! t.trim().is_empty());
	let text = read(name).or_else(|| if name == "booktitle" { read("title") } else { None })?;
	return Some((name.to_owned(), text));
}


/// Whether two values of a field say the same, apart from how they are written.
///
/// # Inputs
/// - `field`: the name of the field in the library.
/// - `local`: the value in the library.
/// - `remote`: the value in the record.
///
/// # Output
/// Returns `true` when there is no difference worth a decision: another form of an identifier, one hyphen or two in a range of pages, or braces and spaces.
fn _isEquivalent(field: &str, local: &str, remote: &str) -> bool {
	let words = |text: &str| decodePlain(text).split_whitespace().collect::<Vec<_>>().join(" ");
	let sameId = |read: fn(&str) -> Option<WorkId>| matches!((read(local), read(remote)), (Some(a), Some(b)) if a.isSameWork(&b) && match (&a, &b) {
		(WorkId::Arxiv { version: Some(p), .. }, WorkId::Arxiv { version: Some(q), .. }) => p == q,
		_ => true,
	});
	let list = |text: &str| text.split([',', ';']).map(|v| v.chars().filter(|c| c.is_ascii_alphanumeric()).collect::<String>().to_ascii_uppercase()).filter(|v| ! v.is_empty()).collect::<BTreeSet<_>>();
	if words(local) == words(remote) {
		return true;
	}
	return match field {
		"doi" => sameId(WorkId::parseDoi),
		"eprint" => sameId(WorkId::parseArxiv),
		"adsurl" => sameId(WorkId::parseBibcode),
		"url" => sameId(WorkId::parse),
		"archiveprefix" | "eprinttype" => local.trim().eq_ignore_ascii_case(remote.trim()),
		"pages" | "eid" => {
			let range = |text: &str| text.replace(['–', '—', '−'], "-").split('-').map(str::trim).filter(|p| ! p.is_empty()).collect::<Vec<_>>().join("-");
			range(local) == range(remote)
		}
		// One edition of a journal or a book may have several numbers.
		"isbn" | "issn" => ! list(local).is_disjoint(&list(remote)),
		"date" => local.trim().split('-').next() == Some(remote.trim()),
		_ => false,
	};
}


// --------------------------------------------------------------------------------------------- //
//                                             tests                                             //
// --------------------------------------------------------------------------------------------- //


#[cfg(test)]
mod tests;


// --------------------------------------------------------------------------------------------- //
