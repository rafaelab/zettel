//! Tests of `src/tex.rs` that need its private items: a child module of it, compiled with the crate.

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


// --------------------------------------------------------------------------------------------- //
