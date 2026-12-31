/*
 * C interface of Zettel, ABI version 1. Written by hand: keep it in step with src/lib.rs.
 *
 * Calls
 *   All calls are synchronous. The library has no shared mutable state, so any number of threads may call it at once. It reads and writes no file and no network. Each call does its work on a thread of its own, with a stack of 8 MiB, so the caller's stack may be small.
 *
 * Inputs
 *   The caller owns every input and keeps it unchanged until the call returns. The library keeps no pointer to it. An input is a pointer and a length in bytes; it is not NUL-terminated and may contain NUL. With length 0 the pointer is not used and may be NULL. NULL with another length is an error. More than zettelMaxInputLength bytes is an error, found before anything is read.
 *
 *   A format name is a NUL-terminated string: "bibtex", "json", or "yaml", in lower case. NULL and any other string, whether or not it is UTF-8, are errors. At most 16 bytes of it are read.
 *
 * Results
 *   The library owns the buffers of a result. Copy what is needed, then pass the result, unchanged, to zettelResultFree exactly once, whatever its status. Releasing it twice, or releasing two copies of it, is undefined behaviour. Buffers are not NUL-terminated. An empty buffer is {NULL, 0}. A result may be released on another thread than the one that received it.
 *
 *   output       the result, empty unless status is zettelSuccess.
 *   diagnostics  always a JSON array, "[]" when there is nothing to say, of objects
 *                {"code", "severity", "message", "location", "entry", "field"}. "severity" is "info", "warning", or "error";
 *                "location" is {"offset", "line", "column"}. The last three members are left out when unknown.
 *
 *   zettelSuccess means that the call produced a result, not that the bibliography is free of errors: read the diagnostics, and for `validate` the "report" of the response.
 *
 * Failures
 *   No Rust panic reaches the caller: it gives zettelInternal, and its message may also be printed to standard error. Running out of memory is not recoverable and aborts the process.
 */
#ifndef ZETTEL_H
#define ZETTEL_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* The ABI version that this header describes. Compare it with zettelAbiVersion() before using anything else. */
#define zettelAbiVersionNumber 1u

/* The most bytes that an input or a request may have. */
#define zettelMaxInputLength ((size_t)1 << 28)

/* The values of ZettelResult.status. Those up to 4 are the exit statuses of the `zettel` program. */
enum {
	zettelSuccess = 0,
	zettelInvalidData = 1, /* the input is invalid, or the operation fails on it */
	zettelUsage = 2,       /* an argument or the request is malformed */
	zettelBlocked = 3,     /* the loss policy refuses the conversion */
	zettelIo = 4,          /* reserved; no function returns it */
	zettelInternal = 5     /* the library failed */
};

typedef struct {
	uint8_t *data;
	size_t length;
} ZettelBuffer;

typedef struct {
	int32_t status;
	ZettelBuffer output;
	ZettelBuffer diagnostics;
} ZettelResult;

uint32_t zettelAbiVersion(void);

/* Reads a bibliography and writes it as a version 1 JSON document, with the default, strict, options. */
ZettelResult zettelParse(const uint8_t *input, size_t length, const char *format);

/* Writes a JSON bibliography in the format `format`, with the default options, which allow no data loss. */
ZettelResult zettelRender(const uint8_t *input, size_t length, const char *format);

/*
 * Carries out a request, through which all options are given. The request is a UTF-8 JSON object such as
 *
 *   {"protocolVersion": 1, "operation": "sort", "options": {"by": ["year"], "descending": true},
 *    "inputs": [{"format": "bibtex", "data": "@misc{a, year = 2026}"}]}
 *
 * The protocol is documented in zettel-core, module `operations::execute`. On success `output` is the response, {"protocolVersion", "output", "report", "diagnostics"}, and `diagnostics` repeats those of the response.
 */
ZettelResult zettelExecute(const uint8_t *request, size_t length);

/* Releases the buffers of a result. A zero-initialised result is accepted. */
void zettelResultFree(ZettelResult result);

#ifdef __cplusplus
}
#endif

#endif
