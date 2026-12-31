# Crate evaluation (M0)

Status: proposal for review. Nothing here is implemented.
Access date for every URL and figure below: **2026-12-30**.

## 1. Method and limits

- Versions, release dates, licences, minimum supported Rust versions (MSRV), and download counts come from the crates.io API (`https://crates.io/api/v1/crates/<name>`).
- Parser behaviour was judged by *reading* the published crate archives (`https://static.crates.io/crates/<name>/<name>-<version>.crate`). The files can be browsed at `https://docs.rs/crate/<name>/<version>/source/`.
- Repository activity comes from the GitHub API.
- **Nothing was compiled or run**, because no Rust toolchain is available. Every behavioural statement is a source reading to be confirmed by a test in M3 or M4. No benchmark was run.
- Transitive dependencies were not audited for licence, advisories, or MSRV. Run `cargo deny` once a lockfile exists.

## 2. Summary of recommendations

| Concern | Recommendation | Licence | Main alternative |
|---|---|---|---|
| BibTeX | Custom parser and writer in `zettel-core` | project (MIT) | `bibtex-parser` |
| JSON | `serde`, `serde_json` | MIT OR Apache-2.0 | none needed |
| JSON Schema | Hand-written schema; `jsonschema` as a dev-dependency | MIT | generate with `schemars` |
| YAML | `serde-saphyr`, isolated in one module | MIT OR Apache-2.0 | `yaml_serde` |
| CLI | `clap` (derive) | MIT OR Apache-2.0 | `lexopt` |
| HTTP (CLI only, feature `fetch`) | `ureq` 3 with rustls; approved 2026-12-31 | MIT OR Apache-2.0; `aws-lc-sys` and `webpki-roots` (CDLA-Permissive-2.0) come with it | none needed |
| Errors | `thiserror`; own `Diagnostic` type | MIT OR Apache-2.0 | `anyhow` in the CLI only |
| Diagnostic rendering | `annotate-snippets`, CLI only | MIT OR Apache-2.0 | `ariadne`, `miette` |
| Unicode | `unicode-normalization`, `caseless`, `any_ascii` | see section 8 | ICU4X |
| TeX | Own table-driven converter | project (MIT) | `techxt`, `untechxt` |
| C header | `cbindgen` as a tool, header committed | MPL-2.0 (tool) | hand-written header |

## 3. BibTeX

### 3.1 What the requirements imply

Lossless editing means that `write(parse(s)) == s` byte for byte, and that changing one field leaves all other bytes alone. This requires a source tree that keeps the text between blocks, `@string`, `@preamble`, `@comment`, the delimiter of every entry and value, the unexpanded parts of each `#` concatenation, field order, duplicate keys and fields, and a span for each of these. The semantic model is then a projection of that tree.

### 3.2 Candidates

| Crate | Version (date) | Licence | Downloads (total) | Last push |
|---|---|---|---|---|
| [`biblatex`](https://crates.io/crates/biblatex) | 0.12.0 (2026-06-05) | MIT OR Apache-2.0 | 7 318 578 | [2026-11-19](https://github.com/typst/biblatex) |
| [`serde_bibtex`](https://crates.io/crates/serde_bibtex) | 0.7.1 (2025-11-27) | MIT OR Apache-2.0 | 35 216 | [2026-09-20](https://github.com/autobib/serde_bibtex) |
| [`bibtex-parser`](https://crates.io/crates/bibtex-parser) | 0.4.0 (2026-05-17) | MIT OR Apache-2.0 | 1 495 | [2026-05-17](https://github.com/b-vitamins/citerra) |
| [`nom-bibtex`](https://crates.io/crates/nom-bibtex) | 0.6.0 (2025-12-22) | MIT | 204 211 | [2026-09-04](https://github.com/charlesvdv/nom-bibtex) |
| [`biblib`](https://crates.io/crates/biblib) | 0.10.0 (2026-10-11) | MIT OR Apache-2.0 | 579 614 | [2026-10-11](https://github.com/revidiumhq/biblib) |

**`biblatex`** is the best established. It has a low-level `RawBibliography` with spans and unresolved concatenations. From `src/raw.rs`, `src/lib.rs`, and `src/resolve.rs`:

- entries delimited by parentheses are rejected, while a `"` is accepted where a brace is expected;
- `@comment` stops at the first `}`, so nested braces are not honoured;
- `@preamble` accepts a single quoted string only (no braces, no `#`);
- `@comment` text and free text between entries are not stored;
- `@string` names are looked up case-sensitively, whereas BibTeX treats them as case-insensitive;
- the high-level `Bibliography` rejects duplicate keys, stores fields in a `BTreeMap` (order lost, a repeated field silently replaces the earlier one), and evaluates TeX during parsing;
- there is no source-preserving writer.

It is a good reference for BibLaTeX semantics (names, dates, cross-references), but not a basis for editing.

**`serde_bibtex`** is a careful Serde front end. It handles both delimiters and can return unexpanded macros and concatenations. However, its error type holds only an error code (`src/error.rs`), so there are no line or column diagnostics; its tokens do not record whether a value was braced, quoted, or numeric; and free text and comments are skipped. Its README warns that the API may change at every minor version. It is unsuitable as the source tree but useful as a differential-testing oracle.

**`bibtex-parser`** (repository name `citerra`) is the closest match. Its source provides byte, line, and column spans (columns counted in Unicode scalar values), both delimiters, value-delimiter kinds, recovery diagnostics, retained raw text, and a writer that patches edited fields; the library forbids `unsafe`. The reservations are its youth (repository created 2025-05), one author, very small adoption (1 star, 1 495 downloads), dependence on older major versions of `winnow` and `thiserror`, and a public API shaped partly by its Python bindings. Its handling of duplicate fields, malformed `@comment`, and deep nesting, and whether its preservation is exact, are **unverified**.

**`nom-bibtex`** stores expanded values in maps and discards delimiters and layout; it does not meet the preservation requirement.

**`biblib`** converts to a normalised citation record for deduplication; `@comment` and `@preamble` are skipped. It is lossy by design.

Also seen and excluded: [`bibtex`](https://crates.io/crates/bibtex) (last release 2017), [`bibparser`](https://crates.io/crates/bibparser) (2022), [`tree-sitter-bibtex`](https://crates.io/crates/tree-sitter-bibtex) (0.1.0, would add a C build), and [`hayagriva`](https://crates.io/crates/hayagriva) (citation formatting on top of `biblatex`). Found by search but **not evaluated**: `im-bibtex`, `bbt-bibtex-parser`, `grobid-bibtex`.

### 3.3 Performance

The only figures consulted are those in the `serde_bibtex` README (author's own, not reproduced): on a 2.64 MB file, `biblatex`'s raw parser runs at about 160 MB/s, `serde_bibtex` between 120 and 660 MB/s depending on the target type, and `nom-bibtex` at about 40 MB/s. At the 160 MB/s level, a library of 100 000 entries of roughly 500 B each (about 50 MB) would parse in about 0.3 s. Parsing speed is therefore unlikely to discriminate between sound designs; memory use of the source tree matters more and must be benchmarked.

### 3.4 Reuse or write

| | Reuse `bibtex-parser` | Custom parser |
|---|---|---|
| Time to first result | short | longer (lexer, parser, writer, tests) |
| Control of the source tree and diagnostics | theirs | ours |
| Stability of the model | depends on a young API | ours |
| Correctness burden | shared, but must still be tested | entirely ours |
| Gaps | patch upstream or wrap | fix directly |

**Recommendation: write a custom, lossless parser and writer.** The source tree is the most expensive choice to reverse, it defines what Zettel can promise about preservation, and no established crate provides it. BibTeX's grammar is small enough for this to be tractable. Suggested shape:

- a hand-written scanner, with no combinator dependency at first (`winnow` 1.x is the candidate if one is wanted);
- a flat list of source blocks that tile the input, each holding byte ranges; a generic lossless tree ([`rowan`](https://crates.io/crates/rowan) 0.17, [`cstree`](https://crates.io/crates/cstree) 0.15 with MSRV 1.95) seems unnecessary for so shallow a grammar;
- iterative brace matching and a bounded macro-expansion depth, with cycle detection;
- no TeX evaluation, Unicode normalisation, or macro expansion in the tree itself;
- `biblatex` and `serde_bibtex` as dev-dependencies for differential tests, plus fuzzing and a round-trip property test;
- a written dialect statement (BibTeX versus biber), since they differ on comments and on several edge cases.

If schedule dominates, the fallback is a time-boxed trial of `bibtex-parser` against the M3 fixtures, kept behind the internal interface so that it can be replaced.

## 4. JSON

[`serde`](https://crates.io/crates/serde) 1.0.230 and [`serde_json`](https://crates.io/crates/serde_json) 1.0.158 are the obvious choice. Points to settle in M2:

- Duplicate object keys must not be resolved silently. `serde_json::Value` and ordinary map targets keep one value; a custom visitor is needed. Confirm by test.
- Unknown fields need an ordered container (a `Vec` of pairs, or [`indexmap`](https://crates.io/crates/indexmap) 2.15), since output must be deterministic.
- Absent, `null`, and empty must map to distinct states.
- Line and column come from `serde_json::Error` for syntax errors; semantic errors after deserialisation have no span unless one is recorded.

For the schema, keep `schemas/zettel-v1.schema.json` hand-written and normative, and validate fixtures with [`jsonschema`](https://crates.io/crates/jsonschema) 0.68 (MIT, MSRV 1.85) in tests only. Generating it with [`schemars`](https://crates.io/crates/schemars) 1.2 would tie a versioned public contract to the layout of the Rust types.

## 5. YAML

`serde_yaml` is indeed unmaintained: the [repository](https://github.com/dtolnay/serde-yaml) is archived, the last release is `0.9.34+deprecated` (2024-03-25), and its README says so.

| Crate | Version (date) | MSRV | Backend | Assessment |
|---|---|---|---|---|
| [`serde-saphyr`](https://crates.io/crates/serde-saphyr) | 3.2.0 (2026-12-25) | 1.89 | `granit-parser`, Rust | rejects duplicate keys by default, resource budgets, spans, denies `unsafe` ([repository](https://github.com/bourumir-wyngs/serde-saphyr)) |
| [`yaml_serde`](https://crates.io/crates/yaml_serde) | 0.10.7 (2026-08-18) | 1.82 | [`libyaml-rs`](https://crates.io/crates/libyaml-rs) | fork maintained by the [YAML organisation](https://github.com/yaml/yaml-serde), API compatible with `serde_yaml` |
| [`serde_norway`](https://crates.io/crates/serde_norway) | 0.9.42 (2024-12-21) | 1.71.1 | `unsafe-libyaml-norway` | fork with no release for two years |
| [`serde_yaml_ng`](https://crates.io/crates/serde_yaml_ng) | 0.10.0 (2024-05-26) | 1.64 | not checked | no release since 2024 |
| [`serde_yml`](https://crates.io/crates/serde_yml) | 0.0.13 (2026-05-27) | 1.85 | — | **avoid**: self-declared deprecated; [RUSTSEC-2025-0068](https://rustsec.org/advisories/RUSTSEC-2025-0068.html) (and [0067](https://rustsec.org/advisories/RUSTSEC-2025-0067.html) for `libyml`) |
| [`noyalib`](https://crates.io/crates/noyalib) | 0.0.65 (2026-12-08) | 1.89 | own | young, pre-0.1 |

[`saphyr`](https://crates.io/crates/saphyr) 0.5.0 and [`yaml-rust2`](https://crates.io/crates/yaml-rust2) 0.13.2 are maintained non-Serde options; [`marked-yaml`](https://crates.io/crates/marked-yaml) keeps spans but targets a simplified YAML.

**Recommendation: `serde-saphyr`**, confined to `formats/yaml.rs` with no crate types in the public API. Its risks are fast major-version turnover (3.x within about 15 months of the repository's creation) and concentration on one maintainer, who also maintains its parser. `yaml_serde` is the conservative fallback, at the price of a libyaml translation that relies on `unsafe` code.

Test whichever is chosen with strings such as `no`, `on`, `1e3`, `0123`, `null`, and dates, in both directions: untagged field values are exactly where implicit typing bites. YAML comments and layout are **not** proposed to be preserved; YAML is a semantic interchange format here.

## 6. CLI

[`clap`](https://crates.io/crates/clap) 4.6 (MSRV 1.85) gives subcommands, help, and version output with little code, and can add shell completions through a companion crate. [`lexopt`](https://crates.io/crates/lexopt), [`pico-args`](https://crates.io/crates/pico-args) (last release 2022), [`bpaf`](https://crates.io/crates/bpaf), and [`argh`](https://crates.io/crates/argh) are smaller, but the planned command set justifies `clap`. It must not be a dependency of `zettel-core`.

## 7. Errors and diagnostics

- Core: typed errors with [`thiserror`](https://crates.io/crates/thiserror) 2.0, and a serialisable `Diagnostic { code, severity, message, span, related }`. Diagnostics are data because they cross the C ABI as JSON.
- CLI: exit-code mapping by hand; [`anyhow`](https://crates.io/crates/anyhow) only if context chaining proves useful.
- Rendering: [`annotate-snippets`](https://crates.io/crates/annotate-snippets) 0.12 (MSRV 1.88), from the `rust-lang` organisation. [`ariadne`](https://crates.io/crates/ariadne), [`miette`](https://crates.io/crates/miette), and [`codespan-reporting`](https://crates.io/crates/codespan-reporting) are alternatives.
- Convention to fix early: byte offsets are authoritative; lines and columns are 1-based, columns counting Unicode scalar values.

## 8. Unicode and TeX

| Need | Crate | Licence |
|---|---|---|
| Normalisation for comparison | [`unicode-normalization`](https://crates.io/crates/unicode-normalization) 0.1.26 | (MIT OR Apache-2.0) AND Unicode-3.0 |
| Caseless matching | [`caseless`](https://crates.io/crates/caseless) 0.2.2 | MIT |
| ASCII folding for keys | [`any_ascii`](https://crates.io/crates/any_ascii) 0.3.3 | ISC |

[`deunicode`](https://crates.io/crates/deunicode) (BSD-3-Clause) is an alternative for folding. [`icu_normalizer`](https://crates.io/crates/icu_normalizer), `icu_casemap`, and `icu_collator` (Unicode-3.0, MSRV 1.88) are the step up if locale-aware sorting becomes a requirement. Neither folding crate should be assumed to follow a language's conventions (for example `ü` to `ue`); key generation needs its own rules and fixtures. Normalise derived comparison keys only, never stored source.

For TeX, `biblatex` evaluates commands on a best-effort basis (its source states that nested commands are unsupported), and `bibtex-parser` has its own table. [`techxt`](https://crates.io/crates/techxt) 0.3.0 and [`untechxt`](https://crates.io/crates/untechxt) 0.1.1 cover both directions under MIT OR Apache-2.0, but both were first published in 2026-09 and their behaviour is **unverified**.

**Recommendation:** an own, small, table-driven converter, seeded from the behaviour and tests of the Julia package, applied only on request. It must keep capitalisation braces and mathematics, leave unknown commands intact, and report every irreversible step.

## 9. C header and ABI

[`cbindgen`](https://crates.io/crates/cbindgen) 0.29.4 (MPL-2.0, MSRV 1.74, [Mozilla](https://github.com/mozilla/cbindgen)) fits the proposed five-symbol interface. Run it as a development or CI tool, commit `include/zettel.h`, and fail CI if regeneration changes it. It is then not linked into the library; whether any licence condition attaches to generated headers is **unverified**. Writing this small header by hand is also reasonable.

[`safer-ffi`](https://crates.io/crates/safer-ffi) (last stable release 2024-09), [`diplomat`](https://crates.io/crates/diplomat), [`uniffi`](https://crates.io/crates/uniffi), [`interoptopus`](https://crates.io/crates/interoptopus), and [`cxx`](https://crates.io/crates/cxx) impose their own type system or target other languages, and add nothing for byte buffers called from Julia.

Design points independent of tooling:

- wrap every exported function in `catch_unwind`, which works only with `panic = "unwind"`;
- stack overflow and allocation failure are not recoverable that way, so recursion on untrusted input must be bounded;
- return buffers as boxed slices, so that pointer and length suffice to free them;
- test the header from a C program, under a memory checker where the platform has one.

## 10. MSRV and licences

With the recommendations above, the highest declared MSRV among direct dependencies is 1.89 (`serde-saphyr`). Declare `rust-version` accordingly and check it in CI; with `yaml_serde` the floor would be 1.88 (`annotate-snippets`).

All recommended runtime dependencies declare permissive licences compatible with an MIT project. Some require their notices to accompany binary distributions (including the Unicode licence), so release archives should include a third-party licence file.

## 11. Decisions for review

1. Custom BibTeX parser, or reuse of `bibtex-parser`.
2. The dialect: classic BibTeX, biber, or a documented union, in particular for `@comment` and free text.
3. The preservation promise: byte-exact for unchanged blocks, or also for unchanged fields inside an edited entry.
4. `serde-saphyr` or `yaml_serde`, and the resulting MSRV.
5. Hand-written or generated schema and C header.
