# Inventory of Zettel.jl (milestone M0)

Inventory of `../Zettel.jl` (branch `v3`, version 2.6.7), as input to the design of the Rust product.
Paths below are relative to that repository unless stated otherwise.

## 0. Method and evidence marks

- **[R]** verified by running; **[S]** verified by reading the source only.
- Runs used a copy of the working tree in a temporary directory, Julia 1.13.6 (CI uses 1.12, `.github/workflows/ci.yml`), system Python with `pybtex` 0.25.1, and `JULIA_CONDAPKG_BACKEND=Null`. The repository's own `.CondaPkg` environment was not used.
- The existing test suite passes in that copy: 938 assertions, no failures **[R]**.
- Working tree: `src/conversions.jl` is deleted but not committed, and `.gitignore` has an uncommitted line adding `.codex`. Neither was touched. `HEAD:src/conversions.jl` holds six wrappers (`bibtexToJson`, `jsonToBibtex`, `bibtexToYaml`, `yamlToBibtex`, `yamlToJson`, `jsonToYaml`). `src/Zettel.jl` does not include the file, nothing references those names, and `CHANGELOG.md` (2.6.4) records the removal, so the deletion looks like completion of that change.
- The Python dependency is `pybtex` called directly through `pyimport` (`src/bibtex.jl:22`). Only reading BibTeX uses it; the BibTeX writer is native Julia (`src/entry.jl:549-562`). The `Pybtex.jl` package is imported (`src/Zettel.jl:10`), and the tests use it as an oracle (`test/json.jl`, `test/yaml.jl`); I found no `Pybtex.` call in `src/` **[S]**.

## 1. Public API (exported names)

| Area | Names | Source |
|---|---|---|
| Formats | `BibliographyFormat`, `BibtexFormat`, `JsonFormat`, `YamlFormat`, `bibliographyFormat`, `identifyBibliographyFormat`, `parseBibliographyFormat`, `formatDisplayName` | `src/formats.jl:1-156` |
| Entry | `ZettelEntry`, `entryToDict`, `entryToString`, `entryFromString`, `orderFields!`, `fixJournalAbbreviations!`, `fixMonth!`, `hasField`, `getKey`, `getType`, `getAllFields`, `getField`, `getAuthors`, `getTitle`, `getBookTitle`/`getBooktitle`, `getYear`, `getJournal`, `getDOI`/`getDoi`, `getURL`/`getUrl`, `getVolume`, `getNumber`, `getPages`, `getAbstract`, `getPublisher`, `getISBN`/`getIsbn` | `src/entry.jl:1-573` |
| `Base` methods on entries | `intersect`, `union`, `show` | `src/entry.jl:207-260` |
| Library | `ZettelLibrary`, `loadLibrary`, `saveLibrary`; `length`, `keys`, `values`, `getindex`, `haskey`, `push!` (overwrites), `pop!`, `iterate`, `show`, `sort`, `sort!` (by key only) | `src/library.jl` |
| Format I/O | `readEntry`, `readEntries`, `readBibliography`, `writeBibliography`, `convertBibliography`, and `read{Bibtex,Json,Yaml}{File,String,Entry,Library}`, `write{Bibtex,Json,Yaml}Library` | `src/formatIO.jl`, `src/bibtex.jl`, `src/json.jl`, `src/yaml.jl` |
| TeX | `decodeTex`, `encodeTex` | `src/encoding.jl:439-541` |
| Names | `PersonName`, `personRoles` (the parsing functions are not exported) | `src/person.jl` |
| Query | `findByKey`, `findEntryByKey`, `searchEntries`, `filterByField` | `src/query.jl` |
| Duplicates | `SimilarityConfig`, `similarityScores`, `totalSimilarityScore`, `similarityReport`, `verySimilarEntry`, `findVerySimilarEntry` | `src/duplicates.jl` |
| LaTeX | `AuxData`, `parseAuxFile`, `writeBblFromAux`, `parseBblKeys`, `writeBibFromBbl` | `src/texAux.jl` |
| DOI | `DoiSource`, `CrossRefSource`, `DataCiteSource`, `doiSources`, `fetchFromDoiSource`, `fetchFromCrossref`, `fetchFromDataCite`, `fetchCrossrefJson`, `saveCrossrefJson`, `crossrefJsonToZettelJson` | `src/dataSources.jl:1-12` |
| Helpers | `getFileExtension`, `nonEmptyString`, `stripOuterBraces`, `encodeUriComponent`, `isAsciiUnreserved`, `entryKeyFromNameAndYear`, `getString`, `splitGivenName` | `src/helpers.jl` |
| CLI | `zettelCLI` | `src/cli/dispatch.jl:17` |

Not exported, but behaviour users rely on: key generation (`src/keys.jl`), library mutation (`src/cli/libraryMutation.jl`), rendering (`src/cli/render.jl`), and style registration (`src/texAux.jl:63`).

## 2. Behaviour a port has to reproduce (or deliberately change)

### 2.1 Data model and load-time normalisation

- An entry is `(key, entryType, ordered map String -> String)` (`src/entry.jl:93-103`). Name lists are one string joined by ` and `.
- The constructor always expands journal macros, converts month names to numbers, and reorders fields. There is no way to obtain an un-normalised entry **[S]**.
- BibTeX reading applies, to every non-name field (including `url`, `doi`, `file`): removal of outer braces, `decodeTex`, trimming, and dropping of empty values (`src/bibtex.jl:38-43`). The entry type is lowercased; the field-name case is preserved (`src/bibtex.jl:53`) **[R]**.
- JSON and YAML reading apply neither `decodeTex` nor type lowercasing **[R]** for the type.
- Person fields for structured JSON and YAML: `author`, `editor`, `translator`, `collaboration`, `externalauthor`, `collaborationauthor` (`src/entry.jl:70-77`). `personRoles` lists only the first three (`src/person.jl:8`).

### 2.2 Field order (`src/entry.jl:35-66`, `324-355`)

`collaboration, collaborationauthor, author, externalauthor, onbehalf, editor, title, booktitle, journal, publisher, year, month, volume, edition, number, pages, eid, doi, adsurl, url, isbn, archivePrefix, primaryClass, eprint, keywords, type, file, groups, note, abstract`; matching ignores case; other fields follow in their input order. `pybtex` returns persons separately from fields, so after BibTeX reading unknown person roles move.

### 2.3 Journal abbreviations and months (`src/common.jl:10-89`, `src/entry.jl:277-305`)

- Exact-match table of AASTeX/ADS macros (`\apj`, `\prd`, `\jcap`, ...), applied to the stripped value of the field spelled exactly `journal`. It *expands* macros, despite the function name. There is no reverse direction.
- Full and three-letter English month names map to `"01"`-`"12"`, ignoring case. `sept` is absent. Non-matching values are kept: `month = sep # "~1"` stays `September~1` **[R]** (`pybtex` expands `sep` first).

### 2.4 TeX to Unicode and back (`src/encoding.jl`)

- Decoding order (`:439-509`): `\ensuremath{X}` to `$X$` (`:138-372`); `\&` to `&`; collapse of braced accent groups; no-argument letters (`\ss \i \j \ae \AE \o \O \aa \AA \l \L`); table replacements including `---`, `--`, `` `` ``, `''`; accents `' ` ^ " ~ = .` and `u v H c k r d b` composed by NFC when the result is one code point; removal of braces around a single non-ASCII character.
- Encoding (`:517-541`): table, then `&` to `\&` (idempotent for an odd number of preceding backslashes), then NFD accent fallback; everything else passes unchanged.
- Journal macros and unknown commands (`\textit`, `\alpha`, `{\relax Ch}`, `\_`, `\%`) are left alone **[R]**.

### 2.5 Person names (`src/person.jl`)

- `splitBibtexNames` (`:36-73`) splits on the literal ` and ` at brace depth zero.
- `parseBibtexPerson` (`:83-111`) strips outer braces, then splits at the first comma, or else takes the last word as the surname. It never fills `suffix` and has no notion of "von" particles.
- On BibTeX input, `pybtex` first produces `von Last, Jr, First` (`:209-219`), so `Ludwig van Beethoven` becomes `van Beethoven, Ludwig` **[R]**. JSON and YAML input does not pass through this.

### 2.6 Citation keys (`src/keys.jl`)

- Pattern `^[a-z]+[0-9]{4}[a-z]$` (`:7`); suffixes `a`-`z`, error when exhausted (`:179-187`); a four-digit year is required (`:76-83`).
- Author token: first surname, NFD, diacritics removed, lowercase, non `[a-z]` dropped, fallback `entry` (`:59-111`).
- Collaboration token: table of known names, else remove generic words, one word gives that word, several give initials (`:126-167`). It takes precedence over the author unless `onbehalf` is truthy (`:257-266`, `:379-382`).
- `libupdate` precedence (`src/cli/commands.jl:411-465`): `--forceKey`; `--key`; key taken from the `file` attachment name (`keys.jl:277-315`); collaboration (interactive prompt on a TTY, `src/cli/terminal.jl`); generated key.
- Forced keys reject whitespace and `{}(),"#%\=~` (`keys.jl:211-244`).
- DOI import uses different keys: `Surname` + year (`src/dataSources/crossref.jl:390-394`, `datacite.jl`, `helpers.jl:150`).

### 2.7 Duplicate detection and merging

- Weights: author 0.22, key 0.18, title 0.25, venue 0.20, volume and pages 0.15; normalised Levenshtein similarity; all thresholds 0.95 (`src/duplicates.jl:12-41`, `251-265`).
- An exact, non-empty year is mandatory. The default mode requires author, key, title, venue, *and* volume/pages scores to pass; `contingent = true` uses an ordered chain that skips missing components (`:475-575`).
- DOI, arXiv identifier, and ISBN are not used. `SimilarityConfig` accepts user functions as `fieldScorers` (`:101-116`).
- There is no general merge. What exists: `union`/`intersect` of two entries (right value wins in `union`), `push!` overwriting by key, silent last-wins when several libraries are loaded for `.aux` (`src/texAux.jl:360-369`), and the two insertion paths `paste` and `libupdate`. Only `libupdate` checks for duplicates, and it skips the insertion with a warning.
- Duplicate keys within one file are rejected for BibTeX (also keys differing only in case, and duplicate fields) **[R]**, and for JSON and YAML **[S]**. The `ZettelLibrary(vector)` constructor silently keeps the last (`src/library.jl:24-30`).

### 2.8 `.aux`, `.bbl`, and styles (`src/texAux.jl`)

- `.aux`: `\citation{a,b}` in first-seen order, `*` cites all, `\bibdata`, first `\bibstyle`, recursive `\@input` relative to the including file (`:104-172`).
- Libraries from `\bibdata`, trying `.json`, `.yaml`, `.yml`, `.bib` next to the `.aux` (`:279-321`); `-l` accepts repeats and comma lists.
- `.bbl`: `thebibliography` with one `\bibitem` per key, `Absent entry for X.` for missing ones, whole line passed through `encodeTex` (`:422-444`).
- Styles (`src/styles/*.jl`; order, label): `plain` (author, numeric), `alpha` and `abntex2-alpha` (author, alphabetic), `unsrt`, `ieeestr`, `jhep`, `revtex`, `abntex2-num` (citation, numeric), `full` (author, numeric, `key: value` dump). Apart from `full`, all share the same text formatter (`:671-887`), so style names differ only in ordering and labels; they do not reproduce the corresponding BibTeX styles.
- Alphabetic label: first three characters of the first surname plus two-digit year (`:589-633`). Sort key is the lowercased raw author string, year, title, key (`:540-548`).
- `.bbl` to `.bib`: `\bibitem` keys only; BibTeX masters are parsed only for the cited blocks (`:913-1044`).

### 2.9 DOI providers

- Crossref and DataCite only. Crossref reads `CROSSREF_MAILTO`, `CROSSREF_PLUS_API_TOKEN`, `CROSSREF_USER_AGENT`, and sends polite and Plus headers (`src/dataSources/crossref.jl:36-72`); DataCite reads `DATACITE_USER_AGENT`.
- Type maps: `crossref.jl:8-22`, `datacite.jl:7-19`. Unknown types give `misc`. Field mapping: `crossref.jl:382-460`, `datacite.jl:29-167`.
- Both take an injectable `fetcher` function, which the tests use to stay offline.

### 2.10 CLI (`src/cli/`, `cli/entrypoint.jl`)

| Command | Notes |
|---|---|
| `zettel IN OUT`, `zettel convert IN OUT [-f F] -t F` | progress messages go to stdout |
| `zettel doi DOI`, or `zettel 10.x/y` | `--source`, `-t` (default bib), `-o`, `-m`, `--plus-token`, `--forceKey` |
| `zettel --query KEY -l FILE` | compact text: title, `F. Surname` list or collaboration line, `In:`, venue, DOI, arXiv, key (`render.jl:32-228`) |
| `zettel bbl BBL IN OUT` | cited subset in citation order |
| `zettel paste [-t F] [-l LIB] [--forceKey K]` | BibTeX on stdin; creates the library if absent; generated keys; no duplicate check |
| `zettel libupdate -l LIB [--key K \| --forceKey K] [--fileDir D]` | backup `LIB.YYYYmmdd-HHMMSS.bak`, duplicate check, file lookup in `<libdir>/files[/<letter>]`, sorted rewrite |
| `zettel X.aux [-l F]... [-o F] [-s STYLE]` | fallback for any unrecognised first argument |

`-h`/`--help` anywhere prints usage (`dispatch.jl:18`). There are no documented exit codes: errors are uncaught exceptions. An unknown command is treated as an `.aux` path **[R]**. Formats come from extensions; `.jsonl` is treated as ordinary JSON (`formats.jl:80`). The JSON library path of `paste` edits text line by line and appends unsorted (`libraryMutation.jl:186-216`); other formats are re-sorted. `tools/extractEntry` (perl, jq, yq) accelerates single-key lookup and is unnecessary with a native parser. `cli/entrypoint.jl:36-150` shells out to `julia` for BibTeX work, and disappears with the port.

## 3. Suspected bugs

Do not freeze these into golden fixtures. All are **[R]** unless marked.

### Data loss or corruption

1. `libupdate` with a `file` field whose stem equals an existing key **overwrites that unrelated entry** (`commands.jl:438-444`, `476-491`). The backup is the only protection.
2. Institutional names containing `and` are destroyed on BibTeX reading: `{Barnes and Noble}` becomes `Noble, Barnes and`, which then splits as two authors. `{CMS Collaboration}` as an author becomes `Collaboration, CMS` (`person.jl:84-102`, `209-219`).
3. `--`, `''`, and ` `` ` are rewritten inside URLs and DOIs: `a--b''c` becomes `a–b”c`. In maths, `$f''$` becomes `$f”$`.
4. A JSON library not indented with tabs is corrupted by `paste`: a space-indented file becomes unparsable; a compact file is rejected (`libraryMutation.jl:107-216`).
5. Rewriting a `.bib` library (`paste`, `libupdate`) drops comments, `@string`, and `@preamble`, and replaces macro references by their values. Sorting by key can also place a `crossref` parent *before* its child, which classic BibTeX does not resolve.
6. Writes are not atomic (**[S]**, `json.jl:148-157`, `bibtex.jl:156`, `libraryMutation.jl:214`), `paste` makes no backup, and two `libupdate` runs within one second reuse the backup name (**[S]**, `commands.jl:486-488`).

### Incorrect results

7. Field names keep their source case while accessors lowercase the query. After `Title = {..}`, `getTitle` returns `""`; `getField(e, "archivePrefix")` is always empty when the field is stored in that spelling, so the arXiv prefix check in `--query` sees nothing. Journal and month normalisation also miss `Journal` and `Month`.
8. Hyphenated or punctuated entries of `knownCollabs` can never match, because the input is stripped of punctuation first (`keys.jl:136-149`): Muon g-2 gives `mg`, Super-Kamiokande `sk`, CHIME-FRB `cf`, ARGO-YBJ `ay`, JEM-EUSO `je`, Baikal-GVD `bg`.
9. Key tokens drop letters without NFD decomposition: `Ørsted` gives `rsted`, `Łukasiewicz` `ukasiewicz`, `Straße` `strae`. Non-Latin names give `entry`.
10. Identical entries without volume and pages are never reported as duplicates; identical entries with different key styles (ADS bibcode against `doe2020a`) and the same DOI are not reported either.
11. `\v s`, `\c c`, `\'{\i}`, and `{\'\i}` are not decoded.
12. `John Smith, Jr.` and `Smith, Jr., John` parse into wrong `PersonName` parts (the latter still round-trips as text).
13. Integer or null values in JSON and YAML (`year: 2020`) raise `MethodError` (`entry.jl:141-142`). This matters because the proposed contract uses an integer year.
14. `.bbl` and `.bib` output do not escape `%`, `_`, `#`: `50% of p_T` is written verbatim and breaks or truncates LaTeX. An unbalanced brace in a JSON value produces an unreadable `.bib`.
15. `--style auto` fails for any `.bib`-standard style that is not registered (e.g. `apsrev4-2`). The LaTeX standard name `ieeetr` is not registered, only `ieeestr` (also used as `ieeetr` in the docstring at `texAux.jl:188`) **[S]** for `ieeetr`.
16. `biblatex` files are silently ignored: a `.aux` with `\abx@aux@cite` yields an empty bibliography, and `\entry{..}` in a `.bbl` yields no keys.
17. Journal table (**[S]**): `\grl` and `\jgr` say "Geophysics Research" (the journals are *Geophysical Research ...*), `\physscr` says "Physics Scripta" (*Physica Scripta*), `\planss` omits "and" (*Planetary and Space Science*). Please confirm before changing.
18. Crossref institutional authors (`name`) are stored unbraced, so later parsing treats them as given name plus surname (**[S]**, `crossref.jl:502-528`, `person.jl:171-198`).

### Smaller points

- Outer braces cannot be represented: the value `{The CMB}` is written as `{{The CMB}}` and read back as `The CMB`, losing capitalisation protection.
- Characters without a mapping (`ș`, `γ`, `’`, `…`) are written as raw UTF-8 to BibTeX, contrary to the expectation that output is TeX-encoded; classic 8-bit BibTeX mishandles this when sorting and abbreviating.
- Text that is not BibTeX (`hello world`) parses as an empty library without error.
- Parser errors are replaced by a generic `ArgumentError` with no line or column (`bibtex.jl:23-27`).
- `crossrefAuthors` (`crossref.jl:86`) appears unused **[S]**.
- `examples/tex-aux_*.tex` refer to `data/sample.json` and `data/sample.yaml`, which do not exist **[S]**; the scripts pass `-l` explicitly.

## 4. Tests and fixtures

No test reads external data except `test/yaml.jl` (`examples/data/references.yml`); inputs are inline strings. Most assertions are Julia calls, often substring checks. Sharing them therefore means **extracting tables**, not copying files.

| Source | Language-neutral form | Comment |
|---|---|---|
| `test/encoding.jl` (325 assertions), `test/escaping.jl` | `(direction, input, expected)` table | best candidate; add the failures of §3 as expected-behaviour cases |
| Collaboration cases in `test/keys.jl`; key helpers | `(fields, existing keys) -> key` table | the hyphenated cases are missing |
| Duplicate cases in `test/entry.jl:209-324`; `referencesRaw.bib` (`friedmann1922a`/`b`) | entry pairs with expected verdict | verdicts need review (bug 10) |
| `test/json.jl`, `test/yaml.jl`, `test/roundtrip.jl`, `test/readout.jl`, round-trip part of `test/library.jl` | input file plus golden output per target format | replace the `pybtex` oracle by semantic JSON comparison |
| `test/aux.jl`, `sample.bbl` | `.aux` + library -> golden `.bbl`; `.bbl` + library -> golden subset | |
| `test/query.jl` (lookup, search), `test/cli_query.jl:83-101` | request and expected result, exact stdout | the venue cases already assert exact strings |
| `test/cli_{convert,paste,libupdate,forceKey,doi,query}.jl` | argv, stdin, initial files -> exit status, stdout, final files | black-box CLI suite |
| `test/crossref.jl` | recorded provider payload -> expected entry | the payloads are small and hand-written; real recorded ones would need a licence check |
| `test/entry.jl` accessors and set operations, `test/library.jl` collection protocol, `test/helpers.jl`, `test/cli_entrypoint.jl` | stay in Julia or are dropped | |

Shared seed data: `examples/data/references.{bib,json,yml}`, `referencesRaw.bib`, `sample.bbl`. These are *not* mutually equivalent (e.g. the YAML keeps `month: "January"`, JSON has `"01"`), so they cannot serve as conversion goldens unchanged. Leave `einstein1905a.pdf` out unless its redistribution status is known. The `data/` line in `.gitignore` also matches `examples/data/`, so new fixtures there would be ignored by default.

Missing coverage: `@string`, `#`, `@preamble`, `@comment`, `crossref`, parentheses, duplicate keys and fields, mixed-case field names, particles and suffixes, institutional names with `and`, partial dates, malformed input, large libraries, non-tab JSON.

## 5. Gaps relative to the `.codex` plan

### 5.1 Existing features the plan omits or postpones

| Feature | Plan | Recommendation |
|---|---|---|
| `.aux` to `.bbl`, styles, `.bbl` to `.bib` | only "cited-entry extraction", "later" (`rust.md` §5); in no milestone and no ABI operation | a core module (`latex`) with its own milestone at or before the CLI release; parsing takes bytes or a file-resolver, so that `\@input` works without hard-wired paths |
| Crossref and DataCite | M13, *after* the first complete Julia release | otherwise M12 is a regression. Split into pure functions (build request; parse response) in the core, with HTTP in the CLI behind a feature flag |
| `paste`, `libupdate`, `--query`, shorthand forms | not in the CLI list | decide which names stay compatible |
| TeX to Unicode and journal expansion | "Later consider" (`rust.md` §5) | required in M3/M4: every BibTeX conversion depends on it |
| Field order, month handling, key generation rules, collaboration and `onbehalf` | field order only as a writer option; the rest absent | specify in the contract as data tables shared by both repositories |
| `file` field, attachment lookup, backups, TTY prompts | absent | backups and atomic writes belong in the CLI or a file-handling crate; prompts in the CLI only |

### 5.2 Choices that look debatable

1. **The interchange schema breaks existing libraries.** Current JSON and YAML are a top-level list of `{key, type, fields}` with names as strings (`entry.jl:166-194`). The contract proposes `{schemaVersion, entries}`, person objects, and numeric years. Current code rejects the wrapper **[R]**. A legacy reader (and perhaps writer) is needed from M2, and users' JSON and YAML files should be treated as primary data, not only as interchange.
2. **Preservation against normalisation.** Today every load normalises. The plan asks for preservation and for rejecting lossy conversions by default. These need an explicit split: a source-preserving BibTeX document (syntax tree with spans, used for in-place library edits, which would cure bug 5) and a semantic record, with normalisation as a named operation. This is the most expensive choice to reverse.
3. **`pybtex` compatibility is implicit.** Name splitting, duplicate rejection, macro expansion, whitespace collapsing, and the separation of persons from fields all come from `pybtex`. The Rust parser inherits none of this; a differential test against `pybtex` over real libraries is advisable.
4. **Julia API items that cannot cross a JSON ABI**: injectable `fetcher`, `fieldScorers` closures, `preferredOrder` (possible as data), and IO-stream arguments of `zettelCLI`. Each needs a replacement or removal, stated as breaking.
5. **The Julia plan renames the API** (`ZettelEntry` to `Entry`, `loadLibrary` to `readBibliography`, and so on; `julia.md` §1, §4). This is a major version, and needs either deprecation aliases or a migration note.
6. **ABI surface.** `.aux` processing and provider parsing take several files or foreign payloads, which do not fit `zettel_parse`/`zettel_render`; define them as `zettel_execute` operations, with file contents passed in the request.
7. **Unicode tables** (NFC/NFD, combining classes) require a crate; key generation also needs an explicit transliteration table for `ø`, `ł`, `ß`, and similar. This is a dependency to approve.
8. **`biblatex`/`biber`** is not mentioned anywhere. Decide whether it is out of scope, and if so report it as an error rather than producing an empty result.

### 5.3 Questions for the maintainer

- Which of the behaviours in §3 are intended?
- Must `.bbl` output stay as it is, or may it change (real style emulation is a much larger task)?
- Must generated keys be bit-for-bit compatible with existing libraries, including the collaboration tokens of bug 8?
- Should JSON and YAML store Unicode with TeX maths, as now, or preserve the source TeX?
