/*
 * The C interface of zettel, ABI version 1.
 * Written by hand: keep it in step with src/lib.rs.
 *
 * What it is for
 *   It lets a C program, or a program in any language that can call C, read, write, and edit bibliographies with the same code as the `zettel` program. The library is given text and gives text back: it reads and writes no file and uses no network. To get the record of a DOI, it says what to ask for, you send the request, and it reads the answer.
 *
 * How to use it
 *   1. Check that zettelAbiVersion() equals zettelAbiVersionNumber.
 *   2. Call zettelParse, zettelRender, zettelExecute, zettelBuildDoiRequest, or zettelParseDoiResponse.
 *   3. Look at `status`, then copy what you need from `output` and `diagnostics`.
 *   4. Pass the result to zettelResultFree, exactly once.
 *
 * Inputs
 *   You own every input, and must leave it unchanged until the call returns. The library keeps no pointer to it afterwards.
 *
 *   A bibliography, a request, or the body of an HTTP answer is given as a pointer and a length in bytes, in UTF-8. It does not need to end in a zero byte, and may contain one. With length 0 the pointer is not used and may be NULL; NULL with any other length is an error. More than zettelMaxInputLength bytes is an error, found before anything is read.
 *
 *   A format name is different: it is an ordinary C string, ending in a zero byte, and is one of "bibtex", "json", "jsonl", or "yaml", in lower case. NULL and any other string are errors. At most 16 bytes of it are read.
 *
 * Results
 *   The library owns the two buffers of a result until you return them with zettelResultFree. Do this once for every result, whatever its status, and pass the result unchanged. Releasing it twice, or releasing two copies of it, is undefined behaviour. The buffers do not end in a zero byte: use `length`, not strlen. An empty buffer is {NULL, 0}. A result may be released on another thread than the one that received it.
 *
 *   output       the answer. Empty unless status is zettelSuccess.
 *   diagnostics  the messages, always as a JSON array, "[]" when there is nothing to say. Each is an object
 *                {"code", "severity", "message", "location", "entry", "field"}.
 *                "code" is a fixed name, such as "bibtex.syntax", that a program may test.
 *                "severity" is "info", "warning", or "error".
 *                "location" is {"offset", "line", "column"}.
 *                "location", "entry", and "field" are left out when unknown.
 *
 *   zettelSuccess means that there is an answer, not that the bibliography is free of errors. Read the diagnostics and, for the operation "validate", the "report" in the response.
 *
 * Versions
 *   zettelAbiVersionNumber changes when an existing function, a layout, or the meaning of a status or an argument changes. It does not change when a function is added: zettelBuildDoiRequest and zettelParseDoiResponse are missing from older libraries of the same version, so a program that loads the library at run time must check that they are there.
 *
 * Threads and failures
 *   Calls return when the work is done. The library has no shared mutable state, so any number of threads may call it at once. Each call does its work on a thread of its own, with a stack of 8 MiB, so the caller's stack may be small.
 *
 *   A failure inside the library (in Rust, a panic) does not reach the caller: it gives zettelInternal, and its message may also be printed to standard error. Running out of memory is the exception: it cannot be recovered from and ends the process.
 */
#ifndef ZETTEL_H
#define ZETTEL_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* The version of the interface that this header describes. Compare it with zettelAbiVersion() before using anything else. */
#define zettelAbiVersionNumber 1u

/* The most bytes that an input, a request, or the body of an HTTP answer may have: 256 MiB. */
#define zettelMaxInputLength ((size_t)1 << 28)

/*
 * The values of ZettelResult.status.
 * Those up to 4 have the meaning of the exit statuses of the `zettel` program, with one difference: "validate" gives zettelSuccess for an invalid bibliography that it could read, and gives the verdict in the "report" of its response.
 */
enum {
	zettelSuccess = 0,
	zettelInvalidData = 1, /* the input is invalid, or the operation fails on it */
	zettelUsage = 2,       /* an argument or the request is malformed */
	zettelBlocked = 3,     /* writing would lose information, which is not allowed */
	zettelIo = 4,          /* a DOI provider answered with an HTTP status other than 200 */
	zettelInternal = 5     /* the library failed */
};

/*
 * The values of the argument `texAccents`: how BibTeX output spells accented letters.
 * JSON, JSON Lines, and YAML are always UTF-8.
 */
enum {
	zettelTexAccentsAuto = 0,   /* TeX commands such as {\'a}, unless a BibTeX input typed letters in UTF-8 */
	zettelTexAccentsAlways = 1, /* TeX commands */
	zettelTexAccentsNever = 2   /* UTF-8 */
};

/* Bytes that belong to the library: `length` of them, starting at `data`. */
typedef struct {
	uint8_t *data;
	size_t length;
} ZettelBuffer;

/* What a call returns. Release it with zettelResultFree. */
typedef struct {
	int32_t status;
	ZettelBuffer output;
	ZettelBuffer diagnostics;
} ZettelResult;

/* The version of the interface that the library offers. */
uint32_t zettelAbiVersion(void);

/*
 * Reads the bibliography of `length` bytes at `input`, written in the format `format`.
 * `output` is the same bibliography as a JSON document of schema version 1.
 * The strictest settings apply, and there are no options: use zettelExecute for them.
 */
ZettelResult zettelParse(const uint8_t *input, size_t length, const char *format);

/*
 * Writes the JSON bibliography of `length` bytes at `input` in the format `format`, which is the format of `output`.
 * The input may have either JSON layout: the versioned document, or the list that Zettel.jl reads.
 * Nothing may be lost: a conversion that would drop information gives zettelBlocked.
 * `texAccents` is one of the zettelTexAccents values, and chooses the accents of BibTeX output; any other value gives zettelUsage.
 * It has no effect on the other formats. Since the input is JSON, zettelTexAccentsAuto writes TeX commands.
 */
ZettelResult zettelRender(const uint8_t *input, size_t length, const char *format, int32_t texAccents);

/*
 * Does any operation of zettel (sort, search, merge, and the others), with all their options.
 * The request is a JSON object of `length` bytes, in UTF-8, such as
 *
 *   {"protocolVersion": 1, "operation": "sort", "options": {"by": ["year"], "descending": true},
 *    "inputs": [{"format": "bibtex", "data": "@misc{a, year = 2026}"}]}
 *
 * The operations and options are listed in the documentation of zettel-core, module `operations::execute` (file crates/zettel-core/src/operations/execute.rs).
 *
 * The accents of BibTeX output are chosen with "output": {"texAccents": true} (TeX commands) or false (UTF-8).
 * Without that member they are those of zettelTexAccentsAuto, which also applies to BibTeX inputs.
 *
 * On success, `output` is the response, a JSON object {"protocolVersion", "output", "report", "diagnostics"}, where absent parts are left out. `diagnostics` of the result repeats those of the response.
 */
ZettelResult zettelExecute(const uint8_t *request, size_t length);

/*
 * Looking up a DOI takes two calls, with your own HTTP client between them; the library uses no network.
 * Both take the same request, a JSON object of UTF-8 text:
 *
 *   {"provider": "crossref", "doi": "10.5555/x", "userAgent": "...", "plusToken": "..."}
 *
 * "provider" is "crossref" or "datacite". "userAgent" and "plusToken" are optional; the token is sent to Crossref only. Any other member is an error.
 *
 * zettelBuildDoiRequest gives as `output` the request to send with GET:
 *
 *   {"url": "https://...", "headers": [["User-Agent", "..."], ["Accept", "application/json"]]}
 *
 * The headers hold the token, if you gave one, so do not print them. Do not let your HTTP client pass them on to another host after a redirect.
 *
 * zettelParseDoiResponse takes the HTTP status and the body of the answer, and gives as `output` a JSON document of schema version 1 with one entry. Its warnings include "provider.doiMismatch", when the record names another DOI than the one asked for.
 *
 * The status of a failure is
 *   zettelUsage        "request.invalid", "request.tooLarge", "provider.unknownProvider", "provider.invalidDoi", "provider.invalidHeader" (a user agent or token that is not printable ASCII);
 *   zettelIo           "provider.status", for an HTTP status other than 200;
 *   zettelInvalidData  "provider.invalidJson", "provider.missingObject", and any other code, for an answer that holds no usable record.
 */
ZettelResult zettelBuildDoiRequest(const uint8_t *request, size_t length);

ZettelResult zettelParseDoiResponse(const uint8_t *request, size_t requestLength, uint16_t httpStatus, const uint8_t *body, size_t bodyLength);

/*
 * Releases the buffers of a result. Call it once for every result.
 * A result filled with zeros is accepted.
 */
void zettelResultFree(ZettelResult result);

#ifdef __cplusplus
}
#endif

#endif
