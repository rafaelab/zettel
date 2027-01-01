//! TeX to Unicode and back: `K\"orper` to `Körper`, for instance.
//! Ported from `src/encoding.jl` of Zettel.jl.
//!
//! Reading BibTeX already decodes the text fields, so you need this module only for text from elsewhere, or to produce TeX.
//!
//! - [`decodeBibtex`]: what the BibTeX reader does. It decodes accent, letter, and text symbol commands, `\&`, `--`, and `---`, rewrites `\ensuremath` as plain math, and keeps the content of math, protective braces, and every other command as written, so that the protection of capital letters survives.
//! - [`decodeTex`]: the full conversion to Unicode, which also rewrites what [`decodeBibtex`] leaves alone.
//! - [`encodeTex`]: from Unicode to TeX commands.
//!
//! Start with [`decodeBibtex`].
//!
//! One deliberate difference from the Julia code: no decoder here rewrites `--` or `---` inside a DOI or a URL.
//! Unlike the Julia code, the module also knows the letters of the T1 encoding (`\oe`, `\dj`, `\th`, and their like), `\textcommabelow`, text symbol commands, stacked accents, and accents followed by a space (`\v s`), and [`encodeTex`] protects a capital in braces.
//! Everything else in the full conversion follows `encoding.jl`, including the ambiguous mapping of `~` on encoding (see [`encodeTex`]).
//!
//! Inside the module, each rewrite of the Julia code is a *matcher*: a function that, at one position, either claims a match and returns the index after it with its replacement, or declines.
//! Matchers are applied from left to right.
//! Commands and their Unicode equivalents are kept in tables.

use std::collections::HashMap;

use unicode_normalization::UnicodeNormalization;


// --------------------------------------------------------------------------------------------- //
//                                             tables                                            //
// --------------------------------------------------------------------------------------------- //


/// Accent commands and their combining marks (`texAccentCombining`).
const accentMarks: &[(char, char)] = &[('\'', '\u{0301}'), ('`', '\u{0300}'), ('^', '\u{0302}'), ('"', '\u{0308}'), ('~', '\u{0303}'), ('=', '\u{0304}'), ('u', '\u{0306}'), ('.', '\u{0307}'), ('H', '\u{030B}'), ('v', '\u{030C}'), ('c', '\u{0327}'), ('k', '\u{0328}'), ('r', '\u{030A}'), ('d', '\u{0323}'), ('b', '\u{0331}')];


// --------------------------------------------------------------------------------------------- //
//
/// Accent commands written as a symbol.
/// Before a single letter they take no braces (`\'a`), and they are the only accents that may be written so.
const symbolAccents: &[char] = &['\'', '`', '^', '"', '~', '='];


// --------------------------------------------------------------------------------------------- //
//
/// Letter commands without an argument.
/// The trailing `{}` is only a terminator, so `\l`, `\l{}` and `{\l}` all give `ł`.
const letterCommands: &[(&str, char)] = &[("ss", 'ß'), ("i", 'ı'), ("j", 'ȷ'), ("ae", 'æ'), ("AE", 'Æ'), ("o", 'ø'), ("O", 'Ø'), ("aa", 'å'), ("AA", 'Å'), ("l", 'ł'), ("L", 'Ł'), ("oe", 'œ'), ("OE", 'Œ'), ("ng", 'ŋ'), ("NG", 'Ŋ'), ("th", 'þ'), ("TH", 'Þ'), ("dh", 'ð'), ("DH", 'Ð'), ("dj", 'đ'), ("DJ", 'Đ')];


// --------------------------------------------------------------------------------------------- //
//
/// Commands for one punctuation mark or symbol in running text, which take no argument.
const textSymbols: &[(&str, char)] = &[("textendash", '–'), ("textemdash", '—'), ("textquoteleft", '‘'), ("textquoteright", '’'), ("textquotedblleft", '“'), ("textquotedblright", '”'), ("textellipsis", '…'), ("ldots", '…'), ("dots", '…'), ("textdegree", '°'), ("textregistered", '®'), ("textcopyright", '©'), ("texttrademark", '™'), ("textpm", '±'), ("texttimes", '×')];


// --------------------------------------------------------------------------------------------- //
//
/// The letters that `\textcommabelow` gives, as `(base letter, composed)`.
const commaBelow: &[(char, char)] = &[('S', 'Ș'), ('s', 'ș'), ('T', 'Ț'), ('t', 'ț')];


// --------------------------------------------------------------------------------------------- //
//
/// Dashes and quotation marks, longest first, so that `---` is read before `--` (`tex2utf8`).
const punctuation: &[(&str, char)] = &[("---", '—'), ("--", '–'), ("``", '“'), ("''", '”')];


// --------------------------------------------------------------------------------------------- //
//
/// Characters with a fixed TeX form on encoding (`utf8ToTex`).
/// Two keys of `tex2utf8` give `~`, and Julia's reverse dictionary ends up with `\textasciitilde{}`; this table keeps that result.
const specialToTex: &[(char, &str)] = &[('ß', "\\ss{}"), ('ı', "\\i{}"), ('ȷ', "\\j{}"), ('æ', "\\ae{}"), ('Æ', "\\AE{}"), ('ø', "\\o{}"), ('Ø', "\\O{}"), ('å', "\\aa{}"), ('Å', "\\AA{}"), ('ł', "\\l{}"), ('Ł', "\\L{}"), ('~', "\\textasciitilde{}"), ('—', "---"), ('–', "--"), ('“', "``"), ('”', "''"), ('œ', "\\oe{}"), ('Œ', "\\OE{}"), ('ŋ', "\\ng{}"), ('Ŋ', "\\NG{}"), ('þ', "\\th{}"), ('Þ', "\\TH{}"), ('ð', "\\dh{}"), ('Ð', "\\DH{}"), ('đ', "\\dj{}"), ('Đ', "\\DJ{}"), ('Ș', "\\textcommabelow{S}"), ('ș', "\\textcommabelow{s}"), ('Ț', "\\textcommabelow{T}"), ('ț', "\\textcommabelow{t}")];


// --------------------------------------------------------------------------------------------- //
//
/// Precomposed Latin letters, grouped by combining mark: `(mark, [(base letter, composed)])`.
/// Generated from the Unicode 16.0 canonical decompositions: every character whose NFD is an ASCII letter followed by one of the marks above.
/// Within a group the composed characters are in code point order, so U+00C5 precedes the Angstrom sign U+212B, which decomposes to the same pair.
const combinations: &[(char, &[(char, char)])] = &[
	// ' acute: 34 letters
	('\u{0301}', &[('A', 'Á'), ('E', 'É'), ('I', 'Í'), ('O', 'Ó'), ('U', 'Ú'), ('Y', 'Ý'), ('a', 'á'), ('e', 'é'), ('i', 'í'), ('o', 'ó'), ('u', 'ú'), ('y', 'ý'), ('C', 'Ć'), ('c', 'ć'), ('L', 'Ĺ'), ('l', 'ĺ'), ('N', 'Ń'), ('n', 'ń'), ('R', 'Ŕ'), ('r', 'ŕ'), ('S', 'Ś'), ('s', 'ś'), ('Z', 'Ź'), ('z', 'ź'), ('G', 'Ǵ'), ('g', 'ǵ'), ('K', 'Ḱ'), ('k', 'ḱ'), ('M', 'Ḿ'), ('m', 'ḿ'), ('P', 'Ṕ'), ('p', 'ṕ'), ('W', 'Ẃ'), ('w', 'ẃ')]),
	// ` grave: 16 letters
	('\u{0300}', &[('A', 'À'), ('E', 'È'), ('I', 'Ì'), ('O', 'Ò'), ('U', 'Ù'), ('a', 'à'), ('e', 'è'), ('i', 'ì'), ('o', 'ò'), ('u', 'ù'), ('N', 'Ǹ'), ('n', 'ǹ'), ('W', 'Ẁ'), ('w', 'ẁ'), ('Y', 'Ỳ'), ('y', 'ỳ')]),
	// ^ circumflex: 26 letters
	('\u{0302}', &[('A', 'Â'), ('E', 'Ê'), ('I', 'Î'), ('O', 'Ô'), ('U', 'Û'), ('a', 'â'), ('e', 'ê'), ('i', 'î'), ('o', 'ô'), ('u', 'û'), ('C', 'Ĉ'), ('c', 'ĉ'), ('G', 'Ĝ'), ('g', 'ĝ'), ('H', 'Ĥ'), ('h', 'ĥ'), ('J', 'Ĵ'), ('j', 'ĵ'), ('S', 'Ŝ'), ('s', 'ŝ'), ('W', 'Ŵ'), ('w', 'ŵ'), ('Y', 'Ŷ'), ('y', 'ŷ'), ('Z', 'Ẑ'), ('z', 'ẑ')]),
	// " diaeresis: 19 letters
	('\u{0308}', &[('A', 'Ä'), ('E', 'Ë'), ('I', 'Ï'), ('O', 'Ö'), ('U', 'Ü'), ('a', 'ä'), ('e', 'ë'), ('i', 'ï'), ('o', 'ö'), ('u', 'ü'), ('y', 'ÿ'), ('Y', 'Ÿ'), ('H', 'Ḧ'), ('h', 'ḧ'), ('W', 'Ẅ'), ('w', 'ẅ'), ('X', 'Ẍ'), ('x', 'ẍ'), ('t', 'ẗ')]),
	// ~ tilde: 16 letters
	('\u{0303}', &[('A', 'Ã'), ('N', 'Ñ'), ('O', 'Õ'), ('a', 'ã'), ('n', 'ñ'), ('o', 'õ'), ('I', 'Ĩ'), ('i', 'ĩ'), ('U', 'Ũ'), ('u', 'ũ'), ('V', 'Ṽ'), ('v', 'ṽ'), ('E', 'Ẽ'), ('e', 'ẽ'), ('Y', 'Ỹ'), ('y', 'ỹ')]),
	// = macron: 14 letters
	('\u{0304}', &[('A', 'Ā'), ('a', 'ā'), ('E', 'Ē'), ('e', 'ē'), ('I', 'Ī'), ('i', 'ī'), ('O', 'Ō'), ('o', 'ō'), ('U', 'Ū'), ('u', 'ū'), ('Y', 'Ȳ'), ('y', 'ȳ'), ('G', 'Ḡ'), ('g', 'ḡ')]),
	// u breve: 12 letters
	('\u{0306}', &[('A', 'Ă'), ('a', 'ă'), ('E', 'Ĕ'), ('e', 'ĕ'), ('G', 'Ğ'), ('g', 'ğ'), ('I', 'Ĭ'), ('i', 'ĭ'), ('O', 'Ŏ'), ('o', 'ŏ'), ('U', 'Ŭ'), ('u', 'ŭ')]),
	// . dot above: 39 letters
	('\u{0307}', &[('C', 'Ċ'), ('c', 'ċ'), ('E', 'Ė'), ('e', 'ė'), ('G', 'Ġ'), ('g', 'ġ'), ('I', 'İ'), ('Z', 'Ż'), ('z', 'ż'), ('A', 'Ȧ'), ('a', 'ȧ'), ('O', 'Ȯ'), ('o', 'ȯ'), ('B', 'Ḃ'), ('b', 'ḃ'), ('D', 'Ḋ'), ('d', 'ḋ'), ('F', 'Ḟ'), ('f', 'ḟ'), ('H', 'Ḣ'), ('h', 'ḣ'), ('M', 'Ṁ'), ('m', 'ṁ'), ('N', 'Ṅ'), ('n', 'ṅ'), ('P', 'Ṗ'), ('p', 'ṗ'), ('R', 'Ṙ'), ('r', 'ṙ'), ('S', 'Ṡ'), ('s', 'ṡ'), ('T', 'Ṫ'), ('t', 'ṫ'), ('W', 'Ẇ'), ('w', 'ẇ'), ('X', 'Ẋ'), ('x', 'ẋ'), ('Y', 'Ẏ'), ('y', 'ẏ')]),
	// H double acute: 4 letters
	('\u{030B}', &[('O', 'Ő'), ('o', 'ő'), ('U', 'Ű'), ('u', 'ű')]),
	// v caron: 33 letters
	('\u{030C}', &[('C', 'Č'), ('c', 'č'), ('D', 'Ď'), ('d', 'ď'), ('E', 'Ě'), ('e', 'ě'), ('L', 'Ľ'), ('l', 'ľ'), ('N', 'Ň'), ('n', 'ň'), ('R', 'Ř'), ('r', 'ř'), ('S', 'Š'), ('s', 'š'), ('T', 'Ť'), ('t', 'ť'), ('Z', 'Ž'), ('z', 'ž'), ('A', 'Ǎ'), ('a', 'ǎ'), ('I', 'Ǐ'), ('i', 'ǐ'), ('O', 'Ǒ'), ('o', 'ǒ'), ('U', 'Ǔ'), ('u', 'ǔ'), ('G', 'Ǧ'), ('g', 'ǧ'), ('K', 'Ǩ'), ('k', 'ǩ'), ('j', 'ǰ'), ('H', 'Ȟ'), ('h', 'ȟ')]),
	// c cedilla: 22 letters
	('\u{0327}', &[('C', 'Ç'), ('c', 'ç'), ('G', 'Ģ'), ('g', 'ģ'), ('K', 'Ķ'), ('k', 'ķ'), ('L', 'Ļ'), ('l', 'ļ'), ('N', 'Ņ'), ('n', 'ņ'), ('R', 'Ŗ'), ('r', 'ŗ'), ('S', 'Ş'), ('s', 'ş'), ('T', 'Ţ'), ('t', 'ţ'), ('E', 'Ȩ'), ('e', 'ȩ'), ('D', 'Ḑ'), ('d', 'ḑ'), ('H', 'Ḩ'), ('h', 'ḩ')]),
	// k ogonek: 10 letters
	('\u{0328}', &[('A', 'Ą'), ('a', 'ą'), ('E', 'Ę'), ('e', 'ę'), ('I', 'Į'), ('i', 'į'), ('U', 'Ų'), ('u', 'ų'), ('O', 'Ǫ'), ('o', 'ǫ')]),
	// r ring above: 7 letters
	('\u{030A}', &[('A', 'Å'), ('a', 'å'), ('U', 'Ů'), ('u', 'ů'), ('w', 'ẘ'), ('y', 'ẙ'), ('A', '\u{212B}')]),
	// d dot below: 38 letters
	('\u{0323}', &[('B', 'Ḅ'), ('b', 'ḅ'), ('D', 'Ḍ'), ('d', 'ḍ'), ('H', 'Ḥ'), ('h', 'ḥ'), ('K', 'Ḳ'), ('k', 'ḳ'), ('L', 'Ḷ'), ('l', 'ḷ'), ('M', 'Ṃ'), ('m', 'ṃ'), ('N', 'Ṇ'), ('n', 'ṇ'), ('R', 'Ṛ'), ('r', 'ṛ'), ('S', 'Ṣ'), ('s', 'ṣ'), ('T', 'Ṭ'), ('t', 'ṭ'), ('V', 'Ṿ'), ('v', 'ṿ'), ('W', 'Ẉ'), ('w', 'ẉ'), ('Z', 'Ẓ'), ('z', 'ẓ'), ('A', 'Ạ'), ('a', 'ạ'), ('E', 'Ẹ'), ('e', 'ẹ'), ('I', 'Ị'), ('i', 'ị'), ('O', 'Ọ'), ('o', 'ọ'), ('U', 'Ụ'), ('u', 'ụ'), ('Y', 'Ỵ'), ('y', 'ỵ')]),
	// b macron below: 17 letters
	('\u{0331}', &[('B', 'Ḇ'), ('b', 'ḇ'), ('D', 'Ḏ'), ('d', 'ḏ'), ('K', 'Ḵ'), ('k', 'ḵ'), ('L', 'Ḻ'), ('l', 'ḻ'), ('N', 'Ṉ'), ('n', 'ṉ'), ('R', 'Ṟ'), ('r', 'ṟ'), ('T', 'Ṯ'), ('t', 'ṯ'), ('Z', 'Ẕ'), ('z', 'ẕ'), ('h', 'ẖ')]),
];


// --------------------------------------------------------------------------------------------- //
//                                            accents                                            //
// --------------------------------------------------------------------------------------------- //


/// Looks up the combining mark of an accent command, whether it was written braced or bare.
///
/// Searches [`accentMarks`] for `command`, which may be a symbol such as `'` or a letter such as `v`.
///
/// # Inputs
/// - `command`: the character that names the accent, after the backslash.
///
/// # Output
/// Returns `Some(mark)` with the combining mark when `command` is one of the known accents, or `None` otherwise.
fn getAccentMark(command: char) -> Option<char> {
	return accentMarks.iter().find(|(c, _)| *c == command).map(|&(_, mark)| mark);
}


// --------------------------------------------------------------------------------------------- //
//
/// Returns the precomposed letter for `command` applied to `letter`, if the Unicode data has one.
///
/// # Inputs
/// - `command`: the character that names the accent, such as `'` or `v`.
/// - `letter`: the base letter that the accent is applied to.
///
/// # Output
/// Returns `Some(glyph)` with the precomposed letter, or `None` when `command` is not a known accent or the table has no such letter.
fn decodeAccent(command: char, letter: char) -> Option<char> {
	let mark = getAccentMark(command)?;
	let (_, pairs) = combinations.iter().find(|(m, _)| *m == mark)?;
	return pairs.iter().find(|(base, _)| *base == letter).map(|&(_, glyph)| glyph);
}


// --------------------------------------------------------------------------------------------- //
//                                            scanning                                           //
// --------------------------------------------------------------------------------------------- //


/// Index after the run of `\s` starting at `i`.
///
/// # Inputs
/// - `chars`: the text being scanned.
/// - `i`: the index where the run starts.
///
/// # Output
/// Returns `i` itself when `chars[i]` is not whitespace, or the index of the first character after the run otherwise.
fn skipSpace(chars: &[char], mut i: usize) -> usize {
	while chars.get(i).is_some_and(|&c| _isRegexSpace(c)) {
		i += 1;
	}
	return i;
}


/// Whether `c` is whitespace for the `\s` of a regular expression (`\s` without Unicode properties).
///
/// # Inputs
/// - `c`: the character to test.
///
/// # Output
/// Returns `true` for a space, tab, line feed, carriage return, vertical tab or form feed.
fn _isRegexSpace(c: char) -> bool {
	return matches!(c, ' ' | '\t' | '\n' | '\r' | '\x0B' | '\x0C');
}


// --------------------------------------------------------------------------------------------- //
//
/// Index after `expected` if it is at `i`.
///
/// # Inputs
/// - `chars`: the text being scanned.
/// - `i`: the index to test.
/// - `expected`: the character that must be at `i`.
///
/// # Output
/// Returns `Some(i + 1)` when `chars[i]` is `expected`, or `None` otherwise, including when `i` is past the end.
fn take(chars: &[char], i: usize, expected: char) -> Option<usize> {
	return (chars.get(i) == Some(&expected)).then_some(i + 1);
}


// --------------------------------------------------------------------------------------------- //
//
/// Whether `pattern` occurs at `i`.
///
/// # Inputs
/// - `chars`: the text being scanned.
/// - `i`: the index where the pattern must start.
/// - `pattern`: the text to look for, compared character by character.
///
/// # Output
/// Returns `true` when every character of `pattern` matches, and `false` when the text ends first.
fn hasPrefixAt(chars: &[char], i: usize, pattern: &str) -> bool {
	return pattern.chars().enumerate().all(|(k, p)| chars.get(i + k) == Some(&p));
}


// --------------------------------------------------------------------------------------------- //
//
/// The ASCII letter at `i`.
///
/// # Inputs
/// - `chars`: the text being scanned.
/// - `i`: the index to read.
///
/// # Output
/// Returns `Some(letter)` when `chars[i]` is an ASCII letter, or `None` otherwise.
fn getAsciiLetterAt(chars: &[char], i: usize) -> Option<char> {
	return chars.get(i).copied().filter(char::is_ascii_alphabetic);
}


// --------------------------------------------------------------------------------------------- //
//
/// Index after the run of ASCII letters starting at `i`.
///
/// # Inputs
/// - `chars`: the text being scanned.
/// - `i`: the index where the run starts.
///
/// # Output
/// Returns `i` itself when `chars[i]` is not an ASCII letter, or the index of the first character after the run otherwise.
fn findLetterRunEnd(chars: &[char], mut i: usize) -> usize {
	while chars.get(i).is_some_and(char::is_ascii_alphabetic) {
		i += 1;
	}
	return i;
}


// --------------------------------------------------------------------------------------------- //
//
/// The character after the backslash at `i`, if `chars[i]` is a backslash.
///
/// # Inputs
/// - `chars`: the text being scanned.
/// - `i`: the index to read.
///
/// # Output
/// Returns `Some(next)` with the character after the backslash, or `None` when `chars[i]` is not a backslash or the backslash is the last character.
fn getCommandAt(chars: &[char], i: usize) -> Option<char> {
	if chars.get(i) != Some(&'\\') {
		return None;
	}
	return chars.get(i + 1).copied();
}


// --------------------------------------------------------------------------------------------- //
//
/// The letter that an accent command at `i` takes, and the index after it.
/// The argument is a braced letter, possibly after spaces, or with `bare` set, a single letter directly after the command.
///
/// # Inputs
/// - `chars`: the text being scanned.
/// - `i`: the index just after the accent command.
/// - `bare`: whether a single letter without braces is accepted.
///
/// # Output
/// Returns `Some((end, letter))` with the index after the argument and the letter it holds, or `None` when there is no such argument.
fn readAccentArgument(chars: &[char], i: usize, bare: bool) -> Option<(usize, char)> {
	let j = skipSpace(chars, i);
	if chars.get(j) == Some(&'{') {
		return _readBracedLetter(chars, j);
	}
	if bare {
		return getAsciiLetterAt(chars, i).map(|letter| (i + 1, letter));
	}
	return None;
}


/// The letter of a braced group `{ a }` at `i`, with the index after its closing brace.
///
/// Spaces are allowed after the opening brace and before the closing brace.
///
/// # Inputs
/// - `chars`: the text being scanned.
/// - `i`: the index of the opening brace.
///
/// # Output
/// Returns `Some((end, letter))` with the index after the closing brace and the ASCII letter inside, or `None` when the group does not have that form.
fn _readBracedLetter(chars: &[char], i: usize) -> Option<(usize, char)> {
	let j = take(chars, i, '{')?;
	let j = skipSpace(chars, j);
	let letter = getAsciiLetterAt(chars, j)?;
	let end = take(chars, skipSpace(chars, j + 1), '}')?;
	return Some((end, letter));
}


// --------------------------------------------------------------------------------------------- //
//
/// Whether `token` is a DOI or a URL.
/// Such a token keeps its `--` and `---`.
///
/// Leading brackets and quotation marks are ignored.
/// The token counts as a locator when it contains `://` or `doi.org/`, starts with `www.` or `doi:`, or begins with a DOI prefix (see [`_isDoiPrefix`]).
/// The match is case-insensitive.
///
/// # Inputs
/// - `token`: a whitespace-delimited token of the text.
///
/// # Output
/// Returns `true` when the token is a DOI or a URL, and `false` otherwise.
fn isLocator(token: &str) -> bool {
	let token = token.trim_start_matches(['{', '(', '[', '<', '"']);
	let lower = token.to_ascii_lowercase();
	return lower.contains("://") || lower.contains("doi.org/") || lower.starts_with("www.") || lower.starts_with("doi:") || _isDoiPrefix(&lower);
}


/// Whether `token` begins with a DOI prefix, `10.` followed by digits and a slash.
///
/// # Inputs
/// - `token`: the text to test, already in lower case when called from [`isLocator`].
///
/// # Output
/// Returns `true` when `token` starts with `10.`, one or more digits, and `/`, and `false` otherwise.
fn _isDoiPrefix(token: &str) -> bool {
	return token.strip_prefix("10.").is_some_and(|rest| {
		let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
		return digits > 0 && rest[digits ..].starts_with('/');
	});
}


// --------------------------------------------------------------------------------------------- //
//                                           ensuremath                                          //
// --------------------------------------------------------------------------------------------- //


/// The command that [`_decodeEnsuremath`] rewrites, with its backslash.
const ensureMathCommand: &str = "\\ensuremath";


// --------------------------------------------------------------------------------------------- //
//
/// Deepest nesting of brace groups that is decoded.
/// Deeper text is left as written, so that untrusted input cannot exhaust the stack.
const maxNesting: usize = 128;


// --------------------------------------------------------------------------------------------- //
//
/// Index of the `}` that closes the `{` at `open`, or `None` when the group is not closed.
/// An escaped character, such as `\{`, never counts as a brace.
///
/// `open` must index a `{`, as every caller checks.
///
/// # Inputs
/// - `chars`: the text being scanned.
/// - `open`: the index of the opening brace.
///
/// # Output
/// Returns `Some(close)` with the index of the matching closing brace, or `None` when the text ends before the group closes.
fn findMatchingBrace(chars: &[char], open: usize) -> Option<usize> {
	let mut depth = 0usize;
	let mut i = open;
	while i < chars.len() {
		match chars[i] {
			'\\' => i += 2,
			'{' => {
				depth += 1;
				i += 1;
			}
			'}' => {
				depth -= 1;
				if depth == 0 {
					return Some(i);
				}
				i += 1;
			}
			_ => i += 1,
		}
	}
	return None;
}


// --------------------------------------------------------------------------------------------- //
//
/// Whether `\ensuremath` starts at `i` and is not the prefix of a longer command name.
///
/// # Inputs
/// - `chars`: the text being scanned.
/// - `i`: the index of the backslash.
///
/// # Output
/// Returns `true` when `\ensuremath` starts at `i` and the next character is not an ASCII letter, and `false` otherwise.
fn isEnsuremathStart(chars: &[char], i: usize) -> bool {
	if ! hasPrefixAt(chars, i, ensureMathCommand) {
		return false;
	}
	return match chars.get(i + ensureMathCommand.len()) {
		None => true,
		Some(c) => ! c.is_ascii_alphabetic(),
	};
}


// --------------------------------------------------------------------------------------------- //
//
/// The argument of the `\ensuremath` at `i`, and the index after the whole invocation.
/// The argument is a brace group, or else the one command that follows; spaces are allowed before it.
///
/// # Inputs
/// - `chars`: the text being scanned.
/// - `i`: the index of the backslash that starts `\ensuremath`.
///
/// # Output
/// Returns `Some((argument, next))` with the characters of the argument, without its braces for a group, and the index after the invocation, or `None` when there is no argument.
fn getEnsuremathArgument(chars: &[char], i: usize) -> Option<(&[char], usize)> {
	let k = _skipSpaceAny(chars, i + ensureMathCommand.len());
	return match *chars.get(k)? {
		'{' => {
			let close = findMatchingBrace(chars, k)?;
			Some((&chars[k + 1 .. close], close + 1))
		}
		'\\' => {
			let end = findLetterRunEnd(chars, k + 1);
			(end > k + 1).then_some((&chars[k .. end], end))
		}
		_ => None,
	};
}


/// Index after the run of Unicode whitespace starting at `i`, as Julia's `isspace` reads it.
///
/// # Inputs
/// - `chars`: the text being scanned.
/// - `i`: the index where the run starts.
///
/// # Output
/// Returns `i` itself when `chars[i]` is not whitespace, or the index of the first character after the run otherwise.
fn _skipSpaceAny(chars: &[char], mut i: usize) -> usize {
	while chars.get(i).is_some_and(|c| c.is_whitespace()) {
		i += 1;
	}
	return i;
}


// --------------------------------------------------------------------------------------------- //
//                                           conversion                                          //
// --------------------------------------------------------------------------------------------- //


/// A matcher: at the given index it may claim a match, returning the index after the match and the replacement text.
/// The index after a match is always greater than the index of the match.
type Matcher = fn(&[char], usize) -> Option<(usize, String)>;


// --------------------------------------------------------------------------------------------- //
//
/// Converts TeX commands in `input` to Unicode: accents, letter commands, dashes, quotation marks, `\&`, and `\ensuremath` wrappers.
/// Grouping braces around a single non-ASCII character are removed, while other braces, math and unknown commands are kept.
///
/// Like `decodeBibtex`, the dashes inside a DOI or a URL are kept.
/// The tolerance for grouping braces and whitespace follows the Julia code.
///
/// # Inputs
/// - `input`: the TeX text to convert.
///
/// # Output
/// Returns the converted text.
pub fn decodeTex(input: &str) -> String {
	let chars: Vec<char> = input.chars().collect();
	let text = _decodeEnsuremath(&chars, false, 0);
	let text = text.replace("\\&", "&");
	let text = _rewriteStr(&text, _matchGroupAccentBracedLetter);
	let text = _rewriteStr(&text, _matchGroupAccentLetter);
	let text = _rewriteStr(&text, _matchGroupDotless);
	let text = _rewriteStr(&text, _matchBeyondJulia);
	let text = _rewriteStr(&text, _matchAccentBracedLetter);
	let text = _rewriteStr(&text, _matchLetterCommand);
	let text = _rewriteStr(&text, _matchTildeCommand);
	let text = _replacePunctuation(&text);
	let text = _rewriteStr(&text, _matchAccentBracedAny);
	let text = _rewriteStr(&text, _matchAccentBareLetter);
	return _rewriteStr(&text, _matchGroupAroundGlyph);
}


/// Rewrites every `\ensuremath` into plain math: `\ensuremath{\beta}` becomes `$\beta$`.
/// Inside math only the wrapper is removed.
/// `inMath` says whether `chars` is already inside `$...$`.
///
/// # Inputs
/// - `chars`: the text to rewrite.
/// - `inMath`: whether `chars` is already inside math.
/// - `depth`: the brace nesting depth of `chars`, which stops the recursion at [`maxNesting`].
///
/// # Output
/// Returns the rewritten text, or `chars` unchanged when it does not mention `\ensuremath` or is nested too deeply.
fn _decodeEnsuremath(chars: &[char], inMath: bool, depth: usize) -> String {
	let mentioned = (0 .. chars.len()).any(|i| hasPrefixAt(chars, i, ensureMathCommand));
	if depth > maxNesting || ! mentioned {
		return chars.iter().collect();
	}
	let mut out = String::with_capacity(chars.len());
	let mut inMath = inMath;
	let mut i = 0;
	while i < chars.len() {
		let c = chars[i];
		if c == '\\' && ! isEnsuremathStart(chars, i) {
			// Copy the escape with the character it escapes, so that `\$` is never a delimiter.
			out.push(c);
			if let Some(&escaped) = chars.get(i + 1) {
				out.push(escaped);
			}
			i += 2;
			continue;
		}
		if c == '$' {
			// `$$` toggles once, as one delimiter.
			if chars.get(i + 1) == Some(&'$') {
				out.push_str("$$");
				i += 2;
			} else {
				out.push('$');
				i += 1;
			}
			inMath = ! inMath;
			continue;
		}
		if c == '{'
			&& let Some(close) = findMatchingBrace(chars, i)
		{
			let inner = &chars[i + 1 .. close];
			let decoded = _decodeEnsuremath(inner, inMath, depth + 1);
			if _wrapsOnlyEnsuremath(inner) {
				out.push_str(decoded.trim());
			} else {
				out.push('{');
				out.push_str(&decoded);
				out.push('}');
			}
			i = close + 1;
			continue;
		}
		if ! isEnsuremathStart(chars, i) {
			out.push(c);
			i += 1;
			continue;
		}
		match getEnsuremathArgument(chars, i) {
			None => {
				// No argument to claim: the macro stays as it was written.
				out.push_str(ensureMathCommand);
				i += ensureMathCommand.len();
			}
			Some((argument, next)) => {
				let argument = _decodeEnsuremath(argument, true, depth + 1);
				let argument = argument.trim();
				if ! argument.is_empty() {
					if inMath {
						out.push_str(argument);
					} else {
						out.push('$');
						out.push_str(argument);
						out.push('$');
					}
				}
				i = next;
			}
		}
	}
	return out;
}


/// Whether a brace group's content is nothing but one `\ensuremath`, possibly in further groups.
/// Such a group only existed to hold the macro together, so it is dropped with the macro.
///
/// # Inputs
/// - `inner`: the characters inside a brace group, without the braces.
///
/// # Output
/// Returns `true` when `inner` is one `\ensuremath` invocation, possibly inside further groups, and nothing else, and `false` otherwise.
fn _wrapsOnlyEnsuremath(inner: &[char]) -> bool {
	let mut s = _trimChars(inner);
	loop {
		if s.is_empty() {
			return false;
		}
		if s[0] != '{' {
			break;
		}
		match findMatchingBrace(s, 0) {
			Some(close) if close + 1 == s.len() => s = _trimChars(&s[1 .. close]),
			_ => return false,
		}
	}
	if ! isEnsuremathStart(s, 0) {
		return false;
	}
	return matches!(getEnsuremathArgument(s, 0), Some((_, next)) if next >= s.len());
}


/// `chars` without its leading and trailing whitespace.
///
/// # Inputs
/// - `chars`: the text to trim.
///
/// # Output
/// Returns the slice between the first and the last non-whitespace character, which is empty when there is none.
fn _trimChars(chars: &[char]) -> &[char] {
	let start = chars.iter().position(|c| ! c.is_whitespace()).unwrap_or(chars.len());
	let end = chars.iter().rposition(|c| ! c.is_whitespace()).map_or(start, |p| p + 1);
	return &chars[start .. end];
}


/// [`_rewrite`] applied to a string.
///
/// # Inputs
/// - `text`: the text to rewrite.
/// - `matcher`: the matcher tried at each position.
///
/// # Output
/// Returns the rewritten text as a string.
fn _rewriteStr(text: &str, matcher: Matcher) -> String {
	let chars: Vec<char> = text.chars().collect();
	return _rewrite(&chars, matcher);
}


/// Rewrites `chars` from left to right.
/// Where `matcher` claims a match, the replacement is output and scanning resumes after the match; elsewhere the character is copied.
///
/// # Inputs
/// - `chars`: the text to rewrite.
/// - `matcher`: the matcher tried at each position.
///
/// # Output
/// Returns the rewritten text as a string.
fn _rewrite(chars: &[char], matcher: Matcher) -> String {
	let mut out = String::with_capacity(chars.len());
	let mut i = 0;
	while i < chars.len() {
		match matcher(chars, i) {
			Some((end, replacement)) => {
				out.push_str(&replacement);
				i = end;
			}
			None => {
				out.push(chars[i]);
				i += 1;
			}
		}
	}
	return out;
}


/// `{ \"{o} }` becomes `\"o`: a grouped accent whose letter is itself braced.
///
/// # Inputs
/// - `chars`: the text being scanned.
/// - `i`: the index where a match may start.
///
/// # Output
/// Returns `Some((end, replacement))` with the index after the match and the replacement text, or `None` when there is no match at `i`.
fn _matchGroupAccentBracedLetter(chars: &[char], i: usize) -> Option<(usize, String)> {
	let j = skipSpace(chars, take(chars, i, '{')?);
	let command = getCommandAt(chars, j).filter(|c| symbolAccents.contains(c))?;
	let (end, letter) = readAccentArgument(chars, j + 2, false)?;
	let end = take(chars, skipSpace(chars, end), '}')?;
	return Some((end, format!("\\{command}{letter}")));
}


/// `{ \"o }` becomes `\"o`: a grouped accent with a bare letter.
///
/// # Inputs
/// - `chars`: the text being scanned.
/// - `i`: the index where a match may start.
///
/// # Output
/// Returns `Some((end, replacement))` with the index after the match and the replacement text, or `None` when there is no match at `i`.
fn _matchGroupAccentLetter(chars: &[char], i: usize) -> Option<(usize, String)> {
	let j = skipSpace(chars, take(chars, i, '{')?);
	let command = getCommandAt(chars, j).filter(|c| symbolAccents.contains(c))?;
	let k = skipSpace(chars, j + 2);
	let letter = getAsciiLetterAt(chars, k)?;
	let end = take(chars, skipSpace(chars, k + 1), '}')?;
	return Some((end, format!("\\{command}{letter}")));
}


/// `{\i}` becomes `\i`, and `{\j}` becomes `\j`.
///
/// # Inputs
/// - `chars`: the text being scanned.
/// - `i`: the index where a match may start.
///
/// # Output
/// Returns `Some((end, replacement))` with the index after the match and the replacement text, or `None` when there is no match at `i`.
fn _matchGroupDotless(chars: &[char], i: usize) -> Option<(usize, String)> {
	let j = skipSpace(chars, take(chars, i, '{')?);
	let command = getCommandAt(chars, j).filter(|c| matches!(*c, 'i' | 'j'))?;
	let end = take(chars, skipSpace(chars, j + 2), '}')?;
	return Some((end, format!("\\{command}")));
}


/// `\"{o}` becomes `\"o`, for the symbol accents only.
///
/// # Inputs
/// - `chars`: the text being scanned.
/// - `i`: the index where a match may start.
///
/// # Output
/// Returns `Some((end, replacement))` with the index after the match and the replacement text, or `None` when there is no match at `i`.
fn _matchAccentBracedLetter(chars: &[char], i: usize) -> Option<(usize, String)> {
	let command = getCommandAt(chars, i).filter(|c| symbolAccents.contains(c))?;
	let (end, letter) = readAccentArgument(chars, i + 2, false)?;
	return Some((end, format!("\\{command}{letter}")));
}


/// The commands that the Julia code does not know: text symbols, `\textcommabelow`, stacked accents, and a letter accent followed by a space.
///
/// # Inputs
/// - `chars`: the text being scanned.
/// - `i`: the index where a match may start.
///
/// # Output
/// Returns `Some((end, replacement))` with the index after the match and the character, or `None` when there is no match at `i`.
fn _matchBeyondJulia(chars: &[char], i: usize) -> Option<(usize, String)> {
	let start = take(chars, i, '\\')?;
	let endName = findLetterRunEnd(chars, start);
	let name: String = chars[start .. endName].iter().collect();
	let spaced = endName == start + 1 && chars.get(endName).is_some_and(|&c| _isRegexSpace(c));
	let known = name == "textcommabelow" || textSymbols.iter().any(|(n, _)| *n == name);
	if known || spaced {
		return decodeLimitedCommand(chars, i).map(|(text, end)| (end, text));
	}
	let command = *chars.get(start)?;
	return _readStackedAccent(chars, command, i + 2).map(|(glyph, end)| (end, glyph.to_string()));
}


/// `\ss`, `\l{}` and the other letter commands, which take no argument.
///
/// # Inputs
/// - `chars`: the text being scanned.
/// - `i`: the index where a match may start.
///
/// # Output
/// Returns `Some((end, replacement))` with the index after the match and the letter, or `None` when there is no match at `i`.
fn _matchLetterCommand(chars: &[char], i: usize) -> Option<(usize, String)> {
	let start = take(chars, i, '\\')?;
	let endName = findLetterRunEnd(chars, start);
	let name: String = chars[start .. endName].iter().collect();
	let (_, glyph) = letterCommands.iter().find(|(n, _)| *n == name)?;
	let end = if hasPrefixAt(chars, endName, "{}") { endName + 2 } else { endName };
	return Some((end, glyph.to_string()));
}


/// `\textasciitilde`, with or without its `{}`, becomes `~`.
/// Julia reads the bare command even when a letter follows (`\textasciitildea` gives `~a`), so there is no lookahead here.
///
/// # Inputs
/// - `chars`: the text being scanned.
/// - `i`: the index where a match may start.
///
/// # Output
/// Returns `Some((end, replacement))` with the index after the match and the replacement `~`, or `None` when there is no match at `i`.
fn _matchTildeCommand(chars: &[char], i: usize) -> Option<(usize, String)> {
	const commandName: &str = "textasciitilde";
	let start = take(chars, i, '\\')?;
	if ! hasPrefixAt(chars, start, commandName) {
		return None;
	}
	let endName = start + commandName.len();
	let end = if hasPrefixAt(chars, endName, "{}") { endName + 2 } else { endName };
	return Some((end, "~".to_owned()));
}


/// Replaces the dashes and quotation marks of [`punctuation`], except the dashes in a DOI or URL.
///
/// The patterns are applied in the order of [`punctuation`], one pattern at a time.
///
/// # Inputs
/// - `text`: the text to rewrite.
///
/// # Output
/// Returns the text with the dashes and quotation marks replaced by their Unicode characters.
fn _replacePunctuation(text: &str) -> String {
	return punctuation.iter().fold(text.to_owned(), |text, &(pattern, glyph)| {
		let glyph = glyph.to_string();
		let dash = pattern.starts_with('-');
		return _mapTokens(&text, |token| if dash && isLocator(token) { token.to_owned() } else { token.replace(pattern, &glyph) })
	});
}


/// Applies `change` to each whitespace-delimited token and keeps the whitespace.
///
/// # Inputs
/// - `text`: the text to rewrite.
/// - `change`: the function that returns the new text of each token.
///
/// # Output
/// Returns the text with every token replaced by `change`, and every whitespace character kept as it was.
fn _mapTokens(text: &str, mut change: impl FnMut(&str) -> String) -> String {
	let mut out = String::with_capacity(text.len());
	let mut tokenStart: Option<usize> = None;
	for (i, c) in text.char_indices() {
		if c.is_whitespace() {
			if let Some(start) = tokenStart.take() {
				out.push_str(&change(&text[start .. i]));
			}
			out.push(c);
		} else if tokenStart.is_none() {
			tokenStart = Some(i);
		}
	}
	if let Some(start) = tokenStart {
		out.push_str(&change(&text[start ..]));
	}
	return out;
}


/// `\v{c}` becomes `č`, when the Unicode data has the letter.
///
/// # Inputs
/// - `chars`: the text being scanned.
/// - `i`: the index where a match may start.
///
/// # Output
/// Returns `Some((end, replacement))` with the index after the match and the precomposed letter, or `None` when there is no match at `i`.
fn _matchAccentBracedAny(chars: &[char], i: usize) -> Option<(usize, String)> {
	let command = getCommandAt(chars, i)?;
	let (end, letter) = readAccentArgument(chars, i + 2, false)?;
	return decodeAccent(command, letter).map(|glyph| (end, glyph.to_string()));
}


/// `\'a` becomes `á`, for an accent that is not braced.
/// Letter-named accents need braces.
///
/// # Inputs
/// - `chars`: the text being scanned.
/// - `i`: the index where a match may start.
///
/// # Output
/// Returns `Some((end, replacement))` with the index after the match and the precomposed letter, or `None` when there is no match at `i`.
fn _matchAccentBareLetter(chars: &[char], i: usize) -> Option<(usize, String)> {
	let command = getCommandAt(chars, i).filter(|c| ! c.is_ascii_alphabetic())?;
	let letter = getAsciiLetterAt(chars, i + 2)?;
	return decodeAccent(command, letter).map(|glyph| (i + 3, glyph.to_string()));
}


/// `{Š}` becomes `Š`: a group of one non-ASCII character loses its braces.
///
/// # Inputs
/// - `chars`: the text being scanned.
/// - `i`: the index where a match may start.
///
/// # Output
/// Returns `Some((end, replacement))` with the index after the match and the character alone, or `None` when there is no match at `i`.
fn _matchGroupAroundGlyph(chars: &[char], i: usize) -> Option<(usize, String)> {
	let j = skipSpace(chars, take(chars, i, '{')?);
	let glyph = chars.get(j).copied().filter(|c| ! c.is_ascii())?;
	let end = take(chars, skipSpace(chars, j + 1), '}')?;
	return Some((end, glyph.to_string()));
}


// --------------------------------------------------------------------------------------------- //
//
/// Converts Unicode characters in `input` to TeX, as `encodeTex` does.
///
/// A `&` is escaped as `\&`, unless the run of backslashes before it is odd, which means that it is already escaped.
/// Left and right double quotation marks become ```` `` ```` and `''`.
/// The ASCII double quote and other ASCII characters are kept.
/// The `~` character is written as `\textasciitilde{}`, as the Julia code writes it.
/// Two keys of `tex2utf8` give `~`, so the result depends on the dictionary and is not a rule of TeX; a BibTeX writer should review it.
///
/// Unlike the Julia code, a letter that opens a brace group gets a group of its own, `{Ö}` giving `{{\"O}}`, when it is all the group holds or the group is outermost.
/// BibTeX changes the case of `{\"O}`, and [`decodeBibtex`] removes its braces.
/// The braces of a command argument, as in `\emph{é}`, are left alone.
///
/// # Inputs
/// - `input`: the Unicode text to convert.
///
/// # Output
/// Returns the TeX text for `input`.
pub fn encodeTex(input: &str) -> String {
	let mut out = String::with_capacity(input.len());
	let mut backslashes = 0usize;
	let chars: Vec<char> = input.chars().collect();
	let arguments = findArgumentPositions(&chars);
	let mut depth = 0usize;
	for (i, &ch) in chars.iter().enumerate() {
		let escaped = backslashes % 2 == 1;
		if ch == '{' && ! escaped {
			depth += 1;
		} else if ch == '}' && ! escaped {
			depth = depth.saturating_sub(1);
		}
		if ch.is_alphabetic() && ! ch.is_ascii() && endsWithAccentCommand(&out) {
			// `\'é` must not become `\'\'e`, which does not compile: the letter stays as typed.
			out.push(ch);
		} else if ch.is_alphabetic() && ! ch.is_ascii() {
			let closes = chars.get(i + 1) == Some(&'}');
			// `{` must open a group here, and not be `\{`.
			let opens = i > 0 && chars[i - 1] == '{' && ! arguments[i - 1] && (i < 2 || chars[i - 2] != '\\');
			_encodeLetter(&mut out, ch, opens && (closes || depth == 1), closes);
		} else if let Some((_, tex)) = specialToTex.iter().find(|(c, _)| *c == ch) {
			out.push_str(tex);
		} else if ch == '&' {
			// An odd run of backslashes escapes the `&`; an even run is a line break and does not.
			if backslashes % 2 == 1 {
				out.push('&');
			} else {
				out.push_str("\\&");
			}
		} else if ch.is_ascii() {
			out.push(ch);
		} else {
			out.push_str(&_encodeAccentFallback(ch));
		}
		backslashes = if ch == '\\' { backslashes + 1 } else { 0 };
	}
	return out;
}


/// Whether `before` ends with an accent command that still waits for its argument, such as `\'` or `\c`.
///
/// # Inputs
/// - `before`: the TeX that precedes a letter.
///
/// # Output
/// Returns `true` if the next token is the argument of an accent.
pub(crate) fn endsWithAccentCommand(before: &str) -> bool {
	let mut rest = before.trim_end().chars();
	let Some(command) = rest.next_back() else {
		return false;
	};
	let backslashes = rest.as_str().len() - rest.as_str().trim_end_matches('\\').len();
	return backslashes % 2 == 1 && getAccentMark(command).is_some();
}


// --------------------------------------------------------------------------------------------- //
//
/// Writes a non-ASCII letter for [`encodeTex`], in a group of its own if `group` is set.
///
/// The `{}` that ends a letter command is left out before a `}`.
///
/// # Inputs
/// - `out`: the TeX written so far, to which the letter is appended.
/// - `ch`: the letter.
/// - `group`: whether to put a command in braces.
/// - `closes`: whether a `}` follows the letter in the input.
fn _encodeLetter(out: &mut String, ch: char, group: bool, closes: bool) {
	let tex = match specialToTex.iter().find(|(c, _)| *c == ch) {
		Some(&(_, tex)) => tex.to_owned(),
		None => _encodeAccentFallback(ch),
	};
	let group = group && tex.starts_with('\\');
	let tex = match tex.strip_suffix("{}") {
		Some(word) if group || closes => word,
		_ => &tex,
	};
	if group {
		out.push('{');
		out.push_str(tex);
		out.push('}');
	} else {
		out.push_str(tex);
	}
}


// --------------------------------------------------------------------------------------------- //
//
/// The TeX accent that spells `ch` as an ASCII letter with one combining mark, as in `\v{t}`.
///
/// The symbol accents of [`symbolAccents`] are written without braces, as in `\'a`.
///
/// # Inputs
/// - `ch`: the non-ASCII character to spell.
///
/// # Output
/// Returns the TeX accent for `ch`, or `ch` itself as a string when the tables have no entry for it.
fn _encodeAccentFallback(ch: char) -> String {
	let found = combinations.iter().find_map(|(mark, pairs)| pairs.iter().find(|(_, glyph)| *glyph == ch).map(|&(base, _)| (base, *mark)));
	let Some((base, mark)) = found else {
		return ch.to_string();
	};
	let Some(command) = accentMarks.iter().find(|(_, m)| *m == mark).map(|&(c, _)| c) else {
		return ch.to_string();
	};
	return if symbolAccents.contains(&command) { format!("\\{command}{base}") } else { format!("\\{command}{{{base}}}") };
}


// --------------------------------------------------------------------------------------------- //
//                                              math                                             //
// --------------------------------------------------------------------------------------------- //


/// A math delimiter: `$..$`, `$$..$$`, `\(..\)` or `\[..\]`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Delimiter {
	Dollar,
	Display,
	Paren,
	Bracket,
}


impl Delimiter {
	/// Number of characters in the opening or the closing delimiter.
	///
	/// # Output
	/// Returns `1` for [`Delimiter::Dollar`], and `2` for the other delimiters.
	fn getLength(self) -> usize {
		return match self {
			Delimiter::Dollar => 1,
			_ => 2,
		};
	}
}


// --------------------------------------------------------------------------------------------- //
//
/// What the other pieces of a concatenated value say about math in one of them.
///
/// `open` is the delimiter left open by the pieces before, and `later` says which closing delimiters, by [`Delimiter`], the pieces after have outside every group.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct MathContext {
	open: Option<Delimiter>,
	later: [bool; 4],
}


// --------------------------------------------------------------------------------------------- //
//
/// The math of one piece of TeX.
/// The BibTeX reader and writer share it, so that they agree on what is math.
///
/// # Fields
/// - `math`: for each character, whether it is part of math, delimiters included.
/// - `unmatched`: the positions of the `$` that have no partner, which are ordinary text.
/// - `open`: the delimiter left open for the pieces after.
pub(crate) struct MathScan {
	pub(crate) math: Vec<bool>,
	pub(crate) unmatched: Vec<usize>,
	open: Option<Delimiter>,
}


// --------------------------------------------------------------------------------------------- //
//
/// The positions of closing delimiters, by brace group and [`Delimiter`].
type Closers = HashMap<(usize, usize), Vec<usize>>;


// --------------------------------------------------------------------------------------------- //
//
/// The brace group of each character (0 outside every group), and the positions of the closing delimiters of each group.
///
/// # Inputs
/// - `chars`: the text to scan.
///
/// # Output
/// Returns the group of each character, and the [`Closers`] map from each group and [`Delimiter`] to the positions of its closing delimiters, in order.
fn findClosingDelimiters(chars: &[char]) -> (Vec<usize>, Closers) {
	let mut groups = vec![0; chars.len()];
	let mut closers = Closers::new();
	let mut stack = vec![0];
	let mut count = 0;
	let mut i = 0;
	while i < chars.len() {
		let group = stack.last().copied().unwrap_or(0);
		groups[i] = group;
		let mut close = |kind: Delimiter| {
			closers.entry((group, kind as usize)).or_default().push(i);
		};
		match chars[i] {
			'\\' => {
				match chars.get(i + 1) {
					Some(')') => close(Delimiter::Paren),
					Some(']') => close(Delimiter::Bracket),
					_ => {}
				}
				if i + 1 < chars.len() {
					groups[i + 1] = group;
				}
				i += 1;
			}
			'$' => {
				close(Delimiter::Dollar);
				if chars.get(i + 1) == Some(&'$') {
					close(Delimiter::Display);
				}
			}
			'{' => {
				count += 1;
				stack.push(count);
			}
			'}' if stack.len() > 1 => {
				stack.pop();
			}
			_ => {}
		}
		i += 1;
	}
	return (groups, closers);
}


// --------------------------------------------------------------------------------------------- //
//
/// Finds the math of `chars`.
/// An opening delimiter counts only if it is closed in the same brace group, or, outside every group, in a later piece; otherwise it is ordinary text.
/// Delimiters in the verbatim arguments of commands do not count.
///
/// # Inputs
/// - `chars`: the piece of TeX to scan.
/// - `context`: what the other pieces say about math in this one, see [`MathContext`].
///
/// # Output
/// Returns the [`MathScan`] of `chars`, with the math flags, the unmatched `$` positions, and the delimiter left open.
pub(crate) fn scanMath(chars: &[char], context: MathContext) -> MathScan {
	let (groups, closers) = findClosingDelimiters(chars);
	let closer = |group: usize, kind: Delimiter, from: usize| {
		let found = closers.get(&(group, kind as usize))?;
		return found.get(found.partition_point(|&p| p < from)).copied()
	};
	let mut math = vec![false; chars.len()];
	let mut unmatched = Vec::new();
	let mut open = None;
	let mut i = 0;
	if let Some(kind) = context.open {
		match closer(0, kind, 0) {
			Some(end) => i = end + kind.getLength(),
			None => {
				i = chars.len();
				open = Some(kind);
			}
		}
		math[.. i].fill(true);
	}
	while i < chars.len() {
		let next = chars.get(i + 1);
		let kind = match chars[i] {
			'$' if next == Some(&'$') => Delimiter::Display,
			'$' => Delimiter::Dollar,
			'\\' if next == Some(&'(') => Delimiter::Paren,
			'\\' if next == Some(&'[') => Delimiter::Bracket,
			'\\' => {
				i = getVerbatimArgument(chars, i).map_or(i + 2, |argument| argument.end);
				continue;
			}
			_ => {
				i += 1;
				continue;
			}
		};
		let length = kind.getLength();
		if let Some(end) = closer(groups[i], kind, i + length) {
			math[i .. end + length].fill(true);
			i = end + length;
		} else if groups[i] == 0 && context.later[kind as usize] {
			math[i ..].fill(true);
			open = Some(kind);
			break;
		} else {
			if chars[i] == '$' {
				unmatched.extend(i .. i + length);
			}
			i += length;
		}
	}
	return MathScan { math, unmatched, open };
}


// --------------------------------------------------------------------------------------------- //
//
/// The context of each piece of a value joined by `#`, given its text pieces in order, so that math may open in one piece and close in another, as in `"$" # m # "$"`.
///
/// # Inputs
/// - `pieces`: the text pieces of the value, in order.
///
/// # Output
/// Returns one [`MathContext`] per piece.
/// When there are fewer than two pieces, every context is the default.
pub(crate) fn findMathContexts(pieces: &[&str]) -> Vec<MathContext> {
	let mut contexts = vec![MathContext::default(); pieces.len()];
	if pieces.len() < 2 {
		return contexts;
	}
	let mut later = [false; 4];
	for (context, piece) in contexts.iter_mut().zip(pieces).rev() {
		context.later = later;
		let chars: Vec<char> = piece.chars().collect();
		for (group, kind) in findClosingDelimiters(&chars).1.into_keys() {
			later[kind] |= group == 0;
		}
	}
	let mut open = None;
	for (context, piece) in contexts.iter_mut().zip(pieces) {
		context.open = open;
		let chars: Vec<char> = piece.chars().collect();
		open = scanMath(&chars, *context).open;
	}
	return contexts;
}


// --------------------------------------------------------------------------------------------- //
//
/// Commands, besides those for citations, whose argument is not ordinary text.
const verbatimCommands: &[&str] = &["url", "nolinkurl", "href", "path", "ensuremath", "doi", "label", "ref", "eqref", "pageref", "vref", "autoref", "nameref", "cref", "Cref"];


// --------------------------------------------------------------------------------------------- //
//
/// The longest optional argument that is looked through, which keeps the scan linear.
const maxOptional: usize = 1000;


// --------------------------------------------------------------------------------------------- //
//
/// For the command at `i` (a backslash), the argument that TeX does not read as ordinary text, braces included: a locator, a key, or math.
/// An unclosed one runs to the end.
/// Optional arguments before it are ordinary text and not part of it.
///
/// # Inputs
/// - `chars`: the text being scanned.
/// - `i`: the index of the backslash.
///
/// # Output
/// Returns `Some(range)` with the range of the braced argument, braces included, or `None` when the command is not verbatim or has no braced argument.
pub(crate) fn getVerbatimArgument(chars: &[char], i: usize) -> Option<std::ops::Range<usize>> {
	let start = take(chars, i, '\\')?;
	let endName = findLetterRunEnd(chars, start);
	let name: String = chars[start .. endName].iter().collect();
	let cites = name.to_ascii_lowercase().contains("cite") && ! matches!(name.as_str(), "citetext" | "defcitealias");
	if ! cites && ! verbatimCommands.contains(&name.as_str()) {
		return None;
	}
	let mut j = skipSpace(chars, endName);
	if chars.get(j) == Some(&'*') {
		j = skipSpace(chars, j + 1);
	}
	while chars.get(j) == Some(&'[') {
		let mut depth = 0_usize;
		let length = chars[j + 1 ..].iter().take(maxOptional).position(|&c| {
			match c {
				'{' => depth += 1,
				'}' => depth = depth.saturating_sub(1),
				_ => {}
			}
			return depth == 0 && matches!(c, '[' | ']');
		})?;
		j = skipSpace(chars, take(chars, j + 1 + length, ']')?);
	}
	take(chars, j, '{')?;
	// As BibTeX, this counts every brace.
	let mut depth = 0_usize;
	for (k, &c) in chars.iter().enumerate().skip(j) {
		match c {
			'{' => depth += 1,
			'}' => {
				depth -= 1;
				if depth == 0 {
					return Some(j .. k + 1);
				}
			}
			_ => {}
		}
	}
	return Some(j .. chars.len());
}


// --------------------------------------------------------------------------------------------- //
//                                         bibtex decoder                                        //
// --------------------------------------------------------------------------------------------- //


/// The text of a limited command at `i` (a backslash) and the index after it, or `None` when the command is not one the BibTeX reader decodes.
///
/// # Inputs
/// - `chars`: the text being scanned.
/// - `i`: the index of the backslash.
///
/// # Output
/// Returns `Some((text, end))` with the decoded text and the index after the command, or `None` when the command is kept as written.
fn decodeLimitedCommand(chars: &[char], i: usize) -> Option<(String, usize)> {
	let next = *chars.get(i + 1)?;
	if let '&' | '%' | '#' | '_' = next {
		return Some((next.to_string(), i + 2));
	}
	let endName = findLetterRunEnd(chars, i + 1);
	let accent = ! next.is_ascii_alphabetic() || endName == i + 2;
	if accent && getAccentMark(next).is_some() {
		let found = _readSimpleAccent(chars, i).or_else(|| _readStackedAccent(chars, next, i + 2));
		if let Some((glyph, end)) = found {
			return Some((glyph.to_string(), end));
		}
	}
	let name: String = chars[i + 1 .. endName].iter().collect();
	if name == "textcommabelow" {
		let spaced = chars.get(endName).is_some_and(|&c| _isRegexSpace(c));
		let start = skipSpace(chars, endName);
		let (end, letter) = if spaced && chars.get(start) != Some(&'{') {
			(start + 1, getAsciiLetterAt(chars, start)?)
		} else {
			readAccentArgument(chars, endName, false)?
		};
		let (_, glyph) = commaBelow.iter().find(|(base, _)| *base == letter)?;
		return Some((glyph.to_string(), end));
	}
	let (_, glyph) = letterCommands.iter().chain(textSymbols).find(|(n, _)| *n == name)?;
	let end = if hasPrefixAt(chars, endName, "{}") {
		endName + 2
	} else {
		// As in TeX, white space after a command word only ends it.
		endName + chars[endName ..].iter().take_while(|c| c.is_whitespace()).count()
	};
	return Some((glyph.to_string(), end));
}


/// One accent command at `i` on one ASCII letter or on a dotless `\i` or `\j`.
///
/// White space may separate the command from its argument, so `\v s` and `\' e` are read as `\v{s}` and `\'e`.
///
/// # Inputs
/// - `chars`: the text being scanned.
/// - `i`: the index of the backslash.
///
/// # Output
/// Returns `Some((glyph, end))` with the precomposed letter and the index after the argument, or `None` when there is no such accent at `i`.
fn _readSimpleAccent(chars: &[char], i: usize) -> Option<(char, usize)> {
	let command = getCommandAt(chars, i)?;
	getAccentMark(command)?;
	let k = i + 2;
	// A letter-named accent takes a bare letter only after a space: `\vs` is another command.
	let bare = ! command.is_ascii_alphabetic() || chars.get(k).is_some_and(|&c| _isRegexSpace(c));
	if command.is_ascii_alphabetic() && getAsciiLetterAt(chars, k).is_some() {
		return None;
	}
	let j = skipSpace(chars, k);
	let start = if bare && chars.get(j) != Some(&'{') { j } else { k };
	let (end, letter) = _readBibtexAccentArgument(chars, start, bare)?;
	return decodeAccent(command, letter).map(|glyph| (glyph, end));
}


/// An accent on an accented letter, as in `\~{\^e}` or `\d{ê}`, with the argument in braces.
///
/// # Inputs
/// - `chars`: the text being scanned.
/// - `command`: the character that names the outer accent.
/// - `i`: the index just after the outer accent command.
///
/// # Output
/// Returns `Some((glyph, end))` when Unicode has one precomposed letter for the pair, with the index after the closing brace, and `None` otherwise.
fn _readStackedAccent(chars: &[char], command: char, i: usize) -> Option<(char, usize)> {
	let mark = getAccentMark(command)?;
	let inside = skipSpace(chars, take(chars, skipSpace(chars, i), '{')?);
	let (letter, end) = _readSimpleAccent(chars, inside).or_else(|| {
		let letter = chars.get(inside).copied().filter(|c| c.is_alphabetic() && ! c.is_ascii())?;
		return Some((letter, inside + 1));
	})?;
	let end = take(chars, skipSpace(chars, end), '}')?;
	let mut composed = [letter, mark].into_iter().nfc();
	let glyph = composed.next()?;
	return composed.next().is_none().then_some((glyph, end));
}


/// [`readAccentArgument`], or `\i` or `\j`, bare or in braces.
///
/// # Inputs
/// - `chars`: the text being scanned.
/// - `i`: the index just after the accent command.
/// - `bare`: whether a single letter without braces is accepted, as in [`readAccentArgument`].
///
/// # Output
/// Returns `Some((end, letter))` with the index after the argument and the letter it holds, or `None` when there is no such argument.
fn _readBibtexAccentArgument(chars: &[char], i: usize, bare: bool) -> Option<(usize, char)> {
	return readAccentArgument(chars, i, bare).or_else(|| {
		let j = skipSpace(chars, i);
		let Some(inside) = take(chars, j, '{') else {
			return _readDotless(chars, j);
		};
		let (end, letter) = _readDotless(chars, skipSpace(chars, inside))?;
		return Some((take(chars, skipSpace(chars, end), '}')?, letter));
	});
}


/// A dotless `\i` or `\j` at `i`: the index after it, and the letter that takes the accent.
///
/// # Inputs
/// - `chars`: the text being scanned.
/// - `i`: the index of the backslash.
///
/// # Output
/// Returns `Some((end, letter))` with the index after the command, including an empty `{}` after it, and the letter `i` or `j`, or `None` when there is no such command at `i`.
fn _readDotless(chars: &[char], i: usize) -> Option<(usize, char)> {
	// The dotless letter may also be typed as such, as in `\'ı`.
	if let Some(&typed @ ('ı' | 'ȷ')) = chars.get(i) {
		return Some((i + 1, if typed == 'ı' { 'i' } else { 'j' }));
	}
	let letter = getCommandAt(chars, i).filter(|c| matches!(c, 'i' | 'j'))?;
	let end = i + 2;
	if findLetterRunEnd(chars, i + 1) != end {
		return None;
	}
	return if hasPrefixAt(chars, end, "{}") { Some((end + 2, letter)) } else { Some((skipSpace(chars, end), letter)) };
}


// --------------------------------------------------------------------------------------------- //
//
/// Decodes the TeX of a BibTeX field for the reader.
/// It decodes accent, letter, and text symbol commands, `\&`, `\%`, `\#`, `\_`, and `--` and `---`, and rewrites `\ensuremath`.
///
/// A group that opens with a backslash and holds one command for a letter or a text symbol loses its braces: `{\"O}` becomes `Ö`.
/// BibTeX treats such a group as a special character, whose case `change.case$` still changes, so the braces protect nothing.
/// Other braces are kept, so that `{{\"O}}` becomes `{Ö}`, and so are the braces of a command argument, as in `\emph{\'e}`.
/// An accent on a dotless `\i` or `\j` gives the accented letter.
/// Outside math, `\ensuremath{X}` becomes `$X$`, in braces unless a group already surrounds it; inside math only the word `\ensuremath` is removed, so that the argument stays grouped.
/// Math (`$..$`, `$$..$$`, `\(..\)`, `\[..\]`) is otherwise kept as written, where a delimiter without a partner is ordinary text, and so are unknown commands such as `\aap` and the arguments of `\url`, `\href`, `\doi`, `\label`, `\ref`, citation commands, and their like.
/// Dashes in a DOI or a URL are kept.
///
/// # Inputs
/// - `input`: the TeX of one BibTeX field, as read from the file.
///
/// # Output
/// Returns the field text with the commands listed above decoded and everything else kept as written.
pub fn decodeBibtex(input: &str) -> String {
	return decodeBibtexIn(input, MathContext::default());
}


// --------------------------------------------------------------------------------------------- //
//
/// [`decodeBibtex`] for one piece of a concatenated value.
///
/// # Inputs
/// - `input`: the piece of TeX to decode.
/// - `context`: what the other pieces say about math in this one, see [`MathContext`].
///
/// # Output
/// Returns the decoded piece, with the math and the verbatim arguments kept as written.
pub(crate) fn decodeBibtexIn(input: &str, context: MathContext) -> String {
	let chars: Vec<char> = input.chars().collect();
	let mut out = String::with_capacity(input.len());
	let scan = scanMath(&chars, context);
	let math = scan.math;
	let arguments = findArgumentPositions(&chars);
	let mut depth = 0_usize;
	let mut verbatim = 0 .. 0;
	// The end of the last token examined for a DOI or URL, and the verdict: examining a token once keeps the time linear.
	let mut token = (0, false);
	let mut i = 0;
	while i < chars.len() {
		let c = chars[i];
		if i == verbatim.start && ! verbatim.is_empty() {
			out.extend(&chars[verbatim.clone()]);
			i = verbatim.end;
		} else if math[i] {
			if let Some(start) = _findEnsuremathInMath(&chars, i) {
				i = start;
			} else if c == '\\' {
				out.extend(chars[i ..].iter().take(2));
				i += 2;
			} else {
				out.push(c);
				i += 1;
			}
		} else if c == '{'
			&& ! arguments[i]
			&& let Some((text, end)) = _decodeLoneGroup(&chars, i)
		{
			out.push_str(&text);
			i = end;
		} else if c == '\\'
			&& isEnsuremathStart(&chars, i)
			&& let Some((argument, end)) = getEnsuremathArgument(&chars, i)
			&& ! _hasDollar(argument)
		{
			// A `$` without a partner in the same group would pair with a new one.
			let braces = depth == 0 || ! scan.unmatched.is_empty();
			_writeEnsuremath(&mut out, argument, braces, chars.get(end) == Some(&'$'));
			i = end;
		} else if c == '\\' {
			if let Some(argument) = getVerbatimArgument(&chars, i) {
				verbatim = argument;
			}
			match decodeLimitedCommand(&chars, i) {
				Some((text, end)) => {
					out.push_str(&text);
					i = end;
				}
				None => {
					// Copy the escape with its character.
					out.push(c);
					if let Some(&escaped) = chars.get(i + 1) {
						out.push(escaped);
					}
					i += 2;
				}
			}
		} else if c == '-' {
			if i >= token.0 {
				let end = chars[i ..].iter().position(|c| c.is_whitespace()).map_or(chars.len(), |p| p + i);
				token = (end, _isInLocator(&chars, i));
			}
			if ! token.1 && hasPrefixAt(&chars, i, "---") {
				out.push('—');
				i += 3;
			} else if ! token.1 && hasPrefixAt(&chars, i, "--") {
				out.push('–');
				i += 2;
			} else {
				out.push(c);
				i += 1;
			}
		} else {
			match c {
				'{' => depth += 1,
				'}' => depth = depth.saturating_sub(1),
				_ => {}
			}
			out.push(c);
			i += 1;
		}
	}
	return out;
}


/// The index of the argument of an `\ensuremath` at `i`, which lies in math, where the command itself does nothing.
///
/// # Inputs
/// - `chars`: the text being scanned.
/// - `i`: the index to test.
///
/// # Output
/// Returns `Some(start)` with the index of the `{` or `\` that starts the argument, or `None` when there is no `\ensuremath` with such an argument at `i`.
fn _findEnsuremathInMath(chars: &[char], i: usize) -> Option<usize> {
	if ! isEnsuremathStart(chars, i) {
		return None;
	}
	let start = _skipSpaceAny(chars, i + ensureMathCommand.len());
	return matches!(chars.get(start), Some('{' | '\\')).then_some(start);
}


/// Whether `argument` has a `$` that is not escaped.
///
/// # Inputs
/// - `argument`: the argument of an `\ensuremath`.
///
/// # Output
/// Returns `true` when there is such a `$`.
fn _hasDollar(argument: &[char]) -> bool {
	let mut i = 0;
	while i < argument.len() {
		match argument[i] {
			'$' => return true,
			'\\' => i += 2,
			_ => i += 1,
		}
	}
	return false;
}


/// Writes the argument of an `\ensuremath` found in running text as `$..$`.
///
/// Any `\ensuremath` inside the argument is removed.
/// An empty argument writes nothing.
///
/// # Inputs
/// - `out`: the text written so far, to which the math is appended.
/// - `argument`: the argument, without its braces.
/// - `braces`: whether to put the math in a brace group, which protects its case.
/// - `dollarFollows`: whether a `$` comes right after the invocation.
fn _writeEnsuremath(out: &mut String, argument: &[char], braces: bool, dollarFollows: bool) {
	if argument.iter().all(|c| c.is_whitespace()) {
		return;
	}
	// `{}` keeps two adjacent `$` from reading as `$$`.
	if braces {
		out.push('{');
	} else if out.ends_with('$') && ! out.ends_with("\\$") {
		out.push_str("{}");
	}
	out.push('$');
	let mut i = 0;
	while i < argument.len() {
		if let Some(start) = _findEnsuremathInMath(argument, i) {
			i = start;
			continue;
		}
		let length = if argument[i] == '\\' { 2 } else { 1 };
		out.extend(argument[i ..].iter().take(length));
		i += length;
	}
	out.push('$');
	if braces {
		out.push('}');
	} else if dollarFollows {
		out.push_str("{}");
	}
}


/// Whether the token that contains `chars[i]` is a DOI or a URL.
///
/// The token runs from the whitespace before `i` to the whitespace after it, and is tested by [`isLocator`].
///
/// # Inputs
/// - `chars`: the text being scanned.
/// - `i`: the index of a character inside the token.
///
/// # Output
/// Returns `true` when the token is a DOI or a URL, and `false` otherwise.
fn _isInLocator(chars: &[char], i: usize) -> bool {
	let start = chars[.. i].iter().rposition(|c| c.is_whitespace()).map_or(0, |p| p + 1);
	let end = chars[i ..].iter().position(|c| c.is_whitespace()).map_or(chars.len(), |p| p + i);
	return isLocator(&chars[start .. end].iter().collect::<String>());
}


/// Decodes `{\command}` at `i` when the braces can go: the command gives a letter or a text symbol.
///
/// The caller checks that the group is not the argument of another command, see [`findArgumentPositions`].
///
/// # Inputs
/// - `chars`: the text being scanned.
/// - `i`: the index of the opening brace.
///
/// # Output
/// Returns `Some((text, end))` with the decoded character and the index after the closing brace, or `None` when the braces must stay.
fn _decodeLoneGroup(chars: &[char], i: usize) -> Option<(String, usize)> {
	if chars.get(i + 1) != Some(&'\\') {
		return None;
	}
	let (text, end) = decodeLimitedCommand(chars, i + 1)?;
	// An escaped `&`, `%`, `#`, or `_` keeps its group.
	if text.starts_with(['&', '%', '#', '_']) {
		return None;
	}
	let end = take(chars, skipSpace(chars, end), '}')?;
	return Some((text, end));
}


// --------------------------------------------------------------------------------------------- //
//
/// Finds where a brace group would be the argument of a command.
///
/// That is after a command word, except those for letters and text symbols, and after further arguments of the same command, with any `*` or `[..]` between them.
/// An accent command takes one argument only.
/// The scan is linear in the length of the text.
///
/// # Inputs
/// - `chars`: the text to scan.
///
/// # Output
/// Returns, for each character, whether a group starting there would be an argument.
fn findArgumentPositions(chars: &[char]) -> Vec<bool> {
	let mut positions = vec![false; chars.len()];
	let mut outer = Vec::new();
	let mut argument = false;
	// Whether the command takes more than the one group.
	let mut several = false;
	let mut brackets = 0_usize;
	let mut i = 0;
	while i < chars.len() {
		positions[i] = argument;
		match chars[i] {
			'\\' => {
				let end = findLetterRunEnd(chars, i + 1);
				let name: String = chars[i + 1 .. end].iter().collect();
				if brackets == 0 {
					let mut letters = name.chars();
					let accent = match (letters.next(), letters.next()) {
						(None, _) => chars.get(i + 1).is_some_and(|&c| c == '.' || symbolAccents.contains(&c)),
						(Some(c), None) => getAccentMark(c).is_some(),
						_ => name == "textcommabelow",
					};
					several = ! accent && ! name.is_empty() && ! letterCommands.iter().chain(textSymbols).any(|(n, _)| *n == name);
					argument = accent || several;
				}
				i = end.max(i + 2);
				continue;
			}
			'{' => {
				outer.push((argument && several, several, brackets));
				argument = false;
				brackets = 0;
			}
			'}' => (argument, several, brackets) = outer.pop().unwrap_or((false, false, 0)),
			'[' if argument => brackets += 1,
			']' if brackets > 0 => brackets -= 1,
			'*' => {}
			c if c.is_whitespace() => {}
			_ if brackets > 0 => {}
			_ => argument = false,
		}
		i += 1;
	}
	return positions;
}


// --------------------------------------------------------------------------------------------- //
//                                             tests                                             //
// --------------------------------------------------------------------------------------------- //


#[cfg(test)]
mod tests {
	use super::*;


// --------------------------------------------------------------------------------------------- //
//                                           conversion                                          //
// --------------------------------------------------------------------------------------------- //


	/// Inputs with the results of `decodeTex` in `../Zettel.jl` (`src/encoding.jl`), obtained by running that source in Julia 1.13.6.
	#[test]
	fn decodeMatchesJuliaOnEdgeCases() {
		let cases: &[(&str, &str)] = &[
			("{\\'{}}", "{\\'{}}"),
			("\\v{}", "\\v{}"),
			("{\\ss}x", "ßx"),
			("\\textasciitilde x", "~ x"),
			("\\textasciitildea", "~a"),
			("\\.{I}", "İ"),
			("\\'", "\\'"),
			("x\\\\&y", "x\\&y"),
			("\\i", "ı"),
			("\\'\\'a", "\\'á"),
			("{\\'a}{\\'b}", "á\\'b"),
			("{\\i}", "ı"),
			("\\ss x", "ß x"),
			("\\ensuremath{}", ""),
			("{\\ensuremath{\\beta}", "{$\\beta$"),
			("\\'{a}b", "áb"),
			("\\u{a}b", "ăb"),
			("\\ua", "\\ua"),
			("\\'ab", "áb"),
			("{\\v{}}", "{\\v{}}"),
			("A\\&B--C---D", "A&B–C—D"),
			("{$\\'a$}", "{$á$}"),
			("{Ö}", "Ö"),
			("\\'{\\'a}", "\\'á"),
			("{}}", "{}}"),
			("\\ensuremath{\\beta}\\ensuremath{\\gamma}", "$\\beta$$\\gamma$"),
		];
		for (input, expected) in cases {
			assert_eq!(decodeTex(input), *expected, "decode_tex({input:?})");
		}
	}

	/// Inputs with the results of `encodeTex` in `../Zettel.jl` (`src/encoding.jl`), obtained by running that source in Julia 1.13.6.
	#[test]
	fn encodeMatchesJuliaOnEdgeCases() {
		let cases: &[(&str, &str)] = &[("Å", "\\AA{}"), ("\u{212B}", "\\r{A}"), ("İ", "\\.{I}"), ("ǵ", "\\'g"), ("ǖ", "ǖ"), ("x\\&", "x\\&"), ("&&", "\\&\\&"), ("a\\\\&", "a\\\\\\&"), ("~", "\\textasciitilde{}"), ("—x", "---x"), ("ḃ", "\\.{b}"), ("ệ", "ệ"), ("Ǻ", "Ǻ"), ("ʼ", "ʼ"), ("\u{00A0}", "\u{00A0}"), ("“a”", "``a''"), ("a–b", "a--b")];
		for (input, expected) in cases {
			assert_eq!(encodeTex(input), *expected, "encode_tex({input:?})");
		}
	}

	/// A DOI or a URL keeps its dashes, while the text around it is decoded.
	#[test]
	fn decodeTexKeepsDashesInLocators() {
		assert_eq!(decodeTex("https://x.org/a--b"), "https://x.org/a--b");
		assert_eq!(decodeTex("10.1103/PhysRevD.80--1"), "10.1103/PhysRevD.80--1");
		assert_eq!(decodeTex("doi:10.1/a---b"), "doi:10.1/a---b");
		assert_eq!(decodeTex("pp. 1--3 https://x.org/c--d"), "pp. 1–3 https://x.org/c--d");
		// A `\&` inside a URL is still decoded, as the table row at `encoding.jl:421` requires.
		assert_eq!(decodeTex("http://x.org/a\\&b"), "http://x.org/a&b");
	}

	#[test]
	fn encodeTexKeepsEscapedAmpersand() {
		assert_eq!(encodeTex("\\&"), "\\&");
		assert_eq!(encodeTex("\\\\&"), "\\\\\\&");
	}


// --------------------------------------------------------------------------------------------- //
//                                         bibtex decoder                                        //
// --------------------------------------------------------------------------------------------- //


	/// The limited decoder keeps braces and math, which `decodeTex` does not.
	/// Its expectations are written from `model.md` section 3.8.
	#[test]
	fn decodeBibtexKeepsBracesAndMath() {
		assert_eq!(decodeBibtex("M\\\"uller"), "Müller");
		assert_eq!(decodeBibtex("{\\\"O}"), "Ö");
		assert_eq!(decodeBibtex("{{\\\"O}}"), "{Ö}");
		assert_eq!(decodeBibtex("{\\ss}"), "ß");
		assert_eq!(decodeBibtex("K{\\\"o}rper {\\'{e}}"), "Körper é");
		assert_eq!(decodeBibtex("\\emph{\\'e} \\emph {\\o}"), "\\emph{é} \\emph {ø}");
		assert_eq!(decodeBibtex("J\\o rgensen S{\\o }ren"), "Jørgensen Søren");
		assert_eq!(decodeBibtex("5\\% \\#1 a\\_b $\\%$"), "5% #1 a_b $\\%$");
		assert_eq!(decodeBibtex("\\url{http://x.org/a\\_b--c} 1--2"), "\\url{http://x.org/a\\_b--c} 1–2");
		assert_eq!(decodeBibtex("{\\v{S}}ar{\\v{c}}evi{\\'c}"), "Šarčević");
		assert_eq!(decodeBibtex("Sakall{\\i}, {\\.I}."), "Sakallı, İ.");
		assert_eq!(decodeBibtex("A\\&A"), "A&A");
		assert_eq!(decodeBibtex("pp. 1--3, 5---7"), "pp. 1–3, 5—7");
		assert_eq!(decodeBibtex("$\\'a$"), "$\\'a$");
		assert_eq!(decodeBibtex("\\$5 \\'a"), "\\$5 á");
		assert_eq!(decodeBibtex("\\aap \\apj"), "\\aap \\apj");
		assert_eq!(decodeBibtex("\\v c"), "č");
		assert_eq!(decodeBibtex("\\'{a}"), "á");
	}

	#[test]
	fn decodeBibtexKnowsEveryMathDelimiter() {
		for math in [r"$$50 \% x$$", r"\(a \& b--c\)", r"\[a \_ b\]", r"$x$$y \%$"] {
			assert_eq!(decodeBibtex(math), math);
			let after = format!(r"{math} \%");
			assert_eq!(decodeBibtex(&after), format!("{math} %"));
		}
		assert_eq!(decodeBibtex(r"a\\[2pt] \%"), r"a\\[2pt] %");
	}

	#[test]
	fn decodeBibtexKeepsVerbatimArguments() {
		for text in [r"\cite{a\_b--c}", r"\citet*[p.~1]{a\_b}", r"\doi{10.1/a\_b}", r"\label{a--b} \ref{a--b}"] {
			assert_eq!(decodeBibtex(text), text);
		}
		assert_eq!(decodeBibtex(r"\cite[a \& b]{c\&d}"), r"\cite[a & b]{c\&d}");
	}

	#[test]
	fn decodeBibtexAccentsDotlessLetters() {
		for text in [r"{\'\i}", r"{\'{\i}}", r"\'\i{}", r"\'{\i{}}"] {
			assert_eq!(decodeBibtex(text), "í", "{text}");
		}
		assert_eq!(decodeBibtex(r"\v{\i} \v\i \^\j n"), "ǐ ǐĵn");
		assert_eq!(decodeBibtex(r"{\'\i}a \i"), "ía ı");
	}

	#[test]
	fn decodeBibtexKeepsDashesInLocators() {
		assert_eq!(decodeBibtex("http://x.org/a--b"), "http://x.org/a--b");
		assert_eq!(decodeBibtex("10.1000/a--b"), "10.1000/a--b");
		assert_eq!(decodeBibtex("1--2 http://x--y"), "1–2 http://x--y");
	}

	/// Checks `decodeBibtex` on each input, and that decoding twice changes nothing more.
	fn checkDecoding(cases: &[(&str, &str)]) {
		for (input, expected) in cases {
			assert_eq!(decodeBibtex(input), *expected, "decodeBibtex({input:?})");
			assert_eq!(decodeBibtex(expected), *expected, "decodeBibtex is not idempotent on {expected:?}");
		}
	}

	#[test]
	fn decodeBibtexReadsNamesOfManyLanguages() {
		checkDecoding(&[
			(r"{\O}stg{\aa}rd", "Østgård"),
			(r"{\L}ukasz {\'S}wi{\k a}tek, {\.Z}{\'o}{\l}{\'c}", "Łukasz Świątek, Żółć"),
			(r"{\'A}lvarez-Mu{\~n}iz", "Álvarez-Muñiz"),
			(r"Ne{\v s}et{\v{r}}il, Dvo\v r\'ak, K\r{u}{\v n}", "Nešetřil, Dvořák, Kůň"),
			(r"Erd{\H o}s Sz{\H{u}}cs Gy\H ongy", "Erdős Szűcs Győngy"),
			(r"{\c C}elik {\c{S}}ahin Do{\u g}an {\u{g}} {\.I}{\c s}{\i}k", "Çelik Şahin Doğan ğ İşık"),
			(r#"Bj{\o}rn {\AA}str{\"o}m, {\AE}gir, {\th}{\'o}r {\TH}, Gu{\dh}mundsson {\DH}"#, "Bjørn Åström, Ægir, þór Þ, Guðmundsson Ð"),
			(r#"Gro{\ss}e J{\"u}rgen"#, "Große Jürgen"),
			(r"Fran{\c{c}}ois L'H{\^o}pital {\OE}uvre c{\oe}ur", "François L'Hôpital Œuvre cœur"),
			(r"Jos{\'e} Jo{\~a}o Gon{\c c}alves N{\'u}{\~n}ez", "José João Gonçalves Núñez"),
			(r"\c{S}tef\u{a}nescu, \textcommabelow{S}tefan {\textcommabelow t}ar\u a", "Ştefănescu, Ștefan țară"),
			(r"Nguy\~{\^e}n Ph\d{a}m {\`{\u a}} \d{\^{o}} \'{ơ}", "Nguyễn Phạm ằ ộ ớ"),
			(r"Hor{\v{c}}i{\'c} {\DJ}okovi{\'c} {\dj}ur{\dj}evi{\'c} E\ng{} {\NG}", "Horčić Đoković đurđević Eŋ Ŋ"),
			(r"Mart\'{\i}n Ji{\v{r}}{\'\i} {\v{\i}} \' e \`{ a }", "Martín Jiří ǐ é à"),
		]);
	}

	#[test]
	fn decodeBibtexKeepsOnlyProtectiveBraces() {
		checkDecoding(&[
			(r#"{\"O}zg{\"u}r"#, "Özgür"),
			(r#"{{\"O}}zg{\"u}r"#, "{Ö}zgür"),
			(r#"{ \"O}"#, "{ Ö}"),
			(r#"{\'E }cole {NASA} {\LaTeX} {\aap}"#, "École {NASA} {\\LaTeX} {\\aap}"),
			(r#"{\L}{\'o}d{\'z}"#, "Łódź"),
			(r#"{NASA} {\'E}"#, "{NASA} É"),
			(r#"\emph{\'e} \textsc {\O} \frac{a}{\'e} \makebox[1em]{\'e} \emph{{\'e}}"#, "\\emph{é} \\textsc {Ø} \\frac{a}{é} \\makebox[1em]{é} \\emph{é}"),
			(r"{\o e} {\&} {\'x}", r"{øe} {&} {\'x}"),
		]);
	}

	#[test]
	fn decodeBibtexReadsTextSymbols() {
		checkDecoding(&[
			(r"Higgs{\textendash}boson \textemdash{} O{\textquoteright}Neill", "Higgs–boson — O’Neill"),
			(r"\textquotedblleft X\textquotedblright\ldots", "“X”…"),
			(r"\textit{Fermi} \mbox{LAT} $\textendash \ldots$", r"\textit{Fermi} \mbox{LAT} $\textendash \ldots$"),
		]);
	}

	#[test]
	fn decodeBibtexRewritesEnsuremath() {
		checkDecoding(&[
			(r"\ensuremath{B^0_s} decays", "{$B^0_s$} decays"),
			(r"{\ensuremath{\gamma}} rays", "{$\\gamma$} rays"),
			(r"{Search for \ensuremath{Z'} bosons}", "{Search for $Z'$ bosons}"),
			(r"\ensuremath\nu\ensuremath{}", r"{$\nu$}"),
			(r"{a \ensuremath{x}\ensuremath{y}$z$}", "{a $x${}$y${}$z$}"),
			(r"$\sqrt{s_{\ensuremath{NN}}} \ensuremath {\'a}$", r"$\sqrt{s_{{NN}}} {\'a}$"),
			(r"\ensuremath{\ensuremath{\mu}^+}", r"{${\mu}^+$}"),
			(r"$\ensuremath\beta$ \url{\ensuremath{x}}", r"$\beta$ \url{\ensuremath{x}}"),
		]);
	}

	#[test]
	fn encodeTexRoundTripsDecodedText() {
		for text in ["{Ö}zgür", "{Ø}rsted", "{Ø}", "Østgård", "Łódź", "{NASA} É", "\\emph{é} \\emph{Ø}", "Đoković þ ð ŋ œ Œ Ștefan ț", "Nguyễn"] {
			let tex = encodeTex(text);
			assert_eq!(decodeBibtex(&tex), text, "encodeTex gave {tex:?}");
		}
		assert_eq!(encodeTex("{Ö}"), "{{\\\"O}}");
		assert_eq!(encodeTex("{Ø}"), "{{\\O}}");
		assert_eq!(encodeTex("\\emph{Ø}"), "\\emph{\\O}");
	}

	/// Every spelling of `í`, `Í`, `ç`, and `Ç` that LaTeX accepts.
	#[test]
	fn everySpellingOfAnAccentedLetterIsDecoded() {
		let cases: &[(&str, &[&str])] = &[
			("í", &[r"\'i", r"\'{i}", r"\'{\i}", r"\'\i", r"\'\i{}", r"\'{\i{}}", r"\' i", r"\' \i", r"\' {\i}", r"{\'i}", r"{\'{i}}", r"{\'\i}", r"{\'{\i}}", r"{\' i}"]),
			("Í", &[r"\'I", r"\'{I}", r"\' I", r"{\'I}", r"{\'{I}}", r"{\' I}"]),
			("ç", &[r"\c c", r"\c  c", r"\c{c}", r"\c {c}", r"{\c c}", r"{\c{c}}", r"{\c {c}}"]),
			("Ç", &[r"\c C", r"\c{C}", r"\c {C}", r"{\c C}", r"{\c{C}}"]),
		];
		for &(letter, spellings) in cases {
			for &spelling in spellings {
				assert_eq!(decodeBibtex(spelling), letter, "{spelling}");
				// One pair of braces makes a special character, which BibTeX does not protect; two pairs protect it.
				if ! spelling.starts_with('{') {
					assert_eq!(decodeBibtex(&format!("{{{spelling}}}")), letter, "{{{spelling}}}");
					assert_eq!(decodeBibtex(&format!("{{{{{spelling}}}}}")), format!("{{{letter}}}"), "{{{{{spelling}}}}}");
				}
			}
		}
	}

	#[test]
	fn neighbouringAccentsAreAllDecoded() {
		let cases = [
			(r"Mart\'{\i}nez", "Martínez"),
			(r"Fran\c{c}ois", "François"),
			(r"Gon\c calves", "Gonçalves"),
			(r"Concei\c{c}\~ao", "Conceição"),
			(r"Concei{\c{c}}{\~a}o", "Conceição"),
			(r"A\c{c}a\'{\i} \'Indice", "Açaí Índice"),
			(r"{\'I}{\~n}igo {\c{C}}elik", "Íñigo Çelik"),
			(r"\'{\i}\'{\i}\c{c}\c{c}", "ííçç"),
		];
		for (tex, text) in cases {
			assert_eq!(decodeBibtex(tex), text, "{tex}");
		}
	}

	/// A backslash that does not start an accent command is left alone, and `\\` does not escape what follows it.
	#[test]
	fn otherBackslashesAreKept() {
		let unchanged = [r"a \\ b", r"a\\b", r"\\'i", r"\\c c", r"a\ b", r"a\,b", r"\-", r"\/", r"\@", r"\$5", r"\{x\}", r"\textbackslash{}", r"{\textbackslash}", r"\'{}", r"\'{ab}", r"\c", r"$\'i \c{c} \\ x$", r"\url{a\_b\'i}", "\\"];
		for text in unchanged {
			assert_eq!(decodeBibtex(text), text, "{text}");
		}
		assert_eq!(decodeBibtex(r"a\\\'i"), r"a\\í");
		assert_eq!(decodeBibtex(r"a\\\c{C}"), r"a\\Ç");
		assert_eq!(decodeBibtex(r"\& \% \# \_"), "& % # _");
	}

	#[test]
	fn accentsAndBackslashesSurviveEncoding() {
		for text in ["í Í ç Ç", "Martínez Gonçalves Íñigo", r"a \\ b", r"a\\í", r"a\\Ç", r"\$5 \{í\}", "{Í}{ç}", r"\emph{í} $x\,y$"] {
			let tex = encodeTex(text);
			assert!(tex.is_ascii(), "{tex:?}");
			assert_eq!(decodeBibtex(&tex), text, "encodeTex gave {tex:?}");
		}
	}

	#[test]
	fn doubleBracesKeepTheProtection() {
		let cases = [
			(r"{{\'i}}", "{í}"),
			(r"{{\c{C}}}elik", "{Ç}elik"),
			(r#"{{\"O}zg{\"u}r}"#, "{Özgür}"),
			(r"{{{\~n}}}", "{{ñ}}"),
			(r"a {{Pb}}--{{Pb}}", "a {{Pb}}–{{Pb}}"),
			(r"{{\ensuremath{\nu}}}", r"{{$\nu$}}"),
		];
		for (tex, text) in cases {
			assert_eq!(decodeBibtex(tex), text, "{tex}");
		}
		for text in ["{{é}}", "{{NASA}}", "{{{x}}}", "{{}}", "{{a} {b}}", r"\{{a}\}", r"{{$x_{{1}}$}}", r"{{\LaTeX}}", r"{{\emph{ç}}}"] {
			assert_eq!(decodeBibtex(text), text);
		}
	}

	#[test]
	fn lineBreaksStayApartFromWhatFollows() {
		let cases = [
			(r"a\\b", r"a\\b"),
			(r"a\\\\b", r"a\\\\b"),
			(r"a\\[2pt]b", r"a\\[2pt]b"),
			(r"a\\~b", r"a\\~b"),
			(r"a\\\~n", r"a\\ñ"),
			(r"a\\{\'i}", r"a\\í"),
			(r"a\\\c{c}", r"a\\ç"),
			(r"a\\{{Pb}}", r"a\\{{Pb}}"),
			(r"a\\\%b", r"a\\%b"),
			(r"a\\--b", r"a\\–b"),
			(r"ç\\Ç~í", r"ç\\Ç~í"),
		];
		for (tex, text) in cases {
			assert_eq!(decodeBibtex(tex), text, "{tex}");
		}
	}

	/// A tie is kept, and `\~` is the accent.
	#[test]
	fn tildesAreTiesOrAccents() {
		let cases = [
			(r"Fig.~1", "Fig.~1"),
			(r"a~~b{~}c", "a~~b{~}c"),
			(r"\~a \~{a} {\~a} \~ n \~{\i}", "ã ã ã ñ ĩ"),
			(r"Jo\~ao~Gon\c{c}alves", "João~Gonçalves"),
			(r"\~a~\~o", "ã~õ"),
			(r"\~{} a\~{}b \~", r"\~{} a\~{}b \~"),
			(r"\textasciitilde{} $a~b$", r"\textasciitilde{} $a~b$"),
			(r"\url{http://x.org/~u}", r"\url{http://x.org/~u}"),
		];
		for (tex, text) in cases {
			assert_eq!(decodeBibtex(tex), text, "{tex}");
		}
	}

	#[test]
	fn typedAndTexAccentsMix() {
		let cases = [
			(r"Gonçalves Gon\c{c}alves Gon\c calves", "Gonçalves Gonçalves Gonçalves"),
			(r"Martínez Mart\'{\i}nez Mart\'inez", "Martínez Martínez Martínez"),
			(r"Íñ{\'I}{\~n}", "ÍñÍñ"),
			(r"\'ı \'{ı} {\'ı} \' ı", "í í í í"),
			(r"\'{ê} \~{ê}", "ế ễ"),
			(r"{\o}Ø \ss ß", "øØ ßß"),
			(r"$é \'e$ é", r"$é \'e$ é"),
			// An accent on a letter that already has one has no single letter, and is kept.
			(r"Mart\'ínez \'é \~é \c ç", r"Mart\'ínez \'é \~é \c ç"),
		];
		for (tex, text) in cases {
			assert_eq!(decodeBibtex(tex), text, "{tex}");
		}
	}

	/// `\'é` must not be written as `\'\'e`, which does not compile.
	#[test]
	fn encodingDoesNotStackAccentCommands() {
		for text in [r"Mart\'ínez", r"\'é \`à \^ô", r"\c ç \v š", r"a\\'é"] {
			let tex = encodeTex(text);
			assert_eq!(decodeBibtex(&tex), text, "encodeTex gave {tex:?}");
		}
		assert_eq!(encodeTex(r"\'é é"), r"\'é \'e");
		assert_eq!(encodeTex(r"Mart\'ínez \c ç"), r"Mart\'ínez \c ç");
		assert_eq!(encodeTex(r"a\\é"), r"a\\\'e");
	}

	/// Deep nesting is left as written instead of exhausting the stack.
	#[test]
	fn deepNestingDoesNotOverflow() {
		let input = format!("{}\\ensuremath{{\\beta}}{}", "{".repeat(5000), "}".repeat(5000));
		let decoded = decodeTex(&input);
		assert!(decoded.contains("\\ensuremath"));
	}
}


// --------------------------------------------------------------------------------------------- //
