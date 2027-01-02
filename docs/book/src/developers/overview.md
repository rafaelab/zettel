# How the code is organised

To change how zettel behaves, or to build on it, you need to know which part does what. This chapter is a map. It assumes that you can program, but not that you know Rust.

## Four Rust words

The code is written in Rust, and four of its words come up below.

- A **crate** is a package: a folder with its own description file, `Cargo.toml`, that is built as one unit.
- **Cargo** is the Rust tool that builds, tests, and documents crates.
- A **module** is a named part of a crate, usually one `.rs` file.
- A **feature** is an optional part of a crate, switched on or off when it is built.

The comment at the top of a module, on lines that start with `//!`, says what the module is for. It is the first thing to read in any file.

One habit of this code differs from most Rust code: names are written `likeThis` (`parseAux`, `getEntries`) rather than `like_this`.

## The four packages

All of them live in `crates/`.

| Package | What it is | Depends on |
|---|---|---|
| `zettel-core` | The library that knows what a bibliography is: reading, writing, and every operation on entries | none of the others |
| `zettel-providers` | Turns the answer of Crossref, DataCite, arXiv, or SciX about a work into an entry | `zettel-core` |
| `zettel-cli` | The zettel program that you run in a terminal | `zettel-core`, `zettel-providers` |
| `zettel-ffi` | A library that C, and languages able to call C, can load | `zettel-core`, `zettel-providers` |

Each [release on GitHub](https://github.com/rafaelab/zettel/releases) carries `zettel-ffi` already built, as `libzettel-v<version>-<target>.tar.gz` for macOS and Linux (x86-64 and ARM64) and for Windows (x86-64), with a `SHA256SUMS` file to check the downloads against.
Each archive holds the library in `lib/`, the header `zettel.h` in `include/`, and the licence.

The arrows below point from a package to what it uses.

```text
   zettel-cli                        zettel-ffi
   (the program)                     (the C interface)
      |        \                        /  |
      |         \                      /   |
      |          zettel-providers  <--+    |
      |          (DOI metadata)            |
      |               \                    |
      v                v                   v
   +---------------------------------------------+
   |                 zettel-core                 |
   |  model, BibTeX / JSON / YAML, operations    |
   +---------------------------------------------+
```

The division follows one rule. `zettel-core` opens no file, uses no network, and prints nothing: you hand it text, and it hands back a result and a list of **diagnostics** (the errors, warnings, and notes, each with a fixed code such as `bibtex.syntax`). Files and the terminal belong to `zettel-cli`, as does the only code that goes online. The program and the C library therefore read, change, and write bibliographies with the same code.

Two consequences are worth knowing. The C library goes online no more than `zettel-core` does: for a DOI, it says what to ask and reads the answer, and the calling program does the asking. And the lookup of the program (`fetch` and `add`) is a feature, called `fetch`, which is on unless you switch it off when building.

## From a file to a result

Suppose you run this command, which sorts the entries of `refs.bib` and writes them to a new file.

```sh
zettel sort refs.bib -o sorted.bib
```

The bibliography passes through the following steps. The paths are relative to `crates/`.

```text
command line         zettel-cli/src/cli.rs          what was asked for?
     |
handler              zettel-cli/src/commands/       turns it into one request
     |
read the file        zettel-cli/src/files.rs        bytes to text
     |
==== execute ====    zettel-core/src/operations/execute.rs
     |
   read              zettel-core/src/formats/       text to model
   operate           zettel-core/src/operations/    here: sort.rs
   write             zettel-core/src/formats/       model to text
=================
     |
save the result      zettel-cli/src/commands/job.rs and files.rs
     |
report               zettel-cli/src/diagnostics.rs and exit.rs
```

Three terms in this picture need a definition.

The **model** is the bibliography as the program holds it in memory: a list of entries, each with a key, a type, and fields in order, together with the `@string` abbreviations, preambles, and comments. It does not depend on the format, which is why one set of operations serves BibTeX, JSON, and YAML. It lives in `zettel-core/src/model/`.

A **request** says which operation to run, on which texts, with which options, and in which format to answer. `execute` is the function that carries one out. The handlers of the program build requests in memory; a C program writes the same requests as JSON.

**Reading BibTeX** takes two stages. First the file is divided into blocks that cover every byte of it (`lexer.rs` and `parser.rs` in `formats/bibtex/`). Then those blocks are translated into the model (`lower.rs`), which is where TeX accents become letters and lists of authors are split into people. Keeping the two apart is what lets `zettel convert` rewrite a BibTeX file without losing the text between its entries.

The program guards the last step. If a diagnostic is an error, it writes no bibliography. It also refuses to write over an input file unless you ask with `--in-place`.

A few commands take a slightly different route:

| Command | Difference |
|---|---|
| `fetch` | Starts from a DOI: `commands/fetch.rs` calls `zettel-providers`, and `transport.rs` goes online |
| `add` | Gets a record as `fetch` does, and lets `zettel-core` plan the change: `commands/add.rs` prints the plan, and writes only the fields that change, with `SourceDocument::edit` |
| `aux`, `bbl`, `cited`, `bbl-keys` | Work on the files that LaTeX writes: `commands/auxFile.rs` finds them, `zettel-core/src/latex/` understands them |
| `convert` from BibTeX to BibTeX | Reformats the file as written (`formats/bibtex/writer.rs`) instead of going through the model alone |

## Where to look to change something

Paths that start with `core/`, `cli/`, or `providers/` mean `crates/zettel-core/src/`, `crates/zettel-cli/src/`, or `crates/zettel-providers/src/`.

| To change | Look in |
|---|---|
| A command, an option, or its help text | `cli/cli.rs`, then `cli/commands/` |
| The number the program returns when it ends | `cli/exit.rs` |
| How messages appear on screen | `cli/diagnostics.rs` |
| What may be overwritten, and how files are saved | `cli/commands/job.rs`, `cli/files.rs` |
| How a format is guessed from a file name | `cli/files.rs` |
| How BibTeX is read | `core/formats/bibtex/` (`lexer.rs`, `parser.rs`, `lower.rs`) |
| Which fields are read as TeX text | `core/formats/bibtex/mod.rs` |
| How BibTeX is written | `core/formats/bibtex/writer.rs` |
| JSON and YAML | `core/formats/json.rs`, `yaml.rs`, and `legacy.rs` (the layout of Zettel.jl 2.x) |
| TeX accents and symbols | `core/tex.rs` |
| Splitting names into their parts | `core/names.rs` |
| The checks of `validate` | `core/operations/validate.rs` |
| Journal abbreviations, months, order of fields | `core/operations/normalise.rs` |
| How a citation key is built, and which entries get one | `core/operations/keys.rs`, `rekey.rs` |
| Duplicates and merging | `core/operations/deduplicate.rs`, `merge.rs`, `shared.rs` |
| Sorting and searching | `core/operations/sort.rs`, `search.rs` |
| `.aux` and `.bbl` files, bibliography styles | `core/latex/` |
| Which fields come out of a DOI lookup | `providers/record.rs`, `crossref.rs`, `datacite.rs` |
| The address that a DOI lookup asks | `providers/request.rs` |
| Lookups by arXiv number or bibcode | `providers/lookup.rs`, `arxiv.rs`, `scix.rs` |
| When `add` updates, adds, or asks | `core/operations/add.rs` |
| What `rename` and `remove` change | `core/operations/rename.rs`, `remove.rs`; `cli/commands/change.rs` |
| Which forms of an identifier are understood | `core/model/workId.rs` |
| The functions that C can call | `crates/zettel-ffi/src/lib.rs`, `crates/zettel-ffi/include/zettel.h` |

A message that you want to trace has a code, such as `validate.missingParent`. Searching `crates/` for that text usually leads to the line that raises it.

Two other folders matter. `schemas/` holds the formal description of the JSON layout, and `docs/design/` holds the design notes. Those notes were written as proposals before the code, so where they disagree with it, trust the code.

## After a change

Run these from the top folder of the repository.

```sh
cargo test --workspace
cargo clippy --workspace --all-targets
cargo doc --workspace --no-deps
```

The first runs the tests, the second reports suspicious code, and the third builds the reference of every function from the comments. Each crate keeps its tests in `tests/`, beside `src/`.
The files directly in `tests/` use only what the crate makes public.
Those in `tests/unit/` also need private items: each mirrors a source file, which ends with three lines that compile it as a part of that module.

Next: [calling zettel from C and other languages](c.md).
