use serde_json::{Value, json};

use crate::latex::{Style, parseAux, parseBblKeys, renderBbl};
use crate::{Diagnostic, Failure, Request, Response, execute};

fn fixture(path: &str) -> String {
	let path = format!("{}/../../fixtures/{path}", env!("CARGO_MANIFEST_DIR"));
	std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"))
}

fn run(request: Value) -> Result<Response, Failure> {
	execute(&Request::fromJson(request.to_string().as_bytes())?)
}

fn bbl(aux: &str, libraries: &[&str]) -> Result<Response, Failure> {
	let inputs: Vec<Value> = libraries.iter().map(|data| json!({"format": "bibtex", "data": data})).collect();
	run(json!({
		"protocolVersion": 1,
		"operation": "renderBbl",
		"options": {"aux": aux},
		"inputs": inputs,
	}))
}

/// The `.bbl` of one entry of JSON fields, cited under `plain`.
fn entry(kind: &str, fields: Value) -> Response {
	let library = json!([{"key": "k", "type": kind, "fields": fields}]);
	run(json!({
		"protocolVersion": 1,
		"operation": "renderBbl",
		"options": {"aux": "\\citation{k}"},
		"inputs": [{"format": "json", "data": library.to_string()}],
	}))
	.unwrap()
}

fn codes(diagnostics: &[Diagnostic]) -> Vec<&str> {
	diagnostics.iter().map(Diagnostic::code).collect()
}

fn text(response: &Response) -> &str {
	response.output.as_deref().unwrap()
}

#[test]
fn fixtures() {
	for style in ["plain", "full"] {
		let case = format!("cases/escaping-bbl-{style}");
		let response = run(json!({
			"protocolVersion": 1,
			"operation": "renderBbl",
			"options": {"aux": fixture(&format!("{case}/paper.aux")), "style": style},
			"inputs": [{"format": "json", "data": fixture(&format!("{case}/library.json"))}],
		}))
		.unwrap();
		let out = text(&response);
		let expected: Value = serde_json::from_str(&fixture(&format!("{case}/expected.json"))).unwrap();
		for check in expected["checks"].as_array().unwrap() {
			let holds = match check["op"].as_str().unwrap() {
				"textContains" => out.contains(check["value"].as_str().unwrap()),
				"textNoBareAmpersand" => out.matches('&').count() == out.matches("\\&").count(),
				other => panic!("unknown check {other}"),
			};
			assert!(holds, "{style} {check}:\n{out}");
		}
		assert!(response.diagnostics.is_empty());
	}
	let response = run(json!({
		"protocolVersion": 1,
		"operation": "parseBbl",
		"options": {"bbl": fixture("cases/aux-parse-bbl-keys/paper.bbl")},
		"inputs": [],
	}))
	.unwrap();
	let expected: Value = serde_json::from_str(&fixture("cases/aux-parse-bbl-keys/expected.json")).unwrap();
	assert_eq!(json!(response.report.keys), expected["checks"][0]["value"]);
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
	let out = |style| bbl(&aux(style), &[library]).unwrap().output.unwrap();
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
	let labels = bbl("\\citation{muller2021a,cms2012a}\n\\bibstyle{alpha}", &[library]).unwrap();
	assert!(text(&labels).contains("\\bibitem[Mül21]{muller2021a}"));
	assert!(text(&labels).contains("\\bibitem[CMS12]{cms2012a}"));
	let failed = bbl(&aux("apsrev4-2"), &[library]).unwrap_err();
	assert_eq!(codes(&failed.diagnostics), ["bbl.unknownStyle"]);
}

#[test]
fn inputsAreFollowedThroughTheResolver() {
	let main = "\\citation{a}\n\\@input{ch/one.aux}\n\\citation{c}\n\\@input{gone.aux}";
	let parsed = parseAux(main, |name| (name == "ch/one.aux").then(|| "\\citation{b,a}\n\\@input{ch/one.aux}".to_owned())).unwrap();
	assert_eq!(parsed.value.citations, ["a", "b", "c"]);
	assert_eq!(parsed.value.missingInputs, ["gone.aux"]);
	assert_eq!(codes(&parsed.diagnostics), ["aux.missingInput"]);
	// A resolver that names a new file for ever is stopped.
	let mut n = 0;
	let failed = parseAux("\\@input{0}", |_| {
		n += 1;
		Some(format!("\\@input{{{n}}}"))
	})
	.unwrap_err();
	assert_eq!(codes(&failed.diagnostics), ["aux.tooManyInputs"]);
}

#[test]
fn citeAllKeepsTheKeysCitedBeforeItAndReportsTheMissing() {
	let libraries = ["@misc{b, title = {Old}}\n@misc{a,}", "@misc{b, title = {New}}"];
	let response = bbl("\\citation{a}\n\\citation{*}\n\\citation{z_1,b}", &libraries).unwrap();
	assert_eq!(response.report.used.unwrap(), ["a", "b"]);
	assert_eq!(response.report.absent.unwrap(), ["z_1"]);
	let out = response.output.unwrap();
	assert!(out.contains("New.") && !out.contains("Old"), "{out}");
	assert!(out.contains("\\bibitem{z_1}\nAbsent entry for z\\_1."), "{out}");
	assert_eq!(codes(&response.diagnostics), ["bbl.duplicateKey", "bbl.absent"]);
}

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
		let response = entry("misc", json!({"title": value}));
		let out = text(&response);
		assert!(out.contains(&format!("\n{written}.\n")), "{value:?}: {out}");
		let expected: Vec<&str> = code.into_iter().collect();
		assert_eq!(codes(&response.diagnostics), expected, "{value:?}");
	}
	let response = entry("misc", json!({"note": "n", "x_url": "a_b--c\\_d{"}));
	assert!(text(&response).contains("n."));
}

#[test]
fn verbatimFieldsOfTheFullStyleAreLiteral() {
	let library = "@misc{k, url = {http://x.org/~a_b\\%20--c}}";
	let response = bbl("\\citation{k}\n\\bibstyle{full}", &[library]).unwrap();
	let written = "url: http://x.org/\\textasciitilde{}a\\_b\\%20-{}-c.";
	assert!(text(&response).contains(written), "{}", text(&response));
}

#[test]
fn preamblesAndMacrosGoWithTheEntries() {
	let library = "@preamble{\"\\providecommand{\\x}{X}\"}\n@string{j = \"A&A\"}\n\
                   @article{k, journal = j, month = jan}";
	let response = bbl("\\citation{k}", &[library]).unwrap();
	let out = text(&response);
	assert!(out.starts_with("\\providecommand{\\x}{X}\n\\begin"), "{out}");
	assert!(out.contains("\\emph{A\\&A}."), "{out}");
	let empty = bbl("\\relax", &[library]).unwrap();
	assert!(!text(&empty).contains("thebibliography"));
}

#[test]
fn biblatexIsRefused() {
	let failed = bbl("\\abx@aux@cite{0}{a}", &["@misc{a,}"]).unwrap_err();
	assert_eq!(codes(&failed.diagnostics), ["aux.biblatex"]);
	assert!(super::parseBblKeys("\\datalist{entry}{x}").is_err());
}

#[test]
fn bblKeysSkipCommentsAndLabels() {
	let bbl = "% \\bibitem{no}\n\\providecommand{\\bibitem}{}\\bibitemOpen\n\
               \\bibitem [{A[1]\\ {]}}]%\n  {a}\n50\\% \\bibitem{b}";
	assert_eq!(super::parseBblKeys(bbl).unwrap(), ["a", "b"]);
}

#[test]
fn extractCitedWritesASubsetInCitationOrder() {
	let response = run(json!({
		"protocolVersion": 1,
		"operation": "extractCited",
		"options": {"bbl": "\\bibitem{b}\\bibitem{none}\\bibitem{a}"},
		"inputs": [{"format": "bibtex", "data": "@misc{a,}\n@misc{b,}\n@misc{c,}"}],
	}))
	.unwrap();
	assert_eq!(text(&response), "@misc{b,\n}\n\n@misc{a,\n}\n");
	assert_eq!(response.report.absent.unwrap(), ["none"]);
}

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
		let failed = run(request).unwrap_err();
		assert_eq!(codes(&failed.diagnostics), [code]);
	}
}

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

#[test]
fn aBblEndsWithANewline() {
	let aux = parseAux("\\citation{a}", |_| None).unwrap().value;
	let bbl = renderBbl(&aux, &[], Style::named("plain").unwrap()).unwrap();
	assert!(bbl.value.text.ends_with("\\end{thebibliography}\n"));
}
