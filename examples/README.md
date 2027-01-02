# Examples

New to zettel? Start with [the guide](../docs/book/src/introduction.md): its chapters explain these examples step by step.

Each directory has a `README.md`, its input files, a script `run.sh`, and the output of that script, `expected.txt`. Run a script with `sh run.sh`; it uses `zettel` from `PATH`, or the program named by `ZETTEL`.

| Directory | Task | Commands |
|---|---|---|
| [convert](convert/README.md) | Converting between BibTeX, JSON, and YAML | `convert` |
| [clean](clean/README.md) | Cleaning a damaged library | `validate`, `normalise` |
| [merge](merge/README.md) | Merging libraries and removing duplicates | `merge`, `duplicates`, `deduplicate` |
| [query](query/README.md) | Sorting, searching, and citation keys | `sort`, `search`, `get`, `keys` |
| [latex](latex/README.md) | The LaTeX workflow | `aux`, `bbl`, `bbl-keys`, `cited` |
| [fetch](fetch/README.md) | Retrieving entries by DOI (needs the network) | `fetch`, `merge` |
| [edit](edit/README.md) | Renaming and removing entries | `rename`, `remove` |
| [add](add/README.md) | Adding publications to a library, and completing its entries (needs the network) | `add` |
| [arxiv](arxiv/README.md) | Following a preprint to its published version (needs the network) | `add` |
| [scix](scix/README.md) | Papers by bibcode from SciX (needs the network and a token) | `add` |
