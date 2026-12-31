//! TeX to Unicode conversion and back, ported from `src/encoding.jl` of Zettel.jl.
//!
//! - [`decode_tex`] and [`encode_tex`] are the full port, `decodeTex` and `encodeTex`.
//! - [`decode_bibtex`] is the limited decoder of the BibTeX reader (`docs/design/model.md`,
//!   section 3.8). It decodes accent and letter commands, `\&`, and `--` and `---`. It keeps every
//!   brace, every math region and every other command as written, so case protection survives.
//!
//! Julia rewrites text with a chain of regular expressions. Here each rewrite is a *matcher*: a
//! function that, at one position, either claims a match and returns the index after it with its
//! replacement, or declines. [`rewrite`] applies a matcher from left to right, as `replace` does
//! with a regular expression. Commands and their Unicode equivalents are kept in tables.
//!
//! One deliberate difference from the Julia code: no decoder here rewrites `--` or `---` inside a
//! DOI or a URL. Everything else in the full port follows `encoding.jl`, including the ambiguous
//! mapping of `~` on encoding (see [`encode_tex`]).

/// Accent commands and their combining marks (`texAccentCombining`).
const ACCENT_MARKS: &[(char, char)] = &[
    ('\'', '\u{0301}'),
    ('`', '\u{0300}'),
    ('^', '\u{0302}'),
    ('"', '\u{0308}'),
    ('~', '\u{0303}'),
    ('=', '\u{0304}'),
    ('u', '\u{0306}'),
    ('.', '\u{0307}'),
    ('H', '\u{030B}'),
    ('v', '\u{030C}'),
    ('c', '\u{0327}'),
    ('k', '\u{0328}'),
    ('r', '\u{030A}'),
    ('d', '\u{0323}'),
    ('b', '\u{0331}'),
];

/// Accent commands written as a symbol. Before a single letter they take no braces (`\'a`), and
/// they are the only accents that may be written so.
const SYMBOL_ACCENTS: &[char] = &['\'', '`', '^', '"', '~', '='];

/// Letter commands without an argument. The trailing `{}` is only a terminator, so `\l`, `\l{}`
/// and `{\l}` all give `ł`.
const LETTER_COMMANDS: &[(&str, char)] = &[
    ("ss", 'ß'),
    ("i", 'ı'),
    ("j", 'ȷ'),
    ("ae", 'æ'),
    ("AE", 'Æ'),
    ("o", 'ø'),
    ("O", 'Ø'),
    ("aa", 'å'),
    ("AA", 'Å'),
    ("l", 'ł'),
    ("L", 'Ł'),
];

/// Dashes and quotation marks, longest first, so that `---` is read before `--` (`tex2utf8`).
const PUNCTUATION: &[(&str, char)] = &[("---", '—'), ("--", '–'), ("``", '“'), ("''", '”')];

/// Characters with a fixed TeX form on encoding (`utf8ToTex`). Two keys of `tex2utf8` give `~`, and
/// Julia's reverse dictionary ends up with `\textasciitilde{}`; this table keeps that result.
const SPECIAL_TO_TEX: &[(char, &str)] = &[
    ('ß', "\\ss{}"),
    ('ı', "\\i{}"),
    ('ȷ', "\\j{}"),
    ('æ', "\\ae{}"),
    ('Æ', "\\AE{}"),
    ('ø', "\\o{}"),
    ('Ø', "\\O{}"),
    ('å', "\\aa{}"),
    ('Å', "\\AA{}"),
    ('ł', "\\l{}"),
    ('Ł', "\\L{}"),
    ('~', "\\textasciitilde{}"),
    ('—', "---"),
    ('–', "--"),
    ('“', "``"),
    ('”', "''"),
];

/// Precomposed Latin letters, grouped by combining mark: `(mark, [(base letter, composed)])`.
/// Generated from the Unicode 16.0 canonical decompositions: every character whose NFD is an ASCII
/// letter followed by one of the marks above. Within a group the composed characters are in code
/// point order, so U+00C5 precedes the Angstrom sign U+212B, which decomposes to the same pair.
const COMBINATIONS: &[(char, &[(char, char)])] = &[
    // ' acute: 34 letters
    (
        '\u{0301}',
        &[
            ('A', 'Á'),
            ('E', 'É'),
            ('I', 'Í'),
            ('O', 'Ó'),
            ('U', 'Ú'),
            ('Y', 'Ý'),
            ('a', 'á'),
            ('e', 'é'),
            ('i', 'í'),
            ('o', 'ó'),
            ('u', 'ú'),
            ('y', 'ý'),
            ('C', 'Ć'),
            ('c', 'ć'),
            ('L', 'Ĺ'),
            ('l', 'ĺ'),
            ('N', 'Ń'),
            ('n', 'ń'),
            ('R', 'Ŕ'),
            ('r', 'ŕ'),
            ('S', 'Ś'),
            ('s', 'ś'),
            ('Z', 'Ź'),
            ('z', 'ź'),
            ('G', 'Ǵ'),
            ('g', 'ǵ'),
            ('K', 'Ḱ'),
            ('k', 'ḱ'),
            ('M', 'Ḿ'),
            ('m', 'ḿ'),
            ('P', 'Ṕ'),
            ('p', 'ṕ'),
            ('W', 'Ẃ'),
            ('w', 'ẃ'),
        ],
    ),
    // ` grave: 16 letters
    (
        '\u{0300}',
        &[
            ('A', 'À'),
            ('E', 'È'),
            ('I', 'Ì'),
            ('O', 'Ò'),
            ('U', 'Ù'),
            ('a', 'à'),
            ('e', 'è'),
            ('i', 'ì'),
            ('o', 'ò'),
            ('u', 'ù'),
            ('N', 'Ǹ'),
            ('n', 'ǹ'),
            ('W', 'Ẁ'),
            ('w', 'ẁ'),
            ('Y', 'Ỳ'),
            ('y', 'ỳ'),
        ],
    ),
    // ^ circumflex: 26 letters
    (
        '\u{0302}',
        &[
            ('A', 'Â'),
            ('E', 'Ê'),
            ('I', 'Î'),
            ('O', 'Ô'),
            ('U', 'Û'),
            ('a', 'â'),
            ('e', 'ê'),
            ('i', 'î'),
            ('o', 'ô'),
            ('u', 'û'),
            ('C', 'Ĉ'),
            ('c', 'ĉ'),
            ('G', 'Ĝ'),
            ('g', 'ĝ'),
            ('H', 'Ĥ'),
            ('h', 'ĥ'),
            ('J', 'Ĵ'),
            ('j', 'ĵ'),
            ('S', 'Ŝ'),
            ('s', 'ŝ'),
            ('W', 'Ŵ'),
            ('w', 'ŵ'),
            ('Y', 'Ŷ'),
            ('y', 'ŷ'),
            ('Z', 'Ẑ'),
            ('z', 'ẑ'),
        ],
    ),
    // " diaeresis: 19 letters
    (
        '\u{0308}',
        &[
            ('A', 'Ä'),
            ('E', 'Ë'),
            ('I', 'Ï'),
            ('O', 'Ö'),
            ('U', 'Ü'),
            ('a', 'ä'),
            ('e', 'ë'),
            ('i', 'ï'),
            ('o', 'ö'),
            ('u', 'ü'),
            ('y', 'ÿ'),
            ('Y', 'Ÿ'),
            ('H', 'Ḧ'),
            ('h', 'ḧ'),
            ('W', 'Ẅ'),
            ('w', 'ẅ'),
            ('X', 'Ẍ'),
            ('x', 'ẍ'),
            ('t', 'ẗ'),
        ],
    ),
    // ~ tilde: 16 letters
    (
        '\u{0303}',
        &[
            ('A', 'Ã'),
            ('N', 'Ñ'),
            ('O', 'Õ'),
            ('a', 'ã'),
            ('n', 'ñ'),
            ('o', 'õ'),
            ('I', 'Ĩ'),
            ('i', 'ĩ'),
            ('U', 'Ũ'),
            ('u', 'ũ'),
            ('V', 'Ṽ'),
            ('v', 'ṽ'),
            ('E', 'Ẽ'),
            ('e', 'ẽ'),
            ('Y', 'Ỹ'),
            ('y', 'ỹ'),
        ],
    ),
    // = macron: 14 letters
    (
        '\u{0304}',
        &[
            ('A', 'Ā'),
            ('a', 'ā'),
            ('E', 'Ē'),
            ('e', 'ē'),
            ('I', 'Ī'),
            ('i', 'ī'),
            ('O', 'Ō'),
            ('o', 'ō'),
            ('U', 'Ū'),
            ('u', 'ū'),
            ('Y', 'Ȳ'),
            ('y', 'ȳ'),
            ('G', 'Ḡ'),
            ('g', 'ḡ'),
        ],
    ),
    // u breve: 12 letters
    (
        '\u{0306}',
        &[
            ('A', 'Ă'),
            ('a', 'ă'),
            ('E', 'Ĕ'),
            ('e', 'ĕ'),
            ('G', 'Ğ'),
            ('g', 'ğ'),
            ('I', 'Ĭ'),
            ('i', 'ĭ'),
            ('O', 'Ŏ'),
            ('o', 'ŏ'),
            ('U', 'Ŭ'),
            ('u', 'ŭ'),
        ],
    ),
    // . dot above: 39 letters
    (
        '\u{0307}',
        &[
            ('C', 'Ċ'),
            ('c', 'ċ'),
            ('E', 'Ė'),
            ('e', 'ė'),
            ('G', 'Ġ'),
            ('g', 'ġ'),
            ('I', 'İ'),
            ('Z', 'Ż'),
            ('z', 'ż'),
            ('A', 'Ȧ'),
            ('a', 'ȧ'),
            ('O', 'Ȯ'),
            ('o', 'ȯ'),
            ('B', 'Ḃ'),
            ('b', 'ḃ'),
            ('D', 'Ḋ'),
            ('d', 'ḋ'),
            ('F', 'Ḟ'),
            ('f', 'ḟ'),
            ('H', 'Ḣ'),
            ('h', 'ḣ'),
            ('M', 'Ṁ'),
            ('m', 'ṁ'),
            ('N', 'Ṅ'),
            ('n', 'ṅ'),
            ('P', 'Ṗ'),
            ('p', 'ṗ'),
            ('R', 'Ṙ'),
            ('r', 'ṙ'),
            ('S', 'Ṡ'),
            ('s', 'ṡ'),
            ('T', 'Ṫ'),
            ('t', 'ṫ'),
            ('W', 'Ẇ'),
            ('w', 'ẇ'),
            ('X', 'Ẋ'),
            ('x', 'ẋ'),
            ('Y', 'Ẏ'),
            ('y', 'ẏ'),
        ],
    ),
    // H double acute: 4 letters
    (
        '\u{030B}',
        &[('O', 'Ő'), ('o', 'ő'), ('U', 'Ű'), ('u', 'ű')],
    ),
    // v caron: 33 letters
    (
        '\u{030C}',
        &[
            ('C', 'Č'),
            ('c', 'č'),
            ('D', 'Ď'),
            ('d', 'ď'),
            ('E', 'Ě'),
            ('e', 'ě'),
            ('L', 'Ľ'),
            ('l', 'ľ'),
            ('N', 'Ň'),
            ('n', 'ň'),
            ('R', 'Ř'),
            ('r', 'ř'),
            ('S', 'Š'),
            ('s', 'š'),
            ('T', 'Ť'),
            ('t', 'ť'),
            ('Z', 'Ž'),
            ('z', 'ž'),
            ('A', 'Ǎ'),
            ('a', 'ǎ'),
            ('I', 'Ǐ'),
            ('i', 'ǐ'),
            ('O', 'Ǒ'),
            ('o', 'ǒ'),
            ('U', 'Ǔ'),
            ('u', 'ǔ'),
            ('G', 'Ǧ'),
            ('g', 'ǧ'),
            ('K', 'Ǩ'),
            ('k', 'ǩ'),
            ('j', 'ǰ'),
            ('H', 'Ȟ'),
            ('h', 'ȟ'),
        ],
    ),
    // c cedilla: 22 letters
    (
        '\u{0327}',
        &[
            ('C', 'Ç'),
            ('c', 'ç'),
            ('G', 'Ģ'),
            ('g', 'ģ'),
            ('K', 'Ķ'),
            ('k', 'ķ'),
            ('L', 'Ļ'),
            ('l', 'ļ'),
            ('N', 'Ņ'),
            ('n', 'ņ'),
            ('R', 'Ŗ'),
            ('r', 'ŗ'),
            ('S', 'Ş'),
            ('s', 'ş'),
            ('T', 'Ţ'),
            ('t', 'ţ'),
            ('E', 'Ȩ'),
            ('e', 'ȩ'),
            ('D', 'Ḑ'),
            ('d', 'ḑ'),
            ('H', 'Ḩ'),
            ('h', 'ḩ'),
        ],
    ),
    // k ogonek: 10 letters
    (
        '\u{0328}',
        &[
            ('A', 'Ą'),
            ('a', 'ą'),
            ('E', 'Ę'),
            ('e', 'ę'),
            ('I', 'Į'),
            ('i', 'į'),
            ('U', 'Ų'),
            ('u', 'ų'),
            ('O', 'Ǫ'),
            ('o', 'ǫ'),
        ],
    ),
    // r ring above: 7 letters
    (
        '\u{030A}',
        &[
            ('A', 'Å'),
            ('a', 'å'),
            ('U', 'Ů'),
            ('u', 'ů'),
            ('w', 'ẘ'),
            ('y', 'ẙ'),
            ('A', '\u{212B}'),
        ],
    ),
    // d dot below: 38 letters
    (
        '\u{0323}',
        &[
            ('B', 'Ḅ'),
            ('b', 'ḅ'),
            ('D', 'Ḍ'),
            ('d', 'ḍ'),
            ('H', 'Ḥ'),
            ('h', 'ḥ'),
            ('K', 'Ḳ'),
            ('k', 'ḳ'),
            ('L', 'Ḷ'),
            ('l', 'ḷ'),
            ('M', 'Ṃ'),
            ('m', 'ṃ'),
            ('N', 'Ṇ'),
            ('n', 'ṇ'),
            ('R', 'Ṛ'),
            ('r', 'ṛ'),
            ('S', 'Ṣ'),
            ('s', 'ṣ'),
            ('T', 'Ṭ'),
            ('t', 'ṭ'),
            ('V', 'Ṿ'),
            ('v', 'ṿ'),
            ('W', 'Ẉ'),
            ('w', 'ẉ'),
            ('Z', 'Ẓ'),
            ('z', 'ẓ'),
            ('A', 'Ạ'),
            ('a', 'ạ'),
            ('E', 'Ẹ'),
            ('e', 'ẹ'),
            ('I', 'Ị'),
            ('i', 'ị'),
            ('O', 'Ọ'),
            ('o', 'ọ'),
            ('U', 'Ụ'),
            ('u', 'ụ'),
            ('Y', 'Ỵ'),
            ('y', 'ỵ'),
        ],
    ),
    // b macron below: 17 letters
    (
        '\u{0331}',
        &[
            ('B', 'Ḇ'),
            ('b', 'ḇ'),
            ('D', 'Ḏ'),
            ('d', 'ḏ'),
            ('K', 'Ḵ'),
            ('k', 'ḵ'),
            ('L', 'Ḻ'),
            ('l', 'ḻ'),
            ('N', 'Ṉ'),
            ('n', 'ṉ'),
            ('R', 'Ṟ'),
            ('r', 'ṟ'),
            ('T', 'Ṯ'),
            ('t', 'ṯ'),
            ('Z', 'Ẕ'),
            ('z', 'ẕ'),
            ('h', 'ẖ'),
        ],
    ),
];

/// Brace-protected or bare accent command, with its mark, if it is one of the known accents.
fn accent_mark(command: char) -> Option<char> {
    ACCENT_MARKS
        .iter()
        .find(|(c, _)| *c == command)
        .map(|&(_, mark)| mark)
}

/// The precomposed letter for `command` applied to `letter`, if the Unicode data has one.
fn decode_accent(command: char, letter: char) -> Option<char> {
    let mark = accent_mark(command)?;
    let (_, pairs) = COMBINATIONS.iter().find(|(m, _)| *m == mark)?;
    pairs
        .iter()
        .find(|(base, _)| *base == letter)
        .map(|&(_, glyph)| glyph)
}

/// The TeX accent that spells `ch` as an ASCII letter with one combining mark, as in `\v{t}`.
fn encode_accent_fallback(ch: char) -> String {
    let found = COMBINATIONS.iter().find_map(|(mark, pairs)| {
        pairs
            .iter()
            .find(|(_, glyph)| *glyph == ch)
            .map(|&(base, _)| (base, *mark))
    });
    let Some((base, mark)) = found else {
        return ch.to_string();
    };
    let Some(command) = ACCENT_MARKS
        .iter()
        .find(|(_, m)| *m == mark)
        .map(|&(c, _)| c)
    else {
        return ch.to_string();
    };
    if SYMBOL_ACCENTS.contains(&command) {
        format!("\\{command}{base}")
    } else {
        format!("\\{command}{{{base}}}")
    }
}

// ----------------------------------------------------------------------------------------------- //
// Scanning helpers. They work on slices of characters, and the index they return is the next
// position to read.

/// The whitespace of a regular expression (`\s` without Unicode properties).
fn is_regex_space(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\r' | '\x0B' | '\x0C')
}

/// Index after the run of `\s` starting at `i`.
fn skip_space(chars: &[char], mut i: usize) -> usize {
    while chars.get(i).is_some_and(|&c| is_regex_space(c)) {
        i += 1;
    }
    i
}

/// Index after `expected` if it is at `i`.
fn take(chars: &[char], i: usize, expected: char) -> Option<usize> {
    (chars.get(i) == Some(&expected)).then_some(i + 1)
}

/// Whether `pattern` occurs at `i`.
fn starts_with_at(chars: &[char], i: usize, pattern: &str) -> bool {
    pattern
        .chars()
        .enumerate()
        .all(|(k, p)| chars.get(i + k) == Some(&p))
}

/// The ASCII letter at `i`.
fn ascii_letter_at(chars: &[char], i: usize) -> Option<char> {
    chars.get(i).copied().filter(char::is_ascii_alphabetic)
}

/// Index after the run of ASCII letters starting at `i`.
fn letter_run_end(chars: &[char], mut i: usize) -> usize {
    while chars.get(i).is_some_and(char::is_ascii_alphabetic) {
        i += 1;
    }
    i
}

/// The character after the backslash at `i`, if `chars[i]` is a backslash.
fn command_at(chars: &[char], i: usize) -> Option<char> {
    if chars.get(i) != Some(&'\\') {
        return None;
    }
    chars.get(i + 1).copied()
}

/// The letter of a braced group `{ a }` at `i`, with the index after its closing brace.
fn braced_letter(chars: &[char], i: usize) -> Option<(usize, char)> {
    let j = take(chars, i, '{')?;
    let j = skip_space(chars, j);
    let letter = ascii_letter_at(chars, j)?;
    let end = take(chars, skip_space(chars, j + 1), '}')?;
    Some((end, letter))
}

/// The letter that an accent command at `i` takes, and the index after it. The argument is a
/// braced letter, possibly after spaces, or with `bare` set, a single letter directly after the
/// command.
fn accent_argument(chars: &[char], i: usize, bare: bool) -> Option<(usize, char)> {
    let j = skip_space(chars, i);
    if chars.get(j) == Some(&'{') {
        return braced_letter(chars, j);
    }
    if bare {
        return ascii_letter_at(chars, i).map(|letter| (i + 1, letter));
    }
    None
}

/// Whether `token` is a DOI or a URL. Such a token keeps its `--` and `---`.
fn is_locator(token: &str) -> bool {
    let token = token.trim_start_matches(['{', '(', '[', '<', '"']);
    let lower = token.to_ascii_lowercase();
    lower.contains("://")
        || lower.contains("doi.org/")
        || lower.starts_with("www.")
        || lower.starts_with("doi:")
        || is_doi_prefix(&lower)
}

/// Whether `token` begins with a DOI prefix, `10.` followed by digits and a slash.
fn is_doi_prefix(token: &str) -> bool {
    token.strip_prefix("10.").is_some_and(|rest| {
        let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
        digits > 0 && rest[digits..].starts_with('/')
    })
}

/// Whether the token that contains `chars[i]` is a DOI or a URL.
fn in_locator(chars: &[char], i: usize) -> bool {
    let start = chars[..i]
        .iter()
        .rposition(|c| c.is_whitespace())
        .map_or(0, |p| p + 1);
    let end = chars[i..]
        .iter()
        .position(|c| c.is_whitespace())
        .map_or(chars.len(), |p| p + i);
    is_locator(&chars[start..end].iter().collect::<String>())
}

/// Applies `change` to each whitespace-delimited token and keeps the whitespace.
fn map_tokens(text: &str, mut change: impl FnMut(&str) -> String) -> String {
    let mut out = String::with_capacity(text.len());
    let mut token_start: Option<usize> = None;
    for (i, c) in text.char_indices() {
        if c.is_whitespace() {
            if let Some(start) = token_start.take() {
                out.push_str(&change(&text[start..i]));
            }
            out.push(c);
        } else if token_start.is_none() {
            token_start = Some(i);
        }
    }
    if let Some(start) = token_start {
        out.push_str(&change(&text[start..]));
    }
    out
}

/// A matcher: at the given index it may claim a match, returning the index after the match and the
/// replacement text. The index after a match is always greater than the index of the match.
type Matcher = fn(&[char], usize) -> Option<(usize, String)>;

/// Rewrites `chars` from left to right. Where `matcher` claims a match, the replacement is output
/// and scanning resumes after the match; elsewhere the character is copied.
fn rewrite(chars: &[char], matcher: Matcher) -> String {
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
    out
}

/// [`rewrite`] applied to a string.
fn rewrite_str(text: &str, matcher: Matcher) -> String {
    let chars: Vec<char> = text.chars().collect();
    rewrite(&chars, matcher)
}

// ----------------------------------------------------------------------------------------------- //
// Matchers of the full decoder, in the order of `decodeTex`.

/// `{ \"{o} }` becomes `\"o`: a grouped accent whose letter is itself braced.
fn group_accent_braced_letter(chars: &[char], i: usize) -> Option<(usize, String)> {
    let j = skip_space(chars, take(chars, i, '{')?);
    let command = command_at(chars, j).filter(|c| SYMBOL_ACCENTS.contains(c))?;
    let (end, letter) = accent_argument(chars, j + 2, false)?;
    let end = take(chars, skip_space(chars, end), '}')?;
    Some((end, format!("\\{command}{letter}")))
}

/// `{ \"o }` becomes `\"o`: a grouped accent with a bare letter.
fn group_accent_letter(chars: &[char], i: usize) -> Option<(usize, String)> {
    let j = skip_space(chars, take(chars, i, '{')?);
    let command = command_at(chars, j).filter(|c| SYMBOL_ACCENTS.contains(c))?;
    let k = skip_space(chars, j + 2);
    let letter = ascii_letter_at(chars, k)?;
    let end = take(chars, skip_space(chars, k + 1), '}')?;
    Some((end, format!("\\{command}{letter}")))
}

/// `{\i}` becomes `\i`, and `{\j}` becomes `\j`.
fn group_dotless(chars: &[char], i: usize) -> Option<(usize, String)> {
    let j = skip_space(chars, take(chars, i, '{')?);
    let command = command_at(chars, j).filter(|c| matches!(*c, 'i' | 'j'))?;
    let end = take(chars, skip_space(chars, j + 2), '}')?;
    Some((end, format!("\\{command}")))
}

/// `\"{o}` becomes `\"o`, for the symbol accents only.
fn accent_braced_letter(chars: &[char], i: usize) -> Option<(usize, String)> {
    let command = command_at(chars, i).filter(|c| SYMBOL_ACCENTS.contains(c))?;
    let (end, letter) = accent_argument(chars, i + 2, false)?;
    Some((end, format!("\\{command}{letter}")))
}

/// `\ss`, `\l{}` and the other letter commands, which take no argument.
fn letter_command(chars: &[char], i: usize) -> Option<(usize, String)> {
    let start = take(chars, i, '\\')?;
    let end_name = letter_run_end(chars, start);
    let name: String = chars[start..end_name].iter().collect();
    let (_, glyph) = LETTER_COMMANDS.iter().find(|(n, _)| *n == name)?;
    let end = if starts_with_at(chars, end_name, "{}") {
        end_name + 2
    } else {
        end_name
    };
    Some((end, glyph.to_string()))
}

/// `\textasciitilde`, with or without its `{}`, becomes `~`. Julia reads the bare command even when a
/// letter follows (`\textasciitildea` gives `~a`), so there is no lookahead here.
fn tilde_command(chars: &[char], i: usize) -> Option<(usize, String)> {
    const NAME: &str = "textasciitilde";
    let start = take(chars, i, '\\')?;
    if !starts_with_at(chars, start, NAME) {
        return None;
    }
    let end_name = start + NAME.len();
    let end = if starts_with_at(chars, end_name, "{}") {
        end_name + 2
    } else {
        end_name
    };
    Some((end, "~".to_owned()))
}

/// Replaces the dashes and quotation marks of [`PUNCTUATION`], except the dashes in a DOI or URL.
fn replace_punctuation(text: &str) -> String {
    PUNCTUATION
        .iter()
        .fold(text.to_owned(), |text, &(pattern, glyph)| {
            let glyph = glyph.to_string();
            let dash = pattern.starts_with('-');
            map_tokens(&text, |token| {
                if dash && is_locator(token) {
                    token.to_owned()
                } else {
                    token.replace(pattern, &glyph)
                }
            })
        })
}

/// `\v{c}` becomes `č`, when the Unicode data has the letter.
fn accent_braced_any(chars: &[char], i: usize) -> Option<(usize, String)> {
    let command = command_at(chars, i)?;
    let (end, letter) = accent_argument(chars, i + 2, false)?;
    decode_accent(command, letter).map(|glyph| (end, glyph.to_string()))
}

/// `\'a` becomes `á`, for an accent that is not braced. Letter-named accents need braces.
fn accent_bare_letter(chars: &[char], i: usize) -> Option<(usize, String)> {
    let command = command_at(chars, i).filter(|c| !c.is_ascii_alphabetic())?;
    let letter = ascii_letter_at(chars, i + 2)?;
    decode_accent(command, letter).map(|glyph| (i + 3, glyph.to_string()))
}

/// `{Š}` becomes `Š`: a group of one non-ASCII character loses its braces.
fn group_around_glyph(chars: &[char], i: usize) -> Option<(usize, String)> {
    let j = skip_space(chars, take(chars, i, '{')?);
    let glyph = chars.get(j).copied().filter(|c| !c.is_ascii())?;
    let end = take(chars, skip_space(chars, j + 1), '}')?;
    Some((end, glyph.to_string()))
}

// ----------------------------------------------------------------------------------------------- //
// `\ensuremath`, rewritten as TeX math.

const ENSUREMATH: &str = "\\ensuremath";

/// Deepest nesting of brace groups that is decoded. Deeper text is left as written, so that untrusted
/// input cannot exhaust the stack.
const MAX_NESTING: usize = 128;

/// Index of the `}` that closes the `{` at `open`, or `None` when the group is not closed. An
/// escaped character, such as `\{`, never counts as a brace.
fn matching_brace(chars: &[char], open: usize) -> Option<usize> {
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
    None
}

/// Whether `\ensuremath` starts at `i` and is not the prefix of a longer command name.
fn starts_ensuremath(chars: &[char], i: usize) -> bool {
    if !starts_with_at(chars, i, ENSUREMATH) {
        return false;
    }
    match chars.get(i + ENSUREMATH.len()) {
        None => true,
        Some(c) => !c.is_ascii_alphabetic(),
    }
}

/// The argument of the `\ensuremath` at `i`, and the index after the whole invocation. The argument
/// is a brace group, or else the one command that follows; spaces are allowed before it.
fn ensuremath_argument(chars: &[char], i: usize) -> Option<(&[char], usize)> {
    let k = skip_space_any(chars, i + ENSUREMATH.len());
    match *chars.get(k)? {
        '{' => {
            let close = matching_brace(chars, k)?;
            Some((&chars[k + 1..close], close + 1))
        }
        '\\' => {
            let end = letter_run_end(chars, k + 1);
            (end > k + 1).then_some((&chars[k..end], end))
        }
        _ => None,
    }
}

/// Index after the run of Unicode whitespace starting at `i`, as Julia's `isspace` reads it.
fn skip_space_any(chars: &[char], mut i: usize) -> usize {
    while chars.get(i).is_some_and(|c| c.is_whitespace()) {
        i += 1;
    }
    i
}

/// `chars` without its leading and trailing whitespace.
fn trim_chars(chars: &[char]) -> &[char] {
    let start = chars
        .iter()
        .position(|c| !c.is_whitespace())
        .unwrap_or(chars.len());
    let end = chars
        .iter()
        .rposition(|c| !c.is_whitespace())
        .map_or(start, |p| p + 1);
    &chars[start..end]
}

/// Whether a brace group's content is nothing but one `\ensuremath`, possibly in further groups.
/// Such a group only existed to hold the macro together, so it is dropped with the macro.
fn wraps_only_ensuremath(inner: &[char]) -> bool {
    let mut s = trim_chars(inner);
    loop {
        if s.is_empty() {
            return false;
        }
        if s[0] != '{' {
            break;
        }
        match matching_brace(s, 0) {
            Some(close) if close + 1 == s.len() => s = trim_chars(&s[1..close]),
            _ => return false,
        }
    }
    if !starts_ensuremath(s, 0) {
        return false;
    }
    matches!(ensuremath_argument(s, 0), Some((_, next)) if next >= s.len())
}

/// Rewrites every `\ensuremath` into plain math: `\ensuremath{\beta}` becomes `$\beta$`. Inside
/// math only the wrapper is removed. `in_math` says whether `chars` is already inside `$...$`.
fn decode_ensuremath(chars: &[char], in_math: bool, depth: usize) -> String {
    let mentioned = (0..chars.len()).any(|i| starts_with_at(chars, i, ENSUREMATH));
    if depth > MAX_NESTING || !mentioned {
        return chars.iter().collect();
    }
    let mut out = String::with_capacity(chars.len());
    let mut in_math = in_math;
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '\\' && !starts_ensuremath(chars, i) {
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
            in_math = !in_math;
            continue;
        }
        if c == '{'
            && let Some(close) = matching_brace(chars, i)
        {
            let inner = &chars[i + 1..close];
            let decoded = decode_ensuremath(inner, in_math, depth + 1);
            if wraps_only_ensuremath(inner) {
                out.push_str(decoded.trim());
            } else {
                out.push('{');
                out.push_str(&decoded);
                out.push('}');
            }
            i = close + 1;
            continue;
        }
        if !starts_ensuremath(chars, i) {
            out.push(c);
            i += 1;
            continue;
        }
        match ensuremath_argument(chars, i) {
            None => {
                // No argument to claim: the macro stays as it was written.
                out.push_str(ENSUREMATH);
                i += ENSUREMATH.len();
            }
            Some((argument, next)) => {
                let argument = decode_ensuremath(argument, true, depth + 1);
                let argument = argument.trim();
                if !argument.is_empty() {
                    if in_math {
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
    out
}

// ----------------------------------------------------------------------------------------------- //
// Public functions.

/// Converts TeX commands in `input` to Unicode: accents, letter commands, dashes, quotation marks,
/// `\&`, and `\ensuremath` wrappers. Grouping braces around a single non-ASCII character are
/// removed, while other braces, math and unknown commands are kept.
///
/// Unlike `decodeTex`, the dashes inside a DOI or a URL are kept. The tolerance for grouping braces
/// and whitespace follows the Julia code.
pub fn decode_tex(input: &str) -> String {
    let chars: Vec<char> = input.chars().collect();
    let text = decode_ensuremath(&chars, false, 0);
    let text = text.replace("\\&", "&");
    let text = rewrite_str(&text, group_accent_braced_letter);
    let text = rewrite_str(&text, group_accent_letter);
    let text = rewrite_str(&text, group_dotless);
    let text = rewrite_str(&text, accent_braced_letter);
    let text = rewrite_str(&text, letter_command);
    let text = rewrite_str(&text, tilde_command);
    let text = replace_punctuation(&text);
    let text = rewrite_str(&text, accent_braced_any);
    let text = rewrite_str(&text, accent_bare_letter);
    rewrite_str(&text, group_around_glyph)
}

/// Converts Unicode characters in `input` to TeX, as `encodeTex` does.
///
/// A `&` is escaped as `\&`, unless the run of backslashes before it is odd, which means that it is
/// already escaped. Left and right double quotation marks become ```` `` ```` and `''`. The ASCII
/// double quote and other ASCII characters are kept. The `~` character is written as
/// `\textasciitilde{}`, as the Julia code writes it. Two keys of `tex2utf8` give `~`, so the result
/// depends on the dictionary and is not a rule of TeX; a BibTeX writer should review it.
pub fn encode_tex(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut backslashes = 0usize;
    for ch in input.chars() {
        if let Some((_, tex)) = SPECIAL_TO_TEX.iter().find(|(c, _)| *c == ch) {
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
            out.push_str(&encode_accent_fallback(ch));
        }
        backslashes = if ch == '\\' { backslashes + 1 } else { 0 };
    }
    out
}

/// Where a scan of TeX text is with respect to math: `$..$`, `$$..$$`, `\(..\)` and `\[..\]`.
/// The BibTeX reader and writer share it, so that they agree on what is math.
#[derive(Clone, Copy, Default)]
pub(crate) struct Math {
    inline: bool,
    display: bool,
    delimited: bool,
}

impl Math {
    pub(crate) fn inside(self) -> bool {
        self.inline || self.display || self.delimited
    }

    /// Takes the delimiter at an unescaped `$`, which `doubled` says is followed by another,
    /// and returns its length. Within `$..$`, `$$` closes it and opens the next.
    pub(crate) fn dollar(&mut self, doubled: bool) -> usize {
        if doubled && !self.inline {
            self.display = !self.display;
            2
        } else {
            self.inline = !self.inline;
            1
        }
    }

    /// Notes the character that a backslash escapes.
    pub(crate) fn escape(&mut self, escaped: char) {
        match escaped {
            '(' | '[' => self.delimited = true,
            ')' | ']' => self.delimited = false,
            _ => {}
        }
    }
}

/// Commands, besides those for citations, whose argument is not ordinary text.
const VERBATIM_COMMANDS: &[&str] = &[
    "url",
    "nolinkurl",
    "href",
    "path",
    "ensuremath",
    "doi",
    "label",
    "ref",
    "eqref",
    "pageref",
    "vref",
    "autoref",
    "nameref",
    "cref",
    "Cref",
];

/// The longest optional argument that is looked through, which keeps the scan linear.
const MAX_OPTIONAL: usize = 1000;

/// For the command at `i` (a backslash), the argument that TeX does not read as ordinary
/// text, braces included: a locator, a key, or math. An unclosed one runs to the end.
/// Optional arguments before it are ordinary text and not part of it.
pub(crate) fn verbatim_argument(chars: &[char], i: usize) -> Option<std::ops::Range<usize>> {
    let start = take(chars, i, '\\')?;
    let end_name = letter_run_end(chars, start);
    let name: String = chars[start..end_name].iter().collect();
    let cites = name.to_ascii_lowercase().contains("cite")
        && !matches!(name.as_str(), "citetext" | "defcitealias");
    if !cites && !VERBATIM_COMMANDS.contains(&name.as_str()) {
        return None;
    }
    let mut j = skip_space(chars, end_name);
    if chars.get(j) == Some(&'*') {
        j = skip_space(chars, j + 1);
    }
    while chars.get(j) == Some(&'[') {
        let mut depth = 0_usize;
        let length = chars[j + 1..].iter().take(MAX_OPTIONAL).position(|&c| {
            match c {
                '{' => depth += 1,
                '}' => depth = depth.saturating_sub(1),
                _ => {}
            }
            depth == 0 && matches!(c, '[' | ']')
        })?;
        j = skip_space(chars, take(chars, j + 1 + length, ']')?);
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
                    return Some(j..k + 1);
                }
            }
            _ => {}
        }
    }
    Some(j..chars.len())
}

/// A dotless `\i` or `\j` at `i`: the index after it, and the letter that takes the accent.
fn dotless(chars: &[char], i: usize) -> Option<(usize, char)> {
    let letter = command_at(chars, i).filter(|c| matches!(c, 'i' | 'j'))?;
    let end = i + 2;
    if letter_run_end(chars, i + 1) != end {
        return None;
    }
    if starts_with_at(chars, end, "{}") {
        Some((end + 2, letter))
    } else {
        Some((skip_space(chars, end), letter))
    }
}

/// [`accent_argument`], or `\i` or `\j`, bare or in braces.
fn bibtex_accent_argument(chars: &[char], i: usize, bare: bool) -> Option<(usize, char)> {
    accent_argument(chars, i, bare).or_else(|| {
        let j = skip_space(chars, i);
        let Some(inside) = take(chars, j, '{') else {
            return dotless(chars, j);
        };
        let (end, letter) = dotless(chars, skip_space(chars, inside))?;
        Some((take(chars, skip_space(chars, end), '}')?, letter))
    })
}

/// The text of a limited command at `i` (a backslash) and the index after it, or `None` when the
/// command is not one the BibTeX reader decodes.
fn limited_command(chars: &[char], i: usize) -> Option<(String, usize)> {
    let next = *chars.get(i + 1)?;
    if let '&' | '%' | '#' | '_' = next {
        return Some((next.to_string(), i + 2));
    }
    if next == '.' || SYMBOL_ACCENTS.contains(&next) {
        let (end, letter) = bibtex_accent_argument(chars, i + 2, true)?;
        return decode_accent(next, letter).map(|glyph| (glyph.to_string(), end));
    }
    if !next.is_ascii_alphabetic() {
        return None;
    }
    let end_name = letter_run_end(chars, i + 1);
    if end_name == i + 2 && accent_mark(next).is_some() {
        let (end, letter) = bibtex_accent_argument(chars, i + 2, false)?;
        return decode_accent(next, letter).map(|glyph| (glyph.to_string(), end));
    }
    let name: String = chars[i + 1..end_name].iter().collect();
    let (_, glyph) = LETTER_COMMANDS.iter().find(|(n, _)| *n == name)?;
    let end = if starts_with_at(chars, end_name, "{}") {
        end_name + 2
    } else {
        // As in TeX, white space after a command word only ends it.
        end_name
            + chars[end_name..]
                .iter()
                .take_while(|c| c.is_whitespace())
                .count()
    };
    Some((glyph.to_string(), end))
}

/// Decodes `{\command}` at `i` when the braces can go: the command gives one lower-case letter,
/// which case changing leaves alone, and the group is not the argument of another command.
fn lone_lowercase_group(chars: &[char], i: usize) -> Option<(String, usize)> {
    if chars.get(i + 1) != Some(&'\\') {
        return None;
    }
    let (text, end) = limited_command(chars, i + 1)?;
    if chars.get(end) != Some(&'}') || !text.chars().all(char::is_lowercase) {
        return None;
    }
    let before = &chars[..i];
    let last = before.iter().rposition(|c| !c.is_whitespace());
    let argument = last.is_some_and(|j| {
        let name = before[..=j].iter().rposition(|c| !c.is_ascii_alphabetic());
        match before[j] {
            '}' | ']' => true,
            c if c.is_ascii_alphabetic() => name.is_some_and(|k| before[k] == '\\'),
            _ => j > 0 && before[j - 1] == '\\',
        }
    });
    (!argument).then_some((text, end + 1))
}

/// Decodes the TeX of a BibTeX field for the reader. It decodes accent and letter commands, `\&`,
/// `\%`, `\#`, `\_`, and `--` and `---`, and nothing else.
///
/// Braces are kept, except around a single command for a lower-case letter: `{\"o}` becomes `ö`,
/// but `{\"O}` becomes `{Ö}`, so that the braces still protect the capital from a style that
/// changes case. An accent on a dotless `\i` or `\j` gives the accented letter. Math
/// (`$..$`, `$$..$$`, `\(..\)`, `\[..\]`) is kept as written, and so are unknown commands such
/// as `\aap` and the arguments of `\ensuremath`, `\url`, `\href`, `\doi`, `\label`, `\ref`,
/// citation commands, and their like. Dashes in a DOI or a URL are kept.
pub fn decode_bibtex(input: &str) -> String {
    let chars: Vec<char> = input.chars().collect();
    let mut out = String::with_capacity(input.len());
    let mut math = Math::default();
    let mut verbatim = 0..0;
    // The end of the last token examined for a DOI or URL, and the verdict: examining a
    // token once keeps the time linear.
    let mut token = (0, false);
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if i == verbatim.start && !verbatim.is_empty() {
            out.extend(&chars[verbatim.clone()]);
            i = verbatim.end;
        } else if c == '$' {
            let length = math.dollar(chars.get(i + 1) == Some(&'$'));
            out.extend(&chars[i..i + length]);
            i += length;
        } else if c == '{'
            && !math.inside()
            && let Some((text, end)) = lone_lowercase_group(&chars, i)
        {
            out.push_str(&text);
            i = end;
        } else if c == '\\' {
            let decoded = if math.inside() {
                None
            } else {
                if let Some(argument) = verbatim_argument(&chars, i) {
                    verbatim = argument;
                }
                limited_command(&chars, i)
            };
            match decoded {
                Some((text, end)) => {
                    out.push_str(&text);
                    i = end;
                }
                None => {
                    // Copy the escape with its character, so that `\$` is not a delimiter.
                    out.push(c);
                    if let Some(&escaped) = chars.get(i + 1) {
                        math.escape(escaped);
                        out.push(escaped);
                    }
                    i += 2;
                }
            }
        } else if c == '-' && !math.inside() {
            if i >= token.0 {
                let end = chars[i..]
                    .iter()
                    .position(|c| c.is_whitespace())
                    .map_or(chars.len(), |p| p + i);
                token = (end, in_locator(&chars, i));
            }
            if !token.1 && starts_with_at(&chars, i, "---") {
                out.push('—');
                i += 3;
            } else if !token.1 && starts_with_at(&chars, i, "--") {
                out.push('–');
                i += 2;
            } else {
                out.push(c);
                i += 1;
            }
        } else {
            out.push(c);
            i += 1;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    /// The rows of a table in `fixtures/tables`: `(id, source file, source line, input, expected)`.
    fn rows(file: &str) -> Vec<(String, String, u64, String, String)> {
        let path = format!(
            "{}/../../fixtures/tables/{file}",
            env!("CARGO_MANIFEST_DIR")
        );
        let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
        let table: Value = serde_json::from_str(&text).expect("the table is valid JSON");
        table["cases"]
            .as_array()
            .expect("the table has a `cases` array")
            .iter()
            .map(|case| {
                let text = |name: &str| case[name].as_str().expect(name).to_owned();
                (
                    text("id"),
                    case["source"]["file"]
                        .as_str()
                        .expect("source file")
                        .to_owned(),
                    case["source"]["line"].as_u64().expect("source line"),
                    text("input"),
                    text("expected"),
                )
            })
            .collect()
    }

    /// Runs every row of `file` through `run` and reports all the rows that differ.
    fn check_table(file: &str, count: usize, run: impl Fn(&str) -> String) {
        let rows = rows(file);
        assert_eq!(rows.len(), count, "{file}: number of rows");
        let failures: Vec<String> = rows
            .iter()
            .filter_map(|(id, source, line, input, expected)| {
                let got = run(input);
                (got != *expected).then(|| {
                    format!("{id} ({source}:{line}): input {input:?}, got {got:?}, expected {expected:?}")
                })
            })
            .collect();
        assert!(
            failures.is_empty(),
            "{} of {} rows of {file} fail:\n{}",
            failures.len(),
            rows.len(),
            failures.join("\n")
        );
    }

    #[test]
    fn decode_table_rows() {
        check_table("tex-decode.json", 176, decode_tex);
    }

    #[test]
    fn encode_table_rows() {
        check_table("tex-encode.json", 115, encode_tex);
    }

    #[test]
    fn round_trip_table_rows() {
        check_table("tex-roundtrip.json", 101, |s| decode_tex(&encode_tex(s)));
    }

    /// Inputs outside the fixtures, with the results of `decodeTex` in `../Zettel.jl`
    /// (`src/encoding.jl`), obtained by running that source in Julia 1.13.6.
    #[test]
    fn decode_matches_julia_on_edge_cases() {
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
            (
                "\\ensuremath{\\beta}\\ensuremath{\\gamma}",
                "$\\beta$$\\gamma$",
            ),
        ];
        for (input, expected) in cases {
            assert_eq!(decode_tex(input), *expected, "decode_tex({input:?})");
        }
    }

    /// Inputs outside the fixtures, with the results of `encodeTex` in `../Zettel.jl`
    /// (`src/encoding.jl`), obtained by running that source in Julia 1.13.6.
    #[test]
    fn encode_matches_julia_on_edge_cases() {
        let cases: &[(&str, &str)] = &[
            ("Å", "\\AA{}"),
            ("\u{212B}", "\\r{A}"),
            ("İ", "\\.{I}"),
            ("ǵ", "\\'g"),
            ("ǖ", "ǖ"),
            ("x\\&", "x\\&"),
            ("&&", "\\&\\&"),
            ("a\\\\&", "a\\\\\\&"),
            ("~", "\\textasciitilde{}"),
            ("—x", "---x"),
            ("ḃ", "\\.{b}"),
            ("ệ", "ệ"),
            ("Ǻ", "Ǻ"),
            ("ʼ", "ʼ"),
            ("\u{00A0}", "\u{00A0}"),
            ("“a”", "``a''"),
            ("a–b", "a--b"),
        ];
        for (input, expected) in cases {
            assert_eq!(encode_tex(input), *expected, "encode_tex({input:?})");
        }
    }

    /// A DOI or a URL keeps its dashes, while the text around it is decoded.
    #[test]
    fn decode_tex_keeps_dashes_in_locators() {
        assert_eq!(decode_tex("https://x.org/a--b"), "https://x.org/a--b");
        assert_eq!(
            decode_tex("10.1103/PhysRevD.80--1"),
            "10.1103/PhysRevD.80--1"
        );
        assert_eq!(decode_tex("doi:10.1/a---b"), "doi:10.1/a---b");
        assert_eq!(
            decode_tex("pp. 1--3 https://x.org/c--d"),
            "pp. 1–3 https://x.org/c--d"
        );
        // A `\&` inside a URL is still decoded, as the table row at `encoding.jl:421` requires.
        assert_eq!(decode_tex("http://x.org/a\\&b"), "http://x.org/a&b");
    }

    #[test]
    fn encode_tex_keeps_escaped_ampersand() {
        assert_eq!(encode_tex("\\&"), "\\&");
        assert_eq!(encode_tex("\\\\&"), "\\\\\\&");
    }

    /// The limited decoder keeps braces and math, which `decode_tex` does not. Its expectations are
    /// written from `model.md` section 3.8; the fixtures have no rows for it yet.
    #[test]
    fn decode_bibtex_keeps_braces_and_math() {
        assert_eq!(decode_bibtex("M\\\"uller"), "Müller");
        assert_eq!(decode_bibtex("{\\\"O}"), "{Ö}");
        assert_eq!(decode_bibtex("{\\ss}"), "ß");
        assert_eq!(decode_bibtex("K{\\\"o}rper {\\'{e}}"), "Körper é");
        assert_eq!(
            decode_bibtex("\\emph{\\'e} \\emph {\\o}"),
            "\\emph{é} \\emph {ø}"
        );
        assert_eq!(decode_bibtex("J\\o rgensen S{\\o }ren"), "Jørgensen Søren");
        assert_eq!(decode_bibtex("5\\% \\#1 a\\_b $\\%$"), "5% #1 a_b $\\%$");
        assert_eq!(
            decode_bibtex("\\url{http://x.org/a\\_b--c} 1--2"),
            "\\url{http://x.org/a\\_b--c} 1–2"
        );
        assert_eq!(decode_bibtex("{\\v{S}}ar{\\v{c}}evi{\\'c}"), "{Š}arčević");
        assert_eq!(decode_bibtex("Sakall{\\i}, {\\.I}."), "Sakallı, {İ}.");
        assert_eq!(decode_bibtex("A\\&A"), "A&A");
        assert_eq!(decode_bibtex("pp. 1--3, 5---7"), "pp. 1–3, 5—7");
        assert_eq!(decode_bibtex("$\\'a$"), "$\\'a$");
        assert_eq!(decode_bibtex("\\$5 \\'a"), "\\$5 á");
        assert_eq!(decode_bibtex("\\aap \\apj"), "\\aap \\apj");
        assert_eq!(
            decode_bibtex("\\ensuremath{\\beta}"),
            "\\ensuremath{\\beta}"
        );
        assert_eq!(decode_bibtex("\\v c"), "\\v c");
        assert_eq!(decode_bibtex("\\'{a}"), "á");
    }

    #[test]
    fn decode_bibtex_knows_every_math_delimiter() {
        for math in [
            r"$$50 \% x$$",
            r"\(a \& b--c\)",
            r"\[a \_ b\]",
            r"\ensuremath{50 \%}",
            r"\ensuremath {\'a}",
            r"$x$$y \%$",
        ] {
            assert_eq!(decode_bibtex(math), math);
            let after = format!(r"{math} \%");
            assert_eq!(decode_bibtex(&after), format!("{math} %"));
        }
        assert_eq!(decode_bibtex(r"a\\[2pt] \%"), r"a\\[2pt] %");
    }

    #[test]
    fn decode_bibtex_keeps_verbatim_arguments() {
        for text in [
            r"\cite{a\_b--c}",
            r"\citet*[p.~1]{a\_b}",
            r"\doi{10.1/a\_b}",
            r"\label{a--b} \ref{a--b}",
        ] {
            assert_eq!(decode_bibtex(text), text);
        }
        assert_eq!(decode_bibtex(r"\cite[a \& b]{c\&d}"), r"\cite[a & b]{c\&d}");
    }

    #[test]
    fn decode_bibtex_accents_dotless_letters() {
        for text in [r"{\'\i}", r"{\'{\i}}", r"\'\i{}", r"\'{\i{}}"] {
            assert_eq!(decode_bibtex(text), "í", "{text}");
        }
        assert_eq!(decode_bibtex(r"\v{\i} \v\i \^\j n"), "ǐ ǐĵn");
        assert_eq!(decode_bibtex(r"{\'\i}a \i"), "ía ı");
    }

    #[test]
    fn decode_bibtex_keeps_dashes_in_locators() {
        assert_eq!(decode_bibtex("http://x.org/a--b"), "http://x.org/a--b");
        assert_eq!(decode_bibtex("10.1000/a--b"), "10.1000/a--b");
        assert_eq!(decode_bibtex("1--2 http://x--y"), "1–2 http://x--y");
    }

    /// Deep nesting is left as written instead of exhausting the stack.
    #[test]
    fn deep_nesting_does_not_overflow() {
        let input = format!(
            "{}\\ensuremath{{\\beta}}{}",
            "{".repeat(5000),
            "}".repeat(5000)
        );
        let decoded = decode_tex(&input);
        assert!(decoded.contains("\\ensuremath"));
    }
}
