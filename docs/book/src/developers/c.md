# Calling zettel from C and other languages

This chapter is for programmers who want to use zettel inside a program of their own.
If you only work with `.bib` files in a terminal, you do not need it.

## Why there is a C interface

zettel is written in Rust, and your program may not be.
Languages cannot, as a rule, call one another's functions directly, but almost all of them can call functions that follow the conventions of C.
zettel therefore offers a small set of such functions, so that other languages can use the same code as the zettel program without rewriting it.

Three terms are needed.
A *library* is compiled code that a program uses but does not start on its own.
A *header* (`zettel.h`) is the text file that tells a C compiler which functions the library offers.
The *ABI* (application binary interface) is the agreement, between program and library, on the names of these functions and on how their data are laid out in memory.

The interface has seven functions:

| Function | What it does |
|---|---|
| `zettelAbiVersion` | gives the version of the ABI |
| `zettelParse` | reads a bibliography and returns it as JSON, a text format that most languages can read |
| `zettelRender` | writes a JSON bibliography as BibTeX, JSON, JSON Lines, or YAML |
| `zettelExecute` | does any other operation, described by a request written in JSON |
| `zettelBuildDoiRequest` | says which web request gets the record of a DOI |
| `zettelParseDoiResponse` | reads the answer to that request and returns the entry as JSON |
| `zettelResultFree` | releases the memory of a result |

The header, `crates/zettel-ffi/include/zettel.h`, states the exact rules for each.
The library reads no file and uses no network: you hand it text, and it hands text back.

## A complete example

The program below reads a `.bib` file and prints it as JSON.
Save it as `bibjson.c`.

```c
/* bibjson.c: print a .bib file as JSON, using the zettel library. */
#include <stdio.h>
#include <stdlib.h>

#include "zettel.h"

/* Reads a whole file into memory and stores its size in *length. */
static uint8_t *readFile(const char *path, size_t *length) {
	FILE *file = fopen(path, "rb");
	if (file == NULL || fseek(file, 0, SEEK_END) != 0) {
		return NULL;
	}
	long size = ftell(file);
	rewind(file);
	uint8_t *bytes = size < 0 ? NULL : malloc((size_t)size + 1);
	if (bytes != NULL) {
		*length = fread(bytes, 1, (size_t)size, file);
	}
	fclose(file);
	return bytes;
}

int main(int argc, char **argv) {
	if (zettelAbiVersion() != zettelAbiVersionNumber) {
		fprintf(stderr, "the header and the library do not match\n");
		return 1;
	}
	size_t length = 0;
	uint8_t *input = argc == 2 ? readFile(argv[1], &length) : NULL;
	if (input == NULL) {
		fprintf(stderr, "usage: bibjson FILE.bib (the file must be readable)\n");
		return 1;
	}

	ZettelResult result = zettelParse(input, length, "bibtex");
	free(input);

	/* The buffers do not end in a zero byte: write exactly `length` bytes. */
	fwrite(result.output.data, 1, result.output.length, stdout);
	putchar('\n');
	fflush(stdout);
	fwrite(result.diagnostics.data, 1, result.diagnostics.length, stderr);
	fputc('\n', stderr);

	int status = result.status;
	zettelResultFree(result);
	return status;
}
```

## Build and run it

You need the source code of zettel, the Rust tools described in [installing zettel](../start/install.md) (`cargo` is the one that builds), and a C compiler (`cc`).
These commands were tried on macOS only.
Linux should work in a similar way, but the commands have not been tried there, nor on Windows.

Run them in the folder that holds `bibjson.c`, with the first line changed to point to the source code of zettel:

```sh
ZETTEL="$HOME/path/to/zettel"
cargo build --release -p zettel-ffi --manifest-path "$ZETTEL/Cargo.toml"
cc -std=c11 -Wall -Wextra -I "$ZETTEL/crates/zettel-ffi/include" bibjson.c \
	-L "$ZETTEL/target/release" -lzettel \
	-Wl,-rpath,"$ZETTEL/target/release" -o bibjson
```

The second line builds the library, `libzettel.dylib` on macOS, in `target/release`.
In the third, `-I` says where the header is, `-L` and `-lzettel` say where the library is and what it is called, and `-rpath` records where to look for it when the program starts.

Take a file `one.bib` with a single entry:

```bibtex
@article{einstein1905a,
  author  = {Einstein, A.},
  title   = {Zur Elektrodynamik bewegter K\"orper},
  doi     = {10.1002/andp.19053221004},
  journal = {Annalen der Physik},
  year    = {1905}
}
```

Running `./bibjson one.bib` prints:

```text
{
	"schemaVersion": 1,
	"entries": [
		{
			"key": "einstein1905a",
			"type": "article",
			"fields": {
				"author": [
					{
						"family": "Einstein",
						"given": "A."
					}
				],
				"title": "Zur Elektrodynamik bewegter Körper",
				...
			}
		}
	]
}

[]
```

The final `[]` is the list of messages about the file: here there is nothing to say.
For a file in which a comma is missing after the title, the program prints no bibliography, but this list:

```text
[{"code":"bibtex.syntax","location":{"column":3,"line":3,"offset":28},"message":"expected `,` or the end of the entry","severity":"error"}]
```

## Reading a result

Every function that does some work returns a `ZettelResult` with three parts: a number (`status`), the answer (`output`), and the list of messages (`diagnostics`).

| `status` | Name in `zettel.h` | Meaning |
|---|---|---|
| 0 | `zettelSuccess` | there is an answer |
| 1 | `zettelInvalidData` | the input is invalid, or the operation fails on it |
| 2 | `zettelUsage` | an argument or the request is wrong |
| 3 | `zettelBlocked` | writing would lose information |
| 4 | `zettelIo` | a DOI provider did not give the record |
| 5 | `zettelInternal` | the library itself failed |

Three rules prevent most mistakes.

- Pass every result to `zettelResultFree` exactly once, whatever its status, and copy what you need before you do.
- The two texts do not end in a zero byte, so functions such as `strlen` or `printf("%s", ...)` must not be applied to them directly.
- Status 0 does not mean that the bibliography is free of problems. Read the messages. A `validate` request, in particular, can return 0 for an invalid bibliography (a repeated key, say), with the verdict `"valid":false` in its answer; input that cannot be read at all, as with a missing comma, still gives 1.

## Sorting, searching, merging, and the rest

`zettelParse` and `zettelRender` use the strictest settings.
The one choice is the last argument of `zettelRender`: `zettelTexAccentsAuto`, `zettelTexAccentsAlways` (`{\'a}`), or `zettelTexAccentsNever` (`á`).
Everything else goes through `zettelExecute`, which takes one request written in JSON.
This request sorts two entries by year:

```json
{
	"protocolVersion": 1,
	"operation": "sort",
	"options": {"by": ["year"]},
	"inputs": [{"format": "bibtex", "data": "@misc{b, year = 1926}\n@misc{a, year = 1905}"}]
}
```

To try it, add `#include <string.h>` to the program and replace the call to `zettelParse` with these lines:

```c
	const char request[] = "{\"protocolVersion\": 1, \"operation\": \"sort\","
	                       " \"options\": {\"by\": [\"year\"]},"
	                       " \"inputs\": [{\"format\": \"bibtex\","
	                       " \"data\": \"@misc{b, year = 1926}\\n@misc{a, year = 1905}\"}]}";
	ZettelResult result = zettelExecute((const uint8_t *)request, strlen(request));
```

The program still wants a file name, which it no longer uses.
The answer is one line:

```text
{"protocolVersion":1,"output":"@misc{a,\n\tyear = {1905}\n}\n\n@misc{b,\n\tyear = {1926}\n}\n","diagnostics":[]}
```

The sorted bibliography is the text in `output`.
In a real program, build the request with a JSON library rather than by joining strings, because quotes, backslashes, and line breaks in a `.bib` file must be escaped.

The operations and their options are listed at the top of `crates/zettel-core/src/operations/execute.rs`, which `cargo doc` also shows as the page `operations::execute`.

## Looking up a DOI

A DOI is the permanent identifier of a publication, and two services, Crossref and DataCite, can describe the publication that it names.
Since the library uses no network, a lookup takes three steps, of which the second is yours:

1. Give `zettelBuildDoiRequest` a request such as `{"provider": "crossref", "doi": "10.1002/andp.19053221004"}`. The answer holds the address (`url`) and the headers of a web request.
2. Send it (a `GET` request) with whatever your language offers.
3. Give `zettelParseDoiResponse` the same request, the HTTP status of the answer, and its body. The answer is a JSON bibliography with one entry.

`zettel.h` states which members the request may have and which status each kind of failure gives.
If you give a Crossref Plus token, it appears among the headers: do not print them, and do not let them follow a redirect to another server.

## Other languages

Most languages can load a C library; the feature is often called a *foreign function interface*.
Only C has been tried with zettel, but any language has to do the same four things as the program above:

1. Describe `ZettelBuffer` and `ZettelResult` exactly as `zettel.h` does.
2. Compare `zettelAbiVersion()` with the number in the header.
3. Pass the input as a pointer to bytes and their number, and keep it unchanged during the call.
4. Copy the answer and the messages, then call `zettelResultFree` once.

If this is more than you need, your program can instead run the zettel program and read what it prints.
That requires no C at all; `--diagnostics json` makes the messages readable by a program, and [every command and option](../reference/commands.md) lists the rest.

## If something goes wrong

| What you see | Likely cause and remedy |
|---|---|
| `fatal error: 'zettel.h' file not found` | The path after `-I` is wrong. Check `ZETTEL`. |
| `library 'zettel' not found` | The library was not built, or the path after `-L` is wrong. Run the `cargo build` line again. |
| `Library not loaded`, from `dyld`, when the program starts | The library has been moved or deleted. On macOS, the program records the full path of the library inside the `target` folder, so `cargo clean`, or moving the source folder, breaks it. Build the library and the program again. |
| `the header and the library do not match` | `zettel.h` and the library come from different versions of the source. Build both from the same one. |

The next chapter is [using zettel as a Rust library](rust.md).
