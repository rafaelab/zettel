//! `.aux` files.

use std::collections::HashSet;

use serde::Serialize;

use crate::{Diagnostic, Failure, Parsed, Severity};

/// The most files that `\@input` may name, so that a resolver cannot be driven for ever.
const maxInputs: usize = 1000;

/// What a `.aux` file and the files that it includes say about the bibliography.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AuxData {
	/// Citation keys, each once, in the order first cited.
	pub citations: Vec<String>,
	/// The names in `\bibdata`, as written.
	pub bibdata: Vec<String>,
	/// The first `\bibstyle`.
	pub bibstyle: Option<String>,
	/// Where `\nocite{*}` occurred: the number of keys cited before it.
	pub citeAll: Option<usize>,
	/// The files named by `\@input` that the resolver did not give.
	pub missingInputs: Vec<String>,
	/// Whether the file was written for `biblatex`, which this module does not process.
	pub biblatex: bool,
}

/// The arguments of the commands on one line, in order, with the name of each. The line is read once: a command inside the argument of another is not looked for.
fn commands(line: &str) -> impl Iterator<Item = (&str, &str)> {
	// The first `}` at or after the last argument looked at.
	let mut close = 0;
	let mut end = 0;
	line.match_indices('\\').filter_map(move |(i, _)| {
		if i < end {
			return None;
		}
		let rest = &line[i + 1..];
		let (name, argument) = ["citation", "bibdata", "bibstyle", "@input"].into_iter().find_map(|name| Some((name, rest.strip_prefix(name)?.strip_prefix('{')?)))?;
		let start = line.len() - argument.len();
		if close < start {
			close = start + argument.find('}').unwrap_or(argument.len());
		}
		if close == line.len() {
			return None;
		}
		end = close;
		Some((name, &line[start..close]))
	})
}

fn items(argument: &str) -> impl Iterator<Item = &str> {
	argument.split(',').map(str::trim).filter(|s| !s.is_empty())
}

/// Reads the main `.aux` file, and at each `\@input` the text that `resolve` gives for the name written there. As for LaTeX, such a name is relative to the directory of the main file. A file that `resolve` does not give is reported and listed in [`AuxData::missingInputs`]; a file is read only once.
pub fn parseAux(main: &str, mut resolve: impl FnMut(&str) -> Option<String>) -> Result<Parsed<AuxData>, Failure> {
	let mut data = AuxData::default();
	let mut diagnostics = Vec::new();
	let mut cited = HashSet::new();
	let mut sources = HashSet::new();
	let mut visited = HashSet::new();
	// The lines still to read, those of the innermost file last and in reverse.
	let reversed = |text: &str| text.lines().rev().map(str::to_owned).collect::<Vec<_>>();
	let mut lines = reversed(main);
	while let Some(line) = lines.pop() {
		data.biblatex |= line.contains("\\abx@aux@");
		let mut included = Vec::new();
		for (name, argument) in commands(&line) {
			match name {
				"citation" => {
					for key in items(argument) {
						if key == "*" {
							data.citeAll.get_or_insert(data.citations.len());
						} else if cited.insert(key.to_owned()) {
							data.citations.push(key.to_owned());
						}
					}
				}
				"bibdata" => {
					for source in items(argument) {
						if sources.insert(source.to_owned()) {
							data.bibdata.push(source.to_owned());
						}
					}
				}
				"bibstyle" => {
					data.bibstyle.get_or_insert_with(|| argument.trim().to_owned());
				}
				_ => included.push(argument.to_owned()),
			}
		}

		// Reversed, so that the first file named is on top of the stack.
		let mut found = Vec::new();
		for name in included {
			if !visited.insert(name.clone()) {
				continue;
			}
			if visited.len() > maxInputs {
				let message = format!("more than {maxInputs} files are named by `\\@input`");
				return Err(Diagnostic::new("aux.tooManyInputs", Severity::Error, message).into());
			}
			match resolve(&name) {
				Some(text) => found.push(text),
				None => {
					let message = format!("the included file {name:?} was not given");
					let code = "aux.missingInput";
					diagnostics.push(Diagnostic::new(code, Severity::Warning, message));
					data.missingInputs.push(name);
				}
			}
		}
		for text in found.iter().rev() {
			lines.extend(reversed(text));
		}
	}
	if data.biblatex {
		let message = "this `.aux` file is for biblatex, which is not supported";
		diagnostics.push(Diagnostic::new("aux.biblatex", Severity::Warning, message));
	}
	Ok(Parsed { value: data, diagnostics })
}
