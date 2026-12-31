# Fetch entries by DOI and add them to a library

`zettel fetch` asks Crossref (the default) or DataCite for the record of a DOI and prints it as an entry. `zettel merge` adds such entries to a library, and `zettel duplicates` and `zettel deduplicate` find and resolve the works that were already there.

The library, `library.bib`, holds `einstein1905a`, `ginzburg1969a`, and `axford1977a`. We fetch two DOIs: that of Einstein's 1905 paper, which the library already has, and that of Schrödinger's 1926 paper, which it does not.

This example needs the network. The outputs below are what the provider returned when the example was written; provider data may change. Run it with `sh run.sh`, or set `ZETTEL` to the absolute path of the binary. Its full output is in `expected.txt`.

## Fetch

```sh
zettel fetch 10.1002/andp.19263840602
```

```bibtex
@article{Schrödinger1926,
	author = {Schrödinger, E.},
	title = {Quantisierung als Eigenwertproblem},
	journal = {Annalen der Physik},
	publisher = {Wiley},
	year = {1926},
	volume = {384},
	number = {6},
	pages = {489-527},
	doi = {10.1002/andp.19263840602},
	url = {https://doi.org/10.1002/andp.19263840602},
	issn = {0003-3804, 1521-3889},
	alternative-id = {10.1002/andp.19263840602},
	archive = {Portico},
	is-referenced-by-count = {594},
	language = {en},
	member = {311},
	prefix = {10.1002},
	reference-count = {27},
	references-count = {27},
	score = {1},
	short-container-title = {Annalen der Physik},
	source = {Crossref},
	update-policy = {https://doi.org/10.1002/crossmark_policy}
}
```

Check a fetched record before relying on it. In this one, and in Einstein's below:

- the pages have a single hyphen, `489-527`, where BibTeX usually has `489--527`;
- there is no `month`;
- the publisher is given as Wiley;
- the key is built from the author and year, and here contains a non-ASCII letter, `Schrödinger1926`, which some BibTeX tools may not accept. `--tex-accents` writes the author as `Schr{\"o}dinger` but leaves the key unchanged.

The DOI may also be written with a `doi:` or `https://doi.org/` prefix. Use `--to json` or `--to yaml` for the other formats, or give an output file with that extension.

## `-o` replaces the file

`run.sh` first copies the library, with its three entries, to `einstein.bib`, and then fetches into that file:

```sh
zettel fetch 10.1002/andp.19053221004 -o einstein.bib
```

Afterwards the file holds only the fetched entry:

```bibtex
@article{Einstein1905,
	author = {Einstein, A.},
	title = {Zur Elektrodynamik bewegter Körper},
	journal = {Annalen der Physik},
	publisher = {Wiley},
	year = {1905},
	volume = {322},
	number = {10},
	pages = {891-921},
	doi = {10.1002/andp.19053221004},
	url = {https://doi.org/10.1002/andp.19053221004},
	issn = {0003-3804, 1521-3889},
	alternative-id = {10.1002/andp.19053221004},
	archive = {Portico},
	is-referenced-by-count = {3261},
	language = {en},
	member = {311},
	prefix = {10.1002},
	reference-count = {4},
	references-count = {4},
	score = {1},
	short-container-title = {Annalen der Physik},
	source = {Crossref},
	update-policy = {https://doi.org/10.1002/crossmark_policy}
}
```

**Pitfall:** `-o` does not append. Never write `-o library.bib`; fetch into a separate file and merge.

## The DataCite provider

`--provider datacite` asks DataCite instead. Schrödinger's DOI, which Crossref knows, is not found there:

```sh
zettel fetch --provider datacite 10.1002/andp.19263840602
```

```text
error[provider.status]: the request failed with HTTP status 404
exit status 4
```

A successful retrieval from DataCite was not run for this example.

## Merge into the library

```sh
zettel fetch 10.1002/andp.19263840602 -o schroedinger.bib
zettel merge --policy error library.bib einstein.bib schroedinger.bib -o merged.bib
```

This succeeds, although Einstein's paper is now there twice:

```text
@article{einstein1905a,
@book{ginzburg1969a,
@inproceedings{axford1977a,
@article{Einstein1905,
@article{Schrödinger1926,
```

**Pitfall:** `merge` compares keys, not DOIs, and `einstein1905a` and `Einstein1905` are different keys.

## Find and remove the duplicate

`duplicates` changes nothing; it reports the pair, matched by DOI (positions are counted from 0).

```sh
zettel duplicates merged.bib
```

```json
{
  "groups": [
    {
      "positions": [
        0,
        3
      ],
      "keys": [
        "einstein1905a",
        "Einstein1905"
      ],
      "reasons": [
        "doi"
      ]
    }
  ]
}
```

Combining the two entries fails at first, only because of the dash in the page range:

```sh
zettel deduplicate --policy combine merged.bib
```

```text
error[combine.conflict]: entries "einstein1905a" and "Einstein1905" differ in pages: prefer `first` or `last`, or keep one (entry einstein1905a)
exit status 1
```

With `--prefer first` the library's values win, and the fields that only Crossref had (`publisher` and `url`) are added:

```sh
zettel deduplicate --policy combine --prefer first merged.bib -o clean.bib
```

```text
warning[combine.overridden]: `pages` differs between "einstein1905a" and "Einstein1905": the first value is kept (entry einstein1905a)
warning[resolve.removed]: entry 3 ("Einstein1905") is removed in favour of entry 0 ("einstein1905a") (entry Einstein1905)
info[cli.renamed]: citations to "Einstein1905" should now use "einstein1905a" (entry at position 3)
```

The combined entry in `clean.bib` is:

```bibtex
@article{einstein1905a,
	author = {Einstein, A.},
	title = {Zur Elektrodynamik bewegter Körper},
	doi = {10.1002/andp.19053221004},
	number = {10},
	pages = {891--921},
	volume = {322},
	adsurl = {https://ui.adsabs.harvard.edu/abs/1905AnP...322..891E},
	journal = {Annalen der Physik},
	month = {01},
	year = {1905},
	publisher = {Wiley},
	url = {https://doi.org/10.1002/andp.19053221004},
	issn = {0003-3804, 1521-3889},
	alternative-id = {10.1002/andp.19053221004},
	archive = {Portico},
	is-referenced-by-count = {3261},
	language = {en},
	member = {311},
	prefix = {10.1002},
	reference-count = {4},
	references-count = {4},
	score = {1},
	short-container-title = {Annalen der Physik},
	source = {Crossref},
	update-policy = {https://doi.org/10.1002/crossmark_policy}
}
```

Use `--policy keep-first` instead to keep the library entry exactly as it was. The order of the inputs matters: here the library comes first.

## Merging the same records again

```sh
zettel merge --policy error clean.bib einstein.bib schroedinger.bib -o again.bib
```

```text
info[merge.identical]: entry 5 repeats entry 3 and is left out (entry Schrödinger1926)
@article{einstein1905a,
@book{ginzburg1969a,
@inproceedings{axford1977a,
@article{Schrödinger1926,
@article{Einstein1905,
```

The Schrödinger entry is identical to the one already there, key included, so it is left out. The Einstein record comes back as `Einstein1905`, because the library keeps it under `einstein1905a`. Run `duplicates` after every merge of fetched entries.

`merge` refuses to write over one of its inputs with `-o`, and `--in-place` accepts only a single input. To update the library, write a new file, check it, and then move it over `library.bib` with `mv`.
