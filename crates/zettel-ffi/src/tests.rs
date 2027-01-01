//! Unit tests of the C ABI, called from Rust.

use std::ffi::CStr;

use serde_json::{Value, json};

use super::*;


// --------------------------------------------------------------------------------------------- //
//                                             setup                                             //
// --------------------------------------------------------------------------------------------- //


/// Takes the status, output, and diagnostics of `result`, which is released.
fn take(result: ZettelResult) -> (i32, String, Value) {
	let bytes = |buffer: ZettelBuffer| {
		assert_eq!(buffer.data.is_null(), buffer.length == 0);
		if buffer.data.is_null() {
			return Vec::new();
		}
		// SAFETY: the buffer is that of a result not yet released.
		return unsafe { slice::from_raw_parts(buffer.data, buffer.length) }.to_vec();
	};
	let output = String::from_utf8(bytes(result.output)).unwrap();
	let diagnostics = serde_json::from_slice(&bytes(result.diagnostics)).unwrap();
	// SAFETY: this is the one release of `result`.
	unsafe { zettelResultFree(result) };
	return (result.status, output, diagnostics);
}


// --------------------------------------------------------------------------------------------- //
//
/// Calls [`zettelParse`] and takes its result.
fn parse(input: &[u8], format: &CStr) -> (i32, String, Value) {
	// SAFETY: the slice and the string outlive the call.
	return take(unsafe { zettelParse(input.as_ptr(), input.len(), format.as_ptr()) });
}


// --------------------------------------------------------------------------------------------- //
//
/// Calls [`zettelRender`] and takes its result.
fn render(input: &[u8], format: &CStr) -> (i32, String, Value) {
	// SAFETY: the slice and the string outlive the call.
	return take(unsafe { zettelRender(input.as_ptr(), input.len(), format.as_ptr(), texAccentsAuto) });
}


// --------------------------------------------------------------------------------------------- //
//
/// Calls [`zettelExecute`] and takes its result.
fn run(request: &[u8]) -> (i32, String, Value) {
	// SAFETY: the slice outlives the call.
	return take(unsafe { zettelExecute(request.as_ptr(), request.len()) });
}


// --------------------------------------------------------------------------------------------- //
//
/// Gets the codes of an array of diagnostics.
fn getCodes(diagnostics: &Value) -> Vec<&str> {
	return diagnostics.as_array().unwrap().iter().map(|d| d["code"].as_str().unwrap()).collect();
}


// --------------------------------------------------------------------------------------------- //
//                                            results                                            //
// --------------------------------------------------------------------------------------------- //


#[test]
fn parseThenRenderKeepsTheEntry() {
	let (status, document, diagnostics) = parse("@misc{a, title = {Ω}}".as_bytes(), c"bibtex");
	assert_eq!((status, diagnostics), (0, json!([])));
	let value: Value = serde_json::from_str(&document).unwrap();
	assert_eq!(value["schemaVersion"], 1);
	assert_eq!(value["entries"][0]["key"], "a");

	for format in [c"bibtex", c"json", c"yaml"] {
		let (status, written, _) = render(document.as_bytes(), format);
		assert_eq!(status, 0, "{format:?}");
		assert!(written.contains('Ω'), "{written}");
		let (status, again, _) = parse(written.as_bytes(), format);
		assert_eq!((status, &again), (0, &document), "{format:?}");
	}
}


#[test]
fn successCarriesWarnings() {
	let (status, output, diagnostics) = parse(b"@misc{a, x = 1}\n@misc{a, x = 2}", c"bibtex");
	assert_eq!(status, 0);
	assert!(! output.is_empty());
	assert_eq!(getCodes(&diagnostics), ["model.duplicateKey"]);
}


#[test]
fn executeGivesTheResponse() {
	let request = json!({"protocolVersion": 1, "operation": "sort", "options": {"by": ["year"], "descending": true}, "inputs": [{"format": "bibtex", "data": "@misc{a, year = 2001}\n@misc{b, year = 2026}"}]});
	let (status, response, diagnostics) = run(request.to_string().as_bytes());
	assert_eq!((status, diagnostics), (0, json!([])));
	let response: Value = serde_json::from_str(&response).unwrap();
	let output = response["output"].as_str().unwrap();
	assert!(output.find("@misc{b").unwrap() < output.find("@misc{a").unwrap(), "{output}");
}


// --------------------------------------------------------------------------------------------- //
//                                           refusals                                            //
// --------------------------------------------------------------------------------------------- //


#[test]
fn statusesFollowTheCommandLine() {
	let failures: [(&[u8], i32, &str); 6] =
		[(b"", 2, "request.invalid"), (b"{", 2, "request.invalid"), (b"\xff", 2, "request.invalid"), (br#"{"protocolVersion":2,"operation":"parse","inputs":[]}"#, 2, "request.unsupportedVersion"), (br#"{"protocolVersion":1,"operation":"parse","inputs":[{"format":"json","data":"{"}]}"#, 1, ""), (br#"{"protocolVersion":1,"operation":"render","inputs":[{"format":"bibtex","data":"@string{s = {x}}\n@misc{a, t = s}"}],"output":{"format":"json","profile":"zettelJl2"}}"#, 3, "")];
	for (request, expected, code) in failures {
		let (status, output, diagnostics) = run(request);
		assert_eq!((status, output.as_str()), (expected, ""), "{}: {diagnostics}", String::from_utf8_lossy(request));
		assert!(! getCodes(&diagnostics).is_empty());
		if ! code.is_empty() {
			assert_eq!(getCodes(&diagnostics), [code]);
		}
	}
}


#[test]
fn badArgumentsAreRefused() {
	for (status, output, diagnostics) in [parse(b"", c"xml"), parse(b"", c""), parse(b"", c"BibTeX"), parse(b"", c"\xff\xfe"), parse(b"", c"bibtexbibtexbibtexbibtex"), render(b"", c"ris")] {
		assert_eq!((status, output.as_str()), (2, ""));
		assert_eq!(getCodes(&diagnostics), ["request.invalid"]);
	}
	// SAFETY: null pointers are what is tested, and an excessive length is refused before anything is read.
	let refused = unsafe { [zettelParse(b"x".as_ptr(), 1, ptr::null()), zettelParse(ptr::null(), 1, c"json".as_ptr()), zettelRender(ptr::null(), 1, c"json".as_ptr(), texAccentsAuto), zettelExecute(ptr::null(), 1), zettelExecute(b"x".as_ptr(), maxInputLength + 1), zettelExecute(ptr::null(), usize::MAX)] };
	let expected = ["request.invalid", "request.invalid", "request.invalid", "request.invalid", "request.tooLarge", "request.tooLarge"];
	for (result, code) in refused.into_iter().zip(expected) {
		let (status, _, diagnostics) = take(result);
		assert_eq!(status, 2);
		assert_eq!(getCodes(&diagnostics), [code]);
	}
}


#[test]
fn emptyInputsMayBeNull() {
	// SAFETY: with length 0 the pointer is not used.
	let (status, output, _) = take(unsafe { zettelParse(ptr::null(), 0, c"bibtex".as_ptr()) });
	assert_eq!(status, 0);
	assert_eq!(output, parse(b"", c"bibtex").1);
	// SAFETY: as above.
	assert_eq!(take(unsafe { zettelExecute(ptr::null(), 0) }).0, 2);
}


#[test]
fn anEmptyDocumentIsNotJson() {
	assert_eq!(render(b"", c"bibtex").0, 1);
}


#[test]
fn textThatIsNotUtf8IsInvalidData() {
	for (status, _, diagnostics) in [parse(b"a\n\xff", c"bibtex"), render(b"a\n\xff", c"bibtex")] {
		assert_eq!(status, 1);
		assert_eq!(getCodes(&diagnostics), ["encoding.notUtf8"]);
		assert_eq!(diagnostics[0]["location"]["line"], 2);
	}
}


// --------------------------------------------------------------------------------------------- //
//                                          robustness                                           //
// --------------------------------------------------------------------------------------------- //


#[test]
fn deepNestingIsRefusedOrReadOnAnySmallStack() {
	let small = thread::Builder::new().stack_size(64 << 10).spawn(|| {
		for depth in [100, 127, 100_000] {
			let nested = format!("{}{}", "[".repeat(depth), "]".repeat(depth));
			assert_eq!(parse(nested.as_bytes(), c"json").0, 1);
			assert_eq!(parse(nested.as_bytes(), c"yaml").0, 1);
			assert_eq!(run(nested.as_bytes()).0, 2);
			let braces = format!("@misc{{a, t = {}{}}}", "{".repeat(depth), "}".repeat(depth));
			assert_eq!(parse(braces.as_bytes(), c"bibtex").0, 0);
		}
	});
	small.unwrap().join().unwrap();
}


#[test]
fn panicsStayInside() {
	let caught = take(runAtBoundary(|| Ok(|| panic!("on the worker"))));
	assert_eq!((caught.0, caught.1.as_str()), (5, ""));
	assert_eq!(getCodes(&caught.2), ["internal.panic"]);
	assert!(caught.2[0]["message"].as_str().unwrap().contains("on the worker"));

	let caught = take(runAtBoundary(|| -> Result<fn() -> Outcome, Failure> { panic!("on the caller") }));
	assert_eq!(caught.0, 5);
	assert_eq!(getCodes(&caught.2), ["internal.panic"]);
}


// --------------------------------------------------------------------------------------------- //
//                                              DOI                                              //
// --------------------------------------------------------------------------------------------- //


/// Calls [`zettelBuildDoiRequest`] and takes its result.
fn makeDoiRequest(request: &str) -> (i32, String, Value) {
	// SAFETY: the slice outlives the call.
	return take(unsafe { zettelBuildDoiRequest(request.as_ptr(), request.len()) });
}


/// Calls [`zettelParseDoiResponse`] and takes its result.
fn makeDoiEntry(request: &str, status: u16, body: &[u8]) -> (i32, String, Value) {
	// SAFETY: the slices outlive the call.
	return take(unsafe { zettelParseDoiResponse(request.as_ptr(), request.len(), status, body.as_ptr(), body.len()) });
}


/// A synthetic record, in the layout of each provider.
const crossrefBody: &[u8] = br#"{"message": {"type": "journal-article", "DOI": "10.5555/x", "title": ["T"], "author": [{"family": "Doe"}], "issued": {"date-parts": [[2001]]}}}"#;


const dataCiteBody: &[u8] = br#"{"data": {"attributes": {"doi": "10.5555/x", "titles": [{"title": "T"}], "creators": [{"familyName": "Doe", "nameType": "Personal"}], "publicationYear": 2001}}}"#;


#[test]
fn doiRequestIsBuiltForBothProviders() {
	for (provider, url, headers) in [("crossref", "https://api.crossref.org/works/10.5555%2Fx", 4), ("datacite", "https://api.datacite.org/dois/10.5555/x", 2)] {
		let request = json!({"provider": provider, "doi": "doi:10.5555/x", "userAgent": "test/1", "plusToken": "secret"});
		let (status, output, diagnostics) = makeDoiRequest(&request.to_string());
		assert_eq!((status, diagnostics), (0, json!([])));
		let output: Value = serde_json::from_str(&output).unwrap();
		assert_eq!(output["url"], url);
		assert_eq!(output["headers"][0], json!(["User-Agent", "test/1"]));
		assert_eq!(output["headers"].as_array().unwrap().len(), headers, "{provider}");
	}
}


#[test]
fn doiResponseGivesOneEntry() {
	for (provider, body) in [("crossref", crossrefBody), ("datacite", dataCiteBody)] {
		let request = json!({"provider": provider, "doi": "10.5555/x", "userAgent": null}).to_string();
		let (status, output, diagnostics) = makeDoiEntry(&request, 200, body);
		assert_eq!(status, 0, "{provider}: {diagnostics}");
		assert!(! getCodes(&diagnostics).contains(&"provider.doiMismatch"));
		let output: Value = serde_json::from_str(&output).unwrap();
		assert_eq!(output["schemaVersion"], 1);
		assert_eq!(output["entries"].as_array().unwrap().len(), 1);
		assert_eq!(output["entries"][0]["key"], "Doe2001");
	}
}


#[test]
fn anotherDoiInTheRecordIsAWarning() {
	let (status, output, diagnostics) = makeDoiEntry(r#"{"provider": "crossref", "doi": "10.5555/y"}"#, 200, crossrefBody);
	assert_eq!(status, 0);
	assert!(! output.is_empty());
	assert!(getCodes(&diagnostics).contains(&"provider.doiMismatch"));
}


#[test]
fn doiFailuresHaveTheirStatus() {
	let good = r#"{"provider": "crossref", "doi": "10.5555/x"}"#;
	let requests = [("", "request.invalid"), ("{", "request.invalid"), ("[]", "request.invalid"), (r#"{"doi": "10.5555/x"}"#, "request.invalid"), (r#"{"provider": "crossref"}"#, "request.invalid"), (r#"{"provider": "crossref", "doi": "10.5555/x", "extra": 1}"#, "request.invalid"), (r#"{"provider": "medra", "doi": "10.5555/x"}"#, "provider.unknownProvider"), (r#"{"provider": "crossref", "doi": "x"}"#, "provider.invalidDoi"), (r#"{"provider": "crossref", "doi": "10.5555/x", "userAgent": "a\nb"}"#, "provider.invalidHeader")];
	for (request, code) in requests {
		for (status, output, diagnostics) in [makeDoiRequest(request), makeDoiEntry(request, 200, crossrefBody)] {
			assert_eq!((status, output.as_str()), (2, ""), "{request}");
			assert_eq!(getCodes(&diagnostics), [code], "{request}");
		}
	}
	let answers: [(u16, &[u8], i32, &str); 4] = [(404, b"Resource not found.", 4, "provider.status"), (200, b"<html>", 1, "provider.invalidJson"), (200, b"", 1, "provider.invalidJson"), (200, b"{}", 1, "provider.missingObject")];
	for (httpStatus, body, expected, code) in answers {
		let (status, output, diagnostics) = makeDoiEntry(good, httpStatus, body);
		assert_eq!((status, output.as_str()), (expected, ""), "{httpStatus}");
		assert_eq!(getCodes(&diagnostics), [code]);
	}
}


#[test]
fn tokensReachNoDiagnostic() {
	let requests = [r#""SECRET""#, r#"{"provider": "crossref", "doi": "10.5555/x", "plusToken": ["SECRET"]}"#, r#"{"provider": "crossref", "doi": "10.5555/x", "plusToken": "SECRET\n"  "#, r#"{"provider": "crossref", "doi": "10.5555/x", "plusToken": "SECRETé"}"#, r#"{"provider": "crossref", "doi": "x", "plusToken": "SECRET"}"#, r#"{"provider": "crossref", "doi": "10.5555/x", "SECRET": 1}"#];
	for request in requests {
		let (status, _, diagnostics) = makeDoiRequest(request);
		assert_eq!(status, 2, "{request}");
		assert!(! diagnostics.to_string().contains("SECRET"), "{diagnostics}");
	}
}


#[test]
fn doiArgumentsMayBeNullOnlyWhenEmpty() {
	let request = br#"{"provider": "crossref", "doi": "10.5555/x"}"#;
	// SAFETY: null pointers are what is tested; with length 0 they are not used.
	let results = unsafe { [zettelBuildDoiRequest(ptr::null(), 0), zettelBuildDoiRequest(ptr::null(), 1), zettelParseDoiResponse(ptr::null(), 1, 200, ptr::null(), 0), zettelParseDoiResponse(request.as_ptr(), request.len(), 200, ptr::null(), 1), zettelParseDoiResponse(request.as_ptr(), request.len(), 200, ptr::null(), 0)] };
	let expected = [(2, "request.invalid"), (2, "request.invalid"), (2, "request.invalid"), (2, "request.invalid"), (1, "provider.invalidJson")];
	for (result, (expectedStatus, code)) in results.into_iter().zip(expected) {
		let (status, _, diagnostics) = take(result);
		assert_eq!(status, expectedStatus);
		assert_eq!(getCodes(&diagnostics), [code]);
	}
}


// --------------------------------------------------------------------------------------------- //
//                                            layouts                                            //
// --------------------------------------------------------------------------------------------- //


#[test]
fn layoutsAreThoseOfTheHeader() {
	assert_eq!(size_of::<ZettelBuffer>(), 2 * size_of::<usize>());
	assert_eq!(size_of::<ZettelResult>(), 5 * size_of::<usize>());
	assert_eq!(std::mem::offset_of!(ZettelResult, output), size_of::<usize>());
}


#[test]
fn aResultOfZerosMayBeReleased() {
	// SAFETY: a result of zeros is documented as safe to release.
	unsafe { zettelResultFree(ZettelResult { status: 0, output: ZettelBuffer::empty, diagnostics: ZettelBuffer::empty }) };
}


// --------------------------------------------------------------------------------------------- //


// --------------------------------------------------------------------------------------------- //
//
#[test]
fn accentsOfBibtexOutputAreChosenByTheArgument() {
	let input = br#"{"schemaVersion":1,"entries":[{"key":"a","type":"misc","fields":{"title":"\u00e1 \u00e7 $\\alpha$"}}]}"#;
	let render = |texAccents| {
		// SAFETY: the slice and the string outlive the call.
		return take(unsafe { zettelRender(input.as_ptr(), input.len(), c"bibtex".as_ptr(), texAccents) });
	};
	for (texAccents, expected) in [(texAccentsAuto, r"{\'a} {\c{c}} $\alpha$"), (texAccentsAlways, r"{\'a} {\c{c}} $\alpha$"), (texAccentsNever, r"á ç $\alpha$")] {
		let (status, output, diagnostics) = render(texAccents);
		assert_eq!(status, 0, "{diagnostics}");
		assert!(output.contains(expected), "{output}");
	}
	for texAccents in [-1, 3] {
		let (status, output, diagnostics) = render(texAccents);
		assert_eq!((status, output.as_str()), (2, ""));
		assert_eq!(getCodes(&diagnostics), ["request.invalid"]);
	}
}
