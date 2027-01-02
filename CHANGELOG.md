# Changelog


---
## 0.1.5 - 2027-01-02

### Renaming and removing entries

- New commands `zettel rename FILE.bib OLD NEW` and `zettel remove FILE.bib KEY...`. They show the change, and make it with `--in-place`, leaving the rest of the file as it is.
- `rename` also rewrites the `crossref` and `xdata` fields that name the entry. `remove` refuses an entry that others refer to, unless `--force` is given.
- `zettel-core`: new `operations::rename::planRename` and `operations::remove::planRemoval`.

### Adding publications

- New command `zettel add FILE.bib IDENTIFIER`, which adds a publication to a BibTeX library or completes its entry. It shows the changes, and makes them with `--in-place`. An entry with the same identifier keeps its key and its values, unless `--replace-field` names them; a doubtful match waits for `--key` or `--new`. `--json` prints the plan.
- `add` takes DOIs (Crossref and DataCite), arXiv identifiers, and bibcodes through SciX (the successor of ADS), bare or as web addresses. SciX needs a token, in `SCIX_TOKEN`.
- `zettel-core`: new `WorkId`, `Entry::getWorkIds`, and `operations::add::planAddition`, which plans the changes without network or files.
- `zettel-providers`: new `Source`, `LookupOptions`, `Record`, `LookupError`, `buildLookup`, `parseLookup`, and `lookup`. `Provider` and `fetch` are unchanged.

### C library

- On macOS, every build of `libzettel.dylib` has the install name `@rpath/libzettel.dylib`, without setting `RUSTFLAGS`. A program linked to a local build now needs an `-rpath`, as in the documentation.


---
## 0.1.4 - 2027-01-01

### Accents in BibTeX output

- BibTeX output writes accented letters as TeX commands (`{\'a}`, `{\c{c}}`) by default, so JSON, YAML, and fetched entries give TeX. A BibTeX input that types such letters keeps them in UTF-8.
- `texAccents` is now optional: in `RenderOptions` and `WriteOptions` it is an `Option<bool>`, where absent means the rule above, and `false` forces UTF-8.
- New `--utf8` option, which keeps letters as they are; `--tex-accents` forces the commands.
- New `Bibliography::isUtf8Source`.
- C ABI: `zettelRender` takes a fourth argument, `texAccents`, one of `zettelTexAccentsAuto`, `zettelTexAccentsAlways`, and `zettelTexAccentsNever`. The ABI version stays 1.


### BibTeX reading

- A braced accent or letter command loses its braces (`{\O}stg{\aa}rd` gives `Østgård`, where it gave `{Ø}stgård`), since BibTeX does not protect the case of such a group. Double braces keep the protection.
- `\ensuremath{X}` outside mathematics is read as `$X$`; inside mathematics the command is dropped.
- `collaboration` and `collaborationauthor` are lists of literal names, split at `and` and at commas; they never hold persons. `LIGO Scientific, Virgo` was read as family and given name, and long lists failed with `name.tooManyCommas`.
- Fixed: accents followed by a space (`\v s`, `\c C`), stacked accents, and more letter and text-symbol commands (`\dj`, `\th`, `\oe`, `\textendash`, and others) are decoded.
- Fixed: a tie next to a comma or at the end of a name (`Muñoz,~José`) became a space inside the name, which could then not be written to BibTeX.
- Fixed: a typed dotless letter takes an accent (`\'ı` gives `í`).
- Fixed: names with TeX spaces (`Garc\'\i a`), `\~`, ties, or unbraced accents are split correctly.

### BibTeX writing

- With `--tex-accents`, every accented letter is written as a BibTeX special character (`{\'E}`), and protective braces are doubled (`{{\"O}}`).
- A multi-word family name starting with an accented capital is braced so that BibTeX does not take the first word as a particle.
- Fixed: with `--tex-accents`, an accented letter after a line break `\\` was written without braces, so that BibTeX could change its case.
- Fixed: with `--tex-accents`, an accent command before an accented letter (`\'é`) was written as `\'\'e`, which does not compile; the letter now stays as typed.
- Fixed: without `--tex-accents`, the double braces around an accented letter in a name were lost (`{{\'I}}nes`).
- Fixed: family names containing a particle (`de Gouvêa`), and lossy writing with unbalanced braces, were refused.

### TeX conversion

- **Breaking:** `encodeTex` writes protective braces around one accented letter as `{{\"O}}`.
- `decodeTex` reads the new letters, symbols, and accent forms.


---
## 0.1.3 - 2026-12-31

### Releases

- Releases also carry the C library for macOS (arm64) and for Windows (arm64).
- Better support for Zettel.jl


---
## 0.1.2 - 2026-12-31

- Fixed: the repository could not be checked out on Windows, where `aux.rs` is a reserved file name; both files are now `auxFile.rs`.

### Names of collaborations

- A name without a comma that is recognised as a collaboration is read as a literal name in every field, where it was read as a person (`CMS Collaboration` gave the family name `Collaboration` and the given name `CMS`). It is recognised if it has the word "collaboration" or "consortium" (or a plural), if it ends in "team", "experiment", "project", or "group" after another word, or if the whole of it (ignoring case, hyphens, and a leading "The") is a known collaboration. Bare `Pierre Auger` stays a person, and names with a comma are unchanged.
- Collaborations that share a plural noun are split: `the ATLAS, CMS, and LHCb Collaborations` gives `ATLAS Collaboration`, `CMS Collaboration`, and `LHCb Collaboration` (and the same for `Consortia`). A preceding name takes the noun only if it is recognisably a collaboration, so persons and braced names are unchanged.
- Collaborations separated by commas, such as `The LIGO Scientific Collaboration, the Virgo Collaboration, and the KAGRA Collaboration`, are read as one name each; they were read as a person (`Family, Given`), or refused for too many commas. Every piece must name a collaboration.
- Where two or more collaborations follow one another, each loses a leading "the", "for the", or "on behalf of"; a single one, and names in braces, stay as written. Capitals are kept.
- BibTeX output braces such names. The `zetteljl2` profile writes them without braces, except where reading them back would change them. `name.ambiguous` is no longer reported for them.
- Generated keys of an entry whose first author is such a name use the collaboration token (`cms`), also where the name is in braces (which gave `cmscollaboration`).
- The key token of a collaboration ignores a leading "the", "for the", or "on behalf of (the)": `The Pierre Auger Collaboration` gives `auger`, where it gave `pa`.
- A person whose family name alone would be read as a collaboration is written to BibTeX without loss, with an empty given name.
- The list of known collaborations was extended with names of high-energy and astroparticle physics, such as `IceCube`, `H.E.S.S.`, `KM3NeT`, `Hyper-Kamiokande`, and `Daya Bay`.
- A plus sign is read as "plus" in collaboration key tokens: `MINOS Collaboration` gives `minos`, where it gave `minosplus`.
- A provider name that is kept whole is reported as `provider.literalName`, not `provider.parsedName`.

### C interface

- Added `zettelBuildDoiRequest` and `zettelParseDoiResponse`, which give the web request for the record of a DOI (Crossref or DataCite) and read the answer. The library still uses no network: the caller sends the request. The ABI version stays 1.
- The status `zettelIo`, so far reserved, is returned by `zettelParseDoiResponse` for an HTTP status other than 200.

### Releases

- Each release now carries the C library prebuilt for Linux (x86-64 and ARM64) and for Windows (x86-64), with the header, the licence, and a `SHA256SUMS` file.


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