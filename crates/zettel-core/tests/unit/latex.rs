use serde_json::{Value, json};
use crate::latex::{Style, parseAux, parseBblKeys, renderBbl};
use crate::{Diagnostic, Failure, Request, Response, execute};


// --------------------------------------------------------------------------------------------- //
//                                             setup                                             //
// --------------------------------------------------------------------------------------------- //


/// Runs the request given as JSON.
fn makeResponse(request: Value) -> Result<Response, Failure> {
	return execute(&Request::parseJson(request.to_string().as_bytes())?);
}


// --------------------------------------------------------------------------------------------- //
//
/// Runs `renderBbl` on the `.aux` text `aux` with `libraries` in BibTeX.
fn makeBbl(aux: &str, libraries: &[&str]) -> Result<Response, Failure> {
	let inputs: Vec<Value> = libraries.iter().map(|data| json!({"format": "bibtex", "data": data})).collect();
	return makeResponse(json!({
		"protocolVersion": 1,
		"operation": "renderBbl",
		"options": {"aux": aux},
		"inputs": inputs,
	}));
}


// --------------------------------------------------------------------------------------------- //
//
/// The `.bbl` of one entry of JSON fields, cited under `plain`.
fn makeEntry(kind: &str, fields: Value) -> Response {
	let library = json!([{"key": "k", "type": kind, "fields": fields}]);
	return makeResponse(json!({
		"protocolVersion": 1,
		"operation": "renderBbl",
		"options": {"aux": "\\citation{k}"},
		"inputs": [{"format": "json", "data": library.to_string()}],
	}))
	.unwrap();
}


// --------------------------------------------------------------------------------------------- //
//
/// The codes of the diagnostics, in order.
fn getCodes(diagnostics: &[Diagnostic]) -> Vec<&str> {
	return diagnostics.iter().map(Diagnostic::getCode).collect();
}


// --------------------------------------------------------------------------------------------- //
//
/// The output text of a response, panicking if there is none.
fn getOutput(response: &Response) -> &str {
	return response.output.as_deref().unwrap();
}


// --------------------------------------------------------------------------------------------- //
//                                           rendering                                           //
// --------------------------------------------------------------------------------------------- //


#[test]
fn collaborationsKeepTheirCapitalsInEveryStyle() {
	let library = "@article{k, author = {LIGO Scientific, VIRGO, and KAGRA Collaborations}, collaboration = {LHCb Collaboration}, title = {T}, year = 2024}";
	for style in Style::nameList {
		let response = makeBbl(&format!("\\citation{{k}}\n\\bibdata{{l}}\n\\bibstyle{{{style}}}"), &[library]).unwrap();
		let out = getOutput(&response);
		assert!(out.contains("{LIGO Scientific Collaboration} and {VIRGO Collaboration} and {KAGRA Collaboration}"), "{style}: {out}");
		assert!(! style.ends_with("alpha") || out.contains("\\bibitem[LIG24]"), "{style}: {out}");
	}
}


/// The cases of `test/aux.jl`.
#[test]
fn stylesOrderAndLabelAsInJulia() {
	let library = "@article{Einstein1905, author = {Einstein, Albert}, title = {E}, \
                   journal = {Annalen}, year = 1905, doi = {10.1/a_b}}\n\
                   @book{Misner1973, author = {Misner, Charles}, title = {G}, year = 1973}\n\
                   @misc{muller2021a, author = {M{\\\"u}ller, J.}, year = 2021}\n\
                   @misc{cms2012a, author = {{CMS}}, year = 2012}";
	let aux = |style: &str| format!("\\citation{{Misner1973,Einstein1905}}\n\\bibdata{{l}}\n\\bibstyle{{{style}}}");
	let out = |style| makeBbl(&aux(style), &[library]).unwrap().output.unwrap();
	assert_eq!(
		out("unsrt"),
		"\\begin{thebibliography}{2}\n\n\\bibitem{Misner1973}\nMisner, Charles. \\emph{G}. 1973.\
         \n\n\\bibitem{Einstein1905}\nEinstein, Albert. E. \\emph{Annalen}, 1905.\n\n\
         \\end{thebibliography}\n"
	);
	let plain = out("plain");
	assert!(plain.find("{Einstein1905}") < plain.find("{Misner1973}"));
	assert!(out("alpha").contains("\\bibitem[Ein05]{Einstein1905}"));
	assert!(out("full").contains("doi: 10.1/a\\_b"));
	let labels = makeBbl("\\citation{muller2021a,cms2012a}\n\\bibstyle{alpha}", &[library]).unwrap();
	assert!(getOutput(&labels).contains("\\bibitem[Mül21]{muller2021a}"));
	assert!(getOutput(&labels).contains("\\bibitem[CMS12]{cms2012a}"));
	let failed = makeBbl(&aux("apsrev4-2"), &[library]).unwrap_err();
	assert_eq!(getCodes(&failed.diagnostics), ["bbl.unknownStyle"]);
}


// --------------------------------------------------------------------------------------------- //
//
#[test]
fn citeAllKeepsTheKeysCitedBeforeItAndReportsTheMissing() {
	let libraries = ["@misc{b, title = {Old}}\n@misc{a,}", "@misc{b, title = {New}}"];
	let response = makeBbl("\\citation{a}\n\\citation{*}\n\\citation{z_1,b}", &libraries).unwrap();
	assert_eq!(response.report.used.unwrap(), ["a", "b"]);
	assert_eq!(response.report.absent.unwrap(), ["z_1"]);
	let out = response.output.unwrap();
	assert!(out.contains("New.") && ! out.contains("Old"), "{out}");
	assert!(out.contains("\\bibitem{z_1}\nAbsent entry for z\\_1."), "{out}");
	assert_eq!(getCodes(&response.diagnostics), ["bbl.duplicateKey", "bbl.absent"]);
}


// --------------------------------------------------------------------------------------------- //
//
#[test]
fn whatWouldNotCompileIsEscapedAndReported() {
	for (value, written, code) in [
		("50% of p_T #1 x^2", "50\\% of p\\_T \\#1 x\\textasciicircum{}2", None),
		("$p_T^2$ \\& A\\\\&", "$p_T^2$ \\& A\\\\\\&", None),
		("$50% #$ a~b", "$50\\% \\#$ a~b", None),
		("a\n\nb", "a b", None),
		("a} {b", "a\\} \\{b", Some("bbl.unbalancedBrace")),
		("costs $5", "costs \\$5", Some("bbl.unmatchedDollar")),
		("\\( x", "\\textbackslash{}( x", Some("bbl.unmatchedDelimiter")),
		("x\\", "x\\textbackslash{}", Some("bbl.loneBackslash")),
		("a\u{1}b", "ab", Some("bbl.controlCharacter")),
		("α $β$ ‘x’", "\\ensuremath{\\alpha} $\\beta $ `x'", None),
		("Zoë 中", "Zo\\\"e 中", Some("bbl.nonAscii")),
		("\\url{a%b_c}", "\\url{a\\%b_c}", None),
	] {
		let response = makeEntry("misc", json!({"title": value}));
		let out = getOutput(&response);
		assert!(out.contains(&format!("\n{written}.\n")), "{value:?}: {out}");
		let expected: Vec<&str> = code.into_iter().collect();
		assert_eq!(getCodes(&response.diagnostics), expected, "{value:?}");
	}
	let response = makeEntry("misc", json!({"note": "n", "x_url": "a_b--c\\_d{"}));
	assert!(getOutput(&response).contains("n."));
}


// --------------------------------------------------------------------------------------------- //
//
#[test]
fn verbatimFieldsOfTheFullStyleAreLiteral() {
	let library = "@misc{k, url = {http://x.org/~a_b\\%20--c}}";
	let response = makeBbl("\\citation{k}\n\\bibstyle{full}", &[library]).unwrap();
	let written = "url: http://x.org/\\textasciitilde{}a\\_b\\%20-{}-c.";
	assert!(getOutput(&response).contains(written), "{}", getOutput(&response));
}


// --------------------------------------------------------------------------------------------- //
//
#[test]
fn preamblesAndMacrosGoWithTheEntries() {
	let library = "@preamble{\"\\providecommand{\\x}{X}\"}\n@string{j = \"A&A\"}\n\
                   @article{k, journal = j, month = jan}";
	let response = makeBbl("\\citation{k}", &[library]).unwrap();
	let out = getOutput(&response);
	assert!(out.starts_with("\\providecommand{\\x}{X}\n\\begin"), "{out}");
	assert!(out.contains("\\emph{A\\&A}."), "{out}");
	let empty = makeBbl("\\relax", &[library]).unwrap();
	assert!(! getOutput(&empty).contains("thebibliography"));
}


// --------------------------------------------------------------------------------------------- //
//
#[test]
fn aBblEndsWithANewline() {
	let aux = parseAux("\\citation{a}", |_| None).unwrap().value;
	let bbl = renderBbl(&aux, &[], Style::findByName("plain").unwrap()).unwrap();
	assert!(bbl.value.text.ends_with("\\end{thebibliography}\n"));
}


// --------------------------------------------------------------------------------------------- //
//                                            reading                                            //
// --------------------------------------------------------------------------------------------- //


#[test]
fn inputsAreFollowedThroughTheResolver() {
	let main = "\\citation{a}\n\\@input{ch/one.aux}\n\\citation{c}\n\\@input{gone.aux}";
	let parsed = parseAux(main, |name| (name == "ch/one.aux").then(|| "\\citation{b,a}\n\\@input{ch/one.aux}".to_owned())).unwrap();
	assert_eq!(parsed.value.citations, ["a", "b", "c"]);
	assert_eq!(parsed.value.missingInputs, ["gone.aux"]);
	assert_eq!(getCodes(&parsed.diagnostics), ["aux.missingInput"]);
	// A resolver that names a new file for ever is stopped.
	let mut n = 0;
	let failed = parseAux("\\@input{0}", |_| {
		n += 1;
		return Some(format!("\\@input{{{n}}}"));
	})
	.unwrap_err();
	assert_eq!(getCodes(&failed.diagnostics), ["aux.tooManyInputs"]);
}


// --------------------------------------------------------------------------------------------- //
//
#[test]
fn biblatexIsRefused() {
	let failed = makeBbl("\\abx@aux@cite{0}{a}", &["@misc{a,}"]).unwrap_err();
	assert_eq!(getCodes(&failed.diagnostics), ["aux.biblatex"]);
	assert!(super::parseBblKeys("\\datalist{entry}{x}").is_err());
}


// --------------------------------------------------------------------------------------------- //
//
#[test]
fn bblKeysSkipCommentsAndLabels() {
	let bbl = "% \\bibitem{no}\n\\providecommand{\\bibitem}{}\\bibitemOpen\n\
               \\bibitem [{A[1]\\ {]}}]%\n  {a}\n50\\% \\bibitem{b}";
	assert_eq!(super::parseBblKeys(bbl).unwrap(), ["a", "b"]);
}


// --------------------------------------------------------------------------------------------- //
//
#[test]
fn hostileAuxAndBblTextIsReadInLinearTime() {
	let start = std::time::Instant::now();
	for unit in ["\\", "\\citation{", "\\bibitem[", "\\bibitem{", "\\bibitem[{]"] {
		let text = unit.repeat(40_000);
		parseAux(&text, |_| None).unwrap();
		parseBblKeys(&text).unwrap();
	}
	assert!(start.elapsed().as_secs() < 5, "{:?}", start.elapsed());
}


// --------------------------------------------------------------------------------------------- //
//                                            requests                                           //
// --------------------------------------------------------------------------------------------- //


#[test]
fn extractCitedWritesASubsetInCitationOrder() {
	let response = makeResponse(json!({
		"protocolVersion": 1,
		"operation": "extractCited",
		"options": {"bbl": "\\bibitem{b}\\bibitem{none}\\bibitem{a}"},
		"inputs": [{"format": "bibtex", "data": "@misc{a,}\n@misc{b,}\n@misc{c,}"}],
	}))
	.unwrap();
	assert_eq!(getOutput(&response), "@misc{b,\n}\n\n@misc{a,\n}\n");
	assert_eq!(response.report.absent.unwrap(), ["none"]);
}


// --------------------------------------------------------------------------------------------- //
//
#[test]
fn requestsAreChecked() {
	for (request, code) in [
		(
			json!({"operation": "parseBbl", "options": {"bbl": ""},
                   "inputs": [{"format": "bibtex", "data": ""}]}),
			"request.inputCount",
		),
		(json!({"operation": "renderBbl", "options": {"aux": ""}, "inputs": []}), "request.inputCount"),
		(
			json!({"operation": "parseAux", "options": {"aux": ""}, "inputs": [],
                   "output": {"format": "json"}}),
			"request.invalid",
		),
	] {
		let mut request = request;
		request["protocolVersion"] = json!(1);
		let failed = makeResponse(request).unwrap_err();
		assert_eq!(getCodes(&failed.diagnostics), [code]);
	}
}


// --------------------------------------------------------------------------------------------- //
