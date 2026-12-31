//! Values of the model as TeX that compiles.

use std::collections::BTreeSet;

use unicode_normalization::UnicodeNormalization;

use crate::tex::{MathContext, encodeTex, scanMath, getVerbatimArgument};


// --------------------------------------------------------------------------------------------- //
//                                        notes and tables                                       //
// --------------------------------------------------------------------------------------------- //


/// What had to be changed for a value to compile, or may still not compile.
///
/// # Fields
/// - `braces`: an unpaired brace was escaped with a backslash.
/// - `dollar`: an unpaired `$` was escaped.
/// - `delimiter`: a backslash before `(`, `)`, `[` or `]` outside math was written as text.
/// - `backslash`: a final lone backslash was replaced.
/// - `control`: a control character or a byte order mark was left out.
/// - `unknown`: characters left as UTF-8, which LaTeX may not know.
#[derive(Debug, Default)]
pub(super) struct Notes {
	pub(super) braces: bool,
	pub(super) dollar: bool,
	pub(super) delimiter: bool,
	pub(super) backslash: bool,
	pub(super) control: bool,
	pub(super) unknown: BTreeSet<char>,
}


// --------------------------------------------------------------------------------------------- //
//
/// Characters without an accent command that LaTeX needs spelt out, as math commands.
const mathCommands: &[(char, &str)] = &[
	('α', "alpha"),
	('β', "beta"),
	('γ', "gamma"),
	('δ', "delta"),
	('ε', "varepsilon"),
	('ζ', "zeta"),
	('η', "eta"),
	('θ', "theta"),
	('ι', "iota"),
	('κ', "kappa"),
	('λ', "lambda"),
	('μ', "mu"),
	('ν', "nu"),
	('ξ', "xi"),
	('π', "pi"),
	('ρ', "rho"),
	('σ', "sigma"),
	('τ', "tau"),
	('υ', "upsilon"),
	('φ', "varphi"),
	('χ', "chi"),
	('ψ', "psi"),
	('ω', "omega"),
	('Γ', "Gamma"),
	('Δ', "Delta"),
	('Θ', "Theta"),
	('Λ', "Lambda"),
	('Ξ', "Xi"),
	('Π', "Pi"),
	('Σ', "Sigma"),
	('Υ', "Upsilon"),
	('Φ', "Phi"),
	('Ψ', "Psi"),
	('Ω', "Omega"),
];


// --------------------------------------------------------------------------------------------- //
//
/// Punctuation that [`encodeTex`] does not know.
const punctuation: &[(char, &str)] = &[('‘', "`"), ('’', "'"), ('…', "\\ldots{}"), ('−', "\\ensuremath{-}"), ('‐', "-"), ('\u{a0}', "~"), ('\u{2009}', "\\,")];


// --------------------------------------------------------------------------------------------- //
//
/// How a non-ASCII character is written.
#[derive(Clone, Copy, PartialEq)]
enum Mode {
	/// Running text.
	Text, 
	/// Math, where a character with no math command is kept as UTF-8.
	Math,
	/// Greek letters become math commands; other characters stay as they are.
	Label,
}


// --------------------------------------------------------------------------------------------- //
//                                           characters                                          //
// --------------------------------------------------------------------------------------------- //


/// Writes a non-ASCII character as TeX, in the given mode.
///
/// A Greek letter becomes its math command, followed by a space in math and otherwise wrapped in `\ensuremath`.
/// In label mode other characters stay UTF-8.
/// In math they are kept and noted as unknown.
/// In text, a character of `punctuation` is written as its TeX, and any other character is written by [`encodeTex`], and noted as unknown when the result is still not ASCII.
///
/// # Inputs
/// - `c`: the character.
/// - `mode`: where the character is written.
/// - `out`: the TeX written so far, to which the result is appended.
/// - `notes`: the repairs of the value, which may gain an unknown character.
fn writeNonAscii(c: char, mode: Mode, out: &mut String, notes: &mut Notes) {
	if let Some((_, name)) = mathCommands.iter().find(|(m, _)| *m == c) {
		if mode == Mode::Math {
			// The space ends the command word.
			out.push_str(&format!("\\{name} "));
		} else {
			out.push_str(&format!("\\ensuremath{{\\{name}}}"));
		}
		return;
	}
	match mode {
		Mode::Label => out.push(c),
		Mode::Math => {
			notes.unknown.insert(c);
			out.push(c);
		}
		Mode::Text => {
			if let Some((_, tex)) = punctuation.iter().find(|(p, _)| *p == c) {
				out.push_str(tex);
				return;
			}
			let tex = encodeTex(c.encode_utf8(&mut [0; 4]));
			if ! tex.is_ascii() {
				notes.unknown.insert(c);
			}
			out.push_str(&tex);
		}
	}
}


// --------------------------------------------------------------------------------------------- //
//
/// Normalises `text` to NFC, with each run of white space as one space and without control characters.
///
/// A blank line ends a paragraph in TeX, so a run of white space becomes one space, and leading white space is dropped.
/// A final space is dropped unless an odd number of backslashes precedes it, which makes it an escaped space.
/// Control characters and the byte order mark are left out and noted as `control`.
///
/// # Inputs
/// - `text`: the value to normalise.
/// - `notes`: the repairs of the value.
///
/// # Output
/// Returns the normalised characters.
fn normalise(text: &str, notes: &mut Notes) -> Vec<char> {
	let mut out: Vec<char> = Vec::with_capacity(text.len());
	for c in text.nfc() {
		if matches!(c, ' ' | '\t' | '\n' | '\r' | '\x0B' | '\x0C') {
			if out.last().is_some_and(|&last| last != ' ') {
				out.push(' ');
			}
		} else if c.is_control() || c == '\u{feff}' {
			notes.control = true;
		} else {
			out.push(c);
		}
	}
	if out.last() == Some(&' ') {
		// A final `\ ` is a command.
		let backslashes = out[.. out.len() - 1].iter().rev();
		if backslashes.take_while(|&&c| c == '\\').count() % 2 == 0 {
			out.pop();
		}
	}
	return out;
}


// --------------------------------------------------------------------------------------------- //
//                                            escaping                                           //
// --------------------------------------------------------------------------------------------- //


/// Converts a value of a TeX field, which is Unicode with TeX markup (`model.md`, section 3.8), to TeX that compiles.
///
/// The braces are balanced first.
/// Outside verbatim arguments (see [`getVerbatimArgument`]), `_` and `^` are escaped outside math, and a `$` is escaped only when it has no partner.
/// `%` and `#` are escaped everywhere, and a `&` is escaped unless the value contains `\begin` and the `&` is in math.
/// A backslash before `(`, `)`, `[` or `]` outside math is written as text.
/// A verbatim argument keeps its other characters as they are.
///
/// # Inputs
/// - `text`: the value of the field.
/// - `notes`: the repairs of the value.
///
/// # Output
/// Returns the TeX of the value.
pub(super) fn escapeTex(text: &str, notes: &mut Notes) -> String {
	let chars = _balanceBraces(normalise(text, notes), notes);
	let scan = scanMath(&chars, MathContext::default());
	// An alignment such as `matrix` needs its `&`.
	let aligned = text.contains("\\begin");
	let mut out = String::with_capacity(text.len());
	let mut verbatim = 0 .. 0;
	let mut i = 0;
	while i < chars.len() {
		let c = chars[i];
		let math = scan.math[i];
		if c == '\\' {
			// `_balanceBraces` leaves no final lone backslash.
			let next = chars.get(i + 1).copied().unwrap_or(' ');
			if ! math && matches!(next, '(' | ')' | '[' | ']') {
				notes.delimiter = true;
				out.push_str("\\textbackslash{}");
				i += 1;
				continue;
			}
			if let Some(argument) = getVerbatimArgument(&chars, i)
				&& chars[argument.end - 1] == '}'
			{
				verbatim = argument;
			}
			out.push(c);
			_writeNonAsciiOr(next, math, &mut out, notes);
			i += 2;
			continue;
		}
		i += 1;
		if verbatim.contains(&(i - 1)) {
			// Keys and locators stand as written, but `%` and `#` would still be read.
			if matches!(c, '%' | '#') {
				out.push('\\');
			}
			out.push(c);
			continue;
		}
		match c {
			'%' | '#' => out.extend(['\\', c]),
			'&' if ! math || ! aligned => out.extend(['\\', c]),
			'_' if ! math => out.push_str("\\_"),
			'^' if ! math => out.push_str("\\textasciicircum{}"),
			'$' if scan.unmatched.contains(&(i - 1)) => {
				notes.dollar = true;
				out.push_str("\\$");
			}
			_ => _writeNonAsciiOr(c, math, &mut out, notes),
		}
	}
	return out;
}


/// Escapes the braces that TeX could not pair, and a final lone backslash.
///
/// A `}` with no open `{` before it, and a `{` that is never closed, are escaped with a backslash.
/// A backslash at the very end is replaced with `\textbackslash{}` and noted as `backslash`.
/// A character after a backslash is skipped when the braces are paired.
///
/// # Inputs
/// - `chars`: the characters of the value.
/// - `notes`: the repairs of the value.
///
/// # Output
/// Returns the characters, with the escapes added.
fn _balanceBraces(mut chars: Vec<char>, notes: &mut Notes) -> Vec<char> {
	let mut open = Vec::new();
	let mut unmatched = BTreeSet::new();
	let mut i = 0;
	while i < chars.len() {
		match chars[i] {
			'\\' if i + 1 == chars.len() => {
				notes.backslash = true;
				chars.splice(i .., "\\textbackslash{}".chars());
				break;
			}
			'\\' => i += 1,
			'{' => open.push(i),
			'}' if open.pop().is_none() => {
				unmatched.insert(i);
			}
			_ => {}
		}
		i += 1;
	}
	unmatched.extend(open);
	if unmatched.is_empty() {
		return chars;
	}
	notes.braces = true;
	let mut out = Vec::with_capacity(chars.len() + unmatched.len());
	for (i, c) in chars.into_iter().enumerate() {
		if unmatched.contains(&i) {
			out.push('\\');
		}
		out.push(c);
	}
	return out;
}


/// Writes `c` as it is when it is ASCII, and otherwise with [`writeNonAscii`] in the mode that `math` gives.
///
/// # Inputs
/// - `c`: the character.
/// - `math`: whether the character is in math.
/// - `out`: the TeX written so far, to which the result is appended.
/// - `notes`: the repairs of the value.
fn _writeNonAsciiOr(c: char, math: bool, out: &mut String, notes: &mut Notes) {
	if c.is_ascii() {
		out.push(c);
	} else {
		let mode = if math { Mode::Math } else { Mode::Text };
		writeNonAscii(c, mode, out, notes);
	}
}


// --------------------------------------------------------------------------------------------- //
//
/// Escapes `text` so that TeX prints each character as written, with non-ASCII characters written in `mode`.
///
/// A backslash before `_`, `%`, `#`, `&`, or `$` is kept as an escape, since BibTeX files often have it in a URL.
/// Any other backslash becomes `\textbackslash{}`.
/// Braces, `$`, `&`, `#`, `_`, and `%` are escaped, and so are `^`, `~`, `<`, `>`, and `|`.
/// A hyphen followed by another is written as `-{}`, so that `--` is not read as a dash.
///
/// # Inputs
/// - `text`: the text to escape.
/// - `mode`: where the non-ASCII characters are written.
/// - `notes`: the repairs of the text.
///
/// # Output
/// Returns the escaped text.
fn escapeLiteralIn(text: &str, mode: Mode, notes: &mut Notes) -> String {
	let chars = normalise(text, notes);
	let mut out = String::with_capacity(text.len());
	let mut i = 0;
	while i < chars.len() {
		let c = chars[i];
		i += 1;
		match c {
			// Already escaped, as BibTeX files often have it in a URL.
			'\\' if chars.get(i).is_some_and(|&n| "_%#&$".contains(n)) => {
				out.extend(['\\', chars[i]]);
				i += 1;
			}
			'\\' => out.push_str("\\textbackslash{}"),
			'{' | '}' | '$' | '&' | '#' | '_' | '%' => out.extend(['\\', c]),
			'^' => out.push_str("\\textasciicircum{}"),
			'~' => out.push_str("\\textasciitilde{}"),
			'<' => out.push_str("\\textless{}"),
			'>' => out.push_str("\\textgreater{}"),
			'|' => out.push_str("\\textbar{}"),
			// Keep `--` from becoming a dash.
			'-' if chars.get(i) == Some(&'-') => out.push_str("-{}"),
			_ if c.is_ascii() => out.push(c),
			_ => writeNonAscii(c, mode, &mut out, notes),
		}
	}
	return out;
}


// --------------------------------------------------------------------------------------------- //
//
/// Text in which no character has a TeX meaning: verbatim fields, keys, and field names.
///
/// This is [`escapeLiteralIn`] in running-text mode.
///
/// # Inputs
/// - `text`: the text to escape.
/// - `notes`: the repairs of the text.
///
/// # Output
/// Returns the escaped text.
pub(super) fn escapeLiteral(text: &str, notes: &mut Notes) -> String {
	return escapeLiteralIn(text, Mode::Text, notes);
}


// --------------------------------------------------------------------------------------------- //
//
/// [`escapeLiteral`] for a `\bibitem` label, where letters stay UTF-8, as in Zettel.jl.
///
/// Greek letters are still written as math commands, since [`writeNonAscii`] checks for them in every mode.
///
/// # Inputs
/// - `text`: the label to escape.
/// - `notes`: the repairs of the label.
///
/// # Output
/// Returns the escaped label.
pub(super) fn escapeLabel(text: &str, notes: &mut Notes) -> String {
	return escapeLiteralIn(text, Mode::Label, notes);
}


// --------------------------------------------------------------------------------------------- //
