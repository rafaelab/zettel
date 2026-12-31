//! Detection of entries that describe one work, and, separately, their resolution.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use serde::{Deserialize, Serialize};

use super::shared::{Collapsed, Keep, KeyChange, Prefer, collapse, failure, fieldText, fold, foldWords, references, surname};
use crate::model::Expansion;
use crate::names::{parseName, splitNames};
use crate::{Bibliography, Diagnostic, Entry, Failure, FieldValue, Scheme};

/// How similar two texts must be.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct DetectOptions {
	/// Similarity of titles, and of journal or book titles, from 0 to 1.
	pub threshold: f64,
}

impl Default for DetectOptions {
	fn default() -> Self {
		Self { threshold: 0.95 }
	}
}

/// Why entries were taken to be one work.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Reason {
	/// The same type and fields.
	Identical,
	Doi,
	Arxiv,
	/// The same year, first surname, and title, without conflicting volume, pages, or venue. Titles may differ slightly where a volume or first page agrees.
	Metadata,
}

/// Entries that seem to be one work.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DuplicateGroup {
	pub positions: Vec<usize>,
	pub keys: Vec<String>,
	pub reasons: BTreeSet<Reason>,
}

/// What the comparison uses of one entry.
struct Record {
	doi: Option<String>,
	arxiv: Option<String>,
	year: Option<String>,
	surname: Option<String>,
	/// The words and mathematical signs of the title, separated by spaces.
	title: Vec<char>,
	/// Numbers and roman numerals of the title, which tell parts of a series apart.
	numbers: Vec<String>,
	venue: Vec<char>,
	volume: Option<String>,
	pages: Option<String>,
	/// [`partFields`], in their order.
	parts: [Option<String>; 4],
	parents: Vec<String>,
	content: Option<String>,
}

/// Fields that tell apart works that otherwise look alike.
const partFields: [&str; 4] = ["chapter", "number", "eid", "edition"];

/// Above this length titles are only compared for equality, which bounds the time.
const maxFuzzy: usize = 1000;

/// [`foldWords`] that keeps mathematical signs and relations as words. A hyphen
/// between letters or digits joins words and is not a sign.
fn titleWords(text: &str) -> String {
	let chars: Vec<char> = fold(text).chars().collect();
	let mut words: Vec<String> = Vec::new();
	let mut word = String::new();
	for (i, &c) in chars.iter().enumerate() {
		if c.is_alphanumeric() && !matches!(c, '⁺' | '⁻') {
			word.push(c);
			continue;
		}
		if !word.is_empty() {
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
	if !word.is_empty() {
		words.push(word);
	}
	words.join(" ")
}

/// Whether two words are one word, spelt differently or slightly mistyped. Short words and replaced letters are never taken for mistakes: `gev` is not `tev`, and `proton` is not `photon`.
fn sameWord(a: &str, b: &str) -> bool {
	let spelling = |w: &str| w.replace('z', "s").replace("our", "or");
	let (a, b) = (spelling(a), spelling(b));
	if a == b {
		return true;
	}
	let a: Vec<char> = a.chars().collect();
	let b: Vec<char> = b.chars().collect();
	let (short, long) = if a.len() <= b.len() { (a, b) } else { (b, a) };
	let at = short.iter().zip(&long).take_while(|(x, y)| x == y).count();
	if long.len() == short.len() + 1 {
		// A plural, or one letter left out of a long word, though not its first,
		// which can negate it.
		let plural = short.len() >= 4 && at == short.len() && long[at] == 's';
		plural || (short.len() >= 8 && at > 0 && short[at..] == long[at + 1..])
	} else {
		// Two neighbouring letters exchanged in a long word.
		short.len() == long.len() && short.len() >= 8 && at + 1 < short.len() && short[at] == long[at + 1] && short[at + 1] == long[at] && short[at + 2..] == long[at + 2..]
	}
}

/// Whether the words of two titles correspond, one to one.
fn sameWords(a: &[char], b: &[char]) -> bool {
	if a == b {
		return true;
	}
	let (a, b): (String, String) = (a.iter().collect(), b.iter().collect());
	let (x, y): (Vec<&str>, Vec<&str>) = (a.split(' ').collect(), b.split(' ').collect());
	// `gamma ray` and `gammaray` are one.
	x.concat() == y.concat() || (x.len() == y.len() && x.iter().zip(&y).all(|(a, b)| sameWord(a, b)))
}

fn isNumeral(word: &str) -> bool {
	const romanNumerals: [&str; 12] = ["i", "ii", "iii", "iv", "v", "vi", "vii", "viii", "ix", "x", "xi", "xii"];
	word.chars().any(|c| c.is_ascii_digit()) || romanNumerals.contains(&word)
}

fn record(bibliography: &Bibliography, entry: &Entry, total: &mut Expansion) -> Record {
	let identifiers = entry.identifiers();
	let identifier = |scheme| identifiers.iter().find(|i| *i.scheme() == scheme).map(|i| i.normalised());
	let arxiv = identifier(Scheme::Arxiv).map(|id| {
		let id = id.to_ascii_lowercase();
		let id = id.strip_prefix("arxiv:").unwrap_or(&id);
		match id.rsplit_once('v') {
			Some((head, v)) if !v.is_empty() && v.bytes().all(|b| b.is_ascii_digit()) => head.to_owned(),
			_ => id.to_owned(),
		}
	});
	let title = fieldText(bibliography, entry, "title", total).map(|t| titleWords(&t)).unwrap_or_default();
	let mut text = |name: &str| fieldText(bibliography, entry, name, total).map(|t| foldWords(&t)).filter(|t| !t.is_empty());
	let year = entry.date().map(|d| d.year().to_string()).or_else(|| text("year"));
	let venue = text("journal").or_else(|| text("booktitle"));
	let volume = text("volume");
	// The first page only: `1--5` and `1` do not conflict.
	let pages = text("pages").and_then(|p| p.split(' ').next().map(str::to_owned));
	let parts = partFields.map(&mut text);
	let surname = ["author", "editor", "collaboration"].into_iter().find_map(|name| {
		let first = match entry.get(name)? {
			FieldValue::Names(list) => list.names().first().cloned(),
			value => {
				let text = bibliography.resolve(value).ok()?;
				parseName(splitNames(&text).first()?, name == "collaboration").ok()
			}
		}?;
		Some(foldWords(&surname(&first))).filter(|s| !s.is_empty())
	});
	let content = (!entry.fields().isEmpty()).then(|| {
		let fields: BTreeMap<String, String> = entry.fields().iter().map(|(n, v)| (n.to_ascii_lowercase(), format!("{v:?}"))).collect();
		format!("{} {fields:?}", entry.entryType().asStr().to_ascii_lowercase())
	});
	Record {
		doi: identifier(Scheme::Doi),
		arxiv,
		year,
		surname,
		numbers: title.split(' ').filter(|w| isNumeral(w)).map(str::to_owned).collect(),
		title: title.chars().collect(),
		venue: venue.unwrap_or_default().chars().collect(),
		volume,
		pages,
		parts,
		parents: ["crossref", "xdata"].into_iter().flat_map(|f| references(bibliography, entry, f, total)).map(|k| k.to_lowercase()).collect(),
		content,
	}
}

/// One minus the Levenshtein distance over the longer length is at least `threshold`.
fn similar(a: &[char], b: &[char], threshold: f64) -> bool {
	let longest = a.len().max(b.len());
	if a == b {
		return true;
	}
	let allowed = ((1.0 - threshold) * longest as f64 + 1e-9).floor() as usize;
	if longest > maxFuzzy || a.len().abs_diff(b.len()) > allowed {
		return false;
	}
	let mut row: Vec<usize> = (0..=b.len()).collect();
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
	row[b.len()] <= allowed
}

fn differ<T: PartialEq>(a: &Option<T>, b: &Option<T>) -> bool {
	matches!((a, b), (Some(x), Some(y)) if x != y)
}

/// What rules out that two entries are one work, whatever else they share.
fn excluded(entries: &[Entry], records: &[Record], i: usize, j: usize) -> bool {
	let (a, b) = (&records[i], &records[j]);
	let child = |x: &Record, y: usize| x.parents.contains(&entries[y].key().asStr().to_lowercase());
	let kind = |k: usize| entries[k].entryType().asStr().to_ascii_lowercase();
	let whole = |k: &str| matches!(k, "book" | "proceedings");
	let part = |k: &str| matches!(k, "inbook" | "incollection" | "inproceedings" | "conference");
	let (p, q) = (kind(i), kind(j));
	differ(&a.doi, &b.doi)
		|| differ(&a.arxiv, &b.arxiv)
		|| child(a, j)
		|| child(b, i)
		|| (whole(&p) && part(&q))
		|| (whole(&q) && part(&p))
		|| a.parts.iter().zip(&b.parts).any(|(x, y)| differ(x, y))
		|| (!a.title.is_empty() && !b.title.is_empty() && (a.numbers != b.numbers || !sameWords(&a.title, &b.title)))
}

/// Volume or pages differ.
fn misplaced(a: &Record, b: &Record) -> bool {
	differ(&a.volume, &b.volume) || differ(&a.pages, &b.pages)
}

/// Something besides year, name, and title agrees: volume, first page, or identifier.
fn corroborated(a: &Record, b: &Record) -> bool {
	let agree = |x: &Option<String>, y: &Option<String>| x.is_some() && x == y;
	agree(&a.volume, &b.volume) || agree(&a.pages, &b.pages) || agree(&a.parts[2], &b.parts[2]) || agree(&a.doi, &b.doi) || agree(&a.arxiv, &b.arxiv)
}

fn reason(a: &Record, b: &Record, bucket: Reason, threshold: f64) -> Option<Reason> {
	let titles = |t: f64| similar(&a.title, &b.title, t);
	let matched = match bucket {
		Reason::Identical => true,
		// A DOI can stand on a book and its chapters, so the titles must not disagree.
		Reason::Doi | Reason::Arxiv => a.title.is_empty() || b.title.is_empty() || titles(threshold.min(0.8)),
		Reason::Metadata => {
			!a.title.is_empty()
				&& (a.title == b.title || (corroborated(a, b) && titles(threshold)))
				&& !misplaced(a, b)
				&& (a.venue.is_empty() || b.venue.is_empty() || similar(&a.venue, &b.venue, threshold))
		}
	};
	matched.then_some(bucket)
}

/// The groups of entries that seem to be one work, by first position. Citation keys are not compared.
pub fn findDuplicates(bibliography: &Bibliography, options: &DetectOptions) -> Vec<DuplicateGroup> {
	let entries = bibliography.entries();
	let mut total = Expansion::default();
	let records: Vec<Record> = entries.iter().map(|e| record(bibliography, e, &mut total)).collect();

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
			let who = match &r.surname {
				Some(surname) => format!("name {surname}"),
				None => format!("title {}", r.title.iter().collect::<String>()),
			};
			put(Reason::Metadata, format!("{year} {who}"));
		}
	}

	// Each entry starts in its own cluster; `of` says in which one it is.
	let mut of: Vec<usize> = (0..entries.len()).collect();
	let mut clusters: HashMap<usize, (Vec<usize>, BTreeSet<Reason>)> = HashMap::new();
	for ((bucket, _), members) in &buckets {
		for (n, &i) in members.iter().enumerate() {
			for &j in &members[n + 1..] {
				if of[i] == of[j] {
					continue;
				}
				let Some(found) = reason(&records[i], &records[j], *bucket, options.threshold) else {
					continue;
				};
				let (a, b) = (of[i], of[j]);
				let list = |c: usize| clusters.get(&c).map_or(vec![c], |x| x.0.clone());
				let (left, right) = (list(a), list(b));
				// Whole clusters must be compatible, or a chain of likenesses would join entries that are plainly different. `excluded` includes titles that differ in a number, sign, or word.
				let clash = left.iter().any(|&x| right.iter().any(|&y| excluded(entries, &records, x, y) || (found == Reason::Metadata && misplaced(&records[x], &records[y]))));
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

	let mut groups: Vec<DuplicateGroup> =
		clusters.into_values().map(|(positions, reasons)| DuplicateGroup { keys: positions.iter().map(|&i| entries[i].key().to_string()).collect(), positions, reasons }).collect();
	groups.sort_by_key(|g| g.positions[0]);
	groups
}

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
	/// Unite the fields under the first key. Values that differ are an error unless
	/// `prefer` says which to keep.
	Combine,
}

/// The result of [`deduplicate`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Deduplicated {
	pub bibliography: Bibliography,
	pub groups: Vec<DuplicateGroup>,
	/// The entries that were dropped or absorbed, as they were.
	pub removed: Vec<Entry>,
	pub replaced: Vec<KeyChange>,
	pub diagnostics: Vec<Diagnostic>,
}

/// Resolves the groups of [`findDuplicates`] as `policy` says.
pub fn deduplicate(bibliography: &Bibliography, detect: &DetectOptions, policy: DuplicatePolicy, prefer: Option<Prefer>) -> Result<Deduplicated, Failure> {
	let groups = findDuplicates(bibliography, detect);
	let keep = match policy {
		DuplicatePolicy::Error if !groups.is_empty() => {
			let list: Vec<String> = groups.iter().map(|g| g.keys.join(" = ")).collect();
			return Err(failure("deduplicate.found", format!("duplicate entries: {}", list.join("; "))));
		}
		DuplicatePolicy::Error | DuplicatePolicy::KeepFirst => Keep::First,
		DuplicatePolicy::KeepLast => Keep::Last,
		DuplicatePolicy::Combine => Keep::Combine(prefer),
	};
	let positions: Vec<Vec<usize>> = groups.iter().map(|g| g.positions.clone()).collect();
	let mut diagnostics = Vec::new();
	let Collapsed { entries, removed, replaced } = collapse(bibliography, &positions, keep, &mut diagnostics)?;
	let mut out = bibliography.clone();
	*out.entriesMut() = entries;
	Ok(Deduplicated { bibliography: out, groups, removed, replaced, diagnostics })
}
