//! Explicit normalisation of months, journal macros, field order, and empty fields. Every change is reported.

use serde::{Deserialize, Serialize};

use super::shared::{info, setField};
use crate::{Bibliography, Diagnostic, Entry, Failure, FieldValue};

/// The journal macros of AASTeX and ADS, with the names that Zettel.jl gives them (`src/common.jl`), except `\aaps`, `\grl`, `\jgr`, `\physscr`, and `\planss`, whose names there are wrong.
const journalTable: [(&str, &str); 48] = [
	("\\aap", "Astronomy and Astrophysics"),
	("\\aapr", "Astronomy and Astrophysics Reviews"),
	("\\aaps", "Astronomy and Astrophysics, Supplement"),
	("\\actaa", "Acta Astronomica"),
	("\\aj", "The Astronomical Journal"),
	("\\ao", "Applied Optics"),
	("\\apj", "The Astrophysical Journal"),
	("\\apjl", "The Astrophysical Journal Letters"),
	("\\apjs", "The Astrophysical Journal, Supplement"),
	("\\aplett", "Astrophysics Letters"),
	("\\apss", "Astrophysics and Space Science"),
	("\\araa", "Annual Review of Astronomy and Astrophysics"),
	("\\baas", "Bulletin of the AAS"),
	("\\bain", "Bulletin Astronomical Institute of the Netherlands"),
	("\\caa", "Chinese Astronomy and Astrophysics"),
	("\\cjaa", "Chinese Journal of Astronomy and Astrophysics"),
	("\\grl", "Geophysical Research Letters"),
	("\\icarus", "Icarus"),
	("\\jcap", "Journal of Cosmology and Astroparticle Physics"),
	("\\jcp", "Journal of Chemical Physics"),
	("\\jgr", "Journal of Geophysical Research"),
	("\\jqsrt", "Journal of Quantitative Spectroscopy and Radiative Transfer"),
	("\\jrasc", "Journal of the Royal Astronomical Society of Canada"),
	("\\memras", "Memoirs of the Royal Astronomical Society"),
	("\\memsai", "Memorie della Società Astronomica Italiana"),
	("\\mnras", "Monthly Notices of the Royal Astronomical Society"),
	("\\na", "New Astronomy"),
	("\\nar", "New Astronomy Review"),
	("\\nat", "Nature"),
	("\\nphysa", "Nuclear Physics A"),
	("\\psj", "Planetary Science Journal"),
	("\\pasa", "Publications of the Astronomical Society of Australia"),
	("\\pasj", "Publications of the Astronomical Society of Japan"),
	("\\pasp", "Publications of the Astronomical Society of the Pacific"),
	("\\physrep", "Physics Reports"),
	("\\physscr", "Physica Scripta"),
	("\\planss", "Planetary and Space Science"),
	("\\pra", "Physical Review A"),
	("\\prb", "Physical Review B"),
	("\\prc", "Physical Review C"),
	("\\prd", "Physical Review D"),
	("\\pre", "Physical Review E"),
	("\\prl", "Physical Review Letters"),
	("\\prx", "Physical Review X"),
	("\\qjras", "Quarterly Journal of the Royal Astronomical Society"),
	("\\sovast", "Soviet Astronomy"),
	("\\ssr", "Space Science Reviews"),
	("\\zap", "Zeitschrift fuer Astrophysik"),
];

/// The field order of Zettel.jl (`src/entry.jl`). Other fields follow in their order.
const canonicalFieldOrder: [&str; 30] = [
	"collaboration",
	"collaborationauthor",
	"author",
	"externalauthor",
	"onbehalf",
	"editor",
	"title",
	"booktitle",
	"journal",
	"publisher",
	"year",
	"month",
	"volume",
	"edition",
	"number",
	"pages",
	"eid",
	"doi",
	"adsurl",
	"url",
	"isbn",
	"archiveprefix",
	"primaryclass",
	"eprint",
	"keywords",
	"type",
	"file",
	"groups",
	"note",
	"abstract",
];

const monthNames: [&str; 12] = ["january", "february", "march", "april", "may", "june", "july", "august", "september", "october", "november", "december"];

/// The spelling of `month` fields.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MonthStyle {
	/// `jan` to `dec`, which BibTeX output writes as macros.
	Abbreviation,
	/// `01` to `12`, as Zettel.jl 2.x writes them.
	Number,
}

/// What to normalise. The default is nothing.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct NormaliseOptions {
	/// Replace a journal macro such as `\apj` by the name of the journal.
	pub journals: bool,
	/// Respell a `month` that is a number, an English month name, or its first three letters. Other values are kept.
	pub months: Option<MonthStyle>,
	/// Order the fields as Zettel.jl does.
	pub fieldOrder: bool,
	/// Remove fields whose value is empty text or an empty name list.
	pub dropEmpty: bool,
}

fn month(text: &str, style: MonthStyle) -> Option<String> {
	let text = text.trim();
	let number = if !text.is_empty() && text.len() <= 2 && text.bytes().all(|b| b.is_ascii_digit()) {
		text.parse().ok().filter(|n| (1..=12).contains(n))?
	} else {
		1 + monthNames.iter().position(|m| text.eq_ignore_ascii_case(m) || text.eq_ignore_ascii_case(&m[..3]))?
	};
	Some(match style {
		MonthStyle::Abbreviation => monthNames[number - 1][..3].to_owned(),
		MonthStyle::Number => format!("{number:02}"),
	})
}

fn journal(text: &str) -> Option<&'static str> {
	let text = text.trim();
	let text = text.strip_prefix('{').and_then(|t| t.strip_suffix('}')).unwrap_or(text);
	journalTable.iter().find(|(name, _)| *name == text).map(|&(_, full)| full)
}

fn rank(name: &str) -> usize {
	canonicalFieldOrder.iter().position(|f| f.eq_ignore_ascii_case(name)).unwrap_or(canonicalFieldOrder.len())
}

fn normaliseEntry(entry: &mut Entry, options: &NormaliseOptions, diagnostics: &mut Vec<Diagnostic>) -> Result<(), Failure> {
	let key = entry.key().asStr().to_owned();
	let mut report = |code, field: &str, message: String| {
		diagnostics.push(info(code, message).inEntry(key.clone()).inField(field));
	};
	let mut change = |entry: &mut Entry, field: &str, code, new: String| {
		let old = entry.get(field).and_then(FieldValue::asText);
		if old.is_some_and(|old| old != new) {
			report(code, field, format!("{:?} becomes {new:?}", old.unwrap_or("")));
			setField(entry, field, new.into())?;
		}
		Ok::<_, Failure>(())
	};
	if options.journals
		&& let Some(full) = entry.get("journal").and_then(FieldValue::asText).and_then(journal)
	{
		change(entry, "journal", "normalise.journal", full.to_owned())?;
	}
	if let Some(style) = options.months
		&& let Some(new) = entry.get("month").and_then(FieldValue::asText).and_then(|t| month(t, style))
	{
		change(entry, "month", "normalise.month", new)?;
	}
	if options.dropEmpty {
		let empty: Vec<String> = entry
			.fields()
			.iter()
			.filter(|(_, v)| match v {
				FieldValue::Text(t) => t.is_empty(),
				FieldValue::Names(n) => n.names().is_empty() && !n.isTruncated(),
				FieldValue::Expression(_) => false,
			})
			.map(|(n, _)| n.to_owned())
			.collect();
		for name in empty {
			entry.remove(&name);
			report("normalise.droppedEmpty", &name, "the empty field is removed".into());
		}
	}
	if options.fieldOrder {
		let mut fields: Vec<(String, FieldValue)> = entry.fields().iter().map(|(n, v)| (n.to_owned(), v.clone())).collect();
		if !fields.is_sorted_by_key(|(n, _)| rank(n)) {
			fields.sort_by_key(|(n, _)| rank(n));
			for (name, _) in &fields {
				entry.remove(name);
			}
			for (name, value) in fields {
				setField(entry, &name, value)?;
			}
			diagnostics.push(info("normalise.fieldOrder", "fields are reordered").inEntry(key));
		}
	}
	Ok(())
}

/// Normalises every entry as `options` say.
pub fn normalise(bibliography: &mut Bibliography, options: &NormaliseOptions) -> Result<Vec<Diagnostic>, Failure> {
	let mut diagnostics = Vec::new();
	for entry in bibliography.entriesMut() {
		normaliseEntry(entry, options, &mut diagnostics)?;
	}
	Ok(diagnostics)
}
