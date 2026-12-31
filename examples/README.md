# Examples

New to `zettel`? Start with [the guide](../docs/cli.md), which covers every command.

Each directory has a `README.md`, its input files, a script `run.sh`, and the output of that script, `expected.txt`. Run a script with `sh run.sh`; it uses `zettel` from `PATH`, or the program named by `ZETTEL`.

| Directory | Task | Commands |
|---|---|---|
| [convert](convert/README.md) | Converting between BibTeX, JSON, and YAML | `convert` |
| [clean](clean/README.md) | Cleaning a damaged library | `validate`, `normalise` |
| [merge](merge/README.md) | Merging libraries and removing duplicates | `merge`, `duplicates`, `deduplicate` |
| [query](query/README.md) | Sorting, searching, and citation keys | `sort`, `search`, `get`, `keys` |
| [latex](latex/README.md) | The LaTeX workflow | `aux`, `bbl`, `bbl-keys`, `cited` |
| [fetch](fetch/README.md) | Retrieving entries by DOI (needs the network) | `fetch`, `merge` |

The same pages are in the API documentation, in `zettel_core::examples` (`cargo doc --open`).
