//! Entries that describe one work: finding them, and, separately, resolving them.
//!
//! 1. [`findDuplicates`] only reports. It returns each [`DuplicateGroup`] with the reasons for it. Start here, and look at the groups.
//! 2. [`deduplicate()`](deduplicate()) resolves the groups as a [`DuplicatePolicy`] says, and returns a new bibliography together with what was removed.
//!
//! [`DetectOptions`] sets how alike two titles must be.
//! The match is a judgement from the data, so it can be wrong in either direction: check what was removed.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use serde::{Deserialize, Serialize};

use super::shared::{Collapsed, Keep, KeyChange, Prefer, collapse, buildFailure, getFieldText, fold, foldWords, getReferences, getSurname};
use crate::model::Expansion;
use crate::names::{parseName, splitNameList};
use crate::{Bibliography, Diagnostic, Entry, Failure, FieldValue, Person, Scheme};


// --------------------------------------------------------------------------------------------- //
//                                           detection                                           //
// --------------------------------------------------------------------------------------------- //


/// How similar two texts must be.
///
/// `threshold` is the similarity of titles, and of journal or book titles, from 0 to 1.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct DetectOptions {
	pub threshold: f64,
}


impl Default for DetectOptions {
	fn default() -> Self {
		return Self { threshold: 0.95 };
	}
}


// --------------------------------------------------------------------------------------------- //
//
/// Why entries were taken to be one work.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Reason {
	/// The same type and fields.
	Identical,
	Doi,
	Arxiv,
	/// The same year, names, and title, without conflicting volume, pages, or venue.
	/// Titles may differ slightly where a volume or first page agrees.
	/// Given names may be abbreviated or missing, and a list that ends in `others` may be shorter.
	Metadata,
}


// --------------------------------------------------------------------------------------------- //
//
/// Entries that seem to be one work.
///
/// # Fields
/// - `positions`: positions of the entries in the input, in ascending order.
/// - `keys`: citation keys of the entries, in the same order as `positions`.
/// - `reasons`: why the entries were taken to be one work.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DuplicateGroup {
	pub positions: Vec<usize>,
	pub keys: Vec<String>,
	pub reasons: BTreeSet<Reason>,
}


// --------------------------------------------------------------------------------------------- //
//
/// What the comparison uses of one entry.
///
/// # Fields
/// - `doi`: normalised DOI, if the entry has one.
/// - `arxiv`: arXiv identifier in lower case, without its version.
/// - `year`: year of the date, or of the `year` field, if any.
/// - `names`: the names of the first of `author`, `editor`, or `collaboration` that gives one.
/// - `truncated`: whether that list ends in `others`.
/// - `title`: the words and mathematical signs of the title, separated by spaces.
/// - `numbers`: numbers and roman numerals of the title, which tell parts of a series apart.
/// - `venue`: folded journal title, or else booktitle.
/// - `volume`: folded volume.
/// - `pages`: folded first page only.
/// - `parts`: [`partFields`], in their order.
/// - `parents`: lower-case keys named by `crossref` and `xdata`.
/// - `content`: entry type and fields, for finding identical entries.
struct Record {
	doi: Option<String>,
	arxiv: Option<String>,
	year: Option<String>,
	names: Vec<Name>,
	truncated: bool,
	title: Vec<char>,
	numbers: Vec<String>,
	venue: Vec<char>,
	volume: Option<String>,
	pages: Option<String>,
	parts: [Option<String>; 4],
	parents: Vec<String>,
	content: Option<String>,
}


/// The folded words of one name: those of the surname, and those of the given names.
struct Name {
	surname: String,
	given: Vec<String>,
}


/// Fields that tell apart works that otherwise look alike.
const partFields: [&str; 4] = ["chapter", "number", "eid", "edition"];


/// Above this length titles are only compared for equality, which bounds the time.
const maxFuzzy: usize = 1000;


// --------------------------------------------------------------------------------------------- //
//
/// The groups of entries that seem to be one work, by first position.
/// Citation keys are not compared.
///
/// Entries share a bucket when they have the same content, DOI, arXiv identifier, or year with a first surname (or with a title, if they have no surname).
/// Within each bucket, every pair is tested with `_getReason` and joined into a cluster.
/// Two clusters merge only when no member of one clashes with a member of the other, by `_isExcluded`, or, for a metadata match, by a difference in names, volume, or pages.
///
/// # Inputs
/// - `bibliography`: bibliography to search.
///   It is not changed.
/// - `options`: how similar titles must be.
///
/// # Output
/// Returns one [`DuplicateGroup`] for each cluster of two or more entries, ordered by the first position of each group.
pub fn findDuplicates(bibliography: &Bibliography, options: &DetectOptions) -> Vec<DuplicateGroup> {
	let entries = bibliography.getEntries();
	let mut total = Expansion::default();
	let records: Vec<Record> = entries.iter().map(|e| _buildRecord(bibliography, e, &mut total)).collect();

	let mut buckets: BTreeMap<(Reason, String), Vec<usize>> = BTreeMap::new();
	for (i, r) in records.iter().enumerate() {
		let mut put = |reason, key: String| buckets.entry((reason, key)).or_default().push(i);
		if let Some(content) = &r.content {
			put(Reason::Identical, content.clone());
		}
		if let Some(doi) = &r.doi {
			put(Reason::Doi, doi.clone());
		}
		if let Some(arxiv) = &r.arxiv {
			put(Reason::Arxiv, arxiv.clone());
		}
		if let Some(year) = &r.year {
			let who = match r.names.first() {
				Some(name) => format!("name {}", name.surname),
				None => format!("title {}", r.title.iter().collect::<String>()),
			};
			put(Reason::Metadata, format!("{year} {who}"));
		}
	}

	// Each entry starts in its own cluster; `of` says in which one it is.
	let mut of: Vec<usize> = (0 .. entries.len()).collect();
	let mut clusters: HashMap<usize, (Vec<usize>, BTreeSet<Reason>)> = HashMap::new();
	for ((bucket, _), members) in &buckets {
		for (n, &i) in members.iter().enumerate() {
			for &j in &members[n + 1..] {
				if of[i] == of[j] {
					continue;
				}
				let Some(found) = _getReason(&records[i], &records[j], *bucket, options.threshold) else {
					continue;
				};
				let (a, b) = (of[i], of[j]);
				let list = |c: usize| clusters.get(&c).map_or(vec![c], |x| x.0.clone());
				let (left, right) = (list(a), list(b));
				// Whole clusters must be compatible, or a chain of likenesses would join entries that are plainly different. `_isExcluded` includes titles that differ in a number, sign, or word.
				let clash = left.iter().any(|&x| right.iter().any(|&y| _isExcluded(entries, &records, x, y) || (found == Reason::Metadata && (isMisplaced(&records[x], &records[y]) || ! hasSameNames(&records[x], &records[y])))));
				if clash {
					continue;
				}
				let mut merged = clusters.remove(&a).map_or(BTreeSet::new(), |x| x.1);
				merged.extend(clusters.remove(&b).map_or(BTreeSet::new(), |x| x.1));
				merged.insert(found);
				for &y in &right {
					of[y] = a;
				}
				let mut all = left;
				all.extend(right);
				all.sort_unstable();
				clusters.insert(a, (all, merged));
			}
		}
	}

	let mut groups: Vec<DuplicateGroup> = clusters.into_values().map(|(positions, reasons)| DuplicateGroup { keys: positions.iter().map(|&i| entries[i].getKey().to_string()).collect(), positions, reasons }).collect();
	groups.sort_by_key(|g| g.positions[0]);
	return groups;
}


/// Whether two entries are plainly different works: their DOIs or arXiv identifiers differ, or both their titles and their names do.
///
/// # Inputs
/// - `bibliography`: bibliography that the entries belong to.
/// - `first`: one entry.
/// - `second`: the other entry.
///
/// # Output
/// Returns `false` when a value that would tell them apart is missing.
pub(super) fn isDistinctWork(bibliography: &Bibliography, first: &Entry, second: &Entry) -> bool {
	let mut total = Expansion::default();
	let a = _buildRecord(bibliography, first, &mut total);
	let b = _buildRecord(bibliography, second, &mut total);
	let otherTitle = ! a.title.is_empty() && ! b.title.is_empty() && (a.numbers != b.numbers || ! _hasSameWords(&a.title, &b.title));
	return isDifferent(&a.doi, &b.doi) || isDifferent(&a.arxiv, &b.arxiv) || (otherTitle && ! hasSameNames(&a, &b));
}


// --------------------------------------------------------------------------------------------- //
//
/// How an entry of a library compares with another entry, identifiers left aside.
///
/// A member is `None` where one of the two lacks what is compared.
///
/// # Fields
/// - `titlesAlike`: whether the titles are nearly the same, with the same numbers, or one starts with the other.
/// - `titlesDisagree`: whether the titles have little in common.
/// - `authors`: whether the names can be those of one work.
/// - `firstAuthor`: whether the first surnames are equal.
/// - `year`, `volume`, `pages`: whether these are equal, the last by the first page.
/// - `isWholeAndPart`: whether one is a book or proceedings, and the other a part of one.
pub(super) struct Likeness {
	pub titlesAlike: Option<bool>,
	pub titlesDisagree: bool,
	pub authors: Option<bool>,
	pub firstAuthor: Option<bool>,
	pub year: Option<bool>,
	pub volume: Option<bool>,
	pub pages: Option<bool>,
	pub isWholeAndPart: bool,
}


/// Compares `other` with every entry of `bibliography`.
///
/// # Inputs
/// - `bibliography`: the library.
/// - `other`: an entry that does not belong to it, and refers to none of its macros.
///
/// # Output
/// Returns one [`Likeness`] for each entry, in order.
pub(super) fn compareWithAll(bibliography: &Bibliography, other: &Entry) -> Vec<Likeness> {
	const alikeTitles: f64 = 0.9;
	const unlikeTitles: f64 = 0.5;
	// A shorter title may start another by chance.
	const shortestStart: usize = 20;

	let mut total = Expansion::default();
	let b = _buildRecord(&Bibliography::new(), other, &mut total);
	let equal = |x: &Option<String>, y: &Option<String>| x.as_ref().zip(y.as_ref()).map(|(x, y)| x == y);
	let compare = |entry: &Entry| {
		let a = _buildRecord(bibliography, entry, &mut total);
		let hasTitles = ! a.title.is_empty() && ! b.title.is_empty();
		let (short, long) = if a.title.len() <= b.title.len() { (&a.title, &b.title) } else { (&b.title, &a.title) };
		let isStart = short.len() >= shortestStart && long.starts_with(short) && long.get(short.len()).is_none_or(|&c| c == ' ');
		let hasNames = ! a.names.is_empty() && ! b.names.is_empty();
		return Likeness {
			titlesAlike: hasTitles.then(|| isStart || (a.numbers == b.numbers && _isSimilar(&a.title, &b.title, alikeTitles))),
			titlesDisagree: hasTitles && ! isStart && ! _isSimilar(&a.title, &b.title, unlikeTitles),
			authors: hasNames.then(|| hasSameNames(&a, &b)),
			firstAuthor: hasNames.then(|| a.names[0].surname == b.names[0].surname),
			year: equal(&a.year, &b.year),
			volume: equal(&a.volume, &b.volume),
			pages: equal(&a.pages, &b.pages),
			isWholeAndPart: _isWholeAndPart(entry, other),
		};
	};
	return bibliography.getEntries().iter().map(compare).collect();
}


/// Whether one entry is a whole work (book or proceedings) and the other a part of one.
///
/// # Inputs
/// - `a`: one entry.
/// - `b`: the other entry.
///
/// # Output
/// Returns `true` when their types say so.
fn _isWholeAndPart(a: &Entry, b: &Entry) -> bool {
	let kind = |e: &Entry| e.getEntryType().getStr().to_ascii_lowercase();
	let whole = |k: &str| matches!(k, "book" | "proceedings");
	let part = |k: &str| matches!(k, "inbook" | "incollection" | "inproceedings" | "conference");
	let (p, q) = (kind(a), kind(b));
	return (whole(&p) && part(&q)) || (whole(&q) && part(&p));
}


/// Gathers what the comparison uses of `entry`.
///
/// Identifiers are normalised, and the text of the fields is folded for comparison.
///
/// # Inputs
/// - `bibliography`: bibliography that `entry` belongs to, for resolving values and references.
/// - `entry`: the entry to read.
/// - `total`: expansion state shared by the values read, passed on to [`getFieldText`] and [`getReferences`].
///
/// # Output
/// Returns the [`Record`] of `entry`.
fn _buildRecord(bibliography: &Bibliography, entry: &Entry, total: &mut Expansion) -> Record {
	let identifiers = entry.identifiers();
	let identifier = |scheme| identifiers.iter().find(|i| *i.getScheme() == scheme).map(|i| i.getNormalised());
	let arxiv = identifier(Scheme::Arxiv).map(|id| {
		let id = id.to_ascii_lowercase();
		let id = id.strip_prefix("arxiv:").unwrap_or(&id);
		return match id.rsplit_once('v') {
			Some((head, v)) if ! v.is_empty() && v.bytes().all(|b| b.is_ascii_digit()) => head.to_owned(),
			_ => id.to_owned(),
		};
	});
	let title = getFieldText(bibliography, entry, "title", total).map(|t| _foldTitleWords(&t)).unwrap_or_default();
	let mut text = |name: &str| getFieldText(bibliography, entry, name, total).map(|t| foldWords(&t)).filter(|t| ! t.is_empty());
	let year = entry.getDate().map(|d| d.getYear().to_string()).or_else(|| text("year"));
	let venue = text("journal").or_else(|| text("booktitle"));
	let volume = text("volume");
	// The first page only: `1--5` and `1` do not conflict.
	let pages = text("pages").and_then(|p| p.split(' ').next().map(str::to_owned));
	let parts = partFields.map(&mut text);
	let (names, truncated) = ["author", "editor", "collaboration"].into_iter().map(|field| _getNames(bibliography, entry, field)).find(|(names, _)| ! names.is_empty()).unwrap_or_default();
	let content = (! entry.getFields().isEmpty()).then(|| {
		let fields: BTreeMap<String, String> = entry.getFields().iter().map(|(n, v)| (n.to_ascii_lowercase(), format!("{v:?}"))).collect();
		return format!("{} {fields:?}", entry.getEntryType().getStr().to_ascii_lowercase());
	});
	return Record { doi: identifier(Scheme::Doi), arxiv, year, names, truncated, numbers: title.split(' ').filter(|w| _isNumeral(w)).map(str::to_owned).collect(), title: title.chars().collect(), venue: venue.unwrap_or_default().chars().collect(), volume, pages, parts, parents: ["crossref", "xdata"].into_iter().flat_map(|f| getReferences(bibliography, entry, f, total)).map(|k| k.to_lowercase()).collect(), content };
}


/// Like [`foldWords`], but keeps mathematical signs and relations as words.
/// A hyphen between letters or digits joins words and is not a sign.
///
/// # Inputs
/// - `text`: the title as written in the entry.
///
/// # Output
/// The folded words and signs, separated by single spaces.
fn _foldTitleWords(text: &str) -> String {
	let chars: Vec<char> = fold(text).chars().collect();
	let mut words: Vec<String> = Vec::new();
	let mut word = String::new();
	for (i, &c) in chars.iter().enumerate() {
		if c.is_alphanumeric() && ! matches!(c, '⁺' | '⁻') {
			word.push(c);
			continue;
		}
		if ! word.is_empty() {
			words.push(std::mem::take(&mut word));
		}
		let joins = |j: Option<usize>| j.and_then(|j| chars.get(j)).is_some_and(|c| c.is_alphanumeric());
		let sign = match c {
			'-' if joins(i.checked_sub(1)) && joins(Some(i + 1)) => None,
			'-' | '−' | '⁻' => Some('-'),
			'+' | '⁺' => Some('+'),
			'<' | '>' | '=' | '≤' | '≥' | '≪' | '≫' | '±' | '∓' | '≠' | '≈' | '≃' | '∼' | '→' | '↔' => Some(c),
			_ => None,
		};
		words.extend(sign.map(String::from));
	}
	if ! word.is_empty() {
		words.push(word);
	}
	return words.join(" ");
}


/// Whether a word contains a digit or is a roman numeral from `i` to `xii`.
///
/// # Inputs
/// - `word`: a word of a title.
///
/// # Output
/// Returns `true` when the word has an ASCII digit or is one of the listed roman numerals.
fn _isNumeral(word: &str) -> bool {
	const romanNumerals: [&str; 12] = ["i", "ii", "iii", "iv", "v", "vi", "vii", "viii", "ix", "x", "xi", "xii"];
	return word.chars().any(|c| c.is_ascii_digit()) || romanNumerals.contains(&word);
}


/// The names of one field, folded for comparison.
/// A name without a surname is left out.
///
/// # Inputs
/// - `bibliography`: bibliography that resolves a macro in the field.
/// - `entry`: the entry to read.
/// - `field`: `author`, `editor`, or `collaboration`.
///
/// # Output
/// Returns the names, and whether the list ends in `others`.
fn _getNames(bibliography: &Bibliography, entry: &Entry, field: &str) -> (Vec<Name>, bool) {
	let (people, truncated): (Vec<Person>, bool) = match entry.get(field) {
		Some(FieldValue::Names(list)) => (list.getNames().to_vec(), list.isTruncated()),
		Some(value) => {
			let text = bibliography.resolve(value).unwrap_or_default();
			let parts = splitNameList(field, &text);
			let truncated = parts.last().is_some_and(|part| *part == "others");
			(parts.iter().take(parts.len() - usize::from(truncated)).filter_map(|part| parseName(part, field == "collaboration").ok()).collect(), truncated)
		}
		None => (Vec::new(), false),
	};
	let names = people
		.iter()
		.map(|person| {
			let given = match person {
				Person::Personal(name) => name.getGiven().map(foldWords).unwrap_or_default(),
				Person::Literal(_) => String::new(),
			};
			return Name { surname: foldWords(&getSurname(person)), given: given.split_whitespace().map(str::to_owned).collect() };
		})
		.filter(|name| ! name.surname.is_empty())
		.collect();
	return (names, truncated);
}


/// Gives the reason of `bucket` when two records match under it.
///
/// `Identical` always matches, since the bucket already compares content.
/// `Doi` and `Arxiv` match when a title is missing or when the titles are alike at `threshold`, capped at 0.8.
/// `Metadata` needs a title that is equal or corroborated and alike at `threshold`, no difference in volume or first page, and venues that are missing or alike.
///
/// # Inputs
/// - `a`: first record.
/// - `b`: second record.
/// - `bucket`: the kind of match under which the two records share a bucket.
/// - `threshold`: similarity required of titles, from 0 to 1.
///
/// # Output
/// Returns `Some(bucket)` when the records match, or `None` otherwise.
fn _getReason(a: &Record, b: &Record, bucket: Reason, threshold: f64) -> Option<Reason> {
	let titles = |t: f64| _isSimilar(&a.title, &b.title, t);
	let matched = match bucket {
		Reason::Identical => true,
		// A DOI can stand on a book and its chapters, so the titles must not disagree.
		Reason::Doi | Reason::Arxiv => a.title.is_empty() || b.title.is_empty() || titles(threshold.min(0.8)),
		Reason::Metadata => ! a.title.is_empty() && hasSameNames(a, b) && (a.title == b.title || (_isCorroborated(a, b) && titles(threshold))) && ! isMisplaced(a, b) && (a.venue.is_empty() || b.venue.is_empty() || _isSimilar(&a.venue, &b.venue, threshold)),
	};
	return matched.then_some(bucket);
}


/// Whether two titles are alike.
///
/// Titles are alike when one minus the Levenshtein distance over the longer length is at least `threshold`.
/// Titles longer than [`maxFuzzy`] are only alike when equal.
///
/// # Inputs
/// - `a`: first title, as characters.
/// - `b`: second title, as characters.
/// - `threshold`: smallest similarity that counts as alike, from 0 to 1.
///
/// # Output
/// Returns `true` when the titles are alike.
fn _isSimilar(a: &[char], b: &[char], threshold: f64) -> bool {
	let longest = a.len().max(b.len());
	if a == b {
		return true;
	}
	let allowed = ((1.0 - threshold) * longest as f64 + 1e-9).floor() as usize;
	if longest > maxFuzzy || a.len().abs_diff(b.len()) > allowed {
		return false;
	}
	// One row of the distance table at a time. Stop once no cell can stay within `allowed`.
	let mut row: Vec<usize> = (0 ..= b.len()).collect();
	for (i, &x) in a.iter().enumerate() {
		let mut diagonal = row[0];
		row[0] = i + 1;
		for (j, &y) in b.iter().enumerate() {
			let next = (diagonal + usize::from(x != y)).min(row[j] + 1).min(row[j + 1] + 1);
			diagonal = row[j + 1];
			row[j + 1] = next;
		}
		if row.iter().min().is_some_and(|&m| m > allowed) {
			return false;
		}
	}
	return row[b.len()] <= allowed;
}


/// Whether something besides year, name, and title agrees: volume, first page, eid, DOI, or arXiv identifier.
///
/// # Inputs
/// - `a`: first record.
/// - `b`: second record.
///
/// # Output
/// Returns `true` when at least one of those values is present in both records and is equal.
fn _isCorroborated(a: &Record, b: &Record) -> bool {
	let agree = |x: &Option<String>, y: &Option<String>| x.is_some() && x == y;
	return agree(&a.volume, &b.volume) || agree(&a.pages, &b.pages) || agree(&a.parts[2], &b.parts[2]) || agree(&a.doi, &b.doi) || agree(&a.arxiv, &b.arxiv);
}


/// What rules out that two entries are one work, whatever else they share.
///
/// Entries are excluded when their DOIs or arXiv identifiers differ, when one names the other by `crossref` or `xdata`, when a whole work (book or proceedings) is paired with a part of a work, when a part field differs, or when their titles differ in words or numbers.
///
/// # Inputs
/// - `entries`: all entries of the bibliography, in position order.
/// - `records`: the [`Record`] of each entry in `entries`.
/// - `i`: position of the first entry.
/// - `j`: position of the second entry.
///
/// # Output
/// Returns `true` when the two entries must not be taken as one work.
fn _isExcluded(entries: &[Entry], records: &[Record], i: usize, j: usize) -> bool {
	let (a, b) = (&records[i], &records[j]);
	let child = |x: &Record, y: usize| x.parents.contains(&entries[y].getKey().getStr().to_lowercase());
	return isDifferent(&a.doi, &b.doi) || isDifferent(&a.arxiv, &b.arxiv) || child(a, j) || child(b, i) || _isWholeAndPart(&entries[i], &entries[j]) || a.parts.iter().zip(&b.parts).any(|(x, y)| isDifferent(x, y)) || (! a.title.is_empty() && ! b.title.is_empty() && (a.numbers != b.numbers || ! _hasSameWords(&a.title, &b.title)));
}


/// Whether the words of two titles correspond, one to one.
///
/// # Inputs
/// - `a`: first title, as produced by [`_foldTitleWords`].
/// - `b`: second title, as produced by [`_foldTitleWords`].
///
/// # Output
/// Returns `true` when the titles are equal, when their words join to the same text, or when they have the same number of words and each pair satisfies [`_isSameWord`].
fn _hasSameWords(a: &[char], b: &[char]) -> bool {
	if a == b {
		return true;
	}
	let (a, b): (String, String) = (a.iter().collect(), b.iter().collect());
	let (x, y): (Vec<&str>, Vec<&str>) = (a.split(' ').collect(), b.split(' ').collect());
	// `gamma ray` and `gammaray` are one.
	return x.concat() == y.concat() || (x.len() == y.len() && x.iter().zip(&y).all(|(a, b)| _isSameWord(a, b)));
}


/// Whether two words are one word, spelt differently or slightly mistyped.
/// Short words and replaced letters are never taken for mistakes: `gev` is not `tev`, and `proton` is not `photon`.
///
/// # Inputs
/// - `a`: first word, as produced by [`_foldTitleWords`].
/// - `b`: second word, as produced by [`_foldTitleWords`].
///
/// # Output
/// Returns `true` when the words are equal after `z` is read as `s` and `our` as `or`.
/// Also `true` when one word has one letter more, which is either a final `s` after at least four letters, or another letter after the first in a word of at least eight letters.
/// Also `true` when two neighbouring letters are exchanged in a word of at least eight letters.
fn _isSameWord(a: &str, b: &str) -> bool {
	let spelling = |w: &str| w.replace('z', "s").replace("our", "or");
	let (a, b) = (spelling(a), spelling(b));
	if a == b {
		return true;
	}
	let a: Vec<char> = a.chars().collect();
	let b: Vec<char> = b.chars().collect();
	let (short, long) = if a.len() <= b.len() { (a, b) } else { (b, a) };
	let at = short.iter().zip(&long).take_while(|(x, y)| x == y).count();
	return if long.len() == short.len() + 1 {
		// A plural, or one letter left out of a long word, though not its first, which can negate it.
		let plural = short.len() >= 4 && at == short.len() && long[at] == 's';
		plural || (short.len() >= 8 && at > 0 && short[at..] == long[at + 1..])
	} else {
		// Two neighbouring letters exchanged in a long word.
		short.len() == long.len() && short.len() >= 8 && at + 1 < short.len() && short[at] == long[at + 1] && short[at + 1] == long[at] && short[at + 2..] == long[at + 2..]
	};
}


// --------------------------------------------------------------------------------------------- //
//                                     comparison of records                                     //
// --------------------------------------------------------------------------------------------- //


/// Whether two name lists can be those of one work.
///
/// Surnames must be equal.
/// Given names are compared in turn, as far as both have them: two that are spelt out must be equal, and otherwise their initials.
/// The lists have the same length, unless the shorter one ends in `others`.
///
/// # Inputs
/// - `a`: first record.
/// - `b`: second record.
///
/// # Output
/// Returns `true` also when one of the records has no names.
fn hasSameNames(a: &Record, b: &Record) -> bool {
	if a.names.is_empty() || b.names.is_empty() {
		return true;
	}
	let (x, y) = (a.names.len(), b.names.len());
	let lengths = x == y || (x < y && a.truncated) || (y < x && b.truncated);
	let sameGiven = |p: &String, q: &String| if p.chars().count() > 1 && q.chars().count() > 1 { p == q } else { p.chars().next() == q.chars().next() };
	return lengths && a.names.iter().zip(&b.names).all(|(m, n)| m.surname == n.surname && m.given.iter().zip(&n.given).all(|(p, q)| sameGiven(p, q)));
}


// --------------------------------------------------------------------------------------------- //
//
/// Whether two optional values are both present and differ.
///
/// # Inputs
/// - `a`: first value.
/// - `b`: second value.
///
/// # Output
/// Returns `true` only when both are `Some` and unequal.
/// A missing value never differs.
fn isDifferent<T: PartialEq>(a: &Option<T>, b: &Option<T>) -> bool {
	return matches!((a, b), (Some(x), Some(y)) if x != y);
}


// --------------------------------------------------------------------------------------------- //
//
/// Whether the volume or the first page differs.
///
/// # Inputs
/// - `a`: first record.
/// - `b`: second record.
///
/// # Output
/// Returns `true` when the volumes, or the first pages, are both present and differ.
fn isMisplaced(a: &Record, b: &Record) -> bool {
	return isDifferent(&a.volume, &b.volume) || isDifferent(&a.pages, &b.pages);
}


// --------------------------------------------------------------------------------------------- //
//                                           resolution                                          //
// --------------------------------------------------------------------------------------------- //


/// What to do with a group of duplicates.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DuplicatePolicy {
	/// Fail if there is any.
	Error,
	/// Keep the first entry and drop the others.
	KeepFirst,
	/// Keep the last entry and drop the others.
	KeepLast,
	/// Unite the fields under the first key.
	/// Values that differ are an error unless `prefer` says which to keep.
	Combine,
}


// --------------------------------------------------------------------------------------------- //
//
/// The result of [`deduplicate`].
///
/// # Fields
/// - `bibliography`: copy of the input with the duplicates resolved.
/// - `groups`: the groups found by [`findDuplicates`].
/// - `removed`: the entries that were dropped or absorbed, as they were.
/// - `replaced`: the keys that were removed, each with the key that replaces it.
/// - `diagnostics`: messages about each entry that was removed or changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Deduplicated {
	pub bibliography: Bibliography,
	pub groups: Vec<DuplicateGroup>,
	pub removed: Vec<Entry>,
	pub replaced: Vec<KeyChange>,
	pub diagnostics: Vec<Diagnostic>,
}


// --------------------------------------------------------------------------------------------- //
//
/// Resolves the groups of [`findDuplicates`] as `policy` says.
///
/// [`DuplicatePolicy::Error`] fails when there is any group.
/// [`DuplicatePolicy::KeepFirst`] and [`DuplicatePolicy::KeepLast`] keep one entry of each group.
/// [`DuplicatePolicy::Combine`] unites the fields under the first key.
/// Values that differ are an error unless `prefer` says which to keep.
///
/// # Inputs
/// - `bibliography`: bibliography to resolve.
///   It is not changed; the result holds a copy.
/// - `detect`: how similar entries must be to count as duplicates.
/// - `policy`: what to do with each group.
/// - `prefer`: which conflicting value to keep when combining, or `None` to report the conflict as an error.
///
/// # Output
/// Returns the [`Deduplicated`] result: the resolved bibliography, the groups, the removed entries, the key changes, and the diagnostics.
///
/// # Errors
/// Returns [`Failure`] when `policy` is [`DuplicatePolicy::Error`] and there are groups, when combined entries conflict with no preference, or when a field cannot be set.
pub fn deduplicate(bibliography: &Bibliography, detect: &DetectOptions, policy: DuplicatePolicy, prefer: Option<Prefer>) -> Result<Deduplicated, Failure> {
	let groups = findDuplicates(bibliography, detect);
	let keep = match policy {
		DuplicatePolicy::Error if ! groups.is_empty() => {
			let list: Vec<String> = groups.iter().map(|g| g.keys.join(" = ")).collect();
			return Err(buildFailure("deduplicate.found", format!("duplicate entries: {}", list.join("; "))));
		}
		DuplicatePolicy::Error | DuplicatePolicy::KeepFirst => Keep::First,
		DuplicatePolicy::KeepLast => Keep::Last,
		DuplicatePolicy::Combine => Keep::Combine(prefer),
	};
	let positions: Vec<Vec<usize>> = groups.iter().map(|g| g.positions.clone()).collect();
	let mut diagnostics = Vec::new();
	let Collapsed { entries, removed, replaced } = collapse(bibliography, &positions, keep, &mut diagnostics)?;
	let mut out = bibliography.clone();
	*out.getEntriesMut() = entries;
	return Ok(Deduplicated { bibliography: out, groups, removed, replaced, diagnostics });
}


// --------------------------------------------------------------------------------------------- //
//                                             tests                                             //
// --------------------------------------------------------------------------------------------- //


#[cfg(test)]
mod tests {
	use super::*;
	use crate::{Format, ParseOptions, parse};

	#[test]
	fn collaborationsAreComparedByTheirWholeName() {
		let text = "@article{a, author = {CMS Collaboration}, title = {A measurement}, year = {2024}}\n\
			@article{b, author = {{CMS Collaboration}}, title = {A measurement}, year = {2024}}\n\
			@article{c, author = {ATLAS Collaboration}, title = {A measurement}, year = {2024}}";
		let bibliography = parse(text.as_bytes(), Format::Bibtex, &ParseOptions::default()).unwrap().value;
		let groups = findDuplicates(&bibliography, &DetectOptions::default());
		assert_eq!(groups.len(), 1, "{groups:?}");
		assert_eq!(groups[0].keys.len(), 2, "{groups:?}");
	}
}


// --------------------------------------------------------------------------------------------- //
