# Changelog


---
## 0.1.1 - 2026-12-31

### Documentation

- Update readme.
- The documentation is published to <https://rafaelab.github.io/zettel/> on each push to `main`.


---
## 0.1.0 - 2026-12-31

### Project

- The package is called `zettel`, in lower case, also in the `User-Agent` of DOI requests.
- Added GitHub workflows: CI on Ubuntu and macOS, a documentation build, and a release for each new version in `Cargo.toml`.

### Documentation

- Added a guide in book form (`docs/book`, built with mdBook): getting started, the main ideas, one chapter per task, a reference, and chapters for programmers.
- The book replaces `docs/cli.md` and the pages `zettel_core::cli` and `zettel_core::examples` of the Rust reference; the example `README.md` files are now short.
- Rewrote the text of `zettel --help` in plain language.

### Fixes

- **Breaking:** `.jsonl` is now JSON Lines, one entry per line (`--from jsonl`, `--to jsonl`); a `.jsonl` file holding one JSON document is still read.
- **Breaking:** the Rust enums `Format` and `FormatName` have a new variant, `Jsonl`; the C functions accept `"jsonl"`.
- YAML comments are reported (`yaml.lossComment`), and `--in-place` refuses to delete them.
- `convert --permissive --in-place` no longer deletes a repeated BibTeX field; it refuses (`--allow-loss model.duplicateField` accepts it).
- **Breaking:** `--in-place` refuses to delete the text between entries (`--allow-loss bibtex.lossFreeText` accepts it).
- `validate` reports a file of which something was skipped as invalid.
- `merge --policy combine` refuses entries that are plainly different works.
- `fetch -o -`, and an output name with an unknown extension, give BibTeX.
- On a terminal, an empty line separates diagnostics from the result.
- **Breaking:** field names are stored and written in lower case, also when read from JSON or YAML.
- **Breaking:** `fetch` keeps every plain value of a record as a field named after it, in lower case, and no longer reports members that are not imported.

### Rust API

- **Breaking:** functions and methods now start with a verb (`Entry::key` is `getKey`, `Request::fromJson` is `parseJson`, `profileOf` is `detectProfile`, and so on). The C ABI is unchanged.

### Core

- Added the data model and the readers and writers for BibTeX, JSON (version 1 and Zettel.jl 2.x layouts) and YAML, with TeX to Unicode conversion and name parsing.
- Added validation, normalisation, sorting, searching, merging, deduplication, citation key generation, and `.aux` and `.bbl` processing.
- Key generation keeps a key that already has the right base and year, and never gives an entry the old key of another one (unlike Zettel.jl).
- Duplicate detection by metadata compares all the names, with their initials, so that different people with one surname are not merged.
- Key generation now takes linear time on deeply nested braces.

### Command line

- Added the `zettel` program. With `--permissive`, `--in-place` refuses to write over a file of which something was not read, unless `--allow-loss` accepts it. Replacing a file no longer exposes its contents in a temporary file with wider permissions.

### C ABI

- Added the five-function C ABI (`zettelAbiVersion`, `zettelParse`, `zettelRender`, `zettelExecute`, `zettelResultFree`) and its header `zettel.h`.

### DOI retrieval

- Added Crossref and DataCite request building and response parsing. TeX commands in provider text are reported (`provider.tex`). Crossref `article-number` is imported as `eid`.
- Added `zettel fetch`, which retrieves the entry of a DOI over HTTPS (Cargo feature `fetch`, on by default).



---
## 0.0.0 - 2026-12-30

Initial version