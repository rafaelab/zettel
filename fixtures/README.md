# Fixtures

Language-neutral cases copied from `../Zettel.jl` (Zettel.jl 2.6.7, branch `v3`, the version in `docs/design/inventory.md`). Nothing in `../Zettel.jl` was changed. Expected values were copied from the Julia assertions, not computed by any tool. Each value was checked to occur in the source line it cites. No Julia or Rust is needed to read or use these files.

Two conventions apply to every file here:

- Leading indentation of multi-line BibTeX in the Julia test strings is normalised to tabs. The BibTeX content is unchanged.
- Julia string escapes are resolved in the copied values (`\\` becomes `\`, `\"` becomes `"`, `\$` becomes `$`). BibTeX and TeX inputs are written as they appear in the file.

## Layout

| Path | Content |
|---|---|
| `manifest.json` | Index of the 28 conversion cases and of the 6 example data files. Each case gives its source file, the line of its testset, status, operations and paths. |
| `cases/<id>/input.*` | Input file(s) of a conversion case. Extra inputs (`library.json`, `paper.aux`) sit beside them. |
| `cases/<id>/expected.json` | `checks`: one object per source assertion, with `source` = the line of that assertion in its Julia file. |
| `tables/*.json` | One row per single assertion: TeX decode, encode, round-trip, citation keys, name lists, entry field order. Each row has `source.file` and `source.line`. |
| `data/` | Copies of the example files in `examples/data/` (no PDF). |

## Check operations (`expected.json`)

`step` is 1-based and defaults to the last operation. `derived: input` means the value is read from the input text because the source asserts it through a comparison with another parser (Pybtex) or an input string. Check operations:

| Operation | Meaning |
|---|---|
| `keyPresent` | a record with this key exists |
| `recordKeys` | ordered list of keys |
| `recordCount / countAtLeast` | number of records (exact or minimum) |
| `entryKey / entryType` | key or type of the entry returned by a single-entry reader |
| `fieldEquals` | field value; a string, or a list for name fields |
| `fieldJoinedEquals` | field names joined with `separator`, as `getAuthors` does |
| `fieldContains / fieldCount / fieldNonEmpty` | substring of a field; length of a name list; non-empty |
| `listItemContains / listItemContainsAny` | some name in a name list contains the value (or one of `values`) |
| `textContains / textContainsAny / textNotContains` | substring tests on the raw output text |
| `textNoBareAmpersand` | no `&` that is not preceded by a backslash |
| `exists` | the output file exists |
| `error` | the operation throws the named error |

## Status values

| Status | Meaning |
|---|---|
| `copied` | Copied from a source assertion. The source suite passes (inventory section 0). |
| `review` | Copied, but the assertion is weak or ambiguous. The note says why. |
| `suspected-bug` | **Not copied as correct.** `expectedFieldOrder` is null; the source assertion is kept in `sourceAssertion` for traceability. |
| `copied-data` | Expectation taken from an example data file, not from an assertion. |

## Suspected bugs and review items

| ID | Source | Status | Why |
|---|---|---|---|
| entry-field-order-preferred-L108 | `test/entry.jl:108` | suspected-bug | Asserts that `preferredOrder` does not move `Year` or `AUTHOR`. This encodes case-sensitive field names (inventory section 3, item 7). Not copied as correct. |
| yaml-tex-escapes | `test/yaml.jl:77` | review | Accepts an unquoted `month: 01`. YAML 1.1 reads it as a number; model.md 4.4 requires the literal string. |
| json-author-names-accents (line 199) and names-multilang-L185 | `test/json.jl:199` | review | Accepts three spellings of one surname. The source does not fix the correct spelling (`\H{a}` has no precomposed letter). |
| json-to-bibtex-reencode-accents | `test/json.jl:163-165` | copied (weak) | Accepts alternatives (`\"u` or `\"U`, `\v{S}` or `\v{s}`). Kept, but the check is weak. |
| keys-kascade-token-6 | `test/keys.jl:24` | review | Expects the abbreviation `KG` to give the token of the full name. Confirm that aliasing is intended. |
| data: referencesRaw.bib | `examples/data/referencesRaw.bib` | review | `friedmann1922a` and `friedmann1922b` are a candidate duplicate pair (inventory section 4, bug 10). No verdict is recorded. |
| data: months | `examples/data/*` | review | `references.bib` and `references.yml` write `January`; `references.json` and `references_roundtrip.bib` write `01`. The inventory notes that these files are not equivalent. |
| data: pages | `examples/data/references.json` | note | Pages use an en dash (U+2013) where the BibTeX uses `--`. Do not treat this as a test failure without a decision. |
| escaping-doubly-escaped-ampersand | `test/escaping.jl:51` | copied | The source expects `\\&` to be repaired. This is the intended behaviour, so it is copied. |

Not encoded in the source tests, so not present here: inventory section 3 items 1-6, 8-10, 11-18 (and the smaller points). These need new expectations from the maintainer, not copies.

## Conversion cases

| ID | Source (file:line) | Status | Inputs | Operations |
|---|---|---|---|---|
| json-bib-roundtrip-doe2024 | test/json.jl:3 | copied | input | bibtex>json -> json>bibtex |
| json-record-format | test/json.jl:26 | copied | input | bibtex>json |
| json-read-zettel-library | test/json.jl:57 | copied | input | bibtex>json -> readLibrary(json) |
| json-tex-escapes | test/json.jl:74 | copied | input | bibtex>json |
| json-diacritic-families | test/json.jl:104 | copied | input | bibtex>json |
| json-to-bibtex-reencode-accents | test/json.jl:143 | copied | input | bibtex>json -> json>bibtex |
| json-author-names-accents | test/json.jl:177 | review | input | bibtex>json -> json>bibtex |
| json-surname-brace-groups | test/json.jl:210 | copied | input | bibtex>json |
| json-name-lists-single-entry | test/json.jl:235 | copied | input | readEntry(json) |
| json-ampersand-bib-json-bib | test/json.jl:262 | copied | input | bibtex>json -> json>bibtex |
| yaml-json-roundtrip | test/yaml.jl:3 | copied | input | bibtex>json -> json>yaml -> yaml>bibtex |
| yaml-library-read-write | test/yaml.jl:29 | copied | input | json>yaml -> readLibrary(yaml) |
| yaml-sample-fixture-references | test/yaml.jl:45 | copied | input | readLibrary(yaml) |
| yaml-tex-escapes | test/yaml.jl:56 | review | input | bibtex>yaml |
| yaml-diacritic-families | test/yaml.jl:85 | copied | input | bibtex>yaml |
| yaml-accents-roundtrip | test/yaml.jl:125 | copied | input | bibtex>yaml -> yaml>bibtex |
| roundtrip-json-library | test/roundtrip.jl:3 | copied | input | json>json |
| roundtrip-bibtex-article | test/roundtrip.jl:28 | copied | input | json>bibtex -> readLibrary(bibtex) |
| roundtrip-bibtex-normalisation | test/roundtrip.jl:52 | copied | input | readLibrary(bibtex) -> bibtex>bibtex |
| readout-single-entry-json | test/readout.jl:3 | copied | input | readEntry(json) |
| readout-multi-entry-json-error | test/readout.jl:3 | copied | input | readEntry(json) |
| readout-multi-entries-json | test/readout.jl:3 | copied | input | readEntries(json) |
| escaping-legacy-json-ampersand | test/escaping.jl:21 | copied | input | json>bibtex -> readLibrary(bibtex) |
| escaping-legacy-yaml-ampersand | test/escaping.jl:21 | copied | input | yaml>bibtex -> readLibrary(bibtex) |
| escaping-doubly-escaped-ampersand | test/escaping.jl:51 | copied | input | bibtex>bibtex |
| escaping-bbl-plain | test/escaping.jl:73 | copied | aux, library | bbl |
| escaping-bbl-full | test/escaping.jl:73 | copied | aux, library | bbl |
| aux-parse-bbl-keys | test/aux.jl:137 | copied | input | parseBblKeys |

## Table rows

Each row in these files has its own `source.file` and `source.line`. The table below gives the ranges and counts. Open the file to see the line of each row.

| File | Rows | Source | Lines | Status counts |
|---|---|---|---|---|
| `tables/tex-decode.json` | 176 | test/encoding.jl | 6-504 | copied 176 |
| `tables/tex-encode.json` | 115 | test/encoding.jl, test/escaping.jl | 4-422 | copied 115 |
| `tables/tex-roundtrip.json` | 101 | test/encoding.jl | 352-380 | copied 101 |
| `tables/keys.json` | 20 | test/keys.jl | 2-31 | copied 19, review 1 |
| `tables/names.json` | 6 | test/json.jl, examples/data/references.json | 31-217 | copied 3, copied-data 2, review 1 |
| `tables/entry.json` | 4 | test/entry.jl | 96-121 | copied 3, suspected-bug 1 |

The round-trip table covers the 101 samples of the list at `test/encoding.jl:350-381`; each row cites its list line, and the assertion is at line 383. The encode table includes 8 rows from `test/escaping.jl:4-15` (raw strings). One encode row (`A&A`, escaping.jl:7) is a double application, recorded with the single-application result as expected.

## Example data

| File | Note |
|---|---|
| `data/references.bib` | BibTeX. Four records. Months as words ('January'). Pages with '--'. Includes 'file' fields (file names only). |
| `data/referencesRaw.bib` | BibTeX. Five records. friedmann1922a and friedmann1922b are a candidate duplicate pair; no verdict is recorded (inventory section 4, bug 10). Review. |
| `data/references_roundtrip.bib` | BibTeX in the style written by Zettel.jl (braces, numeric months). Same records as references.bib without some fields. Note: 'month = {01}' here but 'January' in references.bib. |
| `data/references.json` | Legacy JSON (bare array of {key, type, fields}). Months numeric ('01'); pages use an en dash (U+2013). Used as legacy-shape input. |
| `data/references.yml` | Legacy YAML. Months as words ('January'), so it disagrees with references.json. Used by test/yaml.jl (Sample YAML fixture). |
| `data/sample.bbl` | Legacy .bbl output with three \bibitem keys (einstein1905a, friedmann1922a, ligo2017a). No test reads it; the keys are read from the file's \bibitem lines. |

`examples/data/einstein1905a.pdf` is not copied (binary; redistribution status not known).

## Coverage and gaps

Source assertions: `test/*.jl` holds 899 `@test` lines. These fixtures cover:

- all of `test/encoding.jl` (single-line decode and encode assertions, and the round-trip loop); `test/escaping.jl` (encode assertions and the three conversion testsets); `test/keys.jl`; `test/json.jl` (all 10 testsets); `test/yaml.jl` (all 6 testsets); `test/roundtrip.jl` (3 testsets); `test/readout.jl` (JSON only); `test/aux.jl` (BBL key parsing only); and 4 assertions of `test/entry.jl`.

Not converted yet:

- `test/crossref.jl` (provider payloads; the payloads are inline and small, but licence review was suggested in the inventory).
- `test/cli_*.jl` (black-box CLI cases: argv, stdin, files, exit status).
- `test/query.jl`, `test/library.jl`, `test/helpers.jl`, `test/entry.jl` other than field order and normalisation (accessors, set operations, duplicate detection at `test/entry.jl:209-324`, which needs a verdict review first).
- `test/aux.jl` apart from BBL key parsing (style selection, `.bbl` writing, `\nocite`, alpha labels).
- Readout through YAML and BibTeX (`test/readout.jl`), and the `test/roundtrip.jl` BibTeX round trip through YAML.
- Persons: no standalone parser tests exist in the source. The name cases in `tables/names.json` come from JSON and BibTeX assertions and from the example data.
- v1 schema (`schemaVersion`) outputs: none. The source has only legacy shapes, so no v1 expectation was invented.
- Inventory section 3 failures that no source test encodes (for example the URL and DOI rewriting of bug 3, the integer year of bug 13, `Barnes and Noble` of bug 2, unescaped `%`, `_`, `#` of bug 14). These need expectations agreed with the maintainer.
- Items in the inventory that depend on `pybtex`: the differential comparison suggested in section 5.2 is not a fixture.

## Regenerating

These files were produced by a one-off script outside the repository from the sources named above. Re-run it after a change in `../Zettel.jl/test` and review the diff. The script verifies that each value occurs in its cited line.
