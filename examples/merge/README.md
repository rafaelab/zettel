# Combining two libraries

You have your own library, `mine.bib`, and a colleague sends you `theirs.bib`.
The works are classics; the differences between the two copies are **artificial**, introduced for this example:

| Work | `mine.bib` | `theirs.bib` |
| --- | --- | --- |
| Einstein (1905) | key `andp`, no `adsurl` or `month` | key `Einstein:1905`, no `number`, `pages`, or `volume` |
| Schrödinger (1926) | absent | key `andp`, the same as Einstein's in `mine.bib` |
| Ginzburg and Syrovatskii (1969) | with `adsurl` | same key, title in capitals, with `file` and `groups` |
| Axford, Leer, and Skadron (1977) | key `axford1977a`, no `pages` or `series` | key `Axford:1977`, no `volume` |

The script `run.sh` runs every step below, and `expected.txt` holds its output.
It finds the binary through `ZETTEL`, and otherwise on `PATH`:

```sh
ZETTEL=/path/to/zettel sh run.sh
```

The commands below write their results to the current directory, so try them on a copy.
Positions in diagnostics and in JSON count from 0, through all inputs in order.

## Shared keys: `merge`

`--policy` is required.
It only concerns entries that share a **key** (compared without regard to case).

```sh
zettel merge --policy error mine.bib theirs.bib
```

```text
error[merge.conflict]: different entries share the keys andp, ginzburg1969a: choose a conflict policy
```

The exit status is 1 and nothing is written.

| Policy | `andp` (two different works) | `ginzburg1969a` (one work, twice) |
| --- | --- | --- |
| `error` | fails | fails |
| `keep-first` | Einstein only: Schrödinger is lost | mine |
| `keep-last` | Schrödinger only: this copy of Einstein is lost | theirs |
| `rename` | both, Schrödinger as `andp_2` | both, theirs as `ginzburg1969b` |
| `combine` | needs `--prefer`, which drops one work's values | one entry with the fields of both |

Here `rename` is the right choice:

```sh
zettel merge --policy rename mine.bib theirs.bib -o all.bib
```

```text
warning[merge.renamed]: input 2: "andp" is renamed andp_2 (entry andp_2)
warning[merge.renamed]: input 2: "ginzburg1969a" is renamed ginzburg1969b (entry ginzburg1969b)
info[cli.renamed]: citations to "andp" should now use "andp_2" (entry at position 3)
info[cli.renamed]: citations to "ginzburg1969a" should now use "ginzburg1969b" (entry at position 5)
```

`combine` takes the union of the fields, but does not choose between values that differ:

```sh
zettel merge --policy combine mine.bib theirs.bib
```

```text
error[combine.conflict]: entries "andp" and "andp" differ in author, title, doi, number, pages, volume, year: prefer `first` or `last`, or keep one (entry andp)
error[combine.conflict]: entries "ginzburg1969a" and "ginzburg1969a" differ in title: prefer `first` or `last`, or keep one (entry ginzburg1969a)
```

That long list of differing fields is the sign of a key clash.
`--prefer first` or `--prefer last` would make the command succeed, at the price of one of the two works:

```sh
zettel merge --policy combine --prefer first mine.bib theirs.bib -o merged.bib
```

## Same work, different keys: `duplicates`

No `merge` policy notices that `andp` and `Einstein:1905` are the same paper.
`duplicates` does, and changes nothing.
It reads one input, so merge first:

```sh
zettel duplicates all.bib
```

```json
{
  "groups": [
    {
      "positions": [
        0,
        4
      ],
      "keys": [
        "andp",
        "Einstein:1905"
      ],
      "reasons": [
        "doi"
      ]
    },
    {
      "positions": [
        1,
        5
      ],
      "keys": [
        "ginzburg1969a",
        "ginzburg1969b"
      ],
      "reasons": [
        "metadata"
      ]
    },
    {
      "positions": [
        2,
        6
      ],
      "keys": [
        "axford1977a",
        "Axford:1977"
      ],
      "reasons": [
        "metadata"
      ]
    }
  ]
}
```

The first pair shares a DOI; the others match on their metadata.
Without a file in between, pipe the result and name its format:

```sh
zettel merge --policy rename mine.bib theirs.bib | zettel duplicates --from bib -
```

`--threshold` sets how similar titles must be (0 to 1, default 0.95).

## Removing them: `deduplicate`

The policies are `error`, `keep-first`, `keep-last`, and `combine`; there is no `rename`.
With `--policy error` the duplicates are listed and the exit status is 1:

```sh
zettel deduplicate --policy error all.bib
```

```text
error[deduplicate.found]: duplicate entries: andp = Einstein:1905; ginzburg1969a = ginzburg1969b; axford1977a = Axford:1977
```

As with `merge`, `combine` needs `--prefer` when values differ.
Here it keeps our values and keys, and fills the gaps from theirs:

```sh
zettel deduplicate --policy combine --prefer first all.bib -o clean.bib --removed removed.json
```

```text
warning[resolve.removed]: entry 4 ("Einstein:1905") is removed in favour of entry 0 ("andp") (entry Einstein:1905)
warning[combine.overridden]: `title` differs between "ginzburg1969a" and "ginzburg1969b": the first value is kept (entry ginzburg1969a)
warning[resolve.removed]: entry 5 ("ginzburg1969b") is removed in favour of entry 1 ("ginzburg1969a") (entry ginzburg1969b)
warning[resolve.removed]: entry 6 ("Axford:1977") is removed in favour of entry 2 ("axford1977a") (entry Axford:1977)
info[cli.renamed]: citations to "Einstein:1905" should now use "andp" (entry at position 4)
info[cli.renamed]: citations to "ginzburg1969b" should now use "ginzburg1969a" (entry at position 5)
info[cli.renamed]: citations to "Axford:1977" should now use "axford1977a" (entry at position 6)
```

```bibtex
@article{andp,
	author = {Einstein, A.},
	title = {Zur Elektrodynamik bewegter Körper},
	doi = {10.1002/andp.19053221004},
	number = {10},
	pages = {891--921},
	volume = {322},
	journal = {Annalen der Physik},
	year = {1905},
	adsurl = {https://ui.adsabs.harvard.edu/abs/1905AnP...322..891E},
	month = {01}
}

@book{ginzburg1969a,
	author = {Ginzburg, V. L. and Syrovatskii, S. I.},
	title = {The origin of cosmic rays},
	publisher = {Pergamon Press},
	adsurl = {https://ui.adsabs.harvard.edu/abs/1969ocr..book.....G},
	year = {1969},
	file = {ginzburg1969a.pdf},
	groups = {Books}
}

@inproceedings{axford1977a,
	author = {Axford, W. I. and Leer, E. and Skadron, G.},
	booktitle = {Proceedings of the 15th International Cosmic Ray Conference},
	title = {The acceleration of cosmic rays by shock waves},
	volume = {11},
	year = {1977},
	pages = {132--137},
	series = {International Cosmic Ray Conference}
}

@article{andp_2,
	author = {Schrödinger, E.},
	title = {Quantisierung als Eigenwertproblem},
	doi = {10.1002/andp.19263840602},
	number = {6},
	pages = {489--527},
	volume = {384},
	journal = {Annalen der Physik},
	year = {1926}
}
```

## Keeping a record: `--removed`

`--removed PATH` (for `merge` and `deduplicate`) writes the affected entries as JSON.
With `combine` these are **both** originals of each pair, not only the entry that disappeared, so the values that lost can be recovered.
With the keep policies they are only the dropped entries.
The second of the six entries in `removed.json` above is, as an excerpt:

```json
{
	"key": "Einstein:1905",
	"type": "article",
	"fields": {
		"author": [
			{
				"family": "Einstein",
				"given": "A."
			}
		],
		"title": "Zur Elektrodynamik bewegter Körper",
		"doi": "10.1002/andp.19053221004",
		"adsurl": "https://ui.adsabs.harvard.edu/abs/1905AnP...322..891E",
		"journal": "Annalen der Physik",
		"month": "01",
		"year": "1905"
	}
}
```

`--removed -` sends the record to standard output, which then needs `-o` for the result.
If nothing was removed, no record is written and `info[cli.noRemoved]` says so.

## Pitfalls

- `merge` is not deduplication: entries with different keys all survive, even with the same DOI.
- A shared key does not mean a shared work. When merging, `keep-first`, `keep-last`, and `combine` act on the key alone, so look at the entries first; `rename` is the cautious choice.
- After `rename`, only citations that meant the *second* library's entry should change. The message `citations to "andp" should now use "andp_2"` does not apply to those that meant yours.
- `keep-first` and `keep-last` drop whole entries, including fields that only the dropped one had.
- A difference of capitalisation in a title is enough for `combine` to stop.
- `--prefer` is silently ignored with policies other than `combine`.
- Dropping or renaming an entry breaks existing `\cite` commands: read the `cli.renamed` lines.
- TeX accents such as `K\"orper` come out as `Körper`; add `--tex-accents` to write them as TeX again.
