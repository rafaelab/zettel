# Changelog

## [current]

### Project

- The package is called `zettel`, in lower case, also in the `User-Agent` of DOI requests.
- Added GitHub workflows: CI on Ubuntu and macOS, a documentation build, and a release for each new version in `Cargo.toml`.

### Documentation

- Added a guide to every command of `zettel` (`docs/cli.md`, also `zettel_core::cli`).

### Fixes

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
