/* Exercises include/zettel.h from C. Compiled and run by tests/c.rs. */
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "zettel.h"

_Static_assert(sizeof(ZettelBuffer) == 2 * sizeof(size_t), "layout of ZettelBuffer");
_Static_assert(sizeof(ZettelResult) == 5 * sizeof(size_t), "layout of ZettelResult");
_Static_assert(offsetof(ZettelResult, output) == sizeof(size_t), "layout of ZettelResult");
_Static_assert(offsetof(ZettelResult, diagnostics) == 3 * sizeof(size_t), "layout of ZettelResult");

#define check(condition)                                                        \
	do {                                                                        \
		if (!(condition)) {                                                     \
			fprintf(stderr, "%s:%d: failed: %s\n", __FILE__, __LINE__, #condition); \
			exit(1);                                                            \
		}                                                                       \
	} while (0)

/* A copy of `buffer` ending in NUL. It reads every byte that the buffer claims to hold. */
static char *copy(ZettelBuffer buffer) {
	check((buffer.data == NULL) == (buffer.length == 0));
	char *text = malloc(buffer.length + 1);
	check(text != NULL);
	if (buffer.length > 0) {
		memcpy(text, buffer.data, buffer.length);
	}
	text[buffer.length] = '\0';
	return text;
}

/* Checks the status of `result` and that its buffers contain the given text, then releases it. */
static void expect(ZettelResult result, int32_t status, const char *inOutput, const char *inDiagnostics) {
	char *output = copy(result.output);
	char *diagnostics = copy(result.diagnostics);
	if (result.status != status) {
		fprintf(stderr, "status %d, expected %d: %s\n", (int)result.status, (int)status, diagnostics);
		exit(1);
	}
	check(status == zettelSuccess ? result.output.length > 0 : result.output.length == 0);
	check(diagnostics[0] == '[');
	check(strstr(output, inOutput) != NULL);
	check(strstr(diagnostics, inDiagnostics) != NULL);
	free(output);
	free(diagnostics);
	zettelResultFree(result);
}

/* An input in an allocation of exactly its length, so that a memory checker sees any read past it. */
static uint8_t *exact(const char *text, size_t *length) {
	*length = strlen(text);
	uint8_t *bytes = malloc(*length);
	check(bytes != NULL);
	memcpy(bytes, text, *length);
	return bytes;
}

static void parse(const char *text, const char *format, int32_t status, const char *inOutput, const char *inDiagnostics) {
	size_t length;
	uint8_t *input = exact(text, &length);
	expect(zettelParse(input, length, format), status, inOutput, inDiagnostics);
	free(input);
}

static void renderTo(const char *text, const char *format, int32_t status, const char *inOutput, const char *inDiagnostics) {
	size_t length;
	uint8_t *input = exact(text, &length);
	expect(zettelRender(input, length, format, zettelTexAccentsAuto), status, inOutput, inDiagnostics);
	free(input);
}

static void accents(void) {
	const char *typed = "{\"schemaVersion\":1,\"entries\":[{\"key\":\"a\",\"type\":\"misc\",\"fields\":{\"title\":\"\\u00e9\"}}]}";
	const uint8_t *input = (const uint8_t *)typed;
	expect(zettelRender(input, strlen(typed), "bibtex", zettelTexAccentsAuto), zettelSuccess, "{\\'e}", "[]");
	expect(zettelRender(input, strlen(typed), "bibtex", zettelTexAccentsAlways), zettelSuccess, "{\\'e}", "[]");
	expect(zettelRender(input, strlen(typed), "bibtex", zettelTexAccentsNever), zettelSuccess, "{\xc3\xa9}", "[]");
	expect(zettelRender(input, strlen(typed), "bibtex", 3), zettelUsage, "", "request.invalid");
}

static void execute(const char *text, int32_t status, const char *inOutput, const char *inDiagnostics) {
	size_t length;
	uint8_t *input = exact(text, &length);
	expect(zettelExecute(input, length), status, inOutput, inDiagnostics);
	free(input);
}

static void buildDoi(const char *text, int32_t status, const char *inOutput, const char *inDiagnostics) {
	size_t length;
	uint8_t *request = exact(text, &length);
	expect(zettelBuildDoiRequest(request, length), status, inOutput, inDiagnostics);
	free(request);
}

static void parseDoi(const char *text, uint16_t httpStatus, const char *answer, int32_t status, const char *inOutput, const char *inDiagnostics) {
	size_t length, bodyLength;
	uint8_t *request = exact(text, &length);
	uint8_t *body = exact(answer, &bodyLength);
	expect(zettelParseDoiResponse(request, length, httpStatus, body, bodyLength), status, inOutput, inDiagnostics);
	free(request);
	free(body);
}

/* Synthetic records only. */
static void doi(void) {
	const char *crossref = "{\"provider\":\"crossref\",\"doi\":\"10.5555/x\"}";
	const char *datacite = "{\"provider\":\"datacite\",\"doi\":\"10.5555/x\"}";
	const char *record = "{\"message\":{\"type\":\"journal-article\",\"DOI\":\"10.5555/x\",\"title\":[\"T\"],\"author\":[{\"family\":\"Doe\"}],\"issued\":{\"date-parts\":[[2001]]}}}";

	buildDoi(crossref, zettelSuccess, "https://api.crossref.org/works/10.5555%2Fx", "[]");
	buildDoi(datacite, zettelSuccess, "https://api.datacite.org/dois/10.5555/x", "[]");
	buildDoi("{\"provider\":\"medra\",\"doi\":\"10.5555/x\"}", zettelUsage, "", "provider.unknownProvider");
	buildDoi("{\"provider\":\"crossref\",\"doi\":\"x\"}", zettelUsage, "", "provider.invalidDoi");
	buildDoi("{\"provider\":\"crossref\",\"doi\":\"10.5555/x\",\"extra\":1}", zettelUsage, "", "request.invalid");

	parseDoi(crossref, 200, record, zettelSuccess, "\"Doe2001\"", "[");
	parseDoi(datacite, 200, "{\"data\":{\"attributes\":{\"doi\":\"10.5555/x\",\"titles\":[{\"title\":\"T\"}]}}}", zettelSuccess, "\"schemaVersion\"", "[");
	parseDoi("{\"provider\":\"crossref\",\"doi\":\"10.5555/y\"}", 200, record, zettelSuccess, "\"entries\"", "provider.doiMismatch");
	parseDoi(crossref, 404, "none", zettelIo, "", "provider.status");
	parseDoi(crossref, 200, "<html>", zettelInvalidData, "", "provider.invalidJson");

	expect(zettelBuildDoiRequest(NULL, 0), zettelUsage, "", "request.invalid");
	expect(zettelBuildDoiRequest(NULL, 4), zettelUsage, "", "request.invalid");
	expect(zettelParseDoiResponse(NULL, 4, 200, NULL, 0), zettelUsage, "", "request.invalid");
	expect(zettelParseDoiResponse((const uint8_t *)crossref, strlen(crossref), 200, NULL, 4), zettelUsage, "", "request.invalid");
	expect(zettelParseDoiResponse((const uint8_t *)crossref, strlen(crossref), 200, NULL, 0), zettelInvalidData, "", "provider.invalidJson");
}

static const char *document = "{\"schemaVersion\":1,\"entries\":[{\"key\":\"a\",\"type\":\"misc\",\"fields\":{\"title\":\"T\"}}]}";

static void ordinary(void) {
	parse("@misc{a, title = {T}}", "bibtex", zettelSuccess, "\"schemaVersion\"", "[]");
	renderTo(document, "bibtex", zettelSuccess, "@misc{a,", "[]");
	renderTo(document, "yaml", zettelSuccess, "schemaVersion", "[]");
	execute("{\"protocolVersion\":1,\"operation\":\"validate\",\"inputs\":[{\"format\":\"bibtex\",\"data\":\"@misc{a,}\"}]}", zettelSuccess, "\"valid\"", "[");
}

static void malformed(void) {
	parse("@misc{a,", "bibtex", zettelInvalidData, "", "\"error\"");
	parse("{", "json", zettelInvalidData, "", "\"error\"");
	parse("[unclosed", "yaml", zettelInvalidData, "", "\"error\"");
	parse("\xff\xfe", "bibtex", zettelInvalidData, "", "encoding.notUtf8");
	renderTo("@misc{a,}", "bibtex", zettelInvalidData, "", "\"error\"");
	execute("not a request", zettelUsage, "", "request.invalid");
	execute("{\"protocolVersion\":1,\"operation\":\"explode\",\"inputs\":[]}", zettelUsage, "", "request.invalid");
	parse("", "xml", zettelUsage, "", "request.invalid");
	parse("", "\xc3\x28", zettelUsage, "", "request.invalid");
	parse("", NULL, zettelUsage, "", "request.invalid");

	/* An unterminated format name is not read past its sixteenth byte. */
	char *name = malloc(16);
	check(name != NULL);
	memset(name, 'x', 16);
	parse("", name, zettelUsage, "", "request.invalid");
	free(name);
}

static void emptyAndNull(void) {
	expect(zettelParse(NULL, 0, "bibtex"), zettelSuccess, "\"entries\"", "[]");
	expect(zettelRender(NULL, 0, "bibtex", zettelTexAccentsAuto), zettelInvalidData, "", "\"error\"");
	expect(zettelExecute(NULL, 0), zettelUsage, "", "request.invalid");
	expect(zettelParse(NULL, 4, "bibtex"), zettelUsage, "", "request.invalid");
	expect(zettelRender(NULL, 4, "bibtex", zettelTexAccentsAuto), zettelUsage, "", "request.invalid");
	expect(zettelExecute(NULL, 4), zettelUsage, "", "request.invalid");

	uint8_t byte = 'x';
	expect(zettelExecute(&byte, zettelMaxInputLength + 1), zettelUsage, "", "request.tooLarge");
	expect(zettelExecute(&byte, SIZE_MAX), zettelUsage, "", "request.tooLarge");

	ZettelResult zero = {0};
	zettelResultFree(zero);
}

static void *repeated(void *rounds) {
	for (int i = 0; i < *(const int *)rounds; i++) {
		accents();
	ordinary();
		malformed();
		doi();
	}
	return NULL;
}

/* Nesting far past what the readers accept, from a thread with a small stack. */
static void *deep(void *unused) {
	(void)unused;
	const size_t depth = 100000;
	char *nested = malloc(2 * depth + 1);
	check(nested != NULL);
	memset(nested, '[', depth);
	memset(nested + depth, ']', depth);
	nested[2 * depth] = '\0';
	parse(nested, "json", zettelInvalidData, "", "\"error\"");
	parse(nested, "yaml", zettelInvalidData, "", "\"error\"");
	execute(nested, zettelUsage, "", "request.invalid");
	free(nested);
	return NULL;
}

int main(void) {
	check(zettelAbiVersion() == zettelAbiVersionNumber);
	ordinary();
	malformed();
	emptyAndNull();
	doi();

	pthread_attr_t attributes;
	check(pthread_attr_init(&attributes) == 0);
	check(pthread_attr_setstacksize(&attributes, 128 * 1024) == 0);
	pthread_t small;
	check(pthread_create(&small, &attributes, deep, NULL) == 0);
	check(pthread_join(small, NULL) == 0);
	pthread_attr_destroy(&attributes);

	int rounds = 25;
	pthread_t threads[8];
	for (int i = 0; i < 8; i++) {
		check(pthread_create(&threads[i], NULL, repeated, &rounds) == 0);
	}
	for (int i = 0; i < 8; i++) {
		check(pthread_join(threads[i], NULL) == 0);
	}
	puts("ok");
	return 0;
}
