# zettel

[![CI](https://github.com/rafaelab/zettel/actions/workflows/ci.yml/badge.svg)](https://github.com/rafaelab/zettel/actions/workflows/ci.yml)
[![Documentation](https://github.com/rafaelab/zettel/actions/workflows/docs.yml/badge.svg)](https://github.com/rafaelab/zettel/actions/workflows/docs.yml)
[![Docs](https://img.shields.io/badge/docs-dev-blue.svg)](https://rafaelab.github.io/zettel/)
[![License](https://img.shields.io/badge/license-MIT-green.svg)](LICENSE)




`zettel` is a command-line program that checks, tidies, converts, and merges bibliography files.
It reads and writes BibTeX, JSON, JSON Lines, and YAML.
It can also get an entry from a DOI, an arXiv number, or a SciX bibcode, add it to a library, and list or write the references that a LaTeX document uses.

Each command works on a file and prints its result, so nothing changes until you ask it to:
```sh
zettel validate refs.bib                                    # check a file
zettel convert refs.bib -o refs.json                        # change the format
zettel sort refs.bib --by author --by year                  # put the entries in order
zettel merge --policy rename mine.bib theirs.bib -o all.bib # join two files
zettel deduplicate --policy keep-first refs.bib -o clean.bib
zettel fetch 10.1002/andp.19053221004 -o one.bib            # one entry from its DOI
zettel add refs.bib 10.1002/andp.19053221004 --in-place     # add it to a library, or complete its entry
zettel rename refs.bib Einstein1905 einstein1905a --in-place # change a citation key
zettel remove refs.bib einstein1905a --in-place              # take an entry out
```
The commands are `validate`, `convert`, `normalise`, `sort`, `search`, `get`, `merge`, `duplicates`, `deduplicate`, `keys`, `fetch`, `add`, `rename`, `remove`, `aux`, `bbl`, `bbl-keys`, and `cited`.
The [reference](docs/book/src/reference/commands.md) describes each one and its options.



---
## Documentation

The documentation is a book, in [docs/book](docs/book/src/introduction.md).
Start with [installing zettel](docs/book/src/start/install.md) and [your first five minutes](docs/book/src/start/first-steps.md).

To read the book as a web page, with a menu and a search box, install [mdBook](https://rust-lang.github.io/mdBook/) and run, from this folder:
```sh
mdbook serve docs/book --open
```

The reference for programmers is built with `cargo doc --workspace --no-deps`.

---
## Installation

zettel is built from source, with Rust 1.89 or newer.
From this folder, the following installs the `zettel` program:
```sh
cargo install --locked --path crates/zettel-cli
```
The [installation chapter](docs/book/src/start/install.md) explains each step for a computer without Rust.
It has been tried on macOS; Linux should work but has not been tried, and Windows is not covered.

Programs that call zettel from another language need the C library, not the `zettel` program.
Each [release](https://github.com/rafaelab/zettel/releases) carries it already built for macOS, Linux, and Windows.


---
## Repository layout

The repository is a Cargo workspace with four crates:
- `zettel-core`: the data model, the BibTeX, JSON, and YAML formats, and the operations on them.
- `zettel-cli`: the `zettel` program.
- `zettel-ffi`: a C interface, declared in [zettel.h](crates/zettel-ffi/include/zettel.h).
- `zettel-providers`: retrieval of metadata for a DOI, from Crossref and DataCite.

The [programmers' chapters](docs/book/src/developers/overview.md) describe how the code is organised, how to call zettel from C, and how to use `zettel-core` from Rust.
The [examples](examples/README.md) folder holds small bibliographies for trying each command.

---
## Licence

zettel is released under the MIT licence; see [LICENSE](LICENSE).
